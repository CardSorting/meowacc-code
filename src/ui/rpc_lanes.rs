// [LAYER: UI]
use crate::core::capability_adapter::read_cache::{CachedFilePayload, IndexedWorkspaceFile};
use crate::core::capability_adapter::CapabilityIsolationAdapter;
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::ICapabilityIsolationAdapter;
use crate::domain::types::capability_admission::CapabilityAdmissionError;
use crate::domain::types::capability_lane::CapabilityLane;
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::secret_redactor::SafetyPolicy;
use crate::plumbing::text_tokens::encode_base64;
use crate::ui::files_rpc::handle_files_rpc;
use crate::ui::rpc_dispatch::{
    build_spider_check_multi_response_with_engine, sha256_bytes_hex, validate_rpc_read_path,
};
use crate::ui::worker_handlers::{
    emit_jsonl_line, handle_posture_and_receipts_rpc, WorkerSharedState,
};
use serde_json::{json, Value};
use std::fs;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;
use tokio::task::JoinHandle;

/// Maps every stdio JSON-RPC method to its sovereign `CapabilityLane`.
pub fn classify_rpc_lane(method: &str) -> CapabilityLane {
    match method {
        "task.submit" | "swarm" | "flight" | "tick" | "chat" | "slash" => {
            CapabilityLane::TurnExecution
        }
        "models.list" | "models.select" | "models.discover" | "models.refresh" | "side.query"
        | "signIn" | "git.push" | "git.pull" | "git.fetch" | "git.sync" | "git.publishGitHub"
        | "git.githubStatus" | "git.githubSignIn" | "git.connectRepo" => {
            CapabilityLane::ExternalNetwork
        }
        "workspace.branch"
        | "files.list"
        | "files.search"
        | "files.read"
        | "files.readBinary"
        | "changes.list"
        | "changes.read"
        | "git.init"
        | "git.stage"
        | "git.unstage"
        | "git.commit"
        | "git.discard"
        | "git.generateCommitMessage"
        | "git.log"
        | "git.show"
        | "git.branchList"
        | "git.checkout"
        | "git.stash"
        | "git.stashPop"
        | "git.addRemote"
        | "spider.check"
        | "checkpoint.preview"
        | "checkpoint.restore"
        | "turn.undo"
        | "ci_gate.run"
        | "joy.check"
        | "joy.docsCheck"
        | "joy.trust"
        | "joy.pressure"
        | "joy.doctor"
        | "joy.init"
        | "joy.visual"
        | "joy.heal"
        | "joy.arch"
        | "joy.sweep"
        | "project.discover" => CapabilityLane::WorkspaceIo,
        "computer.action"
        | "computer.capture"
        | "computer.health"
        | "computer.observe"
        | "computer.interpret"
        | "computer.consult"
        | "computer.orchestrate"
        | "computer.patterns"
        | "browser.action"
        | "browser.snapshot"
        | "browser.navigate"
        | "spatial.ground"
        | "spatial.execute"
        | "spatial.health"
        | "spatial.query"
        | "skills.dag"
        | "skills.forge"
        | "skills.lint"
        | "soul.status" => CapabilityLane::Automation,
        _ => CapabilityLane::Control,
    }
}

/// Returns true for workspace RPCs that modify files or VCS state on disk.
pub fn is_workspace_mutating_rpc(method: &str) -> bool {
    matches!(
        method,
        "git.init"
            | "git.stage"
            | "git.unstage"
            | "git.commit"
            | "git.discard"
            | "git.pull"
            | "git.sync"
            | "git.checkout"
            | "git.stash"
            | "git.stashPop"
            | "checkpoint.restore"
            | "turn.undo"
            | "joy.heal"
            | "joy.visual"
            | "joy.init"
    )
}

pub fn emit_lane_rejection(
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    req_id: &str,
    err: &CapabilityAdmissionError,
) {
    emit_jsonl_line(
        stdout_lock,
        &json!({
            "v": 1,
            "kind": "response",
            "id": req_id,
            "error": {
                "code": err.code(),
                "lane": err.lane().as_str(),
                "retryAfterMs": err.retry_after_ms(),
                "message": err.message()
            }
        }),
    );
}

fn file_mtime_ns(meta: &fs::Metadata) -> u128 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn paginate_cached_text(
    payload: &CachedFilePayload,
    rev_prefix: &str,
    offset: usize,
    limit: usize,
) -> Value {
    // Zero-copy slice directly on pre-validated `Arc<str>` (eliminates O(file_len) UTF-8 rescan per page!).
    let text = payload.text_utf8.as_ref();
    let total = text.len();
    let mut safe_offset = offset.min(total);
    while safe_offset > 0 && !text.is_char_boundary(safe_offset) {
        safe_offset -= 1;
    }
    let mut end = safe_offset.saturating_add(limit).min(total);
    while end > safe_offset && !text.is_char_boundary(end) {
        end -= 1;
    }
    if end == safe_offset && safe_offset < total {
        end = safe_offset + 1;
        while end < total && !text.is_char_boundary(end) {
            end += 1;
        }
    }
    let rev = format!("{rev_prefix}-{}", &payload.revision_hex[..12]);
    json!({
        "text": &text[safe_offset..end],
        "binary": false,
        "revision": rev,
        "offset": safe_offset,
        "nextOffset": end,
        "size": total,
        "more": end < total
    })
}

fn collect_indexed_files(
    root: &Path,
    dir: &Path,
    out: &mut Vec<IndexedWorkspaceFile>,
    depth: usize,
) {
    if depth > 6 || out.len() >= 1_000 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        if out.len() >= 1_000 {
            break;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if matches!(
            name.as_str(),
            ".git" | "target" | ".build" | "node_modules" | ".DS_Store"
        ) {
            continue;
        }
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() || SafetyPolicy::check_path(&path).is_err() {
            continue;
        }
        if ft.is_dir() {
            collect_indexed_files(root, &path, out, depth + 1);
        } else if let Ok(rel) = path.strip_prefix(root) {
            let rel_path = rel.to_string_lossy().into_owned();
            let rel_lower = rel_path.to_lowercase();
            let name_lower = name.to_lowercase();
            out.push(IndexedWorkspaceFile {
                rel_path,
                rel_lower,
                name,
                name_lower,
            });
        }
    }
}

fn filter_indexed_search(index: &[IndexedWorkspaceFile], query: &str) -> Value {
    let terms: Vec<&str> = query.split_whitespace().collect();
    let mut matched: Vec<(i32, usize)> = Vec::new();
    for (idx, item) in index.iter().enumerate() {
        let ok = terms.is_empty() || terms.iter().all(|t| item.rel_lower.contains(t));
        if ok {
            let score = if query.is_empty() {
                0
            } else if item.name_lower == query {
                1000
            } else if item.name_lower.starts_with(query) {
                600
            } else if item.name_lower.contains(query) {
                300
            } else if item.rel_lower.contains(query) {
                150
            } else {
                50
            };
            matched.push((score, idx));
        }
    }
    matched.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| index[a.1].rel_path.len().cmp(&index[b.1].rel_path.len()))
            .then_with(|| index[a.1].rel_path.cmp(&index[b.1].rel_path))
    });
    let total_matched = matched.len();
    let entries: Vec<Value> = matched
        .into_iter()
        .take(60)
        .map(|(_, i)| {
            let f = &index[i];
            json!({ "path": f.rel_path, "name": f.name, "type": "file" })
        })
        .collect();
    json!({
        "entries": entries,
        "matched": total_matched,
        "more": total_matched > 60,
        "scanLimited": false,
        "scope": "workspace"
    })
}

/// Executes `files.*`, `changes.*`, `git.*`, and `workspace.branch` RPCs through the
/// `CapabilityIsolationAdapter`:
/// - `files.read` / `files.readBinary`: stat-verified L1 raw-bytes + SHA-256 cache (zero re-read/re-hash across pages!)
/// - `files.search` / `files.list`: epoch-coherent L1 query cache + async single-flight coalescing (`N -> 1`)
/// - All disk/git operations offloaded onto `tokio::task::spawn_blocking`
pub async fn execute_files_rpc_adapted(
    method: &str,
    params: &Value,
    engine: &Arc<AgentEngine>,
    adapter: &Arc<CapabilityIsolationAdapter>,
) -> Value {
    match method {
        "files.read" => {
            let path = params
                .get("path")
                .or_else(|| params.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("README.md");
            let offset = params.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let limit = (params
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(65536) as usize)
                .clamp(1, 512 * 1024);
            let Some(full_path) = validate_rpc_read_path(engine.workspace_root(), path) else {
                return json!({ "text": "", "revision": "rev-blocked", "offset": 0, "nextOffset": 0, "size": 0, "more": false });
            };
            let Ok(meta) = fs::metadata(&full_path) else {
                return json!({ "text": "", "binary": false, "revision": "rev-e3b0c44298fc", "offset": 0, "nextOffset": 0, "size": 0, "more": false });
            };
            if meta.len() > 16 * 1024 * 1024 {
                return json!({ "text": "", "binary": false, "revision": "rev-e3b0c44298fc", "offset": 0, "nextOffset": 0, "size": 0, "more": false });
            }
            let len = meta.len();
            let mtime_ns = file_mtime_ns(&meta);
            let cache_key = full_path.to_string_lossy().into_owned();
            let path_for_io = full_path.clone();
            let loaded = adapter
                .load_file_cached(&cache_key, len, mtime_ns, || async move {
                    tokio::task::spawn_blocking(move || {
                        let bytes = fs::read(&path_for_io).ok()?;
                        let rev = sha256_bytes_hex(&bytes);
                        Some(CachedFilePayload::from_bytes(bytes, rev, mtime_ns, len))
                    })
                    .await
                    .ok()
                    .flatten()
                })
                .await;
            if let Some(payload) = loaded {
                paginate_cached_text(&payload, "rev", offset, limit)
            } else {
                json!({ "text": "", "binary": false, "revision": "rev-e3b0c44298fc", "offset": 0, "nextOffset": 0, "size": 0, "more": false })
            }
        }
        "files.readBinary" => {
            let path = params.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let offset = params.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let limit = (params
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(65536) as usize)
                .clamp(1, 512 * 1024);
            let Some(full_path) = validate_rpc_read_path(engine.workspace_root(), path) else {
                return json!({ "data": "", "revision": "bin-blocked", "offset": 0, "nextOffset": 0, "size": 0, "more": false });
            };
            let Ok(meta) = fs::metadata(&full_path) else {
                return json!({ "data": "", "revision": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "offset": 0, "nextOffset": 0, "size": 0, "more": false });
            };
            if meta.len() > 16 * 1024 * 1024 {
                return json!({ "data": "", "revision": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "offset": 0, "nextOffset": 0, "size": 0, "more": false });
            }
            let len = meta.len();
            let mtime_ns = file_mtime_ns(&meta);
            let cache_key = full_path.to_string_lossy().into_owned();
            let path_for_io = full_path.clone();
            let loaded = adapter
                .load_file_cached(&cache_key, len, mtime_ns, || async move {
                    tokio::task::spawn_blocking(move || {
                        let bytes = fs::read(&path_for_io).ok()?;
                        let rev = sha256_bytes_hex(&bytes);
                        Some(CachedFilePayload::from_bytes(bytes, rev, mtime_ns, len))
                    })
                    .await
                    .ok()
                    .flatten()
                })
                .await;
            if let Some(payload) = loaded {
                let total = payload.bytes.len();
                let safe_offset = offset.min(total);
                let end = safe_offset.saturating_add(limit).min(total);
                let b64 = encode_base64(&payload.bytes[safe_offset..end]);
                json!({
                    "data": b64,
                    "revision": payload.revision_hex.as_str(),
                    "offset": safe_offset,
                    "nextOffset": end,
                    "size": total,
                    "more": end < total
                })
            } else {
                json!({ "data": "", "revision": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "offset": 0, "nextOffset": 0, "size": 0, "more": false })
            }
        }
        "files.search" => {
            let query = params
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_lowercase();
            let root_key = engine.workspace_root().to_string_lossy().into_owned();
            let cache_key = format!("files.search:{root_key}:{query}");
            let root_path = engine.workspace_root().to_path_buf();
            let ad = Arc::clone(adapter);
            let res = adapter
                .execute_cached_query(&cache_key, 8 * 1024, || async move {
                    let index = ad
                        .get_or_build_file_index(&root_key, || async move {
                            tokio::task::spawn_blocking(move || {
                                let mut out = Vec::new();
                                collect_indexed_files(&root_path, &root_path, &mut out, 0);
                                out
                            })
                            .await
                            .unwrap_or_default()
                        })
                        .await;
                    filter_indexed_search(&index, &query)
                })
                .await;
            (*res).clone()
        }
        "files.list" => {
            let cache_key = format!(
                "files.list:{}:{}",
                engine.workspace_root().to_string_lossy(),
                params
            );
            let p_owned = params.clone();
            let eng = Arc::clone(engine);
            let res = adapter
                .execute_cached_query(&cache_key, 8 * 1024, || async move {
                    tokio::task::spawn_blocking(move || {
                        handle_files_rpc("files.list", &p_owned, &eng)
                    })
                    .await
                    .unwrap_or_else(|_| json!({ "entries": [] }))
                })
                .await;
            (*res).clone()
        }
        other => {
            let m_owned = other.to_string();
            let p_owned = params.clone();
            let eng = Arc::clone(engine);
            let out =
                tokio::task::spawn_blocking(move || handle_files_rpc(&m_owned, &p_owned, &eng))
                    .await
                    .unwrap_or_else(|_| json!({ "entries": [] }));
            if is_workspace_mutating_rpc(other) {
                adapter.bump_workspace_epoch();
            }
            out
        }
    }
}

/// Executes `spider.check` through the disk-freshness-verified L1 query cache + single-flight + `spawn_blocking`.
pub async fn execute_spider_check_adapted(
    paths: Vec<String>,
    engine: &Arc<AgentEngine>,
    adapter: &Arc<CapabilityIsolationAdapter>,
) -> Value {
    let eng_for_fresh = Arc::clone(engine);
    let fresh_on_disk =
        tokio::task::spawn_blocking(move || eng_for_fresh.is_workspace_contents_fresh())
            .await
            .unwrap_or(false);
    if !fresh_on_disk {
        adapter.bump_workspace_epoch();
    }
    let cache_key = format!(
        "spider.check:{}:{}",
        engine.workspace_root().to_string_lossy(),
        paths.join("|")
    );
    let root = engine.workspace_root().to_path_buf();
    let eng_for_warm = Arc::clone(engine);
    let joy = engine.joy_engine();
    let res = adapter
        .execute_cached_query(&cache_key, 4 * 1024, || async move {
            tokio::task::spawn_blocking(move || {
                eng_for_warm.warm_workspace_index();
                build_spider_check_multi_response_with_engine(&root, &paths, joy.as_ref())
            })
            .await
            .unwrap_or_else(|_| json!({ "findings": [] }))
        })
        .await;
    (*res).clone()
}

/// Offloads `spider.check` onto `WorkspaceIo` via the epoch-coherent cache.
pub fn spawn_spider_check_on_lane(
    params: &Value,
    req_id: String,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    adapter: &Arc<CapabilityIsolationAdapter>,
    spawned_turns: &mut Vec<JoinHandle<()>>,
) {
    let permit = match adapter.try_acquire(CapabilityLane::WorkspaceIo) {
        Ok(p) => p,
        Err(err) => {
            emit_lane_rejection(stdout_lock, &req_id, &err);
            return;
        }
    };
    let mut paths: Vec<String> = params
        .get("paths")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    if paths.is_empty() {
        if let Some(f) = params
            .get("file")
            .or_else(|| params.get("path"))
            .and_then(|v| v.as_str())
        {
            paths.push(f.to_string());
        }
    }
    let (eng, out, cap) = (
        Arc::clone(engine),
        Arc::clone(stdout_lock),
        Arc::clone(adapter),
    );
    spawned_turns.push(tokio::spawn(async move {
        let _permit = permit;
        let res = execute_spider_check_adapted(paths, &eng, &cap).await;
        emit_jsonl_line(
            &out,
            &json!({ "v": 1, "kind": "response", "id": req_id, "result": res }),
        );
    }));
}

/// Offloads `files.*`, `changes.*`, `git.*`, or `workspace.branch` onto its isolated capability lane.
#[allow(clippy::too_many_arguments)]
pub fn spawn_files_rpc_on_lane(
    method: &str,
    params: &Value,
    req_id: String,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    adapter: &Arc<CapabilityIsolationAdapter>,
    spawned_turns: &mut Vec<JoinHandle<()>>,
) {
    let lane = classify_rpc_lane(method);
    let permit = match adapter.try_acquire(lane) {
        Ok(p) => p,
        Err(err) => {
            emit_lane_rejection(stdout_lock, &req_id, &err);
            return;
        }
    };
    let (m_owned, p_owned, eng, out, cap) = (
        method.to_string(),
        params.clone(),
        Arc::clone(engine),
        Arc::clone(stdout_lock),
        Arc::clone(adapter),
    );
    spawned_turns.push(tokio::spawn(async move {
        let _permit = permit;
        let resp = execute_files_rpc_adapted(&m_owned, &p_owned, &eng, &cap).await;
        emit_jsonl_line(
            &out,
            &json!({ "v": 1, "kind": "response", "id": req_id, "result": resp }),
        );
    }));
}

/// Offloads `turn.undo` onto `WorkspaceIo` and bumps workspace epoch on completion.
pub fn spawn_turn_undo_on_lane(
    params: &Value,
    req_id: String,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    adapter: &Arc<CapabilityIsolationAdapter>,
    spawned_turns: &mut Vec<JoinHandle<()>>,
) {
    let permit = match adapter.try_acquire(CapabilityLane::WorkspaceIo) {
        Ok(p) => p,
        Err(err) => {
            emit_lane_rejection(stdout_lock, &req_id, &err);
            return;
        }
    };
    let (eng, out, cap, p_clone) = (
        Arc::clone(engine),
        Arc::clone(stdout_lock),
        Arc::clone(adapter),
        params.clone(),
    );
    spawned_turns.push(tokio::spawn(async move {
        let _permit = permit;
        let res = tokio::task::spawn_blocking(move || {
            handle_posture_and_receipts_rpc("turn.undo", &p_clone, &eng)
        })
        .await
        .unwrap_or_else(|e| json!({ "restoredCount": 0, "error": e.to_string() }));
        cap.bump_workspace_epoch();
        emit_jsonl_line(
            &out,
            &json!({ "v": 1, "kind": "response", "id": req_id, "result": res }),
        );
    }));
}

/// Offloads `checkpoint.preview` onto `WorkspaceIo`.
pub fn spawn_checkpoint_preview_on_lane(
    cid: String,
    req_id: String,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    adapter: &Arc<CapabilityIsolationAdapter>,
    spawned_turns: &mut Vec<JoinHandle<()>>,
) {
    let permit = match adapter.try_acquire(CapabilityLane::WorkspaceIo) {
        Ok(p) => p,
        Err(err) => {
            emit_lane_rejection(stdout_lock, &req_id, &err);
            return;
        }
    };
    let (eng, out) = (Arc::clone(engine), Arc::clone(stdout_lock));
    spawned_turns.push(tokio::spawn(async move {
        let _permit = permit;
        let (cid_ret, changes, diff_text) = tokio::task::spawn_blocking(move || {
            let cas_id = eng
                .cas_snapshot_id_for_game_snapshot(&cid)
                .unwrap_or_else(|| cid.clone());
            let (changes, diff_text) = eng.cas_diff_between(&cas_id, None).unwrap_or_default();
            (cid, changes, diff_text)
        })
        .await
        .unwrap_or_default();
        let total = changes.len();
        emit_jsonl_line(
            &out,
            &json!({
                "v": 1, "kind": "response", "id": req_id,
                "result": { "token": format!("tok-{cid_ret}"), "changes": changes, "diff": diff_text, "total": total, "scope": "workspace" }
            }),
        );
    }));
}

/// Offloads `checkpoint.restore` onto `WorkspaceIo` and bumps workspace epoch on success.
#[allow(clippy::too_many_arguments)]
pub fn spawn_checkpoint_restore_on_lane(
    cid: String,
    req_id: String,
    engine: &Arc<AgentEngine>,
    state: &Arc<Mutex<WorkerSharedState>>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    adapter: &Arc<CapabilityIsolationAdapter>,
    spawned_turns: &mut Vec<JoinHandle<()>>,
) {
    let permit = match adapter.try_acquire(CapabilityLane::WorkspaceIo) {
        Ok(p) => p,
        Err(err) => {
            emit_lane_rejection(stdout_lock, &req_id, &err);
            return;
        }
    };
    let (eng, st, out, cap) = (
        Arc::clone(engine),
        Arc::clone(state),
        Arc::clone(stdout_lock),
        Arc::clone(adapter),
    );
    spawned_turns.push(tokio::spawn(async move {
        let _permit = permit;
        let res = tokio::task::spawn_blocking(move || {
            let snaps = eng.snapshots_list();
            if let Some(idx) = snaps.iter().position(|s| s.snapshot_id == cid) {
                eng.rewind_to_snapshot(idx).map(|_| true)
            } else {
                Ok(false)
            }
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        match res {
            Ok(true) => {
                cap.bump_workspace_epoch();
                let conv = lock_unpoison(&st).current_conversation.clone();
                emit_jsonl_line(&out, &json!({ "v": 1, "kind": "response", "id": req_id, "result": { "conversation": conv } }));
            }
            Ok(false) => {
                emit_jsonl_line(&out, &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": "NOT_FOUND", "message": "Checkpoint not found" } }));
            }
            Err(e) => {
                emit_jsonl_line(&out, &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": "REWIND_FAILED", "message": e } }));
            }
        }
    }));
}
