// [LAYER: INFRASTRUCTURE]
//! Concrete `ICoreRuntime` adapter bridging `src/domain/interfaces/runtime_port` to concrete
//! infrastructure implementations (`vfs_store`, `workspace_cas`, `http_provider`, `fs_tools`,
//! `search_tools`, `shell_runner`, `pricing_updater`, `workspace_index`, `joy_ci_gate`, etc.).

use crate::domain::interfaces::runtime_port::{ICoreRuntime, ScriptedStepSpec};
use crate::domain::interfaces::{
    BoxFuture, IActionEventJournal, IBehavioralKnowledgeStore, ICiGateRunner, ICodexAccountStore,
    IJoyEngine, ILlmProvider, IModelPricingRegistry, IScriptedProvider, ISessionPersistence,
    ISessionVfs, IStorageDrManager, ITransactionJournal, IWorkspaceHygieneSweeper,
    IWorkspaceProfileLoader, IWorkspaceSnapshotCas, IXaiAccountStore, MemoryPersistenceCallback,
};
use crate::domain::profiles::AgentProfile;
use crate::domain::types::model_catalog::ModelPricingCatalog;
use crate::domain::types::provider_registry::WireDialect;
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::sandbox_container_types::PaddedRoomPolicy;
use crate::domain::types::skill_types::{SkillManifest, WorkspacePromptFacts};
use crate::infrastructure::action_event_journal::FileActionEventJournal;
use crate::infrastructure::behavioral_store::BehavioralKnowledgeStore;
use crate::infrastructure::storage_dr::SovereignDrManager;
use crate::infrastructure::codex_oauth::CodexAccountStore;
use crate::infrastructure::xai_oauth::XaiAccountStore;
use crate::infrastructure::fs_tools::dispatch_fs_tool_cancellable;
use crate::infrastructure::http_provider::{
    probe_local_ollama_model, probe_local_ollama_models, probe_local_ollama_models_with_refresh,
    probe_openai_compatible_models_with_refresh, HttpProvider,
};
use crate::infrastructure::joy_ci_gate::JoyCiGateRunner;
use crate::infrastructure::joy_engine_adapter::shared_joy_engine;
use crate::infrastructure::keychain_store::{load_or_create_keychain_master_key, load_sealed_env_backup, load_sealed_keychain, read_claim_drop_folder_files, read_os_csprng_bytes, read_secret_file_for_blind_ingest, save_sealed_env_backup, save_sealed_keychain, shred_and_remove_file, stage_ephemeral_0600_upload_file, write_secret_file_atomic_0600};
use crate::infrastructure::padded_room_fs::{active_os_sandbox_backend, execute_shell_command_in_padded_room, execute_shell_command_in_padded_room_with_secrets, padded_room_disk_bytes, purge_padded_room_scratch, write_quarantine_manifest};
use crate::infrastructure::pricing_updater::global_pricing_registry;
use crate::infrastructure::scripted_provider::{ProviderStep, ScriptedProvider};
use crate::infrastructure::search_tools::{extract_workspace_symbols, resolve_workspace_path};
use crate::infrastructure::shell_runner::{
    execute_shell_command, execute_shell_command_sandboxed,
};
use crate::infrastructure::transaction_journal::TransactionJournal;
use crate::infrastructure::vfs_store::{
    workspace_revision, FileSessionPersistence, SessionVfs, SkillsIngestor, WorkspacePromptProbe,
};
use crate::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use crate::infrastructure::workspace_index;
use crate::infrastructure::workspace_sweeper::WorkspaceHygieneSweeper;
use crate::plumbing::seatbelt_profile::SeatbeltSandboxMode;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Default, Clone, Copy)]
pub struct ConcreteCoreRuntime;

impl ICoreRuntime for ConcreteCoreRuntime {
    fn workspace_revision(&self, root: &Path) -> String {
        workspace_revision(root)
    }

    fn probe_workspace_cached(&self, root: &Path) -> WorkspacePromptFacts {
        WorkspacePromptProbe::probe_cached(root)
    }

    fn discover_skills(&self, root: &Path) -> Vec<SkillManifest> {
        SkillsIngestor::discover(root)
    }

    fn read_drop_vault_files(&self, root: &Path) -> Vec<(String, String)> {
        SkillsIngestor::read_drop_vault_files(root)
    }

    fn inspect_workspace_image(&self, root: &Path, rel_path: &str) -> Result<Value, String> {
        SkillsIngestor::inspect_workspace_image(root, rel_path)
    }

    fn resolve_workspace_path(&self, cwd: &Path, raw: &str) -> PathBuf {
        resolve_workspace_path(cwd, raw)
    }

    fn extract_workspace_symbols(
        &self,
        target: &Path,
        cwd: &Path,
        query: &str,
        kind_filter: Option<&str>,
        limit: usize,
    ) -> Vec<Value> {
        extract_workspace_symbols(target, cwd, query, kind_filter, limit)
    }

    fn is_workspace_index_fresh_on_disk(&self, root: &Path) -> bool {
        workspace_index::is_workspace_index_fresh_on_disk(root)
    }

    fn is_workspace_index_fresh_if_cached(&self, root: &Path) -> bool {
        workspace_index::is_workspace_index_fresh_if_cached(root)
    }

    fn is_workspace_contents_fresh_on_disk(&self, root: &Path) -> bool {
        workspace_index::is_workspace_contents_fresh_on_disk(root)
    }

    fn warm_workspace_index(&self, root: &Path) {
        let _ = workspace_index::get_or_build_workspace_index(root, None);
    }

    fn invalidate_all_workspace_caches(&self) {
        workspace_index::invalidate_all_workspace_caches();
    }

    fn dispatch_fs_tool_cancellable(
        &self,
        canonical: &str,
        args: &Map<String, Value>,
        cwd: &Path,
        journal: &Mutex<Box<dyn ITransactionJournal>>,
        cancel: Option<&CancellationToken>,
    ) -> Result<(Value, bool), String> {
        dispatch_fs_tool_cancellable(canonical, args, cwd, journal, cancel)
    }

    fn execute_shell_command_sandboxed<'a>(
        &'a self,
        cmd_str: &'a str,
        cwd: &'a Path,
        timeout_ms: u64,
        sandbox_mode: SeatbeltSandboxMode,
        cancel_token: Option<&'a CancellationToken>,
    ) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(execute_shell_command_sandboxed(
            cmd_str,
            cwd,
            timeout_ms,
            sandbox_mode,
            cancel_token,
        ))
    }

    fn execute_shell_command<'a>(
        &'a self,
        cmd_str: &'a str,
        cwd: &'a Path,
        timeout_ms: u64,
        cancel_token: Option<&'a CancellationToken>,
    ) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(execute_shell_command(cmd_str, cwd, timeout_ms, cancel_token))
    }

    fn execute_shell_command_in_padded_room<'a>(
        &'a self,
        cmd_str: &'a str,
        workspace_root: &'a Path,
        cwd: &'a Path,
        timeout_ms: u64,
        policy: &'a PaddedRoomPolicy,
        cancel_token: Option<&'a CancellationToken>,
    ) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(execute_shell_command_in_padded_room(
            cmd_str,
            workspace_root,
            cwd,
            timeout_ms,
            policy,
            cancel_token,
        ))
    }

    fn execute_shell_command_in_padded_room_with_secrets<'a>(
        &'a self,
        cmd_str: &'a str,
        workspace_root: &'a Path,
        cwd: &'a Path,
        timeout_ms: u64,
        policy: &'a PaddedRoomPolicy,
        injected_env: &'a [(String, String)],
        cancel_token: Option<&'a CancellationToken>,
    ) -> BoxFuture<'a, Result<(Value, bool), String>> {
        Box::pin(execute_shell_command_in_padded_room_with_secrets(
            cmd_str,
            workspace_root,
            cwd,
            timeout_ms,
            policy,
            injected_env,
            cancel_token,
        ))
    }

    fn record_padded_room_quarantine_manifest(
        &self,
        workspace_root: &Path,
        policy: &PaddedRoomPolicy,
        reason: &str,
        safe_alternative: &str,
    ) {
        write_quarantine_manifest(workspace_root, policy, reason, safe_alternative);
    }

    fn purge_padded_room_scratch(&self, workspace_root: &Path, bot_id: &str) -> Result<u64, String> {
        purge_padded_room_scratch(workspace_root, bot_id)
    }

    fn padded_room_disk_bytes(&self, workspace_root: &Path, bot_id: &str) -> u64 {
        padded_room_disk_bytes(workspace_root, bot_id)
    }

    fn active_sandbox_backend(&self) -> &'static str {
        active_os_sandbox_backend()
    }

    fn stage_ephemeral_0600_upload_file(
        &self,
        workspace_root: &Path,
        bot_id: &str,
        filename: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, String> {
        stage_ephemeral_0600_upload_file(workspace_root, bot_id, filename, bytes)
    }

    fn shred_and_remove_file(&self, path: &Path) {
        shred_and_remove_file(path);
    }

    fn csprng_bytes(&self, len: usize) -> Vec<u8> {
        read_os_csprng_bytes(len)
    }

    fn load_or_create_keychain_master_key(
        &self,
        workspace_root: &Path,
    ) -> Result<([u8; 32], String), String> {
        load_or_create_keychain_master_key(workspace_root)
    }

    fn load_sealed_keychain(&self, workspace_root: &Path) -> Option<String> {
        load_sealed_keychain(workspace_root)
    }

    fn save_sealed_keychain(&self, workspace_root: &Path, json: &str) -> Result<(), String> {
        save_sealed_keychain(workspace_root, json)
    }

    fn read_secret_file_for_blind_ingest(&self, path: &Path) -> Result<String, String> {
        read_secret_file_for_blind_ingest(path)
    }

    fn write_secret_file_atomic_0600(&self, path: &Path, content: &str) -> Result<(), String> {
        write_secret_file_atomic_0600(path, content)
    }

    fn save_sealed_env_backup(
        &self,
        workspace_root: &Path,
        backup_id: &str,
        envelope_json: &str,
    ) -> Result<(), String> {
        save_sealed_env_backup(workspace_root, backup_id, envelope_json)
    }

    fn load_sealed_env_backup(&self, workspace_root: &Path, backup_id: &str) -> Option<String> {
        load_sealed_env_backup(workspace_root, backup_id)
    }

    fn read_claim_drop_folder_files(
        &self,
        folder_path: &Path,
        max_files: usize,
        max_bytes_per_file: usize,
    ) -> Result<Vec<(String, Vec<u8>)>, String> {
        read_claim_drop_folder_files(folder_path, max_files, max_bytes_per_file)
    }

    fn probe_local_ollama_model(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(probe_local_ollama_model())
    }

    fn probe_local_ollama_models(&self) -> BoxFuture<'_, Vec<String>> {
        Box::pin(probe_local_ollama_models())
    }

    fn probe_local_ollama_models_with_refresh(
        &self,
        force_refresh: bool,
    ) -> BoxFuture<'_, Vec<String>> {
        Box::pin(probe_local_ollama_models_with_refresh(force_refresh))
    }

    fn probe_openai_compatible_models_with_refresh<'a>(
        &'a self,
        endpoint: &'a str,
        api_key: Option<&'a str>,
        timeout_ms: u64,
        force_refresh: bool,
    ) -> BoxFuture<'a, Vec<String>> {
        Box::pin(probe_openai_compatible_models_with_refresh(
            endpoint,
            api_key,
            timeout_ms,
            force_refresh,
        ))
    }

    fn create_http_provider(
        &self,
        provider_id: String,
        endpoint: String,
        api_key: Option<String>,
        timeout_ms: u64,
        wire_dialect: Option<WireDialect>,
        explicit_wire_override: bool,
    ) -> Arc<dyn ILlmProvider> {
        let mut http = HttpProvider::new(provider_id, endpoint, api_key, timeout_ms);
        if let Some(d) = wire_dialect {
            http = http.with_wire_dialect(d);
        }
        if explicit_wire_override {
            http = http.with_explicit_wire_override(true);
        }
        Arc::new(http)
    }

    fn pricing_snapshot_catalog(&self) -> ModelPricingCatalog {
        global_pricing_registry().snapshot_catalog()
    }

    fn pricing_ensure_fresh_background(&self) {
        global_pricing_registry().ensure_fresh_background();
    }

    fn pricing_refresh_now(&self) -> BoxFuture<'_, Result<ModelPricingCatalog, String>> {
        Box::pin(async { global_pricing_registry().refresh_now().await })
    }

    fn save_session_jsonl(&self, path: &Path, payload: &str) -> Result<bool, String> {
        FileSessionPersistence.save_jsonl(path, payload)
    }

    fn load_session_jsonl(&self, path: &Path) -> Result<String, String> {
        FileSessionPersistence.load_jsonl(path)
    }

    fn create_session_vfs(&self) -> Box<dyn ISessionVfs> {
        Box::new(SessionVfs::new())
    }

    fn create_workspace_cas(&self, root: &Path) -> Box<dyn IWorkspaceSnapshotCas> {
        Box::new(WorkspaceSnapshotCas::open(root))
    }

    fn create_transaction_journal(&self) -> Box<dyn ITransactionJournal> {
        Box::new(TransactionJournal::new())
    }

    fn create_behavioral_store(
        &self,
        sink: Option<MemoryPersistenceCallback>,
    ) -> Box<dyn IBehavioralKnowledgeStore> {
        Box::new(BehavioralKnowledgeStore::new(sink))
    }

    fn create_ci_gate_runner(&self) -> Arc<dyn ICiGateRunner> {
        Arc::new(JoyCiGateRunner)
    }

    fn load_workspace_profiles(&self, root: &Path) -> Vec<AgentProfile> {
        JoyCiGateRunner.load_workspace_profiles(root)
    }

    fn workspace_runtime_dir(&self, root: &Path) -> std::path::PathBuf {
        crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(root)
    }

    fn shared_joy_engine(&self) -> Arc<dyn IJoyEngine> {
        shared_joy_engine()
    }

    fn create_hygiene_sweeper(&self) -> Arc<dyn IWorkspaceHygieneSweeper> {
        Arc::new(WorkspaceHygieneSweeper::new())
    }

    fn create_action_event_journal(&self, root: &Path) -> Arc<dyn IActionEventJournal> {
        Arc::new(FileActionEventJournal::open_for_workspace(root))
    }

    fn create_storage_dr_manager(&self, root: &Path) -> Arc<dyn IStorageDrManager> {
        Arc::new(SovereignDrManager::open_for_workspace(root))
    }

    fn secret_vault(&self) -> Arc<dyn crate::domain::interfaces::ISecretVault> {
        Arc::new(crate::infrastructure::secret_vault::OsSecretVault::default())
    }

    fn create_in_memory_job_queue(&self) -> Arc<dyn crate::domain::interfaces::IJobQueue> {
        Arc::new(crate::infrastructure::broccoli_queue::BroccoliJobQueue::in_memory(
            crate::domain::types::queue_types::QueuePolicy::default(),
        ))
    }

    fn open_job_queue(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::IJobQueue> {
        Arc::new(
            crate::infrastructure::broccoli_queue::BroccoliJobQueue::open_for_workspace(
                crate::domain::types::queue_types::QueuePolicy::default(),
                root,
                dr,
            ),
        )
    }

    fn create_desktop_bridge(&self) -> Arc<dyn crate::domain::interfaces::IDesktopBridge> {
        Arc::new(crate::infrastructure::desktop_bridge::HostDesktopBridge::new())
    }

    fn create_local_os_desktop_bridge(
        &self,
        root: &Path,
        media: Option<Arc<dyn crate::domain::interfaces::IFfmpegMediaEngine>>,
    ) -> Arc<dyn crate::domain::interfaces::IDesktopBridge> {
        Arc::new(
            crate::infrastructure::os_desktop_driver::OsNativeDesktopBridge::with_workspace_root(
                media, root,
            ),
        )
    }

    fn create_browser_bridge(
        &self,
        root: &Path,
    ) -> Option<Arc<dyn crate::domain::interfaces::IBrowserBridge>> {
        Some(Arc::new(crate::infrastructure::chrome_cdp_bridge::ChromeCdpBrowserBridge::shared(root)))
    }

    fn publish_cua_gui_session_state(&self, active: bool, agent_id: &str, agent_name: &str, title: &str) {
        crate::infrastructure::cua_live_presence::publish_cua_session_state(active, agent_id, agent_name, title);
    }

    fn publish_cua_guard_presence(&self, phase: &str, action_kind: &str, title: &str, detail: &str, focus_trap: Option<crate::plumbing::cua_focus_trap::FocusTrapState>, session_badge: Option<&str>) {
        crate::infrastructure::cua_live_presence::publish_cua_presence_event(crate::infrastructure::cua_live_presence::CuaPresenceUpdate { phase: phase.into(), target_app: "Desktop".into(), action_kind: action_kind.into(), action_title: title.into(), action_detail: detail.into(), focus_trap, session_context_badge: session_badge.map(str::to_string), ..Default::default() });
    }

    fn load_form_knowledge_fact(
        &self,
        root: &Path,
        domain: &str,
        canonical_key: &str,
    ) -> Option<crate::domain::types::cua_form_types::StoredFormFact> {
        crate::infrastructure::form_knowledge_store::load_form_knowledge_fact(
            root,
            domain,
            canonical_key,
        )
    }

    fn save_form_knowledge_fact(
        &self,
        root: &Path,
        fact: &crate::domain::types::cua_form_types::StoredFormFact,
        global_scope: bool,
    ) -> Result<(), String> {
        crate::infrastructure::form_knowledge_store::save_form_knowledge_fact(
            root,
            fact,
            global_scope,
        )
    }

    fn list_form_knowledge_facts(
        &self,
        root: &Path,
    ) -> Vec<crate::domain::types::cua_form_types::StoredFormFact> {
        crate::infrastructure::form_knowledge_store::list_form_knowledge_facts(root)
    }

    fn publish_missing_field_prompt(
        &self,
        prompt: &crate::domain::types::cua_form_types::MissingFieldPromptRequest,
    ) -> Result<(), String> {
        crate::infrastructure::cua_live_presence::publish_missing_field_prompt(prompt)
    }

    fn write_missing_field_reply(
        &self,
        reply: &crate::domain::types::cua_form_types::MissingFieldPromptReply,
    ) -> Result<(), String> {
        crate::infrastructure::cua_live_presence::write_missing_field_reply(reply)
    }

    fn poll_missing_field_reply(
        &self,
        request_id: &str,
    ) -> Option<crate::domain::types::cua_form_types::MissingFieldPromptReply> {
        crate::infrastructure::cua_live_presence::poll_missing_field_reply(request_id)
    }

    fn read_active_missing_field_prompt(
        &self,
    ) -> Option<crate::domain::types::cua_form_types::MissingFieldPromptRequest> {
        crate::infrastructure::cua_live_presence::read_active_missing_field_prompt()
    }

    fn clear_missing_field_prompt(&self) {
        crate::infrastructure::cua_live_presence::clear_missing_field_prompt();
    }

    fn is_live_overlay_present(&self) -> bool {
        crate::infrastructure::cua_live_presence::is_live_overlay_present()
    }

    fn poll_missing_field_activity(&self, request_id: &str) -> Option<(bool, u64)> {
        crate::infrastructure::cua_live_presence::poll_missing_field_activity(request_id)
    }

    fn publish_awaiting_user_input_heartbeat(
        &self,
        target_app: &str,
        label: &str,
        remaining_secs: u64,
    ) {
        crate::infrastructure::cua_live_presence::publish_awaiting_user_input_heartbeat(
            target_app,
            label,
            remaining_secs,
        );
    }

    fn sweep_cua_media_and_sessions(
        &self,
        root: &Path,
        global: bool,
        policy: &crate::domain::types::cua_media_sweeper_types::CuaMediaSweepPolicy,
    ) -> crate::domain::types::cua_media_sweeper_types::CuaMediaSweepReport {
        if global {
            crate::infrastructure::cua_media_sweeper::sweep_global_cua_media_and_sessions(policy)
        } else {
            crate::infrastructure::cua_media_sweeper::sweep_workspace_cua_media_and_sessions(
                root, policy,
            )
        }
    }

    fn create_ffmpeg_media_engine(
        &self,
        root: &Path,
    ) -> Arc<dyn crate::domain::interfaces::IFfmpegMediaEngine> {
        Arc::new(crate::infrastructure::ffmpeg_media::FfmpegMediaEngine::open_for_workspace(root))
    }

    fn open_bot_roster_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::IBotRosterStore> {
        Arc::new(crate::infrastructure::bot_roster_store::BotRosterStore::open_for_workspace(
            root, dr,
        ))
    }

    fn open_studio_project_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::IStudioProjectStore> {
        Arc::new(
            crate::infrastructure::studio_project_store::StudioProjectStore::open_for_workspace(
                root, dr,
            ),
        )
    }

    fn open_project_context_bridge(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::IProjectContextBridge> {
        Arc::new(
            crate::infrastructure::project_context_bridge::FileProjectContextBridge::open_for_workspace(
                root, dr,
            ),
        )
    }

    fn open_cua_session_persistence(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::ICuaSessionPersistence> {
        Arc::new(
            crate::infrastructure::cua_session_store::FileCuaSessionPersistence::open_for_workspace(
                root, dr,
            ),
        )
    }

    fn open_workspace_blackboard(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::IWorkspaceBlackboard> {
        Arc::new(
            crate::infrastructure::blackboard_store::FileWorkspaceBlackboard::open_for_workspace(
                root, dr,
            ),
        )
    }

    fn open_autopilot_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::IAutopilotStore> {
        Arc::new(
            crate::infrastructure::autopilot_store::FileAutopilotStore::open_for_workspace(
                root, dr,
            ),
        )
    }

    fn open_executive_directive_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::IExecutiveDirectiveStore> {
        Arc::new(
            crate::infrastructure::executive_directive_store::FileExecutiveDirectiveStore::open_for_workspace(
                root, dr,
            ),
        )
    }

    fn open_context_pool_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::IBotContextPoolStore> {
        Arc::new(
            crate::infrastructure::context_pool_store::BotContextPoolStore::open_for_workspace(
                root, dr,
            ),
        )
    }

    fn open_looping_engineer_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::ILoopingEngineerStore> {
        Arc::new(
            crate::infrastructure::looping_store::FileLoopingEngineerStore::open_for_workspace(
                root, dr,
            ),
        )
    }

    fn open_tenant_stream_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::ITenantStreamStore> {
        Arc::new(
            crate::infrastructure::tenant_stream_store::FileTenantStreamStore::open_for_workspace(
                root, dr,
            ),
        )
    }

    fn open_work_ledger_store(
        &self,
        root: &Path,
        dr: Option<Arc<dyn IStorageDrManager>>,
    ) -> Arc<dyn crate::domain::interfaces::IWorkLedgerStore> {
        Arc::new(
            crate::infrastructure::work_ledger_store::FileWorkLedgerStore::open_for_workspace(
                root, dr,
            ),
        )
    }

    fn create_in_memory_work_ledger_store(
        &self,
    ) -> Arc<dyn crate::domain::interfaces::IWorkLedgerStore> {
        Arc::new(crate::infrastructure::work_ledger_store::InMemoryWorkLedgerStore::new())
    }

    fn create_worker_pool_discovery(
        &self,
        root: &Path,
        max_llm_bots: usize,
    ) -> Arc<dyn crate::domain::interfaces::IWorkerPoolDiscovery> {
        Arc::new(
            crate::infrastructure::work_runners::LocalWorkerPoolDiscovery::new(
                root.to_path_buf(),
                max_llm_bots,
            ),
        )
    }

    fn create_default_work_runners(
        &self,
        root: &Path,
    ) -> Vec<Arc<dyn crate::domain::interfaces::IWorkRunner>> {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2);
        vec![
            Arc::new(
                crate::infrastructure::work_runners::LocalProcessRunner::new(
                    "worker:local-process",
                    root.to_path_buf(),
                    (cores / 2).clamp(1, 8),
                ),
            ),
            Arc::new(
                crate::infrastructure::work_runners::DeterministicTransformRunner::new(
                    "worker:deterministic-transform",
                    cores.clamp(1, 16),
                ),
            ),
            Arc::new(
                crate::infrastructure::work_runners::ExternalHttpRunner::new(
                    "worker:external-api",
                    6,
                ),
            ),
        ]
    }

    fn create_docs_grounder(&self, root: &Path) -> Arc<dyn crate::domain::interfaces::IDocsGrounder> {
        Arc::new(crate::infrastructure::docs_grounder_adapter::WorkspaceDocsGrounder::new(root))
    }
    fn create_codex_account_store(&self) -> Arc<dyn ICodexAccountStore> {
        Arc::new(CodexAccountStore::default_store())
    }
    fn create_xai_account_store(&self) -> Arc<dyn IXaiAccountStore> {
        Arc::new(XaiAccountStore::default_store())
    }
    fn create_xai_native_client(&self) -> Option<Arc<dyn crate::domain::interfaces::IXaiNativeClient>> {
        Some(Arc::new(crate::infrastructure::xai_native_client::XaiNativeClient::new()))
    }
    fn create_key_health_store(&self) -> Arc<dyn crate::domain::interfaces::IKeyHealthStore> {
        Arc::new(crate::infrastructure::key_health_store::KeyHealthStore::default_store())
    }
    fn create_scripted_provider(&self, steps: Vec<ScriptedStepSpec>) -> Arc<dyn IScriptedProvider> {
        let mapped: Vec<ProviderStep> = steps
            .into_iter()
            .map(|s| match s {
                ScriptedStepSpec::Text(t) => ProviderStep::text(t),
                ScriptedStepSpec::ToolCall { call_id, name, args, content } => ProviderStep::tool_call(&call_id, &name, args, content),
                ScriptedStepSpec::HttpError { status, message } => ProviderStep::http_error(status, message),
                ScriptedStepSpec::WaitForAbort => ProviderStep::WaitForAbort,
            })
            .collect();
        ScriptedProvider::new(mapped)
    }
    fn acquire_cross_process_desktop_lease(&self, owner: &str, scope: &str, tok: &str, ep: u64, ttl: u64) -> Result<crate::domain::types::cua_lease_types::CrossProcessDesktopLease, String> {
        crate::infrastructure::cua_cross_process_lease::acquire_cross_process_desktop_lease(owner, scope, tok, ep, ttl)
    }
    fn validate_cross_process_desktop_lease(&self, owner: &str) -> Result<(), crate::domain::types::cua_lease_types::CrossProcessDesktopLease> {
        crate::infrastructure::cua_cross_process_lease::validate_cross_process_desktop_lease(owner)
    }
    fn release_cross_process_desktop_lease(&self, owner: &str, tok: Option<&str>) -> bool {
        crate::infrastructure::cua_cross_process_lease::release_cross_process_desktop_lease(owner, tok)
    }
    fn inspect_cross_process_desktop_lease(&self) -> Option<crate::domain::types::cua_lease_types::CrossProcessDesktopLease> {
        crate::infrastructure::cua_cross_process_lease::inspect_cross_process_desktop_lease()
    }
    fn flush_joy_persistence_queue(&self) -> Result<(), String> {
        if crate::infrastructure::joy_engine_adapter::flush_joy_persistence_queue() {
            Ok(())
        } else {
            Err("joy persistence queue flush failed".to_string())
        }
    }
}

pub fn shared_core_runtime() -> Arc<dyn ICoreRuntime> {
    static INSTANCE: OnceLock<Arc<dyn ICoreRuntime>> = OnceLock::new();
    Arc::clone(INSTANCE.get_or_init(|| Arc::new(ConcreteCoreRuntime)))
}
