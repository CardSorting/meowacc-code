// [LAYER: DOMAIN]
//! Pure Domain models & verdict synthesis for `meow-joy doctor`:
//! unified 5-pillar workspace diagnostic report (Architecture/Rot, Security/Trust,
//! Docs Sovereignty, Build Hygiene, and Agent Skill Readiness).
//! Hard Invariant: 0% I/O.

use crate::domain::docs_rules::DocsCheckReport;
use crate::domain::hygiene_models::HygieneSweepReport;
use crate::domain::models::AuditReport;
use crate::domain::trust_models::{SkillDeployReport, ZenithReviewReport};
use serde::{Deserialize, Serialize};

pub const DOCTOR_SCHEMA_VERSION: &str = "meow-joy/doctor-v1";
pub const INIT_SCHEMA_VERSION: &str = "meow-joy/init-v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceInitReport {
    pub schema_version: String,
    pub target_dir: String,
    pub skills_deploy: SkillDeployReport,
    pub arch_baseline_id: Option<String>,
    pub trust_engagement_id: Option<String>,
    pub trust_merkle_root: Option<String>,
    pub doctor: WorkspaceDoctorReport,
    pub warnings: Vec<String>,
    pub duration_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorPillar {
    pub id: String,
    pub name: String,
    pub status: String, // "PASS" | "WARN" | "FAIL"
    pub summary: String,
    #[serde(default)]
    pub next_command: Option<String>,
}

pub fn build_arch_pillar(root_dir: &str, res: Result<AuditReport, String>) -> DoctorPillar {
    match res {
        Ok(rep) => DoctorPillar {
            id: "arch-rot".to_string(),
            name: "Architecture & Repo Rot".to_string(),
            status: if rep.summary.passed { "PASS" } else { "FAIL" }.to_string(),
            summary: format!(
                "{} | Stability {:.1}% | Rot {:.1}% | {} violation(s)",
                rep.summary.status,
                rep.summary.stability_score,
                rep.summary.rot_index,
                rep.summary.violation_count
            ),
            next_command: (!rep.summary.passed)
                .then(|| format!("meow-joy check {root_dir} --rot --doctor --theme zenith")),
        },
        Err(e) => DoctorPillar {
            id: "arch-rot".to_string(),
            name: "Architecture & Repo Rot".to_string(),
            status: "FAIL".to_string(),
            summary: e,
            next_command: Some(format!("meow-joy check {root_dir} --theme zenith")),
        },
    }
}

pub fn build_trust_pillar(root_dir: &str, res: Result<ZenithReviewReport, String>) -> DoctorPillar {
    match res {
        Ok(rev) => {
            let warn_count = rev.checks.iter().filter(|c| c.status == "WARN").count();
            let status = if rev.verdict != "READY_QUALIFIED" {
                "FAIL"
            } else if warn_count > 0 {
                "WARN"
            } else {
                "PASS"
            };
            DoctorPillar {
                id: "trust-security".to_string(),
                name: "Security & Trust Assurance".to_string(),
                status: status.to_string(),
                summary: format!(
                    "Verdict {} | {} blocking | {} §42 trigger(s)",
                    rev.verdict, rev.blocking_reasons.len(), rev.reassessment_triggers.len()
                ),
                next_command: (status != "PASS")
                    .then(|| format!("meow-joy trust scan {root_dir} --save && meow-joy trust zenith-review {root_dir}")),
            }
        }
        Err(e) => DoctorPillar {
            id: "trust-security".to_string(),
            name: "Security & Trust Assurance".to_string(),
            status: "FAIL".to_string(),
            summary: e,
            next_command: Some(format!("meow-joy trust scan {root_dir} --mode full-audit")),
        },
    }
}

pub fn build_docs_pillar(root_dir: &str, res: Result<DocsCheckReport, String>) -> DoctorPillar {
    match res {
        Ok(doc) => {
            let issue_count = doc.missing_docs.len()
                + doc.missing_headers.len()
                + doc.missing_sections.len()
                + doc.broken_links.len();
            DoctorPillar {
                id: "docs-sovereignty".to_string(),
                name: "Documentation Sovereignty".to_string(),
                status: if doc.passed { "PASS" } else { "FAIL" }.to_string(),
                summary: format!(
                    "{} markdown file(s) | {} issue(s) | {} link(s) checked",
                    doc.markdown_files_scanned, issue_count, doc.links_checked
                ),
                next_command: (!doc.passed).then(|| format!("meow-joy docs-check {root_dir}")),
            }
        }
        Err(e) => DoctorPillar {
            id: "docs-sovereignty".to_string(),
            name: "Documentation Sovereignty".to_string(),
            status: "WARN".to_string(),
            summary: e,
            next_command: Some(format!("meow-joy docs-check {root_dir}")),
        },
    }
}

pub fn build_hygiene_pillar(
    root_dir: &str,
    res: Result<HygieneSweepReport, String>,
) -> DoctorPillar {
    match res {
        Ok(hyg) => {
            let mb = hyg.reclaimable_bytes as f64 / (1024.0 * 1024.0);
            let status = if mb >= 2048.0 { "WARN" } else { "PASS" };
            DoctorPillar {
                id: "build-hygiene".to_string(),
                name: "Workspace Build Hygiene".to_string(),
                status: status.to_string(),
                summary: format!(
                    "{:.1} MB reclaimable ({} candidate(s), disk pressure: {})",
                    mb,
                    hyg.removed_items.len(),
                    hyg.disk_pressure.as_str()
                ),
                next_command: (status != "PASS")
                    .then(|| format!("meow-joy hygiene sweep {root_dir}")),
            }
        }
        Err(e) => DoctorPillar {
            id: "build-hygiene".to_string(),
            name: "Workspace Build Hygiene".to_string(),
            status: "WARN".to_string(),
            summary: e,
            next_command: Some(format!("meow-joy hygiene audit {root_dir}")),
        },
    }
}

pub fn build_skills_pillar(root_dir: &str, missing_skills: &[&str]) -> DoctorPillar {
    DoctorPillar {
        id: "agent-skills".to_string(),
        name: "Agent Skill Readiness".to_string(),
        status: if missing_skills.is_empty() {
            "PASS"
        } else {
            "WARN"
        }
        .to_string(),
        summary: if missing_skills.is_empty() {
            "All 5 canonical MEOW-JOY skills installed in .agents/skills/".to_string()
        } else {
            format!(
                "Missing skill(s) in .agents/skills/: {}",
                missing_skills.join(", ")
            )
        },
        next_command: (!missing_skills.is_empty())
            .then(|| format!("meow-joy skills deploy all {root_dir} --scaffold")),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceDoctorReport {
    pub schema_version: String,
    pub engine_version: String,
    pub root_dir: String,
    pub verdict: String, // "HEALTHY_QUALIFIED" | "ATTENTION_NEEDED" | "ACTION_REQUIRED"
    pub pass_count: usize,
    pub warn_count: usize,
    pub fail_count: usize,
    pub pillars: Vec<DoctorPillar>,
    pub next_actions: Vec<String>,
    pub qualification_note: String,
    pub duration_ms: f64,
}

/// Synthesizes a qualified, honest `WorkspaceDoctorReport` from observed pillar checks.
pub fn synthesize_doctor_report(
    root_dir: String,
    pillars: Vec<DoctorPillar>,
    duration_ms: f64,
) -> WorkspaceDoctorReport {
    let pass_count = pillars.iter().filter(|p| p.status == "PASS").count();
    let warn_count = pillars.iter().filter(|p| p.status == "WARN").count();
    let fail_count = pillars.iter().filter(|p| p.status == "FAIL").count();

    let verdict = if fail_count > 0 {
        "ACTION_REQUIRED"
    } else if warn_count > 0 {
        "ATTENTION_NEEDED"
    } else {
        "HEALTHY_QUALIFIED"
    };

    let next_actions: Vec<String> = pillars
        .iter()
        .filter(|p| p.status != "PASS")
        .filter_map(|p| p.next_command.clone())
        .collect();

    WorkspaceDoctorReport {
        schema_version: DOCTOR_SCHEMA_VERSION.to_string(),
        engine_version: env!("CARGO_PKG_VERSION").to_string(),
        root_dir,
        verdict: verdict.to_string(),
        pass_count,
        warn_count,
        fail_count,
        pillars,
        next_actions,
        qualification_note: "Static workspace diagnosis covers repository architecture, security signals, docs, build hygiene, and agent skills; runtime infrastructure and live tests remain outside static scope.".to_string(),
        duration_ms,
    }
}
