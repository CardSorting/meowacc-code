// [LAYER: CORE]
//! Tests resolving both Scope Notes:
//! 1. Linux Bubblewrap (`bwrap`) kernel sandbox argument generation & backend reporting.
//! 2. Host desktop/browser driver delivery via `IDesktopBridge` for blind Keychain autofill
//!    and ephemeral `0600` shredding document uploads (including echo scrubbing & fail-closed).

use crate::core::blind_desktop_delivery::{
    deliver_blind_document_upload_to_host, deliver_blind_fill_to_host,
};
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::{BridgeDispatchCallback, IDesktopBridge};
use crate::domain::types::autofill_grant_types::BlindFillReceipt;
use crate::domain::types::overlay_types::{DesktopBridgeRequest, DesktopBridgeResponse};
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::egress_guard::AIR_GAP_OFFLINE_ENV_VARS;
use crate::plumbing::padded_room_linux::build_linux_padded_room_bwrap_args;
use crate::plumbing::padded_room_sbpl::{
    ContainerEgressPolicy, ContainerMountMode, PaddedRoomPathsSpec,
};
use crate::plumbing::secret_envelope::ZeroizingSecretBytes;
use crate::plumbing::text_tokens::encode_base64;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

type BridgeHandler = dyn Fn(&DesktopBridgeRequest) -> Result<DesktopBridgeResponse, String> + Send + Sync;

struct MockDesktopBridge {
    connected: bool,
    handler: Arc<BridgeHandler>,
    captured: Mutex<Vec<DesktopBridgeRequest>>,
}

impl MockDesktopBridge {
    fn connected(
        handler: impl Fn(&DesktopBridgeRequest) -> Result<DesktopBridgeResponse, String> + Send + Sync + 'static,
    ) -> Arc<dyn IDesktopBridge> {
        Arc::new(Self {
            connected: true,
            handler: Arc::new(handler),
            captured: Mutex::new(Vec::new()),
        })
    }

    fn disconnected() -> Arc<dyn IDesktopBridge> {
        Arc::new(Self {
            connected: false,
            handler: Arc::new(|_| Err("disconnected".to_string())),
            captured: Mutex::new(Vec::new()),
        })
    }
}

impl IDesktopBridge for MockDesktopBridge {
    fn is_connected(&self) -> bool {
        self.connected
    }

    fn attach_host_callback(&self, _callback: BridgeDispatchCallback) {}

    fn detach_host(&self, _reason: &str) {}

    fn pending_count(&self) -> usize {
        0
    }

    fn execute_native(
        &self,
        request: DesktopBridgeRequest,
        _cancel: Option<&CancellationToken>,
    ) -> Result<DesktopBridgeResponse, String> {
        self.captured.lock().unwrap().push(request.clone());
        (self.handler)(&request)
    }

    fn resolve_response(&self, _response: DesktopBridgeResponse) -> bool {
        false
    }

    fn cancel_all_pending(&self, _reason: &str) {}
}

fn sample_receipt(handle: &str, kind: &str, field: &str) -> BlindFillReceipt {
    BlindFillReceipt {
        grant_id: "dfg-1".to_string(),
        handle: handle.to_string(),
        format_kind: kind.to_string(),
        canonical_host: "www.ssa.gov".to_string(),
        field_purpose: field.to_string(),
        byte_length: 11,
        remaining_fills: 23,
        submit_requires_human_review: true,
        zero_plaintext_exposed: true,
        note: "staged".to_string(),
    }
}

fn has_pair(args: &[String], flag: &str, value: &str) -> bool {
    args.windows(2).any(|w| w[0] == flag && w[1] == value)
}

fn has_triple(args: &[String], flag: &str, a: &str, b: &str) -> bool {
    args.windows(3).any(|w| w[0] == flag && w[1] == a && w[2] == b)
}

#[test]
fn linux_bwrap_args_enforce_namespaces_airgap_and_masks() {
    crate::ensure_core_runtime();
    let ws = Path::new("/tmp/ws");
    let room = Path::new("/tmp/ws/.heav3ns/padded_rooms/bot-a");
    let scratch = Path::new("/tmp/ws/.heav3ns/padded_rooms/bot-a/rootfs/scratch");
    let tmp = Path::new("/tmp/ws/.heav3ns/padded_rooms/bot-a/rootfs/tmp");
    let vhome = Path::new("/tmp/ws/.heav3ns/padded_rooms/bot-a/rootfs/home");
    let qcell = Path::new("/tmp/ws/.heav3ns/padded_rooms/bot-a/quarantine_cell");
    let spec = PaddedRoomPathsSpec {
        bot_id: "bot-a",
        workspace_root: ws,
        room_root: room,
        scratch_dir: scratch,
        tmp_dir: tmp,
        home_dir_virtual: vhome,
        quarantine_cell: qcell,
        host_home: Some(Path::new("/home/alice")),
    };

    let privacy_dirs = vec!["/home/alice/.ssh".to_string()];
    let ro_carveouts = vec!["/tmp/ws/.git/hooks".to_string()];
    let devnull_files = vec![
        "/tmp/ws/.env".to_string(),
        "/home/alice/.netrc".to_string(),
    ];
    let denied_execs = vec!["/usr/bin/xclip".to_string(), "/usr/bin/secret-tool".to_string()];

    let args = build_linux_padded_room_bwrap_args(
        &spec,
        ContainerMountMode::WorkspaceScoped,
        ContainerEgressPolicy::AirGapped,
        true,
        &[],
        "monitored",
        &privacy_dirs,
        &ro_carveouts,
        &devnull_files,
        &denied_execs,
        "/tmp/ws",
        "echo ok",
    );

    for ns in [
        "--die-with-parent",
        "--new-session",
        "--unshare-user",
        "--unshare-pid",
        "--unshare-ipc",
        "--unshare-uts",
        "--unshare-cgroup-try",
        "--unshare-net",
        "--clearenv",
    ] {
        assert!(args.iter().any(|a| a == ns), "missing bwrap flag: {ns}");
    }
    assert!(has_triple(&args, "--ro-bind", "/", "/"));
    assert!(has_triple(&args, "--bind", "/tmp/ws", "/tmp/ws"));
    assert!(has_triple(&args, "--ro-bind", "/tmp/ws/.git/hooks", "/tmp/ws/.git/hooks"));
    assert!(has_pair(&args, "--tmpfs", "/tmp/ws/.heav3ns/padded_rooms"));
    assert!(has_pair(&args, "--tmpfs", "/tmp/ws/.heav3ns/keychain"));
    assert!(has_pair(&args, "--tmpfs", "/home/alice/.ssh"));
    assert!(has_triple(&args, "--ro-bind", "/dev/null", "/tmp/ws/.env"));
    assert!(has_triple(&args, "--ro-bind", "/dev/null", "/home/alice/.netrc"));
    assert!(has_triple(&args, "--ro-bind", "/dev/null", "/usr/bin/xclip"));
    assert!(has_triple(&args, "--ro-bind", "/dev/null", "/usr/bin/secret-tool"));
    assert!(has_triple(&args, "--setenv", "HOME", "/tmp/ws/.heav3ns/padded_rooms/bot-a/rootfs/home"));
    assert!(has_triple(&args, "--setenv", "TMPDIR", "/tmp/ws/.heav3ns/padded_rooms/bot-a/rootfs/tmp"));
    for &(k, v) in AIR_GAP_OFFLINE_ENV_VARS {
        assert!(has_triple(&args, "--setenv", k, v), "missing offline env {k}={v}");
    }
    assert!(has_pair(&args, "--chdir", "/tmp/ws"));

    // QuarantinedCell + Non-air-gapped + no denied execs
    let q_args = build_linux_padded_room_bwrap_args(
        &spec,
        ContainerMountMode::QuarantinedCell,
        ContainerEgressPolicy::Standard,
        false,
        &[],
        "quarantined",
        &[],
        &[],
        &[],
        &denied_execs,
        "/tmp/ws/.heav3ns/padded_rooms/bot-a/quarantine_cell",
        "ls",
    );
    assert!(!q_args.iter().any(|a| a == "--unshare-net"));
    assert!(!has_triple(&q_args, "--bind", "/tmp/ws", "/tmp/ws"));
    assert!(has_triple(
        &q_args,
        "--bind",
        "/tmp/ws/.heav3ns/padded_rooms/bot-a/quarantine_cell",
        "/tmp/ws/.heav3ns/padded_rooms/bot-a/quarantine_cell"
    ));
    assert!(!has_triple(&q_args, "--ro-bind", "/dev/null", "/usr/bin/xclip"));

    // ReadOnly + ScratchOnly write jails
    let ro_args = build_linux_padded_room_bwrap_args(
        &spec,
        ContainerMountMode::ReadOnly,
        ContainerEgressPolicy::AirGapped,
        true,
        &[],
        "restricted",
        &[],
        &[],
        &[],
        &[],
        "/tmp/ws",
        "cat README.md",
    );
    assert!(!has_triple(&ro_args, "--bind", "/tmp/ws", "/tmp/ws"));
    assert!(!has_triple(
        &ro_args,
        "--bind",
        "/tmp/ws/.heav3ns/padded_rooms/bot-a/rootfs/scratch",
        "/tmp/ws/.heav3ns/padded_rooms/bot-a/rootfs/scratch"
    ));

    let sc_args = build_linux_padded_room_bwrap_args(
        &spec,
        ContainerMountMode::ScratchOnly,
        ContainerEgressPolicy::AirGapped,
        true,
        &[],
        "restricted",
        &[],
        &[],
        &[],
        &[],
        "/tmp/ws",
        "echo hi > out",
    );
    assert!(!has_triple(&sc_args, "--bind", "/tmp/ws", "/tmp/ws"));
    assert!(has_triple(
        &sc_args,
        "--bind",
        "/tmp/ws/.heav3ns/padded_rooms/bot-a/rootfs/scratch",
        "/tmp/ws/.heav3ns/padded_rooms/bot-a/rootfs/scratch"
    ));
}

#[test]
fn blind_fill_fails_closed_when_disconnected_and_allows_dry_run() {
    crate::ensure_core_runtime();
    let secret = "123-45-6789";

    let mut r1 = sample_receipt("kch://ssn", "us_ssn", "ssn");
    let err = deliver_blind_fill_to_host(
        None,
        &mut r1,
        ZeroizingSecretBytes::from_string(secret.to_string()),
        Some("#ssn"),
        false,
        None,
    )
    .unwrap_err();
    assert!(err.contains("HOST_DESKTOP_BRIDGE_DISCONNECTED"));
    assert!(!err.contains(secret));

    let disc = MockDesktopBridge::disconnected();
    let mut r2 = sample_receipt("kch://ssn", "us_ssn", "ssn");
    let err2 = deliver_blind_fill_to_host(
        Some(&disc),
        &mut r2,
        ZeroizingSecretBytes::from_string(secret.to_string()),
        None,
        false,
        None,
    )
    .unwrap_err();
    assert!(err2.contains("HOST_DESKTOP_BRIDGE_DISCONNECTED"));

    let mut r3 = sample_receipt("kch://ssn", "us_ssn", "ssn");
    let dry = deliver_blind_fill_to_host(
        None,
        &mut r3,
        ZeroizingSecretBytes::from_string(secret.to_string()),
        Some("#ssn"),
        true,
        None,
    )
    .unwrap();
    assert_eq!(dry["deliveryStatus"], "dry_run_validated_no_host_bridge");
    assert_eq!(dry["zeroPlaintextExposed"], true);
    assert!(!dry.to_string().contains(secret));
}

#[test]
fn blind_fill_delivers_secret_to_driver_and_scrubs_echoes() {
    crate::ensure_core_runtime();
    let secret = "987-65-4321";
    let secret_b64 = encode_base64(secret.as_bytes());
    let received_text = Arc::new(Mutex::new(String::new()));
    let received_action = Arc::new(Mutex::new(String::new()));
    let rt = Arc::clone(&received_text);
    let ra = Arc::clone(&received_action);
    let b64_echo = secret_b64.clone();

    let bridge = MockDesktopBridge::connected(move |req| {
        *ra.lock().unwrap() = req.action.clone();
        *rt.lock().unwrap() = req.params["text"].as_str().unwrap_or("").to_string();
        assert_eq!(req.params["blindKeychainFill"], true);
        assert_eq!(req.params["submitForbidden"], true);
        assert_eq!(req.params["urlHost"], "www.ssa.gov");
        assert_eq!(req.params["selector"], "#applicant-ssn");
        Ok(DesktopBridgeResponse {
            request_id: req.request_id.clone(),
            ok: true,
            // Deliberately echo both raw secret and base64 form!
            payload: json!({
                "typed": true,
                "echo": secret,
                "echoB64": b64_echo,
            }),
            error: None,
            duration_ms: 4,
            observed_app: Some("Safari".to_string()),
            observed_window: Some("SSA.gov — SSI Application".to_string()),
        })
    });

    let mut receipt = sample_receipt("kch://ssn", "us_ssn", "ssn");
    let out = deliver_blind_fill_to_host(
        Some(&bridge),
        &mut receipt,
        ZeroizingSecretBytes::from_string(secret.to_string()),
        Some("#applicant-ssn"),
        false,
        None,
    )
    .unwrap();

    assert_eq!(*received_action.lock().unwrap(), "type_blind_secret");
    assert_eq!(*received_text.lock().unwrap(), secret);
    assert_eq!(out["deliveryStatus"], "delivered_to_host_driver");
    assert_eq!(out["zeroPlaintextExposed"], true);
    let out_str = out.to_string();
    assert!(!out_str.contains(secret), "raw secret leaked in ack: {out_str}");
    assert!(!out_str.contains(&secret_b64), "b64 secret leaked in ack: {out_str}");

    // Also verify error echo scrubbing
    let err_bridge = MockDesktopBridge::connected(move |req| {
        Ok(DesktopBridgeResponse {
            request_id: req.request_id.clone(),
            ok: false,
            payload: json!({}),
            error: Some(format!("failed typing {secret}")),
            duration_ms: 2,
            observed_app: None,
            observed_window: None,
        })
    });
    let mut receipt2 = sample_receipt("kch://ssn", "us_ssn", "ssn");
    let err = deliver_blind_fill_to_host(
        Some(&err_bridge),
        &mut receipt2,
        ZeroizingSecretBytes::from_string(secret.to_string()),
        None,
        false,
        None,
    )
    .unwrap_err();
    assert!(err.contains("HOST_DESKTOP_DRIVER_ERROR"));
    assert!(!err.contains(secret), "raw secret leaked in error: {err}");
}

#[test]
fn blind_document_upload_stages_0600_file_and_shreds_on_ok_and_err() {
    crate::ensure_core_runtime();
    let ws_path = std::env::temp_dir().join(format!(
        "heav3ns_scope_notes_test_{}_{}",
        std::process::id(),
        crate::plumbing::hash_and_math::now_ms()
    ));
    std::fs::create_dir_all(&ws_path).unwrap();
    struct CleanDir(PathBuf);
    impl Drop for CleanDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _clean = CleanDir(ws_path.clone());
    let ws_ref = ws_path.as_path();
    let payload_bytes = b"%PDF-1.7 medical summary secret bytes".to_vec();

    // Success path
    let seen_path = Arc::new(Mutex::new(PathBuf::new()));
    let sp = Arc::clone(&seen_path);
    let expected = payload_bytes.clone();
    let ws_check = ws_path.clone();
    let ok_bridge = MockDesktopBridge::connected(move |req| {
        assert_eq!(req.action, "attach_staged_document");
        assert_eq!(req.params["mimeType"], "application/pdf");
        assert_eq!(req.params["submitForbidden"], true);
        let p = PathBuf::from(req.params["stagedPath"].as_str().unwrap());
        assert!(p.is_file(), "staged file must exist during host callback");
        assert!(p.to_string_lossy().contains("padded_rooms/bot-ssi/rootfs/tmp/"));
        assert!(!ws_check.join(".heav3ns").exists(), "ephemeral staging must never pollute user repo");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "staged file must be 0600");
        }
        assert_eq!(std::fs::read(&p).unwrap(), expected);
        *sp.lock().unwrap() = p;
        Ok(DesktopBridgeResponse {
            request_id: req.request_id.clone(),
            ok: true,
            payload: json!({ "attached": true }),
            error: None,
            duration_ms: 5,
            observed_app: Some("Safari".to_string()),
            observed_window: None,
        })
    });

    let mut receipt = sample_receipt("kch://doc_med", "medical_record", "upload");
    let out = deliver_blind_document_upload_to_host(
        Some(&ok_bridge),
        ws_ref,
        "bot-ssi",
        &mut receipt,
        ZeroizingSecretBytes::new(payload_bytes.clone()),
        "medical/../summary.pdf",
        "application/pdf",
        Some("input[type=file]"),
        false,
        None,
    )
    .unwrap();
    assert_eq!(out["deliveryStatus"], "attached_via_host_driver");
    assert_eq!(out["stagedFileShredded"], true);
    assert!(!seen_path.lock().unwrap().exists(), "staged file must be shredded after success");

    // Error path: staged file MUST still be shredded and deleted!
    let seen_err_path = Arc::new(Mutex::new(PathBuf::new()));
    let sep = Arc::clone(&seen_err_path);
    let err_bridge = MockDesktopBridge::connected(move |req| {
        let p = PathBuf::from(req.params["stagedPath"].as_str().unwrap());
        assert!(p.is_file());
        *sep.lock().unwrap() = p;
        Err("browser crashed during attach".to_string())
    });
    let mut receipt2 = sample_receipt("kch://doc_med", "medical_record", "upload");
    let err = deliver_blind_document_upload_to_host(
        Some(&err_bridge),
        ws_ref,
        "bot-ssi",
        &mut receipt2,
        ZeroizingSecretBytes::new(payload_bytes),
        "summary.pdf",
        "application/pdf",
        None,
        false,
        None,
    )
    .unwrap_err();
    assert!(err.contains("HOST_DESKTOP_DRIVER_ERROR"));
    assert!(
        !seen_err_path.lock().unwrap().exists(),
        "staged file must be shredded even when host driver fails"
    );

    // Sandbox backend reporting check
    let backend = core_runtime().active_sandbox_backend();
    #[cfg(target_os = "macos")]
    assert_eq!(backend, "macos_seatbelt");
    #[cfg(not(target_os = "macos"))]
    assert!(matches!(backend, "linux_bubblewrap" | "unavailable_fail_closed"));
}
