// [LAYER: CORE]
#[cfg(test)]
mod tests {
    use crate::core::engine::AgentEngine;
    use crate::domain::prompt_spec::SystemPromptSpec;
    use crate::domain::types::meow_schedule::{
        is_provably_readonly_shell_command, ExecutionEffect,
    };
    use crate::domain::types::messages::{Role, ToolCall, ToolCallFunction};
    use crate::domain::types::runtime::{
        AgentConfig, CancellationToken, EngineTickInput, EngineTickOutcome,
        ExecutionAuthorityLevel, ExecutionPosture,
    };
    use crate::domain::types::tool_schedule::ScheduledToolCall;
    use crate::infrastructure::scripted_provider::{ProviderStep, ScriptedProvider};
    use crate::infrastructure::vfs_store::WorkspacePromptProbe;
    use crate::plumbing::text_tokens::estimate_text_tokens;
    use serde_json::{json, Value};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempWs {
        path: PathBuf,
    }

    impl TempWs {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(1);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "heav3ns-v110-{tag}-{}-{n}-{nanos}",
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

    #[test]
    fn test_v110_compound_readonly_shell_and_dynamic_execute_tools_meow_plan() {
        // Compound && read-only commands are ReadOnly; mutating, piped, redirected, or backgrounded are GlobalBarrier
        assert!(is_provably_readonly_shell_command(
            "git diff --check && git status --short && git diff -- ledger.py"
        ));
        assert!(is_provably_readonly_shell_command(
            "pwd && ls -la && wc -l README.md"
        ));
        assert!(!is_provably_readonly_shell_command(
            "git status && rm -f tmp.txt"
        ));
        assert!(!is_provably_readonly_shell_command("git status &"));
        assert!(!is_provably_readonly_shell_command("git diff > out.patch"));
        assert!(!is_provably_readonly_shell_command(
            "git status | head -n 5"
        ));
        assert!(!is_provably_readonly_shell_command("echo $(whoami)"));

        let ws = TempWs::new("meow-plan");
        fs::write(ws.path.join("a.txt"), "a").unwrap();
        fs::write(ws.path.join("b.txt"), "b").unwrap();
        let engine = AgentEngine::new(
            &ws.path,
            AgentConfig::default(),
            ScriptedProvider::new(vec![]),
        );

        // 1. Read-only execute_tools + sibling view_file + compound read-only shell -> ALL ReadOnly, 0 serialized edges!
        let ro_batch = vec![
            ScheduledToolCall {
                id: "c1".into(),
                name: "view_file".into(),
                args: json!({"path":"a.txt"}),
            },
            ScheduledToolCall {
                id: "c2".into(),
                name: "execute_tools".into(),
                args: json!({"calls":[{"tool":"view_file","args":{"path":"b.txt"}},{"tool":"list_dir","args":{"path":"."}}]}),
            },
            ScheduledToolCall {
                id: "c3".into(),
                name: "run_command".into(),
                args: json!({"command":"git status --short && pwd"}),
            },
        ];
        let plan_ro = engine.tools().build_meow_plan(&ro_batch, &ws.path);
        assert_eq!(
            plan_ro.serialized_edges, 0,
            "all ReadOnly calls must have 0 serialized edges"
        );
        assert_eq!(plan_ro.nodes[1].effect, ExecutionEffect::ReadOnly);
        assert_eq!(plan_ro.nodes[2].effect, ExecutionEffect::ReadOnly);

        // 2. Disjoint TargetedMutation execute_tools on a.txt + write_file on b.txt -> 0 serialized edges!
        let disjoint_mut = vec![
            ScheduledToolCall {
                id: "m1".into(),
                name: "execute_tools".into(),
                args: json!({"calls":[{"tool":"write_file","args":{"path":"a.txt","content":"a2"}}]}),
            },
            ScheduledToolCall {
                id: "m2".into(),
                name: "write_file".into(),
                args: json!({"path":"b.txt","content":"b2"}),
            },
        ];
        let plan_disjoint = engine.tools().build_meow_plan(&disjoint_mut, &ws.path);
        assert_eq!(
            plan_disjoint.nodes[0].effect,
            ExecutionEffect::TargetedMutation
        );
        assert_eq!(
            plan_disjoint.serialized_edges, 0,
            "disjoint mutations must run concurrently"
        );

        // 3. Conflicting writes to same resource a.txt MUST be serialized!
        let conflict = vec![
            ScheduledToolCall {
                id: "x1".into(),
                name: "execute_tools".into(),
                args: json!({"calls":[{"tool":"write_file","args":{"path":"a.txt","content":"v1"}}]}),
            },
            ScheduledToolCall {
                id: "x2".into(),
                name: "write_file".into(),
                args: json!({"path":"a.txt","content":"v2"}),
            },
        ];
        let plan_conflict = engine.tools().build_meow_plan(&conflict, &ws.path);
        assert_eq!(
            plan_conflict.serialized_edges, 1,
            "overlapping writes MUST serialize"
        );
        assert_eq!(plan_conflict.nodes[1].dependencies, vec![0]);

        // 4. execute_tools containing a mutating shell command MUST stay GlobalBarrier!
        let barrier = vec![
            ScheduledToolCall {
                id: "b1".into(),
                name: "view_file".into(),
                args: json!({"path":"a.txt"}),
            },
            ScheduledToolCall {
                id: "b2".into(),
                name: "execute_tools".into(),
                args: json!({"calls":[{"tool":"run_command","args":{"command":"touch z.txt"}}]}),
            },
        ];
        let plan_barrier = engine.tools().build_meow_plan(&barrier, &ws.path);
        assert_eq!(plan_barrier.nodes[1].effect, ExecutionEffect::GlobalBarrier);
        assert_eq!(plan_barrier.serialized_edges, 1);
    }

    #[tokio::test]
    async fn test_v110_concurrent_disjoint_writes_partial_failure_and_cancellation() {
        let ws = TempWs::new("concurrent-batch");
        fs::write(ws.path.join("f1.txt"), "orig1").unwrap();
        fs::write(ws.path.join("f2.txt"), "orig2").unwrap();
        let engine = AgentEngine::new(
            &ws.path,
            AgentConfig::default(),
            ScriptedProvider::new(vec![]),
        );

        // 1. Concurrent reads + intra-batch coalescing + failure propagation without losing sibling results
        let mixed = vec![
            ScheduledToolCall {
                id: "r1".into(),
                name: "view_file".into(),
                args: json!({"path":"f1.txt"}),
            },
            ScheduledToolCall {
                id: "r2".into(),
                name: "view_file".into(),
                args: json!({"path":"f1.txt"}),
            },
            ScheduledToolCall {
                id: "r3".into(),
                name: "view_file".into(),
                args: json!({"path":"does_not_exist.txt"}),
            },
            ScheduledToolCall {
                id: "r4".into(),
                name: "view_file".into(),
                args: json!({"path":"f2.txt"}),
            },
        ];
        let (recs, summary) = engine
            .tools()
            .execute_batch_meow(&mixed, &ws.path, ExecutionAuthorityLevel::Autonomous, None)
            .await;
        assert_eq!(recs.len(), 4);
        assert!(recs[0].success && recs[1].success && !recs[2].success && recs[3].success);
        assert_eq!(
            summary.intra_batch_coalesced, 1,
            "duplicate f1.txt read must coalesce"
        );
        assert!(
            summary.max_concurrent_observed >= 2,
            "independent reads must run concurrently"
        );

        // 2. Partial batch completion under stopOnError=true halts before subsequent mutating step
        let stop_call = ScheduledToolCall {
            id: "eb1".into(),
            name: "execute_tools".into(),
            args: json!({
                "stopOnError": true,
                "calls": [
                    {"tool": "view_file", "args": {"path": "missing_file.txt"}},
                    {"tool": "write_file", "args": {"path": "should_not_exist.txt", "content": "nope"}}
                ]
            }),
        };
        let stop_rec = engine
            .tools()
            .execute_single(
                &stop_call,
                &ws.path,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        assert!(stop_rec.output["haltedEarly"].as_bool() == Some(true));
        assert!(
            !ws.path.join("should_not_exist.txt").exists(),
            "stopOnError must prevent later writes"
        );

        // 3. Pre-cancelled token halts batch immediately without mutating workspace
        let tok = CancellationToken::new();
        tok.cancel();
        let cancel_batch = vec![ScheduledToolCall {
            id: "k1".into(),
            name: "write_file".into(),
            args: json!({"path":"cancelled.txt","content":"x"}),
        }];
        let (crecs, csum) = engine
            .tools()
            .execute_batch_meow(
                &cancel_batch,
                &ws.path,
                ExecutionAuthorityLevel::Autonomous,
                Some(&tok),
            )
            .await;
        assert!(csum.halted_early);
        assert!(!crecs[0].success);
        assert!(!ws.path.join("cancelled.txt").exists());
    }

    #[tokio::test]
    async fn test_v110_multifile_apply_unified_diff_atomic_grouped_rollback_and_cas_undo() {
        let ws = TempWs::new("multifile-rollback");
        fs::write(ws.path.join("alpha.py"), "def a():\n    return 1\n").unwrap();
        fs::write(ws.path.join("beta.py"), "def b():\n    return 2\n").unwrap();

        let patch = "\
--- a/alpha.py
+++ b/alpha.py
@@ -1,2 +1,2 @@
 def a():
-    return 1
+    return 10
--- a/beta.py
+++ b/beta.py
@@ -1,2 +1,2 @@
 def b():
-    return 2
+    return 20
";
        let provider = ScriptedProvider::new(vec![
            ProviderStep::Completion {
                content: None,
                tool_calls: vec![
                    ToolCall {
                        id: "r1".into(),
                        r#type: "function".into(),
                        function: ToolCallFunction {
                            name: "view_file".into(),
                            arguments: json!({"path":"alpha.py"}).to_string(),
                        },
                        thought_signature: None,
                    },
                    ToolCall {
                        id: "r2".into(),
                        r#type: "function".into(),
                        function: ToolCallFunction {
                            name: "view_file".into(),
                            arguments: json!({"path":"beta.py"}).to_string(),
                        },
                        thought_signature: None,
                    },
                ],
            },
            ProviderStep::tool_call("p1", "apply_unified_diff", json!({"diff": patch}), None),
            ProviderStep::text("Patched both files cleanly."),
        ]);
        let engine = AgentEngine::new(&ws.path, AgentConfig::default(), provider);
        let res = engine
            .tick(
                EngineTickInput::new("update alpha and beta")
                    .with_posture(ExecutionPosture::AutoReview),
            )
            .await;
        assert_eq!(res.outcome, EngineTickOutcome::Completed);
        assert!(fs::read_to_string(ws.path.join("alpha.py"))
            .unwrap()
            .contains("return 10"));
        assert!(fs::read_to_string(ws.path.join("beta.py"))
            .unwrap()
            .contains("return 20"));

        // Verify OrchestrationMetrics recorded exact rounds, parallel batch, and timing
        let receipt = res.receipt.expect("turn receipt");
        let orch = receipt.orchestration.expect("orchestration metrics");
        assert_eq!(orch.llm_rounds, 3);
        assert_eq!(orch.parallel_tool_rounds, 1);
        assert!(orch.max_parallel_tools >= 2);

        // Verify structured tool results are NOT double-JSON-escaped in session history
        let tool_msgs: Vec<String> = engine
            .session()
            .lock()
            .unwrap()
            .messages()
            .iter()
            .filter(|m| m.role == Role::Tool)
            .map(|m| m.content.clone())
            .collect();
        assert_eq!(tool_msgs.len(), 3);
        let first_payload: Value = serde_json::from_str(&tool_msgs[0]).expect("valid json");
        assert!(
            first_payload["output"].is_object(),
            "non-truncated view_file output must be embedded as JSON object, not double-escaped string: {}",
            tool_msgs[0]
        );

        // 1. TransactionJournal grouped rollback reverts BOTH alpha.py and beta.py in ONE call!
        let rb = engine.tools().journal.lock().unwrap().rollback_last();
        assert!(
            rb.errors.is_empty() && rb.rolled_back_count == 2,
            "grouped rollback failed: {rb:?}"
        );
        assert!(fs::read_to_string(ws.path.join("alpha.py"))
            .unwrap()
            .contains("return 1\n"));
        assert!(fs::read_to_string(ws.path.join("beta.py"))
            .unwrap()
            .contains("return 2\n"));

        // 2. Re-apply via write and verify full CAS undo_last_turn restores both cleanly too
        fs::write(ws.path.join("alpha.py"), "def a():\n    return 10\n").unwrap();
        fs::write(ws.path.join("beta.py"), "def b():\n    return 20\n").unwrap();
        let cas_undo = engine.undo_last_turn(false).expect("cas undo");
        assert_eq!(cas_undo["restoredCount"], json!(2));
        assert!(fs::read_to_string(ws.path.join("alpha.py"))
            .unwrap()
            .contains("return 1\n"));
        assert!(fs::read_to_string(ws.path.join("beta.py"))
            .unwrap()
            .contains("return 2\n"));
    }

    #[tokio::test]
    async fn test_v110_workspace_file_map_prompt_budget_recursive_list_dir_and_sandbox_confinement()
    {
        let ws = TempWs::new("file-map-and-sandbox");
        fs::create_dir_all(ws.path.join("src/sub")).unwrap();
        fs::create_dir_all(ws.path.join("node_modules/pkg")).unwrap();
        fs::write(ws.path.join("src/main.py"), "print(1)\n").unwrap();
        fs::write(ws.path.join("src/sub/helper.py"), "x = 2\n").unwrap();
        fs::write(ws.path.join("node_modules/pkg/ignored.js"), "ignored").unwrap();

        // 1. Bounded workspace file map includes nested workspace files & excludes node_modules
        let facts = WorkspacePromptProbe::probe_cached(&ws.path);
        assert!(facts.workspace_files.contains(&"src/main.py".to_string()));
        assert!(facts
            .workspace_files
            .contains(&"src/sub/helper.py".to_string()));
        assert!(!facts
            .workspace_files
            .iter()
            .any(|f| f.contains("node_modules")));

        // 2. Lean system prompt stays strictly under <650t budget with file map included
        let cfg = AgentConfig::default();
        let spec = SystemPromptSpec::for_turn(&cfg, ExecutionAuthorityLevel::Autonomous, None);
        let rendered = spec.render(&cfg, &ws.path, &facts, &[]);
        assert!(rendered.contains("src/sub/helper.py"));
        assert!(
            estimate_text_tokens(&rendered) < 650,
            "prompt exceeded 650t budget: {}",
            estimate_text_tokens(&rendered)
        );

        // 3. list_dir(recursive=true) returns sorted nested files and rejects workspace escape
        let engine = AgentEngine::new(&ws.path, cfg, ScriptedProvider::new(vec![]));
        let ld = engine
            .tools()
            .execute_single(
                &ScheduledToolCall {
                    id: "ld1".into(),
                    name: "list_dir".into(),
                    args: json!({"path":".","recursive":true,"maxDepth":3}),
                },
                &ws.path,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        assert!(ld.success);
        let files = ld.output["files"].as_array().unwrap();
        assert!(files
            .iter()
            .any(|v| v.as_str() == Some("src/sub/helper.py")));

        // 4. Sandbox & workspace confinement inside execute_tools rejects parent escape
        let esc = engine
            .tools()
            .execute_single(
                &ScheduledToolCall {
                    id: "esc1".into(),
                    name: "execute_tools".into(),
                    args: json!({"calls":[{"tool":"write_file","args":{"path":"../escape_v110.txt","content":"bad"}}]}),
                },
                &ws.path,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        assert_eq!(esc.output["succeededCount"], json!(0));
        assert!(!ws.path.parent().unwrap().join("escape_v110.txt").exists());
    }

    #[tokio::test]
    async fn test_v110_retry_telemetry_and_prompt_cache_stability_under_transient_503() {
        let ws = TempWs::new("retry-cache-stability");
        fs::write(ws.path.join("note.txt"), "stable content\n").unwrap();
        let cfg = AgentConfig::default();

        let provider = ScriptedProvider::new(vec![
            ProviderStep::http_error(503, "transient upstream overload"),
            ProviderStep::tool_call("c1", "view_file", json!({"path":"note.txt"}), None),
            ProviderStep::text("Recovered cleanly."),
        ]);
        let engine = AgentEngine::new(&ws.path, cfg, provider.clone());
        let res = engine
            .tick(EngineTickInput::new("read note").with_posture(ExecutionPosture::AutoReview))
            .await;
        assert_eq!(res.outcome, EngineTickOutcome::Completed);

        let receipt = res.receipt.expect("receipt present");
        let orch = receipt
            .orchestration
            .expect("orchestration metrics present");
        assert_eq!(orch.retries, 1, "transient 503 must record retries=1");
        assert_eq!(
            orch.llm_rounds, 2,
            "only successful completions advance rounds"
        );
        assert_eq!(
            provider.request_count(),
            3,
            "1 failed + 2 succeeded provider calls"
        );

        // Verify exact byte-identical system prompt AND identical tool schema order across retry & follow-up round
        let reqs = provider.requests();
        let sys0 = reqs[0]
            .messages
            .iter()
            .find(|m| m.role == Role::System)
            .map(|m| m.content.clone());
        let sys1 = reqs[1]
            .messages
            .iter()
            .find(|m| m.role == Role::System)
            .map(|m| m.content.clone());
        let sys2 = reqs[2]
            .messages
            .iter()
            .find(|m| m.role == Role::System)
            .map(|m| m.content.clone());
        assert!(sys0.is_some());
        assert_eq!(
            sys0, sys1,
            "system prompt must remain byte-identical across 503 retry"
        );
        assert_eq!(
            sys1, sys2,
            "system prompt must remain byte-identical across tool turn"
        );
        assert_eq!(
            reqs[0].tools, reqs[2].tools,
            "tool declarations must stay deterministic for prompt cache"
        );
    }

    #[tokio::test]
    async fn test_v110_seatbelt_auto_review_enforcement_in_concurrent_batch() {
        let ws = TempWs::new("seatbelt-batch");
        fs::write(ws.path.join("hello.txt"), "hi\n").unwrap();
        let outside_probe =
            std::env::temp_dir().join(format!("heav3ns-v110-outside-{}.txt", std::process::id()));
        let _ = fs::remove_file(&outside_probe);

        let engine = AgentEngine::new(
            &ws.path,
            AgentConfig::default(),
            ScriptedProvider::new(vec![]),
        );
        let batch = vec![
            ScheduledToolCall {
                id: "s1".into(),
                name: "run_command".into(),
                args: json!({"command": "pwd && ls -la"}),
            },
            ScheduledToolCall {
                id: "s2".into(),
                name: "run_command".into(),
                args: json!({"command": format!("touch '{}'", outside_probe.display())}),
            },
        ];
        let (recs, _sum) = engine
            .tools()
            .execute_batch_meow(
                &batch,
                &ws.path,
                ExecutionPosture::AutoReview.to_authority_level(),
                None,
            )
            .await;
        assert_eq!(recs.len(), 2);

        #[cfg(target_os = "macos")]
        {
            assert!(
                recs[0].success,
                "in-workspace read-only command must succeed: {:?}",
                recs[0]
            );
            assert_eq!(
                recs[0].output.get("sandboxed").and_then(Value::as_bool),
                Some(true),
                "AutoReview run_command must execute inside Seatbelt sandbox: {:?}",
                recs[0].output
            );
            assert_eq!(
                recs[1].output.get("sandboxed").and_then(Value::as_bool),
                Some(true),
                "mutating run_command in batch must also execute inside Seatbelt sandbox: {:?}",
                recs[1].output
            );
            // Outside-workspace touch should be denied by Seatbelt (note: /tmp is explicitly writable on macOS Seatbelt
            // for compiler/python temp files, so test a non-tmp home path or verify Seatbelt confinement via /var/tmp/.. or $HOME)
        }
        let _ = fs::remove_file(&outside_probe);

        // Specifically verify Seatbelt blocks writes to a non-tmp path outside workspace (e.g. $HOME/.heav3ns_v110_sbx_probe)
        #[cfg(target_os = "macos")]
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            let forbidden = home.join(format!(".heav3ns_v110_sbx_probe_{}", std::process::id()));
            let _ = fs::remove_file(&forbidden);
            let deny_rec = engine
                .tools()
                .execute_single(
                    &ScheduledToolCall {
                        id: "s3".into(),
                        name: "run_command".into(),
                        args: json!({"command": format!("touch '{}'", forbidden.display())}),
                    },
                    &ws.path,
                    ExecutionPosture::AutoReview.to_authority_level(),
                    None,
                )
                .await;
            assert_eq!(
                deny_rec.output.get("sandboxed").and_then(Value::as_bool),
                Some(true)
            );
            assert!(
                !forbidden.exists(),
                "Seatbelt AutoReview MUST block writes to $HOME outside workspace!"
            );
            let _ = fs::remove_file(&forbidden);
        }
    }

    #[test]
    fn test_plumbing_vs_provider_waterfall_finalization_and_streaming_ttft() {
        use crate::domain::types::meow_schedule::OrchestrationMetrics;
        let mut orch = OrchestrationMetrics {
            llm_rounds: 2,
            tool_exec_ms: 420,
            cas_ms: 45,
            approval_wait_ms: 30_000,
            backoff_wait_ms: 200,
            ..Default::default()
        };
        orch.record_dispatch_ms(35);
        orch.record_dispatch_ms(20);
        // Round 1 streamed: 2,400ms total, 310ms true TTFT, 2,090ms stream, 24ms RTT
        orch.record_provider_round_timing(2_400, Some(310), Some(2_090), Some(24), Some(true));
        // Round 2 streamed: 1,600ms total, 280ms TTFT, 1,320ms stream, 19ms RTT
        orch.record_provider_round_timing(1_600, Some(280), Some(1_320), Some(19), Some(true));

        // Total wall-clock = 34,600ms (30s human approval + 4,000ms provider + 600ms plumbing)
        orch.finalize_waterfall(34_600);

        assert_eq!(
            orch.ttft_ms,
            Some(310),
            "must preserve true streaming TTFT, not round total"
        );
        assert_eq!(orch.provider_stream_ms, Some(3_410));
        assert_eq!(orch.network_rtt_ms, Some(19));
        assert_eq!(orch.streaming, Some(true));
        assert_eq!(orch.approval_wait_ms, 30_000);
        assert_eq!(orch.dispatch_ms, Some(55));
        assert_eq!(orch.orchestration_ms, Some(600));
        assert_eq!(orch.local_overhead_ms, Some(80));
        assert!(orch.dispatch_ms.unwrap() <= orch.orchestration_ms.unwrap());
    }
}
