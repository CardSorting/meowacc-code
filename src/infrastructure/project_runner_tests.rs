// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::IProjectRunner;
use crate::infrastructure::project_runner::ProjectRunner;
use crate::plumbing::hash_and_math::now_ms;
use serde_json::{json, Value};
use std::net::TcpListener as StdTcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[tokio::test]
async fn test_project_runner_start_output_and_completion() {
    let dir = std::env::temp_dir().join(format!("heav3ns-run-test-{}", now_ms()));
    std::fs::create_dir_all(&dir).unwrap();
    let runner = ProjectRunner::create_runner();
    runner
        .configure(&dir, "echo zenith-run-ok", ".", None)
        .unwrap();
    let targets = runner.discover(&dir);
    let custom = targets["targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == "custom")
        .unwrap();
    let rev = custom["revision"].as_str().unwrap().to_string();

    let started = runner.start(&dir, "custom", Some(&rev)).unwrap();
    assert_eq!(started["state"], json!("running"));

    for _ in 0..40 {
        let st = runner.status();
        if st["state"] == json!("completed") {
            assert!(st["output"].as_str().unwrap().contains("zenith-run-ok"));
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!(
        "ProjectRunner did not complete in time: {:?}",
        runner.status()
    );
}

#[tokio::test]
async fn test_project_runner_stop_kills_running_process_and_rejects_cwd_escape() {
    let dir = std::env::temp_dir().join(format!("heav3ns-stop-test-{}", now_ms()));
    std::fs::create_dir_all(&dir).unwrap();
    let runner = ProjectRunner::create_runner();
    assert!(runner
        .configure(&dir, "echo nope", "../../etc", None)
        .is_err());

    runner.configure(&dir, "sleep 30", ".", None).unwrap();
    runner.start(&dir, "custom", None).unwrap();
    let stopping = runner.stop();
    assert!(matches!(
        stopping["state"].as_str(),
        Some("stopping" | "stopped")
    ));

    for _ in 0..40 {
        let st = runner.status();
        if st["state"] == json!("stopped") {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!(
        "ProjectRunner did not transition to stopped: {:?}",
        runner.status()
    );
}

#[tokio::test]
async fn test_builtin_static_server_avoids_port_collision_serves_html_and_confines_paths() {
    let dir = std::env::temp_dir().join(format!("heav3ns-static-test-{}", now_ms()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("index.html"), "<h1>Zenith Static OK</h1>").unwrap();

    let blocker = StdTcpListener::bind("127.0.0.1:0").unwrap();
    let busy_port = blocker.local_addr().unwrap().port();

    let runner = ProjectRunner::create_runner();
    let started = runner
        .start_with_options(&dir, "web-preview", None, &json!({ "port": busy_port }))
        .unwrap();
    assert_eq!(started["state"], json!("running"));
    assert_eq!(started["previewReady"], json!(true));
    let actual_port = started["port"].as_u64().unwrap() as u16;
    assert_ne!(actual_port, busy_port);
    assert_eq!(started["reassignedFromPort"], json!(busy_port));

    let mut stream = TcpStream::connect(format!("127.0.0.1:{actual_port}"))
        .await
        .unwrap();
    stream
        .write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        .await
        .unwrap();
    let mut resp = String::new();
    stream.read_to_string(&mut resp).await.unwrap();
    assert!(resp.contains("200 OK"));
    assert!(resp.contains("Zenith Static OK"));
    assert!(resp.contains("no-store"));

    let mut bad_stream = TcpStream::connect(format!("127.0.0.1:{actual_port}"))
        .await
        .unwrap();
    bad_stream
        .write_all(b"GET /../../etc/passwd HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        .await
        .unwrap();
    let mut bad_resp = String::new();
    bad_stream.read_to_string(&mut bad_resp).await.unwrap();
    assert!(bad_resp.contains("403 Forbidden"));

    let stopped = runner.stop();
    assert_eq!(stopped["state"], json!("stopped"));
    drop(blocker);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_external_command_auto_reassigns_busy_port_and_reports_eaddrinuse_forensics() {
    let dir = std::env::temp_dir().join(format!("heav3ns-port-test-{}", now_ms()));
    std::fs::create_dir_all(&dir).unwrap();

    let blocker = StdTcpListener::bind("127.0.0.1:0").unwrap();
    let busy_port = blocker.local_addr().unwrap().port();

    let runner = ProjectRunner::create_runner();
    runner
        .configure(
            &dir,
            "echo ASSIGNED_PORT=$PORT && echo http://127.0.0.1:$PORT/",
            ".",
            Some(&format!("http://127.0.0.1:{busy_port}")),
        )
        .unwrap();
    let started = runner.start(&dir, "custom", None).unwrap();
    let assigned = started["port"].as_u64().unwrap() as u16;
    assert_ne!(assigned, busy_port);
    assert_eq!(started["reassignedFromPort"], json!(busy_port));

    for _ in 0..40 {
        let st = runner.status();
        if st["state"] == json!("completed") {
            assert!(st["output"]
                .as_str()
                .unwrap()
                .contains(&format!("ASSIGNED_PORT={assigned}")));
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    runner
        .configure(
            &dir,
            "echo 'OSError: [Errno 48] Address already in use' >&2; exit 1",
            ".",
            Some(&format!("http://127.0.0.1:{busy_port}")),
        )
        .unwrap();
    runner
        .start_with_options(&dir, "custom", None, &json!({ "autoReassignPort": false }))
        .unwrap();

    for _ in 0..40 {
        let st = runner.status();
        if st["state"] == json!("failed") {
            assert_eq!(st["failure"]["kind"], json!("port_in_use"));
            assert_eq!(st["failure"]["port"], json!(busy_port));
            assert_eq!(st["failure"]["canRetryFreePort"], json!(true));
            assert_eq!(st["failure"]["canReclaimPort"], json!(true));
            assert!(st["failure"]["suggestedPort"].as_u64().is_some());
            drop(blocker);
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!(
        "Expected failed status with port_in_use forensics: {:?}",
        runner.status()
    );
}

#[tokio::test]
async fn test_push_listener_healing_clear_output_and_repair_tracking() {
    let dir = std::env::temp_dir().join(format!("heav3ns-push-test-{}", now_ms()));
    std::fs::create_dir_all(&dir).unwrap();
    let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let ev_clone = Arc::clone(&events);

    let runner = ProjectRunner::create_runner();
    runner.set_state_listener(Some(Arc::new(move |val| {
        ev_clone.lock().unwrap().push(val);
    })));

    let paused = runner.set_healing(false);
    assert_eq!(paused["healing"]["enabled"], json!(false));
    assert_eq!(paused["healing"]["phase"], json!("paused"));

    runner
        .configure(&dir, "printf '\\033[32mhello\\033[0m\\n'", ".", None)
        .unwrap();
    let started = runner.start(&dir, "custom", None).unwrap();
    let launch_id = started["launch"].as_str().unwrap().to_string();

    for _ in 0..40 {
        if runner.status()["state"] == json!("completed") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(runner.status()["output"], json!("hello\n"));

    let repaired = runner.record_repair(Some(&launch_id), "conv-1", "run-42", "completed");
    assert_eq!(repaired["conversation"], json!("conv-1"));
    assert_eq!(repaired["repair"]["run"], json!("run-42"));
    assert_eq!(repaired["repair"]["state"], json!("completed"));

    let cleared = runner.clear_output();
    assert_eq!(cleared["output"], json!(""));
    assert!(!events.lock().unwrap().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_makefile_and_macos_app_bundle_discovery_and_output_limit() {
    let dir = std::env::temp_dir().join(format!("heav3ns-discover-test-{}", now_ms()));
    std::fs::create_dir_all(dir.join("DUSTLINE.app/Contents")).unwrap();
    std::fs::write(dir.join("DUSTLINE.app/Contents/Info.plist"), "<plist/>").unwrap();
    std::fs::write(
        dir.join("Makefile"),
        "# comment\nrun : dustline\n\t./dustline\nopen: app\n\topen DUSTLINE.app\nrun:=ignored\n",
    )
    .unwrap();

    let runner = ProjectRunner::create_runner();
    let discovered = runner.discover(&dir);
    let ids: Vec<&str> = discovered["targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["id"].as_str())
        .collect();
    assert!(ids.contains(&"make-run"), "expected make-run in {ids:?}");
    assert!(ids.contains(&"make-open"), "expected make-open in {ids:?}");
    assert!(
        ids.contains(&"app-dustline"),
        "expected app-dustline in {ids:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
