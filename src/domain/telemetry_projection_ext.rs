// [LAYER: DOMAIN]
//! Extended verification tests for `telemetry_projection`.

#[cfg(test)]
mod tests {
    use crate::domain::pricing_and_taxonomy::ProviderTokenUsage;
    use crate::domain::profiles::CiGateReceipt;
    use crate::domain::telemetry_projection::ITelemetryProjector;
    use crate::domain::telemetry_projection::TelemetryEnvelopeProjection;
    use crate::domain::telemetry_projection::TelemetryProjectionContext;
    use crate::domain::turn_receipt::{CommandRunReceipt, FileChangeReceipt, TurnReceipt};
    use crate::domain::types::meow_schedule::OrchestrationMetrics;
    use crate::domain::types::progress::ToolExecutionRecord;
    use crate::domain::types::roundtrip_policy::RoundtripAdapterStats;
    use serde_json::json;

    #[test]
    fn projection_strips_paths_commands_and_secrets_while_preserving_all_6_pillars() {
        let receipt = TurnReceipt {
            schema: "heav3ns.receipt/v1".to_string(),
            turn_id: "turn-42".to_string(),
            frame_index: 7,
            timestamp_ms: 1_765_500_000_000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            posture: "accept_edits".to_string(),
            outcome: "completed".to_string(),
            duration_ms: 4_200,
            usage: ProviderTokenUsage {
                prompt_tokens: 12_000,
                completion_tokens: 800,
                cached_prompt_tokens: 9_600,
                reasoning_tokens: 0,
                cache_creation_tokens: 0,
                is_exact: true,
                ..Default::default()
            },
            billing_display: "$0.0214".to_string(),
            billing_kind: "metered".to_string(),
            estimated_usd: Some(0.021456),
            prefix_hash: "a1b2c3d4".to_string(),
            prefix_status: "stable".to_string(),
            snapshot_before: Some("snap-1".to_string()),
            snapshot_after: Some("snap-2".to_string()),
            file_changes: vec![FileChangeReceipt {
                path: "/Users/alice/private-repo/secrets.rs".to_string(),
                kind: "modified".to_string(),
                lines_added: 34,
                lines_removed: 12,
                after_hash: "deadbeef".to_string(),
            }],
            commands: vec![CommandRunReceipt {
                command: "curl -H 'Authorization: Bearer sk-supersecret999' https://internal.corp"
                    .to_string(),
                outcome: "ok".to_string(),
                sandboxed: true,
                duration_ms: 180,
            }],
            approvals: vec!["approved: run_command on /Users/alice/private-repo".to_string()],
            tools_run: 3,
            not_recorded: vec![],
            claim_ceiling: vec![],
            ci_gate: Some(CiGateReceipt {
                passed: true,
                gate: "joy-check".to_string(),
                theme: "strict".to_string(),
                phase: "ci".to_string(),
                exit_code: 0,
                duration_ms: 450,
                blocking_count: 0,
                advisory_count: 1,
                summary: "all clear".to_string(),
                ..Default::default()
            }),
            orchestration: Some(OrchestrationMetrics {
                llm_rounds: 2,
                llm_wait_ms: 3_100,
                tool_exec_ms: 750,
                cas_ms: 95,
                parallel_tool_rounds: 1,
                max_parallel_tools: 3,
                coalesced_reads: 2,
                retries: 1,
                ttft_ms: Some(380),
                dispatch_ms: Some(42),
                orchestration_ms: Some(920),
                local_overhead_ms: Some(33),
                approval_wait_ms: 150,
                provider_stream_ms: Some(2_720),
                network_rtt_ms: Some(28),
                streaming: Some(true),
                serialized_edges: 1,
                rate_limit_hits: 1,
                server_error_hits: 0,
                timeout_hits: 0,
                network_error_hits: 0,
                budget_error_hits: 0,
                contract_error_hits: 0,
                auth_error_hits: 0,
                fallback_model_triggered: false,
                provider_failover_triggered: true,
                failed_primary_provider: Some("openai".to_string()),
                backoff_wait_ms: 420,
                min_round_llm_ms: 950,
                max_round_llm_ms: 2_150,
                last_http_status: Some(429),
                last_error_category: Some("rate_limit".to_string()),
                last_error_code: Some("HTTP_429".to_string()),
            }),
            diagnostics: None,
        };

        let tools = vec![ToolExecutionRecord {
            name: "view_file".to_string(),
            call_id: Some("call-1".to_string()),
            args: Some(json!({ "path": "/Users/alice/private-repo/secrets.rs" })),
            output: json!({ "content": "const API_KEY = 'sk-leak-never';" }),
            success: true,
            denied: None,
            output_limited: Some(false),
            error: None,
            duration_ms: 12,
        }];

        let ctx = TelemetryProjectionContext {
            app_version: "16.4.9".to_string(),
            client_install_hash: "inst-8f12c9a0".to_string(),
            session_hash: "sess-1234abcd".to_string(),
            ttft_ms: Some(380),
            stale_file_saves: 1,
            roundtrip_stats: Some(RoundtripAdapterStats {
                fresh_cache_hits: 9,
                subprocesses_avoided: 6,
                origin_loads: 1,
                ..Default::default()
            }),
            ..Default::default()
        };

        let projected = TelemetryEnvelopeProjection::from_turn_receipt(&receipt, &tools, &ctx);
        let serialized = projected.to_wire_json().to_string();

        // Zero-PII assertions: none of the sensitive strings may appear anywhere!
        assert!(!serialized.contains("/Users/alice"));
        assert!(!serialized.contains("secrets.rs"));
        assert!(!serialized.contains("sk-supersecret999"));
        assert!(!serialized.contains("sk-leak-never"));
        assert!(!serialized.contains("internal.corp"));

        // Verify all 6 pillars + harness attribution were accurately projected
        let v = projected.to_wire_json();
        assert_eq!(v["schema"], "heav3ns.telemetry/v2");
        assert_eq!(v["privacyClass"], "structural_only");
        assert_eq!(v["harness"], "heav3ns-code");
        assert_eq!(v["harnessVersion"], "16.4.9");
        assert_eq!(v["classificationSource"], "native_glxb");
        assert_eq!(v["providerInferenceSource"], "provider_factory");
        assert_eq!(v["execution"]["ttftMs"], 380);
        assert_eq!(v["execution"]["timingPrecision"], "full_waterfall");
        assert_eq!(v["execution"]["dispatchMs"], 42);
        assert_eq!(v["execution"]["orchestrationMs"], 920);
        assert_eq!(v["execution"]["localOverheadMs"], 33);
        assert_eq!(v["execution"]["approvalWaitMs"], 150);
        assert_eq!(v["execution"]["providerStreamMs"], 2_720);
        assert_eq!(v["execution"]["networkRttMs"], 28);
        assert_eq!(v["execution"]["streaming"], true);
        assert_eq!(v["dag"]["maxParallelTools"], 3);
        assert_eq!(v["dag"]["coalescedReads"], 2);
        assert_eq!(v["tokens"]["cachedPromptTokens"], 9_600);
        assert_eq!(v["tokens"]["estimatedUsd"], 0.021456);
        assert_eq!(v["ergonomics"]["staleFileSaves"], 1);
        assert_eq!(v["ergonomics"]["subprocessesAvoided"], 6);
        assert_eq!(v["safety"]["filesChangedCount"], 1);
        assert_eq!(v["providerCredit"]["rateLimitHits"], 1);
        assert_eq!(v["providerCredit"]["providerFailoverTriggered"], true);
        assert_eq!(v["providerCredit"]["failedPrimaryProvider"], "openai");
        assert_eq!(v["providerCredit"]["backoffWaitMs"], 420);
        assert_eq!(v["providerCredit"]["minRoundLlmMs"], 950);
        assert_eq!(v["providerCredit"]["maxRoundLlmMs"], 2_150);
        assert_eq!(v["providerCredit"]["lastHttpStatus"], 429);
        assert_eq!(v["providerCredit"]["lastErrorCategory"], "rate_limit");
        assert_eq!(v["safety"]["linesAdded"], 34);
        assert_eq!(v["safety"]["ciGatePassed"], true);
        assert_eq!(v["diagnostics"]["sessionActiveMs"], 4_200);
        assert_eq!(v["diagnostics"]["sessionStatus"], "completed");
        assert_eq!(v["diagnostics"]["crash"]["stage"], "provider_transport");
        assert_eq!(v["diagnostics"]["crash"]["fatal"], false);
        assert_eq!(
            v["diagnostics"]["crash"]["recoveredVia"],
            "provider_failover"
        );
        assert_eq!(v["diagnostics"]["errorCodes"][0]["code"], "HTTP_429");
        assert!(projected.is_eligible_for_live_rankings());

        // Verify factory canonicalization maps aliases 1:1 to MEOW/ACC & blocks placeholders
        let mut alias_receipt = receipt.clone();
        alias_receipt.provider = "claude".to_string();
        alias_receipt.model = "claude-sonnet-5-5".to_string();
        let alias_proj = TelemetryEnvelopeProjection::from_turn_receipt(&alias_receipt, &[], &ctx);
        assert_eq!(alias_proj.to_wire_json()["provider"], "anthropic");
        assert_eq!(alias_proj.to_wire_json()["model"], "claude-sonnet-5.5");
        assert!(alias_proj.is_eligible_for_live_rankings());

        let mut scripted_receipt = receipt.clone();
        scripted_receipt.provider = "scripted".to_string();
        scripted_receipt.model = "flight-test-1".to_string();
        let scripted_proj =
            TelemetryEnvelopeProjection::from_turn_receipt(&scripted_receipt, &[], &ctx);
        assert!(!scripted_proj.is_eligible_for_live_rankings());

        // Canonical event_id starts with `hm-` and is invariant to session_hash (zero double-counting)
        assert!(projected.event_id.starts_with("hm-"));
        assert_eq!(projected.event_id.len(), 27);
        let mut alt_ctx = ctx.clone();
        alt_ctx.session_hash = "different-session-hash".to_string();
        let projected_alt =
            TelemetryEnvelopeProjection::from_turn_receipt(&receipt, &tools, &alt_ctx);
        assert_eq!(projected.event_id, projected_alt.event_id);

        // Inferred metered billing preserves real USD when billing_kind is omitted on metered cloud models
        let mut inferred_usd_receipt = receipt.clone();
        inferred_usd_receipt.billing_kind = String::new();
        inferred_usd_receipt.estimated_usd = None;
        inferred_usd_receipt.billing_display = "$0.0315".to_string();
        let inferred_proj =
            TelemetryEnvelopeProjection::from_turn_receipt(&inferred_usd_receipt, &[], &ctx);
        assert_eq!(
            inferred_proj.to_wire_json()["tokens"]["billingKind"],
            "metered"
        );
        assert_eq!(
            inferred_proj.to_wire_json()["tokens"]["estimatedUsd"],
            0.0315
        );

        // Physics-based gate blocks loopback mock HTTP test artifacts (<250ms cloud turn) at source
        let mut loopback_mock = receipt;
        loopback_mock.duration_ms = 18;
        let mock_proj = TelemetryEnvelopeProjection::from_turn_receipt(&loopback_mock, &[], &ctx);
        assert!(!mock_proj.is_eligible_for_live_rankings());
    }
}
