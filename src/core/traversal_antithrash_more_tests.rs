// [LAYER: CORE]
#![allow(unused_imports)]
use crate::core::tool_registry::ToolRegistry;
use crate::domain::memory::MemoryStore;
use crate::domain::types::runtime::ExecutionAuthorityLevel;
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::infrastructure::search_tools::{
    collect_workspace_file_map, execute_grep_search, extract_workspace_symbols, is_ignored_dir,
    read_searchable_text_file_bounded,
};
use crate::infrastructure::workspace_index::{
    invalidate_all_workspace_caches, workspace_index_telemetry,
};
use crate::plumbing::traversal_guard::{
    buffer_looks_binary, find_closest_patch_anchor, is_ignored_workspace_dir,
    is_likely_binary_extension, matches_gitignore_dir, parse_gitignore_dir_patterns,
    TraversalBudget,
};
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::core::traversal_antithrash_tests::unique_antithrash_ws;

#[tokio::test]
async fn test_pass4_unified_index_shrunk_file_mutation_aware_loop_breaker_and_stale_hint_reset() {
    let ws = unique_antithrash_ws("pass4-guarantees");
    fs::create_dir_all(ws.join("src")).unwrap();
    fs::create_dir_all(ws.join("pkg/ignored_gen")).unwrap();
    fs::create_dir_all(ws.join("pkg/kept_gen")).unwrap();
    fs::write(ws.join("pkg/.gitignore"), "ignored_gen/\nkept_gen/\n!kept_gen/\n").unwrap();
    fs::write(ws.join("src/live.rs"), "pub fn alpha_live() -> u32 { 1 }\n").unwrap();
    fs::write(ws.join("pkg/ignored_gen/skip.rs"), "pub fn alpha_ignored() {}\n").unwrap();
    fs::write(ws.join("pkg/kept_gen/kept.rs"), "pub fn alpha_kept() {}\n").unwrap();

    // 1. Both search_symbols and list_dir(recursive: true) / collect_workspace_file_map reuse
    //    WorkspaceFileIndex and strictly obey nested .gitignore + !negation.
    invalidate_all_workspace_caches();
    let (_, hits_before, _, _) = workspace_index_telemetry();
    let (file_map, _) = collect_workspace_file_map(&ws, 6, 100);
    assert!(file_map.iter().any(|p| p == "src/live.rs"));
    assert!(file_map.iter().any(|p| p == "pkg/kept_gen/kept.rs"));
    assert!(
        !file_map.iter().any(|p| p.contains("ignored_gen")),
        "recursive file map must honor nested .gitignore: {file_map:?}"
    );
    let syms = extract_workspace_symbols(&ws, &ws, "alpha_", Some("function"), 20);
    let sym_names: Vec<&str> = syms
        .iter()
        .filter_map(|v| v.get("name").and_then(|s| s.as_str()))
        .collect();
    assert!(sym_names.contains(&"alpha_live"));
    assert!(sym_names.contains(&"alpha_kept"));
    assert!(
        !sym_names.contains(&"alpha_ignored"),
        "search_symbols must honor nested .gitignore: {sym_names:?}"
    );
    let (_, hits_after, _, _) = workspace_index_telemetry();
    assert!(
        hits_after > hits_before,
        "search_symbols must hit WorkspaceFileIndex built by collect_workspace_file_map"
    );

    // 2. Externally shrunk file (>2 MiB -> small text in-place without changing dir mtime)
    //    must immediately become searchable by grep_search!
    let shrink_path = ws.join("src/shrinker.rs");
    fs::write(&shrink_path, "x".repeat(2 * 1024 * 1024 + 1024)).unwrap();
    let initial_hits = execute_grep_search(&ws, "SHRUNK_NEEDLE", false, 10).expect("initial grep");
    assert!(initial_hits.is_empty());
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&shrink_path, "pub const SHRUNK_NEEDLE: &str = \"found\";\n").unwrap();
    let after_shrink_hits =
        execute_grep_search(&ws, "SHRUNK_NEEDLE", false, 10).expect("post-shrink grep");
    assert_eq!(
        after_shrink_hits.len(),
        1,
        "in-place externally shrunk file must be discovered by grep_search immediately"
    );

    // 3. Mutation-aware ToolLoopBreaker:
    //    7 edit -> identical grep_search verification cycles MUST ALL SUCCEED (no false refusal),
    //    whereas 5 consecutive identical grep_search calls with NO intervening real edit DO trip.
    let reg = ToolRegistry::new(Arc::new(Mutex::new(MemoryStore::new())));
    reg.begin_turn(1);
    let _ = reg
        .execute_single(
            &ScheduledToolCall {
                id: "v_live".into(),
                name: "view_file".into(),
                args: json!({ "path": "src/live.rs" }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    for step in 1..=7 {
        let edit_rec = reg
            .execute_single(
                &ScheduledToolCall {
                    id: format!("ed_{step}"),
                    name: "write_file".into(),
                    args: json!({
                        "path": "src/live.rs",
                        "content": format!("pub fn alpha_live() -> u32 {{ {} }}\n", step + 10)
                    }),
                },
                &ws,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        assert!(edit_rec.success, "edit #{step} failed: {:?}", edit_rec.error);
        let verify_rec = reg
            .execute_single(
                &ScheduledToolCall {
                    id: format!("chk_{step}"),
                    name: "grep_search".into(),
                    args: json!({ "query": "alpha_live" }),
                },
                &ws,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        assert!(
            verify_rec.success,
            "legitimate post-edit verification grep #{step} must NEVER trigger false-positive loop breaker: {:?}",
            verify_rec.error
        );
    }

    // Now repeat identical grep_search with NO edits in between -> genuine stuck loop MUST still break!
    let mut stuck_broken = false;
    for k in 0..6 {
        let rec = reg
            .execute_single(
                &ScheduledToolCall {
                    id: format!("stuck_{k}"),
                    name: "grep_search".into(),
                    args: json!({ "query": "alpha_live" }),
                },
                &ws,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        if !rec.success && rec.error.as_deref().unwrap_or("").contains("Loop breaker") {
            stuck_broken = true;
            break;
        }
    }
    assert!(stuck_broken, "genuinely stuck repeated identical calls without edits must still break");

    // 4. External disk edit clears read-tracking so view_file never emits a false "unchanged" hint!
    reg.begin_turn(2);
    for r in 0..4 {
        let rec = reg
            .execute_single(
                &ScheduledToolCall {
                    id: format!("rd_{r}"),
                    name: "view_file".into(),
                    args: json!({ "path": "src/live.rs", "startLine": 1, "endLine": 1 + r }),
                },
                &ws,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        assert!(rec.success);
    }
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(ws.join("src/live.rs"), "pub fn alpha_live() -> u32 { 999 }\n").unwrap();
    let fresh_read = reg
        .execute_single(
            &ScheduledToolCall {
                id: "rd_after_ext".into(),
                name: "view_file".into(),
                args: json!({ "path": "src/live.rs", "startLine": 1, "endLine": 2 }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(fresh_read.success);
    assert!(
        fresh_read.output["content"]
            .as_str()
            .unwrap_or("")
            .contains("999"),
        "must return freshly updated disk content"
    );
    assert!(
        fresh_read.output.get("unchangedSincePriorRead").is_none(),
        "must NOT attach false unchangedSincePriorRead after external disk modification: {:?}",
        fresh_read.output
    );
    assert!(
        fresh_read.output.get("efficiencyHint").is_none(),
        "must NOT attach stale efficiencyHint after external disk modification: {:?}",
        fresh_read.output
    );

    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn test_pass5_tool_cache_full_external_coherence_racy_git_and_move_noop() {
    use crate::plumbing::traversal_guard::is_mtime_racy_at;
    use std::time::{Duration, UNIX_EPOCH};

    // 1. True Git racy-git theorem check
    let t_coarse = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    assert!(is_mtime_racy_at(Some(t_coarse), t_coarse + Duration::from_millis(500)));
    assert!(!is_mtime_racy_at(Some(t_coarse), t_coarse + Duration::from_secs(3)));
    let t_nano = UNIX_EPOCH + Duration::from_secs(1_700_000_000) + Duration::from_nanos(123_456);
    assert!(!is_mtime_racy_at(Some(t_nano), t_nano + Duration::from_millis(1)));
    assert!(is_mtime_racy_at(None, t_nano));

    // 2. ToolExecutionCache external-edit coherence across ALL cached read/search tools
    let ws = unique_antithrash_ws("pass5-cache-coherence");
    fs::create_dir_all(ws.join("src")).unwrap();
    fs::write(ws.join("src/live.rs"), "pub fn before_ext() -> u32 { 1 }\n").unwrap();
    invalidate_all_workspace_caches();

    let reg = ToolRegistry::new(Arc::new(Mutex::new(MemoryStore::new())));
    reg.begin_turn(1);

    for (id, name, args) in [
        ("g1", "grep_search", json!({ "query": "after_ext" })),
        ("s1", "search_symbols", json!({ "query": "after_ext" })),
        ("f1", "find_files", json!({ "query": "brand_ext" })),
        ("l1", "list_dir", json!({ "path": "src" })),
        ("i1", "file_info", json!({ "path": "src/live.rs" })),
    ] {
        let r = reg
            .execute_single(
                &ScheduledToolCall { id: id.into(), name: name.into(), args },
                &ws,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        assert!(r.success, "{name} warm failed: {:?}", r.error);
    }

    // Mutate BOTH an existing file in-place AND create a new file OUTSIDE ToolRegistry
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(
        ws.join("src/live.rs"),
        "pub fn after_ext() -> u32 { 424242 }\n// extra bytes\n",
    )
    .unwrap();
    fs::write(ws.join("src/brand_ext.rs"), "pub fn added_externally() {}\n").unwrap();

    let g2 = reg
        .execute_single(
            &ScheduledToolCall { id: "g2".into(), name: "grep_search".into(), args: json!({ "query": "after_ext" }) },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert_eq!(g2.output["count"], 1, "grep_search must not serve stale ToolExecutionCache");

    let s2 = reg
        .execute_single(
            &ScheduledToolCall { id: "s2".into(), name: "search_symbols".into(), args: json!({ "query": "after_ext" }) },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert_eq!(s2.output["count"], 1, "search_symbols must not serve stale ToolExecutionCache");

    let f2 = reg
        .execute_single(
            &ScheduledToolCall { id: "f2".into(), name: "find_files".into(), args: json!({ "query": "brand_ext" }) },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert_eq!(f2.output["count"], 1, "find_files must not serve stale ToolExecutionCache");

    let l2 = reg
        .execute_single(
            &ScheduledToolCall { id: "l2".into(), name: "list_dir".into(), args: json!({ "path": "src" }) },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(l2.output.to_string().contains("brand_ext.rs"), "list_dir must not serve stale ToolExecutionCache");

    let i2 = reg
        .execute_single(
            &ScheduledToolCall { id: "i2".into(), name: "file_info".into(), args: json!({ "path": "src/live.rs" }) },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(i2.output["sizeBytes"].as_u64().unwrap_or(0) > 40, "file_info must reflect external size update");

    // 3. Idempotent move_file(src, src) elides disk rename and journal entry
    let mv = reg
        .execute_single(
            &ScheduledToolCall { id: "mv_noop".into(), name: "move_file".into(), args: json!({ "source": "src/live.rs", "target": "src/live.rs" }) },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(mv.success);
    assert_eq!(mv.output["noOpElided"], true);

    let _ = fs::remove_dir_all(&ws);
}
