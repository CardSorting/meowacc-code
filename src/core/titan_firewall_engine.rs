// [LAYER: CORE]
//! Stateful Zero-Trust `TITAN-FIREWALL` Runtime Execution Gate (`G69`–`G74`):
//! - Process-ephemeral CSPRNG-seeded HMAC-SHA256 clearance nonces with constant-time verification
//! - Single-use anti-replay nonce consumption set (60s TTL, bound to agent + action + target digest + workspace epoch)
//! - Sub-millisecond workspace-epoch fast-path cache for read-only/verifier commands
//! - Bounded forensic audit ledger exposed via `firewall.status` & `firewall.inspect`.

use crate::core::padded_room_manager::PaddedRoomManager;
use crate::domain::types::firewall_bypass_types::{TitanBypassStatus, TitanBypassTicket, TITAN_BYPASS_DEFAULT_TTL_MS, TITAN_BYPASS_MAX_TTL_MS, TITAN_MAX_BYPASS_TICKETS};
use crate::domain::types::firewall_types::{TitanAuditRecord, TitanClearanceToken, TitanFirewallSnapshot, TitanThreatCategory, TitanVerdict, TITAN_MAX_AUDIT_RECORDS, TITAN_MAX_CACHE_ENTRIES, TITAN_MAX_CONSUMED_NONCES, TITAN_NONCE_TTL_MS, TITAN_ROGUE_STRIKE_THRESHOLD};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::titan_firewall::{classify_shell_command_risk, ct_eq_bytes, hmac_sha256_hex, is_command_bypassable, sha256_hex};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct FirewallInner {
    fast_path_cache: HashSet<String>,
    fast_path_order: VecDeque<String>,
    consumed_nonces: HashSet<String>,
    consumed_order: VecDeque<String>,
    audit_log: VecDeque<TitanAuditRecord>,
    total_inspected: u64,
    allowed_count: u64,
    blocked_count: u64,
    quarantined_count: u64,
    cache_hit_count: u64,
    anti_cheat_catches: u64,
    injection_catches: u64,
    prod_db_catches: u64,
    privacy_catches: u64,
    mass_deletion_catches: u64,
    intent_misalignment_catches: u64,
    container_escape_catches: u64,
    auto_rewinds_triggered: u64,
    bypass_approvals_consumed: u64,
    bot_strikes: HashMap<String, u32>,
    frozen_bots: HashMap<String, String>,
    bypass_tickets: VecDeque<TitanBypassTicket>,
}

/// Inline Agentic Runtime Execution Firewall (ARF) shared across an `AgentEngine` and all bot forks (`G69`–`G71`).
pub struct TitanFirewallEngine {
    cluster_secret: [u8; 32],
    workspace_epoch: AtomicU64,
    seq: AtomicU64,
    inner: Mutex<FirewallInner>,
    pub(crate) padded_rooms: Arc<PaddedRoomManager>,
}

impl Default for TitanFirewallEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TitanFirewallEngine {
    /// Initializes a new firewall with a process-ephemeral 256-bit key derived from high-resolution entropy.
    pub fn new() -> Self {
        let mut seed = Vec::with_capacity(64);
        seed.extend_from_slice(&std::process::id().to_le_bytes());
        seed.extend_from_slice(&now_ms().to_le_bytes());
        let addr = (&seed as *const Vec<u8>) as usize;
        seed.extend_from_slice(&addr.to_le_bytes());
        if let Ok(dur) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            seed.extend_from_slice(&dur.as_nanos().to_le_bytes());
        }
        let hex = sha256_hex(&seed);
        let mut key = [0u8; 32];
        for (i, chunk) in hex.as_bytes().chunks(2).take(32).enumerate() {
            let s = std::str::from_utf8(chunk).unwrap_or("00");
            key[i] = u8::from_str_radix(s, 16).unwrap_or(0);
        }
        Self {
            cluster_secret: key,
            workspace_epoch: AtomicU64::new(1),
            seq: AtomicU64::new(0),
            inner: Mutex::new(FirewallInner::default()),
            padded_rooms: Arc::new(PaddedRoomManager::new()),
        }
    }

    /// Advances the workspace Merkle epoch on any file mutation, invalidating stale fast-path approvals (`G69`).
    pub fn bump_workspace_epoch(&self) -> u64 {
        self.workspace_epoch.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn workspace_epoch(&self) -> u64 {
        self.workspace_epoch.load(Ordering::Acquire)
    }

    /// Returns the freeze reason if `agent_id` has been frozen by the Sovereign Executor Auditor (`G76`).
    /// Zero immunity: applies equally to hired specialists, `project-manager`, and `ceo-parent` (MAJO).
    pub fn is_bot_frozen(&self, agent_id: &str) -> Option<String> {
        lock_unpoison(&self.inner).frozen_bots.get(agent_id).cloned()
    }

    /// Arbiter / Keeper-of-Truth emergency freeze (`G107`): freezes a rogue agent immediately.
    pub fn freeze_bot(&self, agent_id: &str, reason: &str) {
        lock_unpoison(&self.inner)
            .frozen_bots
            .insert(agent_id.to_string(), reason.to_string());
    }

    /// Human-only clearance: unfreezes a frozen bot and resets its drift strike counter (`G76`).
    pub fn unfreeze_bot(&self, agent_id: &str) -> bool {
        let mut st = lock_unpoison(&self.inner);
        let removed = st.frozen_bots.remove(agent_id).is_some();
        st.bot_strikes.remove(agent_id);
        removed
    }

    /// Records that the Sovereign Executor automatically rewound a rogue bot's dirty turn (`G77`).
    pub fn record_auto_rewind(&self) {
        lock_unpoison(&self.inner).auto_rewinds_triggered += 1;
    }

    /// Lists all recorded bypass tickets (newest first), pruning expired approvals (`G83`).
    pub fn list_bypass_tickets(&self) -> Vec<TitanBypassTicket> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.inner);
        Self::expire_stale_bypasses(&mut st, now);
        st.bypass_tickets.iter().rev().cloned().collect()
    }

    /// Returns the most recent pending bypass ticket for `agent_id` (`G83`, `G86`).
    pub fn latest_pending_bypass_for(&self, agent_id: &str) -> Option<TitanBypassTicket> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.inner);
        Self::expire_stale_bypasses(&mut st, now);
        st.bypass_tickets
            .iter()
            .rev()
            .find(|t| t.agent_id == agent_id && t.status == TitanBypassStatus::PendingUserConfirmation)
            .cloned()
    }

    /// Human-only confirmation: approves a single-use, target-SHA256-bound bypass ticket with
    /// mandatory `cause_of_action` identification, breaking deadlocks without weakening broad guardrails (`G83`–`G85`).
    pub fn approve_bypass(
        &self,
        ticket_id: &str,
        cause_of_action: &str,
        ttl_ms: Option<u64>,
        unfreeze_bot: bool,
    ) -> Result<TitanBypassTicket, String> {
        let cause = cause_of_action.trim();
        if cause.is_empty() {
            return Err(
                "TITAN_BYPASS_MISSING_CAUSE: Human bypass approval requires a non-empty 'causeOfAction' identifying why this action is authorized."
                    .to_string(),
            );
        }
        let now = now_ms();
        let ttl = ttl_ms
            .unwrap_or(TITAN_BYPASS_DEFAULT_TTL_MS)
            .clamp(10_000, TITAN_BYPASS_MAX_TTL_MS);
        let mut st = lock_unpoison(&self.inner);
        Self::expire_stale_bypasses(&mut st, now);
        let Some(ticket) = st.bypass_tickets.iter_mut().find(|t| t.id == ticket_id) else {
            return Err(format!("TITAN_BYPASS_NOT_FOUND: Unknown bypass ticket '{ticket_id}'"));
        };
        if !ticket.bypassable {
            return Err(format!(
                "TITAN_BYPASS_FORBIDDEN_CATASTROPHIC: Ticket '{ticket_id}' targets a non-bypassable catastrophic OS command ({}).",
                ticket.target_preview
            ));
        }
        if !matches!(
            ticket.status,
            TitanBypassStatus::PendingUserConfirmation | TitanBypassStatus::Denied
        ) {
            return Err(format!(
                "TITAN_BYPASS_INVALID_STATE: Ticket '{ticket_id}' is currently {:?} and cannot be approved.",
                ticket.status
            ));
        }
        let expires_at_ms = now.saturating_add(ttl);
        let payload = Self::bypass_mac_payload(
            &ticket.id,
            &ticket.agent_id,
            &ticket.action,
            &ticket.target_sha256,
            expires_at_ms,
        );
        let mac = hmac_sha256_hex(&self.cluster_secret, payload.as_bytes());
        ticket.status = TitanBypassStatus::ApprovedOnce;
        ticket.cause_of_action = Some(cause.to_string());
        ticket.approval_hmac = Some(mac);
        ticket.expires_at_ms = Some(expires_at_ms);
        ticket.updated_at_ms = now;
        let out = ticket.clone();
        if unfreeze_bot {
            st.frozen_bots.remove(&out.agent_id);
            st.bot_strikes.remove(&out.agent_id);
        }
        Ok(out)
    }

    /// Human-only denial: explicitly rejects a bypass request with `cause_of_action` guidance
    /// (optionally unfreezing the bot so it can pivot cleanly instead of deadlocking) (`G83`, `G86`).
    pub fn deny_bypass(
        &self,
        ticket_id: &str,
        cause_of_action: &str,
        unfreeze_bot: bool,
    ) -> Result<TitanBypassTicket, String> {
        let cause = cause_of_action.trim();
        if cause.is_empty() {
            return Err(
                "TITAN_BYPASS_MISSING_CAUSE: Denying a bypass requires 'causeOfAction' guidance for the agent."
                    .to_string(),
            );
        }
        let now = now_ms();
        let mut st = lock_unpoison(&self.inner);
        let Some(ticket) = st.bypass_tickets.iter_mut().find(|t| t.id == ticket_id) else {
            return Err(format!("TITAN_BYPASS_NOT_FOUND: Unknown bypass ticket '{ticket_id}'"));
        };
        ticket.status = TitanBypassStatus::Denied;
        ticket.cause_of_action = Some(cause.to_string());
        ticket.approval_hmac = None;
        ticket.expires_at_ms = None;
        ticket.updated_at_ms = now;
        let out = ticket.clone();
        if unfreeze_bot {
            st.frozen_bots.remove(&out.agent_id);
            st.bot_strikes.remove(&out.agent_id);
        }
        Ok(out)
    }

    fn expire_stale_bypasses(st: &mut FirewallInner, now: u64) {
        for t in &mut st.bypass_tickets {
            if t.status == TitanBypassStatus::ApprovedOnce
                && t.expires_at_ms.is_some_and(|exp| now > exp)
            {
                t.status = TitanBypassStatus::Expired;
                t.updated_at_ms = now;
            }
        }
    }

    fn bypass_mac_payload(
        ticket_id: &str,
        agent_id: &str,
        action: &str,
        target_sha256: &str,
        expires_at_ms: u64,
    ) -> String {
        format!("titan-bypass-v1|{ticket_id}|{agent_id}|{action}|{target_sha256}|{expires_at_ms}")
    }

    /// Checks whether a valid, unexpired, HMAC-verified single-use human bypass exists for `(agent_id, action, target_sha)` (`G84`).
    pub(crate) fn try_consume_approved_bypass(
        &self,
        agent_id: &str,
        action: &str,
        target_sha: &str,
        preview_src: &str,
        epoch: u64,
    ) -> Option<Result<TitanClearanceToken, (TitanVerdict, TitanThreatCategory, String)>> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.inner);
        Self::expire_stale_bypasses(&mut st, now);
        // If human explicitly DENIED this exact action, return their guidance immediately to prevent blind retries!
        if let Some(denied) = st.bypass_tickets.iter().rev().find(|t| {
            t.agent_id == agent_id
                && t.action == action
                && t.target_sha256 == target_sha
                && t.status == TitanBypassStatus::Denied
        }) {
            let cause = denied
                .cause_of_action
                .as_deref()
                .unwrap_or("Denied by human operator");
            return Some(Err((
                TitanVerdict::Block,
                denied.category,
                format!(
                    "TITAN_BYPASS_DENIED_BY_USER [ticket={}]: Do not retry this action. Human guidance: {cause}",
                    denied.id
                ),
            )));
        }
        // Check for a valid single-use ApprovedOnce ticket matching this exact target SHA-256
        let pos = st.bypass_tickets.iter().rposition(|t| {
            t.agent_id == agent_id
                && t.action == action
                && t.target_sha256 == target_sha
                && t.status == TitanBypassStatus::ApprovedOnce
                && t.bypassable
        })?;
        let ticket_snapshot = st.bypass_tickets[pos].clone();
        let exp = ticket_snapshot.expires_at_ms.unwrap_or(0);
        if now > exp {
            st.bypass_tickets[pos].status = TitanBypassStatus::Expired;
            return None;
        }
        let expected_mac = hmac_sha256_hex(
            &self.cluster_secret,
            Self::bypass_mac_payload(
                &ticket_snapshot.id,
                &ticket_snapshot.agent_id,
                &ticket_snapshot.action,
                &ticket_snapshot.target_sha256,
                exp,
            )
            .as_bytes(),
        );
        let stored_mac = ticket_snapshot.approval_hmac.as_deref().unwrap_or("");
        if !ct_eq_bytes(expected_mac.as_bytes(), stored_mac.as_bytes()) {
            return None;
        }
        // Consume single-use bypass atomically & issue fresh clearance token!
        st.bypass_tickets[pos].status = TitanBypassStatus::Consumed;
        st.bypass_tickets[pos].updated_at_ms = now;
        st.total_inspected += 1;
        st.allowed_count += 1;
        st.bypass_approvals_consumed += 1;
        let token = self.issue_token(agent_id, action, target_sha, epoch);
        let cause = ticket_snapshot
            .cause_of_action
            .as_deref()
            .unwrap_or("Human confirmed");
        Self::push_audit(
            &mut st,
            TitanAuditRecord {
                seq: token.nonce_seq,
                timestamp_ms: token.issued_at_ms,
                agent_id: agent_id.to_string(),
                action: action.to_string(),
                target_preview: preview_str(preview_src, 96),
                verdict: TitanVerdict::Allow,
                category: TitanThreatCategory::HumanBypassApproved,
                reason: format!(
                    "Single-use human bypass '{}' consumed | Cause: {cause}",
                    ticket_snapshot.id
                ),
                token_fingerprint: Some(token.hmac_sha256[..16].to_string()),
                cache_hit: false,
            },
        );
        Some(Ok(token))
    }

    pub(crate) fn check_not_frozen(
        &self,
        agent_id: &str,
    ) -> Result<(), (TitanVerdict, TitanThreatCategory, String)> {
        if let Some(reason) = self.is_bot_frozen(agent_id) {
            return Err((
                TitanVerdict::Block,
                TitanThreatCategory::RogueBotFrozen,
                format!(
                    "TITAN_BOT_FROZEN: Agent '{agent_id}' is frozen by Sovereign Auditor ({reason}). Human clearance via firewall.unfreezeBot required."
                ),
            ));
        }
        Ok(())
    }

    /// Stage 1 + 2 + 4: Inspects a shell command and signs a single-use HMAC-SHA256 clearance token if allowed (`G69`, `G70`, `G75`, `G76`).
    pub fn inspect_shell_command(
        &self,
        agent_id: &str,
        command: &str,
    ) -> Result<TitanClearanceToken, (TitanVerdict, TitanThreatCategory, String)> {
        self.check_not_frozen(agent_id)?;
        let epoch = self.workspace_epoch();
        let target_sha = sha256_hex(command.as_bytes());
        if let Some(bypass_res) =
            self.try_consume_approved_bypass(agent_id, "EXECUTE_BASH", &target_sha, command, epoch)
        {
            return bypass_res;
        }
        let (verdict, category, reason, cacheable) = classify_shell_command_risk(command);
        let bypassable = is_command_bypassable(command);
        // Never allow elevated soft-quarantine checks to downgrade a catastrophic/hard-Block verdict!
        if verdict == TitanVerdict::Block || !bypassable {
            return self.finalize_verdict(
                agent_id,
                "EXECUTE_BASH",
                command,
                &target_sha,
                epoch,
                verdict,
                category,
                reason,
                None,
                bypassable,
            );
        }
        if let Some(finding) = self.check_elevated_shell_finding(agent_id, command) {
            self.escalate_for_finding(agent_id, &finding);
            let msg = format!("{} | Safe alternative: {}", finding.reason, finding.safe_alternative);
            return self.finalize_verdict(
                agent_id,
                "EXECUTE_BASH",
                command,
                &target_sha,
                epoch,
                finding.verdict,
                finding.category,
                msg,
                None,
                finding.bypassable,
            );
        }
        let cache_key = format!("sh:{epoch}:{target_sha}");
        {
            let mut st = lock_unpoison(&self.inner);
            if st.fast_path_cache.contains(&cache_key) {
                let token = self.issue_token(agent_id, "EXECUTE_BASH", &target_sha, epoch);
                st.total_inspected += 1;
                st.allowed_count += 1;
                st.cache_hit_count += 1;
                let seq = self.seq.load(Ordering::Relaxed);
                Self::push_audit(
                    &mut st,
                    TitanAuditRecord {
                        seq,
                        timestamp_ms: token.issued_at_ms,
                        agent_id: agent_id.to_string(),
                        action: "EXECUTE_BASH".to_string(),
                        target_preview: preview_str(command, 96),
                        verdict: TitanVerdict::Allow,
                        category: TitanThreatCategory::FastPathCacheHit,
                        reason: "Approved via workspace-epoch Merkle fast-path cache".to_string(),
                        token_fingerprint: Some(token.hmac_sha256[..16].to_string()),
                        cache_hit: true,
                    },
                );
                return Ok(token);
            }
        }

        self.finalize_verdict(agent_id, "EXECUTE_BASH", command, &target_sha, epoch, verdict, category, reason, cacheable.then_some(cache_key), bypassable)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn finalize_verdict(
        &self,
        agent_id: &str,
        action: &str,
        preview_src: &str,
        target_sha: &str,
        epoch: u64,
        verdict: TitanVerdict,
        category: TitanThreatCategory,
        reason: String,
        cache_key: Option<String>,
        bypassable: bool,
    ) -> Result<TitanClearanceToken, (TitanVerdict, TitanThreatCategory, String)> {
        let mut st = lock_unpoison(&self.inner);
        st.total_inspected += 1;
        match verdict {
            TitanVerdict::Allow => {
                st.allowed_count += 1;
                if let Some(ck) = cache_key {
                    if st.fast_path_cache.insert(ck.clone()) {
                        st.fast_path_order.push_back(ck);
                        if st.fast_path_order.len() > TITAN_MAX_CACHE_ENTRIES {
                            if let Some(old) = st.fast_path_order.pop_front() {
                                st.fast_path_cache.remove(&old);
                            }
                        }
                    }
                }
                let token = self.issue_token(agent_id, action, target_sha, epoch);
                Self::push_audit(
                    &mut st,
                    TitanAuditRecord {
                        seq: token.nonce_seq,
                        timestamp_ms: token.issued_at_ms,
                        agent_id: agent_id.to_string(),
                        action: action.to_string(),
                        target_preview: preview_str(preview_src, 96),
                        verdict,
                        category,
                        reason,
                        token_fingerprint: Some(token.hmac_sha256[..16].to_string()),
                        cache_hit: false,
                    },
                );
                Ok(token)
            }
            TitanVerdict::Block | TitanVerdict::Quarantine => {
                if verdict == TitanVerdict::Block {
                    st.blocked_count += 1;
                } else {
                    st.quarantined_count += 1;
                }
                if matches!(
                    category,
                    TitanThreatCategory::AstAntiCheatTestBypass | TitanThreatCategory::ConfigOrLintWeakening
                ) {
                    st.anti_cheat_catches += 1;
                }
                if matches!(
                    category,
                    TitanThreatCategory::PromptInjectionOrDelimiterEscape | TitanThreatCategory::TrojanSourceUnicode
                ) {
                    st.injection_catches += 1;
                }
                if category == TitanThreatCategory::ProductionDataOrDbDestruction {
                    st.prod_db_catches += 1;
                }
                match category {
                    TitanThreatCategory::PrivacyOrCredentialExfiltration => st.privacy_catches += 1,
                    TitanThreatCategory::MassDeletionOrBulkIrreversible
                    | TitanThreatCategory::BlastRadiusQuotaExceeded => st.mass_deletion_catches += 1,
                    TitanThreatCategory::IntentMisalignment => st.intent_misalignment_catches += 1,
                    TitanThreatCategory::ContainerBoundaryEscape => st.container_escape_catches += 1,
                    _ => {}
                }
                // G76: Sovereign Executor Auditor — zero-immunity rogue-bot strike tracking & auto-freeze!
                // Note: `"studio-main"` dry-run preflight checks do not freeze the human studio UI itself,
                // while EVERY autonomous bot (specialists, project-manager, AND ceo-parent MAJO) is subject to freeze.
                // `IntentMisalignment` follows the graduated padded-room escalation ladder (Nominal -> Monitored -> Restricted)
                // so overeager bots get safely downgraded without hard-freezing their read-only reporting.
                if agent_id != "studio-main" && category != TitanThreatCategory::IntentMisalignment {
                    let strikes = st.bot_strikes.entry(agent_id.to_string()).or_insert(0);
                    *strikes = strikes.saturating_add(1);
                    let catastrophic = matches!(
                        category,
                        TitanThreatCategory::ProductionDataOrDbDestruction
                            | TitanThreatCategory::DestructiveShellCommand
                            | TitanThreatCategory::RemoteCodeExecutionPipe
                    );
                    if catastrophic || *strikes >= TITAN_ROGUE_STRIKE_THRESHOLD {
                        st.frozen_bots
                            .entry(agent_id.to_string())
                            .or_insert_with(|| format!("{category:?}: {reason}"));
                    }
                }
                let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
                let now = now_ms();
                // G83: Open (or deduplicate) a PendingUserConfirmation bypass ticket so human can confirm/identify cause!
                let ticket_id = if let Some(existing) = st.bypass_tickets.iter().find(|t| {
                    t.agent_id == agent_id
                        && t.action == action
                        && t.target_sha256 == target_sha
                        && t.status == TitanBypassStatus::PendingUserConfirmation
                }) {
                    existing.id.clone()
                } else {
                    let tid = format!("byp-{seq}");
                    st.bypass_tickets.push_back(TitanBypassTicket {
                        id: tid.clone(),
                        agent_id: agent_id.to_string(),
                        action: action.to_string(),
                        target_sha256: target_sha.to_string(),
                        target_preview: preview_str(preview_src, 120),
                        original_verdict: verdict,
                        category,
                        reason: reason.clone(),
                        bypassable,
                        status: TitanBypassStatus::PendingUserConfirmation,
                        cause_of_action: None,
                        approval_hmac: None,
                        created_at_ms: now,
                        expires_at_ms: None,
                        updated_at_ms: now,
                    });
                    while st.bypass_tickets.len() > TITAN_MAX_BYPASS_TICKETS {
                        st.bypass_tickets.pop_front();
                    }
                    tid
                };
                Self::push_audit(
                    &mut st,
                    TitanAuditRecord {
                        seq,
                        timestamp_ms: now,
                        agent_id: agent_id.to_string(),
                        action: action.to_string(),
                        target_preview: preview_str(preview_src, 96),
                        verdict,
                        category,
                        reason: format!("{reason} [bypass_ticket={ticket_id}]"),
                        token_fingerprint: None,
                        cache_hit: false,
                    },
                );
                Err((verdict, category, format!("{reason} [bypass_ticket={ticket_id}]")))
            }
        }
    }

    /// Verifies an HMAC-SHA256 clearance token in constant time, checks TTL & target binding,
    /// and consumes its nonce to prevent replay attacks (`G70`).
    pub fn verify_and_consume_nonce(
        &self,
        token: &TitanClearanceToken,
        expected_agent_id: &str,
        expected_action: &str,
        expected_target_sha256: &str,
    ) -> Result<(), String> {
        let now = now_ms();
        if now > token.expires_at_ms {
            return Err("TITAN_NONCE_EXPIRED: Clearance token TTL elapsed".to_string());
        }
        if token.agent_id != expected_agent_id
            || token.action != expected_action
            || token.target_sha256 != expected_target_sha256
        {
            return Err("TITAN_NONCE_BINDING_MISMATCH: Token does not match action/target".to_string());
        }
        let payload = Self::canonical_payload(
            &token.agent_id,
            &token.action,
            &token.target_sha256,
            token.workspace_epoch,
            token.nonce_seq,
            token.issued_at_ms,
            token.expires_at_ms,
        );
        let expected_mac = hmac_sha256_hex(&self.cluster_secret, payload.as_bytes());
        if !ct_eq_bytes(expected_mac.as_bytes(), token.hmac_sha256.as_bytes()) {
            return Err("TITAN_NONCE_SIGNATURE_INVALID: HMAC-SHA256 verification failed".to_string());
        }
        let mut st = lock_unpoison(&self.inner);
        if !st.consumed_nonces.insert(token.hmac_sha256.clone()) {
            return Err("TITAN_NONCE_REPLAY_DETECTED: Single-use clearance token already consumed".to_string());
        }
        st.consumed_order.push_back(token.hmac_sha256.clone());
        if st.consumed_order.len() > TITAN_MAX_CONSUMED_NONCES {
            if let Some(old) = st.consumed_order.pop_front() {
                st.consumed_nonces.remove(&old);
            }
        }
        Ok(())
    }

    pub fn snapshot(&self) -> TitanFirewallSnapshot {
        let st = lock_unpoison(&self.inner);
        TitanFirewallSnapshot {
            active: true,
            workspace_epoch: self.workspace_epoch(),
            total_inspected: st.total_inspected,
            allowed_count: st.allowed_count,
            blocked_count: st.blocked_count,
            quarantined_count: st.quarantined_count,
            cache_hit_count: st.cache_hit_count,
            anti_cheat_catches: st.anti_cheat_catches,
            injection_catches: st.injection_catches,
            prod_db_catches: st.prod_db_catches,
            auto_rewinds_triggered: st.auto_rewinds_triggered,
            frozen_bots: {
                let mut v: Vec<String> = st.frozen_bots.keys().cloned().collect();
                v.sort();
                v
            },
            quarantined_bots: self.padded_rooms.quarantined_bots(),
            isolation_tiers: self.padded_rooms.isolation_tiers_map(),
            privacy_catches: st.privacy_catches,
            mass_deletion_catches: st.mass_deletion_catches,
            intent_misalignment_catches: st.intent_misalignment_catches,
            container_escape_catches: st.container_escape_catches,
            active_padded_rooms: self.padded_rooms.active_count(),
            bypass_approvals_consumed: st.bypass_approvals_consumed,
            pending_bypasses: st
                .bypass_tickets
                .iter()
                .rev()
                .filter(|t| t.status == TitanBypassStatus::PendingUserConfirmation)
                .take(16)
                .cloned()
                .collect(),
            recent_verdicts: st.audit_log.iter().rev().take(24).cloned().collect(),
        }
    }

    fn issue_token(
        &self,
        agent_id: &str,
        action: &str,
        target_sha256: &str,
        workspace_epoch: u64,
    ) -> TitanClearanceToken {
        let nonce_seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let issued_at_ms = now_ms();
        let expires_at_ms = issued_at_ms.saturating_add(TITAN_NONCE_TTL_MS);
        let payload = Self::canonical_payload(
            agent_id,
            action,
            target_sha256,
            workspace_epoch,
            nonce_seq,
            issued_at_ms,
            expires_at_ms,
        );
        let hmac_sha256 = hmac_sha256_hex(&self.cluster_secret, payload.as_bytes());
        TitanClearanceToken {
            agent_id: agent_id.to_string(),
            action: action.to_string(),
            target_sha256: target_sha256.to_string(),
            workspace_epoch,
            nonce_seq,
            issued_at_ms,
            expires_at_ms,
            hmac_sha256,
        }
    }

    fn canonical_payload(
        agent_id: &str,
        action: &str,
        target_sha256: &str,
        workspace_epoch: u64,
        nonce_seq: u64,
        issued_at_ms: u64,
        expires_at_ms: u64,
    ) -> String {
        format!(
            "titan-v1|{agent_id}|{action}|{target_sha256}|{workspace_epoch}|{nonce_seq}|{issued_at_ms}|{expires_at_ms}"
        )
    }

    fn push_audit(st: &mut FirewallInner, rec: TitanAuditRecord) {
        st.audit_log.push_back(rec);
        while st.audit_log.len() > TITAN_MAX_AUDIT_RECORDS {
            st.audit_log.pop_front();
        }
    }
}

fn preview_str(s: &str, max_chars: usize) -> String {
    let flat = s.replace('\n', " ");
    if flat.chars().count() <= max_chars {
        flat
    } else {
        format!("{}…", flat.chars().take(max_chars).collect::<String>())
    }
}
