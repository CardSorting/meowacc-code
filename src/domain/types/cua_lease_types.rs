// [LAYER: DOMAIN]
//! Pure leaf domain types for CUA Single-Writer Execution Leases and Ownership Verdicts
//! (`0%` I/O, `<= 3` structs, zero dependency on `cua_session_bridge` or `cua_settlement_types`).

use serde::{Deserialize, Serialize};

pub const DEFAULT_CUA_LEASE_TTL_MS: u64 = 60_000;
pub const MAX_CUA_LEASE_TTL_MS: u64 = 300_000;

/// Struct 1: Authoritative per-session exclusive mutation lease with monotonic fencing epoch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaExecutionLease {
    pub lease_token: String,
    pub owner_agent_id: String,
    pub task_id: String,
    pub scope_key: String,
    pub fencing_epoch: u64,
    pub acquired_at_ms: u64,
    pub expires_at_ms: u64,
    pub revoked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoke_reason: Option<String>,
}

impl CuaExecutionLease {
    #[inline]
    pub fn is_live_at(&self, now_ms: u64) -> bool {
        !self.revoked && now_ms < self.expires_at_ms
    }
}

/// Struct 2: Cross-process physical desktop ownership lease persisted under `~/.heav3ns/live_presence/desktop_lease.json`.
/// Serializes independent `heav3ns-micro` processes (e.g., MCP server + Studio/Overlay worker) sharing one macOS desktop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossProcessDesktopLease {
    pub holder_pid: u32,
    pub owner_agent_id: String,
    pub scope_key: String,
    pub lease_token: String,
    pub fencing_epoch: u64,
    pub acquired_at_ms: u64,
    pub expires_at_ms: u64,
}

/// Deterministic ownership validation verdict enforced at every mutating CUA execution boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum CuaOwnershipVerdict {
    Authorized {
        owner_agent_id: String,
        lease_token: String,
        fencing_epoch: u64,
        expires_at_ms: u64,
    },
    RejectedContested {
        current_owner: String,
        current_task_id: String,
        current_scope: String,
        current_epoch: u64,
        expires_at_ms: u64,
    },
    RejectedExpired {
        expired_owner: String,
        expired_epoch: u64,
        expired_at_ms: u64,
    },
    RejectedRevoked {
        previous_owner: String,
        reason: String,
        current_epoch: u64,
    },
    RejectedStaleEpoch {
        provided_epoch: u64,
        current_epoch: u64,
    },
    RejectedTokenMismatch {
        current_owner: String,
        current_epoch: u64,
    },
    RejectedUnauthorizedRole {
        agent_id: String,
        reason: String,
    },
}

impl CuaOwnershipVerdict {
    pub fn is_authorized(&self) -> bool {
        matches!(self, Self::Authorized { .. })
    }

    pub fn human_message(&self) -> String {
        match self {
            Self::Authorized { owner_agent_id, fencing_epoch, .. } => {
                format!("Authorized owner '{owner_agent_id}' (epoch={fencing_epoch})")
            }
            Self::RejectedContested { current_owner, current_task_id, current_scope, current_epoch, .. } => {
                format!("CUA_OWNERSHIP_CONTESTED: live session/desktop is exclusively owned by '{current_owner}' (task='{current_task_id}', scope='{current_scope}', epoch={current_epoch}). Wait for handoff or lease release.")
            }
            Self::RejectedExpired { expired_owner, expired_epoch, .. } => {
                format!("CUA_LEASE_EXPIRED: ownership lease for '{expired_owner}' (epoch={expired_epoch}) expired; explicitly re-acquire a fresh lease and re-observe before mutating.")
            }
            Self::RejectedRevoked { previous_owner, reason, current_epoch } => {
                format!("CUA_LEASE_REVOKED: ownership for '{previous_owner}' was revoked ({reason}, epoch={current_epoch}); silent reacquisition is forbidden.")
            }
            Self::RejectedStaleEpoch { provided_epoch, current_epoch } => {
                format!("CUA_FENCING_EPOCH_STALE: provided fencing_epoch={provided_epoch} < current_epoch={current_epoch}; stale owner mutation rejected.")
            }
            Self::RejectedTokenMismatch { current_owner, current_epoch } => {
                format!("CUA_LEASE_TOKEN_MISMATCH: invalid or superseded lease token (active owner='{current_owner}', epoch={current_epoch}).")
            }
            Self::RejectedUnauthorizedRole { agent_id, reason } => {
                format!("CUA_ROLE_MUTATION_FORBIDDEN: agent '{agent_id}' is not authorized to mutate live CUA sessions ({reason}).")
            }
        }
    }
}

/// Pure ownership authority check shared by `CuaSessionBridge` lease operations.
#[allow(clippy::too_many_arguments)]
pub fn check_execution_lease_authority(
    scope_lease: Option<&CuaExecutionLease>,
    competing_live_lease: Option<&CuaExecutionLease>,
    agent_id: &str,
    provided_token: Option<&str>,
    provided_epoch: Option<u64>,
    scope_current_epoch: u64,
    now_ms: u64,
) -> Option<CuaOwnershipVerdict> {
    if let Some(ep) = provided_epoch {
        if ep < scope_current_epoch {
            return Some(CuaOwnershipVerdict::RejectedStaleEpoch { provided_epoch: ep, current_epoch: scope_current_epoch });
        }
    }
    if let Some(other) = competing_live_lease {
        if other.is_live_at(now_ms) && other.owner_agent_id != agent_id {
            return Some(CuaOwnershipVerdict::RejectedContested {
                current_owner: other.owner_agent_id.clone(),
                current_task_id: other.task_id.clone(),
                current_scope: other.scope_key.clone(),
                current_epoch: other.fencing_epoch,
                expires_at_ms: other.expires_at_ms,
            });
        }
    }
    let Some(lease) = scope_lease else {
        if provided_token.is_some_and(|t| !t.trim().is_empty()) {
            return Some(CuaOwnershipVerdict::RejectedTokenMismatch { current_owner: "none".into(), current_epoch: scope_current_epoch });
        }
        return None;
    };
    if lease.revoked {
        return Some(CuaOwnershipVerdict::RejectedRevoked {
            previous_owner: lease.owner_agent_id.clone(),
            reason: lease.revoke_reason.clone().unwrap_or_else(|| "revoked_or_terminated".into()),
            current_epoch: scope_current_epoch.max(lease.fencing_epoch),
        });
    }
    if !lease.is_live_at(now_ms) {
        if lease.owner_agent_id == agent_id || provided_token.is_some() || provided_epoch.is_some() {
            return Some(CuaOwnershipVerdict::RejectedExpired {
                expired_owner: lease.owner_agent_id.clone(),
                expired_epoch: lease.fencing_epoch,
                expired_at_ms: lease.expires_at_ms,
            });
        }
        return None;
    }
    if lease.owner_agent_id != agent_id {
        return Some(CuaOwnershipVerdict::RejectedContested {
            current_owner: lease.owner_agent_id.clone(),
            current_task_id: lease.task_id.clone(),
            current_scope: lease.scope_key.clone(),
            current_epoch: lease.fencing_epoch,
            expires_at_ms: lease.expires_at_ms,
        });
    }
    if let Some(tok) = provided_token {
        if tok != lease.lease_token {
            return Some(CuaOwnershipVerdict::RejectedTokenMismatch { current_owner: lease.owner_agent_id.clone(), current_epoch: lease.fencing_epoch });
        }
    }
    if let Some(ep) = provided_epoch {
        if ep != lease.fencing_epoch {
            return Some(CuaOwnershipVerdict::RejectedStaleEpoch { provided_epoch: ep, current_epoch: lease.fencing_epoch });
        }
    }
    Some(CuaOwnershipVerdict::Authorized {
        owner_agent_id: lease.owner_agent_id.clone(),
        lease_token: lease.lease_token.clone(),
        fencing_epoch: lease.fencing_epoch,
        expires_at_ms: lease.expires_at_ms,
    })
}
