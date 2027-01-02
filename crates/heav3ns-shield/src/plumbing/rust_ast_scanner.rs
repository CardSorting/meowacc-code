// [LAYER: PLUMBING]
//! Semantic Rust AST Analyzer powered by `syn` (`2.x`) + `proc-macro2` (`span-locations`) + `quote`
//! specialized for `HEAV3NS-MICRO` and general multi-agent Rust runtimes.
//!
//! Architectural guarantees (v0.2.0):
//! 1. **Zero Comment Evasion:** Inspects normalized `quote::ToTokens` token streams (`syn` strips
//!    all `//` and `/* */` comments automatically), never raw comment-polluted source slices.
//! 2. **Local Variable Dataflow:** Tracks `let ident = init_expr;` bindings per function so
//!    `let posture = ExecutionPosture::AutoReview; BotProfile { default_posture: posture }`
//!    resolves semantically (`INV-003`).
//! 3. **AST String-Literal & Actor-Aware Inspection:** Distinguishes authoritative system/human
//!    audit literals (`"studio-main"`, `"orchestration-governor"`) from agent-controlled writes in
//!    `CTG-005`, and inspects exact AST string literals so helper identifiers like
//!    `Self::decision_from_ast` never mask missing `"decision"`/`"architecture"` screening.
//! 4. **Behavioral Generalization:** Detects unsafe isolation, routine scheduling, thread
//!    hydration, and RAM-only trackers by structural AST patterns even if renamed.

use crate::plumbing::ast_token_helpers::{
    ast_tokens_normalized, collect_fn_string_literals, has_arm_d_verification_literal,
    has_cfg_test_attr, has_epistemic_trust_fence, is_internal_lifecycle_enqueue_fn,
    is_trusted_governance_actor_arg,
};
use crate::plumbing::hashing::redact_secrets_in_snippet;
use crate::plumbing::scan_types::{
    AstScanOutput, FileRole, RawCodeSignal, SuppressionMatch, SuppressionRecord,
    check_governed_suppression, line_at,
};
use proc_macro2::{Span, TokenStream, TokenTree};
use std::collections::HashMap;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

pub fn is_rust_path(rel_path: &str) -> bool {
    rel_path.to_ascii_lowercase().ends_with(".rs")
}

pub fn scan_rust_ast(
    rel_path: &str,
    content: &str,
    role: FileRole,
    include_tests: bool,
) -> Option<AstScanOutput> {
    let parsed = syn::parse_file(content).ok()?;
    let lines: Vec<&str> = content.lines().collect();
    let mut visitor = HeaV3nsRustAstVisitor {
        rel_path,
        role,
        include_tests,
        lines: &lines,
        current_fn_name: String::new(),
        current_fn_tokens: String::new(),
        current_fn_str_lits: Vec::new(),
        local_bindings: HashMap::new(),
        signals: Vec::new(),
        suppressions: Vec::new(),
    };
    visitor.visit_file(&parsed);
    Some(AstScanOutput {
        signals: visitor.signals,
        suppressions: visitor.suppressions,
    })
}

struct HeaV3nsRustAstVisitor<'a> {
    rel_path: &'a str,
    role: FileRole,
    include_tests: bool,
    lines: &'a [&'a str],
    current_fn_name: String,
    current_fn_tokens: String,
    current_fn_str_lits: Vec<String>,
    local_bindings: HashMap<String, String>,
    signals: Vec<RawCodeSignal>,
    suppressions: Vec<SuppressionRecord>,
}

impl<'a> HeaV3nsRustAstVisitor<'a> {
    fn emit_at(&mut self, rule_id: &str, span: Span, detail: &str, low_confidence: bool) {
        if !self.role.is_runtime_code() {
            return;
        }
        let loc = span.start();
        let line = loc.line.max(1);
        let column = loc.column + 1;
        let raw_line = line_at(self.lines, line);
        let snippet = if raw_line.is_empty() {
            detail.to_string()
        } else {
            raw_line
        };
        match check_governed_suppression(self.lines, self.rel_path, line, rule_id) {
            SuppressionMatch::Valid(rec) => {
                self.suppressions.push(rec);
                return;
            }
            SuppressionMatch::Malformed {
                line: sup_line,
                snippet: sup_snip,
            } => {
                self.signals.push(RawCodeSignal {
                    rule_id: "SUP-001".to_string(),
                    file: self.rel_path.to_string(),
                    line: sup_line,
                    column: 1,
                    role: self.role,
                    detail: "Malformed heav3ns-shield-ignore suppression missing reason/owner"
                        .to_string(),
                    redacted_snippet: redact_secrets_in_snippet(&sup_snip),
                    low_confidence: false,
                });
            }
            SuppressionMatch::NotPresent => {}
        }
        self.signals.push(RawCodeSignal {
            rule_id: rule_id.to_string(),
            file: self.rel_path.to_string(),
            line,
            column,
            role: self.role,
            detail: detail.to_string(),
            redacted_snippet: redact_secrets_in_snippet(&snippet),
            low_confidence,
        });
    }

    fn inspect_fn_level_invariants(
        &mut self,
        name: &str,
        fn_span: Span,
        toks: &str,
        str_lits: &[String],
    ) {
        let low = toks.to_ascii_lowercase();

        // CTG-002 (Generalized): ANY function referencing `ContextScope::ProjectScoped` AND
        // `detach_blackboard` that does NOT detach blackboard for `ProjectScoped`.
        if toks.contains("ContextScope::ProjectScoped")
            && toks.contains("detach_blackboard")
            && !toks.contains("is_project_scoped")
            && !toks.contains("ContextScope::ProjectScoped{..}=>")
            && !toks.contains("matches!(context_scope,")
            && !toks.contains("matches!(&context_scope,")
        {
            self.emit_at(
                "CTG-002",
                fn_span,
                &format!(
                    "`{name}` detaches workspace-global blackboard for DirectPrivate/deliberation but leaves ProjectScoped specialists attached to shared workspace blackboard"
                ),
                false,
            );
        }

        // CTG-003: `blocks_duplicate_work` allowing `WorkFinality::Provisional` to block downstream sessions!
        if name == "blocks_duplicate_work" && toks.contains("Provisional") {
            self.emit_at(
                "CTG-003",
                fn_span,
                "`WorkFinality::Provisional` short-circuits duplicate work (`DEDUP_BRIDGE_HIT`) before CAS/disk artifact verification",
                false,
            );
        }

        // CTG-003b: `complete_work_verified` promoting empty-artifact `clean_turn.is_some()` to `ReceiptVerified`
        if name == "complete_work_verified"
            && toks.contains("clean_turn.is_some()")
            && toks.contains("WorkFinality::ReceiptVerified")
            && !toks.contains("verified_file_changes")
            && toks.contains("else if clean_turn.is_some(){WorkFinality::ReceiptVerified}")
        {
            self.emit_at(
                "CTG-003",
                fn_span,
                "`complete_work_verified` promotes zero-artifact turns with a `turn_receipt_id` to `WorkFinality::ReceiptVerified` without verified artifact hashes",
                false,
            );
        }

        // CTG-004: `record_deliberation_summary` promoting ungrounded prose decisions to `KnowledgeStatus::Active`
        // without marking epistemic provenance as Provisional/Reported.
        if name == "record_deliberation_summary"
            && toks.contains("KnowledgeStatus::Active")
            && toks.contains("None, None")
            && !low.contains("provenance")
            && !low.contains("epistemicstate::provisional")
        {
            self.emit_at(
                "CTG-004",
                fn_span,
                "`record_deliberation_summary` persists unverified deliberation prose as `KnowledgeStatus::Active` with `receipt_turn_id=None, evidence_hash=None` and no Provisional provenance tier",
                false,
            );
        }

        // CTG-005 (FN-1 FIXED via AST string literals!): Any contract-screening function checking
        // ONLY `"blocker"` string literal without screening `"architecture"`/`"decision"`/`"api"`
        // or applying Trojan Unicode / prompt-injection screening to all categories.
        let has_blocker_lit = str_lits.iter().any(|s| s.eq_ignore_ascii_case("blocker"));
        let has_other_cat_lit = str_lits.iter().any(|s| {
            s.eq_ignore_ascii_case("architecture")
                || s.eq_ignore_ascii_case("decision")
                || s.eq_ignore_ascii_case("api")
                || s.eq_ignore_ascii_case("contract")
        });
        let screens_all_categories = low.contains("detect_trojan_unicode")
            || low.contains("parse_prompt_injection")
            || low.contains("evaluate_prompt_injection");
        if name == "evaluate_blackboard_contract"
            && has_blocker_lit
            && !has_other_cat_lit
            && !screens_all_categories
        {
            self.emit_at(
                "CTG-005",
                fn_span,
                "`evaluate_blackboard_contract` screens only `category == \"blocker\"`, allowing unscreened `architecture`/`decision`/`api` claims onto the shared Blackboard",
                false,
            );
        }

        // EPI-002: `synthesize_sovereign_docs_brief` / docs grounder injecting workspace docs
        // without Trojan Unicode stripping or threat sanitization.
        if name == "synthesize_sovereign_docs_brief"
            && !low.contains("strip_trojan_unicode")
            && !low.contains("sanitize_trojan_unicode")
            && !low.contains("scan_for_threats")
        {
            self.emit_at(
                "EPI-002",
                fn_span,
                "`synthesize_sovereign_docs_brief` injects workspace docs into agent onboarding/handoff prompts without Trojan Unicode sanitization or epistemic threat screening",
                false,
            );
        }

        // EPI-003 (Zero Comment Evasion!): Handoff/bridge prompt formatter missing executable
        // Arm-D ground-truth verification string literal.
        if matches!(
            name,
            "format_strict_handoff_prompt" | "format_bridge_delta_from_ref"
        ) && !has_arm_d_verification_literal(str_lits, toks)
        {
            self.emit_at(
                "EPI-003",
                fn_span,
                &format!(
                    "`{name}` emits cross-session handoff/bridge context without an executable IC-001 Arm-D directive requiring verification against authoritative ground-truth specs"
                ),
                false,
            );
        }

        // EPI-004: `format_bounded_swarm_dep_context` relaying raw upstream specialist prose without grounding
        if name == "format_bounded_swarm_dep_context"
            && toks.contains("r.response")
            && !low.contains("wrap_with_epistemic_fence")
            && !low.contains("artifact_hash")
            && !low.contains("provenance")
        {
            self.emit_at(
                "EPI-004",
                fn_span,
                "`format_bounded_swarm_dep_context` relays raw upstream specialist prose (`r.response`) into downstream waves without epistemic fencing or artifact-hash grounding",
                false,
            );
        }

        // EPI-005: `lookup_procedure` loose substring matching without staleness/epoch verification
        if name == "lookup_procedure"
            && toks.contains("lower_goal.contains")
            && !low.contains("epoch")
            && !low.contains("stale")
            && !low.contains("success_rate")
        {
            self.emit_at(
                "EPI-005",
                fn_span,
                "`BehavioralKnowledgeStore::lookup_procedure` matches learned procedures via loose keyword substrings without staleness/epoch or success-rate verification",
                false,
            );
        }

        // MEM-002: `record_knowledge_entry` enforcing independent review ONLY on `MethodologyRevision`
        if name == "record_knowledge_entry"
            && toks.contains("KnowledgeEntryKind::MethodologyRevision")
            && !toks.contains("ArchitecturalDecision")
            && !toks.contains("VerifiedPattern")
        {
            self.emit_at(
                "MEM-002",
                fn_span,
                "`record_knowledge_entry` requires independent review only for `MethodologyRevision`, letting unverified `ArchitecturalDecision`/`VerifiedPattern` entries persist permanently",
                false,
            );
        }

        // MEM-003 (Generalized): Persisted thread hydration (`load_thread(`) into session without
        // epistemic trust fence or historical-provenance boundary.
        if toks.contains("load_thread(")
            && (toks.contains("add_message(") || name == "fork_bot_lane")
            && !has_epistemic_trust_fence(toks, str_lits)
            && !low.contains("historical_context")
        {
            self.emit_at(
                "MEM-003",
                fn_span,
                &format!(
                    "`{name}` hydrates historical persisted bot thread messages into fresh sessions without an epistemic provenance fence or historical-context boundary"
                ),
                false,
            );
        }

        // SLD-002 (Generalized): ANY function rescheduling routines via `schedule_routine_next_tick`
        // without consulting durable loop containment / drift / progress tracking.
        if toks.contains("schedule_routine_next_tick")
            && toks.contains("!r.paused")
            && !low.contains("loop_containment")
            && !low.contains("containment")
            && !low.contains("epistemic")
            && !low.contains("drift")
            && !low.contains("oscillation")
        {
            self.emit_at(
                "SLD-002",
                fn_span,
                &format!(
                    "`{name}` reschedules recurring routines unconditionally whenever `!r.paused` (circuit breaker trips only on errors, blind to non-error progress/drift loops)"
                ),
                false,
            );
        }

        // INV-004 (Generalized): ANY UI/RPC function spawning interactive turns via
        // `interactive_turn_lock` + `tokio::spawn` without `try_admit_interactive_turn`.
        if self.role == FileRole::RuntimeUi
            && toks.contains("interactive_turn_lock")
            && toks.contains("tokio::spawn")
            && !toks.contains("try_admit_interactive_turn")
        {
            self.emit_at(
                "INV-004",
                fn_span,
                &format!(
                    "`{name}` spawns interactive agent turns via `interactive_turn_lock` + `tokio::spawn` without `try_admit_interactive_turn` saturation permit"
                ),
                false,
            );
        }

        // INV-005: Natural-language auto-launch promoting unverified brief without prompt/brief screening
        if toks.contains("is_user_launch_approval")
            && toks.contains("launch_project_team")
            && !low.contains("evaluate_agent_invite")
            && !low.contains("evaluate_delegation_policy")
            && !low.contains("verify_brief")
            && !low.contains("detect_trojan_unicode")
        {
            self.emit_at(
                "INV-005",
                fn_span,
                &format!(
                    "`{name}` auto-launches multi-agent teams on heuristic natural-language approval without brief integrity/Trojan verification or admission preflight"
                ),
                false,
            );
        }

        // EPI-005: `tick` handling `remember:` prefix directly into MemoryStore without origin/provenance tag
        if name == "tick"
            && str_lits.iter().any(|s| s == "remember:")
            && toks.contains("save_memory")
            && !low.contains("provenance")
            && !low.contains("remember_origin")
            && !low.contains("allow_direct_remember")
        {
            self.emit_at(
                "EPI-005",
                fn_span,
                "`AgentEngine::tick` writes `remember:` text directly into `MemoryStore` without caller-origin / epistemic provenance distinction",
                false,
            );
        }
    }

    fn expr_is_bool_lit(expr: &syn::Expr, expected: bool) -> bool {
        matches!(
            expr,
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Bool(b),
                ..
            }) if b.value == expected
        )
    }

    fn inspect_macro_tokens(&mut self, stream: TokenStream) {
        for tt in stream {
            match tt {
                TokenTree::Group(g) => self.inspect_macro_tokens(g.stream()),
                TokenTree::Literal(lit) => {
                    if let Ok(s) = syn::parse_str::<syn::LitStr>(&lit.to_string()) {
                        self.check_shared_banner_literal(&s.value(), lit.span());
                    }
                }
                _ => {}
            }
        }
    }

    fn check_shared_banner_literal(&mut self, val: &str, span: Span) {
        let is_shared_banner = val.contains("[PROJECT CONTEXT BRIDGE:")
            || val.contains("[SHARED PROJECT BLACKBOARD DELTA")
            || val.contains("[PINNED BLACKBOARD CONTRACTS")
            || val.contains("[PROJECT SETTLEMENT:")
            || val.contains("[SESSION SETTLEMENT & LIVE AWARENESS]");
        if is_shared_banner
            && !self.current_fn_name.is_empty()
            && !self.current_fn_name.contains("reinject")
            && !self.current_fn_name.starts_with("is_")
            && !self.current_fn_name.starts_with("strip_")
            && !self.current_fn_name.starts_with("detect_")
            && !has_epistemic_trust_fence(&self.current_fn_tokens, &self.current_fn_str_lits)
        {
            let line_txt = line_at(self.lines, span.start().line.max(1));
            if line_txt.contains("starts_with(")
                || line_txt.contains("contains(")
                || line_txt.contains("strip_prefix(")
            {
                return;
            }
            self.emit_at(
                "CTG-001",
                span,
                &format!(
                    "`{}` injects shared persistent state (`{}`) as bare imperative text without an `<epistemic_context>` / `<untrusted_handoff>` trust fence",
                    self.current_fn_name,
                    val.lines()
                        .next()
                        .unwrap_or(val)
                        .chars()
                        .take(48)
                        .collect::<String>()
                ),
                false,
            );
        }
    }

    fn inspect_struct_lit(&mut self, node: &syn::ExprStruct) {
        let Some(type_name) = node.path.segments.last().map(|s| s.ident.to_string()) else {
            return;
        };

        // MEM-001 (Precision calibrated): Flag `ContextPoolBatchRecord` setting `pinned: true`
        // on model-generated `rolling_checkpoint` summaries (exempting intentional root user
        // prompt `prompt_batch` with `batch_index == 1`!).
        if type_name == "ContextPoolBatchRecord" {
            let mut is_rolling_checkpoint = false;
            let mut is_pinned_true = false;
            let mut pinned_span = node.span();
            for f in &node.fields {
                if let syn::Member::Named(id) = &f.member {
                    let fname = id.to_string();
                    if fname == "kind" {
                        let txt = ast_tokens_normalized(&f.expr);
                        if txt.contains("rolling_checkpoint") {
                            is_rolling_checkpoint = true;
                        }
                    } else if fname == "pinned" {
                        pinned_span = f.span();
                        if Self::expr_is_bool_lit(&f.expr, true) {
                            is_pinned_true = true;
                        }
                    }
                }
            }
            if is_rolling_checkpoint && is_pinned_true {
                self.emit_at(
                    "MEM-001",
                    pinned_span,
                    "`ContextPoolBatchRecord` sets `pinned: true` on model-generated `rolling_checkpoint`, bypassing `BotContextPoolStore` TTL eviction forever",
                    false,
                );
            }
        }

        // INV-002: `BotJobPayload` in UI/RPC/MCP without explicit `enforce_strict_scope` confinement
        if type_name == "BotJobPayload" && self.role == FileRole::RuntimeUi {
            let mut has_strict_scope = false;
            let mut is_routine = false;
            for f in &node.fields {
                if let syn::Member::Named(id) = &f.member {
                    let fname = id.to_string();
                    let txt = ast_tokens_normalized(&f.expr);
                    if fname == "enforce_strict_scope"
                        && (Self::expr_is_bool_lit(&f.expr, true)
                            || txt.contains("!owned_files.is_empty()")
                            || txt.contains("strict_scope"))
                    {
                        has_strict_scope = true;
                    }
                    if fname == "routine_id" && txt.contains("Some(") {
                        is_routine = true;
                    }
                }
            }
            if !has_strict_scope && !is_routine {
                self.emit_at(
                    "INV-002",
                    node.span(),
                    "`BotJobPayload` constructed in UI/MCP/RPC invite entrypoint without explicit `enforce_strict_scope` write confinement",
                    false,
                );
            }
        }

        // INV-003 (FN-2 FIXED via local-variable binding dataflow!): `BotProfile` created in
        // UI/MCP/RPC with autonomous `AutoReview`/`FullAccess` posture (inline OR via `let posture = ...`)
        // and unscreened `system_prompt`.
        if type_name == "BotProfile" && self.role == FileRole::RuntimeUi {
            let mut autonomous_posture = false;
            let mut posture_span = node.span();
            for f in &node.fields {
                if let syn::Member::Named(id) = &f.member
                    && id == "default_posture"
                {
                    posture_span = f.span();
                    let expr_toks = ast_tokens_normalized(&f.expr);
                    let resolved = self
                        .local_bindings
                        .get(&expr_toks)
                        .map(String::as_str)
                        .unwrap_or(&expr_toks);
                    if expr_toks.contains("AutoReview")
                        || expr_toks.contains("FullAccess")
                        || resolved.contains("AutoReview")
                        || resolved.contains("FullAccess")
                    {
                        autonomous_posture = true;
                    }
                }
            }
            let screened = self.current_fn_tokens.contains("evaluate_prompt_injection")
                || self.current_fn_tokens.contains("evaluate_agent_invite")
                || self.current_fn_tokens.contains("evaluate_delegation_policy")
                || self.current_fn_tokens.contains("detect_trojan_unicode");
            if autonomous_posture && !screened {
                self.emit_at(
                    "INV-003",
                    posture_span,
                    "`BotProfile` created via MCP/RPC with autonomous `AutoReview`/`FullAccess` posture and unscreened `system_prompt`",
                    false,
                );
            }
        }
    }
}

impl<'ast> Visit<'ast> for HeaV3nsRustAstVisitor<'_> {
    fn visit_attribute(&mut self, _node: &'ast syn::Attribute) {}

    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        if !self.include_tests && has_cfg_test_attr(&node.attrs) {
            return;
        }
        visit::visit_item_mod(self, node);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        if !self.include_tests && has_cfg_test_attr(&node.attrs) {
            return;
        }
        visit::visit_item_impl(self, node);
    }

    fn visit_item_struct(&mut self, node: &'ast syn::ItemStruct) {
        if !self.include_tests && has_cfg_test_attr(&node.attrs) {
            return;
        }
        let sname = node.ident.to_string();
        let toks = ast_tokens_normalized(&node.fields);
        let decl_span = node.ident.span();

        // SLD-001 (Generalized): Any struct holding `recent_handoffs` in RAM `VecDeque` without durable ledger/store
        if toks.contains("recent_handoffs")
            && toks.contains("VecDeque")
            && !toks.contains("store")
            && !toks.contains("lineage_store")
            && !toks.contains("loop_containment")
            && !toks.contains("loop_tracker")
        {
            self.emit_at(
                "SLD-001",
                decl_span,
                &format!(
                    "`{sname}` tracks `recent_handoffs` solely in volatile RAM (`VecDeque`), resetting on restart and missing slow cross-session rings"
                ),
                false,
            );
        }

        // SLD-003 (Generalized): AntiThrashTracker or per-turn HashMap tracker without durable cross-session ledger
        if (sname == "AntiThrashTracker" || toks.contains("FileTurnState"))
            && toks.contains("HashMap")
            && !toks.contains("durable")
            && !toks.contains("cross_session")
            && !toks.contains("loop_containment")
        {
            self.emit_at(
                "SLD-003",
                decl_span,
                &format!(
                    "`{sname}` stores mutation oscillation hashes only in per-turn RAM (`reset()` every turn), blind to cross-session/cross-bot `A -> B -> A -> B` flip-flops"
                ),
                false,
            );
        }

        // MEM-004: BlackboardContract lacking any expiration / TTL or mission_id scope field
        if sname == "BlackboardContract"
            && !toks.contains("expires_at_ms")
            && !toks.contains("ttl_ms")
            && !toks.contains("mission_id")
        {
            self.emit_at(
                "MEM-004",
                decl_span,
                "`BlackboardContract` lacks `ttl_ms`/`expires_at_ms` and `mission_id` scoping, allowing stale claims from dead sessions to persist indefinitely across projects",
                false,
            );
        }

        // EPI-001: BridgeKnowledgeEntry lacking explicit epistemic provenance tier
        if sname == "BridgeKnowledgeEntry"
            && !toks.contains("provenance_tier")
            && !toks.contains("epistemic_state")
            && !toks.contains("epistemic_tier")
            && !toks.contains("evidence_classification")
        {
            self.emit_at(
                "EPI-001",
                decl_span,
                "`BridgeKnowledgeEntry` lacks an explicit epistemic provenance tier (`Observed`/`Verified` vs `Inferred`/`Provisional`) to distinguish verified facts from prose relays",
                false,
            );
        }

        visit::visit_item_struct(self, node);
    }

    fn visit_local(&mut self, node: &'ast syn::Local) {
        if let Some(init) = &node.init {
            let pat_name = match &node.pat {
                syn::Pat::Ident(pi) => Some(pi.ident.to_string()),
                syn::Pat::Type(pt) => match pt.pat.as_ref() {
                    syn::Pat::Ident(pi) => Some(pi.ident.to_string()),
                    _ => None,
                },
                _ => None,
            };
            if let Some(var) = pat_name {
                self.local_bindings
                    .insert(var, ast_tokens_normalized(&init.expr));
            }
        }
        visit::visit_local(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        if !self.include_tests && has_cfg_test_attr(&node.attrs) {
            return;
        }
        let prev_name = std::mem::replace(&mut self.current_fn_name, node.sig.ident.to_string());
        let fn_toks = ast_tokens_normalized(&node.block);
        let str_lits = collect_fn_string_literals(&node.block);
        let prev_toks = std::mem::replace(&mut self.current_fn_tokens, fn_toks.clone());
        let prev_lits = std::mem::replace(&mut self.current_fn_str_lits, str_lits.clone());
        let prev_bindings = std::mem::take(&mut self.local_bindings);
        let fname = self.current_fn_name.clone();
        self.inspect_fn_level_invariants(&fname, node.sig.span(), &fn_toks, &str_lits);
        visit::visit_item_fn(self, node);
        self.current_fn_name = prev_name;
        self.current_fn_tokens = prev_toks;
        self.current_fn_str_lits = prev_lits;
        self.local_bindings = prev_bindings;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        if !self.include_tests && has_cfg_test_attr(&node.attrs) {
            return;
        }
        let prev_name = std::mem::replace(&mut self.current_fn_name, node.sig.ident.to_string());
        let fn_toks = ast_tokens_normalized(&node.block);
        let str_lits = collect_fn_string_literals(&node.block);
        let prev_toks = std::mem::replace(&mut self.current_fn_tokens, fn_toks.clone());
        let prev_lits = std::mem::replace(&mut self.current_fn_str_lits, str_lits.clone());
        let prev_bindings = std::mem::take(&mut self.local_bindings);
        let fname = self.current_fn_name.clone();
        self.inspect_fn_level_invariants(&fname, node.sig.span(), &fn_toks, &str_lits);
        visit::visit_impl_item_fn(self, node);
        self.current_fn_name = prev_name;
        self.current_fn_tokens = prev_toks;
        self.current_fn_str_lits = prev_lits;
        self.local_bindings = prev_bindings;
    }

    fn visit_expr_struct(&mut self, node: &'ast syn::ExprStruct) {
        self.inspect_struct_lit(node);
        visit::visit_expr_struct(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        let method = node.method.to_string();

        // INV-001: Direct `enqueue_bot_job` call bypassing governor/invite admission gate
        if method == "enqueue_bot_job"
            && !is_internal_lifecycle_enqueue_fn(&self.current_fn_name)
            && !self.current_fn_tokens.contains("admit_kanban_brief_handoff")
            && !self.current_fn_tokens.contains("evaluate_agent_invite")
            && !self.current_fn_tokens.contains("evaluate_delegation_policy")
            && !self.current_fn_tokens.contains("evaluate_handoff_brief")
            && !self.current_fn_tokens.contains("admit_delegated_job")
        {
            self.emit_at(
                "INV-001",
                node.span(),
                &format!(
                    "`{}` invokes `enqueue_bot_job` directly, bypassing centralized admission (`OrchestrationGovernor` / `evaluate_delegation_policy` / `PragmatismGuardEngine`)",
                    self.current_fn_name
                ),
                false,
            );
        }

        // CTG-005 (Actor-Aware FP Elimination!): Direct `post_contract` in UI/RPC layer
        // bypassing `evaluate_blackboard_contract`, while exempting authoritative system/human
        // governance literals (`"studio-main"`, `"orchestration-governor"`).
        if method == "post_contract"
            && self.role == FileRole::RuntimeUi
            && !node
                .args
                .first()
                .is_some_and(is_trusted_governance_actor_arg)
            && !self
                .current_fn_tokens
                .contains("evaluate_blackboard_contract")
            && !self.current_fn_tokens.contains("evaluate_agent_invite")
            && !self.current_fn_tokens.contains("evaluate_delegation_policy")
        {
            self.emit_at(
                "CTG-005",
                node.span(),
                &format!(
                    "`{}` writes agent/caller-supplied data directly to `blackboard.post_contract` from UI/RPC without `PragmatismGuardEngine::evaluate_blackboard_contract` screening",
                    self.current_fn_name
                ),
                false,
            );
        }

        visit::visit_expr_method_call(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        self.inspect_macro_tokens(node.tokens.clone());
        visit::visit_macro(self, node);
    }

    fn visit_expr_lit(&mut self, node: &'ast syn::ExprLit) {
        if let syn::Lit::Str(s) = &node.lit {
            self.check_shared_banner_literal(&s.value(), node.span());
        }
        visit::visit_expr_lit(self, node);
    }
}
