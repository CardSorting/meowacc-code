// [LAYER: PLUMBING]
//! Compile-time bundled canonical `MEOW-JOY` agent skills (`trust-integrity`, `visual-docs`, `dogfood-qa`, `zenith-long-horizon`, `pressure-cooker`).
//! Served over the versioned `meow-joy/v1` protocol (`skills.list`, `skills.get`, `skills.deploy`)
//! and CLI (`meow-joy skills`, `meow-joy trust deploy`) so any external repository or agent harness
//! can consume and deploy skills natively with ZERO duplicated Markdown files.
//! Hard Invariant: 0% I/O, zero unsafe, single source of truth via `include_str!`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSummary {
    pub name: String,
    pub version: String,
    pub summary: String,
    pub triggers: Vec<String>,
    pub references: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillDocument {
    pub name: String,
    pub version: String,
    pub summary: String,
    pub content: String,
    pub references: Vec<SkillReferenceDoc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillReferenceDoc {
    pub name: String,
    #[serde(default)]
    pub relative_path: String,
    pub content: String,
    #[serde(default)]
    pub executable: bool,
}

// --- visual-docs ---
const VISUAL_DOCS_SKILL: &str = include_str!("../../.agents/skills/visual-docs/SKILL.md");
const VISUAL_DOCS_PEDAGOGY_REF: &str =
    include_str!("../../.agents/skills/visual-docs/references/pedagogy-and-design-system.md");
const VISUAL_DOCS_FALLBACK_REF: &str =
    include_str!("../../.agents/skills/visual-docs/references/fallback-ladder-and-schemas.md");
const VISUAL_DOCS_SCRIPT: &str =
    include_str!("../../.agents/skills/visual-docs/scripts/trigger-visual-docs.sh");

// --- dogfood-qa ---
const DOGFOOD_QA_SKILL: &str = include_str!("../../.agents/skills/dogfood-qa/SKILL.md");
const DOGFOOD_QA_LEDGER_REF: &str =
    include_str!("../../.agents/skills/dogfood-qa/references/evidence-ledger-template.md");
const DOGFOOD_QA_CORPUS_REF: &str =
    include_str!("../../.agents/skills/dogfood-qa/references/regression-corpus.md");
const DOGFOOD_QA_ROT_REF: &str =
    include_str!("../../.agents/skills/dogfood-qa/references/rot-to-qa-architecture.md");
const DOGFOOD_QA_MATRIX_REF: &str =
    include_str!("../../.agents/skills/dogfood-qa/references/workflow-matrix.md");

// --- trust-integrity (Zenith Assurance Architecture) ---
const TRUST_INTEGRITY_SKILL: &str = include_str!("../../.agents/skills/trust-integrity/SKILL.md");
const TRUST_MANDATE_REF: &str =
    include_str!("../../.agents/skills/trust-integrity/mandate/charter.md");
const TRUST_METHODOLOGY_REF: &str =
    include_str!("../../.agents/skills/trust-integrity/methodology/discovery-and-threats.md");
const TRUST_VERIFICATION_REF: &str =
    include_str!("../../.agents/skills/trust-integrity/verification/evidence-and-assurance.md");
const TRUST_HARDENING_REF: &str =
    include_str!("../../.agents/skills/trust-integrity/hardening/remediation-and-supply-chain.md");
const TRUST_RESILIENCE_REF: &str =
    include_str!("../../.agents/skills/trust-integrity/resilience/observability-and-recovery.md");
const TRUST_WORKSPACE_REF: &str =
    include_str!("../../.agents/skills/trust-integrity/workspace/engineering-excellence.md");
const TRUST_REPORTING_REF: &str =
    include_str!("../../.agents/skills/trust-integrity/reporting/schemas-and-scorecards.md");
const TRUST_TEMPLATES_REF: &str =
    include_str!("../../.agents/skills/trust-integrity/templates/engagement-artifacts.md");
const TRUST_AUDIT_SCRIPT: &str =
    include_str!("../../.agents/skills/trust-integrity/scripts/run-trust-audit.sh");

// --- zenith-long-horizon ---
const ZENITH_LONG_HORIZON_SKILL: &str =
    include_str!("../../.agents/skills/zenith-long-horizon/SKILL.md");
const ZENITH_HYBRID_PATTERNS_REF: &str = include_str!(
    "../../.agents/skills/zenith-long-horizon/references/hybrid-contention-patterns.md"
);
const ZENITH_VERIFICATION_BENCH_REF: &str = include_str!(
    "../../.agents/skills/zenith-long-horizon/references/verification-economics-and-benchmarking.md"
);

// --- pressure-cooker (HEAV3NS Adversarial Engineering Skill) ---
const PRESSURE_COOKER_SKILL: &str =
    include_str!("../../.agents/skills/pressure-cooker/SKILL.md");
const PRESSURE_COOKER_DOCTRINE_REF: &str = include_str!(
    "../../.agents/skills/pressure-cooker/references/pressure-doctrine-and-engine.md"
);
const PRESSURE_COOKER_TRIBUNAL_REF: &str = include_str!(
    "../../.agents/skills/pressure-cooker/references/tribunal-and-dossier-schemas.md"
);
const PRESSURE_COOKER_SCRIPT: &str =
    include_str!("../../.agents/skills/pressure-cooker/scripts/run-pressure-cooker.sh");

/// Lists all canonical skills bundled inside this `MEOW-JOY` binary/crate.
pub fn list_bundled_skills() -> Vec<SkillSummary> {
    vec![
        SkillSummary {
            name: "trust-integrity".to_string(),
            version: "v1.0.0".to_string(),
            summary: "TRUST & INTEGRITY — Zenith Assurance Architecture: epistemic rigor (8 classifications), universal discovery, multi-dimensional threat modeling, systemic remediation, independent verification (Levels 0-5), multi-agent delegation handoffs, and reproducible repo security auditing.".to_string(),
            triggers: vec![
                "full audit, red team, harden, deep review, verify, supply-chain audit, resilience review, trust report, or continuous assurance".to_string(),
                "meow-joy trust scan / report / verify / decide / deploy".to_string(),
                "delegating security, integrity, or workspace hardening across agents".to_string(),
            ],
            references: vec![
                "mandate/charter.md".to_string(),
                "methodology/discovery-and-threats.md".to_string(),
                "verification/evidence-and-assurance.md".to_string(),
                "hardening/remediation-and-supply-chain.md".to_string(),
                "resilience/observability-and-recovery.md".to_string(),
                "workspace/engineering-excellence.md".to_string(),
                "reporting/schemas-and-scorecards.md".to_string(),
                "templates/engagement-artifacts.md".to_string(),
                "scripts/run-trust-audit.sh".to_string(),
            ],
        },
        SkillSummary {
            name: "visual-docs".to_string(),
            version: "v1.0.0".to_string(),
            summary: "Show, Less Tell visual documentation trigger, 4-tier fallback ladder (AI image -> deterministic 16:9 SVG -> Generative UI -> Mermaid), SemVer doc/visual versioning, and non-destructive archive-and-seal sweeper.".to_string(),
            triggers: vec![
                "docs.check passed with visualReadiness.visualTriggerReady".to_string(),
                "docs.check reports archiveSweepRecommended".to_string(),
                "completed README, ADR, benchmark report, or architecture guide".to_string(),
            ],
            references: vec![
                "references/pedagogy-and-design-system.md".to_string(),
                "references/fallback-ladder-and-schemas.md".to_string(),
                "scripts/trigger-visual-docs.sh".to_string(),
            ],
        },
        SkillSummary {
            name: "dogfood-qa".to_string(),
            version: "v1.0.0".to_string(),
            summary: "Evidence-driven product dogfooding, risk-based layered validation (Layers 1-5), cross-workspace test suite sweeping, and non-destructive doc/visual archive sealing.".to_string(),
            triggers: vec![
                "auditing product reliability or reproducing defects".to_string(),
                "validating changes by blast radius".to_string(),
                "sweeping redundant or flaky tests".to_string(),
            ],
            references: vec![
                "references/evidence-ledger-template.md".to_string(),
                "references/regression-corpus.md".to_string(),
                "references/rot-to-qa-architecture.md".to_string(),
                "references/workflow-matrix.md".to_string(),
            ],
        },
        SkillSummary {
            name: "zenith-long-horizon".to_string(),
            version: "v1.0.0".to_string(),
            summary: "Long-horizon multi-runtime agentic engineering doctrine: fixed-floor invariants, hybrid hot-path contention avoidance, bounded state & ABA-safe registries, deterministic concurrency barriers, and empirical benchmarking.".to_string(),
            triggers: vec![
                "multi-pass architectural refactoring or complexity/state hardening".to_string(),
                "resolving worker/DO contention, saturation, or deadlocks".to_string(),
                "long-horizon empirical benchmarking and 3-methodology documentation".to_string(),
            ],
            references: vec![
                "references/hybrid-contention-patterns.md".to_string(),
                "references/verification-economics-and-benchmarking.md".to_string(),
            ],
        },
        SkillSummary {
            name: "pressure-cooker".to_string(),
            version: "v1.0.0".to_string(),
            summary: "PRESSURE-COOKER (HEAV3NS Transferable Adversarial Engineering Skill): MAJO: DOWNWARD PRESSURE maximum-pressure adversarial examination, 9 immutable principles, E0-E4 evidence discipline, 9-stage Pressure Engine, 9-perspective Tribunal, mandatory remediation, recursive reviewer scrutiny, quality ceiling determination, and 14-section Final Dossier.".to_string(),
            triggers: vec![
                "MAJO: DOWNWARD PRESSURE".to_string(),
                "adversarial examination, recursive verification, forced remediation, or ceiling determination".to_string(),
                "meow-joy pressure invoke / tribunal / finding / verify / recursive / ceiling / gate / dossier".to_string(),
            ],
            references: vec![
                "references/pressure-doctrine-and-engine.md".to_string(),
                "references/tribunal-and-dossier-schemas.md".to_string(),
                "scripts/run-pressure-cooker.sh".to_string(),
            ],
        },
    ]
}

fn ref_doc(relative_path: &str, content: &str, executable: bool) -> SkillReferenceDoc {
    let name = relative_path
        .rsplit('/')
        .next()
        .unwrap_or(relative_path)
        .to_string();
    SkillReferenceDoc {
        name,
        relative_path: relative_path.to_string(),
        content: content.to_string(),
        executable,
    }
}

/// Retrieves a bundled canonical skill by name (case-insensitive, supports hyphen or underscore).
pub fn get_bundled_skill(name: &str, include_references: bool) -> Option<SkillDocument> {
    let norm = name.trim().to_ascii_lowercase().replace('_', "-");
    match norm.as_str() {
        "trust-integrity" | "trust" | "security" | "zenith-trust" => Some(SkillDocument {
            name: "trust-integrity".to_string(),
            version: "v1.0.0".to_string(),
            summary: "TRUST & INTEGRITY — Zenith Assurance Architecture for universal security, integrity, resilience, and workspace-wide engineering excellence.".to_string(),
            content: TRUST_INTEGRITY_SKILL.to_string(),
            references: if include_references {
                vec![
                    ref_doc("mandate/charter.md", TRUST_MANDATE_REF, false),
                    ref_doc("methodology/discovery-and-threats.md", TRUST_METHODOLOGY_REF, false),
                    ref_doc("verification/evidence-and-assurance.md", TRUST_VERIFICATION_REF, false),
                    ref_doc("hardening/remediation-and-supply-chain.md", TRUST_HARDENING_REF, false),
                    ref_doc("resilience/observability-and-recovery.md", TRUST_RESILIENCE_REF, false),
                    ref_doc("workspace/engineering-excellence.md", TRUST_WORKSPACE_REF, false),
                    ref_doc("reporting/schemas-and-scorecards.md", TRUST_REPORTING_REF, false),
                    ref_doc("templates/engagement-artifacts.md", TRUST_TEMPLATES_REF, false),
                    ref_doc("scripts/run-trust-audit.sh", TRUST_AUDIT_SCRIPT, true),
                ]
            } else {
                Vec::new()
            },
        }),
        "visual-docs" | "visual" => Some(SkillDocument {
            name: "visual-docs".to_string(),
            version: "v1.0.0".to_string(),
            summary: "Show, Less Tell visual documentation, 4-tier fallback ladder, versioning, and sealed archive sweeper.".to_string(),
            content: VISUAL_DOCS_SKILL.to_string(),
            references: if include_references {
                vec![
                    ref_doc("references/pedagogy-and-design-system.md", VISUAL_DOCS_PEDAGOGY_REF, false),
                    ref_doc("references/fallback-ladder-and-schemas.md", VISUAL_DOCS_FALLBACK_REF, false),
                    ref_doc("scripts/trigger-visual-docs.sh", VISUAL_DOCS_SCRIPT, true),
                ]
            } else {
                Vec::new()
            },
        }),
        "dogfood-qa" | "dogfood" | "qa" => Some(SkillDocument {
            name: "dogfood-qa".to_string(),
            version: "v1.0.0".to_string(),
            summary: "Principal QA, evidence-driven product dogfooding, and risk-based regression economics.".to_string(),
            content: DOGFOOD_QA_SKILL.to_string(),
            references: if include_references {
                vec![
                    ref_doc("references/evidence-ledger-template.md", DOGFOOD_QA_LEDGER_REF, false),
                    ref_doc("references/regression-corpus.md", DOGFOOD_QA_CORPUS_REF, false),
                    ref_doc("references/rot-to-qa-architecture.md", DOGFOOD_QA_ROT_REF, false),
                    ref_doc("references/workflow-matrix.md", DOGFOOD_QA_MATRIX_REF, false),
                ]
            } else {
                Vec::new()
            },
        }),
        "zenith-long-horizon" | "zenith" | "long-horizon" => Some(SkillDocument {
            name: "zenith-long-horizon".to_string(),
            version: "v1.0.0".to_string(),
            summary: "Long-horizon multi-runtime agentic engineering doctrine: fixed-floor invariants, hybrid hot-path contention avoidance, ABA-safe registries, and empirical benchmarking.".to_string(),
            content: ZENITH_LONG_HORIZON_SKILL.to_string(),
            references: if include_references {
                vec![
                    ref_doc("references/hybrid-contention-patterns.md", ZENITH_HYBRID_PATTERNS_REF, false),
                    ref_doc("references/verification-economics-and-benchmarking.md", ZENITH_VERIFICATION_BENCH_REF, false),
                ]
            } else {
                Vec::new()
            },
        }),
        "pressure-cooker" | "pressure" | "majo" | "downward-pressure" | "pressurecooker" => {
            Some(SkillDocument {
                name: "pressure-cooker".to_string(),
                version: "v1.0.0".to_string(),
                summary: "PRESSURE-COOKER (HEAV3NS Transferable Adversarial Engineering Skill): MAJO: DOWNWARD PRESSURE maximum-pressure adversarial examination with mandatory remediation, recursive verification, and 14-section Final Dossier.".to_string(),
                content: PRESSURE_COOKER_SKILL.to_string(),
                references: if include_references {
                    vec![
                        ref_doc(
                            "references/pressure-doctrine-and-engine.md",
                            PRESSURE_COOKER_DOCTRINE_REF,
                            false,
                        ),
                        ref_doc(
                            "references/tribunal-and-dossier-schemas.md",
                            PRESSURE_COOKER_TRIBUNAL_REF,
                            false,
                        ),
                        ref_doc("scripts/run-pressure-cooker.sh", PRESSURE_COOKER_SCRIPT, true),
                    ]
                } else {
                    Vec::new()
                },
            })
        }
        _ => None,
    }
}
