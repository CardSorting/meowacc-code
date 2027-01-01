// [LAYER: PLUMBING]
//! Canonical Repo-Only Docs Law Lexicon.
//! Centralizes forbidden internal coordination, harness, executive, arbiter, and pressure-cooker
//! markdown path inventories so target repositories never receive internal harness dumps.

pub const FORBIDDEN_INTERNAL_DOC_DIRS: &[&str] = &[
    "docs/coordination/",
    "docs/harness/",
    "docs/autopilot/",
    "docs/missions/",
    "docs/executive/",
    "docs/arbiter/",
    "docs/pressure-cooker/",
    "docs/zenith-sovereign-passes/",
    "docs/harness-evolution",
    "docs/swarm/",
    "docs/kanban/",
    "docs/blackboard/",
    "docs/looping-engineer/",
    "docs/handoffs/",
    "docs/bot-studio/",
    "coordination/",
    "harness/",
];

pub const FORBIDDEN_INTERNAL_DOC_EXACT_NAMES: &[&str] = &[
    "project_roadmap.md",
    "executive_directives.md",
    "arbiter.md",
    "agent_handoff.md",
    "stakeholder_handoff.md",
    "onboarding_dossier.md",
    "final_dossier.md",
];

pub const FORBIDDEN_INTERNAL_DOC_PREFIXES: &[&str] = &[
    "executive_order",
    "executive-order",
    "executive_assessment",
    "executive-assessment",
    "executive_directive",
    "executive-directive",
    "eo-",
    "comm-",
    "commission_",
    "commission-",
    "mandate_",
    "mandate-",
    "operational_plan",
    "operational-plan",
    "deliberation_",
    "deliberation-",
    "mission_",
    "mission-",
    "autopilot_",
    "autopilot-",
    "handoff_",
    "handoff-",
    "pm_handoff",
    "pm-handoff",
    "kanban_",
    "kanban-",
    "blackboard_",
    "blackboard-",
    "swarm_",
    "swarm-",
    "coordination_",
    "coordination-",
    "bot_coordination",
    "bot-coordination",
    "pressure_cooker",
    "pressure-cooker",
    "downward_pressure",
    "downward-pressure",
    "tribunal_",
    "tribunal-",
    "looping_engineer",
    "looping-engineer",
    "arbiter_report",
    "arbiter-report",
    "arbiter_signoff",
    "arbiter-signoff",
    "arbiter_audit",
    "arbiter-audit",
    "majo_",
    "majo-",
];

/// Returns `true` when `rel_path` matches a forbidden internal coordination/harness doc.
pub fn matches_forbidden_internal_doc(rel_path: &str) -> bool {
    let norm = rel_path
        .trim()
        .trim_start_matches("./")
        .replace('\\', "/")
        .to_ascii_lowercase();
    if !norm.ends_with(".md") && !norm.ends_with(".markdown") {
        return false;
    }
    if FORBIDDEN_INTERNAL_DOC_DIRS
        .iter()
        .any(|d| norm.starts_with(d) || norm.contains(&format!("/{d}")))
    {
        return true;
    }
    let name = norm.rsplit('/').next().unwrap_or(&norm);
    if FORBIDDEN_INTERNAL_DOC_EXACT_NAMES.contains(&name) {
        return true;
    }
    FORBIDDEN_INTERNAL_DOC_PREFIXES
        .iter()
        .any(|p| name.starts_with(p))
}
