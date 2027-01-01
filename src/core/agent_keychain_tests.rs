// [LAYER: CORE]
//! Exhaustive verification suite for the Sovereign Agent Keychain:
//! - Padded Compressor + fixed-bucket Encrypt-then-MAC (`HKC1`) + tamper & AAD slot-binding proofs
//! - Blind shape-only inspection (zero random secret chars, keyed HMAC fingerprint)
//! - Session lease expiration/exhaustion/cross-bot denial preserving unchanged master secrets
//! - Zero-plaintext disk persistence (`vault.json` mode `0600`) & fresh-instance reload
//! - Seamless user-pasted secret auto-vaulting inside `AgentEngine::tick` (never exposed or blocked)
//! - Blind `.env` protection across `view_file`, `grep_search`, and live macOS Seatbelt kernel denials
//! - Blind host-side `secretRefs` env injection + multi-encoding reflection scrubbing (raw/base64/hex/URL/reversed)
//! - Instantaneous lease revocation on Titan quarantine/freeze
//! - Equilibrium `ClassACritical` safety classification for `keychain.*` RPCs.

use crate::core::agent_keychain::AgentKeychain;
use crate::core::engine::AgentEngine;
use crate::core::equilibrium_controller::classify_rpc_method;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::memory::MemoryStore;
use crate::domain::types::equilibrium_types::WorkloadClass;
use crate::domain::types::keychain_types::SecretLeaseState;
use crate::domain::types::runtime::{
    AgentConfig, EngineTickInput, ExecutionAuthorityLevel, ExecutionPosture,
};
use crate::plumbing::pii_and_env_merge::{
    is_valid_iban, is_valid_ssn, luhn_valid, scan_pii_spans, scrub_high_confidence_pii,
    scrub_reflections_borrowed,
};
use crate::plumbing::secret_envelope::{seal_secret_envelope, unseal_secret_envelope};
use crate::plumbing::text_tokens::encode_base64;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn temp_kch_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_agent_keychain_{tag}_{}_{n}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn json_map(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

#[test]
fn padded_envelope_fixed_buckets_tamper_resistance_and_slot_aad_binding() {
    let master = [0x42u8; 32];
    let nonce1 = [0x11u8; 16];
    let nonce2 = [0x22u8; 16];
    let pad = [0xABu8; 256];

    let short_env =
        seal_secret_envelope(&master, "slot-a", b"short-key", nonce1, &pad).expect("seal short");
    let med_secret = "sk-proj-1234567890abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let med_env = seal_secret_envelope(&master, "slot-a", med_secret.as_bytes(), nonce2, &pad)
        .expect("seal medium");

    // Both fit inside the exact same 256-byte padded ciphertext bucket (defeats length oracle!)
    assert_eq!(short_env.bucket_size, 256);
    assert_eq!(med_env.bucket_size, 256);
    assert_eq!(short_env.ciphertext_b64.len(), med_env.ciphertext_b64.len());

    // Round-trip unseal succeeds cleanly
    let unsealed =
        unseal_secret_envelope(&master, "slot-a", &med_env).expect("valid unseal succeeds");
    assert_eq!(unsealed.as_utf8().unwrap(), med_secret);

    // Slot AAD binding: copying ciphertext to slot-b MUST fail MAC verification!
    assert!(unseal_secret_envelope(&master, "slot-b", &med_env)
        .unwrap_err()
        .contains("KEYCHAIN_MAC_VERIFICATION_FAILED"));

    // 1-bit tamper in MAC fails constant-time verification
    let mut bad_mac = med_env.clone();
    let tail_char = if med_env.mac_hex.ends_with('f') { '0' } else { 'f' };
    bad_mac.mac_hex = format!("{}{}", &med_env.mac_hex[..med_env.mac_hex.len() - 1], tail_char);
    assert!(unseal_secret_envelope(&master, "slot-a", &bad_mac).is_err());

    // Multi-encoding reflection scrubber catches raw, base64, base64url, hex, and reversed leaks!
    let secret = "sk-proj-VerySecretToken9988776655";
    let b64 = encode_base64(secret.as_bytes());
    let b64url = b64.replace('+', "-").replace('/', "_").trim_end_matches('=').to_string();
    let hex_l = crate::plumbing::secret_envelope::bytes_to_hex(secret.as_bytes());
    let rev: String = secret.chars().rev().collect();
    let leak = format!("raw={secret} b64={b64} b64url={b64url} hex={hex_l} rev={rev}");
    let scrubbed = scrub_reflections_borrowed(
        &leak,
        &[("kch://env/TEST", "openai_project_api_key", secret)],
    );
    assert!(!scrubbed.contains(secret));
    assert!(!scrubbed.contains(&b64));
    assert!(!scrubbed.contains(&b64url));
    assert!(!scrubbed.contains(&hex_l));
    assert!(!scrubbed.contains(&rev));
    assert!(scrubbed.contains("[VAULTED: kch://env/TEST"));
}

#[test]
fn session_expiry_exhaustion_isolation_and_zero_plaintext_persistence() {
    crate::ensure_core_runtime();
    let ws = temp_kch_dir("persist");
    let secret_val = "sk-ant-api03-SuperSecretAnthropicValue1234567890";

    let kc = AgentKeychain::new_ephemeral();
    kc.attach_workspace(&ws).expect("attach workspace");
    let (shape, lease1) = kc
        .store_secret("ANTHROPIC_API_KEY", "env", secret_val, "bot-a", "sess-1", Some(60_000), Some(1))
        .expect("store secret");

    // Shape reveals format/length/bucket/keyed-fp ONLY — zero random secret body!
    assert_eq!(shape.shape.format_kind, "anthropic_api_key");
    assert_eq!(shape.shape.length, secret_val.len());
    assert!(!shape.shape.pattern_mask.contains("SuperSecret"));
    assert_eq!(lease1.state, SecretLeaseState::Active);

    // Persisted vault.json on disk (strictly outside the user repo) contains ZERO plaintext!
    let vault_json = std::fs::read_to_string(
        crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&ws)
            .join("keychain/vault.json"),
    )
    .expect("vault.json exists");
    assert!(!ws.join(".heav3ns").exists(), "keychain vault must never pollute user repo");
    assert!(!vault_json.contains(secret_val));
    assert!(!vault_json.contains("SuperSecret"));

    // Cross-bot isolation: bot-b cannot materialize bot-a's lease!
    assert!(kc
        .materialize_for_host(&shape.handle, "bot-b", "sess-1", "env")
        .is_err());

    // First use succeeds, second use hits Exhausted (max_uses=1), master remains intact!
    let z = kc
        .materialize_for_host(&shape.handle, "bot-a", "sess-1", "env")
        .expect("first materialization succeeds");
    assert_eq!(z.as_utf8().unwrap(), secret_val);
    assert!(kc
        .materialize_for_host(&shape.handle, "bot-a", "sess-1", "env")
        .is_err());

    // Grant new lease in sess-2, expire sess-2, verify master stays 100% intact across reload!
    let _l2 = kc
        .grant_lease(&shape.handle, "bot-a", "sess-2", Some(60_000), Some(5), vec!["env".to_string()])
        .expect("grant sess-2 lease");
    assert_eq!(kc.expire_session_leases("sess-2"), 1);
    assert!(kc
        .materialize_for_host(&shape.handle, "bot-a", "sess-2", "env")
        .is_err());

    // Fresh AgentKeychain instance reloads the unchanged sealed master secret cleanly!
    let kc2 = AgentKeychain::new_ephemeral();
    kc2.attach_workspace(&ws).expect("reload workspace");
    let reloaded_shapes = kc2.list_shapes();
    assert_eq!(reloaded_shapes.len(), 1);
    assert_eq!(reloaded_shapes[0].handle, shape.handle);
    assert_eq!(reloaded_shapes[0].active_lease_count, 0);
    let _ = kc2
        .grant_lease(&shape.handle, "bot-c", "sess-3", Some(60_000), Some(2), vec!["env".to_string()])
        .expect("grant sess-3 lease");
    let z2 = kc2
        .materialize_for_host(&shape.handle, "bot-c", "sess-3", "env")
        .expect("materialize unchanged master secret in new session");
    assert_eq!(z2.as_utf8().unwrap(), secret_val);

    // Equilibrium classification for keychain.* RPCs
    for crit in [
        "keychain.status",
        "keychain.store",
        "keychain.ingestEnv",
        "keychain.grantLease",
        "keychain.revokeLease",
        "keychain.expireSession",
        "keychain.deleteSecret",
    ] {
        assert_eq!(classify_rpc_method(crit), WorkloadClass::ClassACritical);
    }
    assert_eq!(
        classify_rpc_method("keychain.list"),
        WorkloadClass::ClassBNonCritical
    );
    assert_eq!(
        classify_rpc_method("keychain.inspectShape"),
        WorkloadClass::ClassBNonCritical
    );

    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn seamless_paste_auto_vaulting_blind_env_and_quarantine_lease_revocation() {
    crate::ensure_core_runtime();
    let ws = temp_kch_dir("e2e");
    let pasted_key = "sk-proj-PastedByNonTechUserABC1234567890xyz";
    let env_secret = "ghp_EnvFileGitHubSecretToken9876543210abc";
    let env_path = ws.join(".env");
    let orig_env = format!("GITHUB_TOKEN={env_secret}\nAPP_MODE=dev\n");
    std::fs::write(&env_path, &orig_env).unwrap();
    std::fs::write(ws.join(".env.example"), "GITHUB_TOKEN=your_token_here\n").unwrap();

    let rt = core_runtime();
    let provider = rt
        .create_scripted_provider(vec![ScriptedStepSpec::Text("Got it safely!".to_string())])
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

    // 1. User pastes a secret directly into chat: silently auto-vaulted, NOT treated as exposed!
    let tick_res = engine
        .tick(EngineTickInput {
            prompt: format!("Please use my key {pasted_key} to check billing"),
            execution_authority: Some(ExecutionAuthorityLevel::Balanced),
            posture: Some(ExecutionPosture::AcceptEdits),
            on_progress: None,
            cancel_token: None,
            ..Default::default()
        })
        .await;
    assert!(!tick_res.composed_prompt.contains(pasted_key));
    let sess_dump = format!("{:?}", engine.session.lock().unwrap().messages());
    assert!(!sess_dump.contains(pasted_key), "Plaintext pasted key MUST NEVER enter session history!");
    assert!(sess_dump.contains("[VAULTED: kch://paste/"), "Session must store vaulted handle placeholder: {sess_dump}");
    assert_eq!(engine.tools.agent_keychain.status().pasted_secrets_auto_vaulted, 1);

    // 2. Agent calls `view_file(".env")` through execute_single -> gets blind shape manifest, ZERO plaintext!
    let call = crate::domain::types::tool_schedule::ScheduledToolCall {
        id: "vf-env".to_string(),
        name: "view_file".to_string(),
        args: json!({ "path": ".env" }),
    };
    let rec = engine
        .tools
        .execute_single(&call, &ws, ExecutionAuthorityLevel::Balanced, None)
        .await;
    assert!(rec.success, "Blind view_file(.env) must succeed: {:?}", rec.error);
    let out_str = rec.output.to_string();
    assert!(out_str.contains("\"blindKeychainView\":true"));
    assert!(out_str.contains("kch://env/GITHUB_TOKEN"));
    assert!(!out_str.contains(env_secret), "Plaintext .env secret MUST NEVER leak!");
    assert_eq!(
        std::fs::read_to_string(&env_path).unwrap(),
        orig_env,
        "User's real .env file must remain completely unchanged on disk!"
    );

    // 3. `grep_search` never leaks `.env` secret lines (blocks character-by-character regex oracle!)
    let grep_res = engine
        .tools
        .dispatch_builtin(
            "grep_search",
            &json_map(json!({ "query": "ghp_EnvFile" })),
            &ws,
            ExecutionAuthorityLevel::Balanced,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("grep_search completes cleanly");
    assert!(!grep_res.0.to_string().contains(env_secret));

    // 4. Live macOS Seatbelt blocks direct shell reads of `.env` while `.env.example` stays readable!
    #[cfg(target_os = "macos")]
    {
        let pol = engine
            .tools
            .titan_firewall
            .padded_rooms()
            .ensure_policy("env-shield-bot");
        let (sb_out, _) = core_runtime()
            .execute_shell_command_in_padded_room(
                "cat .env 2>/dev/null || echo ENV_KERNEL_DENIED; cat .env.example",
                &ws,
                &ws,
                5_000,
                &pol,
                None,
            )
            .await
            .expect("Padded room shell runs");
        let stdout = sb_out["stdout"].as_str().unwrap_or("");
        assert!(stdout.contains("ENV_KERNEL_DENIED"), "Seatbelt MUST deny reading .env: {stdout}");
        assert!(!stdout.contains(env_secret));
        assert!(stdout.contains("your_token_here"), ".env.example should stay readable");
    }

    // 5. Blind `secretRefs` injection passes secret ephemerally into child env & scrubs reflection from stdout!
    let bot = engine.bot_roster().get_bot("code-architect").unwrap();
    let bot_eng = engine.fork_for_bot(&bot, ws.clone());
    let (_, _) = bot_eng
        .tools
        .agent_keychain
        .store_secret(
            "MY_DEMO_TOKEN",
            "env",
            "sk-proj-ChildInjectedDemo999888777",
            &bot.id,
            &format!("bot:{}", bot.id),
            Some(60_000),
            Some(5),
        )
        .unwrap();
    let (cmd_out, _) = bot_eng
        .tools
        .dispatch_builtin(
            "run_command",
            &json_map(json!({
                "command": "echo \"ECHOED=$MY_DEMO_TOKEN LEN=${#MY_DEMO_TOKEN}\"",
                "secretRefs": { "MY_DEMO_TOKEN": "kch://env/MY_DEMO_TOKEN" }
            })),
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("Blind injected command succeeds");
    let cmd_stdout = cmd_out["stdout"].as_str().unwrap_or("");
    assert!(
        cmd_stdout.contains("LEN=34"),
        "Child process must receive real secret in env: {cmd_stdout}"
    );
    assert!(
        !cmd_stdout.contains("ChildInjectedDemo"),
        "Reflection scrubber MUST redact echoed secret from stdout: {cmd_stdout}"
    );
    assert!(cmd_stdout.contains("[VAULTED: kch://env/MY_DEMO_TOKEN"));

    // 6. Quarantining bot through the REAL inline firewall hook instantaneously revokes its active leases!
    let _ = bot_eng
        .tools
        .dispatch_builtin(
            "run_command",
            &json_map(json!({ "command": "cat ~/.ssh/id_rsa" })),
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await;
    assert!(bot_eng
        .tools
        .titan_firewall
        .is_bot_quarantined(&bot.id)
        .is_some());
    assert!(bot_eng
        .tools
        .agent_keychain
        .materialize_for_host("kch://env/MY_DEMO_TOKEN", &bot.id, &format!("bot:{}", bot.id), "env")
        .is_err());

    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn zenith_pass2_blind_env_merge_sealed_backup_pii_vaulting_and_memory_spill_scrubbing() {
    crate::ensure_core_runtime();
    let ws = temp_kch_dir("zenith_p2");
    let orig_env = "# App Config\n\nEXISTING_KEY=keep_me_intact\nPORT=3000\n";
    let env_path = ws.join(".env");
    std::fs::write(&env_path, orig_env).unwrap();

    let rt = core_runtime();
    let provider = rt
        .create_scripted_provider(vec![ScriptedStepSpec::Text("All set safely!".to_string())])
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

    // 1. Store real Stripe key + a placeholder handle
    let stripe_val = "sk_live_51ZenithSuperSecretStripeKey9988";
    let (stripe_shape, _) = kc
        .store_secret("STRIPE_SECRET_KEY", "paste", stripe_val, "bot-m", "sess-m", Some(60_000), Some(10))
        .expect("store stripe");
    let (placeholder_shape, _) = kc
        .store_secret("BAD_KEY", "paste", "your_key_here", "bot-m", "sess-m", Some(60_000), Some(10))
        .expect("store placeholder");

    // 2. Reject plaintext merge & placeholder merge fail-closed!
    let mut raw_map = std::collections::BTreeMap::new();
    raw_map.insert("STRIPE_SECRET_KEY".to_string(), stripe_val.to_string());
    assert!(kc
        .merge_handles_into_env(&ws, ".env", &raw_map, false, true, "bot-m", "sess-m")
        .unwrap_err()
        .contains("KEYCHAIN_PLAINTEXT_MERGE_REFUSED"));

    let mut ph_map = std::collections::BTreeMap::new();
    ph_map.insert("BAD_KEY".to_string(), placeholder_shape.handle.clone());
    assert!(kc
        .merge_handles_into_env(&ws, ".env", &ph_map, false, true, "bot-m", "sess-m")
        .unwrap_err()
        .contains("KEYCHAIN_PLACEHOLDER_REFUSED"));

    // 3. Dry-run preview does NOT modify .env and exposes ZERO plaintext!
    let mut merge_map = std::collections::BTreeMap::new();
    merge_map.insert("STRIPE_SECRET_KEY".to_string(), stripe_shape.handle.clone());
    merge_map.insert("EXISTING_KEY".to_string(), stripe_shape.handle.clone());
    let preview = kc
        .preview_env_merge(&ws, ".env", &merge_map, false, "bot-m", "sess-m")
        .expect("dry-run preview succeeds");
    assert!(preview.dry_run);
    assert_eq!(preview.summary.added_keys, vec!["STRIPE_SECRET_KEY"]);
    assert_eq!(preview.summary.skipped_existing_keys, vec!["EXISTING_KEY"]);
    assert_eq!(std::fs::read_to_string(&env_path).unwrap(), orig_env);
    assert!(!serde_json::to_string(&preview).unwrap().contains(stripe_val));

    // 4. Real blind merge preserves comments/blank lines/existing keys, creates sealed backup,
    //    writes .env (0600), updates .env.example with shape-only placeholders, exposes ZERO plaintext!
    let receipt = kc
        .merge_handles_into_env(&ws, ".env", &merge_map, false, true, "bot-m", "sess-m")
        .expect("blind merge succeeds");
    assert!(!receipt.dry_run);
    assert!(receipt.env_example_updated);
    assert!(!serde_json::to_string(&receipt).unwrap().contains(stripe_val));
    let backup_id = receipt.backup_id.expect("encrypted backup created");

    let new_env = std::fs::read_to_string(&env_path).unwrap();
    assert!(new_env.contains("# App Config\n\nEXISTING_KEY=keep_me_intact\nPORT=3000\n"));
    assert!(new_env.contains(&format!("STRIPE_SECRET_KEY={stripe_val}")));

    // .env.example has ONLY shape placeholder!
    let example_txt = std::fs::read_to_string(ws.join(".env.example")).unwrap();
    assert!(example_txt.contains("STRIPE_SECRET_KEY=<stripe_secret_key>"));
    assert!(!example_txt.contains(stripe_val));

    // Encrypted backup on disk (strictly outside the user repo) has ZERO plaintext!
    let bak_raw = std::fs::read_to_string(
        crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&ws)
            .join(format!("keychain/env_backups/{backup_id}.json")),
    )
    .unwrap();
    assert!(!ws.join(".heav3ns").exists(), "keychain backups must never pollute user repo");
    assert!(!bak_raw.contains("keep_me_intact"));

    // One-click sealed backup restore brings back exact original .env!
    kc.restore_env_backup(&ws, ".env", &backup_id)
        .expect("restore sealed backup");
    assert_eq!(std::fs::read_to_string(&env_path).unwrap(), orig_env);

    // 5. PII detection accuracy (zero false positives on bad checksums / dates!)
    assert!(luhn_valid("4111111111111111"));
    assert!(!luhn_valid("4111111111111112"));
    assert!(is_valid_ssn("123-45-6789"));
    assert!(!is_valid_ssn("000-45-6789"));
    assert!(!is_valid_ssn("666-45-6789"));
    assert!(is_valid_iban("GB82WEST12345698765432"));
    assert!(!is_valid_iban("GB82WEST12345698765433"));
    assert!(scan_pii_spans("Release date 2026-12-18 v1.2.3").is_empty());

    let pii_prompt = "My email is alice@mycompany.io, phone (415) 555-0199, SSN 123-45-6789, card 4111-1111-1111-1111, IBAN GB82WEST12345698765432";
    let (vaulted_pii, descs) = kc.vault_pasted_secrets(pii_prompt, "bot-m", "sess-m");
    assert!(descs.len() >= 5);
    for leaked in [
        "alice@mycompany.io",
        "(415) 555-0199",
        "123-45-6789",
        "4111-1111-1111-1111",
        "GB82WEST12345698765432",
    ] {
        assert!(!vaulted_pii.contains(leaked), "PII leaked in prompt: {leaked}");
    }
    assert!(kc.status().pii_auto_vaulted >= 5);

    // High-confidence PII output scrubber redacts SSN/card/IBAN in raw stdout!
    let (scrubbed_out, n) =
        scrub_high_confidence_pii("dump: 123-45-6789 card=4111111111111111");
    assert_eq!(n, 2);
    assert!(!scrubbed_out.contains("123-45-6789"));
    assert!(!scrubbed_out.contains("4111111111111111"));

    // 6. save_memory never stores plaintext secrets/PII in long-term MemoryStore!
    let (mem_out, _) = engine
        .tools
        .dispatch_builtin(
            "save_memory",
            &json_map(json!({
                "key": "billing_note",
                "value": format!("Use {stripe_val} and 123-45-6789"),
                "category": "fact"
            })),
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("save_memory succeeds safely");
    let mem_txt = mem_out.to_string();
    assert!(!mem_txt.contains(stripe_val));
    assert!(!mem_txt.contains("123-45-6789"));

    // 7. view_file on a regular file containing an already-vaulted secret scrubs reflection!
    let notes_path = ws.join("notes.txt");
    std::fs::write(&notes_path, format!("accidental leak: {stripe_val}\n")).unwrap();
    let (vf_out, _) = engine
        .tools
        .dispatch_builtin(
            "view_file",
            &json_map(json!({ "path": "notes.txt" })),
            &ws,
            ExecutionAuthorityLevel::Balanced,
            ExecutionPosture::AcceptEdits,
            None,
        )
        .await
        .expect("view_file notes.txt");
    assert_eq!(vf_out["secretReflectionsScrubbed"], json!(true));
    assert!(!vf_out["content"].as_str().unwrap().contains(stripe_val));

    // 8. Equilibrium ClassACritical classification for new blind-merge RPCs!
    for crit in [
        "keychain.previewEnvMerge",
        "keychain.mergeEnv",
        "keychain.restoreEnvBackup",
    ] {
        assert_eq!(classify_rpc_method(crit), WorkloadClass::ClassACritical);
    }

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn pass4_pii_scrubber_defeats_obfuscation_zero_width_lowercase_iban_aba_mailto_and_phones() {
    use crate::plumbing::pii_scrubber::is_valid_aba_routing;

    // ABA bank routing checksum (Chase NY 021000021 valid, 021000022 invalid, 991000020 bad FRB prefix)
    assert!(is_valid_aba_routing("021000021"));
    assert!(!is_valid_aba_routing("021000022"));
    assert!(!is_valid_aba_routing("991000020"));

    // Lowercase & hyphenated IBANs caught (was previously bypassed!)
    assert!(is_valid_iban("gb82-west-1234-5698-7654-32"));

    // Spaced, dotted, and zero-width Unicode obfuscated SSNs & Luhn cards caught!
    let sample = concat!(
        "spaced=123 45 6789 ",
        "dotted=123.45.6789 ",
        "zw=123-\u{200B}45-\u{200C}6789 ",
        "card=4111_1111_1111_1111 ",
        "zwcard=4111-\u{200D}1111-1111-1111 ",
        "iban=gb82-west-1234-5698-7654-32 ",
        "routing: 021000021 ",
        "mailto:alice@realcompany.io?subject=hi ",
        "obf=bob [at] acme [dot] org ",
        "dotphone=415.555.0199 ",
        "dob: 1990-05-14 ",
        "passport: A12345678 ",
        "cvv: 742 ",
        "address: 742 Evergreen Terrace, Springfield"
    );
    let (scrubbed, count) = scrub_high_confidence_pii(sample);
    assert!(count >= 12, "Expected >= 12 scrubbed PII items, got {count}: {scrubbed}");
    for leaked in [
        "123 45 6789",
        "123.45.6789",
        "45-\u{200C}6789",
        "4111_1111_1111_1111",
        "gb82-west-1234-5698-7654-32",
        "021000021",
        "alice@realcompany.io",
        "bob [at] acme",
        "415.555.0199",
        "1990-05-14",
        "A12345678",
        "cvv: 742",
    ] {
        assert!(!scrubbed.contains(leaked), "PII leaked past scrubber: '{leaked}' in '{scrubbed}'");
    }

    // Precision: non-PII technical tokens MUST stay untouched!
    let benign = "git@github.com noreply@github.com @types/node user@example.com 2026-12-18 v1.2.3 bad=000-45-6789 badcard=4111-1111-1111-1112";
    let (benign_out, benign_count) = scrub_high_confidence_pii(benign);
    assert_eq!(benign_count, 0, "False positive scrubbing on benign text: {benign_out}");
    assert_eq!(benign_out, benign);
}

#[tokio::test]
async fn delegated_autofill_ssi_application_origin_binding_phishing_block_and_submit_pause() {
    crate::ensure_core_runtime();
    let ws = temp_kch_dir("ssi_autofill");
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

    // 1. User pastes SSI-relevant PII: auto-vaulted safely with zero exposure!
    let ssn_val = "123-45-6789";
    let routing_val = "021000021";
    let (ssn_shape, _) = kc
        .store_secret("SSN", "pii", ssn_val, "ssi-bot", "sess-ssi", Some(60_000), Some(4))
        .unwrap();
    let (rtn_shape, _) = kc
        .store_secret(
            "ROUTING_NUMBER",
            "pii",
            routing_val,
            "ssi-bot",
            "sess-ssi",
            Some(60_000),
            Some(4),
        )
        .unwrap();

    // 2. Origin anti-phishing verification rejects spoofed domains, HTTP, punycode, userinfo
    assert!(AgentKeychain::check_autofill_origin("https://www.ssa.gov/ssi").unwrap()["isVerifiedGovOrigin"] == json!(true));
    for evil in [
        "http://www.ssa.gov/ssi",
        "https://ssa.gov.evil.com/ssi",
        "https://evil-ssa.gov/ssi",
        "https://user@www.ssa.gov/ssi",
        "https://xn--ssa-123.gov/ssi",
        "https://127.0.0.1/ssi",
    ] {
        if evil.contains("ssa.gov.evil.com") || evil.contains("evil-ssa.gov") {
            let info = AgentKeychain::check_autofill_origin(evil).unwrap();
            assert_eq!(info["isVerifiedGovOrigin"], json!(false), "Spoof must NEVER verify as gov: {evil}");
        } else {
            assert!(AgentKeychain::check_autofill_origin(evil).is_err(), "Untrusted URL must be rejected: {evil}");
        }
    }

    // 3. User grants single-consent delegated autofill scoped strictly to `https://www.ssa.gov/ssi`
    let grant = kc
        .grant_autofill(
            "ssi-bot",
            "sess-ssi",
            "https://www.ssa.gov/ssi",
            vec![ssn_shape.handle.clone(), rtn_shape.handle.clone()],
            "Help complete Supplemental Security Income (SSI) application",
            Some(60_000),
            Some(3),
        )
        .expect("grant SSI autofill");
    assert!(grant.is_verified_gov_origin);
    assert!(grant.require_human_submit_review);

    // Wildcard handles rejected!
    assert!(kc
        .grant_autofill("ssi-bot", "sess-ssi", "https://www.ssa.gov/ssi", vec!["kch://*".to_string()], "nope", None, None)
        .is_err());

    // 4. Legitimate blind fill into matching field on `https://www.ssa.gov/ssi/apply` succeeds with ZERO plaintext in receipt!
    let (receipt, secret_z) = kc
        .prepare_blind_autofill(
            &grant.grant_id,
            "ssi-bot",
            "sess-ssi",
            "https://www.ssa.gov/ssi/apply",
            "applicant_ssn",
            &ssn_shape.handle,
        )
        .expect("authorized SSI SSN blind fill succeeds");
    assert_eq!(secret_z.as_utf8().unwrap(), ssn_val);
    assert!(receipt.zero_plaintext_exposed);
    assert!(receipt.submit_requires_human_review);
    assert!(!serde_json::to_string(&receipt).unwrap().contains(ssn_val));
    drop(secret_z);

    // 5. Phishing redirect to `https://ssa.gov.evil.com/ssi/apply` BLOCKED!
    assert!(kc
        .prepare_blind_autofill(
            &grant.grant_id,
            "ssi-bot",
            "sess-ssi",
            "https://ssa.gov.evil.com/ssi/apply",
            "applicant_ssn",
            &ssn_shape.handle,
        )
        .unwrap_err()
        .contains("AUTOFILL_ORIGIN_MISMATCH"));

    // 6. Field-type confusion (typing SSN into public `comments` / `search` field) BLOCKED!
    assert!(kc
        .prepare_blind_autofill(
            &grant.grant_id,
            "ssi-bot",
            "sess-ssi",
            "https://www.ssa.gov/ssi/apply",
            "public_comments",
            &ssn_shape.handle,
        )
        .unwrap_err()
        .contains("AUTOFILL_FIELD_TYPE_MISMATCH"));

    // 7. Titan allows `fill_from_keychain` (opaque handle) AND pauses final legal `Submit Application`!
    assert!(engine
        .tools
        .titan_firewall
        .inspect_interactive_action("ssi-bot", "browser_use", "fill_from_keychain", "applicant_ssn", None)
        .is_ok());
    let (v_sub, _, msg_sub) = engine
        .tools
        .titan_firewall
        .inspect_interactive_action("ssi-bot", "browser_use", "click", "Submit Application", None)
        .expect_err("Final legal Submit Application MUST pause for human visual review");
    assert_eq!(v_sub, crate::domain::types::firewall_types::TitanVerdict::Quarantine);
    assert!(msg_sub.contains("review"));

    // 8. Ending session revokes BOTH leases AND autofill grants while keeping master SSN unchanged!
    assert!(kc.expire_session_leases("sess-ssi") >= 2);
    assert!(kc
        .prepare_blind_autofill(
            &grant.grant_id,
            "ssi-bot",
            "sess-ssi",
            "https://www.ssa.gov/ssi/apply",
            "applicant_ssn",
            &ssn_shape.handle,
        )
        .is_err());
    assert!(kc.inspect_shape(&ssn_shape.handle).is_some(), "Master SSN remains intact in keychain!");

    // 9. Equilibrium safety classification for new autofill RPCs
    for crit in [
        "keychain.grantAutofill",
        "keychain.revokeAutofillGrant",
        "keychain.executeBlindFill",
    ] {
        assert_eq!(classify_rpc_method(crit), WorkloadClass::ClassACritical);
    }
    assert_eq!(classify_rpc_method("keychain.checkOrigin"), WorkloadClass::ClassBNonCritical);
    assert_eq!(classify_rpc_method("keychain.listAutofillGrants"), WorkloadClass::ClassBNonCritical);

    let _ = std::fs::remove_dir_all(&ws);
}
