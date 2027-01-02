// [LAYER: UI]
pub mod bot_worker_loop;
#[cfg(test)]
pub mod bot_worker_loop_tests;
pub mod cli_presenter;
pub mod cli_repl;
pub mod config_keys_cli;
pub mod files_rpc;
pub mod git_remote_rpc;
pub mod git_rpc;
pub mod git_rpc_ops;
pub mod headless_probe;
pub mod mcp_progress;
pub mod mcp_resources;
pub mod mcp_server;
#[cfg(test)]
pub mod mcp_responsiveness_tests;
#[cfg(test)]
pub mod mcp_server_more_tests;
#[cfg(test)]
pub mod mcp_server_tests;
#[cfg(test)]
pub mod orchestration_governor_tests;
#[cfg(test)]
pub mod over_resilience_tests;
#[cfg(test)]
pub mod pass7_zenith_tests;
#[cfg(test)]
pub mod pass8_zenith_tests;
#[cfg(test)]
pub mod pressure_and_zenith_tests;
#[cfg(test)]
pub mod prompt_compressor_tests;
#[cfg(test)]
pub mod tenant_stream_isolation_tests;
#[cfg(test)]
pub mod zenith_hardening_more_tests;
pub mod mcp_state;
pub mod mcp_tools;
pub(crate) mod mcp_tools_handlers;
pub mod mcp_transport;
pub mod onboarding;
pub mod onboarding_cli;
pub mod provider_rpc;
pub mod resilience_bench;
pub mod rpc_autopilot;
pub mod rpc_bots;
pub(crate) mod rpc_bots_firebreak;
pub mod rpc_chess;
pub mod rpc_claim_touchless;
pub mod rpc_direct_chat;
pub mod rpc_dispatch;
pub mod rpc_work_coordination;
pub mod rpc_firewall;
pub mod rpc_hygiene;
pub mod rpc_joy;
pub mod rpc_keychain;
pub mod rpc_lanes;
pub mod rpc_looping;
pub mod rpc_orchestration;
pub mod rpc_overlay;
pub mod rpc_overlay_guard;
pub mod rpc_project_run;
pub mod rpc_projects;
pub mod rpc_queue;
pub mod rpc_resilience;
pub mod rpc_roundtrip;
pub mod rpc_sandbox;
pub mod rpc_session_ops;
pub mod rpc_xai_ops;
pub mod stdio_worker;
pub mod stdio_worker_extended;
pub mod stdio_worker_extended_ops;
pub mod worker_handlers;
pub mod worker_submit;

pub use crate::core::flight_runner::format_flight_test_report;
pub use crate::ui::cli_presenter::{
    parse_args, print_help, CliOptions, Heav3nsUserConfig, RunMode,
};
pub use crate::ui::onboarding::{
    create_cli_progress_listener, format_auth_error_card, format_turn_summary,
    print_onboarding_notice, print_welcome_banner, render_color_diff, suggest_command,
};
pub use crate::ui::onboarding_cli::{
    print_tool_catalog, run_doctor_cli, run_guided_demo, run_init_wizard,
};
pub use crate::ui::mcp_server::run_mcp_server;
pub use crate::ui::stdio_worker::run_stdio_worker;
pub use crate::ui::worker_handlers::WorkerSharedState;
