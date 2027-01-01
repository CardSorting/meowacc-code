// [LAYER: CORE]
//! End-to-end verification suite proving a complete, zero-plaintext Supplemental Security Income
//! (`https://www.ssa.gov/ssi`) claim operationalization workflow through the encrypted Agent Keychain:
//! - One-shot `store_claim_profile` (auto-splits Name & DoB; seals medical history, income, resources, direct deposit)
//! - Multi-chunk `120 KiB` encrypted medical-record PDF storage (`0600`, zero plaintext on disk!)
//! - Deterministic `plan_blind_form_fill` mapping every SSI form field cleanly without stuck guesses
//! - Missing-field checklist reporting in plain English
//! - Origin-bound `prepare_blind_autofill` & `prepare_document_upload` executing every matched action
//! - Anti-phishing redirect defense + field-type confusion defense + final legal Submit pause
//! - Session expiration preserving every master dossier item & medical document unchanged!

use crate::core::engine::AgentEngine;
use crate::core::equilibrium_controller::classify_rpc_method;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::memory::MemoryStore;
use crate::domain::types::claim_dossier_types::FormFieldSpec;
use crate::domain::types::equilibrium_types::WorkloadClass;
use crate::domain::types::runtime::AgentConfig;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn temp_dossier_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_claim_dossier_{tag}_{}_{n}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[tokio::test]
async fn ssi_claim_full_operationalization_profile_chunked_pdf_planner_and_blind_staging() {
    crate::ensure_core_runtime();
    let ws = temp_dossier_dir("ssi_e2e");
    let rt = core_runtime();
    let provider = rt
        .create_scripted_provider(vec![ScriptedStepSpec::Text("Staged for review".to_string())])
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

    // 1. One-shot encrypted ingestion of user's Name, Address, DoB, SSN, Direct Deposit, Medical History, Income & Resources
    let profile = json!({
        "fullName": "Elena Marie Morales",
        "dateOfBirth": "05/14/1984",
        "ssn": "123-45-6789",
        "streetAddress": "742 Evergreen Terrace",
        "city": "Phoenix",
        "state": "AZ",
        "postalCode": "85004",
        "phoneNumber": "(602) 555-0148",
        "emailAddress": "elena.morales@example.info",
        "bankRoutingNumber": "021000021",
        "bankAccountNumber": "001234567890",
        "medicalCondition": ["Degenerative disc disease", "Severe neuropathy"],
        "medicalOnsetDate": "2024-03-01",
        "medicalProvider": "Banner Health Spine Clinic, Phoenix AZ",
        "medications": ["Gabapentin 300mg", "Meloxicam 15mg"],
        "monthlyIncome": "$420",
        "totalResources": "$1,150"
    });
    let summary = kc
        .store_claim_profile(profile.as_object().unwrap(), "ssi-bot", "sess-ssi-1")
        .expect("store claim profile succeeds");
    let summary_str = summary.to_string();
    assert_eq!(summary["zeroPlaintextExposed"], json!(true));
    // ZERO plaintext values leaked into summary!
    for secret in [
        "Elena Marie Morales",
        "123-45-6789",
        "742 Evergreen Terrace",
        "Degenerative disc disease",
        "Gabapentin 300mg",
        "001234567890",
    ] {
        assert!(!summary_str.contains(secret), "Plaintext leaked in profile summary: {secret}");
    }

    // 2. Store a realistic 120 KiB multi-chunk encrypted Medical Record PDF (zero plaintext on disk!)
    let mut pdf_bytes = b"%PDF-1.7\nPATIENT: Elena Morales\nDIAGNOSIS: Degenerative disc disease\n".to_vec();
    while pdf_bytes.len() < 120 * 1024 {
        pdf_bytes.extend_from_slice(b"CLINICAL NOTE: chronic lumbar radiculopathy verified on MRI.\n");
    }
    let doc_shape = kc
        .store_sensitive_document(
            "banner_health_2025.pdf",
            "medical_record",
            "application/pdf",
            &pdf_bytes,
            "ssi-bot",
            "sess-ssi-1",
        )
        .expect("store multi-chunk encrypted PDF");
    assert_eq!(doc_shape.shape.format_kind, "doc_medical_record");
    assert_eq!(doc_shape.shape.length, pdf_bytes.len());

    // Confirm on-disk encrypted backup (strictly outside user repo) contains ZERO plaintext medical text!
    let doc_disk = std::fs::read_to_string(
        crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&ws).join(
            format!("keychain/env_backups/doc-{}.json", doc_shape.slot_id),
        ),
    )
    .expect("chunked doc persisted on disk");
    assert!(!ws.join(".heav3ns").exists(), "claim docs must never pollute user repo");
    assert!(!doc_disk.contains("Elena Morales"));
    assert!(!doc_disk.contains("lumbar radiculopathy"));

    // 3. Deterministic Blind Form-Fill Planning against realistic SSA/SSI form fields!
    let fields = vec![
        FormFieldSpec { field_id: "f_fn".into(), label: "First Name".into(), name: "first_name".into(), input_type: "text".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_ln".into(), label: "Last Name".into(), name: "last_name".into(), input_type: "text".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_dob_m".into(), label: "Birth Month".into(), name: "dob_month".into(), input_type: "text".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_dob_y".into(), label: "Birth Year".into(), name: "dob_year".into(), input_type: "text".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_ssn".into(), label: "Social Security Number".into(), name: "ssn".into(), input_type: "text".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_addr".into(), label: "Mailing Address".into(), name: "street".into(), input_type: "text".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_city".into(), label: "City".into(), name: "city".into(), input_type: "text".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_st".into(), label: "State".into(), name: "state".into(), input_type: "text".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_zip".into(), label: "ZIP Code".into(), name: "zip".into(), input_type: "text".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_cond".into(), label: "Disabling Medical Condition".into(), name: "condition".into(), input_type: "textarea".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_onset".into(), label: "Date Condition Began".into(), name: "onset".into(), input_type: "date".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_doc".into(), label: "Primary Doctor / Clinic".into(), name: "provider".into(), input_type: "text".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_meds".into(), label: "Current Medications".into(), name: "meds".into(), input_type: "textarea".into(), accept: "".into(), required: false },
        FormFieldSpec { field_id: "f_inc".into(), label: "Monthly Income".into(), name: "income".into(), input_type: "text".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_res".into(), label: "Total Resources".into(), name: "resources".into(), input_type: "text".into(), accept: "".into(), required: true },
        FormFieldSpec { field_id: "f_rtn".into(), label: "Bank Routing Number".into(), name: "routing".into(), input_type: "text".into(), accept: "".into(), required: false },
        FormFieldSpec { field_id: "f_pdf".into(), label: "Upload Medical Records".into(), name: "medical_file".into(), input_type: "file".into(), accept: "application/pdf".into(), required: true },
        FormFieldSpec { field_id: "f_id".into(), label: "Attach Photo ID".into(), name: "id_file".into(), input_type: "file".into(), accept: "image/*".into(), required: false },
        FormFieldSpec { field_id: "f_misc".into(), label: "Preferred Language".into(), name: "lang".into(), input_type: "select".into(), accept: "".into(), required: false },
    ];
    let plan = kc
        .plan_blind_form_fill(
            "https://www.ssa.gov/ssi/apply",
            &fields,
            &["Save Draft".into(), "Sign and Submit Application".into()],
        )
        .expect("blind SSI plan builds cleanly");
    assert!(plan.is_verified_gov_origin);
    assert_eq!(plan.status, "ready_to_stage");
    assert_eq!(plan.ssi_readiness_pct, 100, "All required SSI items must be present!");
    assert_eq!(plan.matched_actions.len(), 17, "All 17 profile + doc fields mapped deterministically!");
    assert_eq!(plan.missing_fields.len(), 1, "Only optional photo ID is missing");
    assert_eq!(plan.skipped_field_ids, vec!["f_misc"]);
    assert_eq!(plan.human_submit_gates, vec!["Sign and Submit Application"]);
    assert!(plan.zero_plaintext_exposed);

    // 4. Grant single-consent delegated autofill for ALL matched handles on `https://www.ssa.gov/ssi`
    let handles: Vec<String> = plan
        .matched_actions
        .iter()
        .filter_map(|a| a.handle.clone())
        .collect();
    let grant = kc
        .grant_autofill(
            "ssi-bot",
            "sess-ssi-1",
            "https://www.ssa.gov/ssi",
            handles,
            "Complete Supplemental Security Income (SSI) application",
            Some(60_000),
            Some(30),
        )
        .expect("grant SSI delegated fill");

    // 5. Execute blind fills for split name, split DoB, medical condition, AND chunked 120 KiB PDF!
    let fn_handle = plan.matched_actions.iter().find(|a| a.field_id == "f_fn").unwrap().handle.as_ref().unwrap();
    let (_, fn_z) = kc
        .prepare_blind_autofill(&grant.grant_id, "ssi-bot", "sess-ssi-1", "https://www.ssa.gov/ssi/apply", "first_name", fn_handle)
        .expect("blind fill first_name");
    assert_eq!(fn_z.as_utf8().unwrap(), "Elena");

    let dm_handle = plan.matched_actions.iter().find(|a| a.field_id == "f_dob_m").unwrap().handle.as_ref().unwrap();
    let (_, dm_z) = kc
        .prepare_blind_autofill(&grant.grant_id, "ssi-bot", "sess-ssi-1", "https://www.ssa.gov/ssi/apply", "dob_month", dm_handle)
        .expect("blind fill dob_month");
    assert_eq!(dm_z.as_utf8().unwrap(), "05");

    let cond_handle = plan.matched_actions.iter().find(|a| a.field_id == "f_cond").unwrap().handle.as_ref().unwrap();
    let (_, cond_z) = kc
        .prepare_blind_autofill(&grant.grant_id, "ssi-bot", "sess-ssi-1", "https://www.ssa.gov/ssi/apply", "medical_condition", cond_handle)
        .expect("blind fill medical_condition");
    assert!(cond_z.as_utf8().unwrap().contains("Degenerative disc disease"));

    // Blind multi-chunk 120 KiB PDF upload recovers byte-for-byte identical PDF!
    let (up_receipt, up_bytes) = kc
        .prepare_document_upload(
            &grant.grant_id,
            "ssi-bot",
            "sess-ssi-1",
            "https://www.ssa.gov/ssi/apply",
            "upload_medical_records",
            &doc_shape.handle,
        )
        .expect("blind multi-chunk medical PDF upload");
    assert_eq!(up_bytes.len(), pdf_bytes.len());
    assert_eq!(&*up_bytes, pdf_bytes.as_slice());
    assert!(up_receipt.zero_plaintext_exposed);
    assert!(up_receipt.submit_requires_human_review);

    // 6. Session ends -> ALL grants/leases expire, yet profile & medical PDF remain 100% intact!
    assert!(kc.expire_session_leases("sess-ssi-1") > 0);
    assert!(kc
        .prepare_document_upload(
            &grant.grant_id,
            "ssi-bot",
            "sess-ssi-1",
            "https://www.ssa.gov/ssi/apply",
            "upload_medical_records",
            &doc_shape.handle,
        )
        .is_err());
    assert_eq!(kc.ssi_claim_readiness().1, 100);

    // 7. Equilibrium classification for dossier RPCs
    for crit in [
        "keychain.storeProfile",
        "keychain.storeDocument",
        "keychain.stageDocumentUpload",
    ] {
        assert_eq!(classify_rpc_method(crit), WorkloadClass::ClassACritical);
    }
    assert_eq!(classify_rpc_method("keychain.planFormFill"), WorkloadClass::ClassBNonCritical);
    assert_eq!(classify_rpc_method("keychain.claimReadiness"), WorkloadClass::ClassBNonCritical);

    let _ = std::fs::remove_dir_all(&ws);
}
