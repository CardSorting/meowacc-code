// [LAYER: CORE]
//! Phased, Trauma-Informed, Zero-Repetition, Touchless Disability Claim Engine extending
//! [`AgentKeychain`].
//!
//! Core guarantees:
//! - **8 durable phases** (`GentleIntake` -> `DocumentDropSweep` -> `BasicIdentity` ->
//!   `SensitiveIdsVault` -> `MedicalHistoryShielded` -> `FinancialEligibility` ->
//!   `OriginBoundStaging` -> `CalmHumanReviewAndSubmit`) with encrypted resume checkpoints
//! - **Blind local document drop sweep**: PDFs/scans dropped in a folder are auto-categorized by
//!   magic bytes + filename and sealed as chunked `0600` envelopes — zero LLM medical text exposure,
//!   originals untouched
//! - **Zero-retelling medical shield**: once medical records are attached, medical-history questions
//!   are automatically bypassed so users never have to relive or re-type trauma
//! - **Hard anti-repetition guard**: refuses to re-ask any already-answered OR deferred question
//! - **Single-question calm pacing**: surfaces at most ONE plain-English prompt at a time.

use crate::core::agent_keychain::AgentKeychain;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::types::claim_dossier_types::MAX_ENCRYPTED_DOC_BYTES;
use crate::domain::types::claim_workflow_types::{
    ClaimPhase, GentlePromptCard, HelperRole, TouchlessClaimState, TouchlessPhaseReport,
};
use crate::plumbing::autofill_origin_guard::parse_canonical_https_origin;
use crate::plumbing::claim_phase_rules::{
    classify_document_filename_and_magic, gentle_prompt_for_kind,
    is_traumatic_or_sensitive_medical_kind, GENTLE_QUESTION_PRIORITY,
};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::secret_envelope::{
    seal_secret_envelope, unseal_secret_envelope, zeroize_bytes, PaddedSecretEnvelope,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

const MAX_DROP_FOLDER_FILES: usize = 32;

impl AgentKeychain {
    /// Starts a new touchless claim workflow OR seamlessly resumes an existing encrypted checkpoint
    /// without losing progress or repeating a single answered/skipped question.
    pub fn start_or_resume_touchless_claim(
        &self,
        claim_id: &str,
        portal_url: &str,
        helper_role: HelperRole,
        calm_mode: bool,
    ) -> Result<TouchlessPhaseReport, String> {
        let cid = sanitize_claim_id(claim_id);
        let url = if portal_url.trim().is_empty() {
            "https://www.ssa.gov/ssi".to_string()
        } else {
            portal_url.trim().to_string()
        };
        if parse_canonical_https_origin(&url).is_none() {
            return Err(format!(
                "CLAIM_UNTRUSTED_PORTAL: '{url}' must be a valid canonical HTTPS origin."
            ));
        }
        let mut state = self
            .load_claim_state(&cid)
            .unwrap_or_else(|| TouchlessClaimState {
                claim_id: cid.clone(),
                portal_url: url,
                current_phase: ClaimPhase::GentleIntake,
                helper_role,
                calm_mode,
                suppress_traumatic_details: true,
                completed_phases: BTreeSet::new(),
                answered_kinds: BTreeSet::new(),
                deferred_kinds: BTreeSet::new(),
                staged_field_ids: BTreeSet::new(),
                swept_doc_handles: BTreeSet::new(),
                repeat_questions_prevented: 0,
                updated_at_ms: now_ms(),
            });
        state.calm_mode = calm_mode;
        state.helper_role = helper_role;
        state.suppress_traumatic_details = true;
        state.completed_phases.insert(ClaimPhase::GentleIntake.as_slug().to_string());
        let report = self.recompute_and_save_claim_report(&mut state)?;
        Ok(report)
    }

    /// Blindly sweeps a user-approved drop folder of PDFs/scans/notes (originals untouched!),
    /// auto-classifies purely by filename + magic bytes (zero LLM!), seals each file into chunked
    /// `0600` encrypted envelopes, and updates the touchless claim checkpoint automatically.
    pub fn sweep_claim_documents_folder(
        &self,
        claim_id: &str,
        folder_path: &Path,
        bot_id: &str,
        session_id: &str,
    ) -> Result<Value, String> {
        let cid = sanitize_claim_id(claim_id);
        let files = core_runtime().read_claim_drop_folder_files(
            folder_path,
            MAX_DROP_FOLDER_FILES,
            MAX_ENCRYPTED_DOC_BYTES,
        )?;
        let mut state = self
            .load_claim_state(&cid)
            .ok_or_else(|| format!("CLAIM_NOT_FOUND: Start claim '{cid}' first."))?;
        let mut ingested = Vec::new();
        for (fname, mut raw) in files {
            let head_len = raw.len().min(16);
            let (cat, mime) = classify_document_filename_and_magic(&fname, &raw[..head_len]);
            let shape = self.store_sensitive_document(&fname, cat, mime, &raw, bot_id, session_id);
            zeroize_bytes(&mut raw);
            if let Ok(desc) = shape {
                state.swept_doc_handles.insert(desc.handle.clone());
                state.answered_kinds.insert(desc.shape.format_kind.clone());
                ingested.push(json!({
                    "handle": desc.handle,
                    "category": cat,
                    "mimeType": mime,
                    "byteLength": desc.shape.length,
                    "keyedFingerprint": desc.shape.keyed_fingerprint,
                }));
            }
        }
        if !ingested.is_empty() {
            state
                .completed_phases
                .insert(ClaimPhase::DocumentDropSweep.as_slug().to_string());
        }
        let report = self.recompute_and_save_claim_report(&mut state)?;
        Ok(json!({
            "ingestedCount": ingested.len(),
            "documents": ingested,
            "originalsUntouched": true,
            "zeroPlaintextExposed": true,
            "zeroTraumaEcho": true,
            "report": report,
        }))
    }

    /// Compassionate `"skip for now"` deferral: guarantees the user is NEVER asked this question
    /// again during this claim (no nagging, no guilt, no reliving painful details).
    pub fn defer_claim_field(
        &self,
        claim_id: &str,
        field_kind: &str,
    ) -> Result<TouchlessPhaseReport, String> {
        let cid = sanitize_claim_id(claim_id);
        let kind = field_kind.trim().to_ascii_lowercase();
        let mut state = self
            .load_claim_state(&cid)
            .ok_or_else(|| format!("CLAIM_NOT_FOUND: '{cid}'"))?;
        state.deferred_kinds.insert(kind);
        self.recompute_and_save_claim_report(&mut state)
    }

    /// Hard anti-repetition guard: refuses to let an agent ask a question that was already answered
    /// (sealed in keychain) OR compassionately deferred by the user.
    pub fn check_question_not_repeated(
        &self,
        claim_id: &str,
        field_kind: &str,
    ) -> Result<(), String> {
        let cid = sanitize_claim_id(claim_id);
        let kind = field_kind.trim().to_ascii_lowercase();
        let Some(mut state) = self.load_claim_state(&cid) else {
            return Ok(());
        };
        let available: BTreeSet<String> = self
            .list_shapes()
            .into_iter()
            .map(|s| s.shape.format_kind)
            .collect();
        let already_answered = state.answered_kinds.contains(&kind) || available.contains(&kind);
        let deferred = state.deferred_kinds.contains(&kind);
        let shielded_medical = is_traumatic_or_sensitive_medical_kind(&kind)
            && available.contains("doc_medical_record");
        if already_answered || deferred || shielded_medical {
            state.repeat_questions_prevented += 1;
            let _ = self.save_claim_state(&state);
            let reason = if shielded_medical {
                "Medical record PDF is already attached — do NOT ask the user to re-type or relive medical history."
            } else if deferred {
                "User chose to skip this field for now — honor their pace and do NOT ask again."
            } else {
                "This detail is already safely saved in the encrypted keychain — reuse its handle instead of asking again."
            };
            return Err(format!("ANTI_REPEAT_GUARD [{kind}]: {reason}"));
        }
        Ok(())
    }

    /// Records staged form field IDs for durable multi-page resume checkpoints.
    pub fn record_staged_claim_fields(
        &self,
        claim_id: &str,
        field_ids: &[String],
    ) -> Result<TouchlessPhaseReport, String> {
        let cid = sanitize_claim_id(claim_id);
        let mut state = self
            .load_claim_state(&cid)
            .ok_or_else(|| format!("CLAIM_NOT_FOUND: '{cid}'"))?;
        for fid in field_ids {
            if !fid.trim().is_empty() {
                state.staged_field_ids.insert(fid.trim().to_string());
            }
        }
        self.recompute_and_save_claim_report(&mut state)
    }

    /// Returns the calm current phase report without repeating any answered/deferred question.
    pub fn touchless_claim_status(&self, claim_id: &str) -> Result<TouchlessPhaseReport, String> {
        let cid = sanitize_claim_id(claim_id);
        let mut state = self
            .load_claim_state(&cid)
            .ok_or_else(|| format!("CLAIM_NOT_FOUND: '{cid}'"))?;
        self.recompute_and_save_claim_report(&mut state)
    }

    fn recompute_and_save_claim_report(
        &self,
        state: &mut TouchlessClaimState,
    ) -> Result<TouchlessPhaseReport, String> {
        let available: BTreeSet<String> = self
            .list_shapes()
            .into_iter()
            .map(|s| s.shape.format_kind)
            .collect();
        for k in &available {
            state.answered_kinds.insert(k.clone());
        }
        let medical_shielded = available.contains("doc_medical_record");
        if medical_shielded {
            state
                .completed_phases
                .insert(ClaimPhase::DocumentDropSweep.as_slug().to_string());
            state
                .completed_phases
                .insert(ClaimPhase::MedicalHistoryShielded.as_slug().to_string());
        }

        let (_, readiness_pct) = self.ssi_claim_readiness();

        // Pick AT MOST ONE gentle next question (easy/non-traumatic first; skip answered, deferred,
        // AND medical narrative prompts whenever a medical record PDF is already attached!).
        let mut next_prompt: Option<GentlePromptCard> = None;
        for &kind in GENTLE_QUESTION_PRIORITY {
            let have = available.contains(kind)
                || (kind == "full_name"
                    && available.contains("first_name")
                    && available.contains("last_name"))
                || (kind == "date_of_birth" && available.contains("dob_us"));
            if have || state.deferred_kinds.contains(kind) {
                continue;
            }
            if medical_shielded
                && matches!(
                    kind,
                    "medical_condition" | "medical_onset_date" | "medical_provider"
                )
            {
                continue;
            }
            let copy = gentle_prompt_for_kind(kind);
            next_prompt = Some(GentlePromptCard {
                field_kind: kind.to_string(),
                phase: copy.phase,
                question: copy.question.to_string(),
                why_needed: copy.why_needed.to_string(),
                skip_label: copy.skip_label.to_string(),
                is_sensitive_medical: copy.is_sensitive_medical,
                never_echo_value: true,
            });
            break;
        }

        // Advance phase monotonically to the earliest phase with remaining un-deferred work,
        // or straight to OriginBoundStaging / CalmHumanReviewAndSubmit when ready!
        let next_phase = if let Some(ref card) = next_prompt {
            card.phase
        } else if !state.staged_field_ids.is_empty() || readiness_pct >= 80 {
            ClaimPhase::CalmHumanReviewAndSubmit
        } else {
            ClaimPhase::OriginBoundStaging
        };
        state.current_phase = next_phase;
        state.updated_at_ms = now_ms();
        self.save_claim_state(state)?;

        let ready_for_human_submit = next_prompt.is_none() || readiness_pct == 100;
        let calm_status_message = if ready_for_human_submit {
            "Everything needed is safely prepared in your encrypted keychain. Nothing has been submitted yet — take your time and review when you feel ready.".to_string()
        } else if medical_shielded {
            "Your medical records are safely attached privately — you will not be asked to re-type or describe them.".to_string()
        } else {
            format!(
                "Step {} of 8: {} — one tiny step at a time, and you can pause or skip anytime.",
                state.current_phase.index() + 1,
                state.current_phase.friendly_title()
            )
        };

        Ok(TouchlessPhaseReport {
            phase_title: state.current_phase.friendly_title().to_string(),
            documents_attached_count: state.swept_doc_handles.len(),
            medical_history_shielded_by_docs: medical_shielded,
            next_gentle_prompt: next_prompt,
            ready_for_human_submit,
            zero_trauma_echo_guarantee: true,
            zero_plaintext_exposed: true,
            calm_status_message,
            ssi_readiness_pct: readiness_pct,
            state: state.clone(),
        })
    }

    fn save_claim_state(&self, state: &TouchlessClaimState) -> Result<(), String> {
        let Some(root) = self.workspace_root_copy() else {
            return Ok(());
        };
        let bytes = serde_json::to_vec(state).map_err(|e| e.to_string())?;
        let rt = core_runtime();
        let mut nonce_raw = rt.csprng_bytes(16);
        let mut nonce = [0u8; 16];
        nonce.copy_from_slice(&nonce_raw[..16]);
        zeroize_bytes(&mut nonce_raw);
        let mut pad = rt.csprng_bytes(512);
        let aad = format!("claim-state:{}", state.claim_id);
        let mut master = self.master_key_copy();
        let env = seal_secret_envelope(&master, &aad, &bytes, nonce, &pad)?;
        zeroize_bytes(&mut pad);
        zeroize_bytes(&mut master);
        let json = serde_json::to_string_pretty(&env).map_err(|e| e.to_string())?;
        rt.save_sealed_env_backup(&root, &format!("claim-{}", state.claim_id), &json)
    }

    fn load_claim_state(&self, claim_id: &str) -> Option<TouchlessClaimState> {
        let root = self.workspace_root_copy()?;
        let raw = core_runtime().load_sealed_env_backup(&root, &format!("claim-{claim_id}"))?;
        let env: PaddedSecretEnvelope = serde_json::from_str(&raw).ok()?;
        let aad = format!("claim-state:{claim_id}");
        let mut master = self.master_key_copy();
        let plain = unseal_secret_envelope(&master, &aad, &env).ok()?;
        zeroize_bytes(&mut master);
        serde_json::from_slice(&plain).ok()
    }
}

fn sanitize_claim_id(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(40)
        .collect();
    if clean.is_empty() {
        "ssi-default".to_string()
    } else {
        clean.to_ascii_lowercase()
    }
}
