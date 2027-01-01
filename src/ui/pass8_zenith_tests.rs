// [LAYER: UI]
//! Zenith Pass 8 adversarial verification tests:
//! 1. `constant_time_eq` + OAuth loopback callback strict `GET`, `Host:` DNS-rebinding rejection,
//!    constant-time CSRF `state`, and full defense-in-depth HTTP security headers.
//! 2. Live JSON-RPC `EquilibriumController` + `RuntimeLifecycleGate` admission & Class-A latency
//!    metering (protecting operator safety RPCs under `Draining` and `Saturated`).
//! 3. `QueueDiskStore` & `CodexAccountStore` symlink refusal (`O_EXCL`) and 8-thread concurrent
//!    write collision immunity.

use crate::core::engine::AgentEngine;
use crate::core::equilibrium_controller::classify_rpc_method;
use crate::domain::interfaces::{IEquilibriumController, ILifecycleGate};
use crate::domain::types::account_types::ChatGptAccountStoreData;
use crate::domain::types::equilibrium_types::{LoadShedState, WorkloadClass};
use crate::domain::types::lifecycle_types::RuntimeLifecycleMode;
use crate::domain::types::runtime::{AgentConfig, CancellationToken};
use crate::infrastructure::broccoli_queue_wal::QueueDiskStore;
use crate::infrastructure::codex_oauth::CodexAccountStore;
use crate::infrastructure::codex_oauth_http::wait_for_oauth_callback;
use crate::infrastructure::core_runtime_adapter::shared_core_runtime;
use crate::infrastructure::scripted_provider::{ProviderStep, ScriptedProvider};
use crate::plumbing::text_tokens::constant_time_eq;
use crate::ui::rpc_resilience::check_rpc_admission;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

static P8_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_ws(label: &str) -> PathBuf {
    let id = P8_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_micro_p8_{label}_{}_{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir temp ws");
    dir
}

async fn send_raw_http(addr: std::net::SocketAddr, raw: &str) -> String {
    let mut stream = TcpStream::connect(addr).await.expect("connect loopback");
    stream.write_all(raw.as_bytes()).await.expect("write req");
    let mut buf = Vec::new();
    let _ = stream.read_to_end(&mut buf).await;
    String::from_utf8_lossy(&buf).to_string()
}

#[tokio::test]
async fn test_pass8_constant_time_eq_and_oauth_loopback_security_headers() {
    assert!(constant_time_eq(b"", b""));
    assert!(constant_time_eq(b"csrf_token_123", b"csrf_token_123"));
    assert!(!constant_time_eq(b"csrf_token_123", b"csrf_token_124"));
    assert!(!constant_time_eq(b"short", b"longer"));

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let cancel = CancellationToken::new();
    let cancel_clone = cancel.clone();
    let server = tokio::spawn(async move {
        wait_for_oauth_callback(listener, "csrf_s3cr3t", &cancel_clone).await
    });

    // 1. Non-GET method (POST) must be rejected with 400 + defense-in-depth headers
    let resp_post = send_raw_http(
        addr,
        "POST /auth/callback?code=x&state=csrf_s3cr3t HTTP/1.1\r\nHost: localhost:1455\r\n\r\n",
    )
    .await;
    assert!(resp_post.starts_with("HTTP/1.1 400"), "{resp_post}");
    assert!(resp_post.contains("Referrer-Policy: no-referrer"));
    assert!(resp_post.contains("X-Frame-Options: DENY"));
    assert!(resp_post.contains("Content-Security-Policy: default-src 'none'"));

    // 2. Non-loopback Host header (DNS rebinding) must be rejected with 400
    let resp_rebind = send_raw_http(
        addr,
        "GET /auth/callback?code=x&state=csrf_s3cr3t HTTP/1.1\r\nHost: evil.attacker.com\r\n\r\n",
    )
    .await;
    assert!(resp_rebind.starts_with("HTTP/1.1 400"), "{resp_rebind}");

    // 3. Mismatched CSRF state must be rejected with 400
    let resp_bad_state = send_raw_http(
        addr,
        "GET /auth/callback?code=x&state=wrong_state HTTP/1.1\r\nHost: 127.0.0.1:1455\r\n\r\n",
    )
    .await;
    assert!(resp_bad_state.starts_with("HTTP/1.1 400"), "{resp_bad_state}");

    // 4. Valid loopback GET + matching CSRF state returns 200 OK + code + security headers
    let resp_ok = send_raw_http(
        addr,
        "GET /auth/callback?code=ok_code_777&state=csrf_s3cr3t HTTP/1.1\r\nHost: localhost:1455\r\n\r\n",
    )
    .await;
    assert!(resp_ok.starts_with("HTTP/1.1 200"), "{resp_ok}");
    assert!(resp_ok.contains("Cache-Control: no-store"));
    assert!(resp_ok.contains("Pragma: no-cache"));
    assert!(resp_ok.contains("X-Content-Type-Options: nosniff"));

    let code = server.await.expect("join").expect("oauth code");
    assert_eq!(code, "ok_code_777");
}

#[test]
fn test_pass8_live_rpc_equilibrium_and_lifecycle_admission() {
    crate::domain::interfaces::runtime_port::register_core_runtime(shared_core_runtime());
    assert_eq!(classify_rpc_method("budget.trip"), WorkloadClass::ClassACritical);
    assert_eq!(classify_rpc_method("vault.set"), WorkloadClass::ClassACritical);
    assert_eq!(classify_rpc_method("dr.containment"), WorkloadClass::ClassACritical);
    assert_eq!(classify_rpc_method("journal.flush"), WorkloadClass::ClassACritical);
    assert_eq!(classify_rpc_method("egress.status"), WorkloadClass::ClassACritical);
    assert_eq!(classify_rpc_method("guard.validate"), WorkloadClass::ClassACritical);
    assert_eq!(classify_rpc_method("lifecycle.transition"), WorkloadClass::ClassACritical);
    assert_eq!(classify_rpc_method("queue.add"), WorkloadClass::ClassBNonCritical);
    assert_eq!(classify_rpc_method("hygiene.sweep"), WorkloadClass::ClassCBackground);

    let dir = temp_ws("rpc-admission");
    let provider = ScriptedProvider::new(vec![ProviderStep::text("ok")]);
    let engine = AgentEngine::new(dir.clone(), AgentConfig::default(), provider);

    // 1. Class-A RPC guard automatically records latency on drop
    {
        let _guard = check_rpc_admission("budget.status", &engine).expect("admit class A");
    }
    let snap = engine.equilibrium().snapshot();
    assert!(snap.total_admitted_a >= 1 && snap.class_a_samples >= 1);

    // 2. Under Draining lifecycle mode, Class-A operator RPCs pass while Class-C RPCs defer (-32054)
    engine
        .lifecycle_gate()
        .transition(
            RuntimeLifecycleMode::Draining,
            "operator",
            "planned_drain",
            None,
            Some(5_000),
        )
        .expect("enter draining");
    assert!(check_rpc_admission("budget.trip", &engine).is_ok());
    let err_drain = check_rpc_admission("hygiene.sweep", &engine)
        .err()
        .expect("Class C must defer during Draining");
    assert_eq!(err_drain.0, -32054);

    // 3. Return to Active, saturate Equilibrium via high Class-A p99 -> Class-C shed (-32053),
    //    while Class-A safety RPCs still pass unstarved!
    engine
        .lifecycle_gate()
        .transition(RuntimeLifecycleMode::Active, "operator", "resume", None, None)
        .expect("resume active");
    for _ in 0..32 {
        engine.equilibrium().record_class_a_latency_us(900_000);
    }
    assert_eq!(engine.equilibrium().state(), LoadShedState::Saturated);
    let err_shed = check_rpc_admission("hygiene.sweep", &engine)
        .err()
        .expect("Class C must be shed under Saturated Equilibrium");
    assert_eq!(err_shed.0, -32053);
    assert!(check_rpc_admission("vault.status", &engine).is_ok());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_pass8_queue_disk_store_and_oauth_symlink_refusal_and_concurrent_writes() {
    let dir = temp_ws("disk-store-hardening");
    let store = Arc::new(QueueDiskStore::new(dir.join(".heav3ns"), None));

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let qdir = dir.join(".heav3ns/broccoli_queue");
        fs::create_dir_all(&qdir).expect("mkdir qdir");
        let victim = dir.join("victim.txt");
        fs::write(&victim, "untouched").expect("seed victim");
        symlink(&victim, qdir.join("state.jsonb")).expect("create symlink");

        let err = store
            .put_object("broccoli_queue/state.jsonb", b"{\"evil\":true}")
            .expect_err("must refuse symlink overwrite");
        assert!(err.contains("QUEUE_SYMLINK_REFUSED"), "{err}");
        assert_eq!(fs::read_to_string(&victim).expect("read victim"), "untouched");

        // CodexAccountStore must also refuse symlink overwrite
        let oauth_link = dir.join("accounts.json");
        symlink(&victim, &oauth_link).expect("create oauth symlink");
        let oauth_store = CodexAccountStore::at_path(&oauth_link);
        let oauth_err = oauth_store
            .save_accounts_store(&ChatGptAccountStoreData::default())
            .expect_err("must refuse oauth symlink");
        assert!(oauth_err.contains("OAUTH_SYMLINK_REFUSED"), "{oauth_err}");
        assert_eq!(fs::read_to_string(&victim).expect("read victim"), "untouched");
    }

    // 8 concurrent threads racing on the exact same key -> zero temp-file collisions
    let mut handles = Vec::new();
    for t in 0..8usize {
        let s = Arc::clone(&store);
        handles.push(std::thread::spawn(move || {
            for iter in 0..20usize {
                let payload = format!(r#"{{"thread":{t},"iter":{iter}}}"#);
                s.put_object("broccoli_queue/concurrent.jsonb", payload.as_bytes())
                    .expect("concurrent atomic write");
            }
        }));
    }
    for h in handles {
        h.join().expect("thread join");
    }
    let final_bytes = store
        .get_object("broccoli_queue/concurrent.jsonb")
        .expect("read final")
        .expect("exists");
    let parsed: serde_json::Value =
        serde_json::from_slice(&final_bytes).expect("final atomic file must be valid JSON");
    assert!(parsed.get("thread").is_some());

    // Verify zero leftover .tmp files
    let qdir = dir.join(".heav3ns/broccoli_queue");
    for entry in fs::read_dir(&qdir).expect("read dir").flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        assert!(!name.contains(".tmp."), "stray temp file leaked: {name}");
    }

    let _ = fs::remove_dir_all(&dir);
}
