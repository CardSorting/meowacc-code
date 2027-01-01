// [LAYER: DOMAIN]
//! Pure domain Computer-Use capability authorization & enforcement gate (0% I/O, <= 3 structs).
//! Salvaged & upgraded from `distilled-cua/driver/authz.rs`:
//! - `CuaPermissionMode` (`Standard`, `Bounded`, `Unrestricted`)
//! - Narrow-only `CuaSessionManifest` (tool allow/deny, file-prefix allow/deny, TTL checks)
//! - `driver_owned_pids` isolation (foreign process termination refused in `Standard` mode)
//! - Fail-closed refusal of OS security prompts and unbounded scripts outside `Unrestricted`.

use crate::plumbing::cua_factory::{lookup_cua_action, CuaActionRiskTier};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CuaPermissionMode {
    #[default]
    Standard,
    Bounded,
    Unrestricted,
}

impl CuaPermissionMode {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "standard" => Ok(Self::Standard),
            "bounded" => Ok(Self::Bounded),
            "unrestricted" | "yolo" => Ok(Self::Unrestricted),
            other => Err(format!("unknown CUA permission mode '{other}'")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Bounded => "bounded",
            Self::Unrestricted => "unrestricted",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CuaRiskClass {
    R0,
    R1,
    R2,
    R3,
    R4,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CuaFileResourcePolicy {
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default)]
    pub deny: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CuaSessionManifest {
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default)]
    pub deny: Vec<String>,
    #[serde(default)]
    pub expires_after_secs: Option<u64>,
    #[serde(default)]
    pub idle_timeout_secs: Option<u64>,
    #[serde(default)]
    pub files: CuaFileResourcePolicy,
}

impl CuaSessionManifest {
    pub fn check_action(&self, action: &str) -> Result<(), String> {
        if self.deny.iter().any(|a| a == action || a == "*") {
            return Err(format!(
                "manifest_denied: action '{action}' denied by CUA capability manifest"
            ));
        }
        if !self.allow.is_empty() && !self.allow.iter().any(|a| a == action || a == "*") {
            return Err(format!(
                "manifest_not_allowed: action '{action}' not in CUA manifest allowlist"
            ));
        }
        Ok(())
    }

    pub fn check_file_path(&self, path: &str) -> Result<(), String> {
        if path.contains("..") {
            return Err("manifest_file_denied: path traversal '..' is forbidden".into());
        }
        for pat in &self.files.deny {
            if !pat.is_empty() && path.starts_with(pat) {
                return Err(format!(
                    "manifest_file_denied: path '{path}' matches deny prefix '{pat}'"
                ));
            }
        }
        if !self.files.allow.is_empty()
            && !self.files.allow.iter().any(|p| !p.is_empty() && path.starts_with(p))
        {
            return Err(format!(
                "manifest_file_not_allowed: path '{path}' outside manifest allowed file prefixes"
            ));
        }
        Ok(())
    }
}

/// Pure stateful authorization gate enforcing permission modes, narrow-only manifests,
/// driver-owned PID process termination boundaries, and OS security prompt isolation.
#[derive(Debug, Clone, Default)]
pub struct CuaCapabilityGate {
    pub mode: CuaPermissionMode,
    pub manifest: Option<CuaSessionManifest>,
    pub manifest_approved: bool,
    pub created_at_ms: u64,
    pub last_activity_ms: u64,
    pub driver_owned_pids: BTreeSet<u32>,
    pub disable_unrestricted: bool,
}

impl CuaCapabilityGate {
    pub fn configure(
        &mut self,
        mode: CuaPermissionMode,
        manifest: Option<CuaSessionManifest>,
        manifest_approved: bool,
        now_ms: u64,
    ) -> Result<(), String> {
        if mode == CuaPermissionMode::Unrestricted && self.disable_unrestricted {
            return Err(
                "unrestricted_disabled: unrestricted mode disabled by policy".into(),
            );
        }
        if mode == CuaPermissionMode::Bounded {
            let m = manifest
                .as_ref()
                .ok_or_else(|| "bounded_manifest_required: bounded mode requires manifest".to_string())?;
            if !manifest_approved {
                return Err(
                    "bounded_approval_required: bounded mode requires explicit manifest approval"
                        .into(),
                );
            }
            if m.expires_after_secs.is_none() || m.idle_timeout_secs.is_none() {
                return Err(
                    "bounded_ttl_required: bounded manifest must declare expires_after_secs and idle_timeout_secs"
                        .into(),
                );
            }
        }
        self.mode = mode;
        self.manifest = manifest;
        self.manifest_approved = manifest_approved;
        self.created_at_ms = now_ms;
        self.last_activity_ms = now_ms;
        Ok(())
    }

    pub fn register_owned_pid(&mut self, pid: u32) {
        if pid > 0 {
            self.driver_owned_pids.insert(pid);
        }
    }

    pub fn classify_risk(action: &str) -> CuaRiskClass {
        match lookup_cua_action(action).map(|s| s.risk_tier) {
            Some(CuaActionRiskTier::R0) => CuaRiskClass::R0,
            Some(CuaActionRiskTier::R1) => CuaRiskClass::R1,
            Some(CuaActionRiskTier::R2) => CuaRiskClass::R2,
            Some(CuaActionRiskTier::R3) => CuaRiskClass::R3,
            Some(CuaActionRiskTier::R4) | None => CuaRiskClass::R4,
        }
    }

    /// Authorizes a single `computer_use` action fail-closed before bridge or virtual dispatch.
    pub fn authorize(
        &mut self,
        action: &str,
        args: &Value,
        now_ms: u64,
    ) -> Result<CuaRiskClass, String> {
        let act = action.trim().to_ascii_lowercase();
        if let Some(ref m) = self.manifest {
            if let Some(abs_secs) = m.expires_after_secs {
                if self.created_at_ms > 0
                    && now_ms.saturating_sub(self.created_at_ms) > abs_secs.saturating_mul(1000)
                {
                    return Err("manifest_expired: CUA capability manifest absolute TTL expired".into());
                }
            }
            if let Some(idle_secs) = m.idle_timeout_secs {
                if self.last_activity_ms > 0
                    && now_ms.saturating_sub(self.last_activity_ms) > idle_secs.saturating_mul(1000)
                {
                    return Err("manifest_idle_timeout: CUA capability manifest idle timeout elapsed".into());
                }
            }
            m.check_action(&act)?;
            for key in ["screenshot_out_file", "file_path", "image_path", "path", "stagedPath"] {
                if let Some(p) = args.get(key).and_then(Value::as_str) {
                    m.check_file_path(p)?;
                }
            }
        }

        // Fail-closed enforcement adapters matching & superseding distilled-cua
        match act.as_str() {
            "os_permission_prompt" => {
                return Err(
                    "os_permission_prompt_requires_trusted_host: OS permission prompts cannot be automated by agent"
                        .into(),
                );
            }
            "os_security_prompt" => {
                if self.mode != CuaPermissionMode::Unrestricted {
                    return Err(
                        "security_prompt_protected: OS security prompts require unrestricted mode"
                            .into(),
                    );
                }
            }
            "run_script" => {
                if self.mode != CuaPermissionMode::Unrestricted {
                    return Err(
                        "unbounded_operation_requires_unrestricted: run_script requires unrestricted mode"
                            .into(),
                    );
                }
            }
            "kill_app" => {
                let target_pid = args.get("pid").and_then(Value::as_u64).map(|p| p as u32);
                let is_owned = target_pid.is_some_and(|p| self.driver_owned_pids.contains(&p));
                if self.mode == CuaPermissionMode::Standard && !is_owned {
                    return Err(
                        "foreign_process_termination_denied: kill_app on non-driver-owned PID requires bounded or unrestricted mode"
                            .into(),
                    );
                }
            }
            _ => {}
        }

        self.last_activity_ms = now_ms;
        Ok(Self::classify_risk(&act))
    }
}
