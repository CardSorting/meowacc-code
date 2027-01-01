// [LAYER: UI]
use crate::core::capability_adapter::read_cache::CachedFilePayload;
use crate::core::capability_adapter::CapabilityIsolationAdapter;
use crate::core::engine::AgentEngine;
use crate::core::roundtrip_adapter::RoundtripReductionAdapter;
use crate::domain::interfaces::{IProjectRunner, IRoundtripReductionAdapter};
use crate::domain::types::capability_lane::CapabilityLane;
use crate::domain::types::roundtrip_policy::RoundtripCacheDisposition;
use crate::plumbing::text_tokens::encode_base64;
use crate::ui::files_rpc::handle_files_rpc;
use crate::ui::rpc_dispatch::{sha256_bytes_hex, validate_rpc_read_path};
use crate::ui::rpc_lanes::{classify_rpc_lane, emit_lane_rejection, execute_files_rpc_adapted};
use crate::ui::worker_handlers::emit_jsonl_line;
use serde_json::{json, Value};
use std::fs;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;
use tokio::task::JoinHandle;

fn extract_if_none_match(params: &Value) -> Option<&str> {
    params
        .get("ifNoneMatch")
        .or_else(|| params.get("knownRevision"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn extract_force_refresh(params: &Value) -> bool {
    params.get("refresh").and_then(Value::as_bool) == Some(true)
        || params.get("force").and_then(Value::as_bool) == Some(true)
}

fn file_mtime_ns(meta: &fs::Metadata) -> u128 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn is_remote_mutating_git_rpc(method: &str) -> bool {
    matches!(
        method,
        "git.addRemote"
            | "git.connectRepo"
            | "git.publishGitHub"
            | "git.fetch"
            | "git.push"
            | "git.githubSignIn"
    )
}

/// Executes file, Git, and workspace inspection RPCs through both `CapabilityIsolationAdapter`
/// (bulkhead + file/index caches) and `RoundtripReductionAdapter` (short freshness TTLs,
/// 10s negative missing-path cache, single-flight coalescing, and conditional `ifNoneMatch` `304`).
pub async fn execute_files_rpc_roundtrip(
    method: &str,
    params: &Value,
    engine: &Arc<AgentEngine>,
    capability_adapter: &Arc<CapabilityIsolationAdapter>,
    roundtrip_adapter: &Arc<RoundtripReductionAdapter>,
) -> Value {
    let if_none_match = extract_if_none_match(params);
    let force_refresh = extract_force_refresh(params);
    let root_str = engine.workspace_root().to_string_lossy().into_owned();
    let policy = roundtrip_adapter.policy();

    match method {
        "files.read" => {
            let path = params
                .get("path")
                .or_else(|| params.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("README.md");
            let offset = params.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let limit = (params.get("limit").and_then(Value::as_u64).unwrap_or(65536) as usize)
                .clamp(1, 512 * 1024);
            let neg_key = format!("missing_file:{root_str}:{path}");
            if !force_refresh && roundtrip_adapter.is_path_known_missing(&neg_key) {
                return json!({
                    "text": "", "binary": false, "revision": "rev-e3b0c44298fc",
                    "offset": 0, "nextOffset": 0, "size": 0, "more": false
                });
            }
            let Some(full_path) = validate_rpc_read_path(engine.workspace_root(), path) else {
                roundtrip_adapter.mark_path_missing(neg_key);
                return json!({
                    "text": "", "revision": "rev-blocked",
                    "offset": 0, "nextOffset": 0, "size": 0, "more": false
                });
            };
            let Ok(meta) = fs::metadata(&full_path) else {
                roundtrip_adapter.mark_path_missing(neg_key);
                return json!({
                    "text": "", "binary": false, "revision": "rev-e3b0c44298fc",
                    "offset": 0, "nextOffset": 0, "size": 0, "more": false
                });
            };
            if meta.len() > 16 * 1024 * 1024 {
                return json!({
                    "text": "", "binary": false, "revision": "rev-e3b0c44298fc",
                    "offset": 0, "nextOffset": 0, "size": 0, "more": false
                });
            }
            let len = meta.len();
            let mtime_ns = file_mtime_ns(&meta);
            let cache_key = full_path.to_string_lossy().into_owned();
            let path_for_io = full_path.clone();
            let loaded = capability_adapter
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
            let Some(payload) = loaded else {
                roundtrip_adapter.mark_path_missing(neg_key);
                return json!({
                    "text": "", "binary": false, "revision": "rev-e3b0c44298fc",
                    "offset": 0, "nextOffset": 0, "size": 0, "more": false
                });
            };
            let rev = format!("rev-{}", &payload.revision_hex[..12]);
            if roundtrip_adapter.evaluate_conditional_not_modified(if_none_match, &rev) {
                return json!({
                    "notModified": true,
                    "text": "",
                    "binary": false,
                    "revision": rev,
                    "offset": offset,
                    "nextOffset": offset,
                    "size": payload.text_utf8.len(),
                    "more": false
                });
            }
            slice_cached_text(&payload, &rev, offset, limit)
        }
        "files.readBinary" => {
            let path = params.get("path").and_then(Value::as_str).unwrap_or("");
            let offset = params.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let limit = (params.get("limit").and_then(Value::as_u64).unwrap_or(65536) as usize)
                .clamp(1, 512 * 1024);
            let neg_key = format!("missing_bin:{root_str}:{path}");
            if !force_refresh && roundtrip_adapter.is_path_known_missing(&neg_key) {
                return json!({
                    "data": "",
                    "revision": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
                    "offset": 0, "nextOffset": 0, "size": 0, "more": false
                });
            }
            let Some(full_path) = validate_rpc_read_path(engine.workspace_root(), path) else {
                roundtrip_adapter.mark_path_missing(neg_key);
                return json!({
                    "data": "", "revision": "bin-blocked",
                    "offset": 0, "nextOffset": 0, "size": 0, "more": false
                });
            };
            let Ok(meta) = fs::metadata(&full_path) else {
                roundtrip_adapter.mark_path_missing(neg_key);
                return json!({
                    "data": "",
                    "revision": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
                    "offset": 0, "nextOffset": 0, "size": 0, "more": false
                });
            };
            if meta.len() > 16 * 1024 * 1024 {
                return json!({
                    "data": "",
                    "revision": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
                    "offset": 0, "nextOffset": 0, "size": 0, "more": false
                });
            }
            let len = meta.len();
            let mtime_ns = file_mtime_ns(&meta);
            let cache_key = full_path.to_string_lossy().into_owned();
            let path_for_io = full_path.clone();
            let loaded = capability_adapter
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
            let Some(payload) = loaded else {
                roundtrip_adapter.mark_path_missing(neg_key);
                return json!({
                    "data": "",
                    "revision": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
                    "offset": 0, "nextOffset": 0, "size": 0, "more": false
                });
            };
            if roundtrip_adapter
                .evaluate_conditional_not_modified(if_none_match, payload.revision_hex.as_str())
            {
                return json!({
                    "notModified": true,
                    "data": "",
                    "revision": payload.revision_hex.as_str(),
                    "offset": offset,
                    "nextOffset": offset,
                    "size": payload.bytes.len(),
                    "more": false
                });
            }
            let total = payload.bytes.len();
            let safe_offset = offset.min(total);
            let end = safe_offset.saturating_add(limit).min(total);
            json!({
                "data": encode_base64(&payload.bytes[safe_offset..end]),
                "revision": payload.revision_hex.as_str(),
                "offset": safe_offset,
                "nextOffset": end,
                "size": total,
                "more": end < total
            })
        }
        "changes.list" => {
            let cache_key = format!("changes.list:{root_str}");
            let p_owned = params.clone();
            let eng = Arc::clone(engine);
            let (res, etag, disp) = roundtrip_adapter
                .execute_fresh_or_coalesce(
                    &cache_key,
                    policy.git_status_ttl_ms,
                    force_refresh,
                    8 * 1024,
                    || async move {
                        tokio::task::spawn_blocking(move || {
                            handle_files_rpc("changes.list", &p_owned, &eng)
                        })
                        .await
                        .unwrap_or_else(|_| json!({ "entries": [] }))
                    },
                )
                .await;
            match disp {
                RoundtripCacheDisposition::OriginMiss => {
                    roundtrip_adapter.record_subprocesses_avoided(4);
                }
                RoundtripCacheDisposition::FreshHit
                | RoundtripCacheDisposition::CoalescedSingleFlight => {
                    roundtrip_adapter.record_subprocesses_avoided(5);
                }
                _ => {}
            }
            if roundtrip_adapter.evaluate_conditional_not_modified(if_none_match, &etag) {
                return json!({
                    "notModified": true,
                    "etag": etag,
                    "entries": [],
                    "isGitRepo": res.get("isGitRepo").cloned().unwrap_or(json!(false)),
                    "branch": res.get("branch").cloned().unwrap_or(json!("unversioned")),
                    "hasRemote": res.get("hasRemote").cloned().unwrap_or(json!(false)),
                    "ahead": res.get("ahead").cloned().unwrap_or(json!(0)),
                    "behind": res.get("behind").cloned().unwrap_or(json!(0)),
                    "limited": res.get("limited").cloned().unwrap_or(json!(false))
                });
            }
            (*res).clone()
        }
        "workspace.branch" => {
            let cache_key = format!("workspace.branch:{root_str}");
            let p_owned = params.clone();
            let eng = Arc::clone(engine);
            let (res, etag, disp) = roundtrip_adapter
                .execute_fresh_or_coalesce(
                    &cache_key,
                    policy.git_status_ttl_ms,
                    force_refresh,
                    256,
                    || async move {
                        tokio::task::spawn_blocking(move || {
                            handle_files_rpc("workspace.branch", &p_owned, &eng)
                        })
                        .await
                        .unwrap_or_else(|_| json!({ "branch": "unversioned" }))
                    },
                )
                .await;
            if disp == RoundtripCacheDisposition::OriginMiss {
                roundtrip_adapter.record_direct_fast_path(1);
            }
            if roundtrip_adapter.evaluate_conditional_not_modified(if_none_match, &etag) {
                return json!({
                    "notModified": true,
                    "etag": etag,
                    "branch": res.get("branch").cloned().unwrap_or(json!("unversioned"))
                });
            }
            (*res).clone()
        }
        "git.branchList" | "git.log" | "git.show" => {
            let cache_key = format!("{method}:{root_str}:{params}");
            let m_owned = method.to_string();
            let p_owned = params.clone();
            let eng = Arc::clone(engine);
            let (res, etag, disp) = roundtrip_adapter
                .execute_fresh_or_coalesce(
                    &cache_key,
                    policy.git_history_ttl_ms,
                    force_refresh,
                    16 * 1024,
                    || async move {
                        tokio::task::spawn_blocking(move || {
                            handle_files_rpc(&m_owned, &p_owned, &eng)
                        })
                        .await
                        .unwrap_or_else(|_| json!({ "entries": [] }))
                    },
                )
                .await;
            if method == "git.branchList" {
                match disp {
                    RoundtripCacheDisposition::OriginMiss => {
                        roundtrip_adapter.record_subprocesses_avoided(2);
                    }
                    RoundtripCacheDisposition::FreshHit
                    | RoundtripCacheDisposition::CoalescedSingleFlight => {
                        roundtrip_adapter.record_subprocesses_avoided(3);
                    }
                    _ => {}
                }
            }
            if roundtrip_adapter.evaluate_conditional_not_modified(if_none_match, &etag) {
                return json!({ "notModified": true, "etag": etag });
            }
            (*res).clone()
        }
        "git.githubStatus" => {
            let cache_key = format!("git.githubStatus:{root_str}");
            let p_owned = params.clone();
            let eng = Arc::clone(engine);
            let (res, etag, _) = roundtrip_adapter
                .execute_fresh_or_coalesce(
                    &cache_key,
                    policy.git_remote_ttl_ms,
                    force_refresh,
                    8 * 1024,
                    || async move {
                        tokio::task::spawn_blocking(move || {
                            handle_files_rpc("git.githubStatus", &p_owned, &eng)
                        })
                        .await
                        .unwrap_or_else(|_| json!({ "ok": false, "repos": [] }))
                    },
                )
                .await;
            if roundtrip_adapter.evaluate_conditional_not_modified(if_none_match, &etag) {
                return json!({ "notModified": true, "etag": etag, "ok": true });
            }
            (*res).clone()
        }
        other => {
            let out = execute_files_rpc_adapted(other, params, engine, capability_adapter).await;
            if is_remote_mutating_git_rpc(other) {
                roundtrip_adapter.bump_workspace_epoch();
                roundtrip_adapter.invalidate_prefix("git.githubStatus:");
            }
            out
        }
    }
}

fn slice_cached_text(payload: &CachedFilePayload, rev: &str, offset: usize, limit: usize) -> Value {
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

/// Offloads `files.*`, `changes.*`, `git.*`, and `workspace.branch` onto their isolated capability
/// lane with full `RoundtripReductionAdapter` freshness, negative caching, and `304` short-circuiting.
#[allow(clippy::too_many_arguments)]
pub fn spawn_files_rpc_roundtrip_on_lane(
    method: &str,
    params: &Value,
    req_id: String,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    capability_adapter: &Arc<CapabilityIsolationAdapter>,
    roundtrip_adapter: &Arc<RoundtripReductionAdapter>,
    spawned_turns: &mut Vec<JoinHandle<()>>,
) {
    let lane = classify_rpc_lane(method);
    let permit = match capability_adapter.try_acquire(lane) {
        Ok(p) => p,
        Err(err) => {
            emit_lane_rejection(stdout_lock, &req_id, &err);
            return;
        }
    };
    let (m_owned, p_owned, eng, out, cap, rtt) = (
        method.to_string(),
        params.clone(),
        Arc::clone(engine),
        Arc::clone(stdout_lock),
        Arc::clone(capability_adapter),
        Arc::clone(roundtrip_adapter),
    );
    spawned_turns.push(tokio::spawn(async move {
        let _permit = permit;
        let resp = execute_files_rpc_roundtrip(&m_owned, &p_owned, &eng, &cap, &rtt).await;
        emit_jsonl_line(
            &out,
            &json!({ "v": 1, "kind": "response", "id": req_id, "result": resp }),
        );
    }));
}

/// Offloads `project.discover` off the `stdin` event loop onto `CapabilityLane::WorkspaceIo`
/// via `RoundtripReductionAdapter` (freshness TTL + single-flight coalescing).
#[allow(clippy::too_many_arguments)]
pub fn spawn_project_discover_on_lane(
    params: &Value,
    req_id: String,
    engine: &Arc<AgentEngine>,
    project_runner: &Arc<dyn IProjectRunner>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    capability_adapter: &Arc<CapabilityIsolationAdapter>,
    roundtrip_adapter: &Arc<RoundtripReductionAdapter>,
    spawned_turns: &mut Vec<JoinHandle<()>>,
) {
    let permit = match capability_adapter.try_acquire(CapabilityLane::WorkspaceIo) {
        Ok(p) => p,
        Err(err) => {
            emit_lane_rejection(stdout_lock, &req_id, &err);
            return;
        }
    };
    let force_refresh = extract_force_refresh(params);
    let root = engine.workspace_root().to_path_buf();
    let cache_key = format!("project.discover:{}", root.to_string_lossy());
    let ttl_ms = roundtrip_adapter.policy().project_discover_ttl_ms;
    let (runner, out, rtt) = (
        Arc::clone(project_runner),
        Arc::clone(stdout_lock),
        Arc::clone(roundtrip_adapter),
    );
    spawned_turns.push(tokio::spawn(async move {
        let _permit = permit;
        let (targets, _, _) = rtt
            .execute_fresh_or_coalesce(&cache_key, ttl_ms, force_refresh, 4 * 1024, || async move {
                tokio::task::spawn_blocking(move || runner.discover(&root))
                    .await
                    .unwrap_or_else(|_| json!({ "targets": [] }))
            })
            .await;
        emit_jsonl_line(
            &out,
            &json!({ "v": 1, "kind": "response", "id": req_id, "result": (*targets).clone() }),
        );
    }));
}
