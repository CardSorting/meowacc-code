// [LAYER: CORE]
//! Dedicated Zenith interoperability tests verifying decoupled `IJoyEngine` dual transports
//! (`NativeJoyEngine` in-process + `ExternalServeJoyEngine` persistent `meow-joy serve` daemon),
//! scoped post-edit CI gate routing, monotonic posture gating, and `spider.check` parity.

#[cfg(test)]
mod tests {
    use crate::core::engine::AgentEngine;
    use crate::domain::interfaces::{ICiGateRunner, IJoyEngine};
    use crate::domain::profiles::{AgentProfile, CiGatePolicy, CiGateReceipt};
    use crate::domain::types::runtime::{
        AgentConfig, EngineTickInput, EngineTickOutcome, ExecutionAuthorityLevel, ExecutionPosture,
    };
    use crate::domain::types::tool_schedule::ScheduledToolCall;
    use crate::infrastructure::joy_ci_gate::JoyCiGateRunner;
    use crate::infrastructure::joy_engine_adapter::{ExternalServeJoyEngine, NativeJoyEngine};
    use crate::infrastructure::scripted_provider::{ProviderStep, ScriptedProvider};
    use serde_json::json;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempWs {
        path: PathBuf,
    }

    impl TempWs {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "heav3ns-joy-interop-{prefix}-{}-{nanos}",
                std::process::id()
            ));
            let _ = fs::create_dir_all(&path);
            Self { path }
        }
    }

    impl Drop for TempWs {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    struct RecordingScopedCiGate {
        recorded_scopes: Mutex<Vec<Vec<String>>>,
    }

    impl ICiGateRunner for RecordingScopedCiGate {
        fn run_ci_gate(&self, _ws: &Path, policy: &CiGatePolicy) -> CiGateReceipt {
            self.recorded_scopes.lock().unwrap().push(Vec::new());
            CiGateReceipt {
                passed: true,
                gate: "meow-joy".into(),
                theme: policy.theme.clone(),
                phase: policy.phase.clone(),
                exit_code: 0,
                duration_ms: 1,
                blocking_count: 0,
                advisory_count: 0,
                summary: "full pass".into(),
                ..Default::default()
            }
        }

        fn run_ci_gate_scoped(
            &self,
            _ws: &Path,
            policy: &CiGatePolicy,
            scope_files: &[String],
        ) -> CiGateReceipt {
            self.recorded_scopes
                .lock()
                .unwrap()
                .push(scope_files.to_vec());
            CiGateReceipt {
                passed: true,
                gate: "meow-joy".into(),
                theme: policy.theme.clone(),
                phase: policy.phase.clone(),
                exit_code: 0,
                duration_ms: 1,
                blocking_count: 0,
                advisory_count: 0,
                summary: format!("scoped pass: {scope_files:?}"),
                ..Default::default()
            }
        }
    }

    #[tokio::test]
    async fn test_meow_joy_native_tools_posture_slash_and_rpc_interop() {
        let ws = TempWs::new("native-interop");
        fs::create_dir_all(ws.path.join("src/domain")).expect("mkdir");
        fs::write(ws.path.join("src/domain/order.rs"), "pub struct Order;\n").expect("seed rs");
        fs::write(ws.path.join("docs.config.json"), r#"{"requiredDocs":[]}"#).expect("seed docs");
        fs::write(ws.path.join("README.md"), "<!-- [LAYER: UI] -->\n# Demo\n").expect("seed md");

        let engine = AgentEngine::new(&ws.path, AgentConfig::default(), ScriptedProvider::new(vec![]))
            .with_joy_engine(Arc::new(NativeJoyEngine));
        assert_eq!(engine.joy_engine().transport_name(), "native-in-process");
        let tools = engine.tools();
        tools.configure_turn_security(Some(ExecutionPosture::Plan), None, None);

        let sc = tools
            .execute_single(
                &ScheduledToolCall {
                    id: "tc_sc".into(),
                    name: "spider_check".into(),
                    args: json!({ "paths": ["src/domain/order.rs"] }),
                },
                &ws.path,
                ExecutionAuthorityLevel::Strict,
                None,
            )
            .await;
        assert!(sc.success, "spider_check must pass in Plan: {:?}", sc.error);
        assert_eq!(sc.output["outcome"], "findings");

        let docs = tools
            .execute_single(
                &ScheduledToolCall {
                    id: "tc_docs".into(),
                    name: "meow_joy".into(),
                    args: json!({ "action": "docs_check" }),
                },
                &ws.path,
                ExecutionAuthorityLevel::Strict,
                None,
            )
            .await;
        assert!(docs.success, "docs_check must pass in Plan: {:?}", docs.error);
        assert_eq!(docs.output["report"]["passed"], true);
        assert_eq!(docs.output["transport"], "native-in-process");

        let heal_blocked = tools
            .execute_single(
                &ScheduledToolCall {
                    id: "tc_heal_block".into(),
                    name: "meow_joy".into(),
                    args: json!({ "action": "heal", "headers": true, "dryRun": false }),
                },
                &ws.path,
                ExecutionAuthorityLevel::Strict,
                None,
            )
            .await;
        assert!(!heal_blocked.success);
        assert_eq!(heal_blocked.denied, Some(true));

        tools.configure_turn_security(Some(ExecutionPosture::AcceptEdits), None, None);
        let heal_ok = tools
            .execute_single(
                &ScheduledToolCall {
                    id: "tc_heal_ok".into(),
                    name: "meow_joy".into(),
                    args: json!({ "action": "heal", "headers": true, "dryRun": false }),
                },
                &ws.path,
                ExecutionAuthorityLevel::Balanced,
                None,
            )
            .await;
        assert!(heal_ok.success, "heal must succeed in AcceptEdits: {:?}", heal_ok.error);
        assert!(fs::read_to_string(ws.path.join("src/domain/order.rs"))
            .unwrap()
            .contains("[LAYER: DOMAIN]"));

        let receipt = JoyCiGateRunner.run_ci_gate(&ws.path, &CiGatePolicy::default());
        assert!(receipt.passed, "expected pass after heal: {}", receipt.summary);
        assert!(receipt.engine_version.is_some());
        assert!(receipt.stability_score.is_some());
        assert!(receipt.merkle_root.is_some());
        assert_eq!(receipt.docs_check_passed, Some(true));

        let explain_out = engine.handle_slash_command("/joy explain SPI-112").unwrap();
        assert!(explain_out.contains("SPI-112"));
        let docs_out = engine.handle_slash_command("/joy docs").unwrap();
        assert!(docs_out.contains("MEOW-JOY docs-check OK"));
        let status_out = engine.handle_slash_command("/joy status").unwrap();
        assert!(status_out.contains("meow-joy/v1"));
    }

    #[tokio::test]
    async fn test_post_edit_phase_routes_mutated_files_to_scoped_ci_gate() {
        let ws = TempWs::new("scoped-ci");
        let heav3ns_dir = ws.path.join(".heav3ns");
        fs::create_dir_all(&heav3ns_dir).unwrap();
        let profile_json = json!([{
            "id": "post-edit-fast",
            "name": "Post-Edit Fast",
            "description": "Scoped post-edit CI gate",
            "methodology": "meow-joy",
            "methodologyPath": "",
            "styleDirectives": [],
            "defaultPosture": "accept_edits",
            "ciGate": {
                "enabled": true,
                "triggerOnDevTasks": true,
                "joyCliPath": "meow-joy",
                "theme": "strict",
                "phase": "post-edit",
                "failClosed": true
            }
        }]);
        fs::write(heav3ns_dir.join("profiles.json"), profile_json.to_string()).unwrap();

        let recorder = Arc::new(RecordingScopedCiGate {
            recorded_scopes: Mutex::new(Vec::new()),
        });
        let provider = ScriptedProvider::new(vec![
            ProviderStep::tool_call(
                "tc_w1",
                "write_file",
                json!({
                    "path": "src/domain/scoped_mod.rs",
                    "content": "// [LAYER: DOMAIN]\npub struct Scoped;\n"
                }),
                None,
            ),
            ProviderStep::text("Created scoped_mod.rs."),
        ]);
        let engine = AgentEngine::new(&ws.path, AgentConfig::default(), provider)
            .with_ci_gate_runner(recorder.clone());
        engine.set_profile("post-edit-fast").expect("set profile");
        let res = engine.tick(EngineTickInput::new("Create scoped module")).await;
        assert_eq!(res.outcome, EngineTickOutcome::Completed);

        let scopes = recorder.recorded_scopes.lock().unwrap();
        assert_eq!(scopes.len(), 1);
        assert_eq!(scopes[0], vec!["src/domain/scoped_mod.rs".to_string()]);
    }

    #[test]
    fn test_decoupled_external_serve_daemon_transport_when_binary_available() {
        let Some(candidate) = std::env::var_os("MEOW_JOY_BIN").map(std::path::PathBuf::from) else {
            return;
        };
        if !candidate.is_file() {
            return;
        }
        let ws = TempWs::new("external-daemon");
        fs::create_dir_all(ws.path.join("src/domain")).unwrap();
        fs::write(
            ws.path.join("src/domain/entity.rs"),
            "// [LAYER: DOMAIN]\npub struct Entity;\n",
        )
        .unwrap();

        let external = ExternalServeJoyEngine::new(&candidate);
        assert_eq!(external.transport_name(), "external-serve-daemon");
        assert!(!external.engine_version().is_empty());

        let hello = external.invoke("hello", json!({})).expect("daemon hello");
        assert_eq!(hello["protocol"], "meow-joy/v1");

        let spider = external
            .invoke(
                "spider.check",
                json!({
                    "rootDir": ws.path.to_string_lossy(),
                    "paths": ["src/domain/entity.rs"]
                }),
            )
            .expect("daemon spider.check");
        assert_eq!(spider["version"], 1);
        assert_eq!(spider["outcome"], "no-findings");

        // Verify AgentEngine can transparently run against the external daemon transport
        let engine = AgentEngine::new(&ws.path, AgentConfig::default(), ScriptedProvider::new(vec![]))
            .with_joy_engine(Arc::new(external));
        let explain = engine.handle_slash_command("/joy explain SPI-201").unwrap();
        assert!(explain.contains("SPI-201"));
        assert!(AgentProfile::resolve("zenith").is_some());
    }

    #[tokio::test]
    async fn test_visual_docs_versioning_archive_seal_and_bundled_skills_interop() {
        use crate::domain::interfaces::ICiGateRunner;
        use crate::domain::profiles::CiGatePolicy;
        use crate::domain::types::posture_eval::evaluate_tool_posture;
        use crate::domain::types::posture_types::AuthorizationVerdict;
        use crate::domain::types::runtime::ExecutionPosture;
        use crate::infrastructure::joy_ci_gate::JoyCiGateRunner;

        let ws = TempWs::new("visual-skills-interop");
        fs::create_dir_all(ws.path.join("src/domain")).unwrap();
        fs::create_dir_all(ws.path.join("docs")).unwrap();
        fs::write(ws.path.join("docs.config.json"), r#"{"requiredDocs": ["README.md"]}"#).unwrap();
        let mut readme = String::from("<!-- [LAYER: UI] -->\n<!-- [DOC-VERSION: v1.0.0] -->\n# Demo\n\n");
        for i in 1..=25 {
            readme.push_str(&format!("Prose line {i} documenting architecture.\n"));
        }
        fs::write(ws.path.join("README.md"), &readme).unwrap();
        fs::write(
            ws.path.join("src/domain/item.rs"),
            "// [LAYER: DOMAIN]\npub struct Item;\n",
        )
        .unwrap();

        // 1. Posture guards: read-only visual/skill actions allowed; mutating render/sweep(apply) gated
        let ro_plan = evaluate_tool_posture(
            ExecutionPosture::Plan,
            "meow_joy",
            &json!({ "action": "visual_plan" }),
            false,
            None,
            &[],
        );
        assert_eq!(ro_plan.verdict, AuthorizationVerdict::Allow);
        let ro_skills = evaluate_tool_posture(
            ExecutionPosture::Plan,
            "meow_joy",
            &json!({ "action": "skills_list" }),
            false,
            None,
            &[],
        );
        assert_eq!(ro_skills.verdict, AuthorizationVerdict::Allow);
        let ro_dry_sweep = evaluate_tool_posture(
            ExecutionPosture::Plan,
            "meow_joy",
            &json!({ "action": "visual_sweep", "apply": false }),
            false,
            None,
            &[],
        );
        assert_eq!(ro_dry_sweep.verdict, AuthorizationVerdict::Allow);
        let ro_apply_sweep = evaluate_tool_posture(
            ExecutionPosture::Plan,
            "meow_joy",
            &json!({ "action": "visual_sweep", "apply": true }),
            false,
            None,
            &[],
        );
        assert_eq!(ro_apply_sweep.verdict, AuthorizationVerdict::Deny);
        let ro_render = evaluate_tool_posture(
            ExecutionPosture::Plan,
            "meow_joy",
            &json!({ "action": "visual_render", "outDir": "docs/visuals" }),
            false,
            None,
            &[],
        );
        assert_eq!(ro_render.verdict, AuthorizationVerdict::Deny);

        // 2. JoyCiGateRunner routes cleanly through IJoyEngine and reports transport + visualTriggerReady
        let receipt = JoyCiGateRunner.run_ci_gate(&ws.path, &CiGatePolicy::default());
        assert!(receipt.passed, "expected clean CI gate: {receipt:?}");
        assert_eq!(receipt.docs_check_passed, Some(true));
        assert_eq!(receipt.visual_trigger_ready, Some(true));
        assert!(receipt.transport.is_some());

        // 3. Slash commands: `/joy skills list`, `/joy skills show visual-docs`, `/joy visual render v1 -> v2 -> sweep --apply -> verify`
        let engine = AgentEngine::new(&ws.path, AgentConfig::default(), ScriptedProvider::new(vec![]));
        let skills_list = engine.handle_slash_command("/joy skills list").unwrap();
        assert!(skills_list.contains("visual-docs") && skills_list.contains("dogfood-qa"));
        let skill_body = engine.handle_slash_command("/joy skills show visual-docs").unwrap();
        assert!(skill_body.contains("Show, Less Tell") && skill_body.contains("SEAL.json"));

        let r1 = engine
            .handle_slash_command("/joy visual render docs/visuals --version v1.0.0")
            .unwrap();
        assert!(r1.contains("v1.0.0.svg"), "unexpected v1 render output: {r1}");
        let r2 = engine
            .handle_slash_command("/joy visual render docs/visuals --version v2.0.0")
            .unwrap();
        assert!(r2.contains("v2.0.0.svg"), "unexpected v2 render output: {r2}");

        let sw = engine
            .handle_slash_command("/joy visual sweep --apply")
            .unwrap();
        assert!(sw.contains("[SEALED]") && sw.contains("2 archived"), "unexpected sweep output: {sw}");
        assert!(!ws.path.join("docs/visuals/01_docs_architecture_v1.0.0.svg").exists());
        assert!(ws.path.join("docs/visuals/01_docs_architecture_v2.0.0.svg").is_file());

        let vf = engine.handle_slash_command("/joy visual verify").unwrap();
        assert!(vf.contains("verify OK") && vf.contains("[SEALED_OK]"), "unexpected verify output: {vf}");
    }

    #[tokio::test]
    async fn test_trust_integrity_doctor_init_and_skills_deploy_interop() {
        use crate::domain::types::posture_eval::evaluate_tool_posture;
        use crate::domain::types::posture_types::AuthorizationVerdict;
        use crate::domain::types::runtime::ExecutionPosture;

        let ws = TempWs::new("trust-doctor-interop");
        fs::create_dir_all(ws.path.join("src/domain")).unwrap();
        fs::write(
            ws.path.join("src/domain/order.rs"),
            "// [LAYER: DOMAIN]\npub struct Order;\n",
        )
        .unwrap();
        fs::write(
            ws.path.join("README.md"),
            "<!-- [LAYER: UI] -->\n# Demo\n",
        )
        .unwrap();

        // 1. Posture guards: read-only trust & doctor allowed in Plan; mutating init/deploy/save denied
        for ro_args in [
            json!({ "action": "doctor" }),
            json!({ "action": "trust_scan" }),
            json!({ "action": "trust_scan", "save": false }),
            json!({ "action": "trust_diff" }),
            json!({ "action": "trust_zenith_review" }),
            json!({ "action": "trust_rules" }),
            json!({ "action": "trust_report", "audience": "executive" }),
            json!({ "action": "trust_ledger" }),
        ] {
            let v = evaluate_tool_posture(
                ExecutionPosture::Plan,
                "meow_joy",
                &ro_args,
                false,
                None,
                &[],
            );
            assert_eq!(v.verdict, AuthorizationVerdict::Allow, "expected Allow for {ro_args}");
        }
        for mut_args in [
            json!({ "action": "init" }),
            json!({ "action": "skills_deploy", "name": "all" }),
            json!({ "action": "trust_deploy" }),
            json!({ "action": "trust_scan", "save": true }),
            json!({ "action": "trust_verify" }),
            json!({ "action": "trust_decide" }),
        ] {
            let v = evaluate_tool_posture(
                ExecutionPosture::Plan,
                "meow_joy",
                &mut_args,
                false,
                None,
                &[],
            );
            assert_eq!(v.verdict, AuthorizationVerdict::Deny, "expected Deny for {mut_args}");
        }

        // 2. End-to-end slash commands: /joy skills list (includes trust-integrity), /joy trust scan/rules/review, /joy doctor
        let engine = AgentEngine::new(&ws.path, AgentConfig::default(), ScriptedProvider::new(vec![]));
        let skills_list = engine.handle_slash_command("/joy skills list").unwrap();
        assert!(skills_list.contains("trust-integrity"), "missing trust-integrity in: {skills_list}");

        let trust_rules = engine.handle_slash_command("/joy trust rules").unwrap();
        assert!(trust_rules.contains("SEC-001"), "unexpected trust rules: {trust_rules}");

        let trust_scan = engine.handle_slash_command("/joy trust scan").unwrap();
        assert!(trust_scan.contains("TRUST"), "unexpected trust scan: {trust_scan}");

        let trust_review = engine.handle_slash_command("/joy trust review").unwrap();
        assert!(
            trust_review.contains("Zenith Review") || trust_review.contains("Verdict"),
            "unexpected trust review: {trust_review}"
        );

        let doctor = engine.handle_slash_command("/joy doctor").unwrap();
        assert!(doctor.contains("Workspace Doctor"), "unexpected doctor output: {doctor}");

        let deployed = engine
            .handle_slash_command("/joy skills deploy trust-integrity")
            .unwrap();
        assert!(
            deployed.contains("trust-integrity") || ws.path.join(".agents/skills/trust-integrity/SKILL.md").is_file(),
            "unexpected deploy output: {deployed}"
        );
        assert!(ws.path.join(".agents/skills/trust-integrity/SKILL.md").is_file());

        // 3. Verify 4th canonical skill (`zenith-long-horizon`) & SEC-701..705 rule explanations
        assert!(
            skills_list.contains("zenith-long-horizon"),
            "missing zenith-long-horizon in: {skills_list}"
        );
        let z_skill = engine
            .handle_slash_command("/joy skills show zenith-long-horizon")
            .unwrap();
        assert!(z_skill.contains("Fixed-Floor Invariant") && z_skill.contains("SEC-704"));
        for code in ["SEC-701", "SEC-702", "SEC-703", "SEC-704", "SEC-705"] {
            let ex = engine
                .handle_slash_command(&format!("/joy explain {code}"))
                .unwrap();
            assert!(ex.contains(code), "missing explain output for {code}: {ex}");
        }
    }

    #[tokio::test]
    async fn test_single_flight_bounded_waiter_timeout_and_saturation_cap() {
        use crate::core::capability_adapter::read_cache::AsyncRpcSingleFlight;
        use std::time::Duration;
        use tokio::sync::Notify;

        let sf = Arc::new(AsyncRpcSingleFlight::<u32>::new());
        let leader_entered = Arc::new(Notify::new());
        let leader_release = Arc::new(Notify::new());

        // 1. Deterministic barrier: leader enters and pauses; coalesced waiter hits bounded timeout and falls back cleanly.
        let sf_l = Arc::clone(&sf);
        let entered_l = Arc::clone(&leader_entered);
        let release_l = Arc::clone(&leader_release);
        let leader = tokio::spawn(async move {
            sf_l.execute_bounded("k1".to_string(), Duration::from_secs(5), 2, || async move {
                entered_l.notify_one();
                release_l.notified().await;
                100u32
            })
            .await
        });

        leader_entered.notified().await;

        let (waiter_val, coalesced) = sf
            .execute_bounded("k1".to_string(), Duration::from_millis(20), 2, || async {
                200u32
            })
            .await;
        assert_eq!(waiter_val, 200);
        assert!(!coalesced, "timed-out waiter must fall back to local execution");

        // 2. Saturation cap (`max_inflight = 1` while `k1` is still in-flight): distinct key bypasses map allocation.
        let (sat_val, sat_coalesced) = sf
            .execute_bounded("k2".to_string(), Duration::from_secs(1), 1, || async { 300u32 })
            .await;
        assert_eq!(sat_val, 300);
        assert!(!sat_coalesced);
        assert_eq!(sf.saturated_bypass_total(), 1);

        leader_release.notify_one();
        let (leader_val, leader_coalesced) = leader.await.unwrap();
        assert_eq!(leader_val, 100);
        assert!(!leader_coalesced);
    }
}
