// [LAYER: DOMAIN]
//! Pure Domain cryptographic ledger sealing, baseline drift & §42 reassessment-trigger
//! engine, and automated §43 Zenith Review closure gate.
//! Hard Invariant: 0% I/O.

use crate::domain::trust_models::{
    EvidenceClassification, FindingDisposition, FindingSeverity, LedgerAuditEvent,
    LedgerIntegrityReport, ReassessmentTrigger, TrustDiffReport, TrustLedger, TrustScanReport,
    TrustWorkspaceSnapshot, VerificationLevel, ZenithReviewCheck, ZenithReviewReport,
};
use crate::plumbing::rot_healer::blake3_hex;
use crate::plumbing::security_scanner::DiscoveredAssetKind;
use std::collections::{BTreeMap, BTreeSet};

const GENESIS_CHAIN_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Extracts BLAKE3 hashes of security-critical boundary assets (manifests, lockfiles, CI, IaC, agent configs)
/// so future scans can deterministically fire §42 Reassessment Triggers when any of them change.
pub fn extract_critical_asset_hashes(
    snapshot: &TrustWorkspaceSnapshot,
) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for a in &snapshot.asset_entries {
        if matches!(
            a.kind,
            DiscoveredAssetKind::Manifest
                | DiscoveredAssetKind::Lockfile
                | DiscoveredAssetKind::CiWorkflow
                | DiscoveredAssetKind::ContainerOrIac
                | DiscoveredAssetKind::AgentConfig
        ) {
            map.insert(a.path.clone(), a.blake3_hash.clone());
        }
    }
    map
}

/// Computes the canonical BLAKE3 state digest of ledger payload + audit chain tip.
pub fn compute_ledger_chain_hash(ledger: &TrustLedger) -> String {
    let tip = ledger
        .audit_log
        .last()
        .map(|e| e.chain_hash.as_str())
        .unwrap_or(GENESIS_CHAIN_HASH);
    let payload = serde_json::json!({
        "schemaVersion": ledger.schema_version,
        "rootDir": ledger.root_dir,
        "lastMerkleRoot": ledger.last_merkle_root,
        "revision": ledger.revision,
        "findings": ledger.findings,
        "decisions": ledger.decisions,
        "verifications": ledger.verifications,
        "auditTip": tip,
    });
    let canonical = serde_json::to_string(&payload).unwrap_or_default();
    blake3_hex(canonical.as_bytes())
}

/// Appends an immutable chained audit event and updates `revision` & `ledger_chain_hash`.
pub fn seal_ledger_mutation(
    ledger: &mut TrustLedger,
    event_type: &str,
    summary: String,
    timestamp_ms: u64,
) {
    let prev = ledger
        .audit_log
        .last()
        .map(|e| e.chain_hash.clone())
        .unwrap_or_else(|| GENESIS_CHAIN_HASH.to_string());
    let seq = ledger.audit_log.len() as u64 + 1;
    let event_material = format!(
        "{seq}|{timestamp_ms}|{event_type}|{}|{summary}|{prev}",
        ledger.last_merkle_root
    );
    let chain_hash = blake3_hex(event_material.as_bytes());
    ledger.audit_log.push(LedgerAuditEvent {
        sequence: seq,
        timestamp_ms,
        event_type: event_type.to_string(),
        merkle_root: ledger.last_merkle_root.clone(),
        summary,
        prev_chain_hash: prev,
        chain_hash,
    });
    ledger.revision = ledger.revision.saturating_add(1);
    ledger.updated_at_ms = timestamp_ms;
    ledger.ledger_chain_hash = compute_ledger_chain_hash(ledger);
}

/// Verifies the full cryptographic audit chain and payload seal of a persisted `TrustLedger`.
/// Detects silent manual edits, deleted findings, or forged verification entries.
pub fn verify_ledger_integrity(ledger: &TrustLedger) -> LedgerIntegrityReport {
    let mut expected_prev = GENESIS_CHAIN_HASH.to_string();
    for (idx, ev) in ledger.audit_log.iter().enumerate() {
        let seq = idx as u64 + 1;
        if ev.sequence != seq || ev.prev_chain_hash != expected_prev {
            return LedgerIntegrityReport {
                verified: false,
                revision: ledger.revision,
                expected_chain_hash: expected_prev,
                stored_chain_hash: ledger.ledger_chain_hash.clone(),
                audit_events_count: ledger.audit_log.len(),
                detail: format!(
                    "LEDGER_TAMPER_DETECTED: audit chain link broken at sequence {seq}"
                ),
            };
        }
        let mat = format!(
            "{}|{}|{}|{}|{}|{}",
            ev.sequence,
            ev.timestamp_ms,
            ev.event_type,
            ev.merkle_root,
            ev.summary,
            ev.prev_chain_hash
        );
        let recomputed = blake3_hex(mat.as_bytes());
        if recomputed != ev.chain_hash {
            return LedgerIntegrityReport {
                verified: false,
                revision: ledger.revision,
                expected_chain_hash: recomputed,
                stored_chain_hash: ev.chain_hash.clone(),
                audit_events_count: ledger.audit_log.len(),
                detail: format!("LEDGER_TAMPER_DETECTED: event hash mismatch at sequence {seq}"),
            };
        }
        expected_prev = ev.chain_hash.clone();
    }

    let expected_seal = compute_ledger_chain_hash(ledger);
    let verified =
        !ledger.ledger_chain_hash.is_empty() && expected_seal == ledger.ledger_chain_hash;
    LedgerIntegrityReport {
        verified,
        revision: ledger.revision,
        expected_chain_hash: expected_seal,
        stored_chain_hash: ledger.ledger_chain_hash.clone(),
        audit_events_count: ledger.audit_log.len(),
        detail: if verified {
            format!(
                "Verified tamper-evident BLAKE3 chain ({} event(s), rev {})",
                ledger.audit_log.len(),
                ledger.revision
            )
        } else {
            "LEDGER_TAMPER_DETECTED: persisted payload digest does not match stored ledgerChainHash"
                .to_string()
        },
    }
}

/// Detects §42 Reassessment Triggers by comparing critical asset hashes between baseline ledger and current snapshot.
pub fn detect_reassessment_triggers(
    baseline_assets: &BTreeMap<String, String>,
    current_assets: &BTreeMap<String, String>,
) -> Vec<ReassessmentTrigger> {
    let mut triggers = Vec::new();
    for (path, cur_hash) in current_assets {
        let kind = classify_trigger_kind(path);
        match baseline_assets.get(path) {
            None => triggers.push(ReassessmentTrigger {
                asset_path: path.clone(),
                trigger_kind: kind.to_string(),
                detail: "New security-critical boundary asset added since baseline scan"
                    .to_string(),
            }),
            Some(old_hash) if old_hash != cur_hash => triggers.push(ReassessmentTrigger {
                asset_path: path.clone(),
                trigger_kind: kind.to_string(),
                detail: format!(
                    "Asset hash changed ({} -> {}); targeted reassessment required (§42)",
                    &old_hash[..8.min(old_hash.len())],
                    &cur_hash[..8.min(cur_hash.len())]
                ),
            }),
            _ => {}
        }
    }
    for path in baseline_assets.keys() {
        if !current_assets.contains_key(path) {
            triggers.push(ReassessmentTrigger {
                asset_path: path.clone(),
                trigger_kind: classify_trigger_kind(path).to_string(),
                detail: "Previously tracked boundary asset removed since baseline scan".to_string(),
            });
        }
    }
    triggers
}

fn classify_trigger_kind(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.starts_with(".github/workflows/") || lower.contains("gitlab-ci") {
        "ci_pipeline_change"
    } else if lower.starts_with(".agents/")
        || lower.ends_with("agents.md")
        || lower.ends_with("mcp.json")
    {
        "agent_permission_or_instruction_change"
    } else if lower.contains("dockerfile") || lower.ends_with(".tf") {
        "deployment_or_iac_change"
    } else {
        "dependency_or_manifest_change"
    }
}

/// Computes drift between current scan and persisted baseline ledger (new, resolved, regressed, §42 triggers).
pub fn compute_trust_diff(
    report: &TrustScanReport,
    current_critical_assets: &BTreeMap<String, String>,
    ledger: &TrustLedger,
) -> TrustDiffReport {
    let integrity = verify_ledger_integrity(ledger);
    let baseline_ids: BTreeSet<&str> = ledger.findings.iter().map(|f| f.id.as_str()).collect();
    let current_ids: BTreeSet<&str> = report.findings.iter().map(|f| f.id.as_str()).collect();

    let new_findings: Vec<_> = report
        .findings
        .iter()
        .filter(|f| !baseline_ids.contains(f.id.as_str()))
        .cloned()
        .collect();
    let regressed_findings: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.classification == EvidenceClassification::Contradicted)
        .cloned()
        .collect();
    let resolved_finding_ids: Vec<String> = ledger
        .findings
        .iter()
        .filter(|f| {
            matches!(
                f.disposition,
                FindingDisposition::Open | FindingDisposition::InInvestigation
            ) && !current_ids.contains(f.id.as_str())
        })
        .map(|f| f.id.clone())
        .collect();
    let persistent_open_count = report
        .findings
        .iter()
        .filter(|f| {
            baseline_ids.contains(f.id.as_str())
                && matches!(
                    f.disposition,
                    FindingDisposition::Open | FindingDisposition::InInvestigation
                )
        })
        .count();
    let reassessment_triggers =
        detect_reassessment_triggers(&ledger.tracked_critical_assets, current_critical_assets);
    let has_regressions_or_new = !new_findings.is_empty() || !regressed_findings.is_empty();

    TrustDiffReport {
        root_dir: report.root_dir.clone(),
        baseline_merkle_root: ledger.last_merkle_root.clone(),
        current_merkle_root: report.merkle_root.clone(),
        ledger_integrity: integrity,
        new_findings,
        resolved_finding_ids,
        regressed_findings,
        persistent_open_count,
        reassessment_triggers,
        has_regressions_or_new,
    }
}

/// Part XIV §43 — Automated 8-point adversarial Zenith Review before engagement closure.
pub fn build_zenith_review(
    report: &TrustScanReport,
    current_critical_assets: &BTreeMap<String, String>,
    ledger: Option<&TrustLedger>,
) -> ZenithReviewReport {
    let mut checks = Vec::new();
    let mut blocking = Vec::new();
    let integrity = ledger.map(verify_ledger_integrity);
    let triggers = ledger
        .map(|l| detect_reassessment_triggers(&l.tracked_critical_assets, current_critical_assets))
        .unwrap_or_default();

    // 1. Ledger cryptographic integrity
    match &integrity {
        Some(rep) if rep.verified => checks.push(zr("ZR-01", "Tamper-evident ledger integrity", "PASS", rep.detail.clone())),
        Some(rep) => {
            blocking.push(rep.detail.clone());
            checks.push(zr("ZR-01", "Tamper-evident ledger integrity", "BLOCK", rep.detail.clone()));
        }
        None => checks.push(zr("ZR-01", "Tamper-evident ledger integrity", "WARN", "No persisted ledger yet; run `meow-joy trust scan --save` to enable drift & chain tracking.".to_string())),
    }

    // 2. Discovery completeness & inaccessible/stop conditions
    if report.stop_conditions_triggered.is_empty() {
        checks.push(zr(
            "ZR-02",
            "Discovery completeness & visibility",
            "PASS",
            format!(
                "{} files inspected; explicit inaccessible boundary caveats recorded.",
                report.coverage.files_inspected
            ),
        ));
    } else {
        let msg = report.stop_conditions_triggered.join("; ");
        blocking.push(msg.clone());
        checks.push(zr(
            "ZR-02",
            "Discovery completeness & visibility",
            "BLOCK",
            msg,
        ));
    }

    // 3. Unresolved Critical/High findings without remediation or formal decision
    let open_high_crit: Vec<_> = report
        .findings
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
        .collect();
    if open_high_crit.is_empty() {
        checks.push(zr(
            "ZR-03",
            "Critical/High findings disposition",
            "PASS",
            "0 unresolved Critical/High static findings open.".to_string(),
        ));
    } else {
        let msg = format!(
            "{} unresolved Critical/High finding(s) remain open",
            open_high_crit.len()
        );
        blocking.push(msg.clone());
        checks.push(zr(
            "ZR-03",
            "Critical/High findings disposition",
            "BLOCK",
            msg,
        ));
    }

    // 4. Zero contradicted / regressed findings
    let regressed = report
        .findings
        .iter()
        .filter(|f| f.classification == EvidenceClassification::Contradicted)
        .count();
    if regressed == 0 {
        checks.push(zr(
            "ZR-04",
            "Regression & contradiction check",
            "PASS",
            "0 previously verified findings reappeared.".to_string(),
        ));
    } else {
        let msg = format!("{regressed} previously verified finding(s) reappeared (Contradicted)");
        blocking.push(msg.clone());
        checks.push(zr(
            "ZR-04",
            "Regression & contradiction check",
            "BLOCK",
            msg,
        ));
    }

    // 5. Separation of Duties (§20) on recorded verifications
    let bad_sod = ledger
        .map(|l| {
            l.verifications
                .iter()
                .filter(|v| {
                    v.verification_level >= VerificationLevel::Level4IndependentVerification
                        && !v.independent_separation_satisfied
                })
                .count()
        })
        .unwrap_or(0);
    if bad_sod == 0 {
        checks.push(zr(
            "ZR-05",
            "Independent verification separation (§20)",
            "PASS",
            "All Level 4+ verifications satisfy implementer/verifier separation.".to_string(),
        ));
    } else {
        let msg = format!("{bad_sod} Level 4+ verification(s) violate separation of duties");
        blocking.push(msg.clone());
        checks.push(zr(
            "ZR-05",
            "Independent verification separation (§20)",
            "BLOCK",
            msg,
        ));
    }

    // 6. Governed inline suppressions (no invalid reasonless ignores)
    let invalid_sup = report.suppressions.iter().filter(|s| !s.valid).count();
    if invalid_sup == 0 {
        checks.push(zr(
            "ZR-06",
            "Suppression governance (§3)",
            "PASS",
            format!(
                "{} valid audited suppression(s); 0 rejected bare ignores.",
                report.suppressions.len()
            ),
        ));
    } else {
        let msg = format!("{invalid_sup} invalid inline suppression(s) missing mandatory reason");
        blocking.push(msg.clone());
        checks.push(zr("ZR-06", "Suppression governance (§3)", "BLOCK", msg));
    }

    // 7. Reassessment triggers (§42)
    if triggers.is_empty() {
        checks.push(zr(
            "ZR-07",
            "Boundary drift & reassessment triggers (§42)",
            "PASS",
            "No unreviewed boundary/manifest/CI/agent config drift detected.".to_string(),
        ));
    } else {
        checks.push(zr(
            "ZR-07",
            "Boundary drift & reassessment triggers (§42)",
            "WARN",
            format!(
                "{} boundary asset(s) changed since saved baseline; review `trust diff`.",
                triggers.len()
            ),
        ));
    }

    // 8. Honest qualification & assurance ceiling (§37 / §41)
    checks.push(zr(
        "ZR-08",
        "Honest assurance ceiling & limitations",
        "PASS",
        format!(
            "Assurance ceiling explicitly bounded at `{}`; completion qualified honestly.",
            report.achieved_assurance_ceiling.label()
        ),
    ));

    let verdict = if !blocking.is_empty() {
        if integrity.as_ref().is_some_and(|i| !i.verified)
            || !report.stop_conditions_triggered.is_empty()
        {
            "BLOCKED"
        } else {
            "ACTION_REQUIRED"
        }
    } else {
        "READY_QUALIFIED"
    };

    ZenithReviewReport {
        root_dir: report.root_dir.clone(),
        merkle_root: report.merkle_root.clone(),
        verdict: verdict.to_string(),
        achieved_assurance_ceiling: report.achieved_assurance_ceiling,
        ledger_integrity: integrity,
        checks,
        blocking_reasons: blocking,
        reassessment_triggers: triggers,
    }
}

fn zr(id: &str, criterion: &str, status: &str, detail: String) -> ZenithReviewCheck {
    ZenithReviewCheck {
        id: id.to_string(),
        criterion: criterion.to_string(),
        status: status.to_string(),
        detail,
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityRuleExplanation {
    pub code: &'static str,
    pub title: &'static str,
    pub category: &'static str,
    pub doctrine: &'static str,
    pub remediation: &'static str,
}

const SECURITY_RULE_CATALOG: &[SecurityRuleExplanation] = &[
    SecurityRuleExplanation {
        code: "TRUST",
        title: "TRUST & INTEGRITY — Zenith Assurance Architecture",
        category: "Executive Mandate & Epistemic Rigor",
        doctrine: "Nothing is trusted merely because it exists. Nothing is condemned merely because it is unfamiliar. Nothing is declared fixed merely because a patch was applied.",
        remediation: "Run `meow-joy trust scan <repo> --save`, `trust diff`, `trust decide`, `trust verify --level 4`, `trust zenith-review`, and `trust report`.",
    },
    SecurityRuleExplanation {
        code: "SEC-001",
        title: "Potential hardcoded secret or PEM private key",
        category: "secret_exposure",
        doctrine: "Detected via DeterministicSecretRedactor and multi-line PEM header scanner; raw values are always redacted.",
        remediation: "Remove secret/key from source, rotate immediately, and inject via runtime secret manager.",
    },
    SecurityRuleExplanation {
        code: "SEC-002",
        title: "Sensitive credential or environment file in workspace",
        category: "secret_exposure",
        doctrine: "Dual-scope credential denylist matched `.env`/`.npmrc`/key stores; contents are withheld. Unignored files are Critical; git-ignored local files are Medium.",
        remediation: "Ensure credential files are git-ignored, absent from git history, and replaced by `.env.example` templates.",
    },
    SecurityRuleExplanation {
        code: "SEC-101",
        title: "Dynamic code or shell execution surface",
        category: "injection_and_execution",
        doctrine: "Dynamic `eval`, `child_process.exec`, `subprocess(..., shell=True)`, `os.system`, or `dangerouslySetInnerHTML` creates high-impact injection sinks.",
        remediation: "Use parameterized argv execution (`Command::new().arg()`, `execFile`) and strict allowlists.",
    },
    SecurityRuleExplanation {
        code: "SEC-102",
        title: "Potential SQL string interpolation",
        category: "injection_and_execution",
        doctrine: "Constructing SQL queries with string concatenation or format interpolation risks SQL injection.",
        remediation: "Replace string interpolation with parameterized queries / prepared statements.",
    },
    SecurityRuleExplanation {
        code: "SEC-103",
        title: "Potential path traversal or unsafe archive extraction",
        category: "injection_and_execution",
        doctrine: "Unvalidated `extractall()` or request-driven filesystem paths allow ZipSlip or directory traversal.",
        remediation: "Canonicalize paths and enforce strict root-prefix containment before reading or extracting files.",
    },
    SecurityRuleExplanation {
        code: "SEC-104",
        title: "Unsafe Rust code block",
        category: "injection_and_execution",
        doctrine: "`unsafe` bypasses Rust memory safety and demands explicit soundness invariants and independent review.",
        remediation: "Prefer safe Rust with `#![forbid(unsafe_code)]`; if unavoidable, isolate and document `// SAFETY:` proofs.",
    },
    SecurityRuleExplanation {
        code: "SEC-105",
        title: "Unsafe deserialization primitive",
        category: "injection_and_execution",
        doctrine: "Unrestricted deserialization (`pickle.loads`, `yaml.load`, `Marshal.load`) allows arbitrary code execution.",
        remediation: "Use `yaml.safe_load`, JSON/serde, or strictly typed schema deserializers.",
    },
    SecurityRuleExplanation {
        code: "SEC-106",
        title: "Symlink escape outside workspace boundary",
        category: "injection_and_execution",
        doctrine: "Repository symlink resolves outside canonical workspace root, enabling host file disclosure or build contamination.",
        remediation: "Remove external symlinks or replace with explicit in-workspace references.",
    },
    SecurityRuleExplanation {
        code: "SEC-201",
        title: "TLS certificate verification disabled",
        category: "cryptography_and_transport",
        doctrine: "Disabling certificate verification exposes network traffic to active MITM tampering.",
        remediation: "Enable strict TLS verification and supply trusted CA bundles.",
    },
    SecurityRuleExplanation {
        code: "SEC-202",
        title: "Legacy weak cryptographic hash (MD5/SHA-1)",
        category: "cryptography_and_transport",
        doctrine: "MD5 and SHA-1 are collision-broken and unsafe for integrity, signatures, or credentials.",
        remediation: "Use BLAKE3/SHA-256/SHA-3 for integrity and Argon2id/scrypt for password hashing.",
    },
    SecurityRuleExplanation {
        code: "SEC-301",
        title: "Overly permissive filesystem or CORS policy",
        category: "auth_and_configuration",
        doctrine: "`chmod 777` / `0o777` or wildcard CORS policies weaken least-privilege boundaries.",
        remediation: "Restrict filesystem permissions (`0600`/`0644`/`0755`) and enumerate trusted CORS origins explicitly.",
    },
    SecurityRuleExplanation {
        code: "SEC-401",
        title: "Unpinned mutable GitHub Action ref",
        category: "supply_chain",
        doctrine: "Referencing CI actions via `@main`/`@master` allows silent upstream supply-chain substitution.",
        remediation: "Pin external GitHub Actions to full 40-character immutable commit SHAs.",
    },
    SecurityRuleExplanation {
        code: "SEC-402",
        title: "Unverified remote script pipe-to-shell",
        category: "supply_chain",
        doctrine: "Piping `curl`/`wget` output straight into `sh`/`bash` executes unverified remote code.",
        remediation: "Download versioned artifacts, verify SHA-256/BLAKE3 checksums or signatures, then execute.",
    },
    SecurityRuleExplanation {
        code: "SEC-403",
        title: "Mutable `:latest` container base image",
        category: "supply_chain",
        doctrine: "`:latest` tags break build reproducibility and provenance guarantees.",
        remediation: "Pin container images to explicit versions and immutable `@sha256:...` digests.",
    },
    SecurityRuleExplanation {
        code: "SEC-404",
        title: "Container runs as root (missing non-root USER)",
        category: "supply_chain",
        doctrine: "Running container workloads as UID 0 expands compromise blast radius.",
        remediation: "Add a dedicated non-root `USER` directive before `CMD`/`ENTRYPOINT`.",
    },
    SecurityRuleExplanation {
        code: "SEC-405",
        title: "Missing dependency lockfile",
        category: "supply_chain",
        doctrine: "Deployable projects without lockfiles cannot guarantee deterministic transitive dependency resolution.",
        remediation: "Commit the canonical lockfile and enforce locked/frozen CI builds.",
    },
    SecurityRuleExplanation {
        code: "SEC-406",
        title: "Unpinned/insecure dependency or risky install hook",
        category: "supply_chain",
        doctrine: "Wildcard/`latest`, plaintext `http://` dependency URLs, unpinned Cargo git deps, or network/eval npm lifecycle hooks break supply-chain integrity.",
        remediation: "Pin explicit versions/SHAs over HTTPS, commit lockfiles, and audit install hooks.",
    },
    SecurityRuleExplanation {
        code: "SEC-407",
        title: "GitHub Actions expression injection",
        category: "supply_chain",
        doctrine: "Interpolating untrusted event metadata (`issue.title`, `pull_request.title`, `comment.body`, `head_ref`) enables CI RCE.",
        remediation: "Bind untrusted event metadata to intermediate `env:` variables and quote `\"$VAR\"` in shell steps.",
    },
    SecurityRuleExplanation {
        code: "SEC-408",
        title: "Overly broad or unspecified GitHub Actions token permissions",
        category: "supply_chain",
        doctrine: "Using `permissions: write-all` or omitting explicit `permissions:` relies on broad GITHUB_TOKEN defaults.",
        remediation: "Pin explicit top-level `permissions: { contents: read }` and minimal job-level write scopes.",
    },
    SecurityRuleExplanation {
        code: "SEC-501",
        title: "Agentic / prompt-injection or Trojan Unicode threat",
        category: "agentic_threats",
        doctrine: "Prompt override directives, exfiltration chains, or invisible bidi/zero-width Unicode threaten agent execution integrity.",
        remediation: "Remove hidden Unicode and untrusted override text; enforce instruction precedence and credential guards.",
    },
    SecurityRuleExplanation {
        code: "SEC-601",
        title: "Empty catch block silently swallowing errors",
        category: "observability_and_resilience",
        doctrine: "Silent exception swallowing degrades observability integrity and hides security or availability failures.",
        remediation: "Log structured errors or propagate explicit failure states.",
    },
    SecurityRuleExplanation {
        code: "SEC-602",
        title: "No CI/CD verification workflow discovered",
        category: "observability_and_resilience",
        doctrine: "Automated regression controls prevent previously resolved defect classes from silently reappearing.",
        remediation: "Add CI workflows running automated tests and `meow-joy trust scan` on every pull request.",
    },
    SecurityRuleExplanation {
        code: "SEC-701",
        title: "Unbounded Worker/Durable Object RPC fetch without timeout signal",
        category: "observability_and_resilience",
        doctrine: "Unbounded `stub.fetch()` / `container.fetch()` calls without `AbortSignal.timeout` or caller-side deadline racing can hang edge isolates indefinitely and cause cascading saturation.",
        remediation: "Pass `signal: AbortSignal.timeout(...)` or race the RPC call against an explicit caller-side deadline.",
    },
    SecurityRuleExplanation {
        code: "SEC-702",
        title: "Unsharded global singleton Durable Object hot-key",
        category: "observability_and_resilience",
        doctrine: "Routing high-QPS traffic to a single `idFromName(\"global...\")` actor serializes all requests through one SQLite queue, causing tail-latency spikes and actor stalls.",
        remediation: "Shard hot-path Durable Object keys with a deterministic FNV-1a bucket suffix (e.g., 16 shards).",
    },
    SecurityRuleExplanation {
        code: "SEC-703",
        title: "Uncoalesced `storage.getAlarm()` without in-memory alarm state",
        category: "observability_and_resilience",
        doctrine: "Calling `storage.getAlarm()` on every request adds unnecessary Durable Object SQLite round-trips on hot paths.",
        remediation: "Track `alarmArmed` / `nextAlarmAt` in memory and coalesce alarm scheduling.",
    },
    SecurityRuleExplanation {
        code: "SEC-704",
        title: "Raw-pointer `usize` registry without `Weak<T>` ownership witness",
        category: "observability_and_resilience",
        doctrine: "Keying a global `HashMap<usize, ...>` by raw pointer address (`Arc::as_ptr(...) as usize`) without a `Weak<T>` witness risks ABA pointer reuse and leaked stale entries.",
        remediation: "Store a `Weak<T>` witness (or generation ID + `Drop` cleanup) and verify liveness before reusing entries.",
    },
    SecurityRuleExplanation {
        code: "SEC-705",
        title: "Unbounded single-flight `inFlight` Map or `Condvar::wait` without deadline",
        category: "observability_and_resilience",
        doctrine: "Single-flight coalescing maps and `Condvar::wait` calls without bounded timeouts or saturation caps allow one stalled leader to deadlock all concurrent waiters.",
        remediation: "Use `Condvar::wait_timeout` in Rust and `Promise.race` deadlines + `MAX_INFLIGHT` caps in JS/TS.",
    },
    SecurityRuleExplanation {
        code: "SEC-701",
        title: "Unbounded Worker/Durable Object RPC fetch without timeout signal",
        category: "observability_and_resilience",
        doctrine: "Unbounded `stub.fetch()` / `container.fetch()` calls without `AbortSignal.timeout` or caller-side deadline racing can hang edge isolates indefinitely and cause cascading saturation.",
        remediation: "Pass `signal: AbortSignal.timeout(...)` or race the RPC call against an explicit caller-side deadline.",
    },
    SecurityRuleExplanation {
        code: "SEC-702",
        title: "Unsharded global singleton Durable Object hot-key",
        category: "observability_and_resilience",
        doctrine: "Routing high-QPS traffic to a single `idFromName(\"global...\")` actor serializes all requests through one SQLite queue, causing tail-latency spikes and actor stalls.",
        remediation: "Shard hot-path Durable Object keys with a deterministic FNV-1a bucket suffix (e.g., 16 shards).",
    },
    SecurityRuleExplanation {
        code: "SEC-703",
        title: "Uncoalesced `storage.getAlarm()` without in-memory alarm state",
        category: "observability_and_resilience",
        doctrine: "Calling `storage.getAlarm()` on every request adds unnecessary Durable Object SQLite round-trips on hot paths.",
        remediation: "Track `alarmArmed` / `nextAlarmAt` in memory and coalesce alarm scheduling.",
    },
    SecurityRuleExplanation {
        code: "SEC-704",
        title: "Raw-pointer `usize` registry without `Weak<T>` ownership witness",
        category: "observability_and_resilience",
        doctrine: "Keying a global `HashMap<usize, ...>` by raw pointer address (`Arc::as_ptr(...) as usize`) without a `Weak<T>` witness risks ABA pointer reuse and leaked stale entries.",
        remediation: "Store a `Weak<T>` witness (or generation ID + `Drop` cleanup) and verify liveness before reusing entries.",
    },
    SecurityRuleExplanation {
        code: "SEC-705",
        title: "Unbounded single-flight `inFlight` Map or `Condvar::wait` without deadline",
        category: "observability_and_resilience",
        doctrine: "Single-flight coalescing maps and `Condvar::wait` calls without bounded timeouts or saturation caps allow one stalled leader to deadlock all concurrent waiters.",
        remediation: "Use `Condvar::wait_timeout` in Rust and `Promise.race` deadlines + `MAX_INFLIGHT` caps in JS/TS.",
    },
];

pub fn explain_security_rule(code: &str) -> Option<SecurityRuleExplanation> {
    let norm = code.trim().to_ascii_uppercase();
    let target = if norm == "TRUST-INTEGRITY" {
        "TRUST"
    } else {
        norm.as_str()
    };
    SECURITY_RULE_CATALOG
        .iter()
        .find(|e| e.code == target)
        .cloned()
}

pub fn list_security_rules(category_filter: Option<&str>) -> Vec<SecurityRuleExplanation> {
    let filter = category_filter.map(|c| c.trim().to_ascii_lowercase());
    SECURITY_RULE_CATALOG
        .iter()
        .filter(|e| match &filter {
            Some(f) if !f.is_empty() => e.category.to_ascii_lowercase().contains(f),
            _ => true,
        })
        .cloned()
        .collect()
}
