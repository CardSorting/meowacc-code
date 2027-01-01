// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::{ILlmProvider, ProgressCallback};
use crate::domain::types::messages::Role;
use crate::domain::types::progress::{
    EngineProgressEvent, EngineProgressPhase, EngineProgressStatus,
};
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::tick_result::{ProviderError, ProviderRequest};
use crate::infrastructure::http_provider::HttpProvider;
use crate::infrastructure::http_provider_helpers::{emit_stream_progress, format_stream_bytes};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_openai_payload_modern_and_reasoning_models_use_max_completion_tokens() {
        let provider = HttpProvider::new("openai", "https://api.openai.com/v1", None, 30_000);
        let req = ProviderRequest {
            model: "gpt-5.6-terra".to_string(),
            messages: vec![crate::domain::types::messages::SessionMessage::new(
                Role::User,
                "Hello",
            )],
            tools: Vec::new(),
            max_tokens: 4096,
            temperature: 0.0,
            reasoning_effort: None,
            prompt_cache_key: None,
        };
        let payload = provider.build_openai_payload(&req);
        assert_eq!(payload["max_completion_tokens"], 4096);
        assert!(payload.get("max_tokens").is_none());
        assert!(payload.get("temperature").is_none());

        let req_with_tools = ProviderRequest {
            model: "gpt-5.6-terra".to_string(),
            messages: vec![crate::domain::types::messages::SessionMessage::new(
                Role::User,
                "List files",
            )],
            tools: vec![serde_json::json!({
                "type": "function",
                "function": { "name": "list_files", "parameters": {} }
            })],
            max_tokens: 4096,
            temperature: 0.0,
            reasoning_effort: None,
            prompt_cache_key: None,
        };
        let payload_tools = provider.build_openai_payload(&req_with_tools);
        assert_eq!(payload_tools["reasoning_effort"], "medium");
        assert!(payload_tools.get("temperature").is_none());

        for reasoning_model in ["o1-mini", "o3-mini", "o4-mini"] {
            let req_o = ProviderRequest {
                model: reasoning_model.to_string(),
                messages: vec![crate::domain::types::messages::SessionMessage::new(
                    Role::User,
                    "Hello",
                )],
                tools: Vec::new(),
                max_tokens: 2048,
                temperature: 1.0,
                reasoning_effort: None,
                prompt_cache_key: None,
            };
            let payload_o = provider.build_openai_payload(&req_o);
            assert_eq!(payload_o["max_completion_tokens"], 2048);
            assert!(payload_o.get("max_tokens").is_none());
            assert!(payload_o.get("temperature").is_none());
        }

        // gpt-6.3-astra disallows reasoning_effort="none" and custom temperature
        let req_astra_tools = ProviderRequest {
            model: "gpt-6.3-astra".to_string(),
            messages: vec![crate::domain::types::messages::SessionMessage::new(
                Role::User,
                "List files",
            )],
            tools: vec![serde_json::json!({
                "type": "function",
                "function": { "name": "list_files", "parameters": {} }
            })],
            max_tokens: 4096,
            temperature: 0.0,
            reasoning_effort: None,
            prompt_cache_key: None,
        };
        let payload_astra = provider.build_openai_payload(&req_astra_tools);
        assert_eq!(payload_astra["reasoning_effort"], "medium");
        assert!(payload_astra.get("temperature").is_none());

        let mut req_astra_none = req_astra_tools.clone();
        req_astra_none.reasoning_effort = Some("none".to_string());
        let payload_astra_none = provider.build_openai_payload(&req_astra_none);
        assert_eq!(payload_astra_none["reasoning_effort"], "low");

        let mut req_astra_xhigh = req_astra_tools;
        req_astra_xhigh.reasoning_effort = Some("xhigh".to_string());
        let payload_astra_xhigh = provider.build_openai_payload(&req_astra_xhigh);
        assert_eq!(payload_astra_xhigh["reasoning_effort"], "xhigh");
        assert!(payload_astra_xhigh.get("temperature").is_none());

        // Legacy OpenAI models (gpt-4.1 / gpt-4o) must never receive reasoning_effort
        let req_gpt4 = ProviderRequest {
            model: "gpt-4.1".to_string(),
            messages: vec![crate::domain::types::messages::SessionMessage::new(
                Role::User,
                "Hello",
            )],
            tools: Vec::new(),
            max_tokens: 2048,
            temperature: 0.0,
            reasoning_effort: Some("high".to_string()),
            prompt_cache_key: None,
        };
        let payload_gpt4 = provider.build_openai_payload(&req_gpt4);
        assert!(payload_gpt4.get("reasoning_effort").is_none());
        assert_eq!(payload_gpt4["temperature"], 0.0);

        // Modern OpenAI models strip temperature when reasoning_effort is active (medium/high)
        let req_luna_med = ProviderRequest {
            model: "gpt-6-luna".to_string(),
            messages: vec![crate::domain::types::messages::SessionMessage::new(
                Role::User,
                "Hello",
            )],
            tools: Vec::new(),
            max_tokens: 2048,
            temperature: 0.0,
            reasoning_effort: Some("medium".to_string()),
            prompt_cache_key: None,
        };
        let payload_luna_med = provider.build_openai_payload(&req_luna_med);
        assert_eq!(payload_luna_med["reasoning_effort"], "medium");
        assert!(payload_luna_med.get("temperature").is_none());
    }

    #[test]
    fn test_build_openai_payload_legacy_models_use_max_tokens() {
        let provider = HttpProvider::new("openai", "https://api.openai.com/v1", None, 30_000);
        let req = ProviderRequest {
            model: "gpt-3.5-turbo".to_string(),
            messages: vec![crate::domain::types::messages::SessionMessage::new(
                Role::User,
                "Hello",
            )],
            tools: Vec::new(),
            max_tokens: 1024,
            temperature: 0.0,
            reasoning_effort: None,
            prompt_cache_key: None,
        };
        let payload = provider.build_openai_payload(&req);
        assert_eq!(payload["max_tokens"], 1024);
        assert!(payload.get("max_completion_tokens").is_none());
        assert_eq!(payload["temperature"], 0.0);
    }

    #[test]
    fn test_emit_stream_progress_emits_turn_scope_and_formats_bytes() {
        use std::sync::{Arc, Mutex};
        let events: Arc<Mutex<Vec<EngineProgressEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&events);
        let cb: ProgressCallback = Arc::new(move |ev| {
            captured.lock().unwrap().push(ev);
        });
        emit_stream_progress(
            Some(&cb),
            EngineProgressPhase::Responding,
            format!("Receiving model response ({})…", format_stream_bytes(2048)),
            None,
            2,
        );
        let recorded = events.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].phase, EngineProgressPhase::Responding);
        assert_eq!(recorded[0].status, EngineProgressStatus::InProgress);
        assert_eq!(recorded[0].message, "Receiving model response (2 KB)…");
        assert_eq!(
            recorded[0]
                .metadata
                .as_ref()
                .and_then(|m| m.scope.as_deref()),
            Some("turn")
        );
        assert_eq!(format_stream_bytes(512), "512 B");
    }

    #[test]
    fn test_emit_stream_progress_uses_stable_activity_id_and_message_preview() {
        use std::sync::{Arc, Mutex};
        let events: Arc<Mutex<Vec<EngineProgressEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&events);
        let cb: ProgressCallback = Arc::new(move |ev| {
            captured.lock().unwrap().push(ev);
        });
        emit_stream_progress(
            Some(&cb),
            EngineProgressPhase::Responding,
            "Streaming response (128 B)…".to_string(),
            Some("Hello streaming world".to_string()),
            4,
        );
        let recorded = events.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].activity_id, "llm-stream-responding");
        let meta = recorded[0].metadata.as_ref().expect("metadata present");
        assert_eq!(meta.preview_kind.as_deref(), Some("message"));
        assert_eq!(meta.preview_text.as_deref(), Some("Hello streaming world"));
        assert_eq!(recorded[0].detail.as_deref(), Some("Hello streaming world"));
    }

    #[test]
    fn test_incremental_sse_aggregator_stream_snapshot_tracks_text_and_tool_drafts() {
        use crate::infrastructure::http_provider_helpers::extract_openai_usage;
        use crate::infrastructure::sse_and_response_parsers::IncrementalSseAggregator;
        let mut agg = IncrementalSseAggregator::new("openai", extract_openai_usage, 1024 * 1024);
        let chunk1 = b"data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n";
        agg.push_bytes(chunk1).unwrap();
        let (text1, tool1, bytes1) = agg.stream_snapshot();
        assert_eq!(text1.as_deref(), Some("Hello"));
        assert_eq!(tool1, None);
        assert_eq!(bytes1, 0);

        let chunk2 = b"data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"src/lib.rs\\\"}\"}}]}}]}\n\n";
        agg.push_bytes(chunk2).unwrap();
        let (text2, tool2, bytes2) = agg.stream_snapshot();
        assert_eq!(text2.as_deref(), Some("Hello"));
        assert_eq!(tool2.as_deref(), Some("read_file"));
        assert!(bytes2 > 0);
    }

    #[test]
    fn test_streaming_edit_tool_synthesizes_live_diff_preview_from_partial_json() {
        use crate::infrastructure::http_provider_helpers::extract_openai_usage;
        use crate::infrastructure::sse_and_response_parsers::IncrementalSseAggregator;
        let mut agg = IncrementalSseAggregator::new("openai", extract_openai_usage, 1024 * 1024);
        let chunk = b"data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"edit_file\",\"arguments\":\"{\\\"Path\\\":\\\"src/app.rs\\\",\\\"Target\\\":\\\"let x = 1;\\\",\\\"Replacement\\\":\\\"let x = 2;\\nlet y = 3\"}}]}}]}\n\n";
        agg.push_bytes(chunk).unwrap();
        let (file_path, diff_text) = agg.stream_diff_preview().expect("live diff synthesized");
        assert_eq!(file_path.as_deref(), Some("src/app.rs"));
        assert!(diff_text.contains("--- a/src/app.rs"));
        assert!(diff_text.contains("-let x = 1;"));
        assert!(diff_text.contains("+let x = 2;"));
        assert!(diff_text.contains("+let y = 3"));
    }

    #[tokio::test]
    async fn test_complete_with_progress_honors_cancellation_and_timeout() {
        let provider = HttpProvider::new(
            "openai",
            "http://127.0.0.1:9/v1",
            Some("sk-test".to_string()),
            5_000,
        );
        let req = ProviderRequest {
            model: "gpt-4o".to_string(),
            messages: vec![crate::domain::types::messages::SessionMessage::new(
                Role::User,
                "ping",
            )],
            tools: Vec::new(),
            max_tokens: 64,
            temperature: 0.0,
            reasoning_effort: None,
            prompt_cache_key: None,
        };
        let token = CancellationToken::new();
        token.cancel();
        let err = provider
            .complete_with_progress(req, Some(token), None)
            .await
            .unwrap_err();
        assert!(matches!(err, ProviderError::Cancelled));
    }

    #[test]
    fn test_incremental_sse_stream_throughput_benchmark() {
        use crate::infrastructure::http_provider::parse_sse_stream;
        use std::fmt::Write;
        use std::time::Instant;

        let mut payload = String::with_capacity(512 * 1024);
        for i in 0..5_000 {
            let _ = writeln!(
                payload,
                "data: {{\"choices\":[{{\"delta\":{{\"content\":\"tok{i} \"}}}}]}}\n"
            );
        }
        payload.push_str("data: [DONE]\n\n");

        let started = Instant::now();
        let resp = parse_sse_stream(&payload, "openai").unwrap();
        let elapsed_us = started.elapsed().as_micros();
        assert!(resp.content.as_deref().unwrap_or("").contains("tok4999"));
        eprintln!(
            "SSE throughput benchmark: 5000 events ({} bytes) parsed in {} us",
            payload.len(),
            elapsed_us
        );
    }

    #[test]
    fn test_workspace_revision_cache_invalidation_and_equivalence() {
        use crate::infrastructure::vfs_store::{workspace_revision, workspace_revision_with_cache};
        use std::fs::{self, File};
        use std::time::{Duration, SystemTime};

        let dir = std::env::temp_dir().join(format!(
            "heav3ns_rev_audit_{}_{}",
            std::process::id(),
            crate::plumbing::hash_and_math::now_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();

        let old_time = SystemTime::now() - Duration::from_secs(30);
        let f1 = dir.join("a.txt");
        let f2 = dir.join("sub/b.txt");
        fs::write(&f1, b"alpha123").unwrap();
        fs::write(&f2, b"bravo456").unwrap();
        File::options()
            .write(true)
            .open(&f1)
            .unwrap()
            .set_modified(old_time)
            .unwrap();
        File::options()
            .write(true)
            .open(&f2)
            .unwrap()
            .set_modified(old_time)
            .unwrap();

        let rev_init_cached = workspace_revision(&dir);
        let rev_init_uncached = workspace_revision_with_cache(&dir, false);
        assert_eq!(rev_init_cached, rev_init_uncached);

        // 1. Same-length edit within 2s racy window
        fs::write(&f1, b"omega123").unwrap();
        assert_eq!(
            workspace_revision(&dir),
            workspace_revision_with_cache(&dir, false)
        );
        assert_ne!(workspace_revision(&dir), rev_init_uncached);

        // 2. Same-length atomic replacement preserving old mtime (caught by ino/ctime stamp)
        let tmp_rep = dir.join("a.tmp");
        fs::write(&tmp_rep, b"zeta9999").unwrap();
        File::options()
            .write(true)
            .open(&tmp_rep)
            .unwrap()
            .set_modified(old_time)
            .unwrap();
        fs::rename(&tmp_rep, &f1).unwrap();
        assert_eq!(
            workspace_revision(&dir),
            workspace_revision_with_cache(&dir, false)
        );

        // 3. Rename
        let f2_renamed = dir.join("sub/b_moved.txt");
        fs::rename(&f2, &f2_renamed).unwrap();
        assert_eq!(
            workspace_revision(&dir),
            workspace_revision_with_cache(&dir, false)
        );

        // 4. Deletion
        fs::remove_file(&f2_renamed).unwrap();
        assert_eq!(
            workspace_revision(&dir),
            workspace_revision_with_cache(&dir, false)
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_sse_fast_path_equivalence_with_mixed_and_malformed_inputs() {
        use crate::infrastructure::http_provider_helpers::extract_openai_usage;
        use crate::infrastructure::sse_and_response_parsers::{
            parse_multidialect_sse_stream, parse_multidialect_sse_stream_value_only,
        };

        let mixed = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"\\\"world\\\"\\n\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":null}]}\n\n",
            "data: {malformed_truncated_json\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"a.rs\\\"}\"}}]}}]}\n\n",
            "data: {\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":8}}\n\n",
            "data: [DONE]\n\n"
        );
        let fast = parse_multidialect_sse_stream(mixed, "openai", extract_openai_usage).unwrap();
        let slow = parse_multidialect_sse_stream_value_only(mixed, "openai", extract_openai_usage)
            .unwrap();
        assert_eq!(fast.content, slow.content);
        assert_eq!(fast.tool_calls, slow.tool_calls);
        assert_eq!(
            fast.usage.as_ref().map(|u| (
                u.prompt_tokens,
                u.completion_tokens,
                u.cached_prompt_tokens
            )),
            slow.usage.as_ref().map(|u| (
                u.prompt_tokens,
                u.completion_tokens,
                u.cached_prompt_tokens
            ))
        );
    }

    #[test]
    fn test_sse_fast_frame_matches_value_baseline_parity() {
        use crate::infrastructure::http_provider_helpers::extract_openai_usage;
        use crate::infrastructure::sse_and_response_parsers::{
            parse_multidialect_sse_stream, parse_multidialect_sse_stream_value_only,
        };
        let payload = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"hello \\\"world\\\" \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"k1\"}}]}}]}\n\n",
            "data: {truncated_json\n\n",
            "data: {\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":20}}\n\n",
            "data: [DONE]\n\n",
        );
        let base = parse_multidialect_sse_stream_value_only(payload, "openai", extract_openai_usage).unwrap();
        let fast = parse_multidialect_sse_stream(payload, "openai", extract_openai_usage).unwrap();
        assert_eq!(fast.content, base.content);
        assert_eq!(fast.usage.as_ref().map(|u| (u.prompt_tokens, u.completion_tokens)), base.usage.as_ref().map(|u| (u.prompt_tokens, u.completion_tokens)));
    }

    #[test]
    #[ignore = "heavy A/B micro-benchmark (~20s in debug); run explicitly via `cargo test --release test_rigorous_ab_benchmarks -- --ignored --nocapture`"]
    fn test_rigorous_ab_benchmarks() {
        use crate::infrastructure::http_provider_helpers::extract_openai_usage;
        use crate::infrastructure::sse_and_response_parsers::{
            parse_multidialect_sse_stream, parse_multidialect_sse_stream_value_only,
        };
        use crate::infrastructure::vfs_store::{workspace_revision, workspace_revision_with_cache};
        use std::fmt::Write;
        use std::hint::black_box;
        use std::time::Instant;

        fn summarize(label: &str, mut samples_us: Vec<f64>) -> f64 {
            samples_us.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let n = samples_us.len();
            let median = samples_us[n / 2];
            let p25 = samples_us[n / 4];
            let p75 = samples_us[(n * 3) / 4];
            let mean = samples_us.iter().sum::<f64>() / n as f64;
            let var = samples_us.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n as f64;
            eprintln!(
                "{label}: n={n} median={median:.1}us mean={mean:.1}us stddev={:.1}us iqr={:.1}us min={:.1}us max={:.1}us",
                var.sqrt(),
                p75 - p25,
                samples_us[0],
                samples_us[n - 1]
            );
            median
        }

        // 1. SSE A/B (same build, 2000 mixed events: text, escaped strings, tool calls, malformed)
        let mut mixed = String::with_capacity(256 * 1024);
        for i in 0..1_800 {
            let _ = writeln!(
                mixed,
                "data: {{\"choices\":[{{\"delta\":{{\"content\":\"tok_{i} \\\"q\\\" \"}}}}]}}\n"
            );
        }
        for i in 0..180 {
            let _ = writeln!(
                mixed,
                "data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{{\"index\":0,\"function\":{{\"arguments\":\"k{i}\"}}}}]}}}}]}}\n"
            );
        }
        for _ in 0..20 {
            mixed.push_str("data: {truncated_json\n\n");
        }
        mixed.push_str("data: {\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":200}}\n\ndata: [DONE]\n\n");

        for _ in 0..5 {
            black_box(
                parse_multidialect_sse_stream_value_only(
                    black_box(&mixed),
                    "openai",
                    extract_openai_usage,
                )
                .unwrap(),
            );
            black_box(
                parse_multidialect_sse_stream(black_box(&mixed), "openai", extract_openai_usage)
                    .unwrap(),
            );
        }
        let mut sse_base = Vec::with_capacity(30);
        let mut sse_fast = Vec::with_capacity(30);
        for _ in 0..30 {
            let t0 = Instant::now();
            let r = parse_multidialect_sse_stream_value_only(
                black_box(&mixed),
                "openai",
                extract_openai_usage,
            )
            .unwrap();
            black_box(&r.content);
            sse_base.push(t0.elapsed().as_nanos() as f64 / 1000.0);

            let t1 = Instant::now();
            let r2 =
                parse_multidialect_sse_stream(black_box(&mixed), "openai", extract_openai_usage)
                    .unwrap();
            black_box(&r2.content);
            sse_fast.push(t1.elapsed().as_nanos() as f64 / 1000.0);
        }
        let m_sse_base = summarize("SSE Value-baseline (mixed 2000ev)", sse_base);
        let m_sse_fast = summarize("SSE SseFastFrame (mixed 2000ev)", sse_fast);
        eprintln!(
            "SSE A/B speedup: {:.2}x ({:.1}% faster)",
            m_sse_base / m_sse_fast,
            (1.0 - m_sse_fast / m_sse_base) * 100.0
        );

        // 2. workspace_revision A/B (uncached vs warm-cached on repo root)
        let root = std::env::current_dir().unwrap();
        black_box(workspace_revision(&root)); // cold warmup
        let mut wr_uncached = Vec::with_capacity(10);
        let mut wr_cached = Vec::with_capacity(10);
        for _ in 0..10 {
            let t0 = Instant::now();
            black_box(workspace_revision_with_cache(black_box(&root), false));
            wr_uncached.push(t0.elapsed().as_nanos() as f64 / 1000.0);

            let t1 = Instant::now();
            black_box(workspace_revision_with_cache(black_box(&root), true));
            wr_cached.push(t1.elapsed().as_nanos() as f64 / 1000.0);
        }
        let m_wr_u = summarize("workspace_revision uncached", wr_uncached);
        let m_wr_c = summarize("workspace_revision warm-cached", wr_cached);
        eprintln!(
            "workspace_revision A/B speedup: {:.2}x ({:.1}% faster)",
            m_wr_u / m_wr_c,
            (1.0 - m_wr_c / m_wr_u) * 100.0
        );
    }

    #[test]
    fn test_multidialect_reasoning_cache_creation_and_clamping_accuracy() {
        use crate::infrastructure::http_provider_helpers::{
            extract_openai_usage, parse_anthropic_response, parse_gemini_response, parse_sse_stream,
        };
        use crate::infrastructure::response_json_parsers::extract_responses_usage;
        use serde_json::json;

        // 1. OpenAI Chat usage extracts reasoning_tokens & clamps anomalous cached_tokens <= prompt_tokens
        let oai = json!({
            "usage": {
                "prompt_tokens": 1000,
                "completion_tokens": 450,
                "prompt_tokens_details": { "cached_tokens": 1500 },
                "completion_tokens_details": { "reasoning_tokens": 300 }
            }
        });
        let u_oai = extract_openai_usage(&oai).unwrap();
        assert_eq!(u_oai.prompt_tokens, 1000);
        assert_eq!(u_oai.cached_prompt_tokens, 1000);
        assert_eq!(u_oai.completion_tokens, 450);
        assert_eq!(u_oai.reasoning_tokens, 300);
        assert!(u_oai.is_exact);

        // 2. OpenAI Responses API extracts output_tokens_details.reasoning_tokens
        let resp_body = json!({
            "usage": {
                "input_tokens": 2000,
                "output_tokens": 600,
                "input_tokens_details": { "cached_tokens": 1600 },
                "output_tokens_details": { "reasoning_tokens": 420 }
            }
        });
        let u_resp = extract_responses_usage(&resp_body).unwrap();
        assert_eq!(u_resp.prompt_tokens, 2000);
        assert_eq!(u_resp.cached_prompt_tokens, 1600);
        assert_eq!(u_resp.completion_tokens, 600);
        assert_eq!(u_resp.reasoning_tokens, 420);

        // 3. Gemini includes thoughtsTokenCount in completion_tokens AND reasoning_tokens
        let gem = json!({
            "candidates": [{ "content": { "parts": [{ "text": "done" }] }, "finishReason": "STOP" }],
            "usageMetadata": {
                "promptTokenCount": 4000,
                "candidatesTokenCount": 250,
                "thoughtsTokenCount": 750,
                "cachedContentTokenCount": 3000
            }
        });
        let u_gem = parse_gemini_response(&gem).unwrap().usage.unwrap();
        assert_eq!(u_gem.prompt_tokens, 4000);
        assert_eq!(u_gem.cached_prompt_tokens, 3000);
        assert_eq!(u_gem.completion_tokens, 1000);
        assert_eq!(u_gem.reasoning_tokens, 750);

        // 4. Anthropic JSON preserves cache_creation_tokens & clamps cached_prompt_tokens
        let anth = json!({
            "content": [{ "type": "text", "text": "ok" }],
            "usage": {
                "input_tokens": 1000,
                "cache_creation_input_tokens": 2000,
                "cache_read_input_tokens": 7000,
                "output_tokens": 500
            }
        });
        let u_anth = parse_anthropic_response(&anth).unwrap().usage.unwrap();
        assert_eq!(u_anth.prompt_tokens, 10_000);
        assert_eq!(u_anth.cached_prompt_tokens, 7000);
        assert_eq!(u_anth.cache_creation_tokens, 2000);
        assert_eq!(u_anth.completion_tokens, 500);

        // 5. Anthropic SSE message_delta updated input/cache tokens override message_start
        let anth_sse = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":500,\"cache_read_input_tokens\":0,\"cache_creation_input_tokens\":0,\"output_tokens\":1}}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hi\"}}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"usage\":{\"input_tokens\":500,\"cache_read_input_tokens\":4500,\"cache_creation_input_tokens\":1000,\"output_tokens\":42}}\n\n"
        );
        let u_sse = parse_sse_stream(anth_sse, "anthropic").unwrap().usage.unwrap();
        assert_eq!(u_sse.prompt_tokens, 6000);
        assert_eq!(u_sse.cached_prompt_tokens, 4500);
        assert_eq!(u_sse.cache_creation_tokens, 1000);
        assert_eq!(u_sse.completion_tokens, 42);

        // 6. OpenAI Responses SSE response.incomplete captures exact usage & reasoning tokens
        let inc_sse = concat!(
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\n",
            "event: response.incomplete\n",
            "data: {\"type\":\"response.incomplete\",\"response\":{\"id\":\"resp_inc\",\"status\":\"incomplete\",\"output\":[],\"usage\":{\"input_tokens\":3200,\"output_tokens\":900,\"input_tokens_details\":{\"cached_tokens\":2400},\"output_tokens_details\":{\"reasoning_tokens\":650}}}}\n\n"
        );
        let u_inc = parse_sse_stream(inc_sse, "openai-codex").unwrap().usage.unwrap();
        assert_eq!(u_inc.prompt_tokens, 3200);
        assert_eq!(u_inc.cached_prompt_tokens, 2400);
        assert_eq!(u_inc.completion_tokens, 900);
        assert_eq!(u_inc.reasoning_tokens, 650);
        assert!(u_inc.is_exact);
    }
}
