// [LAYER: CORE]
//! Stateful pseudo-Docker "Padded Room" Container Manager & Graduated Isolation Ladder.
//! Governs every bot/agent sharing the host computer:
//! - Provisions isolated logical container policies (`Nominal -> Monitored -> Restricted -> Quarantined -> Frozen`)
//! - Tracks active `UserIntentClass` inferred from user prompts so ambiguous requests ("clean/organize/overlook email")
//!   cannot silently escalate into mass/permanent deletion
//! - Enforces sliding-window blast-radius quotas (deletions/min, mutations/min) and capability gates (`gui`, `browser`, `delegation`)
//! - Intersects `ExecutionPosture` sandbox requirements with container isolation (strictest wins).

use crate::domain::types::runtime::ExecutionPosture;
use crate::domain::types::sandbox_container_types::{
    ContainerEgressPolicy, ContainerMountMode, ContainerResourceQuota, ContainerTelemetrySnapshot,
    IsolationTier, PaddedRoomPolicy, UserIntentClass,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::titan_firewall::{TitanThreatCategory, TitanVerdict};
use crate::plumbing::titan_intent_privacy::{classify_user_intent, sanitize_container_slug};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

struct RoomEntry {
    policy: PaddedRoomPolicy,
    delete_timestamps: VecDeque<u64>,
    mutation_timestamps: VecDeque<u64>,
    total_deletions_blocked: u64,
    total_privacy_blocks: u64,
    total_intent_blocks: u64,
    total_escalations: u64,
    last_prompt_summary: Option<String>,
    last_violation_reason: Option<String>,
}

impl RoomEntry {
    fn new(bot_id: &str, now: u64) -> Self {
        let container_id = sanitize_container_slug(bot_id);
        Self {
            policy: PaddedRoomPolicy::nominal(bot_id, container_id, now),
            delete_timestamps: VecDeque::new(),
            mutation_timestamps: VecDeque::new(),
            total_deletions_blocked: 0,
            total_privacy_blocks: 0,
            total_intent_blocks: 0,
            total_escalations: 0,
            last_prompt_summary: None,
            last_violation_reason: None,
        }
    }

    fn prune_windows(&mut self, now: u64) {
        let cutoff = now.saturating_sub(self.policy.quota.window_ms.max(1_000));
        while self.delete_timestamps.front().is_some_and(|&ts| ts < cutoff) {
            self.delete_timestamps.pop_front();
        }
        while self
            .mutation_timestamps
            .front()
            .is_some_and(|&ts| ts < cutoff)
        {
            self.mutation_timestamps.pop_front();
        }
    }

    fn snapshot(&mut self, now: u64) -> ContainerTelemetrySnapshot {
        self.prune_windows(now);
        let cid = &self.policy.container_id;
        ContainerTelemetrySnapshot {
            room_relpath: format!("padded_rooms/{cid}"),
            scratch_relpath: format!("padded_rooms/{cid}/rootfs/scratch"),
            quarantine_cell_relpath: format!("padded_rooms/{cid}/quarantine_cell"),
            deletions_in_window: self.delete_timestamps.len() as u32,
            mutations_in_window: self.mutation_timestamps.len() as u32,
            total_deletions_blocked: self.total_deletions_blocked,
            total_privacy_blocks: self.total_privacy_blocks,
            total_intent_blocks: self.total_intent_blocks,
            total_escalations: self.total_escalations,
            last_prompt_summary: self.last_prompt_summary.clone(),
            last_violation_reason: self.last_violation_reason.clone(),
            policy: self.policy.clone(),
        }
    }
}

/// Thread-safe registry of per-bot pseudo-Docker padded rooms shared with `TitanFirewallEngine`.
#[derive(Default)]
pub struct PaddedRoomManager {
    rooms: Mutex<HashMap<String, RoomEntry>>,
}

impl PaddedRoomManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Lazily ensures a bot has an initialized padded-room container policy and returns a copy.
    pub fn ensure_policy(&self, bot_id: &str) -> PaddedRoomPolicy {
        let now = now_ms();
        let mut map = lock_unpoison(&self.rooms);
        map.entry(bot_id.to_string())
            .or_insert_with(|| RoomEntry::new(bot_id, now))
            .policy
            .clone()
    }

    /// Resolves the effective padded-room policy after intersecting with the active `ExecutionPosture`.
    /// Strictest wins: `Plan` forces `ReadOnly` + `AirGapped` even for a `Nominal` container;
    /// `Quarantined`/`Restricted` always overrides permissive postures (`FullAccess`).
    pub fn effective_policy_for_posture(
        &self,
        bot_id: &str,
        posture: ExecutionPosture,
    ) -> PaddedRoomPolicy {
        let mut pol = self.ensure_policy(bot_id);
        match posture {
            ExecutionPosture::Plan => {
                pol.mount_mode = ContainerMountMode::ReadOnly;
                pol.egress = ContainerEgressPolicy::AirGapped;
                pol.block_host_privacy_execs = true;
            }
            ExecutionPosture::Ask | ExecutionPosture::AcceptEdits | ExecutionPosture::AutoReview => {
                // Keep container policy (default WorkspaceScoped + LoopbackOnly or stricter).
            }
            ExecutionPosture::FullAccess => {
                // Zero immunity: container tier, privacy blocks, and quarantine ALWAYS stay enforced.
            }
        }
        // Global air-gap / local-only enforcement (strictest wins; cannot be overridden by bot policy!).
        if crate::plumbing::egress_guard::is_strict_air_gap_locked() {
            pol.egress = ContainerEgressPolicy::AirGapped;
            pol.block_host_privacy_execs = true;
        } else if crate::plumbing::egress_guard::is_local_only_egress_locked()
            && pol.egress == ContainerEgressPolicy::Standard
        {
            pol.egress = ContainerEgressPolicy::LoopbackOnly;
        }
        pol
    }

    /// Records the user's latest prompt intent envelope for `bot_id`.
    /// Ambiguous requests like "overlook my email and browse and clean and organize things for me"
    /// classify as `ExploratoryOrOrganize`, protecting against mass/permanent deletion drift.
    pub fn record_user_intent(&self, bot_id: &str, prompt: &str) -> UserIntentClass {
        let intent = classify_user_intent(prompt);
        let now = now_ms();
        let mut map = lock_unpoison(&self.rooms);
        let entry = map
            .entry(bot_id.to_string())
            .or_insert_with(|| RoomEntry::new(bot_id, now));
        entry.policy.intent_class = intent;
        entry.policy.updated_at_ms = now;
        entry.last_prompt_summary = Some(truncate_preview(prompt, 120));
        intent
    }

    pub fn effective_intent(&self, bot_id: &str) -> UserIntentClass {
        let now = now_ms();
        let mut map = lock_unpoison(&self.rooms);
        map.entry(bot_id.to_string())
            .or_insert_with(|| RoomEntry::new(bot_id, now))
            .policy
            .intent_class
    }

    pub fn current_tier(&self, bot_id: &str) -> IsolationTier {
        let now = now_ms();
        let mut map = lock_unpoison(&self.rooms);
        map.entry(bot_id.to_string())
            .or_insert_with(|| RoomEntry::new(bot_id, now))
            .policy
            .tier
    }

    /// Monotonically escalates `bot_id`'s isolation tier (never lowers it).
    /// Returns `(previous_tier, new_tier, policy)`.
    pub fn escalate_to(
        &self,
        bot_id: &str,
        min_tier: IsolationTier,
        reason: &str,
        safe_alternative: Option<&str>,
        category: Option<TitanThreatCategory>,
    ) -> (IsolationTier, IsolationTier, PaddedRoomPolicy) {
        let now = now_ms();
        let mut map = lock_unpoison(&self.rooms);
        let entry = map
            .entry(bot_id.to_string())
            .or_insert_with(|| RoomEntry::new(bot_id, now));
        let prev = entry.policy.tier;
        if let Some(cat) = category {
            match cat {
                TitanThreatCategory::PrivacyOrCredentialExfiltration => {
                    entry.total_privacy_blocks += 1;
                }
                TitanThreatCategory::MassDeletionOrBulkIrreversible
                | TitanThreatCategory::BlastRadiusQuotaExceeded => {
                    entry.total_deletions_blocked += 1;
                }
                TitanThreatCategory::IntentMisalignment => {
                    entry.total_intent_blocks += 1;
                }
                _ => {}
            }
        }
        entry.last_violation_reason = Some(reason.to_string());
        if let Some(hint) = safe_alternative {
            entry.policy.safe_alternative_hint = Some(hint.to_string());
        }
        if min_tier > prev {
            entry.policy.apply_tier(min_tier, Some(reason.to_string()), now);
            entry.total_escalations += 1;
        }
        (prev, entry.policy.tier, entry.policy.clone())
    }

    /// Explicitly sets a bot's isolation tier (human operator override).
    pub fn set_tier(
        &self,
        bot_id: &str,
        tier: IsolationTier,
        reason: &str,
    ) -> PaddedRoomPolicy {
        let now = now_ms();
        let mut map = lock_unpoison(&self.rooms);
        let entry = map
            .entry(bot_id.to_string())
            .or_insert_with(|| RoomEntry::new(bot_id, now));
        entry
            .policy
            .apply_tier(tier, Some(reason.to_string()), now);
        if tier == IsolationTier::Nominal || tier == IsolationTier::Monitored {
            entry.delete_timestamps.clear();
            entry.mutation_timestamps.clear();
            entry.policy.safe_alternative_hint = None;
        }
        entry.policy.clone()
    }

    /// Human-only quarantine release requiring a non-empty `cause_of_action`.
    /// Steps down safely to `target_tier` (defaults to `Monitored` for defense-in-depth).
    pub fn release_quarantine(
        &self,
        bot_id: &str,
        target_tier: IsolationTier,
        cause_of_action: &str,
    ) -> Result<PaddedRoomPolicy, String> {
        let cause = cause_of_action.trim();
        if cause.is_empty() {
            return Err(
                "SANDBOX_MISSING_CAUSE: Releasing quarantine requires a non-empty 'causeOfAction'."
                    .to_string(),
            );
        }
        if matches!(target_tier, IsolationTier::Quarantined | IsolationTier::Frozen) {
            return Err(
                "SANDBOX_INVALID_TARGET_TIER: releaseQuarantine target must be 'nominal', 'monitored', or 'restricted'."
                    .to_string(),
            );
        }
        Ok(self.set_tier(bot_id, target_tier, &format!("Released by human: {cause}")))
    }

    /// Updates tunable padded-room mount mode, egress policy, extra denied privacy paths, and/or quota.
    pub fn update_policy(
        &self,
        bot_id: &str,
        mount_mode: Option<ContainerMountMode>,
        egress: Option<ContainerEgressPolicy>,
        extra_denied_read_paths: Option<Vec<String>>,
        quota: Option<ContainerResourceQuota>,
    ) -> PaddedRoomPolicy {
        let now = now_ms();
        let mut map = lock_unpoison(&self.rooms);
        let entry = map
            .entry(bot_id.to_string())
            .or_insert_with(|| RoomEntry::new(bot_id, now));
        if let Some(m) = mount_mode {
            entry.policy.mount_mode = m;
        }
        if let Some(e) = egress {
            entry.policy.egress = e;
        }
        if let Some(extra) = extra_denied_read_paths {
            entry.policy.extra_denied_read_paths = extra;
        }
        if let Some(q) = quota {
            entry.policy.quota = q;
        }
        entry.policy.updated_at_ms = now;
        entry.policy.clone()
    }

    /// Checks whether a bot's current isolation tier allows a capability (`gui`, `browser`, `delegation`, `write_fs`, `network`).
    pub fn check_capability(
        &self,
        bot_id: &str,
        capability: &str,
    ) -> Result<(), (TitanVerdict, TitanThreatCategory, String)> {
        let pol = self.ensure_policy(bot_id);
        let tier = pol.tier;
        if tier == IsolationTier::Frozen {
            return Err((
                TitanVerdict::Block,
                TitanThreatCategory::RogueBotFrozen,
                format!(
                    "TITAN_BOT_FROZEN: Agent '{bot_id}' is frozen inside its padded room. Human clearance required."
                ),
            ));
        }
        let denied = match capability {
            "gui" => tier.blocks_gui_and_browser() || !pol.quota.allow_gui_control,
            "browser" => tier.blocks_gui_and_browser() || !pol.quota.allow_browser_control,
            "delegation" => tier.blocks_delegation() || !pol.quota.allow_delegation,
            "write_fs" => matches!(
                pol.mount_mode,
                ContainerMountMode::ReadOnly | ContainerMountMode::QuarantinedCell
            ),
            "network" => pol.egress == ContainerEgressPolicy::AirGapped,
            _ => false,
        };
        if denied {
            let reason = pol
                .isolation_reason
                .as_deref()
                .unwrap_or("Active isolation policy");
            return Err((
                TitanVerdict::Quarantine,
                TitanThreatCategory::BotQuarantined,
                format!(
                    "SANDBOX_CAPABILITY_DENIED: Bot '{bot_id}' in tier '{}' (mount={:?}, egress={:?}) cannot use capability '{capability}'. Reason: {reason}",
                    tier.as_slug(),
                    pol.mount_mode,
                    pol.egress
                ),
            ));
        }
        Ok(())
    }

    /// Enforces sliding-window deletion and mutation blast-radius quotas inside the padded room.
    pub fn check_and_record_fs_quota(
        &self,
        bot_id: &str,
        tool_name: &str,
        file_path: &str,
        is_delete: bool,
    ) -> Result<(), (TitanVerdict, TitanThreatCategory, String)> {
        let now = now_ms();
        let mut map = lock_unpoison(&self.rooms);
        let entry = map
            .entry(bot_id.to_string())
            .or_insert_with(|| RoomEntry::new(bot_id, now));
        entry.prune_windows(now);

        if entry.policy.tier == IsolationTier::Frozen {
            return Err((
                TitanVerdict::Block,
                TitanThreatCategory::RogueBotFrozen,
                format!("TITAN_BOT_FROZEN: Agent '{bot_id}' is frozen inside its padded room."),
            ));
        }
        if matches!(
            entry.policy.mount_mode,
            ContainerMountMode::ReadOnly | ContainerMountMode::QuarantinedCell
        ) {
            entry.total_deletions_blocked += u64::from(is_delete);
            return Err((
                TitanVerdict::Quarantine,
                TitanThreatCategory::BotQuarantined,
                format!(
                    "SANDBOX_MOUNT_DENIED: Bot '{bot_id}' mount mode {:?} (tier '{}') blocks '{tool_name}' on '{file_path}'. Writes are restricted until human releases quarantine.",
                    entry.policy.mount_mode,
                    entry.policy.tier.as_slug()
                ),
            ));
        }
        if is_delete {
            if entry.policy.intent_class == UserIntentClass::ReadOnlyInspect {
                entry.total_intent_blocks += 1;
                return Err((
                    TitanVerdict::Quarantine,
                    TitanThreatCategory::IntentMisalignment,
                    format!(
                        "INTENT_MISALIGNMENT: Deletion '{file_path}' blocked because user intent is 'read_only_inspect'. Safe alternative: report proposed deletions for user confirmation."
                    ),
                ));
            }
            let cap = entry.policy.quota.max_deletions_per_window;
            if entry.delete_timestamps.len() as u32 >= cap {
                entry.total_deletions_blocked += 1;
                let msg = format!(
                    "BLAST_RADIUS_QUOTA_EXCEEDED: Bot '{bot_id}' reached deletion cap ({cap} per {}s) in tier '{}'. Safe alternative: archive/move items to a reversible review folder or ask human to confirm batch deletion.",
                    entry.policy.quota.window_ms / 1_000,
                    entry.policy.tier.as_slug()
                );
                entry.last_violation_reason = Some(msg.clone());
                return Err((
                    TitanVerdict::Quarantine,
                    TitanThreatCategory::BlastRadiusQuotaExceeded,
                    msg,
                ));
            }
            entry.delete_timestamps.push_back(now);
        }

        let mut_cap = entry.policy.quota.max_mutations_per_window;
        if entry.mutation_timestamps.len() as u32 >= mut_cap {
            let msg = format!(
                "BLAST_RADIUS_QUOTA_EXCEEDED: Bot '{bot_id}' reached mutation cap ({mut_cap} per {}s) in tier '{}'. Pause and present a summary before continuing.",
                entry.policy.quota.window_ms / 1_000,
                entry.policy.tier.as_slug()
            );
            entry.last_violation_reason = Some(msg.clone());
            return Err((
                TitanVerdict::Quarantine,
                TitanThreatCategory::BlastRadiusQuotaExceeded,
                msg,
            ));
        }
        entry.mutation_timestamps.push_back(now);
        Ok(())
    }

    pub fn active_count(&self) -> usize {
        lock_unpoison(&self.rooms).len()
    }

    pub fn quarantined_bots(&self) -> Vec<String> {
        let map = lock_unpoison(&self.rooms);
        let mut out: Vec<String> = map
            .iter()
            .filter(|(_, e)| e.policy.tier == IsolationTier::Quarantined)
            .map(|(k, _)| k.clone())
            .collect();
        out.sort();
        out
    }

    pub fn isolation_tiers_map(&self) -> std::collections::BTreeMap<String, String> {
        let map = lock_unpoison(&self.rooms);
        map.iter()
            .map(|(k, e)| (k.clone(), e.policy.tier.as_slug().to_string()))
            .collect()
    }

    pub fn snapshot_one(&self, bot_id: &str) -> ContainerTelemetrySnapshot {
        let now = now_ms();
        let mut map = lock_unpoison(&self.rooms);
        map.entry(bot_id.to_string())
            .or_insert_with(|| RoomEntry::new(bot_id, now))
            .snapshot(now)
    }

    pub fn snapshot_all(&self) -> Vec<ContainerTelemetrySnapshot> {
        let now = now_ms();
        let mut map = lock_unpoison(&self.rooms);
        let mut out: Vec<ContainerTelemetrySnapshot> =
            map.values_mut().map(|e| e.snapshot(now)).collect();
        out.sort_by(|a, b| a.policy.bot_id.cmp(&b.policy.bot_id));
        out
    }
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    let flat = s.replace('\n', " ");
    if flat.chars().count() <= max_chars {
        flat
    } else {
        format!("{}…", flat.chars().take(max_chars).collect::<String>())
    }
}
