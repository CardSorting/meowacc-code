// [LAYER: INFRASTRUCTURE]
//! Live Chrome DevTools Protocol (CDP) `Accessibility` Domain adapter (`Accessibility.enable`,
//! `Accessibility.getFullAXTree` with OOPIF child-frame stitching, `Accessibility.queryAXTree`,
//! `DOM.getContentQuads`/`DOM.getBoxModel`/`DOM.focus`), target-scoped epoch ref caching,
//! incremental `a11y_diff`, WCAG 2.2 `a11y_audit`, and Playwright-style `getByRole` resolution.

use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::chrome_cdp_transport::{CdpConnection, CDP_IO_TIMEOUT};
use crate::plumbing::cdp_a11y_action_scripts::build_landmark_jump_script;
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::secret_redactor::{CredentialDenyScope, DeterministicSecretRedactor};
use crate::plumbing::web_a11y_cdp_typed::normalize_cdp_ax_tree_from_rpc_json;
use crate::plumbing::web_a11y_diff::{audit_wcag_operability, diff_a11y_snapshots};
use crate::plumbing::web_a11y_query::{diagnose_a11y_actionability, query_a11y_nodes, suggest_nearest_a11y_candidates};
use crate::plumbing::web_a11y_tree::{normalize_a11y_ref, A11yNode, A11yQueryFilter, A11ySnapshotOptions, NormalizedA11ySnapshot};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_CACHED_A11Y_TARGETS: usize = 16;
const MAX_OOPIF_CHILD_FRAMES: usize = 6;

/// Confines a file-upload path to `workspace_root` and blocks credential/secret files fail-closed.
pub(crate) fn validate_workspace_upload_path(workspace_root: &Path, raw_path: &str) -> Result<PathBuf, String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("UPLOAD_PATH_EMPTY: file_path is required".to_string());
    }
    let candidate = if Path::new(trimmed).is_absolute() {
        PathBuf::from(trimmed)
    } else {
        workspace_root.join(trimmed)
    };
    let canon = std::fs::canonicalize(&candidate)
        .map_err(|e| format!("UPLOAD_FILE_NOT_FOUND: '{trimmed}' ({e})"))?;
    if !canon.is_file() {
        return Err(format!("UPLOAD_NOT_A_FILE: '{trimmed}' is not a regular file"));
    }
    if !canon.starts_with(workspace_root) {
        return Err(format!(
            "UPLOAD_OUTSIDE_WORKSPACE: refused upload outside workspace root '{}'",
            workspace_root.display()
        ));
    }
    let rel = canon.strip_prefix(workspace_root).unwrap_or(&canon).to_string_lossy();
    if DeterministicSecretRedactor::classify_sensitive_path(&rel, CredentialDenyScope::ModelContext).is_some() {
        return Err(format!("UPLOAD_SENSITIVE_BLOCKED: refused to upload sensitive/credential file '{rel}'"));
    }
    Ok(canon)
}

struct A11yTargetCacheEntry {
    epoch: u64,
    updated_at: Instant,
    current_snapshot: Arc<NormalizedA11ySnapshot>,
    /// Index into `current_snapshot.nodes` (8 bytes per ref instead of cloning 400 `A11yNode`s).
    nodes_by_ref: HashMap<String, usize>,
}

static A11Y_TARGET_CACHE: OnceLock<Mutex<HashMap<String, A11yTargetCacheEntry>>> = OnceLock::new();

fn a11y_target_cache() -> &'static Mutex<HashMap<String, A11yTargetCacheEntry>> {
    A11Y_TARGET_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_a11y_snapshot_arc(
    target_id: &str,
    snap: Arc<NormalizedA11ySnapshot>,
) -> (u64, Option<Arc<NormalizedA11ySnapshot>>) {
    let key = if target_id.trim().is_empty() { "default" } else { target_id.trim() }.to_string();
    let mut guard = lock_unpoison(a11y_target_cache());
    if guard.len() >= MAX_CACHED_A11Y_TARGETS && !guard.contains_key(&key) {
        if let Some(oldest_k) = guard
            .iter()
            .min_by_key(|(_, v)| v.updated_at)
            .map(|(k, _)| k.clone())
        {
            guard.remove(&oldest_k);
        }
    }
    let (next_epoch, prev_snap) = match guard.remove(&key) {
        Some(existing) => (existing.epoch.saturating_add(1), Some(existing.current_snapshot)),
        None => (1, None),
    };
    let mut nodes_by_ref = HashMap::with_capacity(snap.nodes.len().min(400));
    for (idx, n) in snap.nodes.iter().take(400).enumerate() {
        nodes_by_ref.insert(n.a11y_ref.clone(), idx);
    }
    guard.insert(
        key,
        A11yTargetCacheEntry {
            epoch: next_epoch,
            updated_at: Instant::now(),
            current_snapshot: snap,
            nodes_by_ref,
        },
    );
    (next_epoch, prev_snap)
}

#[cfg(test)]
pub(crate) fn cache_a11y_snapshot_for_target(
    target_id: &str,
    snap: NormalizedA11ySnapshot,
) -> (u64, Option<NormalizedA11ySnapshot>) {
    let (epoch, prev) = cache_a11y_snapshot_arc(target_id, Arc::new(snap));
    (epoch, prev.map(Arc::unwrap_or_clone))
}

pub(crate) fn invalidate_a11y_target_cache(target_id: &str) {
    let key = target_id.trim();
    if !key.is_empty() {
        lock_unpoison(a11y_target_cache()).remove(key);
    }
}

pub(crate) fn lookup_cached_a11y_node_for_target(target_id: &str, raw_ref: &str) -> Option<A11yNode> {
    let norm = normalize_a11y_ref(raw_ref);
    let key = if target_id.trim().is_empty() { "default" } else { target_id.trim() };
    lock_unpoison(a11y_target_cache())
        .get(key)
        .and_then(|e| {
            let idx = *e.nodes_by_ref.get(&norm)?;
            e.current_snapshot.nodes.get(idx).cloned()
        })
}

pub(crate) fn a11y_ref_exists_in_other_target(target_id: &str, raw_ref: &str) -> bool {
    let norm = normalize_a11y_ref(raw_ref);
    let key = target_id.trim();
    lock_unpoison(a11y_target_cache())
        .iter()
        .any(|(k, v)| k != key && v.nodes_by_ref.contains_key(&norm))
}

#[cfg(test)]
pub(crate) fn clear_a11y_target_cache_for_test() {
    lock_unpoison(a11y_target_cache()).clear();
}

fn eval_meta(
    conn: &mut CdpConnection,
    sid: &str,
    expr: &str,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let res = conn.send_cdp(
        "Runtime.evaluate",
        json!({ "expression": expr, "returnByValue": true, "awaitPromise": true }),
        Some(sid),
        CDP_IO_TIMEOUT,
        cancel,
    )?;
    if let Some(exc) = res.get("exceptionDetails") {
        let desc = exc
            .pointer("/exception/description")
            .or_else(|| exc.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("JavaScript evaluation exception");
        return Err(format!("Browser JS error: {desc}"));
    }
    Ok(res.pointer("/result/value").cloned().unwrap_or(Value::Null))
}

fn collect_child_frame_ids(tree: &Value, out: &mut Vec<String>) {
    if out.len() >= MAX_OOPIF_CHILD_FRAMES {
        return;
    }
    if let Some(children) = tree.get("childFrames").and_then(Value::as_array) {
        for cf in children {
            if out.len() >= MAX_OOPIF_CHILD_FRAMES {
                break;
            }
            if let Some(fid) = cf.pointer("/frame/id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                out.push(fid.to_string());
            }
            collect_child_frame_ids(cf, out);
        }
    }
}

fn parse_snapshot_options(args: &Value, default_max: usize) -> A11ySnapshotOptions {
    let format = args
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("both")
        .trim()
        .to_ascii_lowercase();
    A11ySnapshotOptions {
        max_nodes: args
            .get("max_elements")
            .or_else(|| args.get("max_nodes"))
            .and_then(Value::as_u64)
            .unwrap_or(default_max as u64) as usize,
        max_depth: args
            .get("max_depth")
            .or_else(|| args.get("maxDepth"))
            .and_then(Value::as_u64)
            .map(|d| d as usize),
        landmark_filter: args
            .get("landmark")
            .or_else(|| args.get("scope_landmark"))
            .and_then(Value::as_str)
            .map(str::to_string),
        interactive_only: args
            .get("interactive_only")
            .or_else(|| args.get("interactiveOnly"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        include_yaml: format != "nodes_only",
    }
}

/// Fetches the live Blink Accessibility Tree via CDP `Accessibility.getFullAXTree` (plus up to
/// 6 cross-origin OOPIF child frames via `Page.getFrameTree`), normalizes it with priority-stratified
/// pruning, and updates the target-scoped `A11Y_TARGET_CACHE`.
pub(crate) type ScopedA11yFetchResult = (
    Arc<NormalizedA11ySnapshot>,
    u64,
    Option<Arc<NormalizedA11ySnapshot>>,
);

pub(crate) fn fetch_cdp_a11y_tree_scoped(
    conn: &mut CdpConnection,
    tid: &str,
    sid: &str,
    opts: &A11ySnapshotOptions,
    include_iframes: bool,
    cancel: Option<&CancellationToken>,
) -> Result<ScopedA11yFetchResult, String> {
    let _ = conn.send_cdp("Accessibility.enable", json!({}), Some(sid), Duration::from_secs(3), cancel);
    let main_raw = conn.send_cdp_raw_json(
        "Accessibility.getFullAXTree",
        json!({}),
        Some(sid),
        CDP_IO_TIMEOUT,
        cancel,
    )?;

    let mut child_frame_raws: Vec<(String, String)> = Vec::new();
    if include_iframes {
        if let Ok(ft) = conn.send_cdp("Page.getFrameTree", json!({}), Some(sid), Duration::from_secs(3), cancel) {
            let mut fids = Vec::new();
            if let Some(root_ft) = ft.get("frameTree") {
                collect_child_frame_ids(root_ft, &mut fids);
            }
            for fid in fids {
                if cancel.is_some_and(CancellationToken::is_cancelled) {
                    break;
                }
                if let Ok(sub_raw) = conn.send_cdp_raw_json(
                    "Accessibility.getFullAXTree",
                    json!({ "frameId": fid }),
                    Some(sid),
                    Duration::from_secs(3),
                    cancel,
                ) {
                    child_frame_raws.push((fid, sub_raw));
                }
            }
        }
    }

    let meta = eval_meta(
        conn,
        sid,
        "({ url: String(location.href || ''), title: String(document.title || '') })",
        cancel,
    )
    .unwrap_or_else(|_| json!({}));
    let url = meta.get("url").and_then(Value::as_str).unwrap_or("");
    let title = meta.get("title").and_then(Value::as_str).unwrap_or("");
    let snap = Arc::new(normalize_cdp_ax_tree_from_rpc_json(
        &main_raw,
        &child_frame_raws,
        url,
        title,
        opts,
    )?);
    let (epoch, prev) = cache_a11y_snapshot_arc(tid, Arc::clone(&snap));
    Ok((snap, epoch, prev))
}

/// Executes `a11y_tree` / `a11y_snapshot` over live CDP with optional landmark/depth scoping & OOPIF stitching.
pub(crate) fn execute_cdp_a11y_tree(
    conn: &mut CdpConnection,
    tid: &str,
    sid: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let opts = parse_snapshot_options(args, 160);
    let include_iframes = args
        .get("include_iframes")
        .or_else(|| args.get("includeIframes"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let format = args
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("both")
        .trim()
        .to_ascii_lowercase();
    let (snap, epoch, _) = fetch_cdp_a11y_tree_scoped(conn, tid, sid, &opts, include_iframes, cancel)?;
    let include_nodes = format != "aria_yaml" && format != "yaml";
    let mut out = json!({
        "backend": "chrome_cdp_accessibility",
        "action": "a11y_tree",
        "targetId": tid,
        "snapshotEpoch": epoch,
        "url": snap.url,
        "title": snap.title,
        "totalRawNodes": snap.total_raw_nodes,
        "retainedNodes": snap.retained_nodes,
        "interactiveCount": snap.interactive_count,
        "truncated": snap.truncated,
        "omittedByLandmark": snap.omitted_by_landmark,
        "frameCount": snap.frame_count,
        "activeModal": snap.active_modal,
        "focusedRef": snap.focused_ref,
        "discoveredShortcuts": snap.discovered_shortcuts,
        "landmarks": snap.landmarks,
        "headings": snap.headings,
        "skipLinks": snap.skip_links,
        "liveRegions": snap.live_regions,
        "validationErrors": snap.validation_errors,
        "ariaYaml": snap.aria_yaml,
    });
    if include_nodes {
        if let Some(obj) = out.as_object_mut() {
            obj.insert("nodes".into(), serde_json::to_value(&snap.nodes).unwrap_or_else(|_| json!([])));
        }
    }
    Ok(out)
}

/// Executes incremental `a11y_diff` over live CDP: compares fresh AXTree against the target's cached baseline.
pub(crate) fn execute_cdp_a11y_diff(
    conn: &mut CdpConnection,
    tid: &str,
    sid: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let opts = parse_snapshot_options(args, 220);
    let include_iframes = args.get("include_iframes").and_then(Value::as_bool).unwrap_or(true);
    let (curr, epoch, prev_opt) = fetch_cdp_a11y_tree_scoped(conn, tid, sid, &opts, include_iframes, cancel)?;
    let Some(prev) = prev_opt else {
        return Ok(json!({
            "backend": "chrome_cdp_accessibility",
            "action": "a11y_diff",
            "targetId": tid,
            "snapshotEpoch": epoch,
            "firstSnapshot": true,
            "url": curr.url,
            "title": curr.title,
            "retainedNodes": curr.retained_nodes,
            "activeModal": curr.active_modal,
            "validationErrors": curr.validation_errors,
            "ariaYaml": curr.aria_yaml
        }));
    };
    let diff = diff_a11y_snapshots(&prev, &curr);
    Ok(json!({
        "backend": "chrome_cdp_accessibility",
        "action": "a11y_diff",
        "targetId": tid,
        "snapshotEpoch": epoch,
        "firstSnapshot": false,
        "diff": diff
    }))
}

/// Executes WCAG 2.2 Operability & Agent-Readiness Audit (`a11y_audit`) over live CDP.
pub(crate) fn execute_cdp_a11y_audit(
    conn: &mut CdpConnection,
    tid: &str,
    sid: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let opts = parse_snapshot_options(args, 260);
    let include_iframes = args.get("include_iframes").and_then(Value::as_bool).unwrap_or(true);
    let (snap, epoch, _) = fetch_cdp_a11y_tree_scoped(conn, tid, sid, &opts, include_iframes, cancel)?;
    let report = audit_wcag_operability(&snap);
    Ok(json!({
        "backend": "chrome_cdp_accessibility",
        "action": "a11y_audit",
        "targetId": tid,
        "snapshotEpoch": epoch,
        "audit": report
    }))
}

/// Executes Playwright-style `a11y_query` / `find_by_role` over live CDP (with Blink-native
/// `Accessibility.queryAXTree` fast-path hint and self-healing `nearestCandidates` on 0 matches).
pub(crate) fn execute_cdp_a11y_query(
    conn: &mut CdpConnection,
    tid: &str,
    sid: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let opts = A11ySnapshotOptions { max_nodes: 400, include_yaml: false, ..Default::default() };
    let include_iframes = args.get("include_iframes").and_then(Value::as_bool).unwrap_or(true);
    let (snap, epoch, _) = fetch_cdp_a11y_tree_scoped(conn, tid, sid, &opts, include_iframes, cancel)?;
    let filter = A11yQueryFilter {
        role: args.get("role").and_then(Value::as_str).map(str::to_string),
        name: args.get("name").or_else(|| args.get("label")).and_then(Value::as_str).map(str::to_string),
        exact: args.get("exact").and_then(Value::as_bool).unwrap_or(false),
        landmark: args.get("landmark").and_then(Value::as_str).map(str::to_string),
        expanded: args.get("expanded").and_then(Value::as_bool),
        checked: args.get("checked").and_then(Value::as_bool),
        disabled: args.get("disabled").and_then(Value::as_bool),
        invalid: args.get("invalid").and_then(Value::as_bool),
        required: args.get("required").and_then(Value::as_bool),
        focused: args.get("focused").and_then(Value::as_bool),
        selected: args.get("selected").and_then(Value::as_bool),
        has_popup: args.get("has_popup").or_else(|| args.get("hasPopup")).and_then(Value::as_str).map(str::to_string),
        level: args.get("level").and_then(Value::as_u64).map(|l| l.clamp(1, 6) as u8),
        frame_id: args.get("frame_id").or_else(|| args.get("frameId")).and_then(Value::as_str).map(str::to_string),
        interactive_only: args.get("interactive_only").or_else(|| args.get("interactiveOnly")).and_then(Value::as_bool).unwrap_or(false),
        nth: args.get("nth").and_then(Value::as_u64).map(|n| n as usize),
        limit: args.get("limit").and_then(Value::as_u64).map(|n| n as usize),
    };
    let matches: Vec<Value> = query_a11y_nodes(&snap.nodes, &filter)
        .into_iter()
        .map(|n| json!({ "node": n, "actionability": diagnose_a11y_actionability(n) }))
        .collect();
    let nearest = if matches.is_empty() {
        suggest_nearest_a11y_candidates(
            &snap.nodes,
            filter.role.as_deref(),
            filter.name.as_deref(),
            filter.landmark.as_deref(),
            5,
        )
    } else {
        Vec::new()
    };
    Ok(json!({
        "backend": "chrome_cdp_accessibility",
        "action": "a11y_query",
        "targetId": tid,
        "snapshotEpoch": epoch,
        "url": snap.url,
        "matchCount": matches.len(),
        "matches": matches,
        "nearestCandidates": nearest
    }))
}

/// Executes `landmarks` (VoiceOver/NVDA structural map) or `jump_landmark` (1-shot scroll+focus / skip link).
pub(crate) fn execute_cdp_landmarks_or_jump(
    conn: &mut CdpConnection,
    tid: &str,
    sid: &str,
    action: &str,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    if action == "jump_landmark" {
        let lm = args.get("landmark").or_else(|| args.get("role")).and_then(Value::as_str);
        let heading = args.get("heading").and_then(Value::as_str);
        let name = args.get("name").or_else(|| args.get("label")).and_then(Value::as_str);
        let skip_link = args.get("skip_link").or_else(|| args.get("skipLink")).and_then(Value::as_bool).unwrap_or(false);
        let nth = args.get("nth").and_then(Value::as_u64).unwrap_or(0) as usize;
        let script = build_landmark_jump_script(lm, heading, name, skip_link, nth);
        let mut res = eval_meta(conn, sid, &script, cancel)?;
        if let Some(o) = res.as_object_mut() {
            o.insert("backend".into(), json!("chrome_cdp_accessibility"));
            o.insert("action".into(), json!("jump_landmark"));
            o.insert("targetId".into(), json!(tid));
        }
        return Ok(res);
    }
    let opts = A11ySnapshotOptions { max_nodes: 260, include_yaml: false, ..Default::default() };
    let (snap, epoch, _) = fetch_cdp_a11y_tree_scoped(conn, tid, sid, &opts, true, cancel)?;
    Ok(json!({
        "backend": "chrome_cdp_accessibility",
        "action": "landmarks",
        "targetId": tid,
        "snapshotEpoch": epoch,
        "url": snap.url,
        "title": snap.title,
        "activeModal": snap.active_modal,
        "focusedRef": snap.focused_ref,
        "landmarks": snap.landmarks,
        "headings": snap.headings,
        "skipLinks": snap.skip_links,
        "liveRegions": snap.live_regions,
        "validationErrors": snap.validation_errors,
        "discoveredShortcuts": snap.discovered_shortcuts
    }))
}

fn quad_center_and_bounds(quad: &[Value]) -> Option<(f64, f64, [f64; 4])> {
    if quad.len() < 8 {
        return None;
    }
    let xs = [
        quad[0].as_f64()?,
        quad[2].as_f64()?,
        quad[4].as_f64()?,
        quad[6].as_f64()?,
    ];
    let ys = [
        quad[1].as_f64()?,
        quad[3].as_f64()?,
        quad[5].as_f64()?,
        quad[7].as_f64()?,
    ];
    let min_x = xs.iter().copied().fold(f64::INFINITY, f64::min);
    let max_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let min_y = ys.iter().copied().fold(f64::INFINITY, f64::min);
    let max_y = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !min_x.is_finite() || !min_y.is_finite() || (max_x - min_x) < 1.0 || (max_y - min_y) < 1.0 {
        return None;
    }
    Some((
        ((min_x + max_x) * 0.5).round(),
        ((min_y + max_y) * 0.5).round(),
        [min_x.round(), min_y.round(), (max_x - min_x).round(), (max_y - min_y).round()],
    ))
}

fn describe_node_is_password(conn: &mut CdpConnection, sid: &str, backend_id: i64, cancel: Option<&CancellationToken>) -> bool {
    let Ok(desc) = conn.send_cdp("DOM.describeNode", json!({ "backendNodeId": backend_id }), Some(sid), Duration::from_secs(2), cancel) else {
        return false;
    };
    let Some(attrs) = desc.pointer("/node/attributes").and_then(Value::as_array) else {
        return false;
    };
    for pair in attrs.chunks(2) {
        if pair.len() == 2 {
            let k = pair[0].as_str().unwrap_or("");
            let v = pair[1].as_str().unwrap_or("");
            if k.eq_ignore_ascii_case("type") && v.eq_ignore_ascii_case("password") {
                return true;
            }
            if k.eq_ignore_ascii_case("autocomplete")
                && matches!(v.to_ascii_lowercase().as_str(), "current-password" | "new-password" | "one-time-code" | "cc-csc" | "cc-number")
            {
                return true;
            }
        }
    }
    false
}

/// Resolves an `a11y_ref` (`ax-14` / `@ax-14` / `e14`) or `backend_dom_node_id` directly through
/// CDP `DOM.scrollIntoViewIfNeeded`, `DOM.getContentQuads` -> `DOM.getBoxModel` -> `DOM.resolveNode`,
/// enforces target isolation, pre-flight actionability (`disabled`, `aria_busy`, `readonly`),
/// sensitive password propagation (`isPassword`), and optional `DOM.focus` for fill operations.
pub(crate) fn resolve_cdp_a11y_ref_center(
    conn: &mut CdpConnection,
    tid: &str,
    sid: &str,
    a11y_ref: Option<&str>,
    explicit_backend_id: Option<i64>,
    for_fill: bool,
    cancel: Option<&CancellationToken>,
) -> Result<(f64, f64, Value), String> {
    let norm_ref = a11y_ref.map(normalize_a11y_ref).filter(|s| !s.is_empty());
    let cached = norm_ref.as_deref().and_then(|r| lookup_cached_a11y_node_for_target(tid, r));
    if cached.is_none() && explicit_backend_id.is_none() {
        if let Some(ref r) = norm_ref {
            if a11y_ref_exists_in_other_target(tid, r) {
                return Err(format!(
                    "A11Y_REF_WRONG_TAB: '{r}' belongs to a different Chrome tab than active target '{tid}'; call browser_use(action='a11y_tree') on the active tab first."
                ));
            }
        }
    }
    let backend_id = explicit_backend_id
        .or_else(|| cached.as_ref().and_then(|n| n.backend_dom_node_id))
        .ok_or_else(|| {
            format!(
                "A11Y_REF_NOT_FOUND: '{}' has no cached backendDOMNodeId for tab '{tid}'; call browser_use(action='a11y_tree') first",
                norm_ref.as_deref().unwrap_or("")
            )
        })?;
    if let Some(ref node) = cached {
        if node.disabled {
            return Err(format!(
                "ELEMENT_DISABLED: '{}' ({}) is disabled in the accessibility tree.",
                node.name, node.role
            ));
        }
        if node.busy {
            return Err(format!(
                "ELEMENT_ARIA_BUSY: '{}' ({}) has aria-busy=true; wait_for(state='no_busy') before acting.",
                node.name, node.role
            ));
        }
        if for_fill && node.readonly {
            return Err(format!(
                "ELEMENT_READONLY: '{}' ({}) is read-only and cannot be filled.",
                node.name, node.role
            ));
        }
    }
    let _ = conn.send_cdp("DOM.enable", json!({}), Some(sid), Duration::from_secs(3), cancel);
    let _ = conn.send_cdp("DOM.scrollIntoViewIfNeeded", json!({ "backendNodeId": backend_id }), Some(sid), Duration::from_secs(4), cancel);
    if for_fill {
        let _ = conn.send_cdp("DOM.focus", json!({ "backendNodeId": backend_id }), Some(sid), Duration::from_secs(3), cancel);
    }

    // 3-tier geometry resolution: DOM.getContentQuads -> DOM.getBoxModel -> DOM.resolveNode + getBoundingClientRect()
    let geom = conn
        .send_cdp("DOM.getContentQuads", json!({ "backendNodeId": backend_id }), Some(sid), Duration::from_secs(3), cancel)
        .ok()
        .and_then(|v| v.pointer("/quads/0").and_then(Value::as_array).and_then(|q| quad_center_and_bounds(q)))
        .or_else(|| {
            conn.send_cdp("DOM.getBoxModel", json!({ "backendNodeId": backend_id }), Some(sid), Duration::from_secs(3), cancel)
                .ok()
                .and_then(|bm| {
                    bm.pointer("/model/border")
                        .or_else(|| bm.pointer("/model/content"))
                        .and_then(Value::as_array)
                        .and_then(|q| quad_center_and_bounds(q))
                })
        })
        .or_else(|| {
            let resolved = conn.send_cdp("DOM.resolveNode", json!({ "backendNodeId": backend_id }), Some(sid), Duration::from_secs(3), cancel).ok()?;
            let obj_id = resolved.pointer("/object/objectId").and_then(Value::as_str)?;
            let call = conn.send_cdp(
                "Runtime.callFunctionOn",
                json!({
                    "objectId": obj_id,
                    "functionDeclaration": "function(){ const r = this.getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; }",
                    "returnByValue": true
                }),
                Some(sid),
                Duration::from_secs(3),
                cancel,
            ).ok()?;
            let v = call.pointer("/result/value")?;
            let (x, y, w, h) = (v["x"].as_f64()?, v["y"].as_f64()?, v["w"].as_f64()?, v["h"].as_f64()?);
            if w < 1.0 || h < 1.0 { return None; }
            Some(((x + w * 0.5).round(), (y + h * 0.5).round(), [x.round(), y.round(), w.round(), h.round()]))
        });

    let Some((cx, cy, bounds)) = geom else {
        return Err(format!(
            "A11Y_REF_STALE: '{}' (backendNodeId={backend_id}) is detached or hidden in the live DOM; call browser_use(action='a11y_diff') or a11y_tree to refresh refs.",
            norm_ref.as_deref().unwrap_or("")
        ));
    };

    let is_sensitive = cached.as_ref().is_some_and(|n| n.sensitive)
        || describe_node_is_password(conn, sid, backend_id, cancel);
    let role = cached.as_ref().map(|n| n.role.as_str()).unwrap_or("element");
    let label = cached.as_ref().map(|n| n.name.as_str()).unwrap_or("");
    let meta = json!({
        "found": true,
        "source": "cdp_accessibility_tree",
        "a11yRef": norm_ref.unwrap_or_default(),
        "backendDOMNodeId": backend_id,
        "role": role,
        "label": label,
        "x": cx,
        "y": cy,
        "bounds": bounds,
        "isPassword": is_sensitive,
        "sensitive": is_sensitive
    });
    Ok((cx, cy, meta))
}
