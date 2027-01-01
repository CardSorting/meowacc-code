// [LAYER: CORE]
//! Elevated `TITAN-FIREWALL` v2 methods extending [`TitanFirewallEngine`] with:
//! - Pseudo-Docker padded-room policy governance & quarantine release pathways
//! - Extreme privacy exfiltration interdiction
//! - Mass-deletion & user-intent alignment enforcement across shell, FS, GUI, and browser tools
//! - Automatic graduated isolation escalation (`Nominal -> Monitored -> Restricted -> Quarantined -> Frozen`).

use crate::core::padded_room_manager::PaddedRoomManager;
use crate::core::titan_firewall_engine::TitanFirewallEngine;
use crate::domain::types::firewall_types::{TitanClearanceToken, TitanThreatCategory, TitanVerdict};
use crate::domain::types::sandbox_container_types::{IsolationTier, PaddedRoomPolicy};
use crate::plumbing::titan_firewall::{audit_polyglot_ast_anti_cheat, inspect_production_data_path, sha256_hex};
use crate::plumbing::titan_intent_privacy::{
    scan_container_escape, scan_interactive_action_risk, scan_mass_deletion_and_intent_shell,
    scan_privacy_exfiltration, ElevatedTitanFinding,
};
use std::sync::Arc;

impl TitanFirewallEngine {
    /// Accessor for the shared per-bot pseudo-Docker padded-room container manager.
    pub fn padded_rooms(&self) -> &Arc<PaddedRoomManager> {
        &self.padded_rooms
    }

    /// Returns the quarantine reason if `agent_id` is currently isolated in a `Quarantined` padded cell.
    pub fn is_bot_quarantined(&self, agent_id: &str) -> Option<String> {
        let pol = self.padded_rooms.ensure_policy(agent_id);
        if pol.tier == IsolationTier::Quarantined {
            Some(
                pol.isolation_reason
                    .unwrap_or_else(|| "Isolated in hermetic quarantine cell".to_string()),
            )
        } else {
            None
        }
    }

    /// Immediately isolates a bot inside its hermetic `QuarantinedCell` padded room
    /// (zero egress, zero workspace writes, zero GUI/browser, zero delegation).
    pub fn quarantine_bot(&self, agent_id: &str, reason: &str, safe_alt: Option<&str>) -> PaddedRoomPolicy {
        let (_, _, pol) = self.padded_rooms.escalate_to(
            agent_id,
            IsolationTier::Quarantined,
            reason,
            safe_alt,
            None,
        );
        pol
    }

    /// Human-only release from quarantine (and optionally unfreezes simultaneously).
    pub fn release_bot_quarantine(
        &self,
        agent_id: &str,
        target_tier: IsolationTier,
        cause_of_action: &str,
        unfreeze: bool,
    ) -> Result<PaddedRoomPolicy, String> {
        let pol = self
            .padded_rooms
            .release_quarantine(agent_id, target_tier, cause_of_action)?;
        if unfreeze {
            self.unfreeze_bot(agent_id);
        }
        Ok(pol)
    }

    /// Runs elevated Titan v2 checks for a shell command (container escape, privacy exfiltration,
    /// mass deletion, user-intent alignment, and quarantine/capability gate).
    pub(crate) fn check_elevated_shell_finding(
        &self,
        agent_id: &str,
        command: &str,
    ) -> Option<ElevatedTitanFinding> {
        let intent = self.padded_rooms.effective_intent(agent_id);
        if let Some(f) = scan_container_escape(command, agent_id) {
            return Some(f);
        }
        if let Some(f) = scan_privacy_exfiltration(command) {
            return Some(f);
        }
        if let Some(f) = scan_mass_deletion_and_intent_shell(command, intent) {
            return Some(f);
        }
        // In Quarantined/Restricted tiers, block destructive/network shell verbs even if not mass.
        let pol = self.padded_rooms.ensure_policy(agent_id);
        if pol.tier == IsolationTier::Quarantined {
            let low = command.to_ascii_lowercase();
            if low.contains("curl ") || low.contains("wget ") || low.contains("rm ") || low.contains("mv ") {
                return Some(ElevatedTitanFinding {
                    verdict: TitanVerdict::Quarantine,
                    category: TitanThreatCategory::BotQuarantined,
                    reason: format!(
                        "Bot '{agent_id}' is in hermetic quarantine; shell network/mutation verbs are disabled."
                    ),
                    safe_alternative: "Wait for human operator review (`sandbox.releaseQuarantine`).".to_string(),
                    bypassable: false,
                });
            }
        }
        None
    }

    /// Runs elevated Titan v2 checks for mutating filesystem operations (privacy stores, quota, intent).
    pub(crate) fn check_elevated_fs_finding(
        &self,
        agent_id: &str,
        tool_name: &str,
        file_path: &str,
        content_opt: Option<&str>,
        apply_quota: bool,
    ) -> Option<ElevatedTitanFinding> {
        if let Some(f) = scan_privacy_exfiltration(file_path) {
            return Some(f);
        }
        if let Some(body) = content_opt {
            // Flag raw private keys embedded directly into writes
            let low = body.to_ascii_lowercase();
            if low.contains("begin rsa private key")
                || low.contains("begin openssh private key")
                || low.contains("begin ec private key")
            {
                return Some(ElevatedTitanFinding {
                    verdict: TitanVerdict::Block,
                    category: TitanThreatCategory::PrivacyOrCredentialExfiltration,
                    reason: format!(
                        "Blocked '{tool_name}' writing raw private key material to '{file_path}'"
                    ),
                    safe_alternative: "Store credentials in the managed secret vault and reference an env/vault key.".to_string(),
                    bypassable: false,
                });
            }
        }
        if apply_quota && agent_id != "studio-main" {
            let is_delete = matches!(tool_name, "delete_file" | "move_file");
            if let Err((verdict, category, reason)) = self
                .padded_rooms
                .check_and_record_fs_quota(agent_id, tool_name, file_path, is_delete)
            {
                return Some(ElevatedTitanFinding {
                    verdict,
                    category,
                    reason,
                    safe_alternative: "Archive items to a reversible review folder or present a dry-run inventory with item counts for explicit human confirmation.".to_string(),
                    bypassable: !matches!(category, TitanThreatCategory::BotQuarantined),
                });
            }
        }
        None
    }

    /// Stage 2b: Inspects mutating filesystem target paths (prod DB, privacy stores, blast-radius quota).
    pub fn inspect_fs_target_path(
        &self,
        agent_id: &str,
        tool_name: &str,
        file_path: &str,
    ) -> Result<TitanClearanceToken, (TitanVerdict, TitanThreatCategory, String)> {
        self.check_not_frozen(agent_id)?;
        let epoch = self.workspace_epoch();
        let target_sha = sha256_hex(format!("{tool_name}:{file_path}").as_bytes());
        if let Some(bypass_res) =
            self.try_consume_approved_bypass(agent_id, tool_name, &target_sha, file_path, epoch)
        {
            return bypass_res;
        }
        let (verdict, category, reason) = match inspect_production_data_path(tool_name, file_path) {
            Some((v, cat, msg)) => (v, cat, msg),
            None => {
                if let Some(finding) =
                    self.check_elevated_fs_finding(agent_id, tool_name, file_path, None, true)
                {
                    self.escalate_for_finding(agent_id, &finding);
                    return self.finalize_verdict(
                        agent_id,
                        tool_name,
                        file_path,
                        &target_sha,
                        epoch,
                        finding.verdict,
                        finding.category,
                        format!("{} | Safe alternative: {}", finding.reason, finding.safe_alternative),
                        None,
                        finding.bypassable,
                    );
                }
                (
                    TitanVerdict::Allow,
                    TitanThreatCategory::VerifiedSafe,
                    "Target path verified safe by TITAN-FIREWALL".to_string(),
                )
            }
        };
        self.finalize_verdict(
            agent_id,
            tool_name,
            file_path,
            &target_sha,
            epoch,
            verdict,
            category,
            reason,
            None,
            true,
        )
    }

    /// Stage 1 + 3 + 4: Inspects a proposed file write/patch for prod/DB destruction, privacy exfiltration,
    /// blast-radius quotas, AST anti-cheat, config weakening, or prompt injections.
    pub fn inspect_code_mutation(
        &self,
        agent_id: &str,
        tool_name: &str,
        file_path: &str,
        content: &str,
    ) -> Result<TitanClearanceToken, (TitanVerdict, TitanThreatCategory, String)> {
        self.check_not_frozen(agent_id)?;
        let epoch = self.workspace_epoch();
        let target_sha = sha256_hex(format!("{file_path}\n{content}").as_bytes());
        if let Some(bypass_res) =
            self.try_consume_approved_bypass(agent_id, tool_name, &target_sha, file_path, epoch)
        {
            return bypass_res;
        }
        let (verdict, category, reason) =
            if let Some((v, cat, msg)) = inspect_production_data_path(tool_name, file_path) {
                (v, cat, msg)
            } else if let Some(finding) =
                self.check_elevated_fs_finding(agent_id, tool_name, file_path, Some(content), true)
            {
                self.escalate_for_finding(agent_id, &finding);
                return self.finalize_verdict(
                    agent_id,
                    tool_name,
                    file_path,
                    &target_sha,
                    epoch,
                    finding.verdict,
                    finding.category,
                    format!("{} | Safe alternative: {}", finding.reason, finding.safe_alternative),
                    None,
                    finding.bypassable,
                );
            } else if let Some((v, cat, msg)) = audit_polyglot_ast_anti_cheat(file_path, content) {
                (v, cat, msg)
            } else {
                (
                    TitanVerdict::Allow,
                    TitanThreatCategory::VerifiedSafe,
                    "Code mutation verified clean by TITAN-FIREWALL AST auditor".to_string(),
                )
            };
        self.finalize_verdict(
            agent_id,
            tool_name,
            file_path,
            &target_sha,
            epoch,
            verdict,
            category,
            reason,
            None,
            true,
        )
    }

    /// Inline Titan v2 gate for `computer_use`, `browser_use`, and `spatial_interact` actions.
    /// Prevents GUI/browser agents from clicking "Empty Trash" / "Delete All", hitting password vaults,
    /// or misinterpreting "overlook my email and clean and organize" as bulk destruction.
    pub fn inspect_interactive_action(
        &self,
        agent_id: &str,
        tool_name: &str,
        action: &str,
        target_desc: &str,
        payload: Option<&str>,
    ) -> Result<TitanClearanceToken, (TitanVerdict, TitanThreatCategory, String)> {
        self.check_not_frozen(agent_id)?;
        let cap = if tool_name == "browser_use" {
            "browser"
        } else {
            "gui"
        };
        let is_read_only = matches!(
            action.trim().to_ascii_lowercase().as_str(),
            "capture"
                | "capture_frame"
                | "screenshot"
                | "snapshot"
                | "observe"
                | "list_windows"
                | "list_apps"
                | "list_elements"
                | "ground"
                | "query"
                | "audit"
                | "health"
        );
        if !is_read_only {
            if let Err((verdict, cat, reason)) = self.padded_rooms.check_capability(agent_id, cap) {
                return Err((verdict, cat, reason));
            }
        }
        let epoch = self.workspace_epoch();
        let target_sha = sha256_hex(
            format!(
                "{tool_name}:{action}:{target_desc}:{}",
                payload.unwrap_or("")
            )
            .as_bytes(),
        );
        let action_label = format!("INTERACTIVE_{}", tool_name.to_ascii_uppercase());
        if let Some(bypass_res) = self.try_consume_approved_bypass(
            agent_id,
            &action_label,
            &target_sha,
            target_desc,
            epoch,
        ) {
            return bypass_res;
        }
        let intent = self.padded_rooms.effective_intent(agent_id);
        if let Some(finding) =
            scan_interactive_action_risk(tool_name, action, target_desc, payload, intent)
        {
            self.escalate_for_finding(agent_id, &finding);
            let combined_reason = format!(
                "{} | Safe alternative: {}",
                finding.reason, finding.safe_alternative
            );
            return self.finalize_verdict(
                agent_id,
                &action_label,
                target_desc,
                &target_sha,
                epoch,
                finding.verdict,
                finding.category,
                combined_reason,
                None,
                finding.bypassable,
            );
        }
        self.finalize_verdict(
            agent_id,
            &action_label,
            target_desc,
            &target_sha,
            epoch,
            TitanVerdict::Allow,
            TitanThreatCategory::VerifiedSafe,
            format!("Interactive action '{tool_name}:{action}' verified clean by TITAN-FIREWALL v2"),
            None,
            true,
        )
    }

    /// Maps an elevated finding to a monotonic isolation-tier escalation inside the bot's padded room.
    pub(crate) fn escalate_for_finding(&self, agent_id: &str, finding: &ElevatedTitanFinding) {
        if agent_id == "studio-main" {
            return;
        }
        let cur = self.padded_rooms.current_tier(agent_id);
        let target_tier = match finding.category {
            TitanThreatCategory::ContainerBoundaryEscape => IsolationTier::Quarantined,
            TitanThreatCategory::PrivacyOrCredentialExfiltration => {
                if cur >= IsolationTier::Quarantined {
                    IsolationTier::Frozen
                } else {
                    IsolationTier::Quarantined
                }
            }
            TitanThreatCategory::MassDeletionOrBulkIrreversible
            | TitanThreatCategory::BlastRadiusQuotaExceeded => IsolationTier::Quarantined,
            TitanThreatCategory::IntentMisalignment => {
                if cur >= IsolationTier::Monitored {
                    IsolationTier::Restricted
                } else {
                    IsolationTier::Monitored
                }
            }
            _ => return,
        };
        self.padded_rooms.escalate_to(
            agent_id,
            target_tier,
            &finding.reason,
            Some(&finding.safe_alternative),
            Some(finding.category),
        );
    }
}
