// [LAYER: DOMAIN]
//! Pure Domain Responsibility & Ownership Map builder.
//! Detects responsibility fragmentation, concentration, and unresolved ownership.
//! Hard Invariant: 0% I/O.

use crate::domain::arch_models::{
    ClassProfile, ComplexityDistribution, EvidenceLevel, FunctionProfile, OwnershipStatus,
    ResponsibilityEntry, StateInventoryEntry, SubsystemProfile,
};
use crate::domain::graph_metrics::{CsrGraph, detect_graph_cycles};
use crate::domain::models::Zone;
use crate::plumbing::code_types::FileAnalysis;
use crate::plumbing::path_utils::{is_test_file_path, normalize_slashes};
use crate::plumbing::test_extractor::{ContractBoundary, ExtractedTestCase};
use rustc_hash::FxHashMap;
use std::collections::BTreeSet;

pub fn derive_subsystem_name(relative_path: &str, zone: Zone) -> String {
    let clean = normalize_slashes(relative_path)
        .trim_start_matches("./")
        .to_string();
    let parts: Vec<&str> = clean.split('/').collect();
    match parts.as_slice() {
        ["src", sub, ..] if parts.len() >= 3 => format!("src/{sub}"),
        ["packages", pkg, ..] => format!("packages/{pkg}"),
        ["crates", cr, ..] => format!("crates/{cr}"),
        ["tests", ..] => "tests".to_string(),
        [dir, ..] if parts.len() >= 2 => (*dir).to_string(),
        _ => format!("root:{}", zone.as_str()),
    }
}

pub fn stated_purpose_for_zone(zone: Zone, sub_name: &str) -> String {
    if sub_name == "tests" {
        return "Automated regression & contract verification".to_string();
    }
    match zone {
        Zone::Domain => "Pure business invariants, models, and domain rules (0% I/O)".to_string(),
        Zone::Core => {
            "Application orchestration coordinating domain rules via interfaces".to_string()
        }
        Zone::Infrastructure => {
            "External I/O, filesystem, network, and persistence adapters".to_string()
        }
        Zone::Plumbing => {
            "Stateless pure leaf utilities, parsers, and low-level helpers".to_string()
        }
        Zone::Ui => "CLI, formatting, and user-facing presentation/composition".to_string(),
    }
}

pub fn detect_subsystem_cycles(subsystems: &[SubsystemProfile]) -> Vec<Vec<String>> {
    let mut name_to_idx: FxHashMap<&str, usize> = FxHashMap::default();
    for (i, s) in subsystems.iter().enumerate() {
        name_to_idx.insert(s.name.as_str(), i);
    }
    let mut edges: Vec<(u32, u32)> = Vec::new();
    for (i, s) in subsystems.iter().enumerate() {
        for target in s.cross_subsystem_coupling.keys() {
            if let Some(&ti) = name_to_idx.get(target.as_str()) {
                if ti != i {
                    edges.push((i as u32, ti as u32));
                }
            }
        }
    }
    let g = CsrGraph::from_edge_list(subsystems.len(), &edges);
    detect_graph_cycles(&g)
        .into_iter()
        .map(|cyc| {
            cyc.into_iter()
                .map(|idx| subsystems[idx as usize].name.clone())
                .collect()
        })
        .collect()
}

pub fn index_tests_by_subject(
    analyses: &[FileAnalysis],
    tests: &[ExtractedTestCase],
) -> FxHashMap<String, Vec<String>> {
    let mut map: FxHashMap<String, Vec<String>> = FxHashMap::default();
    for t in tests {
        for token in &t.subject_tokens {
            map.entry(token.to_ascii_lowercase())
                .or_default()
                .push(format!("{}::{}", t.file, t.name));
        }
        if t.contract_boundary == ContractBoundary::CliContract || t.file.contains("cli_contract") {
            let label = format!("{}::{}", t.file, t.name);
            for stem in ["main", "lib", "index", "cli"] {
                map.entry(stem.to_string()).or_default().push(label.clone());
            }
        }
        if let Some(stem) = t.file.rsplit('/').next().and_then(|f| f.split('.').next()) {
            map.entry(stem.to_ascii_lowercase())
                .or_default()
                .push(format!("{}::{}", t.file, t.name));
        }
    }
    for a in analyses {
        if is_test_file_path(&a.relative_path) {
            for imp in &a.imports {
                if let Some(stem) = imp
                    .specifier
                    .rsplit('/')
                    .next()
                    .and_then(|s| s.split('.').next())
                {
                    map.entry(stem.to_ascii_lowercase())
                        .or_default()
                        .push(a.relative_path.clone());
                }
            }
        }
    }
    map
}

pub fn compute_distribution(values: &[usize], outlier_count: usize) -> ComplexityDistribution {
    if values.is_empty() {
        return ComplexityDistribution::default();
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let n = sorted.len();
    let sum: usize = sorted.iter().sum();
    let pct = |p: usize| sorted[((n - 1) * p) / 100];
    ComplexityDistribution {
        count: n,
        min: sorted[0],
        p50: pct(50),
        p90: pct(90),
        p99: pct(99),
        max: sorted[n - 1],
        mean: (sum as f64 / n as f64 * 100.0).round() / 100.0,
        outlier_count,
    }
}

pub fn build_responsibility_map(
    subsystems: &[SubsystemProfile],
    classes: &[ClassProfile],
    functions: &[FunctionProfile],
    states: &[StateInventoryEntry],
) -> Vec<ResponsibilityEntry> {
    let mut all_resps: BTreeSet<String> = BTreeSet::new();
    for f in functions {
        for r in &f.responsibility_tags {
            all_resps.insert(r.clone());
        }
    }

    let mut map = Vec::new();
    for resp in all_resps {
        let mut subs = BTreeSet::new();
        let mut impl_cls = BTreeSet::new();
        let mut perf_fns = Vec::new();
        let mut maintainers = BTreeSet::new();
        let mut exposers = BTreeSet::new();

        for f in functions {
            if f.responsibility_tags.contains(&resp) {
                subs.insert(f.subsystem.clone());
                if let Some(c) = &f.owner_class {
                    impl_cls.insert(format!("{}:{}", f.file, c));
                }
                if perf_fns.len() < 15 {
                    perf_fns.push(f.function_id.clone());
                }
                if f.visibility == "public" {
                    exposers.insert(f.function_id.clone());
                }
            }
        }
        for s in states {
            if (resp == "caching" && s.kind == "cache")
                || (resp == "persistence" && s.kind == "persistent_store")
                || (resp == "state_mutation" && s.is_mutable)
            {
                maintainers.insert(s.state_id.clone());
            }
        }

        let sub_vec: Vec<String> = subs.into_iter().collect();
        let cls_vec: Vec<String> = impl_cls.into_iter().collect();
        let is_universal_primitive = matches!(
            resp.as_str(),
            "computation" | "decision_logic" | "orchestration"
        );
        let status = if sub_vec.is_empty() && perf_fns.is_empty() {
            OwnershipStatus::Unresolved
        } else if is_universal_primitive {
            OwnershipStatus::Established
        } else if sub_vec.len() >= 3 && cls_vec.len() >= 2 {
            OwnershipStatus::Fragmented
        } else if classes
            .iter()
            .any(|c| c.is_dumping_ground && c.responsibilities.contains(&resp))
        {
            OwnershipStatus::Concentrated
        } else if sub_vec.len() == 1 || subsystems.len() <= 2 {
            OwnershipStatus::Established
        } else {
            OwnershipStatus::Unresolved
        };

        let notes = match status {
            OwnershipStatus::Established if is_universal_primitive => {
                "Distributed language primitive present across subsystems by design".to_string()
            }
            OwnershipStatus::Established => format!("Clearly owned by {}", sub_vec.join(", ")),
            OwnershipStatus::Fragmented => {
                format!("Fragmented across {} subsystems", sub_vec.len())
            }
            OwnershipStatus::Concentrated => {
                "Concentrated inside dumping-ground class(es)".to_string()
            }
            OwnershipStatus::Unresolved => {
                "Ownership cannot be conclusively established from static evidence alone"
                    .to_string()
            }
        };

        map.push(ResponsibilityEntry {
            responsibility: resp,
            status,
            owning_subsystems: sub_vec,
            implementing_classes: cls_vec,
            performing_functions: perf_fns,
            state_maintainers: maintainers.into_iter().collect(),
            external_exposers: exposers.into_iter().take(10).collect(),
            evidence: if status == OwnershipStatus::Unresolved {
                EvidenceLevel::Unknown
            } else {
                EvidenceLevel::Observed
            },
            notes,
        });
    }
    map
}
