// [LAYER: DOMAIN]
//! Pure Domain assessment synthesizers for TRUST & INTEGRITY:
//! Universal System Discovery (§8), Coverage Statement (§10), Adaptive Discipline Selection (§14),
//! Multi-Dimensional Threat Model (§11), Failure Modes (§12), Systemic Root-Cause Grouping (§16),
//! Security & Engineering Scorecard (§36), and 14-question Completeness Argument (§37).
//! Hard Invariant: 0% I/O.

use crate::domain::trust_models::{
    CompletenessArgument, CoverageStatement, DisciplineSelection, EvidenceClassification,
    FailureModeEntry, FindingDisposition, FindingSeverity, ScorecardIndicator, SystemDiscovery,
    SystemicRootCauseGroup, ThreatDimensionSummary, TrustFinding, TrustLedger, TrustMode,
    TrustWorkspaceSnapshot, VerificationLevel,
};
use crate::plumbing::security_scanner::DiscoveredAssetKind;
use std::collections::{BTreeMap, BTreeSet};

fn collect_detected_surfaces(snapshot: &TrustWorkspaceSnapshot) -> (Vec<String>, bool) {
    let mut surfaces = BTreeSet::new();
    let mut rust_forbid_unsafe_present = false;
    for (_, sig) in &snapshot.surface_signals {
        if sig.has_network_surface {
            surfaces.insert("network/http-api".to_string());
        }
        if sig.has_auth_surface {
            surfaces.insert("identity/auth".to_string());
        }
        if sig.has_db_surface {
            surfaces.insert("data-store/sql".to_string());
        }
        if sig.has_exec_surface {
            surfaces.insert("process/command-execution".to_string());
        }
        if sig.has_crypto_surface {
            surfaces.insert("cryptography/hashing".to_string());
        }
        if sig.has_agent_surface {
            surfaces.insert("agentic/skills-and-tools".to_string());
        }
        if sig.has_forbid_unsafe {
            rust_forbid_unsafe_present = true;
        }
    }
    (surfaces.into_iter().collect(), rust_forbid_unsafe_present)
}

pub fn build_system_discovery(snapshot: &TrustWorkspaceSnapshot) -> SystemDiscovery {
    let mut ecosystems = BTreeSet::new();
    let (mut manifests, mut lockfiles, mut ci_workflows) = (Vec::new(), Vec::new(), Vec::new());
    let (mut container_and_iac, mut agent_configs, mut recovery_artifacts) =
        (Vec::new(), Vec::new(), Vec::new());
    let (mut test_files_count, mut source_files_count) = (0usize, 0usize);

    for a in &snapshot.asset_entries {
        if let Some(eco) = &a.ecosystem {
            ecosystems.insert(eco.clone());
        }
        match a.kind {
            DiscoveredAssetKind::Manifest => manifests.push(a.path.clone()),
            DiscoveredAssetKind::Lockfile => lockfiles.push(a.path.clone()),
            DiscoveredAssetKind::CiWorkflow => ci_workflows.push(a.path.clone()),
            DiscoveredAssetKind::ContainerOrIac => container_and_iac.push(a.path.clone()),
            DiscoveredAssetKind::AgentConfig => agent_configs.push(a.path.clone()),
            DiscoveredAssetKind::RecoveryOrRunbook => recovery_artifacts.push(a.path.clone()),
            DiscoveredAssetKind::TestSuite => test_files_count += 1,
            DiscoveredAssetKind::SourceCode => source_files_count += 1,
            _ => {}
        }
    }
    let (detected_surfaces, rust_forbid_unsafe_present) = collect_detected_surfaces(snapshot);
    SystemDiscovery {
        ecosystems: ecosystems.into_iter().collect(),
        manifests,
        lockfiles,
        ci_workflows,
        container_and_iac,
        agent_configs,
        recovery_artifacts,
        total_assets_inventoried: snapshot.asset_entries.len(),
        test_files_count,
        source_files_count,
        detected_surfaces,
        rust_forbid_unsafe_present,
    }
}

fn static_inaccessible_and_unknowns(
    discovery: &SystemDiscovery,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let inaccessible = vec![
        "Live production/staging runtime processes, open sockets, and cloud IAM policies"
            .to_string(),
        "External secret managers, runtime environment variables, and third-party SaaS dashboards"
            .to_string(),
        "Live database schemas, backup storage buckets, and restoration drill environments"
            .to_string(),
        "Git commit history outside HEAD working tree and upstream CI runner host configuration"
            .to_string(),
    ];
    let inferred = vec![
        "Threat surface applicability inferred from discovered manifests, imports, and code keywords".to_string(),
        "Asset ownership defaulted to `Unknown` unless documented in CODEOWNERS or external ledger".to_string(),
    ];
    let mut unknowns = vec![
        "Runtime authentication/authorization enforcement under live traffic".to_string(),
        "Live vulnerability status of transitive dependencies against online CVE advisories (offline static scan)".to_string(),
    ];
    if discovery.recovery_artifacts.is_empty() {
        unknowns.push(
            "Backup integrity and restoration capability (no recovery runbooks/scripts discovered)"
                .to_string(),
        );
    }
    (inaccessible, inferred, unknowns)
}

pub fn build_coverage_statement(
    snapshot: &TrustWorkspaceSnapshot,
    discovery: &SystemDiscovery,
    scope_filter: &[String],
) -> CoverageStatement {
    let boundary = if scope_filter.is_empty() {
        format!(
            "Repository static filesystem tree at `{}`",
            snapshot.root_dir
        )
    } else {
        format!(
            "Scoped subset ({}) within `{}`",
            scope_filter.join(", "),
            snapshot.root_dir
        )
    };
    let mut inspected_scopes = vec![format!(
        "{} UTF-8 repository files inspected (source, manifests, CI, IaC, scripts, agent configs)",
        snapshot.files_inspected
    )];
    if !discovery.manifests.is_empty() {
        inspected_scopes.push(format!(
            "{} package/build manifest(s)",
            discovery.manifests.len()
        ));
    }
    if !discovery.ci_workflows.is_empty() {
        inspected_scopes.push(format!(
            "{} CI/CD workflow file(s)",
            discovery.ci_workflows.len()
        ));
    }
    if !discovery.agent_configs.is_empty() {
        inspected_scopes.push(format!(
            "{} agent governance/skill artifact(s)",
            discovery.agent_configs.len()
        ));
    }

    let mut not_inspected = vec![
        format!("{} excluded build/vendor/git artifact(s)", snapshot.files_skipped_excluded),
        format!("{} binary or non-UTF-8 file(s)", snapshot.files_skipped_binary),
        format!("{} oversized file(s) above static scan ceiling", snapshot.files_skipped_oversized),
        format!("{} symlink(s) not traversed (escape-checked)", snapshot.files_skipped_symlinks),
        "Transitive third-party dependency source trees (node_modules, cargo registry, site-packages)".to_string(),
    ];
    if !scope_filter.is_empty() {
        not_inspected.push("Repository files outside the explicit --scope filter".to_string());
    }
    let (inaccessible_boundaries, mut inferred_elements, unknowns) =
        static_inaccessible_and_unknowns(discovery);
    if let Some(ref co) = snapshot.codeowners_source {
        inferred_elements.push(format!(
            "Asset ownership resolved from `{co}` where matching patterns exist"
        ));
    }
    CoverageStatement {
        assessment_boundary: boundary,
        files_inspected: snapshot.files_inspected,
        files_skipped_excluded: snapshot.files_skipped_excluded,
        files_skipped_binary: snapshot.files_skipped_binary,
        files_skipped_oversized: snapshot.files_skipped_oversized,
        files_skipped_symlinks: snapshot.files_skipped_symlinks,
        files_inaccessible: snapshot.files_inaccessible,
        codeowners_source: snapshot.codeowners_source.clone(),
        inspected_scopes,
        not_inspected,
        inaccessible_boundaries,
        inferred_elements,
        unknowns,
        coverage_caveat: "Static repository inspection NEVER constitutes a complete system or runtime security guarantee; inaccessible operational boundaries remain explicitly qualified.".to_string(),
    }
}

pub fn group_systemic_root_causes(findings: &[TrustFinding]) -> Vec<SystemicRootCauseGroup> {
    let mut by_class: BTreeMap<String, Vec<&TrustFinding>> = BTreeMap::new();
    for f in findings {
        by_class
            .entry(f.root_cause_class.clone())
            .or_default()
            .push(f);
    }
    let mut groups: Vec<SystemicRootCauseGroup> = by_class
        .into_iter()
        .map(|(class, items)| {
            let comps: BTreeSet<String> = items.iter().map(|i| i.component.clone()).collect();
            let highest = items
                .iter()
                .map(|i| i.severity)
                .min()
                .unwrap_or(FindingSeverity::Info);
            let strategy = match class.as_str() {
                "SecretHygieneGap" => "Enforce pre-commit/CI secret scanning, dual-scope credential denylists, and secret manager injection across all environments.",
                "UntrustedExecutionBoundary" => "Centralize safe subprocess/query/deserialization wrappers and ban raw shell/eval/SQL concatenation via lint & review gates.",
                "SupplyChainPinningGap" => "Commit lockfiles, pin third-party CI actions to immutable SHAs, pin container digests, and verify downloaded build scripts.",
                "TransportAndCryptoWeakness" => "Centralize TLS client configuration with mandatory verification and migrate legacy hashes to SHA-256/BLAKE3/Argon2id.",
                "AgenticBoundaryExposure" => "Harden agent instruction precedence, scan skills/context files for promptware & invisible Unicode, and scope tool permissions.",
                "ExecutionPrivilegeBoundary" => "Drop root privileges in containers/processes and enforce least-privilege filesystem & runtime policies.",
                "MemoryAndExecutionSafetyGap" => "Enforce `#![forbid(unsafe_code)]` where feasible and audit any required FFI/unsafe boundary with explicit safety proofs.",
                "SharedConfigurationWeakness" => "Standardize secure-by-default configuration schemas and least-privilege access policies.",
                _ => "Establish shared regression controls, CI gates, and structured diagnostics to eliminate recurrence across sibling modules.",
            };
            SystemicRootCauseGroup {
                root_cause_class: class,
                finding_count: items.len(),
                affected_components: comps.into_iter().collect(),
                highest_severity: highest,
                systemic_remediation_strategy: strategy.to_string(),
                finding_ids: items.iter().map(|i| i.id.clone()).collect(),
            }
        })
        .collect();
    groups.sort_by(|a, b| {
        a.highest_severity
            .cmp(&b.highest_severity)
            .then_with(|| b.finding_count.cmp(&a.finding_count))
    });
    groups
}

fn discipline(name: &str, selected: bool, rationale: impl Into<String>) -> DisciplineSelection {
    DisciplineSelection {
        discipline: name.to_string(),
        selected,
        rationale: rationale.into(),
    }
}

pub fn select_adaptive_disciplines(
    discovery: &SystemDiscovery,
    mode: TrustMode,
) -> Vec<DisciplineSelection> {
    let has_ci_or_iac =
        !discovery.ci_workflows.is_empty() || !discovery.container_and_iac.is_empty();
    let has_agent = !discovery.agent_configs.is_empty()
        || discovery
            .detected_surfaces
            .iter()
            .any(|s| s.contains("agentic"));
    let has_crypto_or_net = discovery
        .detected_surfaces
        .iter()
        .any(|s| s.contains("crypto") || s.contains("network"));

    vec![
        discipline(
            "application_security",
            discovery.source_files_count > 0,
            format!(
                "{} source files discovered across ecosystems [{}]; evaluated in `{}` mode.",
                discovery.source_files_count,
                discovery.ecosystems.join(", "),
                mode.as_str()
            ),
        ),
        discipline(
            "software_supply_chain_security",
            !discovery.manifests.is_empty() || has_ci_or_iac,
            format!(
                "{} manifest(s), {} lockfile(s), {} CI workflow(s), {} container/IaC file(s) discovered.",
                discovery.manifests.len(),
                discovery.lockfiles.len(),
                discovery.ci_workflows.len(),
                discovery.container_and_iac.len()
            ),
        ),
        discipline(
            "agentic_execution_security",
            has_agent,
            if has_agent {
                format!(
                    "{} agent governance/skill file(s) or agentic patterns detected.",
                    discovery.agent_configs.len()
                )
            } else {
                "Excluded: no agent configuration, MCP, or skill definitions discovered."
                    .to_string()
            },
        ),
        discipline(
            "cryptographic_and_transport_review",
            has_crypto_or_net,
            if has_crypto_or_net {
                "Selected: network/HTTP or cryptographic primitives detected in source tree."
            } else {
                "Excluded: no explicit network or cryptographic surface detected statically."
            },
        ),
        discipline(
            "observability_and_resilience",
            true,
            "Always applicable for engineering trustworthiness: error handling, CI gates, and recovery artifacts evaluated.",
        ),
        discipline(
            "live_network_and_cloud_pentest",
            false,
            "Excluded (out of scope for static repo scanner): requires explicit live environment authorization and runtime access.",
        ),
        discipline(
            "physical_and_hardware_security",
            false,
            "Excluded: not observable from source repository artifacts.",
        ),
    ]
}

fn threat_dim(
    dimension: &str,
    applicability: &str,
    relevant_surfaces: Vec<String>,
    observed_finding_count: usize,
    scenarios: &[&str],
) -> ThreatDimensionSummary {
    ThreatDimensionSummary {
        dimension: dimension.to_string(),
        applicability: applicability.to_string(),
        relevant_surfaces,
        observed_finding_count,
        key_scenarios: scenarios.iter().map(|s| (*s).to_string()).collect(),
    }
}

pub fn build_threat_model(
    discovery: &SystemDiscovery,
    findings: &[TrustFinding],
) -> Vec<ThreatDimensionSummary> {
    let cnt = |cats: &[&str]| {
        findings
            .iter()
            .filter(|f| cats.contains(&f.category.as_str()))
            .count()
    };
    let supply_surfaces = discovery
        .manifests
        .iter()
        .chain(&discovery.ci_workflows)
        .cloned()
        .collect();
    let privacy_surfaces = discovery
        .detected_surfaces
        .iter()
        .filter(|s| s.contains("auth") || s.contains("data-store"))
        .cloned()
        .collect();

    vec![
        threat_dim(
            "Security",
            "Applicable",
            discovery.detected_surfaces.clone(),
            cnt(&[
                "secret_exposure",
                "injection_and_execution",
                "auth_and_configuration",
                "cryptography_and_transport",
            ]),
            &[
                "Credential/secret leakage in source or config",
                "Command/SQL/deserialization injection across untrusted inputs",
                "Weak TLS or permissive access boundaries",
            ],
        ),
        threat_dim(
            "Integrity & Supply Chain",
            if !discovery.manifests.is_empty() || !discovery.ci_workflows.is_empty() {
                "Applicable"
            } else {
                "Limited (no manifests/CI discovered)"
            },
            supply_surfaces,
            cnt(&["supply_chain"]),
            &[
                "Mutable CI action or container tag substitution",
                "Missing lockfile / unreproducible dependency graph",
                "Unverified remote script execution during build",
            ],
        ),
        threat_dim(
            "Privacy",
            "Partially observable statically (runtime telemetry inaccessible)",
            privacy_surfaces,
            cnt(&["secret_exposure"]),
            &[
                "Sensitive credential or PII logging",
                "Unintended disclosure of environment secrets",
            ],
        ),
        threat_dim(
            "Availability & Resilience",
            "Applicable",
            discovery.recovery_artifacts.clone(),
            cnt(&["observability_and_resilience"]),
            &[
                "Silent failure swallowing obscuring degradation",
                "Unverified backup/recovery procedures",
            ],
        ),
        threat_dim(
            "Agentic & Automation",
            if !discovery.agent_configs.is_empty() {
                "Applicable"
            } else {
                "Low (no agent config files discovered)"
            },
            discovery.agent_configs.clone(),
            cnt(&["agentic_threats"]),
            &[
                "Indirect prompt injection or hidden Trojan Unicode in skills/docs",
                "Excessive delegated tool permissions or instruction override",
            ],
        ),
        threat_dim(
            "Organizational & Governance",
            "Applicable (requires human confirmation of owners)",
            discovery.ci_workflows.clone(),
            0,
            &[
                "Unclear asset ownership and unreviewed administrative changes",
                "Missing independent verification for high-risk changes",
            ],
        ),
    ]
}

pub fn build_failure_modes(discovery: &SystemDiscovery) -> Vec<FailureModeEntry> {
    let mut modes = vec![FailureModeEntry {
        component: "Build & Dependency Pipeline".to_string(),
        failure_mode: "Unpinned or compromised upstream dependency / CI action".to_string(),
        trigger: "Upstream tag mutation or compromised maintainer release".to_string(),
        immediate_consequence: "Untrusted code executed during CI build or bundled into release artifact".to_string(),
        detection_opportunity: "Lockfile diff review, SHA-pinned CI workflows, and `meow-joy trust scan --mode supply-chain`".to_string(),
        containment_or_recovery: "Pin immutable SHAs/lockfiles, revoke CI secrets, rebuild from verified source commit".to_string(),
        evidence_classification: if discovery.lockfiles.is_empty() && !discovery.manifests.is_empty() {
            EvidenceClassification::Observed
        } else {
            EvidenceClassification::Hypothesis
        },
    }];

    if discovery
        .detected_surfaces
        .iter()
        .any(|s| s.contains("exec"))
    {
        modes.push(FailureModeEntry {
            component: "Subprocess / Execution Boundary".to_string(),
            failure_mode: "Command injection or privilege escalation across process boundary"
                .to_string(),
            trigger: "Untrusted input reaching shell interpreter or unsanitized path".to_string(),
            immediate_consequence: "Arbitrary command execution with host process privileges"
                .to_string(),
            detection_opportunity: "Static execution boundary audit + negative regression tests"
                .to_string(),
            containment_or_recovery:
                "Use argv arrays without shell, enforce path-traversal guard, sandbox execution"
                    .to_string(),
            evidence_classification: EvidenceClassification::Hypothesis,
        });
    }

    if !discovery.agent_configs.is_empty() {
        modes.push(FailureModeEntry {
            component: "Agent Skills & Governance Files".to_string(),
            failure_mode: "Prompt injection or invisible Unicode instruction hijack".to_string(),
            trigger: "Malicious payload committed in docs, skills, or external context".to_string(),
            immediate_consequence: "Delegated agent performs unauthorized file/shell actions or exfiltrates secrets".to_string(),
            detection_opportunity: "SafetyPolicy threat scan (`SEC-501`) + dual-scope credential denylist".to_string(),
            containment_or_recovery: "Block credential paths in tool layer, require explicit authorization for mutating/prod ops".to_string(),
            evidence_classification: EvidenceClassification::Hypothesis,
        });
    }
    modes
}

fn indicator(
    name: &str,
    value: String,
    meaning: &str,
    calculation: &str,
    data_source: &str,
    scope: &str,
    known_limitations: &str,
) -> ScorecardIndicator {
    ScorecardIndicator {
        name: name.to_string(),
        value,
        meaning: meaning.to_string(),
        calculation: calculation.to_string(),
        data_source: data_source.to_string(),
        scope: scope.to_string(),
        known_limitations: known_limitations.to_string(),
    }
}

pub fn build_scorecard(
    discovery: &SystemDiscovery,
    coverage: &CoverageStatement,
    findings: &[TrustFinding],
    ledger: Option<&TrustLedger>,
) -> Vec<ScorecardIndicator> {
    let open_crit_high = findings
        .iter()
        .filter(|f| {
            matches!(
                f.disposition,
                FindingDisposition::Open | FindingDisposition::InInvestigation
            ) && matches!(
                f.severity,
                FindingSeverity::Critical | FindingSeverity::High
            )
        })
        .count();
    let verified_l4 = findings
        .iter()
        .filter(|f| f.verification_level >= VerificationLevel::Level4IndependentVerification)
        .count();
    let decisions_count = ledger.map(|l| l.decisions.len()).unwrap_or(0);
    let b = &coverage.assessment_boundary;

    vec![
        indicator(
            "Repository Static Inspection Coverage",
            format!(
                "{} files inspected ({} excluded, {} binary, {} inaccessible)",
                coverage.files_inspected,
                coverage.files_skipped_excluded,
                coverage.files_skipped_binary,
                coverage.files_inaccessible
            ),
            "Breadth of repository text files actually read during static discovery.",
            "Count of UTF-8 text files read vs skipped/inaccessible during walk.",
            "meow-joy::FsTrustScanner",
            b,
            "Excludes runtime infrastructure, external services, cloud IAM, and compiled binaries.",
        ),
        indicator(
            "Unresolved Critical & High Observed Signals",
            format!(
                "{open_crit_high} open (of {} total findings)",
                findings.len()
            ),
            "High-impact static observations requiring triage, reproduction, or remediation.",
            "Count of findings with disposition in {open, in-investigation} and severity in {critical, high}.",
            "meow-joy::security_scanner + TrustLedger",
            b,
            "Static pattern detection has false positives and negatives; zero signals does NOT prove zero vulnerabilities.",
        ),
        indicator(
            "Independent Verification Coverage (Level 4+)",
            format!("{verified_l4} / {}", findings.len()),
            "Fraction of tracked findings independently corroborated by a separate verifier.",
            "Count of findings with verificationLevel >= Level4 / total tracked findings.",
            "TrustLedger::verifications",
            "Tracked engagement findings",
            "Requires explicit `meow-joy trust verify` entries after independent review.",
        ),
        indicator(
            "Supply-Chain Lockfile & CI Posture",
            format!(
                "{} manifest(s), {} lockfile(s), {} CI workflow(s), {} test file(s)",
                discovery.manifests.len(),
                discovery.lockfiles.len(),
                discovery.ci_workflows.len(),
                discovery.test_files_count
            ),
            "Presence of deterministic dependency pinning and automated verification harnesses.",
            "Inventory counts from Universal System Discovery.",
            "meow-joy::trust_discovery",
            b,
            "Presence of CI/tests does not verify test assertion quality or CI branch protection rules.",
        ),
        indicator(
            "Evidence-Based Decision Records (EBDR)",
            format!("{decisions_count} recorded"),
            "Accountable decision traceability for remediation and risk-acceptance choices.",
            "Count of Merkle-bound EBDR entries persisted in external TrustLedger.",
            "TrustLedger::decisions",
            "Repository engagement history",
            "Reflects only decisions recorded via `meow-joy trust decide`.",
        ),
    ]
}

struct FindingSubsets {
    reproduced: Vec<String>,
    remediated: Vec<String>,
    verified_l4: Vec<String>,
    residual: Vec<String>,
    risk_owners: Vec<String>,
}

fn collect_finding_subsets(
    findings: &[TrustFinding],
    ledger: Option<&TrustLedger>,
) -> FindingSubsets {
    let reproduced = findings
        .iter()
        .filter(|f| f.verification_level >= VerificationLevel::Level3BehavioralReproduction)
        .map(|f| f.id.clone())
        .collect();
    let remediated = findings
        .iter()
        .filter(|f| {
            matches!(
                f.disposition,
                FindingDisposition::Remediated | FindingDisposition::Verified
            )
        })
        .map(|f| f.id.clone())
        .collect();
    let verified_l4 = findings
        .iter()
        .filter(|f| f.verification_level >= VerificationLevel::Level4IndependentVerification)
        .map(|f| f.id.clone())
        .collect();
    let residual = findings
        .iter()
        .filter(|f| {
            matches!(
                f.disposition,
                FindingDisposition::Open
                    | FindingDisposition::InInvestigation
                    | FindingDisposition::AcceptedRisk
            )
        })
        .map(|f| f.id.clone())
        .collect();
    let mut owners: BTreeSet<String> = findings.iter().filter_map(|f| f.owner.clone()).collect();
    if let Some(l) = ledger {
        for d in &l.decisions {
            owners.insert(d.owner.clone());
        }
    }
    let risk_owners = if owners.is_empty() {
        vec!["UNASSIGNED — assign owners via `meow-joy trust decide`".to_string()]
    } else {
        owners.into_iter().collect()
    };
    FindingSubsets {
        reproduced,
        remediated,
        verified_l4,
        residual,
        risk_owners,
    }
}

pub fn build_completeness_argument(
    discovery: &SystemDiscovery,
    coverage: &CoverageStatement,
    disciplines: &[DisciplineSelection],
    threat_model: &[ThreatDimensionSummary],
    findings: &[TrustFinding],
    ledger: Option<&TrustLedger>,
) -> CompletenessArgument {
    let subsets = collect_finding_subsets(findings, ledger);

    CompletenessArgument {
        qualified: true,
        qualification_reason: "Static repository scan cannot directly observe live runtime infrastructure, production IAM, secret managers, or backup restoration drills; completion is explicitly qualified to the inspected repository boundary.".to_string(),
        authorized_boundary: coverage.assessment_boundary.clone(),
        discovered_assets_summary: format!(
            "{} assets ({} source, {} tests, {} manifests, {} lockfiles, {} CI, {} IaC/containers, {} agent configs)",
            discovery.total_assets_inventoried,
            discovery.source_files_count,
            discovery.test_files_count,
            discovery.manifests.len(),
            discovery.lockfiles.len(),
            discovery.ci_workflows.len(),
            discovery.container_and_iac.len(),
            discovery.agent_configs.len()
        ),
        unaccounted_or_inaccessible_assets: coverage.inaccessible_boundaries.clone(),
        threat_scenarios_evaluated: threat_model
            .iter()
            .map(|t| format!("{}: {}", t.dimension, t.key_scenarios.join("; ")))
            .collect(),
        disciplines_used: disciplines
            .iter()
            .filter(|d| d.selected)
            .map(|d| d.discipline.clone())
            .collect(),
        disciplines_excluded: disciplines
            .iter()
            .filter(|d| !d.selected)
            .map(|d| format!("{} ({})", d.discipline, d.rationale))
            .collect(),
        reproduced_finding_ids: subsets.reproduced,
        remediated_finding_ids: subsets.remediated,
        independently_verified_finding_ids: subsets.verified_l4,
        unavailable_or_unrun_checks: vec![
            "Live runtime / DAST testing (out of static CLI scan scope)".to_string(),
            "Online CVE advisory database lookup (offline zero-network deterministic scan)".to_string(),
            "Backup restoration drill execution (requires target operational environment)".to_string(),
        ],
        remaining_assumptions: coverage.inferred_elements.clone(),
        residual_risk_ids: subsets.residual,
        risk_owners: subsets.risk_owners,
        reassessment_triggers: vec![
            "Major architectural or trust-boundary change".to_string(),
            "New external integration, execution privilege, or agent tool permission".to_string(),
            "Material dependency upgrade, CI workflow edit, or deployment environment change".to_string(),
            "Security incident or newly disclosed vulnerability in core stack".to_string(),
        ],
    }
}
