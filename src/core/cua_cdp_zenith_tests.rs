// [LAYER: CORE]
//! Zenith adversarial tests for live Chrome CDP + macOS CUA MCP hardening (100% DIP-pure):
//! 1. `.gitignore` CAS pruning eliminates multi-GB staging stalls (`staging/`).
//! 2. `DEFAULT_GUI_LEASE_MS` (`120s`) & queue lease renewal prevent worker lease starvation.
//! 3. `IBrowserBridge` live dispatch through `ToolRegistry::execute_batch` syncs `interactiveElements`,
//!    `url`, and `viewport` into `VirtualDisplayState` and falls back cleanly when disconnected.
//! 4. `desktop-automator` pins `computer_use`, `browser_use`, `spatial_interact`, `vision_inspect`
//!    on Round 0 and inherits parent `desktop_bridge` + `browser_bridge` through `BotRuntimePool`.

use crate::core::bot_dispatcher::DEFAULT_GUI_LEASE_MS;
use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::IBrowserBridge;
use crate::domain::types::queue_types::QueueJobOptions;
use crate::domain::types::runtime::{AgentConfig, CancellationToken, ExecutionAuthorityLevel};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

struct MockLiveBrowserBridge {
    available: AtomicBool,
    calls: AtomicUsize,
}

impl MockLiveBrowserBridge {
    fn new(available: bool) -> Self {
        Self { available: AtomicBool::new(available), calls: AtomicUsize::new(0) }
    }
}

impl IBrowserBridge for MockLiveBrowserBridge {
    fn is_connected(&self) -> bool {
        self.available.load(Ordering::SeqCst)
    }

    fn backend_name(&self) -> &'static str {
        "mock_chrome_cdp"
    }

    fn probe_status(&self) -> Value {
        json!({ "connected": self.is_connected(), "backend": "mock_chrome_cdp" })
    }

    fn execute_browser(&self, args: &Value, _cancel: Option<&CancellationToken>) -> Result<Value, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if !self.is_connected() {
            return Err("CHROME_CDP_UNAVAILABLE: mock disconnected".to_string());
        }
        let action = args.get("action").and_then(Value::as_str).unwrap_or("snapshot");
        Ok(json!({
            "backend": "mock_chrome_cdp",
            "action": action,
            "url": "https://play.google.com/console/u/0/developers/test/home",
            "title": "Google Play Console",
            "viewport": { "width": 1600, "height": 900 },
            "interactiveCount": 2,
            "interactiveElements": [
                { "somId": 1, "id": "create-app-btn", "role": "button", "label": "Create app", "bounds": [120, 200, 140, 40], "disabled": false },
                { "somId": 2, "id": "disabled-btn", "role": "button", "label": "Publish", "bounds": [300, 200, 120, 40], "disabled": true }
            ],
            "textDigest": "Google Play Console All apps Create app"
        }))
    }
}

#[test]
fn gitignore_pruning_skips_staging_in_workspace_cas() {
    crate::ensure_core_runtime();
    let dir = std::env::temp_dir().join(format!("heav3ns_cas_gi_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("staging/assets")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join(".gitignore"), "staging/\n").unwrap();
    std::fs::write(dir.join("src/app.rs"), "pub fn ok() {}\n").unwrap();
    std::fs::write(dir.join("staging/assets/huge.bin"), vec![0u8; 512 * 1024]).unwrap();

    let mut cas = core_runtime().create_workspace_cas(&dir);
    let snap_id = cas.capture_snapshot("gi-test", 1).expect("capture snapshot");
    let manifest = cas.snapshots().iter().find(|m| m.id == snap_id).expect("manifest");
    assert!(manifest.files.contains_key("src/app.rs"), "tracked source must be captured");
    assert!(!manifest.files.keys().any(|k| k.starts_with("staging/")), "gitignored staging/ must be pruned");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gui_lease_constant_and_renewal_survive_long_turns() {
    crate::ensure_core_runtime();
    const _: () = assert!(DEFAULT_GUI_LEASE_MS >= 120_000);
    let q = core_runtime().create_in_memory_job_queue();
    let job = q.add("computer.gui", json!({"botId": "desktop-automator"}), QueueJobOptions::default()).unwrap();
    let claimed = q.claim_ready("computer.gui", "studio-gui", 1, DEFAULT_GUI_LEASE_MS).unwrap();
    assert_eq!(claimed.len(), 1);
    let renewed = q.renew_lease(&job.id, &claimed[0].token, DEFAULT_GUI_LEASE_MS).unwrap();
    assert!(renewed, "active GUI lease renewal must succeed");
}

#[tokio::test]
async fn browser_use_routes_to_live_bridge_syncs_display_and_falls_back() {
    crate::ensure_core_runtime();
    let dir = std::env::temp_dir().join(format!("heav3ns_cdp_test_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let prov = core_runtime().create_scripted_provider(Vec::new());
    let eng = AgentEngine::new(dir.clone(), AgentConfig::default(), prov);
    let mock = Arc::new(MockLiveBrowserBridge::new(true));
    eng.set_browser_bridge(Some(mock.clone()));

    let call = ScheduledToolCall {
        id: "t1".into(),
        name: "browser_use".into(),
        args: json!({ "action": "snapshot" }),
    };
    let rec = eng.tools.execute_batch(&[call], &dir, ExecutionAuthorityLevel::Autonomous, None).await.pop().unwrap();
    assert!(rec.success, "live browser snapshot should succeed: {:?}", rec.output);
    assert_eq!(rec.output["backend"], "mock_chrome_cdp");
    assert_eq!(mock.calls.load(Ordering::SeqCst), 1);

    // Verify VirtualDisplayState synced viewport, URL, and interactiveElements (including disabled -> enabled=false).
    {
        let disp = eng.tools.display_state.lock().unwrap();
        assert_eq!(disp.width, 1600);
        assert_eq!(disp.height, 900);
        let active = disp.windows.iter().find(|w| w.id == disp.active_window_id).unwrap();
        assert_eq!(active.url, "https://play.google.com/console/u/0/developers/test/home");
        assert_eq!(active.elements.len(), 2);
        assert!(active.elements[0].enabled);
        assert!(!active.elements[1].enabled);
    }

    // Explicit `html` override bypasses live bridge for offline/synthetic unit snapshots.
    let html_call = ScheduledToolCall {
        id: "t2".into(),
        name: "browser_use".into(),
        args: json!({ "action": "snapshot", "html": "<html><body><button id=\"b\">Go</button></body></html>" }),
    };
    let rec2 = eng.tools.execute_batch(&[html_call], &dir, ExecutionAuthorityLevel::Autonomous, None).await.pop().unwrap();
    assert!(rec2.success);
    assert_eq!(mock.calls.load(Ordering::SeqCst), 1, "explicit html should bypass live bridge");

    // Disconnected bridge gracefully falls back to VirtualDisplayState.
    mock.available.store(false, Ordering::SeqCst);
    let fb_call = ScheduledToolCall {
        id: "t3".into(),
        name: "browser_use".into(),
        args: json!({ "action": "snapshot" }),
    };
    let rec3 = eng.tools.execute_batch(&[fb_call], &dir, ExecutionAuthorityLevel::Autonomous, None).await.pop().unwrap();
    assert!(rec3.success, "disconnected CDP bridge must fall back cleanly");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn desktop_automator_pins_cua_tools_and_inherits_bridges_through_pool() {
    crate::ensure_core_runtime();
    let dir = std::env::temp_dir().join(format!("heav3ns_pool_cua_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let prov = core_runtime().create_scripted_provider(Vec::new());
    let parent = Arc::new(AgentEngine::new(dir.clone(), AgentConfig::default(), prov));
    let mock = Arc::new(MockLiveBrowserBridge::new(true));
    parent.set_browser_bridge(Some(mock));
    let _ = parent.attach_local_os_desktop_bridge();

    let pool = BotRuntimePool::new(Arc::clone(&parent));
    let bot = parent.bot_roster().get_bot("desktop-automator").expect("built-in desktop-automator");
    let forked = pool.fork_ephemeral_job_engine(&bot, "job-test-1");
    assert!(forked.desktop_bridge().is_some(), "forked bot must inherit desktop_bridge");
    assert!(forked.browser_bridge().is_some(), "forked bot must inherit browser_bridge");
    let pinned = forked.tools.pinned_tools.lock().unwrap();
    assert!(pinned.contains("computer_use"));
    assert!(pinned.contains("browser_use"));
    assert!(pinned.contains("spatial_interact"));
    assert!(pinned.contains("vision_inspect"));
    let _ = std::fs::remove_dir_all(&dir);
}
