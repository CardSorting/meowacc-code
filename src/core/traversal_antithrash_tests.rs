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

pub(crate) fn unique_antithrash_ws(tag: &str) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "heav3ns-antithrash-{tag}-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn test_gitignore_binary_sniff_and_closest_anchor_plumbing() {
    for ignored in [
        ".build",
        ".wrangler",
        ".galxai-local",
        ".svelte-kit",
        ".turbo",
        ".vite",
        ".astro",
        ".pytest_cache",
        ".mypy_cache",
        ".ruff_cache",
        "venv",
        ".heav3ns-sweep-trash-999-1",
    ] {
        assert!(is_ignored_workspace_dir(ignored), "must ignore {ignored}");
        assert!(is_ignored_dir(ignored), "search_tools must ignore {ignored}");
    }

    let (gi_dirs, gi_prefixes) =
        parse_gitignore_dir_patterns("# comment\ngenerated-out/\n/storybook-static/\n!keep/\n");
    assert!(matches_gitignore_dir(
        "generated-out",
        "pkg/generated-out",
        &gi_dirs,
        &gi_prefixes
    ));
    assert!(matches_gitignore_dir(
        "storybook-static",
        "storybook-static",
        &gi_dirs,
        &gi_prefixes
    ));
    assert!(!matches_gitignore_dir("src", "src", &gi_dirs, &gi_prefixes));

    assert!(is_likely_binary_extension("libserde.rlib"));
    assert!(is_likely_binary_extension("preview.PNG"));
    assert!(is_likely_binary_extension("state.sqlite3"));
    assert!(!is_likely_binary_extension("engine.rs"));
    assert!(buffer_looks_binary(b"ELF\x00binary"));
    assert!(!buffer_looks_binary(b"fn main() { println!(\"ok\"); }\n"));

    let mut budget = TraversalBudget::new(3, 2, 100);
    assert!(budget.try_visit_entry());
    assert!(budget.try_visit_entry());
    assert!(budget.try_visit_entry());
    assert!(!budget.try_visit_entry());
    assert!(budget.is_exhausted());

    let anchor = find_closest_patch_anchor(
        "fn alpha() {}\nfn beta() {\n    let count = 42;\n}\n",
        "fn beta() {\n    let count = 99;\n}",
    )
    .expect("must locate closest anchor");
    assert!(anchor.contains("Closest match near line"));
    assert!(anchor.contains("let count = 42;"));

    // Grep must skip .gitignore dirs, .build/, .galxai-local/, .rlib, and extensionless binary blobs
    let ws = unique_antithrash_ws("grep-gitignore-skip");
    fs::write(ws.join(".gitignore"), "generated-out/\n/storybook-static/\n").unwrap();
    fs::create_dir_all(ws.join("src")).unwrap();
    fs::create_dir_all(ws.join("generated-out")).unwrap();
    fs::create_dir_all(ws.join("storybook-static")).unwrap();
    fs::create_dir_all(ws.join("native/.build/debug")).unwrap();
    fs::create_dir_all(ws.join(".galxai-local/data")).unwrap();
    fs::write(ws.join("src/good.rs"), "const NEEDLE: &str = \"hello\";\n").unwrap();
    fs::write(ws.join("generated-out/gen.ts"), "export const NEEDLE = 1;\n").unwrap();
    fs::write(ws.join("storybook-static/bundle.js"), "var NEEDLE = 2;\n").unwrap();
    fs::write(ws.join("native/.build/debug/cached.swift"), "let NEEDLE = 1\n").unwrap();
    fs::write(ws.join(".galxai-local/data/dump.txt"), "NEEDLE in local state\n").unwrap();
    fs::write(ws.join("src/blob.rlib"), b"NEEDLE binary extension").unwrap();
    fs::write(ws.join("src/extless_bin"), b"NEEDLE\x00\x01\x02binary").unwrap();

    assert!(read_searchable_text_file_bounded(&ws.join("src/blob.rlib"), 1024).is_err());
    assert!(read_searchable_text_file_bounded(&ws.join("src/extless_bin"), 1024).is_err());

    let hits = execute_grep_search(&ws, "NEEDLE", false, 50).expect("grep");
    assert_eq!(hits.len(), 1, "only src/good.rs should match: {hits:?}");
    assert_eq!(hits[0]["file"], "src/good.rs");

    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn test_in_memory_index_serves_50_plus_searches_with_zero_refusals_and_coherent_invalidation() {
    let ws = unique_antithrash_ws("index-50-searches");
    fs::create_dir_all(ws.join("src")).unwrap();
    for i in 0..20 {
        fs::write(
            ws.join(format!("src/mod_{i:02}.rs")),
            format!("pub fn func_{i:02}() -> usize {{ {i} }}\n"),
        )
        .unwrap();
    }
    invalidate_all_workspace_caches();

    let reg = ToolRegistry::new(Arc::new(Mutex::new(MemoryStore::new())));
    reg.begin_turn(1);

    let (_, hits_before, _, _) = workspace_index_telemetry();

    // 40 distinct find_files + 15 distinct grep_search = 55 queries: ZERO refusals, served from RAM index!
    for i in 0..40 {
        let rec = reg
            .execute_single(
                &ScheduledToolCall {
                    id: format!("f_{i}"),
                    name: "find_files".into(),
                    args: json!({ "query": format!("mod_{:02}", i % 20) }),
                },
                &ws,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        assert!(rec.success, "find_files #{i} must never be refused: {:?}", rec.error);
    }
    for i in 0..15 {
        let rec = reg
            .execute_single(
                &ScheduledToolCall {
                    id: format!("g_{i}"),
                    name: "grep_search".into(),
                    args: json!({ "query": format!("func_{:02}", i) }),
                },
                &ws,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        assert!(rec.success, "grep_search #{i} must never be refused: {:?}", rec.error);
        assert_eq!(rec.output["count"], 1);
    }

    let (_, hits_after, file_hits_after, _) = workspace_index_telemetry();
    assert!(
        hits_after > hits_before,
        "repeated queries must hit in-memory workspace index"
    );
    assert!(
        file_hits_after > 0,
        "repeated grep_search calls must hit in-memory file content cache"
    );

    // Coherent invalidation: creating a brand-new file immediately invalidates the workspace index!
    let w_rec = reg
        .execute_single(
            &ScheduledToolCall {
                id: "w_new".into(),
                name: "write_file".into(),
                args: json!({ "path": "src/brand_new_module.rs", "content": "pub fn fresh() {}\n" }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(w_rec.success);

    let find_new = reg
        .execute_single(
            &ScheduledToolCall {
                id: "f_new".into(),
                name: "find_files".into(),
                args: json!({ "query": "brand_new_module" }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(find_new.success);
    assert_eq!(find_new.output["count"], 1);

    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn test_noop_elision_closest_anchor_hints_and_bounded_list_dir() {
    let ws = unique_antithrash_ws("noop-anchor-listdir");
    let target = ws.join("src/item.rs");
    fs::create_dir_all(ws.join("src")).unwrap();
    fs::write(
        &target,
        "pub fn alpha() -> u32 {\n    let answer = 42;\n    answer\n}\n",
    )
    .unwrap();

    let reg = ToolRegistry::new(Arc::new(Mutex::new(MemoryStore::new())));
    reg.begin_turn(1);

    let v_rec = reg
        .execute_single(
            &ScheduledToolCall {
                id: "c1".into(),
                name: "view_file".into(),
                args: json!({ "path": "src/item.rs" }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(v_rec.success);

    // Patch mismatch returns closest-anchor line context so the agent fixes in 1 round!
    let miss = reg
        .execute_single(
            &ScheduledToolCall {
                id: "c_miss".into(),
                name: "replace_file_content".into(),
                args: json!({
                    "path": "src/item.rs",
                    "target": "pub fn alpha() -> u32 {\n    let answer = 999;\n}",
                    "replacement": "pub fn alpha() -> u32 { 7 }"
                }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(!miss.success);
    let err_txt = miss.error.unwrap_or_default();
    assert!(
        err_txt.contains("Closest match near line") && err_txt.contains("let answer = 42;"),
        "expected closest anchor snippet in patch miss error, got: {err_txt}"
    );

    // No-op write elision preserves mtime & journal
    let mtime_before = fs::metadata(&target).unwrap().modified().unwrap();
    let journal_before = reg.journal.lock().unwrap().history().len();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let noop = reg
        .execute_single(
            &ScheduledToolCall {
                id: "c_noop".into(),
                name: "replace_file_content".into(),
                args: json!({ "path": "src/item.rs", "target": "42", "replacement": "42" }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(noop.success);
    assert_eq!(noop.output["noOpElided"], true);
    assert_eq!(fs::metadata(&target).unwrap().modified().unwrap(), mtime_before);
    assert_eq!(reg.journal.lock().unwrap().history().len(), journal_before);

    // Bounded list_dir caps massive directories cleanly
    let huge_dir = ws.join("many");
    fs::create_dir_all(&huge_dir).unwrap();
    for i in 0..540 {
        fs::write(huge_dir.join(format!("f_{i:04}.txt")), "x").unwrap();
    }
    let l_rec = reg
        .execute_single(
            &ScheduledToolCall {
                id: "c_list".into(),
                name: "list_dir".into(),
                args: json!({ "path": "many" }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(l_rec.success);
    assert_eq!(l_rec.output["truncated"], true);
    assert_eq!(l_rec.output["entries"].as_array().unwrap().len(), 500);

    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn test_zero_refusal_forward_progress_ram_slices_and_true_state_cycle_breaker() {
    let ws = unique_antithrash_ws("zero-refusal-cycle");
    fs::create_dir_all(ws.join("src")).unwrap();
    let long_file: String = (1..=200).map(|i| format!("line {i}\n")).collect();
    fs::write(ws.join("src/app.rs"), "let v = 1;\n").unwrap();
    fs::write(ws.join("src/big.rs"), &long_file).unwrap();

    let reg = ToolRegistry::new(Arc::new(Mutex::new(MemoryStore::new())));

    // 1. 12 legitimate forward edits to one file ALL SUCCEED (zero refusal!) + emit soft efficiencyHint
    reg.begin_turn(1);
    let mut saw_soft_edit_hint = false;
    for i in 1..=12 {
        let rec = reg
            .execute_single(
                &ScheduledToolCall {
                    id: format!("fwd_{i}"),
                    name: "write_file".into(),
                    args: json!({ "path": "src/app.rs", "content": format!("let v = {};\n", i + 10) }),
                },
                &ws,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        assert!(rec.success, "legitimate forward edit #{i} must NEVER be refused: {:?}", rec.error);
        if rec.output.get("efficiencyHint").and_then(|v| v.as_str()).is_some() {
            saw_soft_edit_hint = true;
        }
    }
    assert!(saw_soft_edit_hint, "many separate edits to one file should emit soft batching hint");

    // 2. Sub-range view_file slices hit RAM with zero disk reads AND never refuse repeated reads (emit soft hint instead!)
    reg.begin_turn(2);
    let first_slice = reg
        .execute_single(
            &ScheduledToolCall {
                id: "s0".into(),
                name: "view_file".into(),
                args: json!({ "path": "src/big.rs", "startLine": 1, "endLine": 20 }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(first_slice.success);

    let mut saw_soft_read_hint = false;
    for r in 1..=5 {
        let rec = reg
            .execute_single(
                &ScheduledToolCall {
                    id: format!("s_{r}"),
                    name: "view_file".into(),
                    args: json!({ "path": "src/big.rs", "startLine": 1, "endLine": 20 + r }),
                },
                &ws,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        assert!(rec.success, "sub-range RAM read #{r} must never be refused: {:?}", rec.error);
        assert_eq!(rec.output["servedFromMemory"], true);
        if rec.output.get("efficiencyHint").and_then(|v| v.as_str()).is_some() {
            saw_soft_read_hint = true;
        }
    }
    assert!(saw_soft_read_hint, "overlapping unchanged re-reads should emit soft efficiencyHint");

    // 3. True A -> B -> A -> B state cycle DOES break cleanly to stop infinite flip-flop spirals
    reg.begin_turn(3);
    fs::write(ws.join("src/cycle.rs"), "let mode = 1;\n").unwrap();
    let _ = reg
        .execute_single(
            &ScheduledToolCall {
                id: "cv0".into(),
                name: "view_file".into(),
                args: json!({ "path": "src/cycle.rs" }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    let mut tripped_cycle = false;
    for (idx, (from, to)) in [("1", "2"), ("2", "1"), ("1", "2")].iter().enumerate() {
        let rec = reg
            .execute_single(
                &ScheduledToolCall {
                    id: format!("cy_{idx}"),
                    name: "replace_file_content".into(),
                    args: json!({
                        "path": "src/cycle.rs",
                        "target": format!("let mode = {from};"),
                        "replacement": format!("let mode = {to};")
                    }),
                },
                &ws,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        if !rec.success && rec.error.as_deref().unwrap_or("").contains("State-cycle guard") {
            tripped_cycle = true;
            break;
        }
    }
    assert!(tripped_cycle, "A -> B -> A -> B flip-flop must trigger state-cycle guard");

    // 4. Whitespace-jittered semantic oscillation (A -> B -> A' with spaces -> B' with blank line) MUST also break!
    reg.begin_turn(4);
    fs::write(ws.join("src/sem.rs"), "let x = 1;\n").unwrap();
    let _ = reg
        .execute_single(
            &ScheduledToolCall {
                id: "sv0".into(),
                name: "view_file".into(),
                args: json!({ "path": "src/sem.rs" }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    let mut tripped_sem = false;
    for (idx, body) in [
        "let x = 2;\n",
        "   let x = 1;   \n\n",
        "  let x = 2;\n\n",
    ]
    .iter()
    .enumerate()
    {
        let rec = reg
            .execute_single(
                &ScheduledToolCall {
                    id: format!("sem_{idx}"),
                    name: "write_file".into(),
                    args: json!({ "path": "src/sem.rs", "content": body }),
                },
                &ws,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        if !rec.success && rec.error.as_deref().unwrap_or("").contains("State-cycle guard") {
            tripped_sem = true;
            break;
        }
    }
    assert!(tripped_sem, "whitespace-jittered A -> B -> A' -> B' must trigger semantic state-cycle guard");

    // 5. External out-of-band file creation invalidates WorkspaceFileIndex immediately via dir-mtime (no 10s stale cache!)
    //    AND nested frontend/.gitignore + !negation is strictly honored!
    let ext_ws = unique_antithrash_ws("ext-mtime-and-nested-gi");
    fs::create_dir_all(ext_ws.join("src")).unwrap();
    fs::create_dir_all(ext_ws.join("frontend/sub_ignored")).unwrap();
    fs::create_dir_all(ext_ws.join("frontend/keep_me")).unwrap();
    fs::write(ext_ws.join("src/initial.rs"), "fn init() {}\n").unwrap();
    fs::write(
        ext_ws.join("frontend/.gitignore"),
        "sub_ignored/\nkeep_me/\n!keep_me/\n",
    )
    .unwrap();
    fs::write(ext_ws.join("frontend/sub_ignored/skip.js"), "NEEDLE_NESTED").unwrap();
    fs::write(ext_ws.join("frontend/keep_me/keep.js"), "NEEDLE_NESTED").unwrap();

    let hits_nested = execute_grep_search(&ext_ws, "NEEDLE_NESTED", false, 50).expect("nested gi grep");
    assert_eq!(hits_nested.len(), 1, "only !negated frontend/keep_me/keep.js must match: {hits_nested:?}");
    assert_eq!(hits_nested[0]["file"], "frontend/keep_me/keep.js");

    // Create a brand-new file OUT-OF-BAND (bypassing write_file!) — dir mtime must invalidate index immediately!
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(ext_ws.join("src/external_added.rs"), "pub fn external_only() {}\n").unwrap();
    let ext_hits = execute_grep_search(&ext_ws, "external_only", false, 10).expect("ext grep");
    assert_eq!(ext_hits.len(), 1, "external out-of-band file must be discovered immediately without stale TTL wait");

    // 6. 3 consecutive blind edit failures append constructive view_file resync hint (zero hard refusal!)
    reg.begin_turn(5);
    let mut saw_resync_hint = false;
    for f_idx in 0..3 {
        let rec = reg
            .execute_single(
                &ScheduledToolCall {
                    id: format!("bf_{f_idx}"),
                    name: "replace_file_content".into(),
                    args: json!({
                        "path": "src/app.rs",
                        "target": format!("nonexistent_token_{f_idx}"),
                        "replacement": "x"
                    }),
                },
                &ws,
                ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        if rec.error.as_deref().unwrap_or("").contains("Call view_file") {
            saw_resync_hint = true;
        }
    }
    assert!(saw_resync_hint, "3 consecutive blind edit failures should emit constructive view_file resync hint");

    let _ = fs::remove_dir_all(&ext_ws);
    let _ = fs::remove_dir_all(&ws);
}

