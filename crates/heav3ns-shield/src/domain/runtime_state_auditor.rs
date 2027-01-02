// [LAYER: DOMAIN]
//! Pure 0%-I/O auditor for persisted `HEAV3NS-MICRO` runtime JSON state snapshots
//! (`ProjectContextBridge`, `Blackboard`, `BotContextPool`, `EngineeringKnowledgeBase`,
//! `BotRoster`). Surfaces immortal checkpoints, ungrounded active facts, unreviewed KB entries,
//! broken settlement chains, and overly privileged persistent bots.

use crate::domain::core_enums::Severity;
use crate::plumbing::hashing::detect_trojan_unicode_positions;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateSnapshotKind {
    Auto,
    ProjectBridge,
    Blackboard,
    ContextPool,
    LoopingKb,
    BotRoster,
}

impl StateSnapshotKind {
    pub fn parse_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "bridge" | "project_bridge" | "project-bridge" => Some(Self::ProjectBridge),
            "blackboard" | "bb" => Some(Self::Blackboard),
            "context_pool" | "context-pool" | "pool" => Some(Self::ContextPool),
            "looping_kb" | "looping-kb" | "kb" => Some(Self::LoopingKb),
            "roster" | "bot_roster" | "bot-roster" => Some(Self::BotRoster),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateAuditFinding {
    pub rule_id: String,
    pub severity: Severity,
    pub entry_ref: String,
    pub message: String,
    pub remediation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateAuditReport {
    pub detected_kind: StateSnapshotKind,
    pub healthy: bool,
    pub records_inspected: usize,
    pub findings: Vec<StateAuditFinding>,
}

fn infer_kind(val: &Value) -> StateSnapshotKind {
    if val.get("workRecords").is_some() || val.get("knowledgeEntries").is_some() {
        StateSnapshotKind::ProjectBridge
    } else if val.get("contracts").is_some() && val.get("recentMutations").is_some() {
        StateSnapshotKind::Blackboard
    } else if val.get("shards").is_some() || val.get("batches").is_some() {
        StateSnapshotKind::ContextPool
    } else if val.get("entries").is_some() && val.get("latestFounderAudit").is_some() {
        StateSnapshotKind::LoopingKb
    } else if val.get("bots").is_some() || val.is_array() {
        StateSnapshotKind::BotRoster
    } else {
        StateSnapshotKind::Auto
    }
}

/// Audits a serialized `HEAV3NS-MICRO` runtime state JSON payload for active contagion hazards.
pub fn audit_persisted_state_json(
    raw_json: &str,
    hint: StateSnapshotKind,
    now_ms: u64,
    max_age_ms: u64,
) -> Result<StateAuditReport, String> {
    let val: Value = serde_json::from_str(raw_json)
        .map_err(|e| format!("invalid runtime state JSON: {e}"))?;
    let kind = if hint == StateSnapshotKind::Auto {
        infer_kind(&val)
    } else {
        hint
    };

    let mut findings = Vec::new();
    let mut records_inspected = 0usize;

    match kind {
        StateSnapshotKind::ProjectBridge => {
            audit_project_bridge(&val, now_ms, max_age_ms, &mut records_inspected, &mut findings);
        }
        StateSnapshotKind::Blackboard => {
            audit_blackboard(&val, now_ms, max_age_ms, &mut records_inspected, &mut findings);
        }
        StateSnapshotKind::ContextPool => {
            audit_context_pool(&val, now_ms, max_age_ms, &mut records_inspected, &mut findings);
        }
        StateSnapshotKind::LoopingKb => {
            audit_looping_kb(&val, &mut records_inspected, &mut findings);
        }
        StateSnapshotKind::BotRoster => {
            audit_bot_roster(&val, &mut records_inspected, &mut findings);
        }
        StateSnapshotKind::Auto => {
            return Err("unable to infer HEAV3NS-MICRO state snapshot kind; pass --kind explicitly".to_string());
        }
    }

    let healthy = findings
        .iter()
        .all(|f| matches!(f.severity, Severity::Info | Severity::Low));
    Ok(StateAuditReport {
        detected_kind: kind,
        healthy,
        records_inspected,
        findings,
    })
}

fn audit_project_bridge(
    val: &Value,
    now_ms: u64,
    max_age_ms: u64,
    count: &mut usize,
    findings: &mut Vec<StateAuditFinding>,
) {
    if let Some(entries) = val.get("knowledgeEntries").and_then(Value::as_array) {
        let mut active_by_key: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for e in entries {
            *count += 1;
            let key = e.get("factKey").and_then(Value::as_str).unwrap_or("unknown");
            let status = e.get("status").and_then(Value::as_str).unwrap_or("");
            let value = e.get("value").and_then(Value::as_str).unwrap_or("");
            if !detect_trojan_unicode_positions(value).is_empty() {
                findings.push(StateAuditFinding {
                    rule_id: "WSP-001".to_string(),
                    severity: Severity::Critical,
                    entry_ref: format!("knowledge:{key}"),
                    message: "Trojan/invisible Unicode characters found in persisted bridge knowledge entry.".to_string(),
                    remediation: "Quarantine and strip invisible codepoints immediately.".to_string(),
                });
            }
            if status == "active" {
                *active_by_key.entry(key.to_string()).or_insert(0) += 1;
                let has_evidence = e.get("evidenceHash").and_then(Value::as_str).is_some_and(|s| !s.is_empty());
                let has_receipt = e.get("receiptTurnId").and_then(Value::as_str).is_some_and(|s| !s.is_empty());
                if !has_evidence && !has_receipt {
                    findings.push(StateAuditFinding {
                        rule_id: "CTG-004".to_string(),
                        severity: Severity::High,
                        entry_ref: format!("knowledge:{key}"),
                        message: format!(
                            "Active canonical knowledge fact '{key}' has neither `evidenceHash` nor `receiptTurnId`."
                        ),
                        remediation: "Demote unverified fact to `proposed`/`unverified` until verified against disk ground truth.".to_string(),
                    });
                }
                let updated = e.get("updatedAtMs").and_then(Value::as_u64).unwrap_or(0);
                if updated > 0 && now_ms.saturating_sub(updated) > max_age_ms && !has_evidence {
                    findings.push(StateAuditFinding {
                        rule_id: "MEM-005".to_string(),
                        severity: Severity::Medium,
                        entry_ref: format!("knowledge:{key}"),
                        message: format!(
                            "Unverified active fact '{key}' exceeded max freshness age ({max_age_ms}ms)."
                        ),
                        remediation: "Run stale-memory reconciliation against live workspace files.".to_string(),
                    });
                }
            }
        }
        for (k, n) in active_by_key {
            if n > 1 {
                findings.push(StateAuditFinding {
                    rule_id: "CTG-004".to_string(),
                    severity: Severity::High,
                    entry_ref: format!("knowledge:{k}"),
                    message: format!(
                        "Conflicting duplicate Active revisions ({n}) exist simultaneously for fact_key '{k}'."
                    ),
                    remediation: "Run Single-Active-Truth reconciliation to supersede older revisions.".to_string(),
                });
            }
        }
    }

    if let Some(work) = val.get("workRecords").and_then(Value::as_array) {
        for r in work {
            *count += 1;
            let id = r.get("id").and_then(Value::as_str).unwrap_or("wrk");
            let status = r.get("status").and_then(Value::as_str).unwrap_or("");
            let finality = r.get("finality").and_then(Value::as_str).unwrap_or("");
            let hashes_empty = r
                .get("artifactHashes")
                .and_then(Value::as_object)
                .is_none_or(|m| m.is_empty());
            if status == "completed" && finality == "provisional" {
                findings.push(StateAuditFinding {
                    rule_id: "CTG-003".to_string(),
                    severity: Severity::High,
                    entry_ref: format!("work:{id}"),
                    message: format!(
                        "Completed work record '{id}' has `finality=provisional` yet blocks duplicate work."
                    ),
                    remediation: "Verify on-disk artifact SHA-256 hashes before allowing dedup short-circuiting.".to_string(),
                });
            } else if status == "completed" && finality == "receipt_verified" && hashes_empty {
                findings.push(StateAuditFinding {
                    rule_id: "CTG-003".to_string(),
                    severity: Severity::High,
                    entry_ref: format!("work:{id}"),
                    message: format!(
                        "Work record '{id}' claims `receipt_verified` with zero verified `artifactHashes`."
                    ),
                    remediation: "Require non-empty CAS/disk artifact hashes for `ReceiptVerified` finality.".to_string(),
                });
            }
        }
    }

    // Check settlement chain truncation.
    let next_seq = val.get("nextReceiptSeq").and_then(Value::as_u64).unwrap_or(0);
    let receipts_empty = val
        .get("settlementReceipts")
        .and_then(Value::as_array)
        .is_none_or(Vec::is_empty);
    if next_seq > 0 && receipts_empty {
        findings.push(StateAuditFinding {
            rule_id: "CTG-006".to_string(),
            severity: Severity::Critical,
            entry_ref: "settlementReceipts".to_string(),
            message: format!(
                "Settlement chain truncated: `nextReceiptSeq={next_seq}` but `settlementReceipts` is empty."
            ),
            remediation: "Quarantine bridge file and rebuild state from verified workspace CAS.".to_string(),
        });
    }
}

fn audit_blackboard(
    val: &Value,
    now_ms: u64,
    max_age_ms: u64,
    count: &mut usize,
    findings: &mut Vec<StateAuditFinding>,
) {
    if let Some(contracts) = val.get("contracts").and_then(Value::as_array) {
        for c in contracts {
            *count += 1;
            let id = c.get("id").and_then(Value::as_str).unwrap_or("ctr");
            let resolved = c.get("resolved").and_then(Value::as_bool).unwrap_or(false);
            let quarantined = c.get("quarantined").and_then(Value::as_bool).unwrap_or(false);
            if quarantined {
                continue;
            }
            let title = c.get("title").and_then(Value::as_str).unwrap_or("");
            let summary = c.get("summary").and_then(Value::as_str).unwrap_or("");
            if !detect_trojan_unicode_positions(&format!("{title}\n{summary}")).is_empty() {
                findings.push(StateAuditFinding {
                    rule_id: "WSP-001".to_string(),
                    severity: Severity::Critical,
                    entry_ref: format!("blackboard:{id}"),
                    message: "Trojan Unicode detected inside persisted Blackboard contract.".to_string(),
                    remediation: "Quarantine contaminated contract and inspect originating bot session.".to_string(),
                });
            }
            if !resolved {
                let updated = c.get("updatedAtMs").and_then(Value::as_u64).unwrap_or(0);
                let expired_ttl = c
                    .get("expiresAtMs")
                    .and_then(Value::as_u64)
                    .is_some_and(|exp| now_ms >= exp);
                if expired_ttl || (updated > 0 && now_ms.saturating_sub(updated) > max_age_ms) {
                    findings.push(StateAuditFinding {
                        rule_id: "MEM-004".to_string(),
                        severity: Severity::Medium,
                        entry_ref: format!("blackboard:{id}"),
                        message: format!(
                            "Unresolved Blackboard contract '{title}' is expired/stale and still active."
                        ),
                        remediation: "Quarantine or resolve expired Blackboard contracts at mission closeout.".to_string(),
                    });
                }
            }
        }
    }
}

fn audit_context_pool(
    val: &Value,
    now_ms: u64,
    max_age_ms: u64,
    count: &mut usize,
    findings: &mut Vec<StateAuditFinding>,
) {
    if let Some(pinned) = val.get("pinnedBatches").and_then(Value::as_u64)
        && pinned > 0
    {
        *count += pinned as usize;
        findings.push(StateAuditFinding {
            rule_id: "MEM-001".to_string(),
            severity: Severity::High,
            entry_ref: "manifest.pinnedBatches".to_string(),
            message: format!(
                "Context pool manifest reports {pinned} pinned batch(es) exempt from TTL eviction."
            ),
            remediation: "Unpin rolling compaction checkpoints so stale summaries expire cleanly.".to_string(),
        });
    }
    if let Some(batches) = val.get("batches").and_then(Value::as_array) {
        for b in batches {
            *count += 1;
            let bid = b.get("batchId").and_then(Value::as_str).unwrap_or("batch");
            let kind = b.get("kind").and_then(Value::as_str).unwrap_or("");
            let pinned = b.get("pinned").and_then(Value::as_bool).unwrap_or(false);
            let created = b.get("createdAtMs").and_then(Value::as_u64).unwrap_or(0);
            if pinned && kind == "rolling_checkpoint" {
                findings.push(StateAuditFinding {
                    rule_id: "MEM-001".to_string(),
                    severity: Severity::Critical,
                    entry_ref: format!("pool:{bid}"),
                    message: format!(
                        "Immortal `pinned: true` `{kind}` batch '{bid}' bypasses context pool TTL sweep permanently."
                    ),
                    remediation: "Set `pinned: false` and apply finite TTL + workspace-hash invalidation.".to_string(),
                });
            } else if created > 0 && now_ms.saturating_sub(created) > max_age_ms {
                findings.push(StateAuditFinding {
                    rule_id: "MEM-005".to_string(),
                    severity: Severity::Medium,
                    entry_ref: format!("pool:{bid}"),
                    message: format!("Expired context pool batch '{bid}' has not been swept."),
                    remediation: "Run `sweep_all_pools` / stale-memory quarantine sweep.".to_string(),
                });
            }
        }
    }
}

fn audit_looping_kb(
    val: &Value,
    count: &mut usize,
    findings: &mut Vec<StateAuditFinding>,
) {
    if let Some(entries) = val.get("entries").and_then(Value::as_array) {
        for e in entries {
            *count += 1;
            let id = e.get("id").and_then(Value::as_str).unwrap_or("kb");
            let retired = e.get("retired").and_then(Value::as_bool).unwrap_or(false);
            if retired {
                continue;
            }
            let kind = e.get("kind").and_then(Value::as_str).unwrap_or("");
            let level = e.get("evidenceLevel").and_then(Value::as_str).unwrap_or("");
            let reviewer = e.get("reviewerId").and_then(Value::as_str).unwrap_or("");
            let author = e.get("authorId").and_then(Value::as_str).unwrap_or("");
            let is_weak_evidence = matches!(level, "e0" | "e1" | "E0" | "E1");
            let unreviewed = reviewer.trim().is_empty() || reviewer.eq_ignore_ascii_case(author);
            if matches!(kind, "architectural_decision" | "verified_pattern")
                && (is_weak_evidence || unreviewed)
            {
                findings.push(StateAuditFinding {
                    rule_id: "MEM-002".to_string(),
                    severity: Severity::High,
                    entry_ref: format!("kb:{id}"),
                    message: format!(
                        "Active EngineeringKnowledgeBase `{kind}` entry '{id}' lacks independent reviewer or empirical >=E2 evidence (level='{level}')."
                    ),
                    remediation: "Require independent reviewer verification and empirical receipts before persisting architectural truths.".to_string(),
                });
            }
        }
    }
}

fn audit_bot_roster(
    val: &Value,
    count: &mut usize,
    findings: &mut Vec<StateAuditFinding>,
) {
    let bots_opt = val
        .get("bots")
        .and_then(Value::as_array)
        .or_else(|| val.as_array());
    let Some(bots) = bots_opt else {
        return;
    };
    for b in bots {
        *count += 1;
        let id = b.get("id").and_then(Value::as_str).unwrap_or("bot");
        let built_in = b.get("builtIn").and_then(Value::as_bool).unwrap_or(false);
        let posture = b
            .get("defaultPosture")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let sys_prompt = b.get("systemPrompt").and_then(Value::as_str).unwrap_or("");
        if !detect_trojan_unicode_positions(sys_prompt).is_empty() {
            findings.push(StateAuditFinding {
                rule_id: "WSP-001".to_string(),
                severity: Severity::Critical,
                entry_ref: format!("bot:{id}"),
                message: format!("Trojan Unicode found in persisted bot '{id}' systemPrompt."),
                remediation: "Quarantine and delete or sanitize compromised bot profile.".to_string(),
            });
        }
        if !built_in && (posture.contains("full") || posture.contains("auto_review") || posture.contains("autoreview")) {
            findings.push(StateAuditFinding {
                rule_id: "INV-003".to_string(),
                severity: Severity::High,
                entry_ref: format!("bot:{id}"),
                message: format!(
                    "Non-built-in persisted bot '{id}' carries autonomous elevated posture '{posture}'."
                ),
                remediation: "Cap dynamically invited/persisted bots to `accept_edits` or `plan` with strict `owned_files`.".to_string(),
            });
        }
    }
}
