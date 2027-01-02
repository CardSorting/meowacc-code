// [LAYER: PLUMBING]
pub mod autofill_origin_guard;
pub mod book_compiler;
pub mod bot_coordination;
pub mod cdp_a11y_action_scripts;
pub mod cdp_a11y_scripts;
pub mod cdp_gate_policy;
pub mod cdp_protocol;
pub mod cdp_session_state;
pub mod claim_form_mapper;
pub mod claim_phase_rules;
pub mod compression;
pub mod computer_safety;
pub mod crc32;
pub mod cua_context_budget;
pub mod cua_direct_command_parser;
pub mod cua_factory;
pub mod cua_focus_trap;
pub mod cua_form_planner;
pub mod cua_hardening;
pub mod cua_input_primitives;
pub mod cua_outcome_fingerprint;
pub mod cua_outcome_telemetry;
pub mod cua_page_identity;
pub mod cua_perception;
pub mod cua_surface_verification;
pub mod cua_wire_fastpath;
pub mod desktop_window_geometry;
pub mod display_telemetry;
pub mod docs_grounder;
pub mod editorial_audit_leaf;
pub mod game_assets;
pub mod game_director;
pub mod dom_and_cua;
pub mod egress_guard;
pub mod environmental_diff;
pub mod ephemeral_trace;
pub mod executive_governance;
pub mod ffmpeg_codec;
pub mod fifo_queue;
pub mod form_field_classifier;
pub mod fuzzy_patch;
pub mod gitignore_prune;
pub mod hash_and_math;
pub mod heav3ns_pass_color;
pub mod heav3ns_pass_config;
pub mod heav3ns_pass_rules;
pub mod heav3ns_pass_scoring;
pub mod heav3ns_pass_slop;
pub mod html_a11y_snapshot;
pub mod io_loop_guard;
pub mod json_repair;
pub mod jsonb_shard;
pub mod latency_window;
pub mod liveness_guard;
pub mod looping_convergence_math;
pub mod manga_compiler;
pub mod oauth_pkce;
pub mod orchestration_governor_rules;
pub mod padded_room_linux;
pub mod padded_room_sbpl;
pub mod pii_and_env_merge;
pub mod pii_scrubber;
pub mod platform_desktop;
pub mod pragmatism_lexicon;
pub mod project_classifier;
pub mod project_run_diagnostics;
pub mod prompt_compressor;
pub mod roundtrip_etag;
pub mod schema_and_sse;
pub mod seatbelt_profile;
pub mod secret_envelope;
pub mod secret_fingerprint;
pub mod secret_redactor;
pub mod sequence_guard;
pub mod shell_guard;
pub mod spatial_geometry;
pub mod streaming_crypto;
pub mod striped_sync;
pub mod tenant_stream_seal;
pub mod text_tokens;
pub mod titan_firewall;
pub mod titan_intent_privacy;
pub mod traversal_guard;
pub mod vision_and_dom;
pub mod web_a11y_cdp;
pub mod web_a11y_cdp_typed;
pub mod web_a11y_diff;
pub mod web_a11y_query;
pub mod web_a11y_tree;
pub mod wire_cursor;
pub mod wire_projection;
pub mod work_dag_math;
pub mod workspace_hygiene;
pub mod xai_media;

pub use crate::plumbing::compression::compress_adaptive;
pub use crate::plumbing::compression::compress_winner_take_all;
pub use crate::plumbing::compression::decompress_checked;
pub use crate::plumbing::compression::decompress_checked_with_budget;
pub use crate::plumbing::compression::CompressionProfile;
pub use crate::plumbing::compression::DecompressionBudget;
pub use crate::plumbing::compression::ENCODING_RAW;
pub use crate::plumbing::compression::ENCODING_ZLIB;
pub use crate::plumbing::compression::ENCODING_ZLIB_BALANCED;
pub use crate::plumbing::display_telemetry::{
    apply_annotation_mutation, compute_action_ledger_health, compute_preview_delta,
    extract_dom_ui_tuples, query_action_ledger_dsl, ActionLedgerHealthInput,
};
pub use crate::plumbing::crc32::{crc32, crc32_two, crc32_update};
pub use crate::plumbing::io_loop_guard::{IoCycleBudget, IoCycleGuard};
pub use crate::plumbing::latency_window::StaticLatencyWindow;
pub use crate::plumbing::streaming_crypto::{
    avalanche_shard_index, compute_gradient2_aimd, encode_base64_32, encode_hex_32, encode_hex_64,
    escape_csv_cell_safe, fast_prefixed_id, fmix32, fmt_i64_stack, fmt_u64_stack, fnv1a_128_parts,
    fnv1a_64, fnv1a_64_delimited, fnv1a_64_parts, fnv1a_64_update, hmac_sha256_hex,
    hmac_sha256_slices, sha256_bytes, sha256_hex_fast, verify_base64_hmac_sha256,
    verify_timestamped_hmac_signature, Gradient2StepInput, Gradient2StepOutput,
};
pub use crate::plumbing::striped_sync::{
    CachePadded, DeterministicWindowBucket, PairStripeGuards, SlidingWindowRateLimiter,
    StripedLocks,
};
pub use crate::plumbing::wire_cursor::{
    decode_hctl_frame, decode_hctl_frame_into, encode_hctl_frame, encode_hctl_frame_into,
    scan_jsonl_envelope_zero_copy, ControlFrameHeader, WireCursor, ZeroCopyJsonlEnvelope,
    DEFAULT_MAX_HCTL_PAYLOAD_BYTES, HCTL_FLAG_BINARY, HCTL_FLAG_JSON, HCTL_HEADER_LEN, HCTL_MAGIC,
    HCTL_VERSION,
};
pub use crate::plumbing::egress_guard::{
    enforce_local_only_egress, is_local_only_egress_locked, is_loopback_endpoint,
    is_strict_air_gap_locked, set_local_only_egress_lock, set_strict_air_gap_lock,
    AIR_GAP_OFFLINE_ENV_VARS, SCRUBBED_NETWORK_ENV_VARS,
};
pub use crate::plumbing::liveness_guard::{
    AgentBehaviorState, DecisionLivenessGuard, LivenessStats, LivenessStepInput, LivenessVerdict,
};
pub use crate::plumbing::sequence_guard::{
    classify_wrapping_sequence, ActionFrameEnvelope, ActionGuardVerdict, ActionSequenceGuard,
    SequenceGuardConfig, SequenceGuardStats, SequenceOrder,
};
pub use crate::plumbing::environmental_diff::{
    analyze_spider_structural_relationships, calibrate_confidence_score,
    classify_element_affordance, compute_element_deltas, detect_modal_or_dialog,
    diagnose_failure_cause,
};
pub use crate::plumbing::fuzzy_patch::{
    heal_fuzzy_patch, DeterministicPatchEngine, PatchHunkLine, PatchOperation,
};
pub use crate::plumbing::hash_and_math::{fnv1a_32, levenshtein, lock_unpoison, now_ms};
pub use crate::plumbing::json_repair::{
    accumulate_streaming_tool_name, compute_streaming_arguments_delta, extract_json_roots,
    normalize_completed_tool_call_arguments, repair_json_string,
};
pub use crate::plumbing::oauth_pkce::{
    build_openai_authorize_url, decode_base64url, encode_base64url, encode_hex_lower,
    extract_jwt_expiry_ms, extract_openai_account_id, extract_openai_email,
    extract_openai_plan_type, generate_pkce_challenge, parse_jwt_claims, parse_query_params,
    url_decode_component, url_encode_component,
};
pub use crate::plumbing::project_run_diagnostics::{
    build_repair_prompt, diagnose_run_failure, extract_command_port, extract_local_preview_url,
    extract_url_port, infer_node_script_preview_url, replace_url_port, rewrite_command_for_port,
    strip_ansi_sequences, RunFailureDiagnosis,
};
pub use crate::plumbing::roundtrip_etag::{
    compute_payload_revision, compute_weak_etag, etag_matches, is_transient_gateway_status,
    parse_git_config_has_remote, parse_git_config_origin_url, parse_git_head_content,
    parse_git_porcelain_v2_branch_and_entries, ParsedGitStatusEntry, ParsedGitStatusV2,
};
pub use crate::plumbing::schema_and_sse::{
    parse_sse_events, redact_endpoint_for_display, sanitize_tool_schema,
    sanitize_tool_schema_for_responses, SseEventFrame, MAX_SSE_EVENT_DATA_BYTES,
};
pub use crate::plumbing::seatbelt_profile::{
    build_macos_seatbelt_invocation, inspect_command_security, CommandSecurityVerdict,
    SeatbeltInvocation, SeatbeltSandboxMode,
};
pub use crate::plumbing::secret_redactor::{
    CredentialDenyScope, DeterministicSecretRedactor, SafetyPolicy,
};
pub use crate::plumbing::shell_guard::{split_top_level_statements, ShellCommandGuard};
pub use crate::plumbing::spatial_geometry::{
    calculate_rectangles_union_area, normalize_coordinate_in_space, normalize_coordinate_value,
    validate_trajectory, SpatialPoint, SpatialRect, ViewportTransform,
};
pub use crate::plumbing::text_tokens::{
    canonical_tool_name, count_diff_line_stats, encode_base64, estimate_text_tokens,
    mask_secret_preview, render_unified_diff, safe_utf8_prefix, safe_utf8_slice,
    truncate_text_to_token_budget,
};
pub use crate::plumbing::traversal_guard::{
    buffer_looks_binary, find_closest_patch_anchor, is_ignored_workspace_dir,
    is_likely_binary_extension, matches_gitignore_dir, matches_gitignore_dir_with_negations,
    parse_gitignore_dir_patterns, parse_gitignore_dir_rules, semantic_text_fingerprint,
    TraversalBudget,
};
pub use crate::plumbing::vision_and_dom::{
    calculate_aspect_ratio, decode_image_metadata, generate_synthetic_bmp, generate_synthetic_svg,
    is_blocked_ssrf_host, is_forbidden_ssrf_ip, redact_cdp_url, sanitize_trojan_unicode,
    snapshot_html_dom, validate_navigation_url,
};
pub use crate::plumbing::workspace_hygiene::{
    classify_disk_pressure_slug, format_bytes_human, is_known_cache_dir_name,
    is_known_cache_file_name, is_path_protected, is_protected_dev_dir_name,
    is_safe_relative_sweep_path, is_schedule_interval_elapsed, is_sweep_trash_dir_name,
    normalize_protected_rel_path, parse_df_pk_output, parse_du_sk_output, parse_lsof_cwd_output,
    parse_rust_hashed_artifact_stem, required_project_markers_for_cache_dir, SWEEP_TRASH_PREFIX,
};
