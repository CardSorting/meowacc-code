// [LAYER: CORE]
pub mod action_budget_guard;
pub mod adaptive_concurrency;
pub mod agent_keychain;
pub mod agent_keychain_autofill;
pub mod agent_keychain_dossier;
pub mod agent_keychain_env_merge;
pub mod agent_keychain_touchless;
#[cfg(test)]
pub mod agent_keychain_tests;
#[cfg(test)]
pub mod claim_dossier_tests;
pub mod arbiter_sovereign_vault;
pub mod arbiter_tooling;
#[cfg(test)]
pub mod arbiter_vault_tests;
pub mod autopilot_arbiter;
pub mod autopilot_ledger;
pub mod autopilot_orchestrator;
pub mod autopilot_phases;
pub mod autopilot_settlement;
#[cfg(test)]
pub mod autopilot_arbiter_tests;
#[cfg(test)]
pub mod autopilot_ledger_tests;
#[cfg(test)]
pub mod autopilot_zenith_tests;
pub mod batch_executor;
pub mod benchmark_runner;
pub mod blind_desktop_delivery;
pub mod bot_coordinate_tool;
pub mod bot_dag_wavefront;
pub mod bot_dispatcher;
pub mod bot_kanban;
pub mod bot_runtime_pool;
pub mod bot_tool_hooks;
pub mod executive_governance;
pub mod executive_governance_audit;
pub mod executive_governance_directives;
pub mod executive_governance_helpers;
pub mod executive_governance_ops;
pub mod executive_tool_dispatch;
#[cfg(test)]
pub mod executive_authority_tests;
#[cfg(test)]
pub mod executive_e2e_turn_tests;
#[cfg(test)]
pub mod executive_pass3_tests;
#[cfg(test)]
pub mod executive_pass4_tests;
#[cfg(test)]
pub mod executive_red_team_tests;
#[cfg(test)]
pub mod bot_coding_zenith_tests;
#[cfg(test)]
pub mod bot_zenith_tests;
pub mod capability_adapter;
#[cfg(test)]
pub mod cas_c007_post011_tests;
#[cfg(test)]
pub mod cas_c010_post011_more_tests;
#[cfg(test)]
pub mod cas_c010_post011_tests;
#[cfg(test)]
pub mod cas_composition_more_tests;
#[cfg(test)]
pub mod cas_composition_tests;
#[cfg(test)]
pub mod cas_persistence_proof_more_tests;
#[cfg(test)]
pub mod cas_persistence_proof_tests;
#[cfg(test)]
pub mod cas_streaming_tests;
#[cfg(test)]
pub mod cas_transaction_tests;
#[cfg(test)]
pub mod cas_workspace_tx_more_tests;
#[cfg(test)]
pub mod cas_workspace_tx_tests;
#[cfg(test)]
pub mod codewhale_zenith_tests;
#[cfg(test)]
pub mod context_bridge_tests;
#[cfg(test)]
pub mod context_pool_tests;
#[cfg(test)]
pub mod coordination_hardening_tests;
#[cfg(test)]
pub mod codex_oauth_e2e_tests;
pub mod compaction_guards;
pub mod computer_use_orchestrator;
#[cfg(test)]
pub mod computer_use_tests;
pub mod computer_use_traits;
pub mod cua_batch_operation;
pub mod cua_bridge_guard;
pub mod cua_browser_bridge_hook;
pub mod cua_direct_commands;
pub mod cua_factory;
pub mod cua_operation_factory;
#[cfg(test)]
pub mod cua_a11y_zenith_tests;
#[cfg(test)]
pub mod cua_cost_and_failover_zenith_tests;
#[cfg(test)]
pub mod cua_pass17_dynamic_zenith_tests;
#[cfg(test)]
pub mod cua_pass24_zenith_tests;
#[cfg(test)]
pub mod cua_pass25_wire_zenith_tests;
#[cfg(test)]
pub mod cua_pass26_real_e4_tests;
#[cfg(test)]
pub mod pass20_cua_cursor_focus_trap_finality_tests;
#[cfg(test)]
pub mod cua_operation_factory_tests;
#[cfg(test)]
pub mod cua_reconciliation_zenith_tests;
pub mod cua_unified_dispatch;
pub mod cua_unified_orchestrator;
pub mod spatial_tool_dispatch;
#[cfg(test)]
pub mod cua_pass8_tests;
#[cfg(test)]
pub mod cua_settlement_tests;
#[cfg(test)]
pub mod cua_zenith_pass3_tests;
#[cfg(test)]
pub mod cua_zenith_salvage_tests;
pub mod context_inspector;
pub mod context_inspector_render;
pub mod engine;
pub mod engine_bots_and_overlay;
pub mod engine_compaction_ops;
pub mod engine_loop;
pub mod engine_loop_helpers;
pub mod engine_provider_ops;
pub mod engine_resilience;
pub mod engine_state;
pub mod ephemeral_pathways;
pub mod equilibrium_controller;
pub mod work_coordination_bench;
pub mod agent_bot_runner;
pub mod work_dag_coordinator;
pub mod work_dag_coordinator_ops;
#[cfg(test)]
pub mod work_coordination_tests;
pub mod work_pipeline_dispatcher;
#[cfg(test)]
pub mod work_coordination_hardening_tests;
pub mod flight_runner;
pub mod hygiene_scheduler;
pub mod lifecycle_gate;
pub mod observability_hub;
pub mod orchestration_cohesion;
#[cfg(test)]
pub mod orchestration_cohesion_tests;
pub mod orchestration_activity_log;
pub mod orchestration_governor;
pub mod firebreak_governor_bridge;
pub mod editorial_audit_tool;
pub mod editorial_auditor_factory;
pub mod game_assets;
pub mod game_director;
pub mod heav3ns_pass_tool;
pub mod session_settlement_bridge;
pub mod pragmatism_guard_engine;
pub mod provider_failover_ops;
pub mod queue_bench;
pub mod queue_orchestrator;
pub mod striped_session_bus;
#[cfg(test)]
pub mod hygiene_sweeper_tests;
#[cfg(test)]
pub mod joy_interop_tests;
pub mod joy_tools;
pub mod loop_guard;
pub mod looping_convergence;
#[cfg(test)]
pub mod looping_engineer_tests;
pub mod looping_evolution;
pub mod looping_gen3_audit;
pub mod looping_governance;
#[cfg(test)]
pub mod looping_native_tooling_tests;
pub mod looping_tool_actions;
pub mod media_orchestrator;
pub mod meow_scheduler;
pub mod phase_orchestrator;
#[cfg(test)]
pub mod meow_more_tests;
#[cfg(test)]
pub mod meow_tests;
#[cfg(test)]
pub mod profile_ci_tests;
#[cfg(test)]
pub mod provider_parity_more_tests;
#[cfg(test)]
pub mod provider_parity_tests;
pub mod request_queue;
pub mod roundtrip_adapter;
#[cfg(test)]
pub mod scope_notes_resolution_tests;
pub mod session_store;
pub mod studio_project_service;
#[cfg(test)]
pub mod studio_project_tests;
pub mod slash_and_swarm;
pub mod slash_commands_ext;
pub mod spatial_engine;
pub mod padded_room_manager;
#[cfg(test)]
pub mod padded_room_tests;
pub mod tenant_stream_guard;
pub mod titan_firewall_elevated;
pub mod titan_firewall_engine;
#[cfg(test)]
pub mod titan_firewall_rewind_tests;
#[cfg(test)]
pub mod spatial_tests;
#[cfg(test)]
pub mod storage_lifecycle_tests;
#[cfg(test)]
pub mod substrate_more_tests;
#[cfg(test)]
pub mod cua_cdp_zenith_tests;
#[cfg(test)]
pub mod pass18_zenith_compaction_cua_bridge_tests;
#[cfg(test)]
pub mod substrate_tests;
pub mod tool_builtin_dispatch;
pub(crate) mod tool_builtin_handlers;
pub mod tool_dispatch;
pub mod tool_dispatch_phases;
pub mod tool_dispatch_settle;
pub mod tool_resilience;
pub mod tool_governor;
pub mod tool_governor_cache;
pub mod tool_registry;
pub mod tool_specs;
#[cfg(test)]
pub mod token_kv_zenith_tests;
#[cfg(test)]
pub mod stall_remediation_tests;
#[cfg(test)]
pub mod touchless_claim_tests;
#[cfg(test)]
pub mod traversal_antithrash_more_tests;
#[cfg(test)]
pub mod traversal_antithrash_tests;
pub mod turn_orchestrator;
pub mod turn_orchestrator_helpers;
#[cfg(test)]
pub mod v109_hardening_tests;
#[cfg(test)]
pub mod v110_orchestration_tests;
#[cfg(test)]
pub mod zenith_hardening_tests;
#[cfg(test)]
pub mod zenith_more_tests;
#[cfg(test)]
pub mod zenith_tests;
pub mod xai_tools;
#[cfg(test)]
pub mod xai_native_tools_tests;
#[cfg(test)]
pub mod xai_oauth_e2e_tests;

pub use crate::core::action_budget_guard::ActionBudgetGuard;
pub use crate::core::autopilot_arbiter::ArbiterSignoffRequest;
pub use crate::core::autopilot_ledger::UpdateHandoffScopeRequest;
pub use crate::core::autopilot_orchestrator::{
    AutopilotOrchestrator, HireBotRequest, MissionJobSettlement, MissionRunGate,
    MissionSettlementEffect, PmHandoffRequest,
};
pub use crate::core::bot_coordinate_tool::{
    acquire_shell_resource_lock_guard, acquire_sorted_file_write_guard,
    dispatch_bot_coordinate_tool, ScopedResourceLocksGuard,
};
pub use crate::core::bot_dispatcher::{BotJobDispatcher, ClaimedGuiSlot, DEFAULT_GUI_LEASE_MS};
pub use crate::core::bot_kanban::{
    build_kanban_snapshot, kanban_snapshot_to_project_tasks_json, project_job_to_kanban_card,
};
pub use crate::core::bot_runtime_pool::{BotRuntimePool, MAX_BOT_ENGINES};
pub use crate::core::batch_executor::{MAX_DECLARATIVE_BATCH_STEPS, MAX_UNLOCKED_DEFERRED_TOOLS};
pub use crate::core::benchmark_runner::{
    run_full_benchmark_suite, run_stress_benchmarks, run_workspace_benchmarks, LatencyMetrics,
    WorkspaceTaskBenchmarkResult,
};
pub use crate::core::capability_adapter::CapabilityIsolationAdapter;
pub use crate::core::computer_use_orchestrator::ComputerUseOrchestrator;
pub use crate::core::context_inspector::ContextInspectionSnapshot;
pub use crate::core::engine::{compute_workspace_revision, AgentEngine};
pub use crate::core::equilibrium_controller::{
    classify_rpc_method, EquilibriumClassCPermit, EquilibriumController,
};
pub use crate::core::lifecycle_gate::{
    LifecycleInFlightGuard, RuntimeLifecycleGate, StrictFlushHook, StrictFlushResult,
};
pub use crate::core::observability_hub::{ObservabilityHub, MAX_OBS_RING_EVENTS};
pub use crate::core::striped_session_bus::{
    SessionBusGuard, StripedSessionBus, MAX_SESSION_OUTBOX, SESSION_BUS_SHARDS,
};
pub use crate::core::flight_runner::{
    format_flight_test_report, run_agent_flight_test, run_micro_benchmarks, FlightTestCheck,
    FlightTestReport, FlightTestScenarioResult, FlightTestSummary,
};
pub use crate::core::hygiene_scheduler::WorkspaceHygieneScheduler;
pub use crate::core::loop_guard::AntiThrashTracker;
pub use crate::core::meow_scheduler::MeowExecutionSummary;
pub use crate::core::request_queue::{
    discover_skills_cached, PromptComposer, QueuePermit, QueueState, RuntimeRequestQueue,
};
pub use crate::core::roundtrip_adapter::RoundtripReductionAdapter;
pub use crate::core::session_store::{SessionCompactor, SessionStore};
pub use crate::core::slash_and_swarm::SwarmSlashOrchestrator;
pub use crate::core::spatial_engine::SpatialInteractionEngine;
pub use crate::core::tool_governor::{
    FileReadStamp, FileReadTracker, FlightSlot, SingleFlightCoalescer, ToolExecutionCache,
    ToolLoopBreaker, ToolOutputGovernor,
};
pub use crate::core::tool_registry::ToolRegistry;
pub use crate::core::tool_specs::builtin_tool_specs;
pub use crate::core::turn_orchestrator::{
    accumulate_round_usage, heal_dangling_tool_tail, load_workspace_constitution,
};
