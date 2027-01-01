// [LAYER: DOMAIN]
//! Pure Domain Semantic Test Suite Sweeper & Consolidator Engine (`sweep_rules`).
//! Classifies tests by behavioral contract boundary, detects structural & semantic duplication,
//! protects independent CLI/Domain/Integration/Concurrency contracts, integrates blast-radius
//! safety checks, deducts non-overlapping savings, and respects hash-validated knowledge records.
//! Hard Invariant: 0% I/O.

use crate::domain::sweep_models::{
    ClassifiedTestRecord, ContractBoundary, ExtractedTestCase, SweepFinding, SweepFindingKind,
    SweepKnowledgeBase, SweepProposal, SweepSavingsSummary, SweepTelemetry, TestValueClass,
    WorkspaceSweepReport, WorkspaceTestInventory,
};
use crate::plumbing::rot_healer::blake3_hex;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub struct SweepAnalysisInput<'a> {
    pub workspace_name: String,
    pub root_dir: String,
    pub mode: String,
    pub tests: &'a [ExtractedTestCase],
    pub unused_test_helper_files: &'a [String],
    pub ci_files: &'a [String],
    pub ci_referenced_paths: &'a HashSet<String>,
    pub test_file_blast_radius: &'a HashMap<String, Vec<String>>,
    pub knowledge: &'a SweepKnowledgeBase,
    pub telemetry: SweepTelemetry,
}

pub fn analyze_workspace_tests(input: SweepAnalysisInput<'_>) -> WorkspaceSweepReport {
    let tests = input.tests;
    let mut inventory = WorkspaceTestInventory::default();
    let mut detected_languages = BTreeSet::new();
    let mut detected_frameworks = BTreeSet::new();
    let mut test_files = BTreeSet::new();

    for t in tests {
        test_files.insert(t.file.as_str());
        detected_languages.insert(t.language.clone());
        detected_frameworks.insert(t.framework.clone());
        inventory.total_tests += 1;
        inventory.total_test_lines += t.line_count;
        inventory.total_assertions += t.assertion_count;
        if t.spawns_subprocess {
            inventory.subprocess_test_count += 1;
        }
        *inventory.by_language.entry(t.language.clone()).or_insert(0) += 1;
        *inventory
            .by_framework
            .entry(t.framework.clone())
            .or_insert(0) += 1;
        *inventory
            .by_contract_boundary
            .entry(t.contract_boundary.as_str().to_string())
            .or_insert(0) += 1;
    }
    inventory.total_test_files = test_files.len();

    let mut findings: Vec<SweepFinding> = Vec::new();
    let mut proposals: Vec<SweepProposal> = Vec::new();
    let mut test_class_overrides: HashMap<String, (TestValueClass, String)> = HashMap::new();
    let mut paired_pairs: HashSet<(usize, usize)> = HashSet::new();

    // 1. Low-value no-assertion tests, excessive mocking, and flakiness hazards
    for t in tests {
        if t.assertion_count == 0 && t.contract_boundary != ContractBoundary::ShellWrapper {
            findings.push(make_finding(
                SweepFindingKind::LowValueNoAssertions,
                "MEDIUM",
                &t.file,
                t.line,
                format!("Test `{}` has 0 detectable assertions", t.name),
                "No assertion macros or expect() calls detected in test body; verify whether it protects a concrete invariant.".to_string(),
                vec![format!("{}:{} ({})", t.file, t.line, t.name)],
            ));
            test_class_overrides.entry(t.test_id.clone()).or_insert((
                TestValueClass::Improve,
                "Zero assertions detected".to_string(),
            ));
        }

        if t.mock_count >= 5 && t.assertion_count <= 1 {
            findings.push(make_finding(
                SweepFindingKind::ExcessiveInfrastructure,
                "MEDIUM",
                &t.file,
                t.line,
                format!(
                    "Test `{}` uses {} mocks for only {} assertion(s)",
                    t.name, t.mock_count, t.assertion_count
                ),
                "Heavy mocking with minimal behavioral assertions can conceal real integration defects.".to_string(),
                vec![format!("{}:{} ({})", t.file, t.line, t.name)],
            ));
            test_class_overrides.entry(t.test_id.clone()).or_insert((
                TestValueClass::Improve,
                "Heavy mocking with minimal assertions".to_string(),
            ));
        }

        if !t.flakiness_signals.is_empty() {
            findings.push(make_finding(
                SweepFindingKind::FlakyHazard,
                "HIGH",
                &t.file,
                t.line,
                format!(
                    "Test `{}` contains static instability signal(s): {}",
                    t.name,
                    t.flakiness_signals.join(", ")
                ),
                "Static flakiness pattern detected (sleep timing, unseeded randomness, shared /tmp path, live network, or wall clock).".to_string(),
                vec![format!("{}:{} ({})", t.file, t.line, t.name)],
            ));
            test_class_overrides.entry(t.test_id.clone()).or_insert((
                TestValueClass::Improve,
                format!("Instability signal(s): {}", t.flakiness_signals.join(", ")),
            ));
        }
    }

    // 2. Unused test helper files (excessive infrastructure)
    for helper in input.unused_test_helper_files {
        findings.push(make_finding(
            SweepFindingKind::ExcessiveInfrastructure,
            "LOW",
            helper,
            1,
            format!("Unused test helper module `{helper}` has 0 tests and 0 live importers"),
            "Dead test utility adds maintenance overhead without protecting any test suite."
                .to_string(),
            vec![helper.clone()],
        ));
    }

    // 3. Exact structural duplicate test bodies (normalized AST/token hash)
    let mut hash_buckets: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (idx, t) in tests.iter().enumerate() {
        if let Some(h) = t.normalized_body_hash.as_deref() {
            hash_buckets.entry(h).or_default().push(idx);
        }
    }

    for (hash, indices) in hash_buckets {
        if indices.len() < 2 {
            continue;
        }
        // Choose the lowest-cost, earliest authoritative test as primary
        let mut sorted = indices.clone();
        sorted.sort_by(|&a, &b| {
            tests[a]
                .contract_boundary
                .cost_rank()
                .cmp(&tests[b].contract_boundary.cost_rank())
                .then_with(|| tests[a].spawns_subprocess.cmp(&tests[b].spawns_subprocess))
                .then_with(|| tests[a].file.cmp(&tests[b].file))
                .then_with(|| tests[a].line.cmp(&tests[b].line))
        });

        let primary_idx = sorted[0];
        let primary = &tests[primary_idx];

        for &dup_idx in &sorted[1..] {
            let dup = &tests[dup_idx];
            paired_pairs.insert(ordered_pair(primary_idx, dup_idx));

            let proposal = build_consolidation_proposal(
                SweepFindingKind::DuplicateImplementation,
                primary,
                dup,
                true,
                hash,
                input.ci_referenced_paths,
                input.test_file_blast_radius,
                input.knowledge,
            );

            findings.push(make_finding(
                SweepFindingKind::DuplicateImplementation,
                if proposal.safe_to_auto_apply {
                    "HIGH"
                } else {
                    "MEDIUM"
                },
                &dup.file,
                dup.line,
                format!(
                    "Duplicate test implementation `{}` matches `{}` in {}:{} (hash {})",
                    dup.name, primary.name, primary.file, primary.line, hash
                ),
                proposal.preservation_notes.clone(),
                vec![
                    format!("{}:{} ({})", primary.file, primary.line, primary.name),
                    format!("{}:{} ({})", dup.file, dup.line, dup.name),
                ],
            ));

            let cls = if proposal.safe_to_auto_apply {
                TestValueClass::Consolidate
            } else if proposal.action == TestValueClass::Retain {
                TestValueClass::Retain
            } else {
                TestValueClass::Investigate
            };
            test_class_overrides.insert(
                dup.test_id.clone(),
                (cls, proposal.preservation_notes.clone()),
            );
            proposals.push(proposal);
        }
    }

    // 4. Semantic overlapping guarantees & cross-language wrapper duplication
    // Precompute sorted deduplicated token slices once (O(N)) so the bounded O(N^2) pair loop
    // performs ZERO heap allocations via linear two-pointer set intersection/union.
    let pair_limit = tests.len().min(400);
    let precomputed_tokens: Vec<Vec<&str>> = tests[..pair_limit]
        .iter()
        .map(sorted_semantic_tokens)
        .collect();
    for i in 0..pair_limit {
        for j in (i + 1)..pair_limit {
            if paired_pairs.contains(&(i, j)) {
                continue;
            }
            let (shared, union) = sorted_slice_overlap(&precomputed_tokens[i], &precomputed_tokens[j]);
            // Require at least 3 shared meaningful semantic tokens so tiny generic tests don't false-match
            if shared < 3 || union == 0 {
                continue;
            }
            let a = &tests[i];
            let b = &tests[j];
            let sim = shared as f64 / union as f64;
            let cross_lang = a.language != b.language;
            let threshold = if cross_lang { 0.55 } else { 0.72 };
            if sim < threshold {
                continue;
            }

            let (primary, candidate) = pick_primary(a, b);
            let kind = if cross_lang {
                SweepFindingKind::CrossLanguageDuplication
            } else {
                SweepFindingKind::OverlappingGuarantee
            };

            let proposal = build_consolidation_proposal(
                kind,
                primary,
                candidate,
                false,
                &format!("sim={sim:.2}"),
                input.ci_referenced_paths,
                input.test_file_blast_radius,
                input.knowledge,
            );

            findings.push(make_finding(
                kind,
                if proposal.contract_preserved && proposal.potentially_lost_guarantees.is_empty() {
                    "MEDIUM"
                } else {
                    "LOW"
                },
                &candidate.file,
                candidate.line,
                format!(
                    "Semantic overlap ({:.0}%) between `{}` [{}] and `{}` [{}]",
                    sim * 100.0,
                    candidate.name,
                    candidate.contract_boundary.as_str(),
                    primary.name,
                    primary.contract_boundary.as_str()
                ),
                proposal.preservation_notes.clone(),
                vec![
                    format!("{}:{} ({})", primary.file, primary.line, primary.name),
                    format!("{}:{} ({})", candidate.file, candidate.line, candidate.name),
                ],
            ));

            if proposal.action == TestValueClass::Consolidate
                || proposal.action == TestValueClass::Investigate
            {
                test_class_overrides
                    .entry(candidate.test_id.clone())
                    .or_insert((proposal.action, proposal.preservation_notes.clone()));
            }
            proposals.push(proposal);
        }
    }

    // 5. Build classified test inventory
    let mut classified_tests = Vec::with_capacity(tests.len());
    for t in tests {
        let (value_class, rationale) = test_class_overrides
            .get(&t.test_id)
            .cloned()
            .unwrap_or_else(|| {
                (
                    TestValueClass::Retain,
                    format!(
                        "Protects {} boundary ({} assertions)",
                        t.contract_boundary.as_str(),
                        t.assertion_count
                    ),
                )
            });
        *inventory
            .by_value_class
            .entry(format!("{value_class:?}").to_uppercase())
            .or_insert(0) += 1;
        classified_tests.push(ClassifiedTestRecord {
            test_id: t.test_id.clone(),
            file: t.file.clone(),
            name: t.name.clone(),
            line: t.line,
            line_count: t.line_count,
            language: t.language.clone(),
            framework: t.framework.clone(),
            contract_boundary: t.contract_boundary,
            value_class,
            assertion_count: t.assertion_count,
            spawns_subprocess: t.spawns_subprocess,
            flakiness_signals: t.flakiness_signals.clone(),
            rationale,
        });
    }

    // 6. Compute non-overlapping economic savings (never double-counting the same redundant test!)
    let mut safe_counted_ids: HashSet<&str> = HashSet::new();
    let mut investigate_counted_ids: HashSet<&str> = HashSet::new();
    let mut savings = SweepSavingsSummary {
        non_overlapping_deduped: true,
        ..SweepSavingsSummary::default()
    };

    let test_by_id: HashMap<&str, &ExtractedTestCase> =
        tests.iter().map(|t| (t.test_id.as_str(), t)).collect();

    for p in &proposals {
        if p.status == "REJECTED_KNOWN" {
            continue;
        }
        for rid in &p.redundant_test_ids {
            if let Some(t) = test_by_id.get(rid.as_str()) {
                if p.safe_to_auto_apply {
                    if safe_counted_ids.insert(rid.as_str()) {
                        savings.estimated_safe_tests_removable += 1;
                        savings.estimated_safe_lines_removable += t.line_count;
                        if t.spawns_subprocess {
                            savings.estimated_subprocesses_removable += 1;
                        }
                    }
                } else if !safe_counted_ids.contains(rid.as_str())
                    && investigate_counted_ids.insert(rid.as_str())
                {
                    savings.potential_investigate_lines += t.line_count;
                }
            }
        }
    }

    // Include previously measured applied savings from knowledge base
    for dec in &input.knowledge.decisions {
        if dec.decision == "APPLIED" {
            savings.measured_lines_removed += dec.measured_lines_saved;
            savings.measured_tests_removed += 1;
        }
    }

    let mut unsupported_notes = Vec::new();
    if tests.len() > 400 {
        unsupported_notes.push(format!(
            "Pairwise semantic overlap bounded to first 400 tests (workspace has {} tests); exact structural duplicate detection ran across 100% of tests.",
            tests.len()
        ));
    }
    unsupported_notes.push(
        "Static semantic analysis inspects AST/token hashes, assertion signatures, subject tokens, and contract boundaries; runtime branch coverage and mutation testing are not executed automatically during Mode A scan."
            .to_string(),
    );

    let mut remaining_uncertainty = Vec::new();
    if input.ci_files.is_empty() {
        remaining_uncertainty.push(
            "No CI workflow files detected in workspace; CI trigger coupling could not be verified statically."
                .to_string(),
        );
    }
    if proposals
        .iter()
        .any(|p| !p.safe_to_auto_apply && p.status != "REJECTED_KNOWN")
    {
        remaining_uncertainty.push(
            "One or more overlapping test proposals span distinct contract boundaries or contain unverified assertions and require human review before consolidation."
                .to_string(),
        );
    }

    WorkspaceSweepReport {
        workspace_name: input.workspace_name,
        root_dir: input.root_dir,
        mode: input.mode,
        detected_languages: detected_languages.into_iter().collect(),
        detected_frameworks: detected_frameworks.into_iter().collect(),
        detected_ci_files: input.ci_files.to_vec(),
        unsupported_notes,
        inventory,
        classified_tests,
        findings,
        proposals,
        savings,
        telemetry: input.telemetry,
        remaining_uncertainty,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_consolidation_proposal(
    kind: SweepFindingKind,
    primary: &ExtractedTestCase,
    candidate: &ExtractedTestCase,
    is_exact_structural_clone: bool,
    tag: &str,
    ci_referenced_paths: &HashSet<String>,
    test_file_blast_radius: &HashMap<String, Vec<String>>,
    knowledge: &SweepKnowledgeBase,
) -> SweepProposal {
    let raw_id = format!("{:?}|{}|{}", kind, primary.test_id, candidate.test_id);
    let proposal_id = format!("sw_{}", &blake3_hex(raw_id.as_bytes())[..12]);

    let same_boundary = primary.contract_boundary == candidate.contract_boundary;
    let literal_parity = primary.literal_fingerprint == candidate.literal_fingerprint;
    let primary_asserts: HashSet<&str> = primary
        .assertion_signatures
        .iter()
        .map(|s| s.as_str())
        .collect();
    let cand_asserts: HashSet<&str> = candidate
        .assertion_signatures
        .iter()
        .map(|s| s.as_str())
        .collect();

    let original_guarantees: Vec<String> = candidate.assertion_signatures.clone();
    let preserved_guarantees: Vec<String> = candidate
        .assertion_signatures
        .iter()
        .filter(|s| primary_asserts.contains(s.as_str()))
        .cloned()
        .collect();
    let mut potentially_lost_guarantees: Vec<String> = if is_exact_structural_clone {
        Vec::new()
    } else {
        cand_asserts
            .difference(&primary_asserts)
            .map(|s| (*s).to_string())
            .collect()
    };
    if is_exact_structural_clone && !literal_parity {
        potentially_lost_guarantees.push(
            "Distinct literal inputs/assertions (different fixture paths, payloads, or expected constants) detected despite shared test template structure.".to_string(),
        );
    }

    let blast_files = test_file_blast_radius
        .get(&candidate.file)
        .cloned()
        .unwrap_or_default();
    let ci_coupled = ci_referenced_paths.contains(&candidate.file);

    // HARD PRESERVATION RULE: Never auto-apply across different contract boundaries,
    // never auto-apply when literal fingerprints diverge (distinct fixtures/expected values),
    // never auto-apply when any unique assertion could be lost, never auto-apply on CI-coupled
    // or non-zero-blast-radius shared files, and never auto-apply shell harnesses automatically.
    let contract_preserved =
        same_boundary && literal_parity && potentially_lost_guarantees.is_empty();
    let removable_span_valid = candidate.end_byte > candidate.start_byte
        && candidate.language == primary.language
        && matches!(
            candidate.language.as_str(),
            "rust" | "typescript" | "javascript" | "python" | "go"
        )
        && candidate.name != "<module-level>";

    let safe_to_auto_apply = is_exact_structural_clone
        && literal_parity
        && contract_preserved
        && removable_span_valid
        && blast_files.is_empty()
        && !ci_coupled;

    let (action, confidence, preservation_notes) = if safe_to_auto_apply {
        (
            TestValueClass::Consolidate,
            "HIGH".to_string(),
            format!(
                "Exact structural duplicate ({tag}) within identical `{}` boundary with 0 unique assertions lost and 0 external consumers.",
                primary.contract_boundary.as_str()
            ),
        )
    } else if !same_boundary {
        (
            TestValueClass::Retain,
            "LOW".to_string(),
            format!(
                "PRESERVED INDEPENDENT CONTRACT: `{}` protects `{}` while `{}` protects `{}`. Do not collapse distinct contract boundaries without proving equivalence.",
                candidate.name,
                candidate.contract_boundary.as_str(),
                primary.name,
                primary.contract_boundary.as_str()
            ),
        )
    } else if is_exact_structural_clone && !literal_parity {
        (
            TestValueClass::Retain,
            "LOW".to_string(),
            format!(
                "PRESERVED DISTINCT TEST LITERALS: `{}` and `{}` share structural template ({tag}), but their literal fingerprint differs (distinct fixtures, payloads, or expected constants) — retain separately or parameterize explicitly.",
                candidate.name, primary.name
            ),
        )
    } else if !potentially_lost_guarantees.is_empty() {
        (
            TestValueClass::Investigate,
            "MEDIUM".to_string(),
            format!(
                "Overlapping `{}` tests ({tag}), but `{}` contains {} assertion signature(s) not present in `{}`; verify union of guarantees before consolidating.",
                primary.contract_boundary.as_str(),
                candidate.name,
                potentially_lost_guarantees.len(),
                primary.name
            ),
        )
    } else {
        (
            TestValueClass::Investigate,
            "MEDIUM".to_string(),
            format!(
                "Semantic overlap ({tag}) in `{}` boundary; manual review required (ci_coupled={ci_coupled}, blast_consumers={}).",
                primary.contract_boundary.as_str(),
                blast_files.len()
            ),
        )
    };

    let mut involved_file_hashes = BTreeMap::new();
    involved_file_hashes.insert(primary.file.clone(), primary.file_hash.clone());
    involved_file_hashes.insert(candidate.file.clone(), candidate.file_hash.clone());

    // Consult regression knowledge base; automatically invalidate if any file hash changed!
    let status = if let Some(prev) = knowledge
        .decisions
        .iter()
        .rev()
        .find(|d| d.proposal_id == proposal_id)
    {
        if prev.decision == "REJECTED" && prev.file_hashes == involved_file_hashes {
            "REJECTED_KNOWN".to_string()
        } else {
            "PROPOSED".to_string()
        }
    } else {
        "PROPOSED".to_string()
    };

    SweepProposal {
        proposal_id,
        kind,
        action,
        confidence,
        primary_test_id: primary.test_id.clone(),
        primary_location: format!("{}:{} ({})", primary.file, primary.line, primary.name),
        primary_boundary: primary.contract_boundary,
        redundant_test_ids: vec![candidate.test_id.clone()],
        redundant_locations: vec![format!(
            "{}:{} ({})",
            candidate.file, candidate.line, candidate.name
        )],
        redundant_boundaries: vec![candidate.contract_boundary],
        contract_preserved,
        safe_to_auto_apply: safe_to_auto_apply && status != "REJECTED_KNOWN",
        original_guarantees,
        preserved_guarantees,
        potentially_lost_guarantees,
        preservation_notes,
        blast_radius_files: blast_files,
        estimated_lines_saved: candidate.line_count,
        estimated_subprocesses_saved: usize::from(candidate.spawns_subprocess),
        savings_basis: if safe_to_auto_apply {
            "ESTIMATED".to_string()
        } else {
            "POTENTIAL".to_string()
        },
        status,
        involved_file_hashes,
    }
}

fn pick_primary<'a>(
    a: &'a ExtractedTestCase,
    b: &'a ExtractedTestCase,
) -> (&'a ExtractedTestCase, &'a ExtractedTestCase) {
    let rank_a = (
        a.contract_boundary.cost_rank(),
        a.spawns_subprocess,
        usize::MAX - a.assertion_count,
        a.line_count,
    );
    let rank_b = (
        b.contract_boundary.cost_rank(),
        b.spawns_subprocess,
        usize::MAX - b.assertion_count,
        b.line_count,
    );
    if rank_a <= rank_b { (a, b) } else { (b, a) }
}

fn sorted_semantic_tokens(t: &ExtractedTestCase) -> Vec<&str> {
    let mut tokens: Vec<&str> = t
        .assertion_signatures
        .iter()
        .chain(t.subject_tokens.iter())
        .filter(|s| !s.starts_with("mod:"))
        .map(|s| s.as_str())
        .collect();
    tokens.sort_unstable();
    tokens.dedup();
    tokens
}

/// Zero-allocation two-pointer intersection & union cardinality over sorted deduplicated slices.
#[inline]
fn sorted_slice_overlap(a: &[&str], b: &[&str]) -> (usize, usize) {
    let (mut i, mut j) = (0usize, 0usize);
    let mut inter = 0usize;
    while i < a.len() && j < b.len() {
        match a[i].cmp(b[j]) {
            std::cmp::Ordering::Equal => {
                inter += 1;
                i += 1;
                j += 1;
            }
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    let union = a.len() + b.len() - inter;
    (inter, union)
}

fn ordered_pair(a: usize, b: usize) -> (usize, usize) {
    if a <= b { (a, b) } else { (b, a) }
}

fn make_finding(
    kind: SweepFindingKind,
    severity: &str,
    file: &str,
    line: usize,
    summary: String,
    evidence: String,
    involved_tests: Vec<String>,
) -> SweepFinding {
    let raw = format!("{kind:?}|{file}|{line}|{summary}");
    SweepFinding {
        finding_id: format!("sf_{}", &blake3_hex(raw.as_bytes())[..12]),
        kind,
        severity: severity.to_string(),
        file: file.to_string(),
        line,
        summary,
        evidence,
        involved_tests,
    }
}
