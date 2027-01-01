// [LAYER: INFRASTRUCTURE]
pub mod action_event_journal;
pub(crate) mod action_event_journal_codec;
pub mod autopilot_store;
pub mod behavioral_store;
pub mod blackboard_store;
pub mod bot_roster_store;
pub mod broccoli_queue;
pub(crate) mod broccoli_queue_ops;
pub(crate) mod broccoli_queue_state;
pub(crate) mod broccoli_queue_wal;
pub mod browser_downloads;
pub(crate) mod chrome_cdp_a11y;
pub mod chrome_cdp_bridge;
#[cfg(test)]
pub mod chrome_cdp_bridge_tests;
pub mod chrome_cdp_broker;
pub mod chrome_cdp_broker_client;
#[cfg(test)]
pub mod chrome_cdp_broker_tests;
pub(crate) mod chrome_cdp_input;
pub(crate) mod chrome_cdp_keeper;
#[cfg(test)]
pub mod chrome_cdp_pass3_tests;
pub(crate) mod chrome_cdp_presence;
#[cfg(test)]
pub mod chrome_cdp_resilience_tests;
pub(crate) mod chrome_cdp_session_pool;
pub(crate) mod chrome_cdp_surface;
pub(crate) mod chrome_cdp_tab_ops;
pub(crate) mod chrome_cdp_transport;
pub(crate) mod chrome_cdp_ws;
#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
pub(crate) mod chrome_macos_a11y;
#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
pub(crate) mod chrome_macos_fallback;
#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
pub(crate) mod chrome_macos_fallback_actions;
#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
pub(crate) mod chrome_macos_fallback_helpers;
pub(crate) mod chrome_outcome_verifier;
pub mod codex_oauth;
pub mod codex_oauth_http;
pub(crate) mod confined_fs_core;
pub mod confined_fs_openat;
#[cfg(test)]
pub mod codex_oauth_tests;
pub mod context_pool_store;
pub mod core_runtime_adapter;
pub(crate) mod cua_cross_process_lease;
pub mod cua_drivers;
pub mod cua_live_presence;
pub mod cua_media_sweeper;
pub mod cua_session_store;
pub mod desktop_bridge;
pub mod docs_grounder_adapter;
pub mod work_ledger_store;
pub mod executive_directive_store;
pub mod ffmpeg_media;
pub mod form_knowledge_store;
pub mod fs_tools;
pub(crate) mod fs_tools_write;
pub mod http_provider;
pub(crate) mod http_provider_helpers;
pub(crate) mod http_provider_stream;
#[cfg(test)]
pub mod http_provider_tests;
pub mod interop_transport;
pub mod joy_ci_gate;
pub mod joy_engine_adapter;
pub mod key_health_store;
pub mod keychain_store;
pub mod looping_store;
#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
pub(crate) mod macos_ax_native;
#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
pub(crate) mod macos_input_native;
#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
pub mod macos_tcc_and_cgevent;
pub(crate) mod macos_subprocess_guard;
#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
pub mod macos_desktop_ops;
#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
pub mod macos_window_capture;
pub mod meowacc_auth;
pub(crate) mod meowacc_auth_http;
#[cfg(test)]
pub mod meowacc_auth_tests;
pub mod meowacc_chess;
pub mod os_desktop_driver;
pub mod padded_room_fs;
pub mod pricing_updater;
pub(crate) mod probe_cache;
pub mod project_runner;
pub(crate) mod project_runner_discovery;
pub(crate) mod project_runner_ops;
pub(crate) mod project_runner_process;
pub(crate) mod project_runner_static;
#[cfg(test)]
pub mod project_runner_tests;
pub(crate) mod reasoning_shaper;
pub(crate) mod response_json_parsers;
pub mod scripted_provider;
pub mod search_tools;
pub mod secret_vault;
pub mod shell_runner;
pub mod sovereign_telemetry_bridge;
pub mod sovereign_telemetry_bucket_sync;
pub mod sse_and_response_parsers;
pub(crate) mod sse_parsers_gemini;
pub mod ssrf_http;
pub mod storage_dr;
pub mod studio_project_store;
pub mod project_bridge_reconciler;
pub mod project_context_bridge;
pub mod user_deliverables_dir;
pub mod telemetry_shipper;
pub(crate) mod telemetry_shipper_spool;
#[cfg(test)]
pub mod telemetry_shipper_tests;
pub mod tenant_stream_store;
pub mod transaction_journal;
pub mod vfs_store;
pub mod vfs_store_commit;
pub mod wire_dialects;
pub(crate) mod wire_dialects_anthropic;
pub mod work_runners;
pub mod workspace_cas;
pub mod workspace_cas_codec;
pub mod workspace_cas_codec_io;
pub(crate) mod workspace_cas_ops;
pub mod workspace_cas_prune;
pub mod workspace_cas_storage;
pub mod workspace_cas_storage_gc;
pub mod workspace_cas_storage_lock;
pub mod workspace_cas_tx;
pub mod workspace_fs_confined;
pub(crate) mod workspace_fs_confined_ops;
pub mod workspace_index;
pub mod workspace_restore_journal;
pub mod workspace_restore_tx;
pub mod workspace_state_dir;
pub mod workspace_sweeper;
pub(crate) mod workspace_sweeper_ops;
pub(crate) mod workspace_sweeper_surgical;
pub mod xai_native_client;
pub(crate) mod xai_native_media;
pub mod xai_oauth;
pub(crate) mod xai_oauth_extras;
pub mod xai_oauth_http;

pub use crate::infrastructure::action_event_journal::FileActionEventJournal;
pub use crate::infrastructure::autopilot_store::FileAutopilotStore;
pub use crate::infrastructure::blackboard_store::FileWorkspaceBlackboard;
pub use crate::infrastructure::bot_roster_store::BotRosterStore;
pub use crate::infrastructure::broccoli_queue::BroccoliJobQueue;
pub use crate::infrastructure::chrome_cdp_bridge::{discover_chrome_cdp_ws_url, ChromeCdpBrowserBridge};
pub use crate::infrastructure::desktop_bridge::HostDesktopBridge;
pub use crate::infrastructure::docs_grounder_adapter::WorkspaceDocsGrounder;
pub use crate::infrastructure::executive_directive_store::FileExecutiveDirectiveStore;
pub use crate::infrastructure::ffmpeg_media::FfmpegMediaEngine;
pub use crate::infrastructure::os_desktop_driver::{
    probe_os_desktop_capabilities, OsNativeDesktopBridge,
};
pub use crate::infrastructure::secret_vault::{OsSecretVault, KEYCHAIN_SERVICE_NAME, VAULT_REF_PREFIX};
pub use crate::infrastructure::storage_dr::SovereignDrManager;
pub use crate::infrastructure::studio_project_store::StudioProjectStore;
pub use crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir;
pub use crate::infrastructure::behavioral_store::BehavioralKnowledgeStore;
pub use crate::infrastructure::codex_oauth::{CodexAccountStore, CHATGPT_CODEX_BASE_URL};
pub use crate::infrastructure::xai_native_client::XaiNativeClient;
pub use crate::infrastructure::xai_oauth::XaiAccountStore;
pub use crate::infrastructure::xai_oauth_http::XAI_CLI_BASE_URL;
pub use crate::infrastructure::fs_tools::dispatch_fs_tool;
pub use crate::infrastructure::http_provider::{
    parse_sse_stream, probe_local_ollama_model, probe_local_ollama_models,
    probe_local_ollama_models_with_refresh, probe_ollama_tags_url_cached,
    probe_openai_compatible_models, probe_openai_compatible_models_with_refresh, HttpProvider,
};
pub use crate::infrastructure::interop_transport::{
    bind_loopback_tcp_control, configure_tcp_control_stream, ControlSocketPolicy,
    HctlStreamTransport, InMemoryRingTransport, StreamJsonlTransport,
};
#[cfg(unix)]
pub use crate::infrastructure::interop_transport::{
    bind_unix_control_socket, configure_unix_control_stream,
};
pub use crate::infrastructure::joy_ci_gate::JoyCiGateRunner;
pub use crate::infrastructure::joy_engine_adapter::{
    build_joy_engine_from_env, shared_joy_engine, ExternalServeJoyEngine, NativeJoyEngine,
};
pub use crate::infrastructure::meowacc_auth::{
    resolve_default_endpoint, resolve_meowacc_auth_path, MeowAccAuthStore,
};
pub use crate::infrastructure::pricing_updater::{
    global_pricing_registry, ModelPricingRegistry, DEFAULT_CATALOG_TTL_MS,
    DEFAULT_OPENROUTER_MODELS_URL,
};
pub use crate::infrastructure::project_runner::ProjectRunner;
pub use crate::infrastructure::scripted_provider::{ProviderStep, ScriptedProvider};
pub use crate::infrastructure::search_tools::{
    atomic_write_file, batch_replace_regex_files, build_directory_tree, collect_source_files,
    execute_grep_search, extract_workspace_symbols, is_ignored_dir, resolve_workspace_path,
    suggest_nearby_files, verify_model_path_access, walk_find_files,
};
pub use crate::infrastructure::shell_runner::{
    execute_shell_command, execute_shell_command_sandboxed,
};
pub use crate::infrastructure::sovereign_telemetry_bridge::SovereignTelemetryBridge;
pub use crate::infrastructure::sovereign_telemetry_bucket_sync::MeowAccSovereignBucketSyncer;
pub use crate::infrastructure::telemetry_shipper::TelemetryShipper;
pub use crate::infrastructure::transaction_journal::TransactionJournal;
pub use crate::infrastructure::vfs_store::{
    workspace_revision, FileSessionPersistence, SessionVfs, SkillsIngestor, WorkspacePromptProbe,
};
pub use crate::infrastructure::workspace_cas::{
    CasFileEntry, CasSnapshotManifest, WorkspaceSnapshotCas,
};
pub use crate::infrastructure::workspace_sweeper::WorkspaceHygieneSweeper;
