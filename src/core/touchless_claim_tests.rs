// [LAYER: CORE]
//! Verification suite for the Phased, Trauma-Informed, Zero-Repetition, Touchless SSI Claim Engine:
//! - Blind local document drop folder sweep (magic bytes + filename classification, zero LLM exposure,
//!   originals untouched, chunked `0600` encrypted storage, zero plaintext on disk!)
//! - Medical-history shielding (attached medical record PDF automatically suppresses medical prompts
//!   so disabled users never have to re-type or relive traumatic history!)
//! - Hard anti-repetition guard (blocks re-asking answered OR compassionately deferred fields)
//! - Single-question calm pacing (at most one plain-English question at a time, easy -> sensitive)
//! - Durable encrypted checkpoint resume across fresh `AgentKeychain` restarts (zero lost progress)
//! - Helper/caregiver role isolation + Equilibrium `ClassACritical` safety classification.

use crate::core::agent_keychain::AgentKeychain;
use crate::core::engine::AgentEngine;
use crate::core::equilibrium_controller::classify_rpc_method;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::memory::MemoryStore;
use crate::domain::types::claim_workflow_types::{ClaimPhase, HelperRole};
use crate::domain::types::equilibrium_types::WorkloadClass;
use crate::domain::types::runtime::AgentConfig;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn temp_touchless_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_touchless_claim_{tag}_{}_{n}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[tokio::test]
async fn touchless_ssi_claim_folder_sweep_medical_shield_zero_repeat_and_durable_resume() {
    crate::ensure_core_runtime();
    let ws = temp_touchless_dir("e2e");
    let drop_dir = ws.join("my_ssi_papers");
    std::fs::create_dir_all(&drop_dir).unwrap();

    // Seed realistic sensitive papers into the user's drop folder (never modified!)
    let med_pdf = b"%PDF-1.7\nTRAUMATIC MEDICAL HISTORY: chronic severe PTSD and spinal injury.\n".to_vec();
    let rx_txt = b"Gabapentin 300mg, Sertraline 50mg\n".to_vec();
    let id_png = [0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4];
    let med_path = drop_dir.join("clinic_medical_records_2025.pdf");
    std::fs::write(&med_path, &med_pdf).unwrap();
    std::fs::write(drop_dir.join("pharmacy_medications.txt"), &rx_txt).unwrap();
    std::fs::write(drop_dir.join("state_photo_id.png"), id_png).unwrap();

    let rt = core_runtime();
    let provider = rt
        .create_scripted_provider(vec![ScriptedStepSpec::Text("Calmly ready".to_string())])
        .as_llm_provider();
    let memory = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
    let engine = Arc::new(AgentEngine::with_shared_substrate(
        ws.clone(),
        AgentConfig::default(),
        provider,
        memory,
        tools,
    ));
    let kc = &engine.tools.agent_keychain;

    // 1. Start calm claim with TrustedCaregiver helper role
    let start = kc
        .start_or_resume_touchless_claim(
            "elena-ssi-2026",
            "https://www.ssa.gov/ssi",
            HelperRole::TrustedCaregiver,
            true,
        )
        .expect("start calm claim");
    assert!(start.zero_trauma_echo_guarantee);
    assert!(start.zero_plaintext_exposed);
    assert_eq!(start.state.helper_role, HelperRole::TrustedCaregiver);
    // First gentle step invites dropping saved papers BEFORE asking any medical question!
    assert_eq!(
        start.next_gentle_prompt.as_ref().unwrap().field_kind,
        "doc_medical_record"
    );

    // 2. Blind local folder sweep ingests all 3 papers WITHOUT echoing any traumatic medical text!
    let sweep = kc
        .sweep_claim_documents_folder("elena-ssi-2026", &drop_dir, "ssi-bot", "sess-1")
        .expect("sweep drop folder");
    assert_eq!(sweep["ingestedCount"], json!(3));
    assert_eq!(sweep["originalsUntouched"], json!(true));
    assert_eq!(sweep["zeroTraumaEcho"], json!(true));
    let sweep_str = sweep.to_string();
    assert!(!sweep_str.contains("PTSD"));
    assert!(!sweep_str.contains("spinal injury"));
    assert!(!sweep_str.contains("Sertraline"));
    assert_eq!(std::fs::read(&med_path).unwrap(), med_pdf, "Original PDF must remain untouched!");

    // Medical history is now AUTOMATICALLY shielded — anti-repeat guard blocks asking medical questions!
    assert!(kc
        .check_question_not_repeated("elena-ssi-2026", "medical_condition")
        .unwrap_err()
        .contains("ANTI_REPEAT_GUARD"));
    assert!(kc
        .check_question_not_repeated("elena-ssi-2026", "medical_onset_date")
        .unwrap_err()
        .contains("ANTI_REPEAT_GUARD"));
    assert!(kc
        .check_question_not_repeated("elena-ssi-2026", "medical_provider")
        .unwrap_err()
        .contains("ANTI_REPEAT_GUARD"));

    // Next gentle prompt moves smoothly to easy non-traumatic `full_name`!
    let status_after_sweep = kc.touchless_claim_status("elena-ssi-2026").unwrap();
    assert!(status_after_sweep.medical_history_shielded_by_docs);
    assert_eq!(
        status_after_sweep.next_gentle_prompt.as_ref().unwrap().field_kind,
        "full_name"
    );
    assert_eq!(status_after_sweep.state.current_phase, ClaimPhase::BasicIdentity);

    // 3. Compassionate deferral ("Skip for now") guarantees user is NEVER nagged again!
    let deferred = kc
        .defer_claim_field("elena-ssi-2026", "ssn")
        .expect("defer ssn compassionately");
    assert!(deferred.state.deferred_kinds.contains("ssn"));
    assert!(kc
        .check_question_not_repeated("elena-ssi-2026", "ssn")
        .unwrap_err()
        .contains("ANTI_REPEAT_GUARD"));

    // 4. Record profile answers & staged form fields -> auto-advances without repeating a single item!
    let profile = json!({
        "fullName": "Elena Morales",
        "phoneNumber": "(602) 555-0148",
        "streetAddress": "742 Evergreen Terrace",
        "city": "Phoenix",
        "state": "AZ",
        "postalCode": "85004",
        "dateOfBirth": "1984-05-14",
        "monthlyIncome": "420",
        "totalResources": "1150"
    });
    let _ = kc
        .store_claim_profile(profile.as_object().unwrap(), "ssi-bot", "sess-1")
        .unwrap();
    let staged = kc
        .record_staged_claim_fields(
            "elena-ssi-2026",
            &["f_fn".into(), "f_ln".into(), "f_pdf".into()],
        )
        .unwrap();
    assert_eq!(staged.state.current_phase, ClaimPhase::CalmHumanReviewAndSubmit);
    assert!(staged.ready_for_human_submit);
    assert!(staged.next_gentle_prompt.is_none(), "Zero unnecessary prompts when ready!");

    // 5. Durable fatigue/restart resume: brand-new AgentKeychain reloads encrypted checkpoint cleanly!
    let kc2 = AgentKeychain::new_ephemeral();
    kc2.attach_workspace(&ws).expect("reload keychain");
    let resumed = kc2
        .touchless_claim_status("elena-ssi-2026")
        .expect("resume encrypted claim checkpoint");
    assert_eq!(resumed.state.current_phase, ClaimPhase::CalmHumanReviewAndSubmit);
    assert!(resumed.state.deferred_kinds.contains("ssn"));
    assert_eq!(resumed.state.staged_field_ids.len(), 3);
    assert_eq!(resumed.documents_attached_count, 3);
    assert!(resumed.state.repeat_questions_prevented >= 4);

    // Encrypted checkpoint on disk (strictly outside user repo) contains ZERO plaintext!
    let disk_state = std::fs::read_to_string(
        crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&ws)
            .join("keychain/env_backups/claim-elena-ssi-2026.json"),
    )
    .unwrap();
    assert!(!ws.join(".heav3ns").exists(), "claim checkpoints must never pollute user repo");
    assert!(!disk_state.contains("Elena Morales"));
    assert!(!disk_state.contains("PTSD"));

    // 6. Equilibrium ClassACritical classification for touchless claim RPCs
    for crit in [
        "keychain.claimStartOrResume",
        "keychain.claimSweepDocs",
        "keychain.claimDeferField",
        "keychain.claimRecordStaged",
    ] {
        assert_eq!(classify_rpc_method(crit), WorkloadClass::ClassACritical);
    }
    assert_eq!(classify_rpc_method("keychain.claimStatus"), WorkloadClass::ClassBNonCritical);
    assert_eq!(classify_rpc_method("keychain.claimCheckNoRepeat"), WorkloadClass::ClassBNonCritical);

    let _ = std::fs::remove_dir_all(&ws);
}
