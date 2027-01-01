// [LAYER: CORE]
//! Operational Personal Claim Dossier, Chunked Encrypted Document Vault (`<= 4 MiB`),
//! and Deterministic Blind Form-Fill Planner extending [`AgentKeychain`].
//!
//! Solves the real-world SSI / benefits application workflow without exposing plaintext:
//! - One-shot `store_claim_profile`: auto-splits Name, Address, DoB, Contact, Identity, Direct Deposit,
//!   Medical History, and Income/Resources into individually sealed `PaddedSecretEnvelope` slots
//! - `store_sensitive_document`: seals PDFs/scans up to `4 MiB` into chunked AAD-bound ciphertext blobs
//! - `plan_blind_form_fill`: deterministically maps live page fields to opaque `kch://profile/...`
//!   and `kch://doc/...` handles, listing missing required items and final legal submit gates
//! - `prepare_document_upload`: origin-bound, grant-verified blind file attachment.

use crate::core::agent_keychain::AgentKeychain;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::types::autofill_grant_types::BlindFillReceipt;
use crate::domain::types::claim_dossier_types::{
    BlindFormFillPlan, FormFieldSpec, PlannedFormAction, DOC_CHUNK_PLAINTEXT_BYTES,
    MAX_ENCRYPTED_DOC_BYTES,
};
use crate::domain::types::keychain_types::{
    SecretShapeDescriptor, DEFAULT_SECRET_LEASE_MAX_USES, DEFAULT_SECRET_LEASE_TTL_MS,
};
use crate::plumbing::autofill_origin_guard::{
    is_builtin_verified_gov_host, is_final_legal_submit_label, parse_canonical_https_origin,
};
use crate::plumbing::claim_form_mapper::{
    build_ssi_readiness_checklist, match_form_field_target, normalize_dob_parts, split_full_name,
    ClaimChecklistItem,
};
use crate::plumbing::secret_envelope::{
    seal_secret_envelope, unseal_secret_envelope, zeroize_bytes, PaddedSecretEnvelope,
    ZeroizingSecretBytes,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChunkedEncryptedDoc {
    version: u8,
    doc_category: String,
    mime_type: String,
    total_bytes: usize,
    chunk_count: usize,
    chunks: Vec<PaddedSecretEnvelope>,
}

const PROFILE_FIELD_ALIASES: &[(&str, &str)] = &[
    ("fullName", "full_name"),
    ("full_name", "full_name"),
    ("firstName", "first_name"),
    ("first_name", "first_name"),
    ("middleName", "middle_name"),
    ("middle_name", "middle_name"),
    ("lastName", "last_name"),
    ("last_name", "last_name"),
    ("streetAddress", "street_address"),
    ("street_address", "street_address"),
    ("address", "street_address"),
    ("streetLine2", "street_line_2"),
    ("street_line_2", "street_line_2"),
    ("city", "city"),
    ("state", "state"),
    ("postalCode", "postal_code"),
    ("postal_code", "postal_code"),
    ("zip", "postal_code"),
    ("dob", "date_of_birth"),
    ("dateOfBirth", "date_of_birth"),
    ("date_of_birth", "date_of_birth"),
    ("ssn", "ssn"),
    ("phone", "phone_number"),
    ("phoneNumber", "phone_number"),
    ("phone_number", "phone_number"),
    ("email", "email_address"),
    ("emailAddress", "email_address"),
    ("email_address", "email_address"),
    ("driversLicense", "drivers_license"),
    ("drivers_license", "drivers_license"),
    ("passportNumber", "passport_number"),
    ("passport_number", "passport_number"),
    ("bankName", "bank_name"),
    ("bank_name", "bank_name"),
    ("bankRoutingNumber", "bank_routing_number"),
    ("bank_routing_number", "bank_routing_number"),
    ("routingNumber", "bank_routing_number"),
    ("bankAccountNumber", "bank_account_number"),
    ("bank_account_number", "bank_account_number"),
    ("accountNumber", "bank_account_number"),
    ("medicalCondition", "medical_condition"),
    ("medical_condition", "medical_condition"),
    ("medicalHistory", "medical_condition"),
    ("medicalOnsetDate", "medical_onset_date"),
    ("medical_onset_date", "medical_onset_date"),
    ("medicalProvider", "medical_provider"),
    ("medical_provider", "medical_provider"),
    ("medications", "medications"),
    ("medicalTreatment", "medical_treatment"),
    ("medical_treatment", "medical_treatment"),
    ("monthlyIncome", "monthly_income"),
    ("monthly_income", "monthly_income"),
    ("totalResources", "total_resources"),
    ("total_resources", "total_resources"),
];

impl AgentKeychain {
    /// One-shot encrypted ingestion of a user's personal & medical claim dossier.
    /// Automatically splits `fullName` -> first/middle/last and `dateOfBirth` -> ISO/MM/DD/YYYY/US.
    /// Returns ONLY shape-only handles + SSI readiness checklist (ZERO plaintext!).
    pub fn store_claim_profile(
        &self,
        profile: &Map<String, Value>,
        bot_id: &str,
        session_id: &str,
    ) -> Result<Value, String> {
        let mut stored_shapes: Vec<SecretShapeDescriptor> = Vec::new();
        for (raw_key, val) in profile {
            let Some(canonical_kind) = PROFILE_FIELD_ALIASES
                .iter()
                .find(|(alias, _)| alias.eq_ignore_ascii_case(raw_key.trim()))
                .map(|(_, k)| *k)
            else {
                continue;
            };
            let text_val = match val {
                Value::String(s) => s.trim().to_string(),
                Value::Array(arr) => arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("; "),
                Value::Number(n) => n.to_string(),
                _ => continue,
            };
            if text_val.is_empty() {
                continue;
            }
            self.seal_profile_field(canonical_kind, &text_val, bot_id, session_id, &mut stored_shapes)?;

            // Auto-decompose compound fields so split web forms fill smoothly without stuck retries!
            if canonical_kind == "full_name" {
                let (first, middle, last) = split_full_name(&text_val);
                if !first.is_empty() {
                    self.seal_profile_field("first_name", &first, bot_id, session_id, &mut stored_shapes)?;
                }
                if let Some(m) = middle {
                    self.seal_profile_field("middle_name", &m, bot_id, session_id, &mut stored_shapes)?;
                }
                if !last.is_empty() {
                    self.seal_profile_field("last_name", &last, bot_id, session_id, &mut stored_shapes)?;
                }
            }
            if canonical_kind == "date_of_birth" {
                if let Some((iso, mm, dd, yyyy, us)) = normalize_dob_parts(&text_val) {
                    self.seal_profile_field("date_of_birth", &iso, bot_id, session_id, &mut stored_shapes)?;
                    self.seal_profile_field("dob_month", &mm, bot_id, session_id, &mut stored_shapes)?;
                    self.seal_profile_field("dob_day", &dd, bot_id, session_id, &mut stored_shapes)?;
                    self.seal_profile_field("dob_year", &yyyy, bot_id, session_id, &mut stored_shapes)?;
                    self.seal_profile_field("dob_us", &us, bot_id, session_id, &mut stored_shapes)?;
                }
            }
        }
        let (checklist, readiness_pct) = self.ssi_claim_readiness();
        Ok(json!({
            "storedCount": stored_shapes.len(),
            "shapes": stored_shapes,
            "ssiReadinessPct": readiness_pct,
            "checklist": checklist,
            "zeroPlaintextExposed": true,
            "note": "Personal & medical dossier sealed into compressed, fixed-bucket padded envelopes. Master values persist unchanged; agent access expires with the session."
        }))
    }

    fn seal_profile_field(
        &self,
        format_kind: &str,
        value: &str,
        bot_id: &str,
        session_id: &str,
        out: &mut Vec<SecretShapeDescriptor>,
    ) -> Result<(), String> {
        let name = format_kind.to_ascii_uppercase();
        let (mut desc, _lease) = self.store_secret(
            &name,
            "profile",
            value,
            bot_id,
            session_id,
            Some(DEFAULT_SECRET_LEASE_TTL_MS),
            Some(DEFAULT_SECRET_LEASE_MAX_USES),
        )?;
        self.set_slot_format_kind(&desc.handle, format_kind);
        if let Some(updated) = self.inspect_shape(&desc.handle) {
            desc = updated;
        }
        out.push(desc);
        Ok(())
    }

    /// Seals a sensitive user document (e.g. medical record PDF, photo ID scan, award letter) up to
    /// `4 MiB` into chunked, AAD-bound `PaddedSecretEnvelope` ciphertext blobs stored under
    /// `.heav3ns/keychain/docs/` (mode `0600`). Registers a shape-only `kch://doc/...` descriptor.
    #[allow(clippy::too_many_arguments)]
    pub fn store_sensitive_document(
        &self,
        name: &str,
        doc_category: &str,
        mime_type: &str,
        raw_bytes: &[u8],
        bot_id: &str,
        session_id: &str,
    ) -> Result<SecretShapeDescriptor, String> {
        if raw_bytes.is_empty() {
            return Err("KEYCHAIN_EMPTY_DOC: Document bytes must be non-empty.".to_string());
        }
        if raw_bytes.len() > MAX_ENCRYPTED_DOC_BYTES {
            return Err("KEYCHAIN_DOC_TOO_LARGE: Document exceeds 4 MiB encrypted vault limit.".to_string());
        }
        let cat = doc_category.trim().to_ascii_lowercase();
        let format_kind = format!("doc_{cat}");
        let slot_name = format!("{}_{}", cat.to_ascii_uppercase(), name.trim().to_ascii_uppercase());
        // Register shape-only handle using a small metadata marker inside the main vault slot
        // while keeping the full chunked binary payload strictly in `docs/<backup_id>.json`.
        let marker = format!("doc-meta:{cat}:{}:{}B", mime_type.trim(), raw_bytes.len());
        let (mut desc, _) = self.store_secret(
            &slot_name,
            "doc",
            &marker,
            bot_id,
            session_id,
            Some(DEFAULT_SECRET_LEASE_TTL_MS),
            Some(DEFAULT_SECRET_LEASE_MAX_USES),
        )?;
        self.set_slot_format_kind(&desc.handle, &format_kind);

        let rt = core_runtime();
        let mut master = self.master_key_copy();
        let mut chunks = Vec::new();
        for (idx, slice) in raw_bytes.chunks(DOC_CHUNK_PLAINTEXT_BYTES).enumerate() {
            let mut nonce_raw = rt.csprng_bytes(16);
            let mut nonce = [0u8; 16];
            nonce.copy_from_slice(&nonce_raw[..16]);
            zeroize_bytes(&mut nonce_raw);
            let mut pad = rt.csprng_bytes(512);
            let aad = format!("doc:{}:chunk:{idx}", desc.slot_id);
            let env = seal_secret_envelope(&master, &aad, slice, nonce, &pad)?;
            zeroize_bytes(&mut pad);
            chunks.push(env);
        }
        zeroize_bytes(&mut master);

        let bundle = ChunkedEncryptedDoc {
            version: 1,
            doc_category: cat,
            mime_type: mime_type.trim().to_string(),
            total_bytes: raw_bytes.len(),
            chunk_count: chunks.len(),
            chunks,
        };
        let bundle_json = serde_json::to_string(&bundle).map_err(|e| e.to_string())?;
        if let Some(root) = self.workspace_root_copy() {
            rt.save_sealed_env_backup(&root, &format!("doc-{}", desc.slot_id), &bundle_json)?;
        }
        if let Some(updated) = self.inspect_shape(&desc.handle) {
            desc = updated;
        }
        desc.shape.length = raw_bytes.len();
        Ok(desc)
    }

    /// Host-only blind document staging for an active origin-bound `DelegatedFillGrant`.
    /// Decrypts chunked document into `ZeroizingSecretBytes` strictly for the host browser uploader.
    pub fn prepare_document_upload(
        &self,
        grant_id: &str,
        bot_id: &str,
        session_id: &str,
        live_target_url: &str,
        field_purpose: &str,
        handle: &str,
    ) -> Result<(BlindFillReceipt, ZeroizingSecretBytes), String> {
        let (mut receipt, _marker) = self.prepare_blind_autofill(
            grant_id,
            bot_id,
            session_id,
            live_target_url,
            field_purpose,
            handle,
        )?;
        let desc = self
            .inspect_shape(handle)
            .ok_or_else(|| format!("KEYCHAIN_SLOT_NOT_FOUND: '{handle}'"))?;
        let root = self
            .workspace_root_copy()
            .ok_or_else(|| "KEYCHAIN_DOC_NO_WORKSPACE".to_string())?;
        let raw_json = core_runtime()
            .load_sealed_env_backup(&root, &format!("doc-{}", desc.slot_id))
            .ok_or_else(|| format!("KEYCHAIN_DOC_PAYLOAD_MISSING: '{handle}'"))?;
        let bundle: ChunkedEncryptedDoc = serde_json::from_str(&raw_json)
            .map_err(|e| format!("KEYCHAIN_DOC_CORRUPT: {e}"))?;

        let mut master = self.master_key_copy();
        let mut full = Vec::with_capacity(bundle.total_bytes);
        for (idx, chunk_env) in bundle.chunks.iter().enumerate() {
            let aad = format!("doc:{}:chunk:{idx}", desc.slot_id);
            let plain_chunk = unseal_secret_envelope(&master, &aad, chunk_env)?;
            full.extend_from_slice(&plain_chunk);
        }
        zeroize_bytes(&mut master);
        if full.len() != bundle.total_bytes {
            zeroize_bytes(&mut full);
            return Err("KEYCHAIN_DOC_SIZE_MISMATCH".to_string());
        }
        receipt.byte_length = full.len();
        Ok((receipt, ZeroizingSecretBytes::new(full)))
    }

    /// Deterministically maps scraped live page form fields onto sealed `kch://profile/...` and
    /// `kch://doc/...` handles, returning an executable zero-plaintext `BlindFormFillPlan` plus
    /// exact plain-English missing-field prompts and final legal submit gates.
    pub fn plan_blind_form_fill(
        &self,
        origin_url: &str,
        fields: &[FormFieldSpec],
        button_labels: &[String],
    ) -> Result<BlindFormFillPlan, String> {
        let Some((canonical_host, _)) = parse_canonical_https_origin(origin_url) else {
            return Err(format!(
                "AUTOFILL_UNTRUSTED_ORIGIN: '{origin_url}' is not a valid canonical HTTPS origin."
            ));
        };
        let is_verified_gov_origin = is_builtin_verified_gov_host(&canonical_host);
        let shapes = self.list_shapes();
        let mut by_kind: BTreeMap<String, String> = BTreeMap::new();
        for s in &shapes {
            by_kind
                .entry(s.shape.format_kind.clone())
                .or_insert_with(|| s.handle.clone());
        }

        let mut matched_actions = Vec::new();
        let mut missing_fields = Vec::new();
        let mut skipped_field_ids = Vec::new();

        for f in fields {
            let Some(target) = match_form_field_target(&f.label, &f.name, &f.input_type, &f.accept)
            else {
                skipped_field_ids.push(f.field_id.clone());
                continue;
            };
            let action_name = if target.is_document_upload {
                "attach_from_keychain"
            } else {
                "fill_from_keychain"
            };
            if let Some(handle) = by_kind.get(target.format_kind) {
                matched_actions.push(PlannedFormAction {
                    field_id: f.field_id.clone(),
                    label: f.label.clone(),
                    format_kind: target.format_kind.to_string(),
                    action: action_name.to_string(),
                    handle: Some(handle.clone()),
                    required: f.required,
                });
            } else {
                missing_fields.push(PlannedFormAction {
                    field_id: f.field_id.clone(),
                    label: f.label.clone(),
                    format_kind: target.format_kind.to_string(),
                    action: "ask_user_for_missing".to_string(),
                    handle: None,
                    required: f.required,
                });
            }
        }

        let human_submit_gates: Vec<String> = button_labels
            .iter()
            .filter(|b| is_final_legal_submit_label(b))
            .cloned()
            .collect();

        let (checklist, ssi_readiness_pct) = self.ssi_claim_readiness();
        let has_missing_required = missing_fields.iter().any(|m| m.required);
        let status = if has_missing_required {
            "missing_items".to_string()
        } else {
            "ready_to_stage".to_string()
        };

        Ok(BlindFormFillPlan {
            origin_url: origin_url.to_string(),
            canonical_host,
            is_verified_gov_origin,
            matched_actions,
            missing_fields,
            skipped_field_ids,
            human_submit_gates,
            ssi_readiness_pct,
            checklist,
            status,
            zero_plaintext_exposed: true,
        })
    }

    /// Evaluates SSI application readiness purely from shape metadata (zero plaintext).
    pub fn ssi_claim_readiness(&self) -> (Vec<ClaimChecklistItem>, u32) {
        let kinds: BTreeSet<String> = self
            .list_shapes()
            .into_iter()
            .map(|s| s.shape.format_kind)
            .collect();
        build_ssi_readiness_checklist(&kinds)
    }
}
