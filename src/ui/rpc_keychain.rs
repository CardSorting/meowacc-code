// [LAYER: UI]
//! JSON-RPC dispatch for the Sovereign Agent Keychain (`keychain.*`).
//! Never returns secret plaintext in any response — ONLY blind shapes, handles, and lease metadata.

use crate::core::blind_desktop_delivery::{
    deliver_blind_document_upload_to_host, deliver_blind_fill_to_host,
};
use crate::core::engine::AgentEngine;
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::ui::worker_handlers::emit_jsonl_line;
use serde_json::{json, Value};
use std::io;
use std::sync::{Arc, Mutex};

fn ok_resp(out: &Arc<Mutex<io::Stdout>>, id: &str, result: Value) {
    emit_jsonl_line(
        out,
        &json!({ "v": 1, "kind": "response", "id": id, "result": result }),
    );
}

fn err_resp(out: &Arc<Mutex<io::Stdout>>, id: &str, message: &str) {
    emit_jsonl_line(
        out,
        &json!({
            "v": 1,
            "kind": "response",
            "id": id,
            "error": { "code": -32000, "message": message }
        }),
    );
}

/// Dispatches `keychain.*` blind secret-vault RPC methods. Returns `true` if handled.
pub(crate) fn dispatch_keychain_rpc(
    method: &str,
    params: &Value,
    req_id: &str,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
) -> bool {
    if method.starts_with("keychain.claim") && method != "keychain.claimReadiness" {
        return crate::ui::rpc_claim_touchless::dispatch_touchless_claim_rpc(
            method,
            params,
            req_id,
            engine,
            stdout_lock,
        );
    }
    let kc = &engine.tools.agent_keychain;
    match method {
        "keychain.status" => {
            ok_resp(
                stdout_lock,
                req_id,
                serde_json::to_value(kc.status()).unwrap_or(json!({})),
            );
            true
        }
        "keychain.list" => {
            let bot_filter = params
                .get("botId")
                .or_else(|| params.get("agentId"))
                .and_then(Value::as_str);
            ok_resp(
                stdout_lock,
                req_id,
                json!({
                    "shapes": kc.list_shapes(),
                    "leases": kc.list_leases(bot_filter),
                }),
            );
            true
        }
        "keychain.inspectShape" => {
            let target = params
                .get("handle")
                .or_else(|| params.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            match kc.inspect_shape(target) {
                Some(shape) => ok_resp(stdout_lock, req_id, json!({ "shape": shape })),
                None => err_resp(stdout_lock, req_id, "KEYCHAIN_SLOT_NOT_FOUND"),
            }
            true
        }
        "keychain.store" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let value = params.get("value").and_then(Value::as_str).unwrap_or("");
            let source_kind = params
                .get("sourceKind")
                .and_then(Value::as_str)
                .unwrap_or("user");
            let bot_id = params
                .get("botId")
                .and_then(Value::as_str)
                .unwrap_or("studio-main");
            let session_id = params
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or("default");
            let ttl_ms = params.get("ttlMs").and_then(Value::as_u64);
            let max_uses = params
                .get("maxUses")
                .and_then(Value::as_u64)
                .map(|v| v as u32);
            match kc.store_secret(name, source_kind, value, bot_id, session_id, ttl_ms, max_uses) {
                Ok((shape, lease)) => ok_resp(
                    stdout_lock,
                    req_id,
                    json!({
                        "shape": shape,
                        "lease": lease,
                        "note": "Secret sealed into compressed, fixed-bucket padded Encrypt-then-MAC envelope. Plaintext is never returned."
                    }),
                ),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.ingestEnv" => {
            let content = params.get("content").and_then(Value::as_str).unwrap_or("");
            let bot_id = params
                .get("botId")
                .and_then(Value::as_str)
                .unwrap_or("studio-main");
            let session_id = params
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or("default");
            let shapes = kc.ingest_env_content(content, bot_id, session_id);
            ok_resp(
                stdout_lock,
                req_id,
                json!({ "ingestedCount": shapes.len(), "shapes": shapes }),
            );
            true
        }
        "keychain.grantLease" => {
            let handle = params.get("handle").and_then(Value::as_str).unwrap_or("");
            let bot_id = params
                .get("botId")
                .and_then(Value::as_str)
                .unwrap_or("studio-main");
            let session_id = params
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or("default");
            let ttl_ms = params.get("ttlMs").and_then(Value::as_u64);
            let max_uses = params
                .get("maxUses")
                .and_then(Value::as_u64)
                .map(|v| v as u32);
            let targets = params
                .get("allowedTargets")
                .and_then(|v| serde_json::from_value::<Vec<String>>(v.clone()).ok())
                .unwrap_or_default();
            match kc.grant_lease(handle, bot_id, session_id, ttl_ms, max_uses, targets) {
                Ok(lease) => ok_resp(stdout_lock, req_id, json!({ "lease": lease })),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.revokeLease" => {
            let lease_id = params.get("leaseId").and_then(Value::as_str).unwrap_or("");
            let reason = params
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("Revoked by operator; master secret unchanged");
            let revoked = kc.revoke_lease(lease_id, reason);
            ok_resp(stdout_lock, req_id, json!({ "revoked": revoked, "leaseId": lease_id }));
            true
        }
        "keychain.expireSession" => {
            let session_id = params
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or("default");
            let expired = kc.expire_session_leases(session_id);
            ok_resp(
                stdout_lock,
                req_id,
                json!({
                    "sessionId": session_id,
                    "expiredLeases": expired,
                    "masterSecretsUnchanged": true
                }),
            );
            true
        }
        "keychain.deleteSecret" => {
            let handle = params.get("handle").and_then(Value::as_str).unwrap_or("");
            let deleted = kc.delete_master_secret(handle);
            ok_resp(stdout_lock, req_id, json!({ "deleted": deleted, "handle": handle }));
            true
        }
        "keychain.previewEnvMerge" | "keychain.mergeEnv" => {
            let rel_path = params
                .get("envPath")
                .or_else(|| params.get("path"))
                .and_then(Value::as_str)
                .unwrap_or(".env");
            let bot_id = params
                .get("botId")
                .and_then(Value::as_str)
                .unwrap_or("studio-main");
            let session_id = params
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or("default");
            let allow_overwrite = params
                .get("allowOverwriteExisting")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let update_example = params
                .get("updateEnvExample")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let handles: std::collections::BTreeMap<String, String> = params
                .get("handles")
                .or_else(|| params.get("entries"))
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let res = if method == "keychain.previewEnvMerge" {
                kc.preview_env_merge(
                    &engine.workspace_root,
                    rel_path,
                    &handles,
                    allow_overwrite,
                    bot_id,
                    session_id,
                )
            } else {
                kc.merge_handles_into_env(
                    &engine.workspace_root,
                    rel_path,
                    &handles,
                    allow_overwrite,
                    update_example,
                    bot_id,
                    session_id,
                )
            };
            match res {
                Ok(receipt) => ok_resp(
                    stdout_lock,
                    req_id,
                    serde_json::to_value(receipt).unwrap_or(json!({})),
                ),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.restoreEnvBackup" => {
            let rel_path = params
                .get("envPath")
                .or_else(|| params.get("path"))
                .and_then(Value::as_str)
                .unwrap_or(".env");
            let backup_id = params
                .get("backupId")
                .or_else(|| params.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("");
            match kc.restore_env_backup(&engine.workspace_root, rel_path, backup_id) {
                Ok(()) => ok_resp(
                    stdout_lock,
                    req_id,
                    json!({ "restored": true, "envPath": rel_path, "backupId": backup_id }),
                ),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.checkOrigin" => {
            let url = params.get("url").and_then(Value::as_str).unwrap_or("");
            match crate::core::agent_keychain::AgentKeychain::check_autofill_origin(url) {
                Ok(info) => ok_resp(stdout_lock, req_id, info),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.grantAutofill" => {
            let bot_id = params.get("botId").and_then(Value::as_str).unwrap_or("studio-main");
            let session_id = params.get("sessionId").and_then(Value::as_str).unwrap_or("default");
            let origin_url = params
                .get("allowedOriginUrl")
                .or_else(|| params.get("url"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let handles: Vec<String> = params
                .get("allowedHandles")
                .or_else(|| params.get("handles"))
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let purpose = params
                .get("purposeSummary")
                .or_else(|| params.get("purpose"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let ttl_ms = params.get("ttlMs").and_then(Value::as_u64);
            let max_fills = params.get("maxFills").and_then(Value::as_u64).map(|v| v as u32);
            match kc.grant_autofill(bot_id, session_id, origin_url, handles, purpose, ttl_ms, max_fills) {
                Ok(grant) => ok_resp(stdout_lock, req_id, json!({ "grant": grant })),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.listAutofillGrants" => {
            let bot_filter = params.get("botId").and_then(Value::as_str);
            ok_resp(stdout_lock, req_id, json!({ "grants": kc.list_autofill_grants(bot_filter) }));
            true
        }
        "keychain.revokeAutofillGrant" => {
            let grant_id = params.get("grantId").or_else(|| params.get("id")).and_then(Value::as_str).unwrap_or("");
            let reason = params.get("reason").and_then(Value::as_str).unwrap_or("Revoked by operator");
            let revoked = kc.revoke_autofill_grant(grant_id, reason);
            ok_resp(stdout_lock, req_id, json!({ "revoked": revoked, "grantId": grant_id }));
            true
        }
        "keychain.executeBlindFill" => {
            let grant_id = params.get("grantId").and_then(Value::as_str).unwrap_or("");
            let bot_id = params.get("botId").and_then(Value::as_str).unwrap_or("studio-main");
            let session_id = params.get("sessionId").and_then(Value::as_str).unwrap_or("default");
            let live_url = params.get("url").and_then(Value::as_str).unwrap_or("");
            let field = params.get("fieldPurpose").or_else(|| params.get("field")).and_then(Value::as_str).unwrap_or("");
            let handle = params.get("handle").and_then(Value::as_str).unwrap_or("");
            // Zero-immunity check: frozen/quarantined bots can NEVER execute blind form fills!
            if let Some(reason) = engine.tools.titan_firewall.is_bot_frozen(bot_id) {
                err_resp(stdout_lock, req_id, &format!("TITAN_BOT_FROZEN: {reason}"));
                return true;
            }
            if let Some(reason) = engine.tools.titan_firewall.is_bot_quarantined(bot_id) {
                err_resp(stdout_lock, req_id, &format!("TITAN_BOT_QUARANTINED: {reason}"));
                return true;
            }
            match kc.prepare_blind_autofill(grant_id, bot_id, session_id, live_url, field, handle) {
                Ok((mut receipt, secret_z)) => {
                    let bridge = lock_unpoison(&engine.tools.desktop_bridge).clone();
                    let selector = params
                        .get("selector")
                        .or_else(|| params.get("fieldSelector"))
                        .and_then(Value::as_str);
                    let dry_run = params.get("dryRun").and_then(Value::as_bool).unwrap_or(false);
                    match deliver_blind_fill_to_host(
                        bridge.as_ref(),
                        &mut receipt,
                        secret_z,
                        selector,
                        dry_run,
                        None,
                    ) {
                        Ok(val) => ok_resp(stdout_lock, req_id, val),
                        Err(msg) => err_resp(stdout_lock, req_id, &msg),
                    }
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.storeProfile" => {
            let bot_id = params.get("botId").and_then(Value::as_str).unwrap_or("studio-main");
            let session_id = params.get("sessionId").and_then(Value::as_str).unwrap_or("default");
            let Some(profile_obj) = params.get("profile").and_then(Value::as_object) else {
                err_resp(stdout_lock, req_id, "keychain.storeProfile requires 'profile' object");
                return true;
            };
            match kc.store_claim_profile(profile_obj, bot_id, session_id) {
                Ok(summary) => ok_resp(stdout_lock, req_id, summary),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.storeDocument" => {
            let bot_id = params.get("botId").and_then(Value::as_str).unwrap_or("studio-main");
            let session_id = params.get("sessionId").and_then(Value::as_str).unwrap_or("default");
            let name = params.get("name").and_then(Value::as_str).unwrap_or("document");
            let category = params.get("category").and_then(Value::as_str).unwrap_or("medical_record");
            let mime = params.get("mimeType").and_then(Value::as_str).unwrap_or("application/pdf");
            let content_b64 = params.get("contentBase64").and_then(Value::as_str).unwrap_or("");
            let content_text = params.get("contentText").and_then(Value::as_str);
            let bytes = if let Some(txt) = content_text {
                txt.as_bytes().to_vec()
            } else {
                decode_simple_b64(content_b64)
            };
            match kc.store_sensitive_document(name, category, mime, &bytes, bot_id, session_id) {
                Ok(shape) => ok_resp(stdout_lock, req_id, json!({ "shape": shape })),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.planFormFill" => {
            let origin_url = params.get("url").or_else(|| params.get("originUrl")).and_then(Value::as_str).unwrap_or("");
            let fields: Vec<crate::domain::types::claim_dossier_types::FormFieldSpec> = params
                .get("fields")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let buttons: Vec<String> = params
                .get("buttons")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            match kc.plan_blind_form_fill(origin_url, &fields, &buttons) {
                Ok(plan) => ok_resp(stdout_lock, req_id, serde_json::to_value(plan).unwrap_or(json!({}))),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "keychain.claimReadiness" => {
            let (checklist, pct) = kc.ssi_claim_readiness();
            ok_resp(
                stdout_lock,
                req_id,
                json!({ "ssiReadinessPct": pct, "checklist": checklist, "zeroPlaintextExposed": true }),
            );
            true
        }
        "keychain.stageDocumentUpload" => {
            let grant_id = params.get("grantId").and_then(Value::as_str).unwrap_or("");
            let bot_id = params.get("botId").and_then(Value::as_str).unwrap_or("studio-main");
            let session_id = params.get("sessionId").and_then(Value::as_str).unwrap_or("default");
            let live_url = params.get("url").and_then(Value::as_str).unwrap_or("");
            let field = params.get("fieldPurpose").or_else(|| params.get("field")).and_then(Value::as_str).unwrap_or("upload");
            let handle = params.get("handle").and_then(Value::as_str).unwrap_or("");
            if let Some(reason) = engine.tools.titan_firewall.is_bot_frozen(bot_id) {
                err_resp(stdout_lock, req_id, &format!("TITAN_BOT_FROZEN: {reason}"));
                return true;
            }
            if let Some(reason) = engine.tools.titan_firewall.is_bot_quarantined(bot_id) {
                err_resp(stdout_lock, req_id, &format!("TITAN_BOT_QUARANTINED: {reason}"));
                return true;
            }
            match kc.prepare_document_upload(grant_id, bot_id, session_id, live_url, field, handle) {
                Ok((mut receipt, doc_z)) => {
                    let bridge = lock_unpoison(&engine.tools.desktop_bridge).clone();
                    let selector = params
                        .get("selector")
                        .or_else(|| params.get("fieldSelector"))
                        .and_then(Value::as_str);
                    let filename = params
                        .get("filename")
                        .or_else(|| params.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or("document.pdf");
                    let mime_type = params
                        .get("mimeType")
                        .and_then(Value::as_str)
                        .unwrap_or("application/pdf");
                    let dry_run = params.get("dryRun").and_then(Value::as_bool).unwrap_or(false);
                    match deliver_blind_document_upload_to_host(
                        bridge.as_ref(),
                        &engine.workspace_root,
                        bot_id,
                        &mut receipt,
                        doc_z,
                        filename,
                        mime_type,
                        selector,
                        dry_run,
                        None,
                    ) {
                        Ok(val) => ok_resp(stdout_lock, req_id, val),
                        Err(msg) => err_resp(stdout_lock, req_id, &msg),
                    }
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        _ => false,
    }
}

fn decode_simple_b64(input: &str) -> Vec<u8> {
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.len() % 4 != 0 {
        return Vec::new();
    }
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for c in clean.chunks(4) {
        let (Some(a), Some(b)) = (val(c[0]), val(c[1])) else {
            return Vec::new();
        };
        out.push((a << 2) | (b >> 4));
        if c[2] != b'=' {
            let Some(cc) = val(c[2]) else {
                return Vec::new();
            };
            out.push((b << 4) | (cc >> 2));
            if c[3] != b'=' {
                let Some(d) = val(c[3]) else {
                    return Vec::new();
                };
                out.push((cc << 6) | d);
            }
        }
    }
    out
}
