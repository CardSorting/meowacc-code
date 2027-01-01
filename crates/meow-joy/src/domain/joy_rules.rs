// [LAYER: DOMAIN]
//! Canonical Joyzoning invariants: path-to-zone inference, forbidden Domain I/O specifiers,
//! cross-zone dependency matrix, deterministic finding IDs, and SPI-xxx explain catalog.

use crate::domain::models::{StabilityConfig, Zone};
use crate::plumbing::path_utils::{matches_glob_pattern, normalize_slashes};
use crate::plumbing::rot_healer::blake3_hex;

const FORBIDDEN_DOMAIN_IO_SPECIFIERS: &[&str] = &[
    "fs",
    "node:fs",
    "fs/promises",
    "node:fs/promises",
    "http",
    "node:http",
    "https",
    "node:https",
    "net",
    "node:net",
    "dgram",
    "node:dgram",
    "child_process",
    "node:child_process",
    "tls",
    "node:tls",
    "dns",
    "node:dns",
    "axios",
    "node-fetch",
    "undici",
    "pg",
    "mysql",
    "mysql2",
    "sqlite3",
    "better-sqlite3",
    "redis",
    "ioredis",
    "mongodb",
    "mongoose",
    "prisma",
    "@prisma/client",
    "requests",
    "urllib",
    "httpx",
    "aiohttp",
    "psycopg2",
    "sqlalchemy",
    "net/http",
    "database/sql",
    "os/exec",
    "java.io",
    "java.nio",
    "java.net",
    "java.sql",
    "javax.sql",
    "std::fs",
    "std::net",
    "std::process",
    "tokio::fs",
    "tokio::net",
    "reqwest",
    "sqlx",
    "ignore",
    "subprocess",
    "socket",
    "shutil",
];

pub fn infer_zone_from_path(relative_path: &str, config: &StabilityConfig) -> Option<Zone> {
    let clean = normalize_slashes(relative_path)
        .trim_start_matches("./")
        .to_string();

    for (zone_key, layer_cfg) in &config.layers {
        let Some(zone) = Zone::from_name(zone_key) else {
            continue;
        };
        for pattern in &layer_cfg.paths {
            if matches_glob_pattern(&clean, pattern) {
                return Some(zone);
            }
        }
    }
    None
}

pub fn suggest_zone_from_metrics(io_entropy: f64, logic_density: f64, extension: &str) -> Zone {
    if matches!(
        extension,
        ".md" | ".html" | ".vue" | ".svelte" | ".tsx" | ".jsx"
    ) {
        return Zone::Ui;
    }
    if io_entropy > 0.08 {
        Zone::Infrastructure
    } else if logic_density > 0.12 {
        Zone::Domain
    } else {
        Zone::Core
    }
}

pub fn is_forbidden_domain_io_specifier(specifier: &str) -> bool {
    let clean = specifier.trim();
    FORBIDDEN_DOMAIN_IO_SPECIFIERS.iter().any(|&bad| {
        clean == bad
            || clean.starts_with(&format!("{bad}/"))
            || clean.starts_with(&format!("{bad}::"))
            || clean.starts_with(&format!("{bad}."))
    })
}

/// Evaluates whether a dependency from `source_zone` to `target_zone` violates Joyzoning boundaries.
/// Returns `Some((code, reason))` if forbidden.
pub fn evaluate_zone_dependency(
    source_zone: Zone,
    target_zone: Zone,
    is_composition_root: bool,
) -> Option<(&'static str, String)> {
    if is_composition_root || source_zone == target_zone {
        return None;
    }
    match (source_zone, target_zone) {
        (Zone::Plumbing, _) => Some((
            "SPI-206",
            format!(
                "PLUMBING is a stateless leaf zone and cannot import from {}",
                target_zone.as_str().to_uppercase()
            ),
        )),
        (Zone::Domain, Zone::Infrastructure | Zone::Ui | Zone::Core) => Some((
            "SPI-206",
            format!(
                "DOMAIN cannot import from {} (domain must remain pure & dependency-inverted)",
                target_zone.as_str().to_uppercase()
            ),
        )),
        (Zone::Core, Zone::Ui) => Some((
            "SPI-206",
            "CORE cannot import from UI (UI calls CORE, never the reverse)".to_string(),
        )),
        (Zone::Core, Zone::Infrastructure) => Some((
            "SPI-205",
            "CORE imports concrete INFRASTRUCTURE directly; depend on a Domain interface trait instead".to_string(),
        )),
        (Zone::Infrastructure, Zone::Ui) => Some((
            "SPI-206",
            "INFRASTRUCTURE cannot import from UI".to_string(),
        )),
        (Zone::Ui, Zone::Infrastructure) => Some((
            "SPI-206",
            "UI cannot import directly from INFRASTRUCTURE; route through CORE".to_string(),
        )),
        _ => None,
    }
}

pub fn stable_finding_id(code: &str, file: &str, line: usize, message: &str) -> String {
    let raw = format!("{code}|{file}|{line}|{message}");
    let hex = blake3_hex(raw.as_bytes());
    format!("f_{}", &hex[..12])
}

#[derive(Debug, Clone)]
pub struct RuleExplanation {
    pub code: &'static str,
    pub title: &'static str,
    pub sop: &'static str,
    pub remediation: &'static str,
    pub rationale: &'static str,
}

pub fn explain_rule(code: &str) -> Option<RuleExplanation> {
    let upper = code.trim().to_ascii_uppercase();
    match upper.as_str() {
        "SPI-100" => Some(RuleExplanation {
            code: "SPI-100",
            title: "Missing [LAYER: <ZONE>] Header Tag",
            sop: "SOP: STAMP_HEADER",
            remediation: "Run `meow-joy heal <dir>` to stamp the matching [LAYER: <ZONE>] header at line 1.",
            rationale: "Every source file declares its architectural zone explicitly in its header.",
        }),
        "SPI-101" => Some(RuleExplanation {
            code: "SPI-101",
            title: "Geographic Misalignment (PGA Violation)",
            sop: "SOP: ALIGN_GEOGRAPHY",
            remediation: "Move the file to the directory matching its [LAYER] tag or run `meow-joy heal <dir>`.",
            rationale: "A file's physical directory must match its declared architectural zone.",
        }),
        "SPI-102" => Some(RuleExplanation {
            code: "SPI-102",
            title: "Excessive Relative Import Depth (> 3 parent hops)",
            sop: "SOP: FLATTEN_IMPORT",
            remediation: "Use path aliases (`@domain/`, `crate::domain::`) or flatten directory nesting.",
            rationale: "Deep `../../../../` traversals signal tangled module hierarchy.",
        }),
        "SPI-103" => Some(RuleExplanation {
            code: "SPI-103",
            title: "Zombie Export / Unused Public Symbol",
            sop: "SOP: PRUNE_ROT",
            remediation: "Delete the unused exported symbol or make it private if only used locally.",
            rationale: "Unconsumed exports accumulate dead API surface and mask dead code.",
        }),
        "SPI-105" => Some(RuleExplanation {
            code: "SPI-105",
            title: "Domain I/O Purity Violation",
            sop: "SOP: EXTRACT_PORT",
            remediation: "Define an interface trait in `src/domain/interfaces/` and move concrete I/O to `src/infrastructure/`.",
            rationale: "Domain modules must maintain 0% I/O so business logic stays deterministic and testable.",
        }),
        "SPI-106" => Some(RuleExplanation {
            code: "SPI-106",
            title: "Stateful Plumbing Violation",
            sop: "SOP: PURIFY_PLUMBING",
            remediation: "Remove mutable top-level `let`/`var`/`static mut` state from PLUMBING modules.",
            rationale: "PLUMBING must remain completely stateless.",
        }),
        "SPI-109" => Some(RuleExplanation {
            code: "SPI-109",
            title: "Cross-Module Silent Function Clone",
            sop: "SOP: DEDUPLICATE_CLONE",
            remediation: "Extract the duplicated pure function into a shared PLUMBING or DOMAIN helper.",
            rationale: "Copy-pasted logic across modules diverges silently during bug fixes.",
        }),
        "SPI-112" => Some(RuleExplanation {
            code: "SPI-112",
            title: "Dead / Unused Import Binding",
            sop: "SOP: PRUNE_ROT",
            remediation: "Delete the unused import binding or run `meow-joy heal <dir> --rot`.",
            rationale: "Unused imports inflate the dependency graph and mask unreachable islands.",
        }),
        "SPI-113" => Some(RuleExplanation {
            code: "SPI-113",
            title: "Dead Internal Declaration",
            sop: "SOP: PRUNE_ROT",
            remediation: "Delete the unreferenced internal function or class outright.",
            rationale: "Orphaned internal functions and classes create silent maintenance sediment.",
        }),
        "SPI-114" => Some(RuleExplanation {
            code: "SPI-114",
            title: "Legacy Sediment / Dead Branch / Commented-Out Code Tomb",
            sop: "SOP: EXCAVATE_LEGACY",
            remediation: "Delete obsolete `@deprecated` shims, unreachable branches, and commented-out code blocks.",
            rationale: "Legacy fallbacks and dead branches accumulate when agents avoid clean deletion.",
        }),
        "SPI-115" => Some(RuleExplanation {
            code: "SPI-115",
            title: "Dead Feature Island / Test-Only Dead Feature",
            sop: "SOP: PRUNE_DEAD_FEATURE",
            remediation: "Wire the module subgraph into a production entrypoint or delete the entire dead island.",
            rationale: "Unreachable subgraphs waste context and testing effort while serving zero production traffic.",
        }),
        "SPI-116" => Some(RuleExplanation {
            code: "SPI-116",
            title: "Barrel Rot / Hollow Forwarding Barrel Class",
            sop: "SOP: COLLAPSE_BARREL",
            remediation: "Remove dead barrel re-exports, collapse hollow pass-through modules, and replace static/proxy barrel classes with direct exports.",
            rationale: "Hollow barrels obscure real coupling and artificially keep dead modules alive.",
        }),
        "SPI-201" => Some(RuleExplanation {
            code: "SPI-201",
            title: "Circular Runtime Dependency Cycle",
            sop: "SOP: BREAK_CYCLE",
            remediation: "Extract shared contracts into `domain/interfaces/` or pure helpers into `plumbing/`.",
            rationale: "Cycles cause initialization bugs, tight coupling, and unbounded blast radius.",
        }),
        "SPI-203" => Some(RuleExplanation {
            code: "SPI-203",
            title: "Fat Module / Monolith Size Cap",
            sop: "SOP: DECOMPOSE_MODULE",
            remediation: "Split cohesive helper islands into dedicated submodules to stay <= 800 lines (Tier 1).",
            rationale: "Small, sharp modules keep cognitive and LLM context overhead bounded.",
        }),
        "SPI-205" => Some(RuleExplanation {
            code: "SPI-205",
            title: "Contractual Sovereignty Violation (Core -> Concrete Infrastructure)",
            sop: "SOP: INVERT_DEPENDENCY",
            remediation: "Depend on a trait/interface in `src/domain/interfaces/` instead of concrete `infrastructure`.",
            rationale: "Dependency inversion keeps orchestration independent of concrete I/O adapters.",
        }),
        "SPI-206" => Some(RuleExplanation {
            code: "SPI-206",
            title: "Forbidden Cross-Zone Boundary Import",
            sop: "SOP: ENFORCE_ZONE_BOUNDARY",
            remediation: "Route interactions along permitted directional edges (UI -> CORE -> DOMAIN -> PLUMBING; INFRA -> DOMAIN).",
            rationale: "Strict directional boundaries prevent architectural decay.",
        }),
        "SPI-207" => Some(RuleExplanation {
            code: "SPI-207",
            title: "High Topological Hubbiness (Gini Coefficient Alert)",
            sop: "SOP: OBSERVE_TELEMETRY",
            remediation: "Informational topology telemetry (ADR-0003); split god-modules only when cohesion degrades.",
            rationale: "Measures skew of fan-in concentration across the dependency graph.",
        }),
        "SPI-303" => Some(RuleExplanation {
            code: "SPI-303",
            title: "Extreme Cognitive Complexity / Maintainability Alert",
            sop: "SOP: SIMPLIFY_HOTSPOT",
            remediation: "Flatten nested control flow and extract pure domain/plumbing helpers.",
            rationale: "Very low Maintainability Index combined with high cognitive complexity predicts defect density.",
        }),
        "ZENITH" => Some(RuleExplanation {
            code: "ZENITH",
            title: "Bounded Self-Judging Zenith Convergence Protocol",
            sop: "Observe -> Excavate -> Fortify -> Transcend -> Self-Judge -> Stop on Gravity Exhaustion",
            remediation: "Run `meow-joy zenith start <dir> --id z1` and iterate `meow-joy zenith observe z1 <dir>` until verdict signals STOP.",
            rationale: "Escalates quality rigor systematically while mathematically preventing infinite churn loops.",
        }),
        _ => None,
    }
}
