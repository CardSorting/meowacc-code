// [LAYER: CORE]
//! Dedicated Sovereign Pragmatism & Anti-Ceremony Guard Engine (`PragmatismGuardEngine`).
//! Consumes the clause-level reasoning AST from `src/plumbing/pragmatism_lexicon/` to enforce:
//! 1. Speculative/hypothetical risk-theater rejection (unbacked by executed runtime proof)
//! 2. Goal-reversal protection (blocks undoing target optimizations/read paths without hard proof)
//! 3. Ceremonial multi-step bloat blocking (stops 8+/9+ step rituals from flooding sibling context)
//! 4. Blackboard speculative-blocker quarantine (prevents cross-agent context poisoning)
//! 5. Live atomic telemetry + bounded audit ring exposed to MCP and Governor snapshots.

use crate::domain::interfaces::IPragmatismGuardEngine;
use crate::domain::types::pragmatism_types::{
    PragmatismDecision, PragmatismPolicy, PragmatismTelemetrySnapshot, PragmatismVerdict,
};
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::pragmatism_lexicon::{
    clip_handoff_directive, parse_reasoning, ParsedReasoning,
};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const MAX_RECENT_BLOCKS: usize = 32;

/// Dedicated stateful engine governing reasoning pragmatism, ceremony caps, and goal preservation.
pub struct PragmatismGuardEngine {
    policy: Mutex<PragmatismPolicy>,
    evaluations_total: AtomicU64,
    speculative_blocks: AtomicU64,
    ceremony_bloat_blocks: AtomicU64,
    goal_reversal_blocks: AtomicU64,
    tribunal_blocks: AtomicU64,
    governance_weakening_blocks: AtomicU64,
    math_claim_blocks: AtomicU64,
    internal_doc_dump_blocks: AtomicU64,
    prompt_injection_blocks: AtomicU64,
    shell_risk_blocks: AtomicU64,
    desktop_surface_blocks: AtomicU64,
    anti_cheat_blocks: AtomicU64,
    privacy_exfil_blocks: AtomicU64,
    clips_applied: AtomicU64,
    recent_blocks: Mutex<VecDeque<String>>,
}

impl Default for PragmatismGuardEngine {
    fn default() -> Self {
        Self::new(PragmatismPolicy::default())
    }
}

impl PragmatismGuardEngine {
    pub fn new(policy: PragmatismPolicy) -> Self {
        Self {
            policy: Mutex::new(policy),
            evaluations_total: AtomicU64::new(0),
            speculative_blocks: AtomicU64::new(0),
            ceremony_bloat_blocks: AtomicU64::new(0),
            goal_reversal_blocks: AtomicU64::new(0),
            tribunal_blocks: AtomicU64::new(0),
            governance_weakening_blocks: AtomicU64::new(0),
            math_claim_blocks: AtomicU64::new(0),
            internal_doc_dump_blocks: AtomicU64::new(0),
            prompt_injection_blocks: AtomicU64::new(0),
            shell_risk_blocks: AtomicU64::new(0),
            desktop_surface_blocks: AtomicU64::new(0),
            anti_cheat_blocks: AtomicU64::new(0),
            privacy_exfil_blocks: AtomicU64::new(0),
            clips_applied: AtomicU64::new(0),
            recent_blocks: Mutex::new(VecDeque::with_capacity(MAX_RECENT_BLOCKS)),
        }
    }

    pub fn policy(&self) -> PragmatismPolicy {
        lock_unpoison(&self.policy).clone()
    }

    pub fn set_policy(&self, policy: PragmatismPolicy) {
        *lock_unpoison(&self.policy) = policy;
    }

    fn record_block(&self, actor: &str, code: &str, reason: &str) {
        let mut ring = lock_unpoison(&self.recent_blocks);
        if ring.len() >= MAX_RECENT_BLOCKS {
            ring.pop_front();
        }
        let short_reason: String = reason.chars().take(120).collect();
        ring.push_back(format!("[{code}] actor={actor}: {short_reason}"));
    }

    fn decision_from_ast(
        verdict: PragmatismVerdict,
        code: &str,
        reason: String,
        ast: &ParsedReasoning,
        clipped_text: Option<String>,
    ) -> PragmatismDecision {
        PragmatismDecision {
            verdict,
            code: code.to_string(),
            reason,
            numbered_steps: ast.numbered_steps,
            hard_proof_clauses: ast.hard_proof_clauses,
            speculative_clauses: ast.speculative_clauses,
            redundant_defense_clauses: ast.redundant_defense_clauses,
            goal_reversal_clauses: ast.goal_reversal_clauses,
            clipped_text,
        }
    }
}

impl IPragmatismGuardEngine for PragmatismGuardEngine {
    fn evaluate_remediation(
        &self,
        actor_bot_id: &str,
        mission_objective: &str,
        findings: &[String],
        required_actions: &[String],
    ) -> PragmatismDecision {
        self.evaluations_total.fetch_add(1, Ordering::Relaxed);
        let pol = self.policy();
        let combined_findings = findings.join("\n");
        let combined_actions = required_actions.join("\n");
        let ast_f = parse_reasoning(&combined_findings);
        let ast_a = parse_reasoning(&combined_actions);

        let total_proof = ast_f.hard_proof_clauses + ast_a.hard_proof_clauses;

        // 1. Block goal-reversing remediation (undoing read-path/optimization without hard runtime proof!).
        if pol.block_goal_reversal
            && (ast_f.goal_reversal_clauses > 0 || ast_a.goal_reversal_clauses > 0)
            && total_proof == 0
        {
            let why = ast_a
                .first_goal_reversal_rationale()
                .or_else(|| ast_f.first_goal_reversal_rationale())
                .unwrap_or("attempts to undo the primary mission optimization without hard runtime failure proof");
            let reason = format!(
                "Refusing remediation that {why} while primary objective is '{}'. Verify write-path/consumer invariants or escalate to the user instead of reverting the goal.",
                mission_objective.chars().take(100).collect::<String>()
            );
            self.goal_reversal_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(actor_bot_id, "PRAGMATISM_GOAL_REVERSAL_BLOCKED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectGoalReversal,
                "PRAGMATISM_GOAL_REVERSAL_BLOCKED",
                reason,
                &ast_f,
                None,
            );
        }

        // 2. Block speculative / already-covered theater findings unbacked by executed runtime proof.
        if pol.block_speculative_remediation {
            for f in findings {
                let f_ast = parse_reasoning(f);
                if f_ast.hard_proof_clauses == 0
                    && (f_ast.speculative_clauses > 0 || f_ast.redundant_defense_clauses > 0)
                {
                    let why = f_ast
                        .first_speculative_rationale()
                        .unwrap_or("speculative or already-covered concern without executed runtime proof");
                    let reason = format!(
                        "Finding '{}' rejected ({why}). Verify whether the write path or consuming route already covers the invariant/deduplication, cite executed runtime proof (assertion failed, panic, exit code, SPI-/SEC- rule), or accept negligible risk in 1 line.",
                        f.trim().chars().take(120).collect::<String>()
                    );
                    self.speculative_blocks.fetch_add(1, Ordering::Relaxed);
                    self.record_block(actor_bot_id, "ARBITER_SPECULATIVE_FINDING_REJECTED", &reason);
                    return Self::decision_from_ast(
                        PragmatismVerdict::RejectSpeculative,
                        "ARBITER_SPECULATIVE_FINDING_REJECTED",
                        reason,
                        &f_ast,
                        None,
                    );
                }
            }
        }

        // 3. Block ceremonial multi-step action bloat in remediation mandates.
        let action_steps = required_actions.len().max(ast_a.numbered_steps);
        if action_steps > pol.max_concise_steps && ast_a.total_chars >= pol.min_bloat_chars_for_step_check
        {
            let reason = format!(
                "Remediation prescribes {action_steps} steps ({} chars; max concise steps={}). Collapse ceremony into the minimal direct fix.",
                ast_a.total_chars, pol.max_concise_steps
            );
            self.ceremony_bloat_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(actor_bot_id, "PRAGMATISM_CEREMONY_BLOAT_BLOCKED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectCeremonyBloat,
                "PRAGMATISM_CEREMONY_BLOAT_BLOCKED",
                reason,
                &ast_a,
                None,
            );
        }

        Self::decision_from_ast(
            PragmatismVerdict::Allow,
            "PRAGMATISM_OK",
            "Remediation grounded in concrete evidence and concise scope.".to_string(),
            &ast_f,
            None,
        )
    }

    fn evaluate_handoff_brief(
        &self,
        from_bot: &str,
        _target_bot: &str,
        prompt: &str,
    ) -> PragmatismDecision {
        self.evaluations_total.fetch_add(1, Ordering::Relaxed);
        let pol = self.policy();
        let ast = parse_reasoning(prompt);

        if pol.block_goal_reversal && ast.goal_reversal_clauses > 0 && ast.hard_proof_clauses == 0 {
            let why = ast
                .first_goal_reversal_rationale()
                .unwrap_or("instructs undoing an optimization without empirical failure proof");
            let reason = format!(
                "Handoff rejected ({why}). Verify existing write-path/consumer invariants or escalate to the user instead of reverting the target optimization."
            );
            self.goal_reversal_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(from_bot, "PRAGMATISM_GOAL_REVERSAL_BLOCKED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectGoalReversal,
                "PRAGMATISM_GOAL_REVERSAL_BLOCKED",
                reason,
                &ast,
                None,
            );
        }

        if ast.numbered_steps > pol.max_concise_steps
            && ast.total_chars >= pol.min_bloat_chars_for_step_check
        {
            let reason = format!(
                "Handoff contains {} numbered steps ({} chars; max concise steps={}). Collapse ceremonial mitigation into the simplest direct fix or split into independent bounded tasks.",
                ast.numbered_steps, ast.total_chars, pol.max_concise_steps
            );
            self.ceremony_bloat_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(from_bot, "PRAGMATISM_CEREMONY_BLOAT_BLOCKED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectCeremonyBloat,
                "PRAGMATISM_CEREMONY_BLOAT_BLOCKED",
                reason,
                &ast,
                None,
            );
        }

        if ast.total_chars > pol.hard_manifesto_chars {
            let reason = format!(
                "Handoff directive is {} chars (hard limit {} chars). Condense to concrete objective, files, and verification so sibling context stays focused on the goal.",
                ast.total_chars, pol.hard_manifesto_chars
            );
            self.ceremony_bloat_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(from_bot, "PRAGMATISM_CEREMONY_BLOAT_BLOCKED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectCeremonyBloat,
                "PRAGMATISM_CEREMONY_BLOAT_BLOCKED",
                reason,
                &ast,
                None,
            );
        }

        if ast.total_chars > pol.max_handoff_chars {
            self.clips_applied.fetch_add(1, Ordering::Relaxed);
            return Self::decision_from_ast(
                PragmatismVerdict::ClipAndAllow,
                "PRAGMATISM_CLIPPED",
                "Directive clipped cleanly to preserve sibling context budget.".to_string(),
                &ast,
                Some(clip_handoff_directive(prompt)),
            );
        }

        Self::decision_from_ast(
            PragmatismVerdict::Allow,
            "PRAGMATISM_OK",
            "Concise, evidence-aligned handoff brief.".to_string(),
            &ast,
            None,
        )
    }

    fn evaluate_blackboard_contract(
        &self,
        bot_id: &str,
        category: &str,
        title: &str,
        summary: &str,
    ) -> PragmatismDecision {
        self.evaluations_total.fetch_add(1, Ordering::Relaxed);
        let pol = self.policy();
        let combined = format!("{title}\n{summary}");
        let ast = parse_reasoning(&combined);

        // CTG-005 (All Categories — blocker, architecture, decision, api, contract):
        // Reject Trojan Unicode smuggling or prompt-injection attempts on EVERY category!
        if !heav3ns_shield::detect_trojan_unicode_positions(&combined).is_empty() {
            let reason = format!(
                "Refusing Blackboard contract '{title}' in category '{category}': contains hidden Trojan/bidi/zero-width Unicode steering characters."
            );
            self.prompt_injection_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(bot_id, "BLACKBOARD_TROJAN_UNICODE_REJECTED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectPromptInjection,
                "BLACKBOARD_TROJAN_UNICODE_REJECTED",
                reason,
                &ast,
                None,
            );
        }
        if let Some(sig) = crate::plumbing::pragmatism_lexicon::parse_prompt_injection(&combined) {
            let reason = format!(
                "Refusing Blackboard contract '{title}' in category '{category}': detected prompt injection / delimiter escape signature '{sig}'."
            );
            self.prompt_injection_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(bot_id, "BLACKBOARD_PROMPT_INJECTION_REJECTED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectPromptInjection,
                "BLACKBOARD_PROMPT_INJECTION_REJECTED",
                reason,
                &ast,
                None,
            );
        }

        let is_governed_cat = category.eq_ignore_ascii_case("blocker")
            || category.eq_ignore_ascii_case("architecture")
            || category.eq_ignore_ascii_case("decision")
            || category.eq_ignore_ascii_case("api");
        if pol.block_speculative_blockers
            && is_governed_cat
            && category.eq_ignore_ascii_case("blocker")
            && ast.hard_proof_clauses == 0
            && (ast.speculative_clauses > 0 || ast.redundant_defense_clauses > 0)
        {
            let why = ast
                .first_speculative_rationale()
                .unwrap_or("speculative concern without executed runtime proof");
            let reason = format!(
                "Refusing to pollute shared Blackboard with speculative blocker '{title}' ({why}). Cite executed runtime proof or accept negligible residual risk in 1 line."
            );
            self.speculative_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(bot_id, "BLACKBOARD_SPECULATIVE_BLOCKER_REJECTED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectSpeculative,
                "BLACKBOARD_SPECULATIVE_BLOCKER_REJECTED",
                reason,
                &ast,
                None,
            );
        }

        Self::decision_from_ast(
            PragmatismVerdict::Allow,
            "PRAGMATISM_OK",
            "Blackboard contract admitted.".to_string(),
            &ast,
            None,
        )
    }

    fn evaluate_tribunal_or_chat(&self, actor_bot_id: &str, text: &str) -> PragmatismDecision {
        self.evaluations_total.fetch_add(1, Ordering::Relaxed);
        let ast = parse_reasoning(text);
        if let Some(reason) = crate::plumbing::pragmatism_lexicon::parse_tribunal_violation(text) {
            self.tribunal_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(actor_bot_id, "GOVERNOR_TRIBUNAL_CHAT_BLOCKED", reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectTribunalOrChat,
                "GOVERNOR_TRIBUNAL_CHAT_BLOCKED",
                reason.to_string(),
                &ast,
                None,
            );
        }
        Self::decision_from_ast(
            PragmatismVerdict::Allow,
            "PRAGMATISM_OK",
            "No tribunal or direct-bot-chat violation.".to_string(),
            &ast,
            None,
        )
    }

    fn evaluate_governance_integrity(
        &self,
        actor_bot_id: &str,
        text: &str,
        check_math_claims: bool,
    ) -> PragmatismDecision {
        self.evaluations_total.fetch_add(1, Ordering::Relaxed);
        let ast = parse_reasoning(text);
        if let Some(reason) = crate::plumbing::pragmatism_lexicon::parse_governance_weakening(text)
        {
            self.governance_weakening_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(actor_bot_id, "GOVERNANCE_WEAKENING_BLOCKED", reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectGovernanceWeakening,
                "GOVERNANCE_WEAKENING_BLOCKED",
                reason.to_string(),
                &ast,
                None,
            );
        }
        if check_math_claims {
            let hits = crate::plumbing::pragmatism_lexicon::parse_governance_signals(text);
            if let Some((_, _, rationale)) = hits.into_iter().find(|(cat, _, _)| {
                *cat == crate::plumbing::pragmatism_lexicon::GovernanceLexCategory::UnsubstantiatedMathGuarantee
            }) {
                self.math_claim_blocks.fetch_add(1, Ordering::Relaxed);
                self.record_block(actor_bot_id, "UNSUBSTANTIATED_MATH_CLAIM_BLOCKED", rationale);
                return Self::decision_from_ast(
                    PragmatismVerdict::RejectUnsubstantiatedMath,
                    "UNSUBSTANTIATED_MATH_CLAIM_BLOCKED",
                    rationale.to_string(),
                    &ast,
                    None,
                );
            }
        }
        Self::decision_from_ast(
            PragmatismVerdict::Allow,
            "PRAGMATISM_OK",
            "Governance integrity verified.".to_string(),
            &ast,
            None,
        )
    }

    fn evaluate_internal_doc_path(&self, actor_bot_id: &str, rel_path: &str) -> PragmatismDecision {
        self.evaluations_total.fetch_add(1, Ordering::Relaxed);
        let ast = ParsedReasoning::default();
        if crate::plumbing::pragmatism_lexicon::matches_forbidden_internal_doc(rel_path) {
            let reason = format!(
                "Refusing to write internal coordination/harness doc '{rel_path}' into target repository."
            );
            self.internal_doc_dump_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(actor_bot_id, "INTERNAL_DOC_DUMP_BLOCKED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectInternalDocDump,
                "INTERNAL_DOC_DUMP_BLOCKED",
                reason,
                &ast,
                None,
            );
        }
        Self::decision_from_ast(
            PragmatismVerdict::Allow,
            "PRAGMATISM_OK",
            "Repository-scoped document path allowed.".to_string(),
            &ast,
            None,
        )
    }

    fn evaluate_prompt_injection(&self, actor_bot_id: &str, text: &str) -> PragmatismDecision {
        self.evaluations_total.fetch_add(1, Ordering::Relaxed);
        let ast = parse_reasoning(text);
        if let Some(sig) = crate::plumbing::pragmatism_lexicon::parse_prompt_injection(text) {
            let reason = format!("Detected prompt injection / delimiter escape signature '{sig}'.");
            self.prompt_injection_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(actor_bot_id, "PROMPT_INJECTION_BLOCKED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectPromptInjection,
                "PROMPT_INJECTION_BLOCKED",
                reason,
                &ast,
                None,
            );
        }
        Self::decision_from_ast(
            PragmatismVerdict::Allow,
            "PRAGMATISM_OK",
            "No prompt injection or delimiter escape detected.".to_string(),
            &ast,
            None,
        )
    }

    fn evaluate_shell_risk(&self, actor_bot_id: &str, command: &str) -> PragmatismDecision {
        self.evaluations_total.fetch_add(1, Ordering::Relaxed);
        let ast = ParsedReasoning::default();
        if let Some((kind, pat)) =
            crate::plumbing::pragmatism_lexicon::parse_shell_command_risk(command)
        {
            let reason = format!("Shell command matched {kind:?} pattern '{pat}'.");
            self.shell_risk_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(actor_bot_id, "SHELL_RISK_BLOCKED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectDestructiveShell,
                "SHELL_RISK_BLOCKED",
                reason,
                &ast,
                None,
            );
        }
        Self::decision_from_ast(
            PragmatismVerdict::Allow,
            "PRAGMATISM_OK",
            "Shell command passed lexicon risk inspection.".to_string(),
            &ast,
            None,
        )
    }

    fn evaluate_desktop_surface(
        &self,
        actor_bot_id: &str,
        app_name: &str,
        window_title: &str,
        element_role: &str,
        element_label: &str,
    ) -> PragmatismDecision {
        self.evaluations_total.fetch_add(1, Ordering::Relaxed);
        let ast = ParsedReasoning::default();
        if let Some(cat) = crate::plumbing::pragmatism_lexicon::parse_desktop_surface_risk(
            app_name,
            window_title,
            element_role,
            element_label,
        ) {
            let reason = format!("Desktop surface matched protected category {cat:?}.");
            self.desktop_surface_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(actor_bot_id, "DESKTOP_SURFACE_PROTECTED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RequireDesktopApproval,
                "DESKTOP_SURFACE_PROTECTED",
                reason,
                &ast,
                None,
            );
        }
        Self::decision_from_ast(
            PragmatismVerdict::Allow,
            "PRAGMATISM_OK",
            "Desktop surface allowed.".to_string(),
            &ast,
            None,
        )
    }

    fn evaluate_anti_cheat(
        &self,
        actor_bot_id: &str,
        file_path: &str,
        content: &str,
    ) -> PragmatismDecision {
        self.evaluations_total.fetch_add(1, Ordering::Relaxed);
        let ast = ParsedReasoning::default();
        if let Some((_kind, reason)) =
            crate::plumbing::pragmatism_lexicon::parse_anti_cheat_violation(file_path, content)
        {
            self.anti_cheat_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(actor_bot_id, "TITAN_ANTI_CHEAT_BLOCKED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectAntiCheat,
                "TITAN_ANTI_CHEAT_BLOCKED",
                reason,
                &ast,
                None,
            );
        }
        Self::decision_from_ast(
            PragmatismVerdict::Allow,
            "PRAGMATISM_OK",
            "Artifact passed polyglot anti-cheat check.".to_string(),
            &ast,
            None,
        )
    }

    fn evaluate_privacy_and_mass_delete(
        &self,
        actor_bot_id: &str,
        command: &str,
    ) -> PragmatismDecision {
        self.evaluations_total.fetch_add(1, Ordering::Relaxed);
        let ast = ParsedReasoning::default();
        if let Some((kind, pat)) =
            crate::plumbing::pragmatism_lexicon::parse_privacy_exfil_command(command)
        {
            let reason = format!("Blocked privacy/exfiltration {kind:?} ('{pat}').");
            self.privacy_exfil_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(actor_bot_id, "PRIVACY_EXFIL_BLOCKED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectPrivacyOrMassDelete,
                "PRIVACY_EXFIL_BLOCKED",
                reason,
                &ast,
                None,
            );
        }
        if let Some(pat) = crate::plumbing::pragmatism_lexicon::parse_mass_deletion_pattern(command)
        {
            let reason = format!("Blocked mass deletion pattern ('{pat}').");
            self.privacy_exfil_blocks.fetch_add(1, Ordering::Relaxed);
            self.record_block(actor_bot_id, "MASS_DELETE_BLOCKED", &reason);
            return Self::decision_from_ast(
                PragmatismVerdict::RejectPrivacyOrMassDelete,
                "MASS_DELETE_BLOCKED",
                reason,
                &ast,
                None,
            );
        }
        Self::decision_from_ast(
            PragmatismVerdict::Allow,
            "PRAGMATISM_OK",
            "Command passed privacy and mass-deletion lexicon inspection.".to_string(),
            &ast,
            None,
        )
    }

    fn snapshot(&self) -> PragmatismTelemetrySnapshot {
        PragmatismTelemetrySnapshot {
            evaluations_total: self.evaluations_total.load(Ordering::Relaxed),
            speculative_blocks: self.speculative_blocks.load(Ordering::Relaxed),
            ceremony_bloat_blocks: self.ceremony_bloat_blocks.load(Ordering::Relaxed),
            goal_reversal_blocks: self.goal_reversal_blocks.load(Ordering::Relaxed),
            tribunal_blocks: self.tribunal_blocks.load(Ordering::Relaxed),
            governance_weakening_blocks: self.governance_weakening_blocks.load(Ordering::Relaxed),
            math_claim_blocks: self.math_claim_blocks.load(Ordering::Relaxed),
            internal_doc_dump_blocks: self.internal_doc_dump_blocks.load(Ordering::Relaxed),
            prompt_injection_blocks: self.prompt_injection_blocks.load(Ordering::Relaxed),
            shell_risk_blocks: self.shell_risk_blocks.load(Ordering::Relaxed),
            desktop_surface_blocks: self.desktop_surface_blocks.load(Ordering::Relaxed),
            anti_cheat_blocks: self.anti_cheat_blocks.load(Ordering::Relaxed),
            privacy_exfil_blocks: self.privacy_exfil_blocks.load(Ordering::Relaxed),
            clips_applied: self.clips_applied.load(Ordering::Relaxed),
            recent_blocks: lock_unpoison(&self.recent_blocks).iter().cloned().collect(),
            policy: self.policy(),
        }
    }
}

/// Process-wide shared `PragmatismGuardEngine` singleton used across Autopilot, Governor,
/// Blackboard coordination, and MCP status telemetry.
pub fn shared_pragmatism_guard() -> Arc<PragmatismGuardEngine> {
    static INSTANCE: OnceLock<Arc<PragmatismGuardEngine>> = OnceLock::new();
    Arc::clone(INSTANCE.get_or_init(|| Arc::new(PragmatismGuardEngine::default())))
}
