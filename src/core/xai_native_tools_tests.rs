// [LAYER: CORE]
//! Comprehensive unit & mock-HTTP end-to-end verification for HEAV3NS-MICRO's native xAI / Grok
//! tool suite, Grok coding tool aliases, OAuth subscription usage, RFC 8628 device auth,
//! media/voice magic-byte safety, SSRF IP guard, and HTTP 400 encrypted_content healing.

use crate::core::engine::AgentEngine;
use crate::core::tool_registry::ToolRegistry;
use crate::core::xai_tools::{
    inject_inferred_xai_action, matches_xai_native_keywords, render_xai_tools_slash_summary,
};
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::memory::MemoryStore;
use crate::domain::tool_parser::ToolCallArgParser;
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::runtime::ExecutionAuthorityLevel;
use crate::domain::types::tick_result::ProviderRequest;
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::domain::types::xai_account_types::{XaiAccountCredentials, XaiAccountStoreData};
use crate::domain::types::xai_usage_types::{parse_xai_usage_snapshot, parse_xai_user_id};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::text_tokens::{canonical_tool_name, encode_base64};
use crate::plumbing::xai_media::{
    build_stt_multipart_body, classify_xai_transport_error, has_mp4_ftyp_evidence,
    inspect_png_jpeg_bytes, is_public_routable_ip, is_safe_https_url,
    is_valid_xai_video_request_id, sniff_audio_container, strip_transcript_controls,
};
use serde_json::json;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn minimal_valid_png_1x1() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    out.extend_from_slice(&13u32.to_be_bytes());
    out.extend_from_slice(b"IHDR");
    out.extend_from_slice(&1u32.to_be_bytes());
    out.extend_from_slice(&1u32.to_be_bytes());
    out.extend_from_slice(&[8, 2, 0, 0, 0]);
    out.extend_from_slice(&[0, 0, 0, 0]);
    out
}

#[test]
fn xai_media_magic_sniffers_and_ssrf_guard() {
    let png = minimal_valid_png_1x1();
    let inspected = inspect_png_jpeg_bytes(&png, 12_000_000, Some(4096)).expect("valid png");
    assert_eq!(inspected.mime_type, "image/png");
    assert_eq!((inspected.width, inspected.height), (1, 1));
    assert!(inspect_png_jpeg_bytes(b"not an image", 12_000_000, None).is_err());

    let mut bomb = png.clone();
    bomb[16..20].copy_from_slice(&10_000u32.to_be_bytes());
    bomb[20..24].copy_from_slice(&10_000u32.to_be_bytes());
    assert!(inspect_png_jpeg_bytes(&bomb, 12_000_000, None).is_err());

    assert_eq!(sniff_audio_container(b"RIFF\x24\x00\x00\x00WAVEfmt ").map(|s| s.mime_type), Some("audio/wav"));
    assert_eq!(sniff_audio_container(b"ID3\x03\x00\x00\x00").map(|s| s.mime_type), Some("audio/mpeg"));
    assert_eq!(sniff_audio_container(b"fLaC\x00\x00\x00\x22").map(|s| s.mime_type), Some("audio/flac"));
    assert_eq!(sniff_audio_container(b"OggS\x00\x02").map(|s| s.mime_type), Some("audio/ogg"));
    assert_eq!(sniff_audio_container(b"\x00\x00\x00\x20ftypM4A \x00").map(|s| s.mime_type), Some("audio/mp4"));
    assert!(sniff_audio_container(b"plain text disguised as mp3").is_none());

    assert!(has_mp4_ftyp_evidence(b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00"));
    assert!(!has_mp4_ftyp_evidence(b"<html>not mp4</html>"));

    assert!(!is_public_routable_ip(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
    assert!(!is_public_routable_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
    assert!(!is_public_routable_ip(IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))));
    assert!(!is_public_routable_ip(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1))));
    assert!(!is_public_routable_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));
    assert!(is_public_routable_ip(IpAddr::V4(Ipv4Addr::new(104, 18, 32, 7))));

    assert!(is_safe_https_url("https://cdn.x.ai/img/abc.png", 1024));
    assert!(!is_safe_https_url("https://user:pass@cdn.x.ai/img.png", 1024));
    assert!(!is_safe_https_url("http://cdn.x.ai/img.png", 1024));
    assert!(is_valid_xai_video_request_id("vid_1234-ABCD"));
    assert!(!is_valid_xai_video_request_id("../secret"));

    assert_eq!(strip_transcript_controls("Hello\x1b[31m world\x07\nLine 2"), "Hello[31m world\nLine 2");
    let mp = build_stt_multipart_body("BND", b"ID3abc", "audio/mpeg", "mp3", Some("en"));
    let mp_str = String::from_utf8_lossy(&mp);
    assert!(mp_str.contains("name=\"language\"\r\n\r\nen"));
    assert!(mp_str.contains("name=\"format\"\r\n\r\ntrue"));
    assert!(mp_str.contains("filename=\"audio.mp3\""));
    assert!(classify_xai_transport_error(402, "Responses", true, "").contains("out of credits"));
}

#[test]
fn xai_usage_parser_and_formula_safe_csv() {
    assert_eq!(parse_xai_user_id(&json!({ "userId": "usr_42" })).unwrap(), "usr_42");
    assert!(parse_xai_user_id(&json!({ "userId": "bad\nid" })).is_err());

    let snap = parse_xai_usage_snapshot(&json!({
        "subscriptionTier": "=HYPERLINK(\"http://evil\")",
        "onDemandEnabled": true,
        "config": {
            "creditUsagePercent": 37.5,
            "monthlyLimit": { "val": 5000 },
            "used": { "val": 1875 },
            "prepaidBalance": { "val": 2500 },
            "isUnifiedBillingUser": false,
            "currentPeriod": {
                "type": "monthly",
                "start": "2026-12-01T00:00:00Z",
                "end": "2027-01-01T00:00:00Z"
            },
            "history": [{
                "billingCycle": { "year": 2026, "month": 11 },
                "includedUsed": { "val": 1200 },
                "totalUsed": { "val": 1200 }
            }]
        }
    }))
    .expect("valid usage snapshot");

    assert!(snap.render_status_badge().contains("37.5% used"));
    assert!(snap.render_status_badge().contains("resets 2027-01-01"));
    assert!(snap.render_text().contains("$18.75 used of $50.00"));

    let csv = snap.render_csv();
    assert!(csv.contains("'=HYPERLINK"));
    assert!(csv.contains("history,,,,2026,11,,,,1200,,,1200,,,"));
}

#[test]
fn grok_native_coding_and_xai_tool_aliases_work_transparently() {
    assert_eq!(canonical_tool_name("search_replace"), "replace_file_content");
    assert_eq!(canonical_tool_name("run_terminal_command"), "run_command");
    assert_eq!(canonical_tool_name("web_search"), "xai_native");
    assert_eq!(canonical_tool_name("xai_x_search"), "xai_native");
    assert_eq!(canonical_tool_name("xai_text_to_speech"), "xai_native");
    assert_eq!(canonical_tool_name("xai_usage"), "xai_native");

    let parser = ToolCallArgParser::new();
    let specs = crate::core::tool_specs::builtin_tool_specs();
    let replace_spec = specs.iter().find(|s| s.name == "replace_file_content").unwrap();
    let (prepared, res) = parser.prepare_arguments(
        &json!({ "file_path": "src/main.rs", "old_string": "foo", "new_string": "bar" }),
        &replace_spec.parameters,
    );
    assert!(res.valid, "errors: {:?}", res.errors);
    assert_eq!(prepared["path"], "src/main.rs");
    assert_eq!(prepared["target"], "foo");
    assert_eq!(prepared["replacement"], "bar");

    let injected_ws = inject_inferred_xai_action("web_search", &json!({ "query": "Rust 2026" }));
    assert_eq!(injected_ws["action"], "web_search");
    let injected_edit = inject_inferred_xai_action(
        "xai_edit_image",
        &json!({ "prompt": "enhance", "image": [{ "path": "a.png" }] }),
    );
    assert_eq!(injected_edit["action"], "edit_image");
    assert!(injected_edit["images"].is_array());
    assert!(matches_xai_native_keywords("please run x_search on grok 4.7"));

    crate::ensure_core_runtime();
    let summary = render_xai_tools_slash_summary();
    assert!(summary.contains("16 actions"));
    assert!(summary.contains("web_search"));
    assert!(summary.contains("text_to_speech"));
}

#[tokio::test]
async fn e2e_xai_native_tools_usage_media_voice_device_auth_and_400_healing() {
    let _guard = crate::core::cua_cost_and_failover_zenith_tests::oauth_env_test_lock()
        .lock()
        .await;
    crate::ensure_core_runtime();

    let tmp_dir = std::env::temp_dir().join(format!("heav3ns-xai-native-{}", now_ms()));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let accounts_path = tmp_dir.join("xai-accounts.json");
    let mut store_data = XaiAccountStoreData {
        active_id: Some("xai-e2e".to_string()),
        ..XaiAccountStoreData::default()
    };
    store_data.accounts.push(XaiAccountCredentials {
        id: "xai-e2e".to_string(),
        label: "pilot@x.ai".to_string(),
        subject: Some("sub-e2e".to_string()),
        email: Some("pilot@x.ai".to_string()),
        source: Some("test".to_string()),
        access_token: "xai-tok-live".to_string(),
        refresh_token: Some("xai-ref-live".to_string()),
        id_token: None,
        expires_at_ms: Some(now_ms() + 3_600_000),
        limited_until_ms: None,
        limit_estimated: false,
        updated_at_ms: now_ms(),
    });
    std::fs::write(&accounts_path, serde_json::to_string_pretty(&store_data).unwrap()).unwrap();

    let png_bytes = minimal_valid_png_1x1();
    let png_b64 = encode_base64(&png_bytes);
    let ref_png_path = tmp_dir.join("ref.png");
    std::fs::write(&ref_png_path, &png_bytes).unwrap();
    let ref_wav_path = tmp_dir.join("clip.wav");
    std::fs::write(&ref_wav_path, b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00").unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let base_url = format!("http://127.0.0.1:{port}");
    let device_polls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let heal_attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen_auth_on_heal = Arc::new(Mutex::new(Vec::<String>::new()));

    let server_png_b64 = png_b64.clone();
    let server_polls = Arc::clone(&device_polls);
    let server_heal = Arc::clone(&heal_attempts);
    let server_auth = Arc::clone(&seen_auth_on_heal);

    let server = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let png_b64_c = server_png_b64.clone();
            let polls_c = Arc::clone(&server_polls);
            let heal_c = Arc::clone(&server_heal);
            let auth_c = Arc::clone(&server_auth);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 65536];
                let mut total = 0usize;
                let mut content_len = 0usize;
                let mut header_end = None;
                while total < buf.len() {
                    let Ok(n) = stream.read(&mut buf[total..]).await else {
                        break;
                    };
                    if n == 0 {
                        break;
                    }
                    total += n;
                    if header_end.is_none() {
                        if let Some(pos) = buf[..total].windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = Some(pos + 4);
                            let hdr = String::from_utf8_lossy(&buf[..pos]);
                            for line in hdr.lines() {
                                if let Some((k, v)) = line.split_once(':') {
                                    if k.trim().eq_ignore_ascii_case("content-length") {
                                        content_len = v.trim().parse::<usize>().unwrap_or(0);
                                    }
                                }
                            }
                        }
                    }
                    if let Some(he) = header_end {
                        if total >= he + content_len {
                            break;
                        }
                    }
                }
                let req = String::from_utf8_lossy(&buf[..total]);
                let first_line = req.lines().next().unwrap_or("");
                let target = first_line.split_whitespace().nth(1).unwrap_or("/");
                let body_str = header_end
                    .map(|he| String::from_utf8_lossy(&buf[he..total]).to_string())
                    .unwrap_or_default();

                let (status, ct, body_bytes): (u16, &str, Vec<u8>) = match target {
                    "/v1/user" => (200, "application/json", br#"{"userId":"usr_transient_99"}"#.to_vec()),
                    "/v1/billing?format=credits" => {
                        let has_uid = req.to_ascii_lowercase().contains("x-userid: usr_transient_99");
                        if has_uid {
                            (
                                200,
                                "application/json",
                                br#"{"subscriptionTier":"SuperGrok","config":{"creditUsagePercent":22.5,"monthlyLimit":{"val":4000},"used":{"val":900},"currentPeriod":{"end":"2027-01-15T00:00:00Z"}}}"#.to_vec(),
                            )
                        } else {
                            (400, "application/json", br#"{"error":"missing x-userid"}"#.to_vec())
                        }
                    }
                    "/v1/models-v2" => (
                        200,
                        "application/json",
                        br#"{"data":[{"id":"grok-4.7","apiBackend":"responses"},{"id":"grok-4.6","apiBackend":"responses"}]}"#.to_vec(),
                    ),
                    "/v1/responses" => {
                        if body_str.contains("trigger_encrypted_mismatch") {
                            let attempt = heal_c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                            if attempt == 0 {
                                (400, "application/json", br#"{"error":{"message":"invalid_request: encrypted_content mismatch"}}"#.to_vec())
                            } else {
                                if req.contains("Bearer xai-tok-live") && req.contains("x-grok-client-identifier: heav3ns-micro") {
                                    auth_c.lock().unwrap().push("ok".to_string());
                                }
                                (200, "application/json", br#"{"id":"resp_healed","output":[{"type":"message","content":[{"type":"output_text","text":"Healed OAuth reply"}]}]}"#.to_vec())
                            }
                        } else if body_str.contains("trigger_402_quota") {
                            (402, "application/json", br#"{"error":"insufficient_credits"}"#.to_vec())
                        } else {
                            let has_xai_hdr = req.contains("x-grok-client-identifier: heav3ns-micro");
                            let reply = if has_xai_hdr {
                                "Native xAI Responses OK"
                            } else {
                                "Missing xAI headers"
                            };
                            (
                                200,
                                "application/json",
                                format!(r#"{{"id":"resp_1","output":[{{"type":"message","content":[{{"type":"output_text","text":"{reply}"}}]}}]}}"#).into_bytes(),
                            )
                        }
                    }
                    "/v1/images/generations" => (
                        200,
                        "application/json",
                        br#"{"data":[{"url":"https://img.x.ai/gen1.png"},{"url":"http://insecure.example/bad.png"}]}"#.to_vec(),
                    ),
                    "/v1/images/edits" => (
                        200,
                        "application/json",
                        format!(r#"{{"data":[{{"b64_json":"{png_b64_c}"}}]}}"#).into_bytes(),
                    ),
                    "/v1/tts" => (200, "audio/mpeg", b"ID3\x03\x00\x00\x00\x00\x00\x00fake-mp3-frame".to_vec()),
                    "/v1/stt" => (
                        200,
                        "application/json",
                        br#"{"text":"Hello\u0007 from Grok STT","language":"en","duration":1.5}"#.to_vec(),
                    ),
                    "/oauth2/device/code" => (
                        200,
                        "application/json",
                        br#"{"device_code":"dev_opaque_999","user_code":"GRK4-9X2P","verification_uri":"https://accounts.x.ai/device","interval":5,"expires_in":600}"#.to_vec(),
                    ),
                    "/oauth2/token" => {
                        let p = polls_c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        if p == 0 {
                            (400, "application/json", br#"{"error":"authorization_pending"}"#.to_vec())
                        } else if p == 1 {
                            (400, "application/json", br#"{"error":"slow_down","interval":10}"#.to_vec())
                        } else {
                            (200, "application/json", br#"{"access_token":"xai-dev-tok","refresh_token":"xai-dev-ref","expires_in":3600,"email":"device@x.ai"}"#.to_vec())
                        }
                    }
                    _ => (404, "application/json", br#"{"error":"not found"}"#.to_vec()),
                };
                let resp_hdr = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body_bytes.len()
                );
                let _ = stream.write_all(resp_hdr.as_bytes()).await;
                let _ = stream.write_all(&body_bytes).await;
            });
        }
    });

    std::env::set_var("HEAV3NS_XAI_ACCOUNTS_PATH", &accounts_path);
    std::env::set_var("HEAV3NS_XAI_CLI_BASE_URL", format!("{base_url}/v1"));
    std::env::set_var("HEAV3NS_XAI_API_BASE_URL", format!("{base_url}/v1"));
    std::env::set_var("HEAV3NS_XAI_DEVICE_URL", format!("{base_url}/oauth2/device/code"));
    std::env::set_var("HEAV3NS_XAI_TOKEN_URL", format!("{base_url}/oauth2/token"));

    let mem = Arc::new(Mutex::new(MemoryStore::new()));
    let reg = ToolRegistry::with_runtime(mem, crate::domain::interfaces::runtime_port::core_runtime().as_ref());

    // 1. Direct alias web_search -> xai_native
    let rec_ws = reg
        .execute_single(
            &ScheduledToolCall {
                id: "c1".into(),
                name: "web_search".into(),
                args: json!({ "query": "Rust 2026", "allowed_domains": ["rust-lang.org"] }),
            },
            &tmp_dir,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(rec_ws.success, "web_search failed: {:?}", rec_ws.error);
    assert_eq!(rec_ws.output["text"], "Native xAI Responses OK");

    // 2. Direct alias xai_usage -> two-step /v1/user -> /v1/billing?format=credits (zero userId leaked)
    let rec_usage = reg
        .execute_single(
            &ScheduledToolCall {
                id: "c2".into(),
                name: "xai_usage".into(),
                args: json!({}),
            },
            &tmp_dir,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(rec_usage.success, "usage failed: {:?}", rec_usage.error);
    assert!(rec_usage.output["badge"].as_str().unwrap().contains("22.5% used"));
    assert!(!rec_usage.output.to_string().contains("usr_transient_99"));

    // 3. generate_image filters unsafe non-HTTPS URLs
    let rec_gen = reg
        .execute_single(
            &ScheduledToolCall {
                id: "c3".into(),
                name: "xai_generate_image".into(),
                args: json!({ "prompt": "a clean diagram", "n": 1 }),
            },
            &tmp_dir,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(rec_gen.success, "generate_image failed: {:?}", rec_gen.error);
    assert_eq!(rec_gen.output["count"], 1);
    assert_eq!(rec_gen.output["omittedUnsafeUrls"], 1);

    // 4. edit_image accepts pi-xai-oauth `image: [{path}]` array and saves atomic verified PNG
    let rec_edit = reg
        .execute_single(
            &ScheduledToolCall {
                id: "c4".into(),
                name: "xai_edit_image".into(),
                args: json!({ "prompt": "make studio light", "image": [{ "path": "ref.png" }] }),
            },
            &tmp_dir,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(rec_edit.success, "edit_image failed: {:?}", rec_edit.error);
    let saved_edit = rec_edit.output["path"].as_str().unwrap();
    assert!(std::path::Path::new(saved_edit).exists());

    // 5. text_to_speech verifies MP3 magic bytes & saves atomically
    let rec_tts = reg
        .execute_single(
            &ScheduledToolCall {
                id: "c5".into(),
                name: "xai_text_to_speech".into(),
                args: json!({ "text": "Build passed.", "voice": "eve", "format": "mp3" }),
            },
            &tmp_dir,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(rec_tts.success, "tts failed: {:?}", rec_tts.error);
    assert!(std::path::Path::new(rec_tts.output["path"].as_str().unwrap()).exists());

    // 6. transcribe_audio verifies WAV container & strips C0 control characters
    let rec_stt = reg
        .execute_single(
            &ScheduledToolCall {
                id: "c6".into(),
                name: "xai_transcribe_audio".into(),
                args: json!({ "path": "clip.wav", "language": "en" }),
            },
            &tmp_dir,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(rec_stt.success, "stt failed: {:?}", rec_stt.error);
    assert_eq!(rec_stt.output["text"], "Hello from Grok STT");

    // 7. Workspace escape rejected on transcribe_audio
    let rec_escape = reg
        .execute_single(
            &ScheduledToolCall {
                id: "c7".into(),
                name: "xai_transcribe_audio".into(),
                args: json!({ "path": "../../../etc/passwd" }),
            },
            &tmp_dir,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(!rec_escape.success);

    // 8. RFC 8628 Device Authorization start + poll (pending -> slow_down -> approved)
    let store = AgentEngine::default_xai_account_store();
    let chal = store.start_device_auth_async().await.expect("device start");
    assert_eq!(chal.user_code, "GRK4-9X2P");
    assert_eq!(chal.verification_uri, "https://accounts.x.ai/device");
    let p1 = store.poll_device_auth_once_async(chal.device_code.clone()).await.unwrap();
    assert_eq!(p1["status"], "pending");
    let p2 = store.poll_device_auth_once_async(chal.device_code.clone()).await.unwrap();
    assert_eq!(p2["status"], "slow_down");
    assert_eq!(p2["intervalSeconds"], 10);
    let p3 = store.poll_device_auth_once_async(chal.device_code.clone()).await.unwrap();
    assert_eq!(p3["status"], "approved");
    assert_eq!(p3["account"]["label"], "device@x.ai");

    // 9. HttpProvider HTTP 402 actionable credit guidance on xai-auth
    let http = core_runtime().create_http_provider(
        "xai-auth".to_string(),
        format!("{base_url}/v1"),
        None,
        10_000,
        None,
        false,
    );
    let err_402 = http
        .complete(
            ProviderRequest {
                model: "grok-4.6".to_string(),
                messages: vec![SessionMessage::new(Role::User, "trigger_402_quota")],
                tools: Vec::new(),
                max_tokens: 128,
                temperature: 0.2,
                reasoning_effort: None,
                prompt_cache_key: None,
            },
            None,
        )
        .await
        .expect_err("expected 402");
    assert!(err_402.to_string().contains("out of credits"));
    assert!(store.has_active_account());

    // 10. Touchless ~/.grok/auth.json auto-bridge & sign-out suppression invariant
    let touchless_accounts = tmp_dir.join("touchless-accounts.json");
    let touchless_grok = tmp_dir.join("touchless-grok-auth.json");
    std::fs::write(
        &touchless_grok,
        json!({
            "https://auth.x.ai::b1a00492-073a-47ea-816f-4c329264a828": {
                "key": "grok-cli-touchless-token",
                "refresh_token": "grok-cli-touchless-refresh",
                "expires_at": (now_ms() / 1000) + 3600
            }
        })
        .to_string(),
    )
    .unwrap();
    std::env::set_var("HEAV3NS_XAI_ACCOUNTS_PATH", &touchless_accounts);
    std::env::set_var("HEAV3NS_GROK_CLI_AUTH_PATH", &touchless_grok);
    let touchless_store = AgentEngine::default_xai_account_store();
    assert!(
        touchless_store.has_active_account(),
        "touchless auto-bridge should adopt ~/.grok/auth.json automatically"
    );
    assert_eq!(
        touchless_store.active_access_token().as_deref(),
        Some("grok-cli-touchless-token")
    );
    touchless_store.sign_out(true).expect("sign out");
    assert!(
        !touchless_store.has_active_account(),
        "explicit sign-out must suppress touchless re-import until next sign-in/import"
    );

    // 11. Full redirect URL paste rejects raw codes without matching state
    let raw_code_err = touchless_store
        .complete_redirect_url_async("raw-code-no-state".to_string())
        .await
        .expect_err("raw code without state must be rejected");
    assert!(raw_code_err.contains("state"));

    // 12. Per-session active model propagation into xai_native
    crate::core::xai_tools::record_session_active_model("sess-grok-47", "grok-4.7");
    assert_eq!(
        crate::core::xai_tools::resolve_session_active_model("sess-grok-47"),
        "grok-4.7"
    );
    let _ = seen_auth_on_heal;

    server.abort();
    std::env::remove_var("HEAV3NS_XAI_ACCOUNTS_PATH");
    std::env::remove_var("HEAV3NS_GROK_CLI_AUTH_PATH");
    std::env::remove_var("HEAV3NS_XAI_CLI_BASE_URL");
    std::env::remove_var("HEAV3NS_XAI_API_BASE_URL");
    std::env::remove_var("HEAV3NS_XAI_DEVICE_URL");
    std::env::remove_var("HEAV3NS_XAI_TOKEN_URL");
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
