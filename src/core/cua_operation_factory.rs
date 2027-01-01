// [LAYER: CORE]
//! Sovereign CUA Operation Factory & Strategy Pattern (`CuaOperationFactory` / `ICuaOperation`).
//!
//! Decomposes unique browser & form-automation operations into strictly validated, single-responsibility
//! Strategy objects with deterministic Vault (`AgentKeychain`) + Knowledge Pool (`FormKnowledgeStore`)
//! lookup and closed-loop missing-field user fallback — eliminating loose guesses and monolithic dispatch.

use crate::core::agent_keychain::AgentKeychain;
use crate::core::blind_desktop_delivery::{
    prepare_blind_keychain_args_for_host, scrub_blind_delivery_error, scrub_blind_delivery_output,
};
use crate::core::cua_batch_operation::{step_targets_raw_som_id_only, BatchOutcomeAccumulator};
use crate::domain::computer_use::VirtualDisplayState;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::{BoxFuture, IBrowserBridge};
use crate::domain::types::cua_form_types::{
    CuaFormFieldInput, CuaOperationKind, FormFieldResolutionState,
    FormGapAuditEntry, FormGapAuditReport, MissingFieldPromptRequest, StoredFormFact,
};
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::form_field_classifier::{build_plain_english_field_question, canonicalize_form_field_key, canonicalize_form_field_with_autocomplete, classify_field_sensitivity, classify_field_sensitivity_with_autocomplete, extract_domain_scope, vault_slot_matches_canonical_key};
use crate::plumbing::hash_and_math::now_ms;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Shared execution context passed into every Strategy created by [`CuaOperationFactory`].
pub struct CuaOperationContext<'a> {
    pub workspace_root: &'a Path,
    pub bot_id: String,
    pub session_id: String,
    pub keychain: &'a Arc<AgentKeychain>,
    pub browser_bridge: Option<Arc<dyn IBrowserBridge>>,
    pub display_state: &'a Mutex<VirtualDisplayState>,
    pub cancel: Option<&'a CancellationToken>,
}

/// Strategy contract implemented by each distinct CUA operation.
pub trait ICuaOperation: Send + Sync {
    fn kind(&self) -> CuaOperationKind;
    fn validate(&self, args: &Map<String, Value>) -> Result<(), String>;
    fn execute<'a>(&'a self, ctx: &'a CuaOperationContext<'a>, args: &'a Map<String, Value>) -> BoxFuture<'a, Result<(Value, bool), String>>;
}

/// Sovereign Factory producing the exact typed Strategy for any `browser_use` action.
pub struct CuaOperationFactory;

impl CuaOperationFactory {
    pub fn create(args: &Map<String, Value>) -> Box<dyn ICuaOperation> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("snapshot")
            .trim()
            .to_ascii_lowercase();
        match action.as_str() {
            "snapshot" | "dom" | "observe" | "get_text" | "attach" | "select_tab"
            | "next_tab" | "prev_tab" | "previous_tab" | "last_tab" | "switch_tab_index" | "switch_tab_by_query"
            | "a11y_tree" | "a11y_snapshot" | "accessibility_tree" | "a11y_diff" | "a11y_audit"
            | "a11y_query" | "find_by_role" | "landmarks" | "jump_landmark" => Box::new(ObserveOperation),
            "navigate" | "goto" | "open" => Box::new(NavigateOperation),
            "click" | "double_click" | "triple_click" | "right_click" | "middle_click" | "hover" => Box::new(ClickOperation),
            "fill" | "type" | "fill_from_keychain" => Box::new(SmartFillOperation),
            "select_option" => Box::new(SelectOptionOperation),
            "upload_file" => Box::new(UploadFileOperation),
            "scroll" => Box::new(ScrollOperation),
            "form_audit" | "audit_form" => Box::new(FormGapAuditOperation),
            "request_field" | "ask_missing_field" => Box::new(RequestMissingFieldOperation),
            "remember_fact" | "store_form_fact" => Box::new(RememberFormFactOperation),
            "batch" | "multi_step" => Box::new(BatchOperation),
            "wait_for" => Box::new(BridgePassthroughOperation(CuaOperationKind::WaitFor)),
            "screenshot" => Box::new(BridgePassthroughOperation(CuaOperationKind::Screenshot)),
            _ => Box::new(BridgePassthroughOperation(CuaOperationKind::Passthrough)),
        }
    }
}

/// Helper executing a validated browser bridge action with blind `kch://` resolution & reflection scrubbing.
pub(crate) async fn execute_bridged_browser(ctx: &CuaOperationContext<'_>, raw_args: &Map<String, Value>) -> Result<(Value, bool), String> {
    let (eff, mats) = prepare_blind_keychain_args_for_host(ctx.keychain, &ctx.bot_id, &ctx.session_id, raw_args)?;
    let val_args = Value::Object(eff);
    let explicit_html = val_args.get("html").and_then(Value::as_str).is_some_and(|s| !s.is_empty());
    if !explicit_html {
        if let Some(ref bridge) = ctx.browser_bridge {
            let (bridge_c, args_c, cancel_c) = (Arc::clone(bridge), val_args.clone(), ctx.cancel.cloned());
            let join = tokio::task::spawn_blocking(move || bridge_c.execute_browser(&args_c, cancel_c.as_ref()));
            let live_res = match ctx.cancel {
                Some(tok) => tokio::select! {
                    biased;
                    _ = tok.cancelled() => Err("OPERATION_CANCELLED: Browser action cancelled".to_string()),
                    r = join => r.map_err(|e| format!("Browser bridge join error: {e}"))?,
                },
                None => join.await.map_err(|e| format!("Browser bridge join error: {e}"))?,
            };
            match live_res {
                Ok(mut payload) => {
                    if !mats.is_empty() { scrub_blind_delivery_output(ctx.keychain, &mut payload, &mats); }
                    if let Ok(mut disp) = ctx.display_state.lock() { disp.sync_from_native_observation(&payload); }
                    return Ok((payload, false));
                }
                Err(err) if err.starts_with("CHROME_CDP_UNAVAILABLE:") => {}
                Err(err) => return Err(scrub_blind_delivery_error(&err, &mats)),
            }
        }
    }
    let mut disp = ctx.display_state.lock().map_err(|_| "Display lock poisoned".to_string())?;
    let mut out = disp.execute_browser_action(&val_args)?;
    if !mats.is_empty() { scrub_blind_delivery_output(ctx.keychain, &mut out, &mats); }
    Ok((out, false))
}

/// Finds a matching sealed `kch://...` handle in `AgentKeychain` that is GUARANTEED materializable
/// for `(bot_id, session_id)` (exact stored handle casing!).
/// - `kch://profile/*` slots are always reusable across jobs & process restarts via host autofill lease.
/// - Non-profile slots (`kch://pii/*`, `kch://paste/*`) require an active host lease for `(bot_id, session_id)`
///   so `form_audit` never produces false positives that fail during `fill`.
fn find_matching_vault_handle(
    keychain: &AgentKeychain,
    bot_id: &str,
    session_id: &str,
    canonical_key: &str,
) -> Option<String> {
    let shapes = keychain.list_shapes();
    let exact = format!("kch://profile/{canonical_key}");
    // 1. Exact reusable profile slot (return exact stored casing, e.g. `kch://profile/CONTACT_EMAIL`!)
    if let Some(hit) = shapes.iter().find(|s| s.handle.eq_ignore_ascii_case(&exact)) {
        return Some(hit.handle.clone());
    }
    // 2. Shape-matched reusable profile slot
    if let Some(hit) = shapes.iter().find(|s| {
        s.source_kind == "profile"
            && vault_slot_matches_canonical_key(canonical_key, &s.handle, &s.shape.format_kind)
    }) {
        return Some(hit.handle.clone());
    }
    // 3. Session-leased PII/paste slot strictly belonging to this (bot_id, session_id)
    shapes
        .into_iter()
        .find(|s| {
            vault_slot_matches_canonical_key(canonical_key, &s.handle, &s.shape.format_kind)
                && keychain.has_active_host_lease(&s.handle, bot_id, session_id)
        })
        .map(|s| s.handle)
}

/// Ingests a user-provided form value strictly into `AgentKeychain` (for Secret/PII) or
/// `FormKnowledgeStore` (for reusable non-sensitive facts), returning a zero-plaintext receipt.
#[allow(clippy::too_many_arguments)]
pub fn ingest_user_provided_form_field(
    workspace_root: &Path,
    keychain: &AgentKeychain,
    bot_id: &str,
    session_id: &str,
    domain: &str,
    label: &str,
    raw_value: &str,
    global_scope: bool,
) -> Result<Value, String> {
    let trimmed_val = raw_value.trim();
    if trimmed_val.is_empty() {
        return Err("FORM_FIELD_VALUE_EMPTY: Provided value must be non-empty".to_string());
    }
    let canonical_key = canonicalize_form_field_key(label, "");
    let sensitivity = classify_field_sensitivity(label, "", Some(trimmed_val));
    if sensitivity.requires_keychain_vault() {
        let (desc, lease) = keychain.store_secret(
            &canonical_key,
            "profile",
            trimmed_val,
            bot_id,
            session_id,
            None,
            None,
        )?;
        let bot_sess = format!("bot:{bot_id}");
        if bot_sess != session_id {
            let _ = keychain.grant_lease(&desc.handle, bot_id, &bot_sess, None, None, vec!["host".to_string()]);
        }
        Ok(json!({
            "stored": true,
            "storagePlane": "agent_keychain_vault",
            "canonicalKey": canonical_key,
            "label": label,
            "sensitivity": sensitivity.as_str(),
            "vaultHandle": desc.handle,
            "leaseExpiresAtMs": lease.expires_at_ms,
            "zeroPlaintextExposed": true,
            "fillHint": format!("Call browser_use(action='fill', label='{}', text='{}')", label, desc.handle)
        }))
    } else {
        let fact = StoredFormFact {
            canonical_key: canonical_key.clone(),
            label: label.trim().to_string(),
            value: trimmed_val.to_string(),
            domain_scope: extract_domain_scope(domain),
            updated_at_ms: now_ms(),
        };
        core_runtime().save_form_knowledge_fact(workspace_root, &fact, global_scope)?;
        Ok(json!({
            "stored": true,
            "storagePlane": if global_scope { "global_profile_knowledge_pool" } else { "workspace_knowledge_pool" },
            "canonicalKey": canonical_key,
            "label": fact.label,
            "value": fact.value,
            "domainScope": fact.domain_scope,
            "sensitivity": sensitivity.as_str(),
            "fillHint": format!("Call browser_use(action='fill', label='{}', text='auto')", fact.label)
        }))
    }
}

struct ObserveOperation;
impl ICuaOperation for ObserveOperation {
    fn kind(&self) -> CuaOperationKind { CuaOperationKind::Observe }
    fn validate(&self, _args: &Map<String, Value>) -> Result<(), String> { Ok(()) }
    fn execute<'a>(&'a self, ctx: &'a CuaOperationContext<'a>, args: &'a Map<String, Value>) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(async move { execute_bridged_browser(ctx, args).await })
    }
}

struct NavigateOperation;
impl ICuaOperation for NavigateOperation {
    fn kind(&self) -> CuaOperationKind { CuaOperationKind::Navigate }
    fn validate(&self, args: &Map<String, Value>) -> Result<(), String> {
        let u = args.get("url").and_then(Value::as_str).unwrap_or("").trim();
        if u.is_empty() { return Err("CUA_NAVIGATE_MISSING_URL: 'url' is required".to_string()); }
        Ok(())
    }
    fn execute<'a>(&'a self, ctx: &'a CuaOperationContext<'a>, args: &'a Map<String, Value>) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(async move { execute_bridged_browser(ctx, args).await })
    }
}

struct ClickOperation;
impl ICuaOperation for ClickOperation {
    fn kind(&self) -> CuaOperationKind { CuaOperationKind::Click }
    fn validate(&self, args: &Map<String, Value>) -> Result<(), String> {
        let has_xy = args.get("x").and_then(Value::as_f64).is_some() && args.get("y").and_then(Value::as_f64).is_some();
        let has_loc = args.get("som_id").or_else(|| args.get("somId")).and_then(Value::as_u64).is_some()
            || args.get("a11y_ref").or_else(|| args.get("a11yRef")).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty())
            || args.get("backend_node_id").or_else(|| args.get("backendDOMNodeId")).and_then(Value::as_i64).is_some()
            || args.get("role").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty())
            || args.get("name").or_else(|| args.get("label")).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty())
            || args.get("selector").or_else(|| args.get("element_id")).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty());
        if !has_xy && !has_loc {
            return Err("CUA_CLICK_MISSING_TARGET: Specify a11y_ref, role+name, som_id, label, selector, or (x, y)".to_string());
        }
        let _ = crate::plumbing::cua_input_primitives::parse_action_modifiers(&Value::Object(args.clone()))?;
        Ok(())
    }
    fn execute<'a>(&'a self, ctx: &'a CuaOperationContext<'a>, args: &'a Map<String, Value>) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(async move { execute_bridged_browser(ctx, args).await })
    }
}

struct SmartFillOperation;
impl ICuaOperation for SmartFillOperation {
    fn kind(&self) -> CuaOperationKind { CuaOperationKind::SmartFill }
    fn validate(&self, args: &Map<String, Value>) -> Result<(), String> {
        let raw_text = args.get("text").or_else(|| args.get("value")).or_else(|| args.get("handle")).and_then(Value::as_str).unwrap_or("").trim();
        let auto_mode = raw_text.is_empty() || raw_text.eq_ignore_ascii_case("auto") || raw_text.eq_ignore_ascii_case("from_vault");
        if auto_mode {
            let has_loc = args.get("som_id").or_else(|| args.get("somId")).and_then(Value::as_u64).is_some()
                || args.get("a11y_ref").or_else(|| args.get("a11yRef")).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty())
                || args.get("name").or_else(|| args.get("label")).or_else(|| args.get("field_label")).or_else(|| args.get("selector")).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty());
            if !has_loc {
                return Err("CUA_FILL_MISSING_TARGET_OR_TEXT: Provide 'text' or specify 'label'/'som_id' for auto vault/knowledge lookup".to_string());
            }
        }
        Ok(())
    }
    fn execute<'a>(&'a self, ctx: &'a CuaOperationContext<'a>, args: &'a Map<String, Value>) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(async move {
            let mut eff = args.clone();
            let raw_text = eff
                .get("text")
                .or_else(|| eff.get("value"))
                .or_else(|| eff.get("handle"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let auto_mode = raw_text.is_empty()
                || raw_text.eq_ignore_ascii_case("auto")
                || raw_text.eq_ignore_ascii_case("from_vault");
            if auto_mode {
                let mut label = eff.get("name").or_else(|| eff.get("label")).or_else(|| eff.get("field_label")).or_else(|| eff.get("selector")).and_then(Value::as_str).unwrap_or("").trim().to_string();
                let mut role = eff.get("role").and_then(Value::as_str).unwrap_or("").to_string();
                let mut autocomplete = eff.get("autocomplete").and_then(Value::as_str).unwrap_or("").to_string();
                let mut domain = eff.get("domain").or_else(|| eff.get("url")).and_then(Value::as_str).unwrap_or("").to_string();
                if label.is_empty() && autocomplete.is_empty() {
                    if let Some(sid) = eff.get("som_id").or_else(|| eff.get("somId")).and_then(Value::as_u64) {
                        let mut snap_args = Map::new();
                        snap_args.insert("action".into(), json!("snapshot"));
                        snap_args.insert("max_elements".into(), json!(120));
                        if let Ok((snap, _)) = execute_bridged_browser(ctx, &snap_args).await {
                            if domain.is_empty() { domain = snap.get("url").or_else(|| snap.get("title")).and_then(Value::as_str).unwrap_or("").to_string(); }
                            if let Some(hit) = snap.get("interactiveElements").and_then(Value::as_array).and_then(|arr| arr.iter().find(|e| e.get("somId").and_then(Value::as_u64) == Some(sid))) {
                                label = hit.get("label").and_then(Value::as_str).unwrap_or("").trim().to_string();
                                role = hit.get("role").and_then(Value::as_str).unwrap_or("").to_string();
                                autocomplete = hit.get("autocomplete").and_then(Value::as_str).unwrap_or("").to_string();
                            }
                        }
                    } else if let Some(aref) = eff.get("a11y_ref").or_else(|| eff.get("a11yRef")).and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                        let norm = crate::plumbing::web_a11y_tree::normalize_a11y_ref(aref);
                        let mut tree_args = Map::new();
                        tree_args.insert("action".into(), json!("a11y_tree"));
                        if let Ok((tree, _)) = execute_bridged_browser(ctx, &tree_args).await {
                            if domain.is_empty() { domain = tree.get("url").or_else(|| tree.get("title")).and_then(Value::as_str).unwrap_or("").to_string(); }
                            if let Some(hit) = tree.get("nodes").and_then(Value::as_array).and_then(|arr| arr.iter().find(|n| n.get("a11yRef").and_then(Value::as_str) == Some(norm.as_str()))) {
                                label = hit.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
                                role = hit.get("role").and_then(Value::as_str).unwrap_or("").to_string();
                                autocomplete = hit.get("autocomplete").and_then(Value::as_str).unwrap_or("").to_string();
                            }
                        }
                    }
                }
                let ac_opt = (!autocomplete.is_empty()).then_some(autocomplete.as_str());
                let canonical_key = canonicalize_form_field_with_autocomplete(&label, &role, ac_opt);
                let sensitivity = classify_field_sensitivity_with_autocomplete(&label, &role, ac_opt, None);
                if let Some(handle) = find_matching_vault_handle(ctx.keychain, &ctx.bot_id, &ctx.session_id, &canonical_key) {
                    eff.insert("action".into(), json!("fill"));
                    eff.insert("text".into(), json!(handle));
                } else if !sensitivity.requires_keychain_vault() {
                    if let Some(fact) = core_runtime().load_form_knowledge_fact(
                        ctx.workspace_root,
                        &extract_domain_scope(&domain),
                        &canonical_key,
                    ) {
                        eff.insert("action".into(), json!("fill"));
                        eff.insert("text".into(), json!(fact.value));
                    } else {
                        let q = build_plain_english_field_question(&domain, &label, sensitivity);
                        return Ok((
                            json!({
                                "ok": false,
                                "status": "MISSING_FIELD_DATA_REQUIRED",
                                "canonicalKey": canonical_key,
                                "label": label,
                                "sensitivity": sensitivity.as_str(),
                                "question": q,
                                "nextStep": format!("Do NOT guess. Call browser_use(action='request_field', label='{}', domain='{}', auto_fill=true) to ask the user once and store it permanently.", label, extract_domain_scope(&domain))
                            }),
                            false,
                        ));
                    }
                } else {
                    let q = build_plain_english_field_question(&domain, &label, sensitivity);
                    return Ok((
                        json!({
                            "ok": false,
                            "status": "MISSING_FIELD_DATA_REQUIRED",
                            "canonicalKey": canonical_key,
                            "label": label,
                            "sensitivity": sensitivity.as_str(),
                            "question": q,
                            "nextStep": format!("Do NOT guess sensitive field '{}'. Call browser_use(action='request_field', label='{}', domain='{}', auto_fill=true) to vault it securely from the user.", label, label, extract_domain_scope(&domain))
                        }),
                        false,
                    ));
                }
            }
            execute_bridged_browser(ctx, &eff).await
        })
    }
}

struct SelectOptionOperation;
impl ICuaOperation for SelectOptionOperation {
    fn kind(&self) -> CuaOperationKind { CuaOperationKind::SelectOption }
    fn validate(&self, args: &Map<String, Value>) -> Result<(), String> {
        let has_val = args.get("value").or_else(|| args.get("text")).or_else(|| args.get("option")).or_else(|| args.get("label")).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty());
        if !has_val { return Err("CUA_SELECT_MISSING_VALUE: Specify 'value' or 'text' to select".to_string()); }
        Ok(())
    }
    fn execute<'a>(&'a self, ctx: &'a CuaOperationContext<'a>, args: &'a Map<String, Value>) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(async move { execute_bridged_browser(ctx, args).await })
    }
}

struct UploadFileOperation;
impl ICuaOperation for UploadFileOperation {
    fn kind(&self) -> CuaOperationKind { CuaOperationKind::UploadFile }
    fn validate(&self, args: &Map<String, Value>) -> Result<(), String> {
        let fp = args.get("file_path").or_else(|| args.get("path")).and_then(Value::as_str).unwrap_or("").trim();
        if fp.is_empty() { return Err("CUA_UPLOAD_MISSING_PATH: 'file_path' is required".to_string()); }
        Ok(())
    }
    fn execute<'a>(&'a self, ctx: &'a CuaOperationContext<'a>, args: &'a Map<String, Value>) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(async move { execute_bridged_browser(ctx, args).await })
    }
}

struct ScrollOperation;
impl ICuaOperation for ScrollOperation {
    fn kind(&self) -> CuaOperationKind { CuaOperationKind::Scroll }
    fn validate(&self, _args: &Map<String, Value>) -> Result<(), String> { Ok(()) }
    fn execute<'a>(&'a self, ctx: &'a CuaOperationContext<'a>, args: &'a Map<String, Value>) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(async move { execute_bridged_browser(ctx, args).await })
    }
}

struct FormGapAuditOperation;
impl ICuaOperation for FormGapAuditOperation {
    fn kind(&self) -> CuaOperationKind { CuaOperationKind::FormGapAudit }
    fn validate(&self, _args: &Map<String, Value>) -> Result<(), String> { Ok(()) }
    fn execute<'a>(&'a self, ctx: &'a CuaOperationContext<'a>, args: &'a Map<String, Value>) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(async move {
            let mut domain = args.get("domain").or_else(|| args.get("url")).and_then(Value::as_str).map(extract_domain_scope).unwrap_or_default();
            let mut fields: Vec<(CuaFormFieldInput, String)> = args
                .get("fields")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| {
                            let ac = v.get("autocomplete").and_then(Value::as_str).unwrap_or("").to_string();
                            serde_json::from_value::<CuaFormFieldInput>(v.clone()).ok().map(|f| (f, ac))
                        })
                        .collect()
                })
                .unwrap_or_default();

            if fields.is_empty() {
                let mut snap_args = Map::new();
                snap_args.insert("action".into(), json!("snapshot"));
                snap_args.insert("max_elements".into(), json!(120));
                if let Some(html) = args.get("html") { snap_args.insert("html".into(), html.clone()); }
                if let Some(url) = args.get("url") { snap_args.insert("url".into(), url.clone()); }
                if let Ok((snap, _)) = execute_bridged_browser(ctx, &snap_args).await {
                    if domain.is_empty() {
                        domain = snap.get("url").or_else(|| snap.get("title")).and_then(Value::as_str).map(extract_domain_scope).unwrap_or_default();
                    }
                    if let Some(arr) = snap.get("interactiveElements").and_then(Value::as_array) {
                        for el in arr {
                            let role = el.get("role").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                            if matches!(
                                role.as_str(),
                                "textfield" | "textarea" | "securetextfield" | "searchfield" | "textbox" | "searchbox"
                                    | "combobox" | "popupbutton" | "listbox" | "input" | "select" | "email" | "tel" | "url"
                            ) {
                                let label = el.get("label").and_then(Value::as_str).unwrap_or("").trim().to_string();
                                let ac = el.get("autocomplete").and_then(Value::as_str).unwrap_or("").trim().to_string();
                                if !label.is_empty() || !ac.is_empty() {
                                    fields.push((
                                        CuaFormFieldInput {
                                            field_id: el.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                                            label: if label.is_empty() { ac.clone() } else { label },
                                            role,
                                            current_value: el.get("value").and_then(Value::as_str).unwrap_or("").to_string(),
                                            required: el.get("required").and_then(Value::as_bool).unwrap_or(true),
                                            som_id: el.get("somId").and_then(Value::as_u64),
                                        },
                                        ac,
                                    ));
                                }
                            }
                        }
                    }
                }
            }

            let mut entries = Vec::with_capacity(fields.len());
            let (mut already, mut from_vault, mut from_kb, mut missing, mut missing_req) = (0, 0, 0, 0, 0);
            for (f, ac) in fields {
                let ac_opt = (!ac.is_empty()).then_some(ac.as_str());
                let canonical = canonicalize_form_field_with_autocomplete(&f.label, &f.role, ac_opt);
                let sens = classify_field_sensitivity_with_autocomplete(&f.label, &f.role, ac_opt, None);
                let (resolution, vault_handle, kb_val, question) = if !f.current_value.trim().is_empty() && !f.current_value.contains("[VAULTED") {
                    already += 1;
                    (FormFieldResolutionState::AlreadyFilledOnPage, None, None, None)
                } else if let Some(h) = find_matching_vault_handle(ctx.keychain, &ctx.bot_id, &ctx.session_id, &canonical) {
                    from_vault += 1;
                    (FormFieldResolutionState::ResolvedFromKeychainVault, Some(h), None, None)
                } else if !sens.requires_keychain_vault() {
                    if let Some(fact) = core_runtime().load_form_knowledge_fact(ctx.workspace_root, &domain, &canonical) {
                        from_kb += 1;
                        (FormFieldResolutionState::ResolvedFromKnowledgePool, None, Some(fact.value), None)
                    } else {
                        missing += 1;
                        if f.required { missing_req += 1; }
                        (FormFieldResolutionState::MissingAskUser, None, None, Some(build_plain_english_field_question(&domain, &f.label, sens)))
                    }
                } else {
                    missing += 1;
                    if f.required { missing_req += 1; }
                    (FormFieldResolutionState::MissingAskUser, None, None, Some(build_plain_english_field_question(&domain, &f.label, sens)))
                };
                entries.push(FormGapAuditEntry {
                    field_id: f.field_id,
                    som_id: f.som_id,
                    label: f.label,
                    canonical_key: canonical,
                    sensitivity: sens,
                    required: f.required,
                    resolution,
                    vault_handle,
                    knowledge_value: kb_val,
                    user_question: question,
                });
            }

            let ready = missing_req == 0;
            let next_action = if ready {
                "All required fields are grounded in Keychain Vault or Knowledge Pool. Fill each using its vaultHandle or knowledgeValue (zero guessing).".to_string()
            } else {
                format!("{missing_req} required field(s) are missing from Vault and Knowledge Pool. Call browser_use(action='request_field', label=..., domain='{domain}', auto_fill=true) to ask the user once and persist their answer.")
            };
            let report = FormGapAuditReport {
                domain,
                total_fields: entries.len(),
                already_filled_count: already,
                resolved_from_vault_count: from_vault,
                resolved_from_knowledge_count: from_kb,
                missing_count: missing,
                missing_required_count: missing_req,
                ready_to_fill_all: ready,
                entries,
                next_action,
            };
            Ok((serde_json::to_value(report).unwrap_or_else(|_| json!({})), false))
        })
    }
}

struct RequestMissingFieldOperation;
impl ICuaOperation for RequestMissingFieldOperation {
    fn kind(&self) -> CuaOperationKind { CuaOperationKind::RequestMissingField }
    fn validate(&self, args: &Map<String, Value>) -> Result<(), String> {
        let lbl = args.get("label").or_else(|| args.get("field_label")).and_then(Value::as_str).unwrap_or("").trim();
        if lbl.is_empty() { return Err("CUA_REQUEST_FIELD_MISSING_LABEL: 'label' is required".to_string()); }
        Ok(())
    }
    fn execute<'a>(&'a self, ctx: &'a CuaOperationContext<'a>, args: &'a Map<String, Value>) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(async move {
            let label = args.get("label").or_else(|| args.get("field_label")).and_then(Value::as_str).unwrap_or("").trim();
            let role = args.get("role").and_then(Value::as_str).unwrap_or("");
            let domain = args.get("domain").or_else(|| args.get("url")).and_then(Value::as_str).map(extract_domain_scope).unwrap_or_default();
            let required = args.get("required").and_then(Value::as_bool).unwrap_or(true);
            let global_scope = args.get("scope").and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("global"));
            let canonical_key = canonicalize_form_field_key(label, role);
            let sensitivity = classify_field_sensitivity(label, role, None);

            // Fast-path: check if already stored before bothering the user!
            if let Some(h) = find_matching_vault_handle(ctx.keychain, &ctx.bot_id, &ctx.session_id, &canonical_key) {
                return Ok((json!({ "ok": true, "alreadyStored": true, "storagePlane": "agent_keychain_vault", "canonicalKey": canonical_key, "vaultHandle": h, "zeroPlaintextExposed": true }), false));
            }
            if !sensitivity.requires_keychain_vault() {
                if let Some(fact) = core_runtime().load_form_knowledge_fact(ctx.workspace_root, &domain, &canonical_key) {
                    return Ok((json!({ "ok": true, "alreadyStored": true, "storagePlane": "workspace_knowledge_pool", "canonicalKey": canonical_key, "value": fact.value }), false));
                }
            }

            let req_id = format!("fld-{}-{}", now_ms(), std::process::id());
            let question = args.get("question").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(str::to_string)
                .unwrap_or_else(|| build_plain_english_field_question(&domain, label, sensitivity));
            let rt = core_runtime();
            let overlay_live = rt.is_live_overlay_present();
            let initial_wait_ms = args
                .get("timeout_ms")
                .and_then(Value::as_u64)
                .unwrap_or(if overlay_live { 180_000 } else { 0 })
                .min(600_000);
            let started_wall_ms = now_ms();
            let mut prompt = MissingFieldPromptRequest {
                version: 1,
                request_id: req_id.clone(),
                pid: std::process::id(),
                domain: domain.clone(),
                target_app: args.get("target_app").and_then(Value::as_str).unwrap_or("Google Chrome").to_string(),
                canonical_key: canonical_key.clone(),
                label: label.to_string(),
                sensitivity,
                storage_note: sensitivity.storage_destination_label().to_string(),
                question: question.clone(),
                required,
                scope: if global_scope { "global".into() } else { "workspace".into() },
                created_at_ms: started_wall_ms,
                expires_at_ms: if initial_wait_ms > 0 { started_wall_ms + initial_wait_ms } else { 0 },
            };
            let _ = rt.publish_missing_field_prompt(&prompt);

            let wait_started = Instant::now();
            let max_deadline = wait_started + Duration::from_millis(600_000);
            let mut deadline = wait_started + Duration::from_millis(initial_wait_ms);
            let mut last_hb = Instant::now() - Duration::from_secs(10);
            let mut reply = rt.poll_missing_field_reply(&req_id);
            while reply.is_none() && Instant::now() < deadline {
                if ctx.cancel.is_some_and(CancellationToken::is_cancelled) {
                    rt.clear_missing_field_prompt();
                    return Err("CUA_REQUEST_FIELD_CANCELLED".to_string());
                }
                if let Some((typing, extend_ms)) = rt.poll_missing_field_activity(&req_id) {
                    let prev = deadline;
                    if extend_ms > 0 {
                        deadline = (deadline + Duration::from_millis(extend_ms)).min(max_deadline);
                    }
                    if typing && deadline.saturating_duration_since(Instant::now()) < Duration::from_secs(60) {
                        deadline = (Instant::now() + Duration::from_secs(60)).min(max_deadline);
                    }
                    if deadline > prev {
                        prompt.expires_at_ms = now_ms() + deadline.saturating_duration_since(Instant::now()).as_millis() as u64;
                        let _ = rt.publish_missing_field_prompt(&prompt);
                    }
                }
                if last_hb.elapsed() >= Duration::from_secs(4) {
                    let rem_secs = deadline.saturating_duration_since(Instant::now()).as_secs();
                    rt.publish_awaiting_user_input_heartbeat(&prompt.target_app, label, rem_secs);
                    last_hb = Instant::now();
                }
                tokio::time::sleep(Duration::from_millis(180)).await;
                reply = rt.poll_missing_field_reply(&req_id);
            }

            if let Some(ans) = reply {
                if ans.skipped || !ans.provided {
                    return Ok((json!({ "ok": false, "status": "USER_SKIPPED_FIELD", "canonicalKey": canonical_key, "label": label }), false));
                }
                let use_global = ans.scope.eq_ignore_ascii_case("global") || global_scope;
                let mut receipt = ingest_user_provided_form_field(
                    ctx.workspace_root,
                    ctx.keychain,
                    &ctx.bot_id,
                    &ctx.session_id,
                    &domain,
                    label,
                    &ans.value,
                    use_global,
                )?;
                let auto_fill = args.get("auto_fill").and_then(Value::as_bool).unwrap_or(false);
                if auto_fill {
                    let mut fill_args = args.clone();
                    fill_args.insert("action".into(), json!("fill"));
                    fill_args.insert("text".into(), json!("auto"));
                    match SmartFillOperation.execute(ctx, &fill_args).await {
                        Ok((fill_res, _)) => {
                            if let Some(o) = receipt.as_object_mut() {
                                o.insert("autoFilled".into(), json!(true));
                                o.insert("fillResult".into(), fill_res);
                            }
                        }
                        Err(fill_err) => {
                            if let Some(o) = receipt.as_object_mut() {
                                o.insert("autoFilled".into(), json!(false));
                                o.insert("autoFillError".into(), json!(ctx.keychain.scrub_output_text_with_pii(&fill_err)));
                            }
                        }
                    }
                }
                return Ok((receipt, false));
            }

            rt.clear_missing_field_prompt();
            Ok((
                json!({
                    "ok": false,
                    "status": "MISSING_FIELD_USER_INPUT_REQUIRED",
                    "requestId": req_id,
                    "canonicalKey": canonical_key,
                    "label": label,
                    "domain": domain,
                    "sensitivity": sensitivity.as_str(),
                    "storageNote": sensitivity.storage_destination_label(),
                    "question": question,
                    "howToProvide": {
                        "overlay": "Enter value directly in the MEOWACC Overlay pill prompt.",
                        "mcpTool": "heav3ns_provide_form_field",
                        "arguments": { "label": label, "domain": domain, "value": "<user value>", "requestId": req_id }
                    }
                }),
                false,
            ))
        })
    }
}

struct RememberFormFactOperation;
impl ICuaOperation for RememberFormFactOperation {
    fn kind(&self) -> CuaOperationKind { CuaOperationKind::RememberFormFact }
    fn validate(&self, args: &Map<String, Value>) -> Result<(), String> {
        let lbl = args.get("label").and_then(Value::as_str).unwrap_or("").trim();
        let val = args.get("value").or_else(|| args.get("text")).and_then(Value::as_str).unwrap_or("").trim();
        if lbl.is_empty() || val.is_empty() {
            return Err("CUA_REMEMBER_FACT_INVALID: Both 'label' and 'value' are required".to_string());
        }
        Ok(())
    }
    fn execute<'a>(&'a self, ctx: &'a CuaOperationContext<'a>, args: &'a Map<String, Value>) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(async move {
            let label = args.get("label").and_then(Value::as_str).unwrap_or("").trim();
            let val = args.get("value").or_else(|| args.get("text")).and_then(Value::as_str).unwrap_or("").trim();
            let domain = args.get("domain").or_else(|| args.get("url")).and_then(Value::as_str).unwrap_or("");
            let global_scope = args.get("scope").and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("global"));
            let res = ingest_user_provided_form_field(
                ctx.workspace_root,
                ctx.keychain,
                &ctx.bot_id,
                &ctx.session_id,
                domain,
                label,
                val,
                global_scope,
            )?;
            Ok((res, false))
        })
    }
}

struct BatchOperation;
impl ICuaOperation for BatchOperation {
    fn kind(&self) -> CuaOperationKind { CuaOperationKind::Batch }
    fn validate(&self, args: &Map<String, Value>) -> Result<(), String> {
        let Some(steps) = args.get("steps").and_then(Value::as_array) else {
            return Err("CUA_BATCH_MISSING_STEPS: 'steps' must be a non-empty array of browser_use action objects".into());
        };
        if steps.is_empty() || steps.len() > 16 {
            return Err("CUA_BATCH_INVALID_COUNT: 'steps' must contain between 1 and 16 actions".into());
        }
        for (idx, item) in steps.iter().enumerate() {
            let Some(obj) = item.as_object() else { return Err(format!("CUA_BATCH_INVALID_STEP[{idx}]: each step must be a JSON object")); };
            let sub_op = CuaOperationFactory::create(obj);
            if sub_op.kind() == CuaOperationKind::Batch { return Err(format!("CUA_BATCH_NESTED_FORBIDDEN[{idx}]: nested batch actions are not allowed")); }
            sub_op.validate(obj).map_err(|e| format!("CUA_BATCH_STEP_INVALID[{idx}]: {e}"))?;
        }
        Ok(())
    }
    fn execute<'a>(&'a self, ctx: &'a CuaOperationContext<'a>, args: &'a Map<String, Value>) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(async move {
            let started = Instant::now();
            let steps = args.get("steps").and_then(Value::as_array).cloned().unwrap_or_default();
            let stop_on_missing = args.get("stop_on_missing").and_then(Value::as_bool).unwrap_or(true);
            let stop_on_noop = args.get("stop_on_noop").and_then(Value::as_bool).unwrap_or(false);
            let fast_batch = args.get("fast").and_then(Value::as_bool).unwrap_or(false)
                || args.get("observe_after").or_else(|| args.get("observeAfter")).and_then(Value::as_bool) == Some(false);
            let mut results: Vec<Value> = Vec::with_capacity(steps.len());
            let mut completed = 0usize;
            let mut halted_reason: Option<String> = None;
            let mut acc = BatchOutcomeAccumulator::default();
            for (idx, item) in steps.iter().enumerate() {
                if ctx.cancel.is_some_and(CancellationToken::is_cancelled) { halted_reason = Some("cancelled".into()); break; }
                let Some(raw_obj) = item.as_object() else { break };
                let mut step_obj = raw_obj.clone();
                if fast_batch && idx + 1 < steps.len() && !step_obj.contains_key("observe_after") && !step_obj.contains_key("observeAfter") {
                    step_obj.insert("observe_after".into(), json!(false));
                }
                let obj = &step_obj;
                if acc.som_ids_invalidated && step_targets_raw_som_id_only(obj) {
                    halted_reason = Some(format!("CUA_BATCH_STALE_SOM_ID: step {idx} targets a numeric som_id after a prior step mutated the page/viewport; inspect latestSnapshot."));
                    results.push(json!({ "step": idx, "ok": false, "skipped": true, "error": halted_reason }));
                    break;
                }
                let sub_op = CuaOperationFactory::create(obj);
                match sub_op.execute(ctx, obj).await {
                    Ok((payload, _)) => {
                        let halt = acc.record_step_and_check_halt(idx, &payload, stop_on_missing, stop_on_noop);
                        let ok = halt.is_none();
                        results.push(json!({ "step": idx, "kind": sub_op.kind().as_str(), "ok": ok, "result": payload }));
                        if let Some(reason) = halt { halted_reason = Some(reason); break; }
                        completed += 1;
                    }
                    Err(err) => { results.push(json!({ "step": idx, "kind": sub_op.kind().as_str(), "ok": false, "error": err })); halted_reason = Some(err); break; }
                }
            }
            let mut out = json!({ "ok": halted_reason.is_none(), "action": "batch", "totalSteps": steps.len(), "completedSteps": completed, "haltedReason": halted_reason, "outcomeSummary": acc.summary_json(), "elapsedMs": started.elapsed().as_millis() as u64, "results": results });
            if let Some(snap) = acc.latest_snapshot { if let Some(o) = out.as_object_mut() { o.insert("latestSnapshot".into(), snap); } }
            if halted_reason.is_none() && args.get("snapshot_after").and_then(Value::as_bool).unwrap_or(false) {
                let mut snap_args = Map::new();
                snap_args.insert("action".into(), json!("snapshot"));
                snap_args.insert("max_elements".into(), json!(96));
                if let Ok((snap, _)) = execute_bridged_browser(ctx, &snap_args).await { if let Some(o) = out.as_object_mut() { o.insert("snapshot".into(), snap); } }
            }
            Ok((out, false))
        })
    }
}

struct BridgePassthroughOperation(CuaOperationKind);
impl ICuaOperation for BridgePassthroughOperation {
    fn kind(&self) -> CuaOperationKind { self.0 }
    fn validate(&self, _args: &Map<String, Value>) -> Result<(), String> { Ok(()) }
    fn execute<'a>(&'a self, ctx: &'a CuaOperationContext<'a>, args: &'a Map<String, Value>) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(async move { execute_bridged_browser(ctx, args).await })
    }
}
