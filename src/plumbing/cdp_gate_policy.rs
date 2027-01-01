// [LAYER: PLUMBING]
//! Deterministic Hybrid Manual-Hardlock + Sliding-Window Dual-Cap State Machine for Chrome CDP
//! connection governance (`CdpGateMachine`).
//!
//! Zero I/O, zero mutable globals, zero wall-clock latency guessing:
//! - Protocol truth only (`HeadlessHttp200` vs `DevToolsActivePort`).
//! - Never permanently saturates across healthy multi-hour sessions: transient transport failures
//!   are tracked in a bounded 10-minute sliding window (`CDP_FAILURE_WINDOW_MS`) and decay on
//!   healthy connection, with a 30s half-open transport recovery probe (zero modal risk).
//! - Never loops Chrome approval dialogs: `ApprovalPendingTimeout` strictly caps automatic attach
//!   at `CDP_MAX_AUTO_ATTACH_PER_ENDPOINT` (1), and `Denied` immediately engages `ManualHardLock`.
//! - Ironclad `ManualHardLock`: `UserLocked` / `EnvHardLock` / `ChromeDenied` / rolling-window
//!   cap exhaustion block all dials and abort any in-flight handshake within 100ms until explicit
//!   `unlock_cdp` (or `connect_cdp(unlock=true)`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;

/// Maximum automatic optimistic attach attempts per `DevToolsActivePort` endpoint (no timer reset).
pub const CDP_MAX_AUTO_ATTACH_PER_ENDPOINT: u32 = 1;
/// Maximum consecutive failed dials on one endpoint before hardlock engages.
pub const CDP_MAX_FAILED_DIALS_PER_ENDPOINT: u32 = 2;
/// Maximum failed dials allowed within any rolling `CDP_FAILURE_WINDOW_MS` window before hardlock.
pub const CDP_MAX_FAILED_DIALS_PER_WINDOW: usize = 3;
/// Rolling saturation window (10 minutes) — old transient failures expire instead of permanently bricking CDP.
pub const CDP_FAILURE_WINDOW_MS: u64 = 600_000;
/// Cooldown after an approval-pending modal timeout (manual `force=true` still allowed before cap).
pub const CDP_APPROVAL_COOLDOWN_MS: u64 = 300_000;
/// Bounded cooldown after an unexpected mid-session drop on a previously approved endpoint (60s),
/// after which ONE bounded half-open self-healing auto-reattach is permitted (zero modal loops).
pub const CDP_MID_SESSION_DROP_COOLDOWN_MS: u64 = 60_000;
/// Short half-open recovery window (30s) strictly for transient transport errors (never modal denials).
pub const CDP_TRANSPORT_HALF_OPEN_MS: u64 = 30_000;

/// Protocol-verified endpoint classification (zero latency heuristics).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CdpEndpointKind {
    /// `--remote-debugging-port` returned `HTTP 200 /json/version` (zero modal by protocol spec).
    HeadlessHttp200,
    /// `DevToolsActivePort` with `HTTP 404 /json/version` (Chrome M136+ approval-gated mode).
    DevToolsActivePort,
}

/// Explicit cause of a Manual Hardlock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CdpHardLockReason {
    UserLocked,
    EnvHardLock,
    ChromeDenied,
    EndpointCapExhausted,
    WindowCapExhausted,
}

impl CdpHardLockReason {
    pub fn code(self) -> &'static str {
        match self {
            Self::UserLocked => "user_manual_lock",
            Self::EnvHardLock => "env_hard_lock",
            Self::ChromeDenied => "chrome_denied",
            Self::EndpointCapExhausted => "endpoint_dial_cap_exhausted",
            Self::WindowCapExhausted => "window_dial_cap_exhausted",
        }
    }
}

/// Typed classification of a failed handshake or mid-session drop outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CdpDialFailureKind {
    /// Chrome closed the upgrade socket (`EOF` / `403` / user clicked Cancel).
    Denied,
    /// Chrome held the upgrade socket open past timeout (modal unclicked).
    ApprovalPendingTimeout,
    /// Previously approved `DevToolsActivePort` socket closed unexpectedly mid-session (e.g. macOS sleep).
    /// Eligible for ONE bounded half-open self-healing auto-reattach after `CDP_MID_SESSION_DROP_COOLDOWN_MS`.
    MidSessionDrop,
    /// Transient TCP / transport error (eligible for 30s half-open recovery probe).
    TransportError,
}

/// Truthful Tier-2 macOS fallback diagnostic classification derived purely from a CDP gate error string.
/// Guarantees `modal_open_now` is ONLY true when Chrome's approval dialog is literally held open
/// inside the active Background Approval Keeper (eliminating phantom "click Allow" halts).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tier2CdpDiagnostic {
    pub hard_locked: bool,
    pub keeper_active: bool,
    pub modal_open_now: bool,
    pub reconnect_available: bool,
    pub approval_pending: bool,
    pub recovery_hint: Option<&'static str>,
}

/// Pure classifier translating a CDP failure string into truthful Tier-2 status booleans and guidance.
pub fn classify_tier2_cdp_diagnostic(cdp_err: &str) -> Tier2CdpDiagnostic {
    let hard_locked = cdp_err.contains("CHROME_CDP_HARD_LOCKED");
    let keeper_active = cdp_err.contains("CHROME_CDP_APPROVAL_KEEPER_ACTIVE");
    let modal_open_now = keeper_active;
    let recoverable_gate = !hard_locked
        && !keeper_active
        && (cdp_err.contains("CHROME_CDP_AUTO_ATTACH_CAPPED")
            || cdp_err.contains("CHROME_CDP_APPROVAL_COOLDOWN")
            || cdp_err.contains("CHROME_CDP_APPROVAL_PENDING")
            || cdp_err.contains("CHROME_CDP_MODAL_GATED")
            || cdp_err.contains("CHROME_CDP_SESSION_CLOSED")
            || cdp_err.contains("CHROME_CDP_STALE_ENDPOINT"));
    let approval_pending = hard_locked
        || keeper_active
        || recoverable_gate
        || cdp_err.contains("CHROME_CDP_APPROVAL_DENIED");
    let recovery_hint = if hard_locked {
        Some("Chrome CDP is hard-locked (NO dialog is open; zero auto-dials permitted). Continue non-upload tasks via Tier-2 macOS fallback + computer_use, or ask the user to run `heav3ns-micro cdp-broker --connect` / `unlock_cdp` if CDP is required. NEVER click file-upload buttons in Tier-2 fallback.")
    } else if keeper_active {
        Some("Chrome's 'Allow remote debugging?' prompt IS OPEN RIGHT NOW in the persistent cross-process broker keeper (zero duplicate dials). Ask the user to click Allow once in Chrome so subsequent calls auto-upgrade to persistent chrome_cdp; NEVER click file-upload buttons in Tier-2 fallback.")
    } else if recoverable_gate {
        Some("NO Chrome 'Allow remote debugging?' prompt is open right now (CDP auto-attach is capped/idle, NOT displaying a dialog). DO NOT ask the user to click a nonexistent Chrome prompt. Continue non-upload browsing/canvas/desktop tasks seamlessly in Tier-2 macOS fallback + computer_use. ONLY if live CDP is strictly required (DOM file uploads or shadow-DOM forms), call browser_use(action='connect_cdp', force=true, timeout_ms=45000) ONCE to open Chrome's real prompt in the 180s broker keeper.")
    } else if approval_pending {
        Some("Chrome previously denied remote debugging (NO dialog is open). Continue non-upload tasks in Tier-2 fallback, or ask the user to run `heav3ns-micro cdp-broker --connect` if CDP is required.")
    } else {
        None
    };
    Tier2CdpDiagnostic {
        hard_locked,
        keeper_active,
        modal_open_now,
        reconnect_available: recoverable_gate,
        approval_pending,
        recovery_hint,
    }
}

/// Pure serializable cross-process snapshot of durable CDP gate governance state.
/// Persisted atomically (`0600`) by infrastructure so `ManualHardLock`, `ChromeDenied`,
/// endpoint auto-attach caps, and rolling-window dial limits survive process/broker restarts.
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersistedCdpGateState {
    pub schema_version: u32,
    pub hard_lock: Option<CdpHardLockReason>,
    pub cooldown_until_ms: u64,
    pub last_failure_kind: Option<CdpDialFailureKind>,
    pub last_error: Option<String>,
    pub prompt_attempts: u32,
    pub auto_attempts_used: u32,
    pub endpoint_failed_dials: u32,
    pub window_failure_timestamps_ms: Vec<u64>,
    pub last_ws_url: Option<String>,
    pub ever_connected: bool,
    pub updated_at_ms: u64,
}

/// Parameters for acquiring a single-flight CDP handshake permit.
#[derive(Debug, Clone, Copy)]
pub struct CdpDialRequest<'a> {
    pub ws_url: Option<&'a str>,
    pub endpoint_kind: CdpEndpointKind,
    pub is_explicit_connect: bool,
    pub force: bool,
    pub unlock: bool,
    pub auto_attach_enabled: bool,
    pub env_hard_locked: bool,
    pub now_ms: u64,
}

/// Deterministic Hybrid Manual-Hardlock + Sliding-Window Dual-Cap CDP State Machine.
#[derive(Debug, Default, Clone)]
pub struct CdpGateMachine {
    pub in_flight: bool,
    pub approval_keeper_deadline_ms: u64,
    pub hard_lock: Option<CdpHardLockReason>,
    pub cooldown_until_ms: u64,
    pub last_failure_kind: Option<CdpDialFailureKind>,
    pub last_error: Option<String>,
    pub prompt_attempts: u32,
    pub auto_attempts_used: u32,
    pub endpoint_failed_dials: u32,
    pub window_failure_timestamps_ms: VecDeque<u64>,
    pub last_ws_url: Option<String>,
    pub ever_connected: bool,
}

impl CdpGateMachine {
    /// Exports durable governance fields for atomic cross-process persistence (`in_flight` is never persisted).
    pub fn export_persisted(&self, now_ms: u64) -> PersistedCdpGateState {
        let cutoff = now_ms.saturating_sub(CDP_FAILURE_WINDOW_MS);
        PersistedCdpGateState {
            schema_version: 1,
            hard_lock: self.effective_hard_lock(now_ms, false),
            cooldown_until_ms: if self.cooldown_until_ms > now_ms { self.cooldown_until_ms } else { 0 },
            last_failure_kind: self.last_failure_kind,
            last_error: self.last_error.clone(),
            prompt_attempts: self.prompt_attempts,
            auto_attempts_used: self.auto_attempts_used,
            endpoint_failed_dials: self.endpoint_failed_dials,
            window_failure_timestamps_ms: self.window_failure_timestamps_ms.iter().copied().filter(|&ts| ts >= cutoff).collect(),
            last_ws_url: self.last_ws_url.clone(),
            ever_connected: self.ever_connected,
            updated_at_ms: now_ms,
        }
    }

    /// Restores durable cross-process governance state while pruning expired failures, retiring
    /// expired automatic circuit-breaker locks (`ChromeDenied`/`EndpointCap`/`WindowCap`), and keeping `in_flight=false`.
    pub fn import_persisted(&mut self, state: PersistedCdpGateState, now_ms: u64) {
        let cutoff = now_ms.saturating_sub(CDP_FAILURE_WINDOW_MS);
        self.in_flight = false;
        self.approval_keeper_deadline_ms = 0;
        self.hard_lock = state.hard_lock.filter(|r| *r != CdpHardLockReason::EnvHardLock);
        self.cooldown_until_ms = if state.cooldown_until_ms > now_ms { state.cooldown_until_ms } else { 0 };
        self.last_failure_kind = state.last_failure_kind;
        self.last_error = state.last_error;
        self.prompt_attempts = state.prompt_attempts;
        self.auto_attempts_used = state.auto_attempts_used;
        self.endpoint_failed_dials = state.endpoint_failed_dials;
        self.window_failure_timestamps_ms = state.window_failure_timestamps_ms.into_iter().filter(|&ts| ts >= cutoff).collect();
        self.last_ws_url = state.last_ws_url;
        self.ever_connected = state.ever_connected;
        // Auto-migrate legacy persisted poison records from older binaries where an idle
        // `CHROME_CDP_SESSION_CLOSED` drop was mislabeled `ApprovalPendingTimeout` on a healthy,
        // previously-approved endpoint with zero failed dials.
        if self.hard_lock.is_none()
            && self.ever_connected
            && self.endpoint_failed_dials == 0
            && self.last_failure_kind == Some(CdpDialFailureKind::ApprovalPendingTimeout)
            && self
                .last_error
                .as_deref()
                .is_some_and(|e| e.contains("CHROME_CDP_SESSION_CLOSED"))
        {
            self.last_failure_kind = Some(CdpDialFailureKind::MidSessionDrop);
        }
        self.reconcile_expired_locks(now_ms);
    }

    /// Prunes transient failures older than `CDP_FAILURE_WINDOW_MS` so healthy long-running
    /// sessions never permanently saturate.
    pub fn prune_window(&mut self, now_ms: u64) {
        let cutoff = now_ms.saturating_sub(CDP_FAILURE_WINDOW_MS);
        while self.window_failure_timestamps_ms.front().is_some_and(|&ts| ts < cutoff) {
            self.window_failure_timestamps_ms.pop_front();
        }
    }

    /// Returns the active hardlock reason at `now_ms`.
    /// Operator kill-switches (`UserLocked`, `EnvHardLock`) remain ironclad indefinitely, while
    /// automatic circuit-breaker trips (`ChromeDenied`, `EndpointCapExhausted`, `WindowCapExhausted`)
    /// auto-retire once their cooldown or rolling failure window expires (keeping auto-attach capped).
    pub fn effective_hard_lock(&self, now_ms: u64, env_hard_locked: bool) -> Option<CdpHardLockReason> {
        if env_hard_locked {
            return Some(CdpHardLockReason::EnvHardLock);
        }
        match self.hard_lock {
            Some(CdpHardLockReason::UserLocked) => Some(CdpHardLockReason::UserLocked),
            Some(CdpHardLockReason::EnvHardLock) => None,
            Some(CdpHardLockReason::ChromeDenied | CdpHardLockReason::EndpointCapExhausted) => {
                (self.cooldown_until_ms > now_ms).then_some(self.hard_lock?)
            }
            Some(CdpHardLockReason::WindowCapExhausted) => {
                let cutoff = now_ms.saturating_sub(CDP_FAILURE_WINDOW_MS);
                let active_fails = self.window_failure_timestamps_ms.iter().filter(|&&ts| ts >= cutoff).count();
                (active_fails >= CDP_MAX_FAILED_DIALS_PER_WINDOW).then_some(CdpHardLockReason::WindowCapExhausted)
            }
            None => None,
        }
    }

    /// Retires expired automatic circuit-breaker locks in place while preserving `UserLocked`
    /// and keeping `auto_attempts_used` capped (zero uninvited background modals).
    pub fn reconcile_expired_locks(&mut self, now_ms: u64) {
        self.prune_window(now_ms);
        if self.cooldown_until_ms <= now_ms {
            self.cooldown_until_ms = 0;
        }
        if self.hard_lock.is_some() && self.effective_hard_lock(now_ms, false).is_none() {
            self.hard_lock = None;
            self.endpoint_failed_dials = 0;
            self.auto_attempts_used = self.auto_attempts_used.max(CDP_MAX_AUTO_ATTACH_PER_ENDPOINT);
        }
    }

    pub fn is_hard_locked(&self, now_ms: u64, env_hard_locked: bool) -> bool {
        self.effective_hard_lock(now_ms, env_hard_locked).is_some()
    }

    /// Engages explicit operator Manual Hardlock (`UserLocked`).
    pub fn lock_manual(&mut self, reason: Option<&str>) {
        self.hard_lock = Some(CdpHardLockReason::UserLocked);
        self.last_error = Some(
            reason
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Manual CDP hardlock engaged by operator")
                .to_string(),
        );
    }

    /// Explicitly unlocks a non-env Manual Hardlock and resets failure windows & caps.
    pub fn unlock_manual(&mut self, env_hard_locked: bool) -> Result<(), String> {
        if env_hard_locked {
            return Err("CHROME_CDP_ENV_HARD_LOCKED: HEAV3NS_CDP_HARD_LOCK=1 is active; unset it in the environment to unlock CDP.".to_string());
        }
        self.hard_lock = None;
        self.cooldown_until_ms = 0;
        self.last_failure_kind = None;
        self.auto_attempts_used = 0;
        self.endpoint_failed_dials = 0;
        self.window_failure_timestamps_ms.clear();
        self.last_error = None;
        Ok(())
    }

    /// Evaluates hardlock, sliding-window cap, half-open recovery, and single-flight invariants.
    pub fn try_begin_dial(&mut self, req: CdpDialRequest<'_>) -> Result<(), String> {
        self.reconcile_expired_locks(req.now_ms);
        if req.env_hard_locked {
            self.hard_lock = Some(CdpHardLockReason::EnvHardLock);
            return Err("CHROME_CDP_HARD_LOCKED: HEAV3NS_CDP_HARD_LOCK=1 blocks all Chrome CDP dials (Tier-2 macOS fallback active).".to_string());
        }
        if self.in_flight {
            return Err("CHROME_CDP_APPROVAL_IN_FLIGHT: A Chrome remote-debugging handshake is already in flight (non-blocking Tier-2 hybrid path active).".to_string());
        }

        // Endpoint UUID rotation (Chrome restarted) clears endpoint-local state unless user-locked
        // or rolling saturation cap is full.
        if let Some(url) = req.ws_url {
            if self.last_ws_url.as_deref().is_some_and(|prev| prev != url) {
                self.auto_attempts_used = 0;
                self.endpoint_failed_dials = 0;
                self.cooldown_until_ms = 0;
                self.last_failure_kind = None;
                self.ever_connected = false;
                if matches!(
                    self.hard_lock,
                    Some(CdpHardLockReason::ChromeDenied | CdpHardLockReason::EndpointCapExhausted)
                ) && self.window_failure_timestamps_ms.len() < CDP_MAX_FAILED_DIALS_PER_WINDOW
                {
                    self.hard_lock = None;
                    self.last_error = None;
                }
            }
            self.last_ws_url = Some(url.to_string());
        }

        if req.is_explicit_connect && req.unlock {
            self.unlock_manual(req.env_hard_locked)?;
        }

        if let Some(reason) = self.hard_lock {
            let expiry_hint = if matches!(reason, CdpHardLockReason::ChromeDenied | CdpHardLockReason::EndpointCapExhausted)
                && self.cooldown_until_ms > req.now_ms
            {
                format!("; autoExpiresInS={}", (self.cooldown_until_ms - req.now_ms).div_ceil(1000))
            } else {
                String::new()
            };
            return Err(format!(
                "CHROME_CDP_HARD_LOCKED: CDP is hard-locked (reason={}{expiry_hint}; windowFails={}/{}). Call browser_use(action='unlock_cdp') or connect_cdp(unlock=true, force=true) to re-authorize.",
                reason.code(),
                self.window_failure_timestamps_ms.len(),
                CDP_MAX_FAILED_DIALS_PER_WINDOW
            ));
        }

        if self.window_failure_timestamps_ms.len() >= CDP_MAX_FAILED_DIALS_PER_WINDOW {
            self.hard_lock = Some(CdpHardLockReason::WindowCapExhausted);
            return Err(format!(
                "CHROME_CDP_HARD_LOCKED: Rolling 10m CDP dial cap exhausted ({}/{}). Call browser_use(action='unlock_cdp') to reset.",
                self.window_failure_timestamps_ms.len(),
                CDP_MAX_FAILED_DIALS_PER_WINDOW
            ));
        }

        // Half-open self-healing for transient TransportError (30s) OR a previously-approved
        // MidSessionDrop (60s, e.g. macOS sleep/wake) — NEVER for unclicked ApprovalPendingTimeout or Denied!
        let half_open_ready = self.is_half_open_ready(req.now_ms, req.env_hard_locked);
        if half_open_ready && self.auto_attempts_used >= CDP_MAX_AUTO_ATTACH_PER_ENDPOINT {
            self.auto_attempts_used = 0;
        }

        if req.endpoint_kind == CdpEndpointKind::DevToolsActivePort && !req.is_explicit_connect {
            if !req.auto_attach_enabled {
                return Err("CHROME_CDP_MODAL_GATED: Auto-attach opted out via HEAV3NS_CDP_AUTO_PROMPT=0; call browser_use(action='connect_cdp') when ready to approve in Chrome.".to_string());
            }
            if self.auto_attempts_used >= CDP_MAX_AUTO_ATTACH_PER_ENDPOINT {
                return Err(format!(
                    "CHROME_CDP_AUTO_ATTACH_CAPPED: Automatic attach cap ({}/{}) already spent for this Chrome endpoint. Call browser_use(action='connect_cdp', force=true) once ready to approve in Chrome.",
                    self.auto_attempts_used, CDP_MAX_AUTO_ATTACH_PER_ENDPOINT
                ));
            }
        }

        if !req.force && self.cooldown_until_ms > req.now_ms {
            let rem_s = (self.cooldown_until_ms - req.now_ms).div_ceil(1000);
            return Err(format!(
                "CHROME_CDP_APPROVAL_COOLDOWN: Skipping dial for {rem_s}s to prevent repeated Chrome prompts. Call browser_use(action='connect_cdp', force=true) once ready."
            ));
        }

        self.in_flight = true;
        self.prompt_attempts = self.prompt_attempts.saturating_add(1);
        if req.endpoint_kind == CdpEndpointKind::DevToolsActivePort && !req.is_explicit_connect {
            self.auto_attempts_used = self.auto_attempts_used.saturating_add(1);
        }
        Ok(())
    }

    /// Marks the active handshake complete and updates sliding-window caps / hardlocks.
    pub fn record_outcome(
        &mut self,
        ws_url: Option<&str>,
        ok: bool,
        failure_kind: Option<CdpDialFailureKind>,
        err_msg: Option<&str>,
        now_ms: u64,
    ) {
        self.prune_window(now_ms);
        if let Some(url) = ws_url {
            self.last_ws_url = Some(url.to_string());
        }
        if ok {
            self.cooldown_until_ms = 0;
            self.last_failure_kind = None;
            self.last_error = None;
            self.ever_connected = true;
            self.endpoint_failed_dials = 0;
            // Healthy connection clears transient rolling failure pressure!
            self.window_failure_timestamps_ms.clear();
            return;
        }
        let kind = failure_kind.unwrap_or(CdpDialFailureKind::TransportError);
        self.last_failure_kind = Some(kind);
        self.last_error = err_msg.map(str::to_string);
        let cd_ms = if kind == CdpDialFailureKind::TransportError {
            CDP_TRANSPORT_HALF_OPEN_MS
        } else {
            CDP_APPROVAL_COOLDOWN_MS
        };
        self.cooldown_until_ms = now_ms.saturating_add(cd_ms);
        self.endpoint_failed_dials = self.endpoint_failed_dials.saturating_add(1);
        self.window_failure_timestamps_ms.push_back(now_ms);
        self.auto_attempts_used = self.auto_attempts_used.max(CDP_MAX_AUTO_ATTACH_PER_ENDPOINT);

        if self.window_failure_timestamps_ms.len() >= CDP_MAX_FAILED_DIALS_PER_WINDOW {
            self.hard_lock = Some(CdpHardLockReason::WindowCapExhausted);
        } else if kind == CdpDialFailureKind::Denied {
            self.hard_lock = Some(CdpHardLockReason::ChromeDenied);
        } else if self.endpoint_failed_dials >= CDP_MAX_FAILED_DIALS_PER_ENDPOINT {
            self.hard_lock = Some(CdpHardLockReason::EndpointCapExhausted);
        }
    }

    /// Records an unexpected mid-session drop on a `DevToolsActivePort` socket.
    /// Applies a bounded 60s cooldown (zero immediate re-prompt storm) followed by ONE bounded
    /// half-open self-healing auto-reattach if `ever_connected == true && endpoint_failed_dials < cap`.
    pub fn record_mid_session_drop(&mut self, ws_url: Option<&str>, err_msg: &str, now_ms: u64) {
        if let Some(url) = ws_url {
            self.last_ws_url = Some(url.to_string());
        }
        self.auto_attempts_used = CDP_MAX_AUTO_ATTACH_PER_ENDPOINT;
        self.last_failure_kind = Some(CdpDialFailureKind::MidSessionDrop);
        self.cooldown_until_ms = now_ms.saturating_add(CDP_MID_SESSION_DROP_COOLDOWN_MS);
        self.last_error = Some(err_msg.to_string());
    }

    /// True when the gate is eligible for ONE bounded half-open auto-reattach probe
    /// (transient transport blip after 30s, or previously-approved mid-session drop after 60s).
    pub fn is_half_open_ready(&self, now_ms: u64, env_hard_locked: bool) -> bool {
        if self.effective_hard_lock(now_ms, env_hard_locked).is_some()
            || self.in_flight
            || self.cooldown_until_ms > now_ms
            || self.endpoint_failed_dials >= CDP_MAX_FAILED_DIALS_PER_ENDPOINT
        {
            return false;
        }
        match self.last_failure_kind {
            Some(CdpDialFailureKind::TransportError) => true,
            Some(CdpDialFailureKind::MidSessionDrop) => self.ever_connected,
            _ => false,
        }
    }

    /// Truthful diagnostic snapshot of all hardlock, sliding-window, and half-open invariants.
    pub fn snapshot(&self, now_ms: u64, auto_attach_enabled: bool, env_hard_locked: bool) -> Value {
        let cutoff = now_ms.saturating_sub(CDP_FAILURE_WINDOW_MS);
        let window_fails = self.window_failure_timestamps_ms.iter().filter(|&&ts| ts >= cutoff).count();
        let eff_lock = self.effective_hard_lock(now_ms, env_hard_locked);
        let rem_ms = self.cooldown_until_ms.saturating_sub(now_ms);
        let lock_expires_ms = match eff_lock {
            Some(CdpHardLockReason::ChromeDenied | CdpHardLockReason::EndpointCapExhausted) => rem_ms,
            Some(CdpHardLockReason::WindowCapExhausted) => self
                .window_failure_timestamps_ms
                .iter()
                .copied()
                .find(|&ts| ts >= cutoff)
                .map(|oldest| oldest.saturating_add(CDP_FAILURE_WINDOW_MS).saturating_sub(now_ms))
                .unwrap_or(0),
            _ => 0,
        };
        let half_open_ready = self.is_half_open_ready(now_ms, env_hard_locked);
        let endpoint_state = if eff_lock.is_some() {
            "manual_hard_locked"
        } else if self.in_flight {
            "in_flight_hybrid_degraded"
        } else if rem_ms > 0 {
            "cooldown"
        } else if half_open_ready {
            if self.last_failure_kind == Some(CdpDialFailureKind::MidSessionDrop) {
                "half_open_session_recovery"
            } else {
                "half_open_transport_probe"
            }
        } else if self.auto_attempts_used >= CDP_MAX_AUTO_ATTACH_PER_ENDPOINT {
            "auto_attach_capped"
        } else if self.ever_connected {
            "previously_connected"
        } else {
            "unprobed"
        };
        let rem_auto = if half_open_ready {
            1
        } else {
            CDP_MAX_AUTO_ATTACH_PER_ENDPOINT.saturating_sub(self.auto_attempts_used)
        };
        let keeper_rem_ms = if self.in_flight {
            self.approval_keeper_deadline_ms.saturating_sub(now_ms)
        } else {
            0
        };
        json!({
            "handshakeInFlight": self.in_flight,
            "approvalKeeperActive": self.in_flight && keeper_rem_ms > 0,
            "approvalKeeperRemainingMs": keeper_rem_ms,
            "hardLocked": eff_lock.is_some(),
            "hardLockReason": eff_lock.map(CdpHardLockReason::code),
            "hardLockExpiresInMs": lock_expires_ms,
            "cooldownActive": rem_ms > 0,
            "cooldownRemainingMs": rem_ms,
            "halfOpenReady": half_open_ready,
            "promptAttempts": self.prompt_attempts,
            "autoAttemptsUsed": self.auto_attempts_used,
            "autoAttemptsCap": CDP_MAX_AUTO_ATTACH_PER_ENDPOINT,
            "remainingAutoAttempts": rem_auto,
            "endpointFailedDials": self.endpoint_failed_dials,
            "endpointFailedCap": CDP_MAX_FAILED_DIALS_PER_ENDPOINT,
            "windowFailedDials": window_fails,
            "windowDialCap": CDP_MAX_FAILED_DIALS_PER_WINDOW,
            "remainingWindowAttempts": CDP_MAX_FAILED_DIALS_PER_WINDOW.saturating_sub(window_fails),
            "autoAttachEnabled": auto_attach_enabled && eff_lock.is_none(),
            "everConnected": self.ever_connected,
            "endpointState": endpoint_state,
            "lastError": self.last_error,
            "unlockCommand": if eff_lock.is_some() && !env_hard_locked { Some("browser_use(action='unlock_cdp')") } else { None },
        })
    }
}

/// Classifies a CDP handshake error string into a typed `CdpDialFailureKind`.
pub fn classify_cdp_dial_error(err: &str) -> CdpDialFailureKind {
    if err.contains("CHROME_CDP_STALE_ENDPOINT") {
        CdpDialFailureKind::TransportError
    } else if err.contains("CHROME_CDP_APPROVAL_DENIED") || err.contains("403") {
        CdpDialFailureKind::Denied
    } else if err.contains("CHROME_CDP_APPROVAL_PENDING") {
        CdpDialFailureKind::ApprovalPendingTimeout
    } else {
        CdpDialFailureKind::TransportError
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req<'a>(ws: &'a str, explicit: bool, force: bool, unlock: bool, now: u64) -> CdpDialRequest<'a> {
        CdpDialRequest {
            ws_url: Some(ws),
            endpoint_kind: CdpEndpointKind::DevToolsActivePort,
            is_explicit_connect: explicit,
            force,
            unlock,
            auto_attach_enabled: true,
            env_hard_locked: false,
            now_ms: now,
        }
    }

    #[test]
    fn modal_timeout_remains_auto_capped_forever_while_transport_error_half_opens_after_30s() {
        let mut m = CdpGateMachine::default();
        let ws = "ws://127.0.0.1:9222/devtools/browser/u1";
        assert!(m.try_begin_dial(req(ws, false, false, false, 1_000)).is_ok());
        m.in_flight = false;
        m.record_outcome(Some(ws), false, Some(CdpDialFailureKind::ApprovalPendingTimeout), Some("timeout"), 1_000);
        // Even 10 hours later, modal timeout NEVER auto-re-prompts!
        let err = m.try_begin_dial(req(ws, false, false, false, 1_000 + 36_000_000)).unwrap_err();
        assert!(err.contains("CHROME_CDP_AUTO_ATTACH_CAPPED"), "got: {err}");

        // Contrast: transient TransportError self-heals via half-open probe after 30s!
        let mut t = CdpGateMachine::default();
        assert!(t.try_begin_dial(req(ws, false, false, false, 1_000)).is_ok());
        t.in_flight = false;
        t.record_outcome(Some(ws), false, Some(CdpDialFailureKind::TransportError), Some("ECONNREFUSED"), 1_000);
        assert!(t.try_begin_dial(req(ws, false, false, false, 5_000)).is_err(), "blocked during 30s cooldown");
        assert!(t.try_begin_dial(req(ws, false, false, false, 35_000)).is_ok(), "half-open probe allowed at 35s");
    }

    #[test]
    fn sliding_window_expires_old_failures_and_healthy_connect_decays_pressure() {
        let mut m = CdpGateMachine::default();
        // 2 failures at t=1_000, then healthy connect decays window to 0!
        for i in 0..2u64 {
            let ws = format!("ws://127.0.0.1:9222/devtools/browser/w-{i}");
            assert!(m.try_begin_dial(req(&ws, false, false, false, 1_000 + i)).is_ok());
            m.in_flight = false;
            m.record_outcome(Some(&ws), false, Some(CdpDialFailureKind::TransportError), Some("blip"), 1_000 + i);
        }
        assert_eq!(m.window_failure_timestamps_ms.len(), 2);
        let ws_ok = "ws://127.0.0.1:9222/devtools/browser/w-ok";
        assert!(m.try_begin_dial(req(ws_ok, false, false, false, 2_000)).is_ok());
        m.in_flight = false;
        m.record_outcome(Some(ws_ok), true, None, None, 2_000);
        assert_eq!(m.window_failure_timestamps_ms.len(), 0, "healthy connect must clear transient window pressure");

        // Also test natural time expiry after 10 minutes without saturation
        let ws_a = "ws://127.0.0.1:9222/devtools/browser/exp-a";
        assert!(m.try_begin_dial(req(ws_a, false, false, false, 10_000)).is_ok());
        m.in_flight = false;
        m.record_outcome(Some(ws_a), false, Some(CdpDialFailureKind::TransportError), Some("blip"), 10_000);
        m.prune_window(10_000 + CDP_FAILURE_WINDOW_MS + 1);
        assert_eq!(m.window_failure_timestamps_ms.len(), 0);
    }

    #[test]
    fn chrome_denial_and_user_lock_hardlock_ironclad_until_explicit_unlock() {
        let mut m = CdpGateMachine::default();
        let ws = "ws://127.0.0.1:9222/devtools/browser/u2";
        assert!(m.try_begin_dial(req(ws, false, false, false, 1_000)).is_ok());
        m.in_flight = false;
        m.record_outcome(Some(ws), false, Some(CdpDialFailureKind::Denied), Some("denied"), 1_000);
        assert_eq!(m.hard_lock, Some(CdpHardLockReason::ChromeDenied));
        assert!(m.try_begin_dial(req(ws, true, true, false, 2_000)).unwrap_err().contains("CHROME_CDP_HARD_LOCKED"));
        assert!(m.try_begin_dial(req(ws, true, true, true, 3_000)).is_ok());

        m.in_flight = false;
        m.lock_manual(Some("operator"));
        assert!(m.try_begin_dial(req("ws://127.0.0.1:9222/devtools/browser/new", true, true, false, 5_000)).unwrap_err().contains("user_manual_lock"));
        assert!(m.unlock_manual(false).is_ok());
    }

    #[test]
    fn rolling_window_cap_hardlocks_rapid_restart_storms() {
        let mut m = CdpGateMachine::default();
        for i in 0..CDP_MAX_FAILED_DIALS_PER_WINDOW {
            let ws = format!("ws://127.0.0.1:9222/devtools/browser/storm-{i}");
            assert!(m.try_begin_dial(req(&ws, false, false, false, 1_000 + i as u64)).is_ok());
            m.in_flight = false;
            m.record_outcome(Some(&ws), false, Some(CdpDialFailureKind::ApprovalPendingTimeout), Some("timeout"), 1_000 + i as u64);
        }
        assert_eq!(m.hard_lock, Some(CdpHardLockReason::WindowCapExhausted));
        let err = m.try_begin_dial(req("ws://127.0.0.1:9222/devtools/browser/storm-99", false, false, false, 5_000)).unwrap_err();
        assert!(err.contains("window_dial_cap_exhausted"));
    }

    #[test]
    fn env_hard_lock_cannot_be_unlocked_in_process() {
        let mut m = CdpGateMachine::default();
        let mut r = req("ws://127.0.0.1:9222/devtools/browser/u3", true, true, true, 1_000);
        r.env_hard_locked = true;
        assert!(m.try_begin_dial(r).unwrap_err().contains("CHROME_CDP_HARD_LOCKED"));
        assert!(m.unlock_manual(true).unwrap_err().contains("CHROME_CDP_ENV_HARD_LOCKED"));
    }

    #[test]
    fn persisted_state_roundtrip_preserves_hardlock_and_caps_while_clearing_stale_in_flight() {
        let mut m = CdpGateMachine::default();
        let ws = "ws://127.0.0.1:9222/devtools/browser/persist-1";
        assert!(m.try_begin_dial(req(ws, false, false, false, 10_000)).is_ok());
        m.record_outcome(Some(ws), false, Some(CdpDialFailureKind::Denied), Some("denied"), 10_000);
        let snap = m.export_persisted(10_500);
        let raw = serde_json::to_string(&snap).unwrap();
        let decoded: PersistedCdpGateState = serde_json::from_str(&raw).unwrap();

        let mut restored = CdpGateMachine::default();
        restored.import_persisted(decoded, 11_000);
        assert!(!restored.in_flight, "crash recovery must never restore stale in_flight");
        assert_eq!(restored.hard_lock, Some(CdpHardLockReason::ChromeDenied));
        assert_eq!(restored.auto_attempts_used, CDP_MAX_AUTO_ATTACH_PER_ENDPOINT);
        assert!(restored.try_begin_dial(req(ws, true, true, false, 12_000)).unwrap_err().contains("CHROME_CDP_HARD_LOCKED"));
    }

    #[test]
    fn chrome_denied_and_window_cap_auto_retire_after_expiry_while_user_lock_persists_forever() {
        let mut m = CdpGateMachine::default();
        let ws = "ws://127.0.0.1:9222/devtools/browser/retire-1";
        assert!(m.try_begin_dial(req(ws, false, false, false, 10_000)).is_ok());
        m.in_flight = false;
        m.record_outcome(Some(ws), false, Some(CdpDialFailureKind::Denied), Some("403 Forbidden"), 10_000);
        // Active during 5m cooldown
        assert!(m.is_hard_locked(20_000, false));
        assert_eq!(m.snapshot(20_000, true, false)["hardLocked"], true);
        assert!(m.snapshot(20_000, true, false)["hardLockExpiresInMs"].as_u64().unwrap() > 0);

        // Once 5m cooldown expires, ChromeDenied auto-retires!
        let after_cd = 10_000 + CDP_APPROVAL_COOLDOWN_MS + 1;
        assert!(!m.is_hard_locked(after_cd, false));
        assert_eq!(m.snapshot(after_cd, true, false)["hardLocked"], false);
        assert_eq!(m.snapshot(after_cd, true, false)["endpointState"], "auto_attach_capped");
        // Silent background auto-attach remains capped (zero surprise modals!)
        let auto_err = m.try_begin_dial(req(ws, false, false, false, after_cd)).unwrap_err();
        assert!(auto_err.contains("CHROME_CDP_AUTO_ATTACH_CAPPED"), "got: {auto_err}");
        // Explicit connect_cdp(force=true) recovers cleanly without requiring unlock=true!
        assert!(m.try_begin_dial(req(ws, true, true, false, after_cd + 10)).is_ok());
        m.in_flight = false;

        // WindowCapExhausted also auto-retires once the 10m rolling window clears
        let mut w = CdpGateMachine::default();
        for i in 0..CDP_MAX_FAILED_DIALS_PER_WINDOW {
            let u = format!("ws://127.0.0.1:9222/devtools/browser/wret-{i}");
            assert!(w.try_begin_dial(req(&u, false, false, false, 1_000 + i as u64)).is_ok());
            w.in_flight = false;
            w.record_outcome(Some(&u), false, Some(CdpDialFailureKind::ApprovalPendingTimeout), Some("timeout"), 1_000 + i as u64);
        }
        assert!(w.is_hard_locked(5_000, false));
        let after_win = 1_000 + CDP_FAILURE_WINDOW_MS + 100;
        assert!(!w.is_hard_locked(after_win, false));
        assert!(w.try_begin_dial(req("ws://127.0.0.1:9222/devtools/browser/wret-0", true, true, false, after_win)).is_ok());

        // Contrast: explicit UserLocked NEVER expires (even 24h later or after disk hydration)!
        let mut u = CdpGateMachine::default();
        u.lock_manual(Some("operator policy"));
        let persisted = u.export_persisted(10_000);
        let mut hydrated = CdpGateMachine::default();
        hydrated.import_persisted(persisted, 10_000 + 86_400_000);
        assert!(hydrated.is_hard_locked(10_000 + 86_400_000, false));
        assert_eq!(hydrated.hard_lock, Some(CdpHardLockReason::UserLocked));
    }

    #[test]
    fn persisted_expired_chrome_denied_retires_cleanly_on_hydration() {
        let mut m = CdpGateMachine::default();
        let ws = "ws://127.0.0.1:9222/devtools/browser/stale-disk";
        assert!(m.try_begin_dial(req(ws, false, false, false, 10_000)).is_ok());
        m.in_flight = false;
        m.record_outcome(Some(ws), false, Some(CdpDialFailureKind::Denied), Some("403"), 10_000);
        let persisted = m.export_persisted(10_500);
        assert_eq!(persisted.hard_lock, Some(CdpHardLockReason::ChromeDenied));

        let mut restored = CdpGateMachine::default();
        restored.import_persisted(persisted, 10_000 + CDP_APPROVAL_COOLDOWN_MS + 5_000);
        assert_eq!(restored.hard_lock, None, "expired ChromeDenied must retire on disk hydration");
        assert_eq!(restored.auto_attempts_used, CDP_MAX_AUTO_ATTACH_PER_ENDPOINT);
        assert!(restored.try_begin_dial(req(ws, true, true, false, 10_000 + CDP_APPROVAL_COOLDOWN_MS + 6_000)).is_ok());
    }

    #[test]
    fn mid_session_drop_recovers_after_60s_and_auto_heals_legacy_poison_state() {
        let mut m = CdpGateMachine::default();
        let ws = "ws://127.0.0.1:9222/devtools/browser/long-lived";
        assert!(m.try_begin_dial(req(ws, false, false, false, 1_000)).is_ok());
        m.in_flight = false;
        m.record_outcome(Some(ws), true, None, None, 1_000);
        m.record_mid_session_drop(Some(ws), "CHROME_CDP_SESSION_CLOSED: idle drop", 10_000);
        assert_eq!(m.last_failure_kind, Some(CdpDialFailureKind::MidSessionDrop));
        assert!(m.try_begin_dial(req(ws, false, false, false, 20_000)).is_err(), "blocked during 60s cooldown");
        assert!(m.is_half_open_ready(75_000, false), "half-open recovery opens after 60s cooldown");
        assert_eq!(m.snapshot(75_000, true, false)["endpointState"], "half_open_session_recovery");
        assert!(m.try_begin_dial(req(ws, false, false, false, 75_000)).is_ok());
        m.in_flight = false;
        m.record_outcome(Some(ws), false, Some(CdpDialFailureKind::ApprovalPendingTimeout), Some("timeout"), 75_000);
        assert!(m.try_begin_dial(req(ws, false, false, false, 999_000)).unwrap_err().contains("CHROME_CDP_AUTO_ATTACH_CAPPED"));

        // Legacy poisoned state from older binaries auto-heals on hydration!
        let legacy = PersistedCdpGateState {
            schema_version: 1, hard_lock: None, cooldown_until_ms: 10_000,
            last_failure_kind: Some(CdpDialFailureKind::ApprovalPendingTimeout),
            last_error: Some("CHROME_CDP_SESSION_CLOSED: Chrome closed idle CDP socket (CDP WebSocket EOF)".into()),
            prompt_attempts: 9, auto_attempts_used: 1, endpoint_failed_dials: 0,
            window_failure_timestamps_ms: vec![], last_ws_url: Some(ws.into()), ever_connected: true, updated_at_ms: 9_000,
        };
        let mut healed = CdpGateMachine::default();
        healed.import_persisted(legacy, 200_000);
        assert_eq!(healed.last_failure_kind, Some(CdpDialFailureKind::MidSessionDrop));
        assert!(healed.is_half_open_ready(200_000, false));
        assert!(healed.try_begin_dial(req(ws, false, false, false, 200_000)).is_ok());
    }

    #[test]
    fn tier2_diagnostic_separates_open_modal_from_capped_idle_state() {
        let k = classify_tier2_cdp_diagnostic("CHROME_CDP_APPROVAL_KEEPER_ACTIVE: prompt open");
        assert!(k.modal_open_now && k.keeper_active && !k.reconnect_available && k.approval_pending);
        for err in ["CHROME_CDP_AUTO_ATTACH_CAPPED: spent", "CHROME_CDP_SESSION_CLOSED: eof", "CHROME_CDP_STALE_ENDPOINT: rotated"] {
            let d = classify_tier2_cdp_diagnostic(err);
            assert!(!d.modal_open_now && !d.keeper_active && d.reconnect_available && d.approval_pending, "err={err}");
            assert!(d.recovery_hint.unwrap().contains("NO Chrome"), "must never tell user to click nonexistent dialog: {err}");
        }
        assert_eq!(classify_cdp_dial_error("CHROME_CDP_STALE_ENDPOINT: rotated"), CdpDialFailureKind::TransportError);
    }
}
