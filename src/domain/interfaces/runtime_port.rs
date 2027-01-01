// [LAYER: DOMAIN]
//! Dependency-Inversion runtime port (`ICoreRuntime`) decoupling `src/core/` completely from
//! `src/infrastructure/` concrete I/O adapters. Composition roots (`src/lib.rs`, `src/main.rs`)
//! register the concrete `ICoreRuntime` implementation once via `register_core_runtime`.

use crate::domain::interfaces::{
    BoxFuture, IActionEventJournal, IAutopilotStore, IBehavioralKnowledgeStore,
    IBotContextPoolStore, IBotRosterStore, ICiGateRunner, ICodexAccountStore, IDesktopBridge,
    IDocsGrounder, IFfmpegMediaEngine, IJobQueue, IJoyEngine, ILlmProvider, IScriptedProvider,
    ISecretVault, ISessionVfs, IStorageDrManager, ITransactionJournal, IWorkspaceBlackboard,
    IWorkspaceHygieneSweeper, IWorkspaceSnapshotCas, IXaiAccountStore, IXaiNativeClient,
    MemoryPersistenceCallback,
};
use crate::domain::profiles::AgentProfile;
use crate::domain::types::model_catalog::ModelPricingCatalog;
use crate::domain::types::provider_registry::WireDialect;
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::sandbox_container_types::PaddedRoomPolicy;
use crate::domain::types::skill_types::{SkillManifest, WorkspacePromptFacts};
use crate::plumbing::seatbelt_profile::SeatbeltSandboxMode;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Pure Domain descriptor for scripted flight-test provider steps (zero infrastructure coupling).
#[derive(Debug, Clone)]
pub enum ScriptedStepSpec {
    Text(String),
    ToolCall {
        call_id: String,
        name: String,
        args: Value,
        content: Option<String>,
    },
    HttpError { status: u16, message: String },
    WaitForAbort,
}

/// Pure Domain runtime port providing all workspace I/O, network probing, pricing, and adapter
/// factory services to `src/core/` without importing any concrete `src/infrastructure/` module.
pub trait ICoreRuntime: Send + Sync {
    fn workspace_revision(&self, root: &Path) -> String;
    fn probe_workspace_cached(&self, root: &Path) -> WorkspacePromptFacts;
    fn discover_skills(&self, root: &Path) -> Vec<SkillManifest>;
    fn read_drop_vault_files(&self, root: &Path) -> Vec<(String, String)>;
    fn inspect_workspace_image(&self, root: &Path, rel_path: &str) -> Result<Value, String>;

    fn resolve_workspace_path(&self, cwd: &Path, raw: &str) -> PathBuf;
    fn extract_workspace_symbols(
        &self,
        target: &Path,
        cwd: &Path,
        query: &str,
        kind_filter: Option<&str>,
        limit: usize,
    ) -> Vec<Value>;

    fn is_workspace_index_fresh_on_disk(&self, root: &Path) -> bool;
    fn is_workspace_index_fresh_if_cached(&self, root: &Path) -> bool;
    fn is_workspace_contents_fresh_on_disk(&self, root: &Path) -> bool;
    fn warm_workspace_index(&self, root: &Path);
    fn invalidate_all_workspace_caches(&self);

    fn dispatch_fs_tool_cancellable(
        &self,
        canonical: &str,
        args: &Map<String, Value>,
        cwd: &Path,
        journal: &Mutex<Box<dyn ITransactionJournal>>,
        cancel: Option<&CancellationToken>,
    ) -> Result<(Value, bool), String>;

    fn execute_shell_command_sandboxed<'a>(
        &'a self,
        cmd_str: &'a str,
        cwd: &'a Path,
        timeout_ms: u64,
        sandbox_mode: SeatbeltSandboxMode,
        cancel_token: Option<&'a CancellationToken>,
    ) -> BoxFuture<'a, Result<(Value, bool), String>>;

    fn execute_shell_command<'a>(
        &'a self,
        cmd_str: &'a str,
        cwd: &'a Path,
        timeout_ms: u64,
        cancel_token: Option<&'a CancellationToken>,
    ) -> BoxFuture<'a, Result<(Value, bool), String>>;

    fn execute_shell_command_in_padded_room<'a>(
        &'a self,
        cmd_str: &'a str,
        workspace_root: &'a Path,
        cwd: &'a Path,
        timeout_ms: u64,
        policy: &'a PaddedRoomPolicy,
        cancel_token: Option<&'a CancellationToken>,
    ) -> BoxFuture<'a, Result<(Value, bool), String>> {
        let _ = (workspace_root, policy);
        self.execute_shell_command_sandboxed(
            cmd_str,
            cwd,
            timeout_ms,
            SeatbeltSandboxMode::WorkspaceWrite {
                allow_network: false,
            },
            cancel_token,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_shell_command_in_padded_room_with_secrets<'a>(
        &'a self,
        cmd_str: &'a str,
        workspace_root: &'a Path,
        cwd: &'a Path,
        timeout_ms: u64,
        policy: &'a PaddedRoomPolicy,
        _injected_env: &'a [(String, String)],
        cancel_token: Option<&'a CancellationToken>,
    ) -> BoxFuture<'a, Result<(Value, bool), String>> {
        self.execute_shell_command_in_padded_room(
            cmd_str,
            workspace_root,
            cwd,
            timeout_ms,
            policy,
            cancel_token,
        )
    }

    fn record_padded_room_quarantine_manifest(
        &self,
        _workspace_root: &Path,
        _policy: &PaddedRoomPolicy,
        _reason: &str,
        _safe_alternative: &str,
    ) {
    }

    fn purge_padded_room_scratch(&self, _workspace_root: &Path, _bot_id: &str) -> Result<u64, String> {
        Ok(0)
    }

    fn padded_room_disk_bytes(&self, _workspace_root: &Path, _bot_id: &str) -> u64 {
        0
    }

    fn active_sandbox_backend(&self) -> &'static str {
        "unavailable_fail_closed"
    }

    fn stage_ephemeral_0600_upload_file(
        &self,
        _workspace_root: &Path,
        _bot_id: &str,
        _filename: &str,
        _bytes: &[u8],
    ) -> Result<PathBuf, String> {
        Err("Ephemeral upload staging unavailable in stub runtime".to_string())
    }

    fn shred_and_remove_file(&self, _path: &Path) {}

    fn csprng_bytes(&self, len: usize) -> Vec<u8> {
        let mut out = vec![0u8; len];
        let seed = format!(
            "{}:{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let h = crate::plumbing::titan_firewall::sha256_hex(seed.as_bytes());
        let hb = h.as_bytes();
        for (i, b) in out.iter_mut().enumerate() {
            *b = hb[i % hb.len()];
        }
        out
    }

    fn load_or_create_keychain_master_key(&self, _workspace_root: &Path) -> Result<([u8; 32], String), String> {
        let raw = self.csprng_bytes(32);
        let mut key = [0u8; 32];
        key.copy_from_slice(&raw[..32]);
        Ok((key, "ephemeral_memory".to_string()))
    }

    fn load_sealed_keychain(&self, _workspace_root: &Path) -> Option<String> {
        None
    }

    fn save_sealed_keychain(&self, _workspace_root: &Path, _json: &str) -> Result<(), String> {
        Ok(())
    }

    fn read_secret_file_for_blind_ingest(&self, _path: &Path) -> Result<String, String> {
        Err("Blind env ingest unavailable in stub runtime".to_string())
    }

    fn write_secret_file_atomic_0600(&self, _path: &Path, _content: &str) -> Result<(), String> {
        Err("Atomic 0600 secret file write unavailable in stub runtime".to_string())
    }

    fn save_sealed_env_backup(
        &self,
        _workspace_root: &Path,
        _backup_id: &str,
        _envelope_json: &str,
    ) -> Result<(), String> {
        Ok(())
    }

    fn load_sealed_env_backup(&self, _workspace_root: &Path, _backup_id: &str) -> Option<String> {
        None
    }

    fn read_claim_drop_folder_files(
        &self,
        _folder_path: &Path,
        _max_files: usize,
        _max_bytes_per_file: usize,
    ) -> Result<Vec<(String, Vec<u8>)>, String> {
        Ok(Vec::new())
    }

    fn probe_local_ollama_model(&self) -> BoxFuture<'_, Option<String>>;
    fn probe_local_ollama_models(&self) -> BoxFuture<'_, Vec<String>>;
    fn probe_local_ollama_models_with_refresh(
        &self,
        force_refresh: bool,
    ) -> BoxFuture<'_, Vec<String>>;
    fn probe_openai_compatible_models_with_refresh<'a>(
        &'a self,
        endpoint: &'a str,
        api_key: Option<&'a str>,
        timeout_ms: u64,
        force_refresh: bool,
    ) -> BoxFuture<'a, Vec<String>>;

    fn create_http_provider(
        &self,
        provider_id: String,
        endpoint: String,
        api_key: Option<String>,
        timeout_ms: u64,
        wire_dialect: Option<WireDialect>,
        explicit_wire_override: bool,
    ) -> Arc<dyn ILlmProvider>;

    fn pricing_snapshot_catalog(&self) -> ModelPricingCatalog;
    fn pricing_ensure_fresh_background(&self);
    fn pricing_refresh_now(&self) -> BoxFuture<'_, Result<ModelPricingCatalog, String>>;

    fn save_session_jsonl(&self, path: &Path, payload: &str) -> Result<bool, String>;
    fn load_session_jsonl(&self, path: &Path) -> Result<String, String>;

    fn create_session_vfs(&self) -> Box<dyn ISessionVfs>;
    fn create_workspace_cas(&self, root: &Path) -> Box<dyn IWorkspaceSnapshotCas>;
    fn create_transaction_journal(&self) -> Box<dyn ITransactionJournal>;
    fn create_behavioral_store(
        &self,
        sink: Option<MemoryPersistenceCallback>,
    ) -> Box<dyn IBehavioralKnowledgeStore>;
    fn create_ci_gate_runner(&self) -> Arc<dyn ICiGateRunner>;
    fn load_workspace_profiles(&self, root: &Path) -> Vec<AgentProfile>;
    fn workspace_runtime_dir(&self, root: &Path) -> PathBuf;
    fn shared_joy_engine(&self) -> Arc<dyn IJoyEngine>;
    fn flush_joy_persistence_queue(&self) -> Result<(), String> {
        Ok(())
    }
    fn create_hygiene_sweeper(&self) -> Arc<dyn IWorkspaceHygieneSweeper>;
    fn create_action_event_journal(&self, root: &Path) -> Arc<dyn IActionEventJournal>;
    fn create_storage_dr_manager(&self, root: &Path) -> Arc<dyn IStorageDrManager>;
    fn secret_vault(&self) -> Arc<dyn ISecretVault>;
    fn create_in_memory_job_queue(&self) -> Arc<dyn IJobQueue>;
    fn open_job_queue(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn IJobQueue>;
    fn create_desktop_bridge(&self) -> Arc<dyn IDesktopBridge>;
    fn create_local_os_desktop_bridge(
        &self,
        root: &Path,
        media: Option<Arc<dyn IFfmpegMediaEngine>>,
    ) -> Arc<dyn IDesktopBridge>;
    fn create_browser_bridge(
        &self,
        _root: &Path,
    ) -> Option<Arc<dyn crate::domain::interfaces::IBrowserBridge>> {
        None
    }
    fn publish_cua_gui_session_state(
        &self,
        _active: bool,
        _agent_id: &str,
        _agent_name: &str,
        _title: &str,
    ) {
    }
    fn publish_cua_guard_presence(
        &self,
        _phase: &str,
        _action_kind: &str,
        _title: &str,
        _detail: &str,
        _focus_trap: Option<crate::plumbing::cua_focus_trap::FocusTrapState>,
        _session_badge: Option<&str>,
    ) {
    }
    fn load_form_knowledge_fact(
        &self,
        _root: &Path,
        _domain: &str,
        _canonical_key: &str,
    ) -> Option<crate::domain::types::cua_form_types::StoredFormFact> {
        None
    }
    fn save_form_knowledge_fact(
        &self,
        _root: &Path,
        _fact: &crate::domain::types::cua_form_types::StoredFormFact,
        _global_scope: bool,
    ) -> Result<(), String> {
        Err("Form knowledge store unavailable in stub runtime".to_string())
    }
    fn list_form_knowledge_facts(
        &self,
        _root: &Path,
    ) -> Vec<crate::domain::types::cua_form_types::StoredFormFact> {
        Vec::new()
    }
    fn publish_missing_field_prompt(
        &self,
        _prompt: &crate::domain::types::cua_form_types::MissingFieldPromptRequest,
    ) -> Result<(), String> {
        Ok(())
    }
    fn write_missing_field_reply(
        &self,
        _reply: &crate::domain::types::cua_form_types::MissingFieldPromptReply,
    ) -> Result<(), String> {
        Ok(())
    }
    fn poll_missing_field_reply(
        &self,
        _request_id: &str,
    ) -> Option<crate::domain::types::cua_form_types::MissingFieldPromptReply> {
        None
    }
    fn read_active_missing_field_prompt(
        &self,
    ) -> Option<crate::domain::types::cua_form_types::MissingFieldPromptRequest> {
        None
    }
    fn clear_missing_field_prompt(&self) {}
    fn is_live_overlay_present(&self) -> bool {
        false
    }
    fn poll_missing_field_activity(&self, _request_id: &str) -> Option<(bool, u64)> {
        None
    }
    fn publish_awaiting_user_input_heartbeat(
        &self,
        _target_app: &str,
        _label: &str,
        _remaining_secs: u64,
    ) {
    }
    fn sweep_cua_media_and_sessions(
        &self,
        _root: &Path,
        _global: bool,
        _policy: &crate::domain::types::cua_media_sweeper_types::CuaMediaSweepPolicy,
    ) -> crate::domain::types::cua_media_sweeper_types::CuaMediaSweepReport {
        crate::domain::types::cua_media_sweeper_types::CuaMediaSweepReport::default()
    }
    fn create_ffmpeg_media_engine(&self, root: &Path) -> Arc<dyn IFfmpegMediaEngine>;
    fn open_bot_roster_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn IBotRosterStore>;
    fn open_studio_project_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::IStudioProjectStore>;
    fn open_project_context_bridge(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::IProjectContextBridge>;
    fn open_cua_session_persistence(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::ICuaSessionPersistence>;
    fn open_workspace_blackboard(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn IWorkspaceBlackboard>;
    fn open_autopilot_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn IAutopilotStore>;
    fn open_executive_directive_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::IExecutiveDirectiveStore>;
    fn open_context_pool_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn IBotContextPoolStore>;
    fn open_looping_engineer_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::ILoopingEngineerStore>;
    fn open_tenant_stream_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::ITenantStreamStore>;
    fn open_work_ledger_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::IWorkLedgerStore>;
    fn create_in_memory_work_ledger_store(
        &self,
    ) -> Arc<dyn crate::domain::interfaces::IWorkLedgerStore>;
    fn create_worker_pool_discovery(
        &self,
        root: &Path,
        max_llm_bots: usize,
    ) -> Arc<dyn crate::domain::interfaces::IWorkerPoolDiscovery>;
    fn create_default_work_runners(
        &self,
        root: &Path,
    ) -> Vec<Arc<dyn crate::domain::interfaces::IWorkRunner>>;
    fn create_docs_grounder(&self, root: &Path) -> Arc<dyn IDocsGrounder>;
    fn create_codex_account_store(&self) -> Arc<dyn ICodexAccountStore>;
    fn create_xai_account_store(&self) -> Arc<dyn IXaiAccountStore>;
    fn create_xai_native_client(&self) -> Option<Arc<dyn IXaiNativeClient>> {
        None
    }
    fn create_key_health_store(&self) -> Arc<dyn crate::domain::interfaces::IKeyHealthStore>;
    fn create_scripted_provider(&self, steps: Vec<ScriptedStepSpec>) -> Arc<dyn IScriptedProvider>;

    fn acquire_cross_process_desktop_lease(&self, _owner_agent_id: &str, _scope_key: &str, _lease_token: &str, _fencing_epoch: u64, _ttl_ms: u64) -> Result<crate::domain::types::cua_lease_types::CrossProcessDesktopLease, String> {
        Err("cross_process_lease_unavailable".to_string())
    }
    fn validate_cross_process_desktop_lease(&self, _owner_agent_id: &str) -> Result<(), crate::domain::types::cua_lease_types::CrossProcessDesktopLease> {
        Ok(())
    }
    fn release_cross_process_desktop_lease(&self, _owner_agent_id: &str, _lease_token: Option<&str>) -> bool {
        false
    }
    fn inspect_cross_process_desktop_lease(&self) -> Option<crate::domain::types::cua_lease_types::CrossProcessDesktopLease> {
        None
    }
}

static CORE_RUNTIME: OnceLock<Arc<dyn ICoreRuntime>> = OnceLock::new();

/// Registers the process-wide `ICoreRuntime` implementation from a Composition Root.
pub fn register_core_runtime(runtime: Arc<dyn ICoreRuntime>) {
    let _ = CORE_RUNTIME.set(runtime);
}

/// Returns the registered `ICoreRuntime` if initialized.
pub fn try_core_runtime() -> Option<Arc<dyn ICoreRuntime>> {
    CORE_RUNTIME.get().cloned()
}

/// Returns the registered `ICoreRuntime`, panicking with a clear message if no Composition Root initialized it.
pub fn core_runtime() -> Arc<dyn ICoreRuntime> {
    CORE_RUNTIME
        .get()
        .cloned()
        .expect("ICoreRuntime not registered: call heav3ns_micro::ensure_core_runtime() from composition root")
}
