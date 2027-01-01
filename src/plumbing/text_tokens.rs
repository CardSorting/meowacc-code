// [LAYER: PLUMBING]
//! Thin adapter re-exporting universal UTF-8 slicing, secret preview masking, positional LCS
//! unified diff rendering, and RFC 4648 Base64 encoding from `meow-joy::plumbing::text_diff`,
//! while retaining agent-specific `canonical_tool_name` aliases locally.

pub use meow_joy::plumbing::text_diff::*;

/// Maps model tool name variations across OpenAI, Anthropic, Gemini, Codex, Codewhale, and Cline to canonical names.
pub fn canonical_tool_name(name: &str) -> &str {
    match name.trim() {
        "read_file" | "readFile" | "read" | "cat" | "viewFile" | "view_file" => "view_file",
        "writeFile" | "write_to_file" | "create_file" | "createFile" | "write" | "write_file" => {
            "write_file"
        }
        "replaceFileContent"
        | "replace_in_file"
        | "replace_content"
        | "search_replace"
        | "edit_file"
        | "editFile"
        | "heal_and_apply_patch"
        | "replace_file_content" => "replace_file_content",
        "multi_replace" | "multiReplaceFileContent" | "multi_replace_file_content" => {
            "multi_replace_file_content"
        }
        "edit_file_anchored" | "anchored_edit" | "hashline_edit" => "edit_file_anchored",
        "apply_patch" | "v4a_apply_patch" | "patch_file" | "apply_unified_diff" => {
            "apply_unified_diff"
        }
        "runCommand"
        | "execute_command"
        | "executeCommand"
        | "run_terminal_command"
        | "bash"
        | "sh"
        | "terminal"
        | "exec"
        | "run_command" => "run_command",
        "list_files" | "listFiles" | "list_directory" | "ls" | "dir" | "list_dir" => "list_dir",
        "grep" | "search" | "search_files" | "grep_files" | "ripgrep" | "rg" | "grep_search" => {
            "grep_search"
        }
        "find_file"
        | "findFiles"
        | "find_by_name"
        | "find_files_by_pattern"
        | "file_search"
        | "glob"
        | "glob_files"
        | "find_files" => "find_files",
        "stat" | "stat_file" | "fileInfo" | "path_exists" | "file_hash" | "file_info" => {
            "file_info"
        }
        "tree" | "directoryTree" | "get_workspace_file_tree" | "directory_tree" => "directory_tree",
        "remove_file" | "removeFile" | "deleteFile" | "rm" | "unlink" | "delete_file" => {
            "delete_file"
        }
        "rename_file" | "renameFile" | "moveFile" | "copy_file" | "mv" | "rename" | "move_file" => {
            "move_file"
        }
        "undo"
        | "rollback"
        | "revert_turn"
        | "rollback_turn_mutations"
        | "rollback_last_mutation" => "rollback_last_mutation",
        "search_codebase_symbols"
        | "get_file_outline"
        | "get_symbol_definition"
        | "get_symbol_references"
        | "search_symbols" => "search_symbols",
        "rename_symbol_across_codebase" | "search_and_replace" | "batch_replace_regex" => {
            "batch_replace_regex"
        }
        "workspace_diff" | "v4a_collect_working_diff" | "get_workspace_diff" => {
            "get_workspace_diff"
        }
        "memory_remember" | "remember" | "save_memory" => "save_memory",
        "memory_recall" | "recall" | "search_memory" => "search_memory",
        "spawn_subagent"
        | "agent"
        | "execute_parallel_batch"
        | "legion_classify"
        | "swarm_classify"
        | "engage_swarm" => "engage_swarm",
        "execute_tools" | "batch_tools" | "run_tool_batch" | "codemode" => "execute_tools",
        "tool_search" | "discover_tools" | "find_tools" => "tool_search",
        "computer_action"
        | "computer_capture_frame"
        | "computer_click"
        | "computer_double_click"
        | "computer_right_click"
        | "computer_middle_click"
        | "computer_key"
        | "computer_wait"
        | "computer_type"
        | "computer_drag"
        | "computer_scroll"
        | "computer_set_value"
        | "computer_focus_window"
        | "computer_focus_app"
        | "computer_list_windows"
        | "computer_list_apps"
        | "computer_list_elements"
        | "computer_audit_health"
        | "computer_get_metrics"
        | "computer_search_dsl"
        | "computer_undo"
        | "computer_redo"
        | "computer_lease"
        | "drive_preview"
        | "annotate_preview"
        | "desktop_preview"
        | "read_window_below"
        | "gui_action"
        | "computer_use" => "computer_use",
        "browser_navigate" | "browser_snapshot" | "browser_click" | "browser_type"
        | "browser_dialog" | "browser_eval" | "cdp_navigate" | "cdp_snapshot"
        | "browser_action" | "browser_use" => "browser_use",
        "vision_describe" | "vision_generate" | "inspect_image" | "decode_image"
        | "vision_inspect" => "vision_inspect",
        "skill_forge_custom"
        | "skill_lint_node"
        | "skill_autofix_node"
        | "skill_sync_directory"
        | "soul_forge_custom"
        | "soul_lint_profile"
        | "soul_autofix_profile"
        | "skill_tree"
        | "soul_vault"
        | "skill_forge" => "skill_forge",
        "spatial_action" | "spatial_ground" | "spatial_execute" | "spatial_query"
        | "spatial_plan" | "spatial_interact" => "spatial_interact",
        "spider_audit" | "code_check" | "spider_check" => "spider_check",
        "joy_check"
        | "joy_audit"
        | "docs_check"
        | "arch_baseline"
        | "arch_explain"
        | "arch_remediate"
        | "meow_joy_check"
        | "meow_joy" => "meow_joy",
        "job_queue" | "broccoli_queue" | "queue_control" => "queue_control",
        "xai_native"
        | "xai_tools"
        | "xai_web_search"
        | "xai_grok_web_search"
        | "web_search"
        | "xai_x_search"
        | "x_search"
        | "xai_code_execution"
        | "xai_deep_research"
        | "xai_multi_agent"
        | "xai_generate_text"
        | "xai_critique"
        | "xai_analyze_image"
        | "xai_generate_image"
        | "xai_edit_image"
        | "xai_image_to_video"
        | "xai_text_to_speech"
        | "xai_transcribe_audio"
        | "xai_usage"
        | "xai_models" => "xai_native",
        other => other,
    }
}

/// Constant-time byte slice equality check (avoids timing side-channels on CSRF/OAuth tokens).
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
