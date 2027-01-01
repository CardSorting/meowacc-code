// [LAYER: CORE]
//! GEN-3 Looping Engineer — First Commissioned Assignment:
//! Empirically audits GEN-3 itself to establish the Founder-Independence Baseline
//! (Founder-Supplied vs Encoded-in-Architecture vs Delegated-to-Agents vs Falling-Through-Cracks).

use crate::core::joy_tools::dispatch_meow_joy_tool;
use crate::core::looping_evolution::LoopingEngineerEngine;
use crate::domain::types::looping_kb_types::FounderIndependenceAudit;
use crate::domain::types::looping_types::DecisionOwnershipKind;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use std::fs;
use std::path::Path;

impl LoopingEngineerEngine {
    /// First Commissioned Assignment: empirically audits GEN-3 itself to establish the
    /// Founder-Independence Baseline (what decisions are founder-supplied, encoded in
    /// architecture, delegated to agents, or falling through the cracks).
    pub fn audit_gen3_workspace_baseline(&self) -> Result<FounderIndependenceAudit, String> {
        let _guard = lock_unpoison(&self.state_lock);
        let now = now_ms();
        let mut rust_files = 0usize;
        let mut swift_files = 0usize;
        let mut over_800 = Vec::new();
        let mut unwrap_hotspots = Vec::new();

        scan_source_tree(
            &self.workspace_root.join("src"),
            &self.workspace_root,
            "rs",
            &mut rust_files,
            &mut over_800,
            &mut unwrap_hotspots,
        );
        scan_source_tree(
            &self.workspace_root.join("native").join("Sources"),
            &self.workspace_root,
            "swift",
            &mut swift_files,
            &mut over_800,
            &mut unwrap_hotspots,
        );
        over_800.sort();
        unwrap_hotspots.sort();
        unwrap_hotspots.truncate(12);

        let mut check_args = serde_json::Map::new();
        check_args.insert("action".to_string(), serde_json::json!("check"));
        check_args.insert("theme".to_string(), serde_json::json!("zenith"));
        check_args.insert("rot".to_string(), serde_json::json!(true));
        let joy_report =
            dispatch_meow_joy_tool(&check_args, &self.workspace_root, self.joy_engine.as_ref());
        let (joy_blocking, joy_warnings) = match joy_report {
            Ok((val, _)) => {
                let blocking = val
                    .get("summary")
                    .and_then(|s| s.get("errors").or_else(|| s.get("blocking")))
                    .or_else(|| val.get("errors").or_else(|| val.get("blockingCount")))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as usize;
                let warnings = val
                    .get("summary")
                    .and_then(|s| s.get("warnings"))
                    .or_else(|| val.get("warnings").or_else(|| val.get("warningCount")))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as usize;
                (blocking, warnings)
            }
            Err(_) => (0, 0),
        };

        let mut decision_matrix: Vec<(String, DecisionOwnershipKind, String)> = vec![
            (
                "Strategic product vision & resource budget allocation".to_string(),
                DecisionOwnershipKind::FounderSupplied,
                "Retained by founder by design (Section 7).".to_string(),
            ),
            (
                "Irreversible firewall bypass & production policy exceptions".to_string(),
                DecisionOwnershipKind::FounderSupplied,
                "Gated by single-use HMAC bypass tickets with mandatory causeOfAction (G83–G87)."
                    .to_string(),
            ),
            (
                "Architectural layer isolation & file-size caps (Joyzoning)".to_string(),
                DecisionOwnershipKind::EncodedInArchitecture,
                format!(
                    "Enforced via MEOW-JOY check ({joy_blocking} blocking, {} files > 800 lines).",
                    over_800.len()
                ),
            ),
            (
                "Zero-immunity security firewall & rogue-bot auto-rewind".to_string(),
                DecisionOwnershipKind::EncodedInArchitecture,
                "Enforced deterministically in TitanFirewallEngine + TransactionJournal + CAS (G67–G82)."
                    .to_string(),
            ),
            (
                "Bounded context compression & GLXB v2 per-bot sharded storage".to_string(),
                DecisionOwnershipKind::EncodedInArchitecture,
                "Enforced automatically in PromptCompressor + BotContextPoolStore (G111–G126)."
                    .to_string(),
            ),
            (
                "Evidence certification, rollback, and Convergence stopping gate".to_string(),
                DecisionOwnershipKind::EncodedInArchitecture,
                "Enforced independently by LoopingGovernanceGate & LoopingConvergenceGate (G127–G144)."
                    .to_string(),
            ),
            (
                "Executive authority: EO/Commission curation, Mandate lineage, PM plan review & criterion-evidenced closeout"
                    .to_string(),
                DecisionOwnershipKind::EncodedInArchitecture,
                "Enforced via ExecutiveGovernanceEngine + hash-chained FileExecutiveDirectiveStore + fail-closed PM/closeout gates.".to_string(),
            ),
            (
                "Day-to-day mission planning, PM scoping, specialist execution & bookend Arbiter QA".to_string(),
                DecisionOwnershipKind::DelegatedToAgents,
                "Delegated across MAJO CEO (Executive Authority) ↔ Project Manager (Program Management) ↔ Arbiter (Truth/DR) triangulation.".to_string(),
            ),
            (
                "Multi-cycle continuous refinement & diminishing-return self-restraint".to_string(),
                DecisionOwnershipKind::DelegatedToAgents,
                "Delegated to `looping-engineer` bot (31 Round-0 native tools, persistent GLXB v2 workstreams).".to_string(),
            ),
        ];

        if !over_800.is_empty() {
            decision_matrix.push((
                format!(
                    "Legacy files exceeding 800-line Tier-1 cap ({} files)",
                    over_800.len()
                ),
                DecisionOwnershipKind::FallingThroughCracks,
                format!(
                    "Sample: {}",
                    over_800.iter().take(4).cloned().collect::<Vec<_>>().join(", ")
                ),
            ));
        }
        if !unwrap_hotspots.is_empty() {
            decision_matrix.push((
                format!(
                    "Non-test .unwrap() density hotspots ({} files)",
                    unwrap_hotspots.len()
                ),
                DecisionOwnershipKind::FallingThroughCracks,
                format!(
                    "Sample: {}",
                    unwrap_hotspots
                        .iter()
                        .take(4)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }
        if joy_blocking > 0 {
            decision_matrix.push((
                format!("Active MEOW-JOY blocking findings ({joy_blocking})"),
                DecisionOwnershipKind::FallingThroughCracks,
                "Requires scoped remediation workstream before convergence.".to_string(),
            ));
        }

        let founder_c = decision_matrix
            .iter()
            .filter(|(_, k, _)| *k == DecisionOwnershipKind::FounderSupplied)
            .count();
        let encoded_c = decision_matrix
            .iter()
            .filter(|(_, k, _)| *k == DecisionOwnershipKind::EncodedInArchitecture)
            .count();
        let delegated_c = decision_matrix
            .iter()
            .filter(|(_, k, _)| *k == DecisionOwnershipKind::DelegatedToAgents)
            .count();
        let cracks_c = decision_matrix
            .iter()
            .filter(|(_, k, _)| *k == DecisionOwnershipKind::FallingThroughCracks)
            .count();
        let total = decision_matrix.len().max(1) as f64;
        let indep_pct = (((encoded_c + delegated_c) as f64) / total * 1000.0).round() / 10.0;

        let audit = FounderIndependenceAudit {
            audit_id: format!("gen3-audit-{now}"),
            workspace_root: self.workspace_root.to_string_lossy().to_string(),
            audited_at_ms: now,
            total_rust_files: rust_files,
            total_swift_files: swift_files,
            files_exceeding_800_lines: over_800,
            joy_blocking_findings: joy_blocking,
            joy_warning_findings: joy_warnings,
            unwrap_density_hotspots: unwrap_hotspots,
            decision_matrix,
            founder_supplied_count: founder_c,
            encoded_in_architecture_count: encoded_c,
            delegated_to_agents_count: delegated_c,
            falling_through_cracks_count: cracks_c,
            founder_independence_score_pct: indep_pct,
            summary: format!(
                "GEN-3 Baseline: {rust_files} Rust + {swift_files} Swift files | Independence {indep_pct:.1}% (encoded={encoded_c}, delegated={delegated_c}, founder={founder_c}, cracks={cracks_c}) | joy_blocking={joy_blocking}."
            ),
        };

        let mut kb = self.store.load_knowledge_base()?;
        kb.version = kb.version.max(1);
        kb.latest_founder_audit = Some(audit.clone());
        kb.updated_at_ms = now;
        self.store.save_knowledge_base(&kb)?;
        Ok(audit)
    }
}

fn scan_source_tree(
    dir: &Path,
    workspace_root: &Path,
    ext: &str,
    file_count: &mut usize,
    over_800: &mut Vec<String>,
    unwrap_hotspots: &mut Vec<String>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_source_tree(&path, workspace_root, ext, file_count, over_800, unwrap_hotspots);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some(ext) {
            continue;
        }
        *file_count += 1;
        let rel = path
            .strip_prefix(workspace_root)
            .unwrap_or(&path)
            .to_string_lossy()
            .to_string();
        if let Ok(content) = fs::read_to_string(&path) {
            let line_count = content.lines().count();
            if line_count > 800 {
                over_800.push(format!("{rel} ({line_count}L)"));
            }
            if ext == "rs" && !rel.contains("test") {
                let unwraps = content.matches(".unwrap()").count();
                if unwraps >= 6 {
                    unwrap_hotspots.push(format!("{rel} ({unwraps}x .unwrap())"));
                }
            }
        }
    }
}
