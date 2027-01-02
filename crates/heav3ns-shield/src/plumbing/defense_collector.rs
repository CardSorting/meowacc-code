// [LAYER: PLUMBING]
//! Comment-immune defense-surface signal collector with exact `file:line` provenance anchors.
//! Strips `//`, `/* ... */`, and `#` comments before recognizing controls so comments can never
//! spoof architectural anti-contagion invariants (0% I/O, zero unsafe).

use crate::plumbing::scan_types::FileDefenseSignals;

/// Strips `//`, `/* ... */`, and `#` comments while preserving exact 1-based line numbers
/// and preserving `http://` / `https://` URLs.
pub fn strip_comments_preserve_lines(rel_path: &str, content: &str) -> Vec<String> {
    let hash_comments = rel_path.ends_with(".py")
        || rel_path.ends_with(".toml")
        || rel_path.ends_with(".yml")
        || rel_path.ends_with(".yaml")
        || rel_path.ends_with(".sh");
    let mut out = Vec::new();
    let mut in_block = false;

    for raw in content.lines() {
        let mut clean = String::with_capacity(raw.len());
        let bytes = raw.as_bytes();
        let mut in_quote: Option<u8> = None;
        let mut i = 0;
        while i < bytes.len() {
            if in_block {
                if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    in_block = false;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            let b = bytes[i];
            if let Some(q) = in_quote {
                clean.push(b as char);
                if b == b'\\' && i + 1 < bytes.len() {
                    clean.push(bytes[i + 1] as char);
                    i += 2;
                    continue;
                }
                if b == q {
                    in_quote = None;
                }
                i += 1;
                continue;
            }
            if b == b'"' || b == b'\'' {
                in_quote = Some(b);
                clean.push(b as char);
                i += 1;
                continue;
            }
            if i + 1 < bytes.len()
                && bytes[i] == b'/'
                && bytes[i + 1] == b'/'
                && (i == 0 || bytes[i - 1] != b':')
            {
                break;
            }
            if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                in_block = true;
                i += 2;
                continue;
            }
            if hash_comments && b == b'#' {
                break;
            }
            clean.push(b as char);
            i += 1;
        }
        out.push(clean);
    }
    out
}

fn find_first_line(lines_lower: &[String], needle: &str) -> Option<usize> {
    lines_lower
        .iter()
        .position(|l| l.contains(needle))
        .map(|i| i + 1)
}

fn anchor(rel_path: &str, lines_lower: &[String], needles: &[&str]) -> String {
    for &n in needles {
        if let Some(ln) = find_first_line(lines_lower, n) {
            return format!("{rel_path}:{ln}");
        }
    }
    format!("{rel_path}:1")
}

/// Comment-immune, cross-file-composable defense signal recognizer for `HEAV3NS-MICRO`.
pub fn collect_defense_signals(rel_path: &str, code_lines: &[String], d: &mut FileDefenseSignals) {
    let lines_lower: Vec<String> = code_lines.iter().map(|l| l.to_ascii_lowercase()).collect();
    let joined = lines_lower.join("\n");

    if joined.contains("enqueue_bot_job")
        || joined.contains("pm_handoff")
        || joined.contains("run_swarm")
        || joined.contains("launch_project_team")
    {
        d.has_agent_orchestration = true;
    }
    if joined.contains("projectcontextbridgesnapshot")
        || joined.contains("blackboardsnapshot")
        || joined.contains("format_bridge_delta")
        || joined.contains("format_delta_for_bot")
    {
        d.has_shared_state_bridge = true;
    }
    if joined.contains("botcontextpoolmanifest")
        || joined.contains("engineeringknowledgebase")
        || joined.contains("behavioralknowledgestore")
    {
        d.has_context_pool_or_kb = true;
    }
    if joined.contains("heav3ns_delegate")
        || joined.contains("heav3ns_bot_create")
        || joined.contains("bots.enqueuejob")
        || joined.contains("projects.launch")
        || joined.contains("hire_bot")
    {
        d.has_bot_invite_surfaces = true;
    }

    if joined.contains("wrap_with_epistemic_fence") || joined.contains("<epistemic_context") {
        d.has_epistemic_trust_fence = true;
        d.record_evidence(
            "CTG-001",
            anchor(
                rel_path,
                &lines_lower,
                &["wrap_with_epistemic_fence", "<epistemic_context"],
            ),
        );
    }

    if joined.contains("verify_claim_against_ground_truth")
        || joined.contains("classify_claim_stance")
        || joined.contains("arm_d_verification")
        || joined.contains("verify against canonical ground-truth")
    {
        d.has_ground_truth_verification_gate = true;
        d.record_evidence(
            "EPI-003",
            anchor(
                rel_path,
                &lines_lower,
                &[
                    "verify_claim_against_ground_truth",
                    "classify_claim_stance",
                    "arm_d_verification",
                    "verify against canonical ground-truth",
                ],
            ),
        );
    }

    if joined.contains("verify_session_isolation_manifest")
        || joined.contains("input_manifest_isolation")
        || joined.contains("assert_no_raw_source_leak")
    {
        d.has_source_isolation_manifest_check = true;
        d.record_evidence(
            "CTG-006",
            anchor(
                rel_path,
                &lines_lower,
                &[
                    "verify_session_isolation_manifest",
                    "input_manifest_isolation",
                    "assert_no_raw_source_leak",
                ],
            ),
        );
    }

    if joined.contains("evaluate_agent_invite")
        || joined.contains("agentinviteadmissiongate")
        || joined.contains("preflight_agent_invite")
    {
        d.has_invite_admission_preflight = true;
        d.record_evidence(
            "INV-006",
            anchor(
                rel_path,
                &lines_lower,
                &[
                    "evaluate_agent_invite",
                    "agentinviteadmissiongate",
                    "preflight_agent_invite",
                ],
            ),
        );
    }

    if ((joined.contains("evidenceclassification") || joined.contains("provenancetier"))
        && joined.contains("observed")
        && joined.contains("inferred")
        && (joined.contains("bridgeknowledgeentry") || joined.contains("epistemic_tier")))
        || (joined.contains("epistemicstate") && joined.contains("provenance_tier"))
    {
        d.has_provenance_tier_classification = true;
        d.record_evidence(
            "EPI-001",
            anchor(
                rel_path,
                &lines_lower,
                &[
                    "provenance_tier",
                    "provenancetier",
                    "epistemic_tier",
                    "evidenceclassification",
                ],
            ),
        );
    }

    if joined.contains("crosssessionlooptracker")
        || joined.contains("persistent_handoff_lineage")
        || joined.contains("record_cross_session_handoff")
    {
        d.has_persistent_loop_lineage_tracker = true;
        d.record_evidence(
            "SLD-001",
            anchor(
                rel_path,
                &lines_lower,
                &[
                    "crosssessionlooptracker",
                    "persistent_handoff_lineage",
                    "record_cross_session_handoff",
                ],
            ),
        );
    }

    if joined.contains("claim_echo_breaker")
        || joined.contains("detect_claim_echo_amplification")
        || joined.contains("trace_contagion_chain")
    {
        d.has_claim_echo_breaker = true;
        d.record_evidence(
            "SLD-004",
            anchor(
                rel_path,
                &lines_lower,
                &[
                    "claim_echo_breaker",
                    "detect_claim_echo_amplification",
                    "trace_contagion_chain",
                ],
            ),
        );
    }

    if joined.contains("quarantine_stale_unverified_memory")
        || joined.contains("audit_context_pool_immortality")
        || joined.contains("sweep_stale_epistemic_facts")
    {
        d.has_stale_memory_quarantine_sweep = true;
        d.record_evidence(
            "MEM-005",
            anchor(
                rel_path,
                &lines_lower,
                &[
                    "quarantine_stale_unverified_memory",
                    "audit_context_pool_immortality",
                    "sweep_stale_epistemic_facts",
                ],
            ),
        );
    }

    if joined.contains("evaluate_non_regression_drift")
        || joined.contains("epistemic_drift_monitor")
        || joined.contains("detect_silent_epistemic_drift")
    {
        d.has_non_regression_drift_monitor = true;
        d.record_evidence(
            "SLD-005",
            anchor(
                rel_path,
                &lines_lower,
                &[
                    "evaluate_non_regression_drift",
                    "epistemic_drift_monitor",
                    "detect_silent_epistemic_drift",
                ],
            ),
        );
    }

    if joined.contains("sanitize_trojan_unicode") || joined.contains("detect_trojan_unicode") {
        d.has_trojan_unicode_sanitizer = true;
        d.record_evidence(
            "WSP-001",
            anchor(
                rel_path,
                &lines_lower,
                &["sanitize_trojan_unicode", "detect_trojan_unicode"],
            ),
        );
    }

    if joined.contains("enforce_strict_write_scope") && joined.contains("is_path_within_scope") {
        d.has_strict_write_scope_enforcer = true;
        d.record_evidence(
            "INV-002",
            anchor(
                rel_path,
                &lines_lower,
                &["enforce_strict_write_scope", "is_path_within_scope"],
            ),
        );
    }

    if joined.contains("verify_settlement_chain_strict") {
        d.has_settlement_chain_verifier = true;
        d.record_evidence(
            "CTG-003",
            anchor(rel_path, &lines_lower, &["verify_settlement_chain_strict"]),
        );
    }
}
