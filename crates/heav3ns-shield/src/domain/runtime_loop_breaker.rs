// [LAYER: DOMAIN]
//! Durable, serializable 0%-I/O Cross-Session Epistemic Oscillation & Non-Regression Loop
//! Breaker (`CrossSessionLoopTracker`): detects slow cross-restart handoff rings (`A->B->C->A`),
//! cross-session file/claim flip-flops (`H1 -> H2 -> H1`), unverified claim-echo amplification
//! across independent sessions, and success-blind recurring routine drift loops.

use crate::domain::drift_models::NonRegressionDriftFinding;
use crate::plumbing::hashing::{blake3_hex, normalize_epistemic_text};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const DEFAULT_MAX_CLAIM_ECHO_SESSIONS: usize = 2;
pub const DEFAULT_MAX_ROUTINE_UNCHANGED_SUCCESSES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossSessionEdge {
    pub from_bot: String,
    pub to_bot: String,
    pub session_id: String,
    pub claim_fingerprint: String,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactStateFlip {
    pub session_id: String,
    pub bot_id: String,
    pub state_hash: String,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", content = "finding", rename_all = "snake_case")]
pub enum LoopBreakVerdict {
    Allow,
    TripBreaker(NonRegressionDriftFinding),
}

/// Serializable durable tracker designed to persist across process restarts and sprints so
/// non-regression epistemic loops cannot evade RAM-only or turn-scoped guards (`SLD-001..005`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossSessionLoopTracker {
    #[serde(default)]
    pub handoff_edges: Vec<CrossSessionEdge>,
    /// `artifact_or_claim_key -> ordered history of cross-session state hashes`.
    #[serde(default)]
    pub artifact_history: BTreeMap<String, Vec<ArtifactStateFlip>>,
    /// `unverified_claim_fingerprint -> distinct session IDs that relayed it without new evidence`.
    #[serde(default)]
    pub unverified_claim_echoes: BTreeMap<String, Vec<String>>,
    /// `routine_id -> recent output/artifact digests across consecutive "successful" runs`.
    #[serde(default)]
    pub routine_success_digests: BTreeMap<String, Vec<String>>,
}

impl CrossSessionLoopTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn fingerprint_claim(claim_text: &str) -> String {
        let norm = normalize_epistemic_text(claim_text).replace(" x ", "x");
        blake3_hex(norm.as_bytes())[..16].to_string()
    }

    /// Records a cross-session handoff edge (`from_bot -> to_bot`) and checks whether it closes a
    /// persistent N-hop cyclic handoff ring across sessions or restarts (`SLD-001`).
    pub fn record_handoff_edge(
        &mut self,
        from_bot: &str,
        to_bot: &str,
        session_id: &str,
        claim_text: &str,
        timestamp_ms: u64,
    ) -> LoopBreakVerdict {
        let fp = Self::fingerprint_claim(claim_text);
        if from_bot.eq_ignore_ascii_case(to_bot) {
            return LoopBreakVerdict::TripBreaker(NonRegressionDriftFinding {
                code: "CROSS_SESSION_SELF_HANDOFF".to_string(),
                subject: from_bot.to_string(),
                sessions_involved: vec![session_id.to_string()],
                relay_count: 1,
                summary: format!("Bot '{from_bot}' attempted a self-handoff loop."),
                remediation: "Break self-delegation and escalate or verify ground truth directly."
                    .to_string(),
            });
        }
        if self.has_directed_path(to_bot, from_bot) {
            let mut sessions: BTreeSet<String> = self
                .handoff_edges
                .iter()
                .map(|e| e.session_id.clone())
                .collect();
            sessions.insert(session_id.to_string());
            return LoopBreakVerdict::TripBreaker(NonRegressionDriftFinding {
                code: "CROSS_SESSION_HANDOFF_RING".to_string(),
                subject: format!("{from_bot} -> {to_bot}"),
                sessions_involved: sessions.into_iter().collect(),
                relay_count: self.handoff_edges.len() + 1,
                summary: format!(
                    "Persistent handoff '{from_bot}' -> '{to_bot}' closes a cross-session cyclic ring (surviving 120s/RAM restarts)."
                ),
                remediation: "Halt handoff ring, reconcile workspace ground truth, and require explicit human or Arbiter resolution.".to_string(),
            });
        }
        self.handoff_edges.push(CrossSessionEdge {
            from_bot: from_bot.to_string(),
            to_bot: to_bot.to_string(),
            session_id: session_id.to_string(),
            claim_fingerprint: fp,
            timestamp_ms,
        });
        if self.handoff_edges.len() > 256 {
            let overflow = self.handoff_edges.len() - 256;
            self.handoff_edges.drain(0..overflow);
        }
        LoopBreakVerdict::Allow
    }

    fn has_directed_path(&self, start: &str, target: &str) -> bool {
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        queue.push_back(start.to_ascii_lowercase());
        let goal = target.to_ascii_lowercase();
        while let Some(cur) = queue.pop_front() {
            if cur == goal {
                return true;
            }
            if !visited.insert(cur.clone()) {
                continue;
            }
            for e in &self.handoff_edges {
                if e.from_bot.eq_ignore_ascii_case(&cur) {
                    queue.push_back(e.to_bot.to_ascii_lowercase());
                }
            }
        }
        false
    }

    /// Records a file/config/claim state hash across independent sessions and trips if an
    /// `A -> B -> A` cross-session flip-flop occurs (`SLD-003`) even when every turn succeeds!
    pub fn record_artifact_state(
        &mut self,
        artifact_key: &str,
        session_id: &str,
        bot_id: &str,
        state_hash: &str,
        timestamp_ms: u64,
    ) -> LoopBreakVerdict {
        let hist = self
            .artifact_history
            .entry(artifact_key.to_string())
            .or_default();
        let last_hash = hist.last().map(|h| h.state_hash.as_str());
        let revisited_earlier = last_hash != Some(state_hash)
            && hist.iter().any(|h| h.state_hash == state_hash);

        hist.push(ArtifactStateFlip {
            session_id: session_id.to_string(),
            bot_id: bot_id.to_string(),
            state_hash: state_hash.to_string(),
            timestamp_ms,
        });
        if hist.len() > 32 {
            hist.remove(0);
        }

        if revisited_earlier {
            let distinct_sessions: BTreeSet<String> =
                hist.iter().map(|h| h.session_id.clone()).collect();
            if distinct_sessions.len() >= 2 {
                return LoopBreakVerdict::TripBreaker(NonRegressionDriftFinding {
                    code: "CROSS_SESSION_STATE_FLIP_FLOP".to_string(),
                    subject: artifact_key.to_string(),
                    sessions_involved: distinct_sessions.into_iter().collect(),
                    relay_count: hist.len(),
                    summary: format!(
                        "Artifact/spec '{artifact_key}' oscillated back to prior state hash '{}' across independent sessions without failing unit tests.",
                        &state_hash[..state_hash.len().min(12)]
                    ),
                    remediation: "Freeze further automated edits on this artifact, inspect conflicting handoffs/specs, and lock canonical ground truth.".to_string(),
                });
            }
        }
        LoopBreakVerdict::Allow
    }

    /// Detects unverified claim-echo amplification when the exact same unverified claim is
    /// relayed across >= `max_sessions` independent sessions without new empirical evidence (`SLD-004`).
    pub fn record_unverified_claim_relay(
        &mut self,
        claim_text: &str,
        session_id: &str,
        has_new_empirical_evidence: bool,
        max_sessions: usize,
    ) -> LoopBreakVerdict {
        let fp = Self::fingerprint_claim(claim_text);
        if has_new_empirical_evidence {
            self.unverified_claim_echoes.remove(&fp);
            return LoopBreakVerdict::Allow;
        }
        let sessions = self.unverified_claim_echoes.entry(fp.clone()).or_default();
        if !sessions.iter().any(|s| s == session_id) {
            sessions.push(session_id.to_string());
        }
        let cap = max_sessions.max(2);
        if sessions.len() >= cap {
            return LoopBreakVerdict::TripBreaker(NonRegressionDriftFinding {
                code: "UNVERIFIED_CLAIM_ECHO_AMPLIFICATION".to_string(),
                subject: fp,
                sessions_involved: sessions.clone(),
                relay_count: sessions.len(),
                summary: format!(
                    "Unverified claim echoed across {} distinct sessions without empirical ground-truth verification.",
                    sessions.len()
                ),
                remediation: "Quarantine echoed claim and trigger mandatory Arm-D ground-truth verification before any further relay.".to_string(),
            });
        }
        LoopBreakVerdict::Allow
    }

    /// Detects success-blind recurring routine drift loops where a routine reports `succeeded=true`
    /// repeatedly while oscillating or emitting identical unverified outputs (`SLD-002`).
    pub fn record_routine_success(
        &mut self,
        routine_id: &str,
        output_digest: &str,
        max_repetitions: usize,
    ) -> LoopBreakVerdict {
        let hist = self
            .routine_success_digests
            .entry(routine_id.to_string())
            .or_default();
        hist.push(output_digest.to_string());
        if hist.len() > 16 {
            hist.remove(0);
        }
        let cap = max_repetitions.max(2);
        // Detect either N identical repeated digests OR A->B->A->B oscillation across successful runs.
        let tail_identical = hist.len() >= cap
            && hist
                .iter()
                .rev()
                .take(cap)
                .all(|d| d == output_digest);
        let oscillating = hist.len() >= 4
            && hist[hist.len() - 1] == hist[hist.len() - 3]
            && hist[hist.len() - 2] == hist[hist.len() - 4]
            && hist[hist.len() - 1] != hist[hist.len() - 2];

        if tail_identical || oscillating {
            return LoopBreakVerdict::TripBreaker(NonRegressionDriftFinding {
                code: "SUCCESS_BLIND_ROUTINE_DRIFT_LOOP".to_string(),
                subject: routine_id.to_string(),
                sessions_involved: vec![routine_id.to_string()],
                relay_count: hist.len(),
                summary: format!(
                    "Routine '{routine_id}' triggered non-error epistemic loop (identical_repeat={tail_identical}, oscillating={oscillating}) despite reporting succeeded=true."
                ),
                remediation: "Pause routine circuit breaker and audit routine prompt/state delta for stagnation or flip-flop.".to_string(),
            });
        }
        LoopBreakVerdict::Allow
    }
}
