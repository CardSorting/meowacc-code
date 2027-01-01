// [LAYER: CORE]
//! Host desktop/browser driver delivery for blind Keychain autofill and ephemeral document uploads.
//! - Routes validated `BlindFillReceipt` payloads through `IDesktopBridge` (`type_blind_secret` /
//!   `attach_staged_document`) so plaintext values are NEVER returned over JSON-RPC or to the LLM.
//! - Fails closed with `HOST_DESKTOP_BRIDGE_DISCONNECTED` unless `dry_run == true` is explicitly set.
//! - Scrubs accidental secret/PII echoes from both `payload` and `error` returned by the host driver.
//! - Stages document uploads inside the bot's padded-room `rootfs/tmp/` as POSIX `0600` files wrapped
//!   in an RAII [`ShreddingTempFileGuard`] that overwrites with zeros, syncs, and unlinks on drop.

use crate::core::agent_keychain::AgentKeychain;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::IDesktopBridge;
use crate::domain::types::autofill_grant_types::BlindFillReceipt;
use crate::domain::types::overlay_types::DesktopBridgeRequest;
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::pii_and_env_merge::{scrub_high_confidence_pii, scrub_reflections_borrowed};
use crate::plumbing::secret_envelope::ZeroizingSecretBytes;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

static BLIND_DELIVERY_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_delivery_request_id(prefix: &str) -> String {
    let seq = BLIND_DELIVERY_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{seq}", now_ms())
}

/// RAII guard guaranteeing that any staged `0600` ephemeral upload file is overwritten with zeros,
/// flushed, and unlinked as soon as the host driver call completes (success, error, timeout, or panic).
struct ShreddingTempFileGuard(PathBuf);

impl Drop for ShreddingTempFileGuard {
    fn drop(&mut self) {
        core_runtime().shred_and_remove_file(&self.0);
    }
}

fn scrub_json_value_strings(value: &mut Value, secrets: &[(&str, &str, &str)]) {
    match value {
        Value::String(s) => {
            let mut cleaned = if secrets.is_empty() {
                s.clone()
            } else {
                scrub_reflections_borrowed(s, secrets)
            };
            cleaned = scrub_high_confidence_pii(&cleaned).0;
            *s = cleaned;
        }
        Value::Array(items) => {
            for item in items.iter_mut() {
                scrub_json_value_strings(item, secrets);
            }
        }
        Value::Object(map) => {
            for val in map.values_mut() {
                scrub_json_value_strings(val, secrets);
            }
        }
        _ => {}
    }
}

fn receipt_to_json_with_meta(
    receipt: &BlindFillReceipt,
    delivery_status: &str,
    driver_ack: Option<Value>,
    extra_fields: &[(&str, Value)],
) -> Value {
    let mut val = serde_json::to_value(receipt).unwrap_or_else(|_| json!({}));
    if let Some(obj) = val.as_object_mut() {
        obj.insert("deliveryStatus".to_string(), json!(delivery_status));
        obj.insert("zeroPlaintextExposed".to_string(), json!(true));
        if let Some(ack) = driver_ack {
            obj.insert("driverAck".to_string(), ack);
        }
        for (k, v) in extra_fields {
            obj.insert((*k).to_string(), v.clone());
        }
    }
    val
}

/// Delivers a blind secret value to the connected native host desktop/browser driver via
/// `IDesktopBridge::execute_native` (`action: "type_blind_secret"`).
///
/// Fails closed when no desktop bridge is connected unless `dry_run == true`.
/// Always drops/zeroizes `secret_z` before returning and scrubs accidental echoes from driver output.
#[allow(clippy::too_many_arguments)]
pub fn deliver_blind_fill_to_host(
    bridge: Option<&Arc<dyn IDesktopBridge>>,
    receipt: &mut BlindFillReceipt,
    secret_z: ZeroizingSecretBytes,
    field_selector: Option<&str>,
    dry_run: bool,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    if dry_run {
        drop(secret_z);
        return Ok(receipt_to_json_with_meta(
            receipt,
            "dry_run_validated_no_host_bridge",
            None,
            &[],
        ));
    }

    let Some(b) = bridge.filter(|b| b.is_connected()) else {
        drop(secret_z);
        return Err(
            "HOST_DESKTOP_BRIDGE_DISCONNECTED: Connect a native host desktop/browser driver or pass dryRun=true."
                .to_string(),
        );
    };

    let secret_str = match secret_z.as_utf8() {
        Ok(s) => s,
        Err(e) => {
            drop(secret_z);
            return Err(e.to_string());
        }
    };

    let req = DesktopBridgeRequest {
        request_id: next_delivery_request_id("blind-fill"),
        action: "type_blind_secret".to_string(),
        params: json!({
            "urlHost": receipt.canonical_host,
            "fieldPurpose": receipt.field_purpose,
            "selector": field_selector.unwrap_or(""),
            "text": secret_str,
            "blindKeychainFill": true,
            "submitForbidden": true,
        }),
        timeout_ms: 10_000,
        exclude_overlay_self: true,
        gui_lock_token: None,
        fencing_epoch: None,
    };

    let scrub_targets = [(
        receipt.handle.as_str(),
        receipt.format_kind.as_str(),
        secret_str,
    )];
    let exec_res = b.execute_native(req, cancel);

    match exec_res {
        Ok(mut resp) => {
            if !resp.ok {
                let raw_err = resp
                    .error
                    .as_deref()
                    .unwrap_or("Host desktop driver rejected blind fill");
                let cleaned = scrub_high_confidence_pii(&scrub_reflections_borrowed(
                    raw_err,
                    &scrub_targets,
                ))
                .0;
                drop(secret_z);
                return Err(format!("HOST_DESKTOP_DRIVER_ERROR: {cleaned}"));
            }
            scrub_json_value_strings(&mut resp.payload, &scrub_targets);
            receipt.zero_plaintext_exposed = true;
            let ack = json!({
                "requestId": resp.request_id,
                "durationMs": resp.duration_ms,
                "observedApp": resp.observed_app,
                "observedWindow": resp.observed_window,
                "payload": resp.payload,
            });
            drop(secret_z);
            Ok(receipt_to_json_with_meta(
                receipt,
                "delivered_to_host_driver",
                Some(ack),
                &[],
            ))
        }
        Err(raw_err) => {
            let cleaned = scrub_high_confidence_pii(&scrub_reflections_borrowed(
                &raw_err,
                &scrub_targets,
            ))
            .0;
            drop(secret_z);
            Err(format!("HOST_DESKTOP_DRIVER_ERROR: {cleaned}"))
        }
    }
}

/// Stages decrypted document bytes into a `0600` ephemeral file inside the bot's padded-room
/// `rootfs/tmp/`, dispatches `attach_staged_document` through `IDesktopBridge`, and unconditionally
/// shreds & removes the staged file before returning.
#[allow(clippy::too_many_arguments)]
pub fn deliver_blind_document_upload_to_host(
    bridge: Option<&Arc<dyn IDesktopBridge>>,
    workspace_root: &Path,
    bot_id: &str,
    receipt: &mut BlindFillReceipt,
    doc_bytes_z: ZeroizingSecretBytes,
    filename: &str,
    mime_type: &str,
    field_selector: Option<&str>,
    dry_run: bool,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    if dry_run {
        drop(doc_bytes_z);
        return Ok(receipt_to_json_with_meta(
            receipt,
            "dry_run_validated_no_host_bridge",
            None,
            &[("stagedFileShredded", json!(false))],
        ));
    }

    let Some(b) = bridge.filter(|b| b.is_connected()) else {
        drop(doc_bytes_z);
        return Err(
            "HOST_DESKTOP_BRIDGE_DISCONNECTED: Connect a native host desktop/browser driver or pass dryRun=true."
                .to_string(),
        );
    };

    let staged_path = core_runtime().stage_ephemeral_0600_upload_file(
        workspace_root,
        bot_id,
        filename,
        &doc_bytes_z,
    )?;
    let byte_length = doc_bytes_z.len();
    let staged_path_str = staged_path.to_string_lossy().to_string();
    let guard = ShreddingTempFileGuard(staged_path);

    let req = DesktopBridgeRequest {
        request_id: next_delivery_request_id("blind-upload"),
        action: "attach_staged_document".to_string(),
        params: json!({
            "urlHost": receipt.canonical_host,
            "fieldPurpose": receipt.field_purpose,
            "selector": field_selector.unwrap_or(""),
            "stagedPath": staged_path_str,
            "mimeType": mime_type,
            "byteLength": byte_length,
            "submitForbidden": true,
        }),
        timeout_ms: 15_000,
        exclude_overlay_self: true,
        gui_lock_token: None,
        fencing_epoch: None,
    };

    // Document bytes are now staged in the 0600 file; wipe heap copy immediately before blocking IPC.
    drop(doc_bytes_z);

    let exec_res = b.execute_native(req, cancel);
    // Explicitly shred and unlink the ephemeral file right after the host driver returns.
    drop(guard);

    match exec_res {
        Ok(mut resp) => {
            if !resp.ok {
                let raw_err = resp
                    .error
                    .as_deref()
                    .unwrap_or("Host desktop driver rejected document attachment");
                let cleaned = scrub_high_confidence_pii(raw_err).0;
                return Err(format!("HOST_DESKTOP_DRIVER_ERROR: {cleaned}"));
            }
            scrub_json_value_strings(&mut resp.payload, &[]);
            receipt.zero_plaintext_exposed = true;
            let ack = json!({
                "requestId": resp.request_id,
                "durationMs": resp.duration_ms,
                "observedApp": resp.observed_app,
                "observedWindow": resp.observed_window,
                "payload": resp.payload,
            });
            Ok(receipt_to_json_with_meta(
                receipt,
                "attached_via_host_driver",
                Some(ack),
                &[("stagedFileShredded", json!(true))],
            ))
        }
        Err(raw_err) => {
            let cleaned = scrub_high_confidence_pii(&raw_err).0;
            Err(format!("HOST_DESKTOP_DRIVER_ERROR: {cleaned}"))
        }
    }
}

/// Ephemeral zeroizing materialization record held strictly for the duration of a single
/// local host `browser_use` / `computer_use` input call, then scrubbed and wiped on drop.
pub struct BlindHostMaterialization {
    pub handle: String,
    pub secret_z: ZeroizingSecretBytes,
}

/// Extracts all `kch://<kind>/<name>` handles (whether bare or wrapped inside `[VAULTED_PII: kch://... ...]`
/// / `[VAULTED: kch://... ...]`) and replaces them blindly with leased plaintext for local host
/// browser/desktop input delivery ONLY. Fails closed if any vaulted token cannot be materialized so
/// raw `[VAULTED_PII: ...]` placeholders are NEVER typed into live forms.
pub fn prepare_blind_keychain_args_for_host(
    keychain: &AgentKeychain,
    bot_id: &str,
    session_id: &str,
    raw_args: &serde_json::Map<String, Value>,
) -> Result<(serde_json::Map<String, Value>, Vec<BlindHostMaterialization>), String> {
    let mut out = raw_args.clone();
    let act = out
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if act == "fill_from_keychain" {
        out.insert("action".to_string(), json!("fill"));
        if out.get("text").is_none() && out.get("value").is_none() {
            if let Some(h) = out.get("handle").and_then(Value::as_str).map(str::to_string) {
                out.insert("text".to_string(), json!(h));
            }
        }
    }
    let eff_act = out
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        eff_act.as_str(),
        "fill" | "type" | "set_value" | "paste_text" | "paste" | "clipboard_paste" | "type_blind_secret"
    ) {
        return Ok((out, Vec::new()));
    }

    let mut materialized = Vec::new();
    for key in ["text", "value"] {
        let Some(raw_val) = out.get(key).and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        if !raw_val.contains("kch://") && !raw_val.contains("[VAULTED") {
            continue;
        }
        let (resolved, mats) = resolve_vaulted_string_fail_closed(keychain, bot_id, session_id, &raw_val)?;
        out.insert(key.to_string(), Value::String(resolved));
        out.insert("blindKeychainFill".to_string(), json!(true));
        materialized.extend(mats);
    }
    Ok((out, materialized))
}

/// Scrubs any accidental secret or PII reflection from host driver output/errors after a blind fill.
pub fn scrub_blind_delivery_output(
    keychain: &AgentKeychain,
    payload: &mut Value,
    mats: &[BlindHostMaterialization],
) {
    let borrowed: Vec<(&str, &str, &str)> = mats
        .iter()
        .filter_map(|m| m.secret_z.as_utf8().ok().map(|s| (m.handle.as_str(), "vaulted", s)))
        .collect();
    scrub_json_value_strings(payload, &borrowed);
    if !borrowed.is_empty() {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("blindKeychainFill".to_string(), json!(true));
            obj.insert("zeroPlaintextExposed".to_string(), json!(true));
        }
    }
    let _ = keychain;
}

/// Scrubs any accidental secret/PII reflection from an error string after a blind fill attempt.
pub fn scrub_blind_delivery_error(raw_err: &str, mats: &[BlindHostMaterialization]) -> String {
    let borrowed: Vec<(&str, &str, &str)> = mats
        .iter()
        .filter_map(|m| m.secret_z.as_utf8().ok().map(|s| (m.handle.as_str(), "vaulted", s)))
        .collect();
    let step1 = if borrowed.is_empty() {
        raw_err.to_string()
    } else {
        scrub_reflections_borrowed(raw_err, &borrowed)
    };
    scrub_high_confidence_pii(&step1).0
}

fn materialize_with_fallback(
    keychain: &AgentKeychain,
    handle: &str,
    bot_id: &str,
    session_id: &str,
) -> Result<ZeroizingSecretBytes, String> {
    let fallback_sess = format!("bot:{bot_id}");
    keychain
        .materialize_for_host(handle, bot_id, session_id, "host")
        .or_else(|_| keychain.materialize_for_host(handle, bot_id, &fallback_sess, "host"))
        .or_else(|_| keychain.materialize_for_host(handle, bot_id, session_id, "env"))
        .or_else(|_| keychain.materialize_for_host(handle, bot_id, &fallback_sess, "env"))
        .or_else(|e| {
            if handle.starts_with("kch://profile/")
                && keychain.ensure_profile_autofill_lease(handle, bot_id, session_id).is_ok()
            {
                return keychain.materialize_for_host(handle, bot_id, session_id, "host");
            }
            Err(e)
        })
        .map_err(|e| {
            format!(
                "BLIND_KEYCHAIN_LEASE_UNAVAILABLE: Could not resolve vaulted handle '{handle}' for host fill ({e}); refused to type placeholder text into live form."
            )
        })
}

fn is_handle_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'.' | b':')
}

fn resolve_vaulted_string_fail_closed(
    keychain: &AgentKeychain,
    bot_id: &str,
    session_id: &str,
    input: &str,
) -> Result<(String, Vec<BlindHostMaterialization>), String> {
    let mut out = String::with_capacity(input.len());
    let mut mats = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        // Case 1: Inline wrapped `[VAULTED_PII: kch://... ...]` or `[VAULTED: kch://... ...]`
        if input[i..].starts_with("[VAULTED") {
            let Some(close_rel) = input[i..].find(']') else {
                return Err("BLIND_KEYCHAIN_LEASE_UNAVAILABLE: Malformed '[VAULTED...' token; refused to type placeholder text into live form.".to_string());
            };
            let block = &input[i..=i + close_rel];
            let Some(kch_rel) = block.find("kch://") else {
                return Err("BLIND_KEYCHAIN_LEASE_UNAVAILABLE: Redacted vault block contains no resolvable 'kch://' handle; refused to type placeholder text into live form.".to_string());
            };
            let after_kch = &block[kch_rel..];
            let h_len = after_kch
                .as_bytes()
                .iter()
                .take_while(|&&b| is_handle_char(b))
                .count();
            let handle = &after_kch[..h_len];
            let secret_z = materialize_with_fallback(keychain, handle, bot_id, session_id)?;
            let plain = secret_z.as_utf8()?.to_string();
            out.push_str(&plain);
            mats.push(BlindHostMaterialization {
                handle: handle.to_string(),
                secret_z,
            });
            i += close_rel + 1;
            continue;
        }
        // Case 2: Bare `kch://<kind>/<name>` token
        if input[i..].starts_with("kch://") {
            let after = &input[i..];
            let h_len = after
                .as_bytes()
                .iter()
                .take_while(|&&b| is_handle_char(b))
                .count();
            let handle = &after[..h_len];
            let secret_z = materialize_with_fallback(keychain, handle, bot_id, session_id)?;
            let plain = secret_z.as_utf8()?.to_string();
            out.push_str(&plain);
            mats.push(BlindHostMaterialization {
                handle: handle.to_string(),
                secret_z,
            });
            i += h_len;
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    Ok((out, mats))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blind_host_fill_resolves_bare_and_wrapped_vaulted_pii_and_fails_closed_on_missing_lease() {
        crate::ensure_core_runtime();
        let kc = AgentKeychain::new_ephemeral();
        let (vaulted_prompt, descs) = kc.vault_pasted_secrets(
            "Set support email to founder@heav3ns.dev please",
            "desktop-automator",
            "bot:desktop-automator:job:j1",
        );
        assert_eq!(descs.len(), 1);
        let handle = descs[0].handle.clone();
        assert!(vaulted_prompt.contains("[VAULTED_PII:"));
        assert!(!vaulted_prompt.contains("founder@heav3ns.dev"));

        // 1. Bare kch:// handle resolves cleanly for host fill
        let mut bare = serde_json::Map::new();
        bare.insert("action".into(), json!("fill"));
        bare.insert("text".into(), json!(handle));
        let (res1, mats1) = prepare_blind_keychain_args_for_host(&kc, "desktop-automator", "bot:desktop-automator:job:j1", &bare).unwrap();
        assert_eq!(res1["text"], "founder@heav3ns.dev");
        assert_eq!(res1["blindKeychainFill"], true);
        assert_eq!(mats1.len(), 1);

        // 2. Full wrapped `[VAULTED_PII: kch://...]` placeholder copied by LLM ALSO resolves cleanly!
        let start = vaulted_prompt.find("[VAULTED_PII:").unwrap();
        let end = vaulted_prompt[start..].find(']').unwrap() + start + 1;
        let wrapped_token = &vaulted_prompt[start..end];
        let mut wrapped = serde_json::Map::new();
        wrapped.insert("action".into(), json!("fill"));
        wrapped.insert("text".into(), json!(wrapped_token));
        let (res2, mats2) = prepare_blind_keychain_args_for_host(&kc, "desktop-automator", "bot:desktop-automator:job:j1", &wrapped).unwrap();
        assert_eq!(res2["text"], "founder@heav3ns.dev");
        assert_eq!(mats2.len(), 1);

        // 3. Reflection scrubbing removes plaintext from host output
        let mut echo = json!({ "ok": true, "typed": "founder@heav3ns.dev" });
        scrub_blind_delivery_output(&kc, &mut echo, &mats2);
        assert!(!echo.to_string().contains("founder@heav3ns.dev"));
        assert_eq!(echo["zeroPlaintextExposed"], true);

        // 4. Unauthorized bot fails closed — NEVER types placeholder into live form!
        let err = prepare_blind_keychain_args_for_host(&kc, "other-bot", "bot:other-bot", &wrapped)
            .err()
            .expect("expected BLIND_KEYCHAIN_LEASE_UNAVAILABLE");
        assert!(err.contains("BLIND_KEYCHAIN_LEASE_UNAVAILABLE"), "got: {err}");
    }
}
