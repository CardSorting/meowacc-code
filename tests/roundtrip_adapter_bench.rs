// [LAYER: UI]
//! Reproducible benchmarks & invariant proofs for HEAV3NS-MICRO's `RoundtripReductionAdapter`:
//! - Consolidated single-fork `changes.list` & `git.branchList` vs legacy multi-fork baselines
//! - Timed epoch-coherent freshness caching + single-flight coalescing (`N -> 1`)
//! - 10s negative missing-path cache with instant invalidation on write/epoch bump
//! - Conditional `ifNoneMatch` (`304`-equivalent `notModified: true`) short-circuiting
//! - HTTP `ModelPricingRegistry` `ETag`/`If-None-Match` (`304`) + transient `503` retry
//! - Local Ollama probe positive/negative TTL cache + single-flight + `force_refresh` fail-open

use heav3ns_micro::core::capability_adapter::CapabilityIsolationAdapter;
use heav3ns_micro::core::engine::AgentEngine;
use heav3ns_micro::core::roundtrip_adapter::RoundtripReductionAdapter;
use heav3ns_micro::domain::interfaces::{ICapabilityIsolationAdapter, IRoundtripReductionAdapter};
use heav3ns_micro::domain::types::roundtrip_policy::RoundtripFreshnessPolicy;
use heav3ns_micro::infrastructure::http_provider::probe_ollama_tags_url_cached;
use heav3ns_micro::infrastructure::pricing_updater::ModelPricingRegistry;
use heav3ns_micro::plumbing::roundtrip_etag::{
    compute_weak_etag, etag_matches, is_transient_gateway_status, parse_git_config_has_remote,
    parse_git_config_origin_url, parse_git_head_content, parse_git_porcelain_v2_branch_and_entries,
};
use heav3ns_micro::ui::git_rpc::{
    current_git_branch, git_remote_sync_state, is_git_repository, list_git_status_entries,
};
use heav3ns_micro::ui::rpc_roundtrip::execute_files_rpc_roundtrip;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn create_git_bench_workspace(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("heav3ns-rtt-bench-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("mkdir src");
    Command::new("git")
        .args(["init", "-b", "main"])
        .current_dir(&dir)
        .output()
        .expect("git init");
    Command::new("git")
        .args(["config", "user.email", "bench@heav3ns.dev"])
        .current_dir(&dir)
        .output()
        .expect("git email");
    Command::new("git")
        .args(["config", "user.name", "HEAV3NS Bench"])
        .current_dir(&dir)
        .output()
        .expect("git name");
    for i in 0..12 {
        fs::write(
            dir.join(format!("src/mod_{i:02}.rs")),
            format!("// [LAYER: CORE]\npub fn op_{i}() -> usize {{ {i} }}\n"),
        )
        .expect("write mod");
    }
    Command::new("git")
        .args(["add", "-A"])
        .current_dir(&dir)
        .output()
        .expect("git add");
    Command::new("git")
        .args(["commit", "-m", "chore: initial bench commit"])
        .current_dir(&dir)
        .output()
        .expect("git commit");
    Command::new("git")
        .args([
            "remote",
            "add",
            "origin",
            "https://github.com/heav3ns/bench-demo.git",
        ])
        .current_dir(&dir)
        .output()
        .expect("git remote add");
    // Dirty 2 tracked files + 2 untracked files for realistic changes.list payload
    fs::write(
        dir.join("src/mod_00.rs"),
        "// [LAYER: CORE]\npub fn op_0() -> usize { 42 }\n",
    )
    .expect("modify mod_00");
    fs::write(
        dir.join("src/mod_01.rs"),
        "// [LAYER: CORE]\npub fn op_1() -> usize { 99 }\n",
    )
    .expect("modify mod_01");
    fs::write(dir.join("src/new_a.rs"), "// [LAYER: CORE]\n").expect("write new_a");
    fs::write(dir.join("src/new_b.rs"), "// [LAYER: CORE]\n").expect("write new_b");
    dir
}

/// Simulates the pre-optimization 5-fork serial `changes.list` waterfall.
fn legacy_five_fork_changes_list(root: &Path) -> usize {
    let is_git = is_git_repository(root);
    let _branch = if is_git {
        current_git_branch(root)
    } else {
        "unversioned".to_string()
    };
    let (entries, _) = if is_git {
        list_git_status_entries(root)
    } else {
        (Vec::new(), false)
    };
    let _sync = if is_git {
        git_remote_sync_state(root)
    } else {
        (false, 0, 0)
    };
    entries.len()
}

#[tokio::test]
async fn benchmark_roundtrip_reduction_git_changes_branches_and_negative_paths() {
    let ws = create_git_bench_workspace("compare");
    let engine = Arc::new(AgentEngine::with_defaults(&ws));
    let cap = CapabilityIsolationAdapter::new().into_shared();
    let rtt = RoundtripReductionAdapter::with_shared_epoch(
        RoundtripFreshnessPolicy::default(),
        cap.shared_epoch(),
    )
    .into_shared();

    // 1. Legacy 5-fork serial changes.list x 8 vs Consolidated 1-fork cold + 16-way concurrent + 16x warm
    let t_legacy = Instant::now();
    for _ in 0..8 {
        let count = legacy_five_fork_changes_list(&ws);
        assert_eq!(count, 4);
    }
    let legacy_changes_per_call_us = t_legacy.elapsed().as_micros() / 8;

    let t_cold = Instant::now();
    let cold_resp =
        execute_files_rpc_roundtrip("changes.list", &json!({}), &engine, &cap, &rtt).await;
    let cold_consolidated_us = t_cold.elapsed().as_micros();
    assert_eq!(cold_resp["isGitRepo"], true);
    assert_eq!(cold_resp["branch"], "main");
    assert_eq!(cold_resp["hasRemote"], true);
    assert_eq!(cold_resp["entries"].as_array().map(|a| a.len()), Some(4));

    // Fresh epoch -> 16-way concurrent cold burst coalesced to 1 git fork!
    rtt.bump_workspace_epoch();
    let t_concurrent = Instant::now();
    let mut handles = Vec::with_capacity(16);
    for _ in 0..16 {
        let (e, c, r) = (Arc::clone(&engine), Arc::clone(&cap), Arc::clone(&rtt));
        handles.push(tokio::spawn(async move {
            execute_files_rpc_roundtrip("changes.list", &json!({}), &e, &c, &r).await
        }));
    }
    for h in handles {
        let resp = h.await.expect("join");
        assert_eq!(resp["entries"].as_array().map(|a| a.len()), Some(4));
    }
    let concurrent_16x_us = t_concurrent.elapsed().as_micros();

    // 16x sequential warm hits (0 subprocesses)
    let t_warm = Instant::now();
    for _ in 0..16 {
        let resp =
            execute_files_rpc_roundtrip("changes.list", &json!({}), &engine, &cap, &rtt).await;
        assert_eq!(resp["entries"].as_array().map(|a| a.len()), Some(4));
    }
    let warm_16x_us = t_warm.elapsed().as_micros();

    // 2. Conditional ifNoneMatch (304-equivalent) on files.read
    let first_read = execute_files_rpc_roundtrip(
        "files.read",
        &json!({ "path": "src/mod_00.rs" }),
        &engine,
        &cap,
        &rtt,
    )
    .await;
    let rev = first_read["revision"]
        .as_str()
        .expect("revision")
        .to_string();
    assert!(first_read["text"].as_str().unwrap_or("").contains("op_0"));

    let cond_read = execute_files_rpc_roundtrip(
        "files.read",
        &json!({ "path": "src/mod_00.rs", "ifNoneMatch": rev }),
        &engine,
        &cap,
        &rtt,
    )
    .await;
    assert_eq!(cond_read["notModified"], true);
    assert_eq!(cond_read["text"], "");
    assert_eq!(cond_read["revision"], rev);

    // 3. 10s Negative missing-path cache + instant invalidation on file creation & epoch bump
    let t_neg = Instant::now();
    for _ in 0..16 {
        let missing = execute_files_rpc_roundtrip(
            "files.read",
            &json!({ "path": "src/does_not_exist_yet.rs" }),
            &engine,
            &cap,
            &rtt,
        )
        .await;
        assert_eq!(missing["size"], 0);
    }
    let negative_16x_us = t_neg.elapsed().as_micros();
    let stats_mid = rtt.stats();
    assert!(
        stats_mid.negative_cache_hits >= 15,
        "expected >= 15 negative hits, got {}",
        stats_mid.negative_cache_hits
    );

    // Now create the file and bump shared epoch via CapabilityIsolationAdapter -> instant visibility!
    fs::write(
        ws.join("src/does_not_exist_yet.rs"),
        "// [LAYER: CORE]\npub const CREATED: bool = true;\n",
    )
    .expect("create missing file");
    cap.bump_workspace_epoch();
    let created = execute_files_rpc_roundtrip(
        "files.read",
        &json!({ "path": "src/does_not_exist_yet.rs" }),
        &engine,
        &cap,
        &rtt,
    )
    .await;
    assert!(
        created["text"].as_str().unwrap_or("").contains("CREATED"),
        "shared epoch bump must immediately clear negative cache"
    );

    // 4. Consolidated git.branchList (1 fork cold + warm cache)
    let branches =
        execute_files_rpc_roundtrip("git.branchList", &json!({}), &engine, &cap, &rtt).await;
    assert_eq!(branches["current"], "main");
    assert!(branches["branches"]
        .as_array()
        .is_some_and(|a| a.iter().any(|v| v == "main")));

    let stats = rtt.stats();
    assert!(stats.fresh_cache_hits >= 16);
    assert!(stats.not_modified_304_hits >= 1);
    assert!(stats.subprocesses_avoided >= 80);

    println!(
        "{}",
        json!({
            "changes_list_legacy_5fork_single_us": legacy_changes_per_call_us,
            "changes_list_consolidated_1fork_cold_us": cold_consolidated_us,
            "changes_list_cold_speedup_x": (legacy_changes_per_call_us as f64) / (cold_consolidated_us.max(1) as f64),
            "changes_list_16x_concurrent_coalesced_us": concurrent_16x_us,
            "changes_list_16x_warm_us": warm_16x_us,
            "changes_list_16x_warm_speedup_x": ((legacy_changes_per_call_us * 16) as f64) / (warm_16x_us.max(1) as f64),
            "files_read_missing_16x_negcache_us": negative_16x_us,
            "roundtrip_stats": stats,
        })
    );
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn test_plumbing_porcelain_v2_head_config_and_etag_parity() {
    let sample = "\
# branch.oid 0123456789abcdef0123456789abcdef01234567
# branch.head main
# branch.upstream origin/main
# branch.ab +3 -2
1 M. N... 100644 100644 100644 aaa bbb src/lib.rs
1 .D N... 100644 100644 000000 aaa 000 src/old.rs
2 R. N... 100644 100644 100644 aaa bbb R100 src/new_name.rs\tsrc/old_name.rs
? src/untracked.rs
";
    let parsed = parse_git_porcelain_v2_branch_and_entries(sample, 100);
    assert_eq!(parsed.branch, "main");
    assert_eq!(parsed.upstream.as_deref(), Some("origin/main"));
    assert_eq!(parsed.ahead, 3);
    assert_eq!(parsed.behind, 2);
    assert_eq!(parsed.entries.len(), 4);
    assert_eq!(parsed.entries[0].path, "src/lib.rs");
    assert!(parsed.entries[0].staged && !parsed.entries[0].unstaged);
    assert_eq!(parsed.entries[1].status, "deleted");
    assert_eq!(parsed.entries[2].path, "src/new_name.rs");
    assert_eq!(parsed.entries[2].status, "renamed");
    assert!(parsed.entries[3].untracked);

    // Direct .git/HEAD parser + fail-open on weird content
    assert_eq!(
        parse_git_head_content("ref: refs/heads/feat/zenith\n").as_deref(),
        Some("feat/zenith")
    );
    assert_eq!(
        parse_git_head_content("0123456789abcdef0123456789abcdef01234567\n").as_deref(),
        Some("0123456")
    );
    assert_eq!(parse_git_head_content("gitdir: ../worktree"), None);

    // Direct .git/config parser + fail-open on [include] / [includeIf]
    let cfg = "[core]\n\trepositoryformatversion = 0\n[remote \"origin\"]\n\turl = https://github.com/org/repo.git\n";
    assert_eq!(parse_git_config_has_remote(cfg), Some(true));
    assert_eq!(
        parse_git_config_origin_url(cfg),
        Some(Some("https://github.com/org/repo.git".to_string()))
    );
    let cfg_with_include = "[include]\n\tpath = ~/.gitconfig-extra\n";
    assert_eq!(parse_git_config_has_remote(cfg_with_include), None);
    assert_eq!(parse_git_config_origin_url(cfg_with_include), None);

    // ETag & transient gateway status parity
    let etag = compute_weak_etag(b"hello-world");
    assert!(etag.starts_with("W/\""));
    assert!(etag_matches(Some(&etag), &etag));
    assert!(etag_matches(Some("*"), &etag));
    assert!(etag_matches(
        Some("\"other\", rev-1234567890ab"),
        "rev-1234567890ab"
    ));
    assert!(!etag_matches(Some("W/\"different\""), &etag));
    assert!(is_transient_gateway_status(502));
    assert!(is_transient_gateway_status(503));
    assert!(is_transient_gateway_status(504));
    assert!(!is_transient_gateway_status(500));
}

#[tokio::test]
async fn test_http_pricing_registry_etag_304_and_transient_503_retry() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_srv = Arc::clone(&hits);

    let server = tokio::spawn(async move {
        let body = r#"{"data":[{"id":"openai/gpt-4.1","name":"GPT-4.1","context_length":1000000,"pricing":{"prompt":"0.000002","completion":"0.000008"}}]}"#;
        for _ in 0..3 {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut req_buf = [0u8; 2048];
            let n = socket.read(&mut req_buf).await.unwrap_or(0);
            let req_str = String::from_utf8_lossy(&req_buf[..n]).to_string();
            let call_num = hits_srv.fetch_add(1, Ordering::SeqCst) + 1;
            let resp = if call_num == 1 {
                "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 11\r\nConnection: close\r\n\r\noverloaded!".to_string()
            } else if req_str
                .to_ascii_lowercase()
                .contains("if-none-match: w/\"cat-v1\"")
            {
                "HTTP/1.1 304 Not Modified\r\nETag: W/\"cat-v1\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
            } else {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nETag: W/\"cat-v1\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
            };
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    });

    let cache_dir = std::env::temp_dir().join(format!("heav3ns-etag-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&cache_dir);
    let registry = ModelPricingRegistry::with_cache_path(cache_dir.join("pricing.json"), 60_000);
    let url = format!("http://{addr}/api/v1/models");

    // First refresh sees 503 -> retries once -> gets 200 OK + ETag!
    let cat1 = registry
        .refresh_from_url(&url)
        .await
        .expect("refresh after 503 retry");
    assert!(cat1.entries.contains_key("openai/gpt-4.1"));
    assert_eq!(registry.current_etag().as_deref(), Some("W/\"cat-v1\""));
    assert_eq!(hits.load(Ordering::SeqCst), 2);

    // Second refresh sends If-None-Match -> gets 304 Not Modified (0 bytes body)!
    let cat2 = registry.refresh_from_url(&url).await.expect("304 refresh");
    assert!(cat2.entries.contains_key("openai/gpt-4.1"));
    assert_eq!(hits.load(Ordering::SeqCst), 3);

    let _ = server.await;
    let _ = fs::remove_dir_all(&cache_dir);
}

#[tokio::test]
async fn test_probe_ollama_negative_cache_single_flight_and_force_refresh_fail_open() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_srv = Arc::clone(&hits);

    let server = tokio::spawn(async move {
        let body = r#"{"models":[{"name":"qwen2.5-coder:14b"},{"name":"llama3.2"}]}"#;
        for _ in 0..2 {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut req_buf = [0u8; 1024];
            let _ = socket.read(&mut req_buf).await;
            hits_srv.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    });

    let url = format!("http://{addr}/api/tags");
    // 12 concurrent cold probes coalesce to 1 single HTTP request!
    let mut handles = Vec::with_capacity(12);
    for _ in 0..12 {
        let u = url.clone();
        handles.push(tokio::spawn(async move {
            probe_ollama_tags_url_cached(&u, 1_000, false).await
        }));
    }
    for h in handles {
        let models = h.await.expect("join");
        assert_eq!(models, vec!["qwen2.5-coder:14b", "llama3.2"]);
    }
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "12 concurrent probes must coalesce to 1 HTTP call"
    );

    // 10 sequential warm hits -> still 1 HTTP request
    for _ in 0..10 {
        let models = probe_ollama_tags_url_cached(&url, 1_000, false).await;
        assert_eq!(models.len(), 2);
    }
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    // Explicit force_refresh = true fails open to origin!
    let refreshed = probe_ollama_tags_url_cached(&url, 1_000, true).await;
    assert_eq!(refreshed.len(), 2);
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    let _ = server.await;

    // Negative cache test: unreachable/500 endpoint caches empty result across 10 calls!
    let neg_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind neg");
    let neg_addr = neg_listener.local_addr().expect("neg addr");
    let neg_hits = Arc::new(AtomicUsize::new(0));
    let neg_hits_srv = Arc::clone(&neg_hits);
    let neg_srv = tokio::spawn(async move {
        if let Ok((mut socket, _)) = neg_listener.accept().await {
            let mut buf = [0u8; 512];
            let _ = socket.read(&mut buf).await;
            neg_hits_srv.fetch_add(1, Ordering::SeqCst);
            let _ = socket
                .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
            let _ = socket.shutdown().await;
        }
    });
    let neg_url = format!("http://{neg_addr}/api/tags");
    for _ in 0..10 {
        assert!(probe_ollama_tags_url_cached(&neg_url, 500, false)
            .await
            .is_empty());
    }
    assert_eq!(
        neg_hits.load(Ordering::SeqCst),
        1,
        "10 negative probes must hit origin only once"
    );
    let _ = neg_srv.await;
}
