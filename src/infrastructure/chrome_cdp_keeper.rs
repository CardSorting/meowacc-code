// [LAYER: INFRASTRUCTURE]
//! Process-shared Chrome CDP WebSocket slot with Background Approval Keeper & 15s Keepalive Pump.
//!
//! Eliminates "Late-Click Orphan Modals" and idle WebSocket drops:
//! - Holds ONE single-flight `DevToolsActivePort` upgrade open for up to `60s` while automatic
//!   callers gracefully degrade to Tier-2 macOS after a brief grace wait (`4s`), catching late
//!   "Allow" clicks and hot-upgrading all subsequent calls to persistent `chrome_cdp`.
//! - Gently brings Google Chrome forward on macOS when Chrome displays the approval modal.
//! - Pumps RFC 6455 Ping/Pong keepalives every 15s while idle so approved sockets survive hours.

use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::chrome_cdp_presence::publish_cdp_generic_action_presence;
use crate::infrastructure::chrome_cdp_session_pool::CdpSessionPool;
use crate::infrastructure::chrome_cdp_transport::{cdp_approval_keeper_policy, cdp_auto_attach_policy, cdp_gate_snapshot, invalidate_chrome_cdp_discovery_cache, is_cdp_hard_locked, is_stale_devtools_endpoint, record_cdp_handshake_outcome_governed, record_cdp_mid_session_drop, set_cdp_keeper_deadline, try_acquire_cdp_handshake_governed, CdpConnection, CdpDiscoveryInfo, CDP_KEEPALIVE_INTERVAL};
use crate::plumbing::cdp_gate_policy::CdpEndpointKind;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::json;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// RAII wrapper around `SharedCdpSocket.conn` guard that wakes waiters on `conn_cv` upon drop.
pub(crate) struct CdpConnGuard<'a> {
    guard: Option<MutexGuard<'a, Option<CdpConnection>>>,
    cv: &'a Condvar,
}

impl Deref for CdpConnGuard<'_> {
    type Target = Option<CdpConnection>;
    fn deref(&self) -> &Self::Target {
        self.guard.as_ref().expect("CdpConnGuard live")
    }
}

impl DerefMut for CdpConnGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.guard.as_mut().expect("CdpConnGuard live")
    }
}

impl Drop for CdpConnGuard<'_> {
    fn drop(&mut self) {
        let _ = self.guard.take();
        self.cv.notify_one();
    }
}

#[derive(Debug, Default)]
pub(crate) struct KeeperSlot {
    pub(crate) active: bool,
    pub(crate) generation: u64,
    pub(crate) last_outcome: Option<Result<(), String>>,
}

/// Shared Chrome CDP connection state reused across bots, engines, workspaces, and the local broker.
pub(crate) struct SharedCdpSocket {
    pub(crate) conn: Mutex<Option<CdpConnection>>,
    conn_wait_mu: Mutex<()>,
    conn_cv: Condvar,
    pub(crate) session_pool: Mutex<CdpSessionPool>,
    pub(crate) connected_atomic: AtomicBool,
    pub(crate) keeper_active_atomic: AtomicBool,
    pub(crate) keeper_state: Mutex<KeeperSlot>,
    pub(crate) keeper_cv: Condvar,
    keepalive_started: AtomicBool,
}

impl SharedCdpSocket {
    pub(crate) fn new() -> Self {
        Self {
            conn: Mutex::new(None),
            conn_wait_mu: Mutex::new(()),
            conn_cv: Condvar::new(),
            session_pool: Mutex::new(CdpSessionPool::default()),
            connected_atomic: AtomicBool::new(false),
            keeper_active_atomic: AtomicBool::new(false),
            keeper_state: Mutex::new(KeeperSlot::default()),
            keeper_cv: Condvar::new(),
            keepalive_started: AtomicBool::new(false),
        }
    }

    /// Acquires `self.conn` with a zero-overhead `try_lock` fast-path and cancel-/hardlock-/deadline-aware
    /// Condvar fallback (`<=25ms` wakeup slices), preventing uninterruptible head-of-line mutex deadlocks
    /// when multiple clients contend on the persistent Chrome CDP socket.
    pub(crate) fn lock_conn_cancellable(
        &self,
        cancel: Option<&CancellationToken>,
        max_wait: Duration,
    ) -> Result<CdpConnGuard<'_>, String> {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err("OPERATION_CANCELLED: Cancelled before acquiring Chrome CDP socket".into());
        }
        if let Ok(g) = self.conn.try_lock() {
            return Ok(CdpConnGuard { guard: Some(g), cv: &self.conn_cv });
        }
        let deadline = Instant::now() + max_wait.max(Duration::from_millis(50));
        loop {
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                return Err("OPERATION_CANCELLED: Cancelled while awaiting busy Chrome CDP socket".into());
            }
            if is_cdp_hard_locked() {
                return Err("CHROME_CDP_HARD_LOCKED: Manual hardlock engaged while awaiting Chrome CDP socket".into());
            }
            if let Ok(g) = self.conn.try_lock() {
                return Ok(CdpConnGuard { guard: Some(g), cv: &self.conn_cv });
            }
            let now_inst = Instant::now();
            if now_inst >= deadline {
                return Err(format!(
                    "CHROME_CDP_SOCKET_BUSY_TIMEOUT: Chrome CDP socket remained busy for {}ms; retry shortly.",
                    max_wait.as_millis()
                ));
            }
            let slice = deadline.saturating_duration_since(now_inst).min(Duration::from_millis(25));
            let wait_g = lock_unpoison(&self.conn_wait_mu);
            let _ = self.conn_cv.wait_timeout(wait_g, slice);
        }
    }

    pub(crate) fn session_health_snapshot(&self) -> serde_json::Value {
        lock_unpoison(&self.session_pool).health_snapshot(now_ms())
    }

    /// Non-blocking health snapshot for lock-free broker `ping` replies.
    pub(crate) fn try_session_health_snapshot(&self) -> Option<serde_json::Value> {
        self.session_pool.try_lock().ok().map(|p| p.health_snapshot(now_ms()))
    }

    pub(crate) fn is_keeper_active_atomic(&self) -> bool {
        self.keeper_active_atomic.load(Ordering::Acquire)
    }

    /// Starts one lightweight background 15s keepalive pump per `SharedCdpSocket` instance.
    pub(crate) fn ensure_keepalive_started(self: &Arc<Self>) {
        if self.keepalive_started.swap(true, Ordering::AcqRel) {
            return;
        }
        let weak = Arc::downgrade(self);
        let _ = std::thread::Builder::new()
            .name("heav3ns-cdp-keepalive".into())
            .spawn(move || loop {
                std::thread::sleep(CDP_KEEPALIVE_INTERVAL);
                let Some(sock) = weak.upgrade() else { break; };
                if !sock.connected_atomic.load(Ordering::Acquire) {
                    continue;
                }
                let Ok(mut guard) = sock.conn.try_lock() else { continue; };
                let Some(conn) = guard.as_mut() else {
                    sock.connected_atomic.store(false, Ordering::Release);
                    continue;
                };
                match conn.keepalive_pump_nonblocking() {
                    Ok((ping_sent, events)) => {
                        let mut pool = lock_unpoison(&sock.session_pool);
                        if ping_sent {
                            pool.health.keepalive_pings_sent = pool.health.keepalive_pings_sent.saturating_add(1);
                        }
                        if !events.is_empty() {
                            pool.apply_events(events, now_ms());
                        }
                    }
                    Err(e) => {
                        let dropped_ws = conn.ws_url.clone();
                        let kind = conn.endpoint_kind;
                        *guard = None;
                        sock.connected_atomic.store(false, Ordering::Release);
                        drop(guard);
                        lock_unpoison(&sock.session_pool).clear_on_socket_reset();
                        invalidate_chrome_cdp_discovery_cache();
                        if kind != CdpEndpointKind::HeadlessHttp200 {
                            record_cdp_mid_session_drop(
                                Some(&dropped_ws),
                                &format!("CHROME_CDP_SESSION_CLOSED: Chrome closed idle CDP socket ({e})"),
                            );
                        }
                    }
                }
            });
    }

    /// Coalesced split-phase dial with Background Approval Keeper for `DevToolsActivePort`.
    /// When `use_keeper_grace` is true (production/broker), holds the single modal upgrade socket
    /// open up to `60s` while automatic callers degrade gracefully after `auto_wait_ms` (`4s`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn connect_split_phase(
        self: &Arc<Self>,
        info: &CdpDiscoveryInfo,
        explicit: bool,
        force: bool,
        unlock: bool,
        hs_ms: u64,
        use_keeper_grace: bool,
        cancel: Option<&CancellationToken>,
    ) -> Result<(), String> {
        if self.connected_atomic.load(Ordering::Acquire) && lock_unpoison(&self.conn).is_some() {
            return Ok(());
        }
        let kind = info.endpoint_kind();
        let (_, auto_ms) = cdp_auto_attach_policy();
        let (keeper_policy_ms, auto_wait_ms) = cdp_approval_keeper_policy();

        // Headless zero-prompt endpoints (`HTTP 200 /json/version`) connect synchronously (<10ms).
        if kind == CdpEndpointKind::HeadlessHttp200 {
            let _permit = try_acquire_cdp_handshake_governed(Some(&info.ws_url), kind, explicit, force, unlock)?;
            return match CdpConnection::connect_cancellable(&info.ws_url, kind, hs_ms, cancel, is_cdp_hard_locked) {
                Ok(conn) => {
                    let mut guard = lock_unpoison(&self.conn);
                    if is_cdp_hard_locked() {
                        return Err("CHROME_CDP_HARD_LOCKED: Manual hardlock engaged while handshake completed; closed socket.".into());
                    }
                    record_cdp_handshake_outcome_governed(Some(&info.ws_url), true, None);
                    *guard = Some(conn);
                    self.connected_atomic.store(true, Ordering::Release);
                    drop(guard);
                    {
                        let mut pool = lock_unpoison(&self.session_pool);
                        pool.clear_on_socket_reset();
                        pool.mark_connected(now_ms());
                    }
                    self.ensure_keepalive_started();
                    Ok(())
                }
                Err(e) => {
                    invalidate_chrome_cdp_discovery_cache();
                    if !e.contains("CHROME_CDP_HANDSHAKE_CANCELLED") && !e.contains("CHROME_CDP_HARD_LOCKED") {
                        record_cdp_handshake_outcome_governed(Some(&info.ws_url), false, Some(&e));
                    }
                    self.connected_atomic.store(false, Ordering::Release);
                    Err(e)
                }
            };
        }

        // DevToolsActivePort (modal-gated): coalesce onto any active Background Approval Keeper!
        let (target_gen, joined_existing) = {
            let mut slot = lock_unpoison(&self.keeper_state);
            if slot.active {
                if !use_keeper_grace {
                    return Err("CHROME_CDP_APPROVAL_IN_FLIGHT: A Chrome remote-debugging handshake is already in flight (non-blocking Tier-2 hybrid path active).".into());
                }
                (slot.generation, true)
            } else {
                let permit = try_acquire_cdp_handshake_governed(Some(&info.ws_url), kind, explicit, force, unlock)?;
                let base_caller_wait = if use_keeper_grace {
                    if explicit { hs_ms.clamp(1_000, 60_000) } else { auto_wait_ms }
                } else if explicit {
                    hs_ms
                } else {
                    auto_ms
                };
                let keeper_ms = if use_keeper_grace {
                    keeper_policy_ms.max(if explicit { hs_ms } else { 0 }).clamp(1_000, 300_000)
                } else {
                    base_caller_wait
                };
                set_cdp_keeper_deadline(now_ms().saturating_add(keeper_ms));
                slot.active = true;
                self.keeper_active_atomic.store(true, Ordering::Release);
                slot.generation = slot.generation.saturating_add(1);
                slot.last_outcome = None;
                let gen = slot.generation;
                drop(slot);

                publish_cdp_generic_action_presence(
                    "connect_cdp",
                    &json!({ "url": "Chrome 'Allow remote debugging?' — click Allow once (persists across all sessions)" }),
                );
                if use_keeper_grace {
                    bring_chrome_forward_for_approval_prompt();
                }

                let sock = Arc::clone(self);
                let ws_url = info.ws_url.clone();
                let source_label = info.source;
                let keeper_cancel = if use_keeper_grace { None } else { cancel.cloned() };
                let spawned = std::thread::Builder::new()
                    .name("heav3ns-cdp-keeper".into())
                    .spawn(move || {
                        let res = CdpConnection::connect_cancellable(
                            &ws_url,
                            kind,
                            keeper_ms,
                            keeper_cancel.as_ref(),
                            is_cdp_hard_locked,
                        );
                        let outcome = match res {
                            Ok(conn) => {
                                let mut guard = lock_unpoison(&sock.conn);
                                if is_cdp_hard_locked() {
                                    Err("CHROME_CDP_HARD_LOCKED: Manual hardlock engaged while handshake completed; closed socket.".into())
                                } else {
                                    record_cdp_handshake_outcome_governed(Some(&ws_url), true, None);
                                    *guard = Some(conn);
                                    sock.connected_atomic.store(true, Ordering::Release);
                                    drop(guard);
                                    {
                                        let mut pool = lock_unpoison(&sock.session_pool);
                                        pool.clear_on_socket_reset();
                                        pool.mark_connected(now_ms());
                                    }
                                    sock.ensure_keepalive_started();
                                    publish_cdp_generic_action_presence(
                                        "connect_cdp",
                                        &json!({ "url": "Chrome CDP connected — approval persisted across sessions" }),
                                    );
                                    Ok(())
                                }
                            }
                            Err(raw_e) => {
                                invalidate_chrome_cdp_discovery_cache();
                                let e = if raw_e.contains("CHROME_CDP_APPROVAL_DENIED")
                                    && is_stale_devtools_endpoint(source_label, &ws_url)
                                {
                                    "CHROME_CDP_STALE_ENDPOINT: Chrome rotated its DevToolsActivePort UUID during dial (not user denial); discovery cache invalidated.".to_string()
                                } else {
                                    raw_e
                                };
                                if !e.contains("CHROME_CDP_HANDSHAKE_CANCELLED") && !e.contains("CHROME_CDP_HARD_LOCKED") {
                                    record_cdp_handshake_outcome_governed(Some(&ws_url), false, Some(&e));
                                }
                                sock.connected_atomic.store(false, Ordering::Release);
                                Err(e)
                            }
                        };
                        // Release single-flight `in_flight` permit BEFORE waking waiting callers!
                        drop(permit);
                        let mut st = lock_unpoison(&sock.keeper_state);
                        if st.generation == gen {
                            st.active = false;
                            sock.keeper_active_atomic.store(false, Ordering::Release);
                            st.last_outcome = Some(outcome);
                        }
                        sock.keeper_cv.notify_all();
                    });
                if let Err(e) = spawned {
                    let mut st = lock_unpoison(&self.keeper_state);
                    if st.generation == gen {
                        st.active = false;
                        self.keeper_active_atomic.store(false, Ordering::Release);
                    }
                    self.keeper_cv.notify_all();
                    return Err(format!("CHROME_CDP_KEEPER_SPAWN_FAILED: {e}"));
                }
                (gen, false)
            }
        };

        // Subsequent non-explicit callers joining an already-active keeper degrade swiftly (<=250ms)
        // instead of burning 4s per tool call while Chrome's Allow modal is open.
        let caller_wait_ms = if use_keeper_grace {
            if explicit {
                hs_ms.clamp(1_000, 60_000)
            } else if joined_existing {
                auto_wait_ms.min(250)
            } else {
                auto_wait_ms
            }
        } else if explicit {
            hs_ms
        } else {
            auto_ms
        };

        // Wait up to caller_wait_ms on Condvar (100ms slices for cancel / live lock_cdp preemption).
        let deadline = Instant::now() + Duration::from_millis(caller_wait_ms);
        let mut slot = lock_unpoison(&self.keeper_state);
        loop {
            if self.connected_atomic.load(Ordering::Acquire) {
                return Ok(());
            }
            if !slot.active && slot.generation == target_gen {
                return slot
                    .last_outcome
                    .clone()
                    .unwrap_or_else(|| Err("CHROME_CDP_APPROVAL_PENDING: Handshake ended without connection.".into()));
            }
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                return Err("CHROME_CDP_HANDSHAKE_CANCELLED: Cancelled while awaiting Chrome approval.".into());
            }
            if is_cdp_hard_locked() {
                return Err("CHROME_CDP_HARD_LOCKED: In-flight handshake preempted by live Manual Hardlock.".into());
            }
            let now_inst = Instant::now();
            if now_inst >= deadline {
                if use_keeper_grace {
                    let rem_s = cdp_gate_snapshot()["approvalKeeperRemainingMs"].as_u64().unwrap_or(0).div_ceil(1000);
                    return Err(format!("CHROME_CDP_APPROVAL_KEEPER_ACTIVE: Chrome 'Allow remote debugging?' prompt IS OPEN RIGHT NOW (cdpModalOpenNow=true, keeperRemainingS={rem_s}s) in the persistent background keeper. Click Allow once in Chrome — subsequent calls auto-upgrade to persistent CDP with zero second prompt (Tier-2 macOS fallback active now)."));
                }
                // Wait briefly for keeper thread to finish its exact deadline cleanup when keeper_ms == caller_wait_ms.
                let (s, _) = self.keeper_cv.wait_timeout(slot, Duration::from_millis(150)).unwrap_or_else(|e| e.into_inner());
                slot = s;
                if !slot.active && slot.generation == target_gen {
                    return slot.last_outcome.clone().unwrap_or_else(|| Err("CHROME_CDP_APPROVAL_PENDING: Approval wait timed out.".into()));
                }
                return Err("CHROME_CDP_APPROVAL_PENDING: Chrome held the remote-debugging handshake open waiting for user approval.".into());
            }
            let slice = deadline.saturating_duration_since(now_inst).min(Duration::from_millis(100));
            let (s, _) = self.keeper_cv.wait_timeout(slot, slice).unwrap_or_else(|e| e.into_inner());
            slot = s;
        }
    }
}

/// Process-wide shared CDP socket used by production engines and the persistent local broker.
pub(crate) fn process_shared_cdp_socket() -> Arc<SharedCdpSocket> {
    static SOCKET: OnceLock<Arc<SharedCdpSocket>> = OnceLock::new();
    Arc::clone(SOCKET.get_or_init(|| Arc::new(SharedCdpSocket::new())))
}

/// On macOS, gently brings Google Chrome forward when triggering its modal approval prompt so the
/// "Allow remote debugging?" dialog is never buried behind Terminal/IDE windows.
fn bring_chrome_forward_for_approval_prompt() {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        if std::env::var("HEAV3NS_CDP_NO_ACTIVATE").ok().is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) {
            return;
        }
        let _ = std::thread::Builder::new().name("heav3ns-chrome-activate".into()).spawn(|| {
            let _ = std::process::Command::new("osascript")
                .args(["-e", "if application \"Google Chrome\" is running then tell application \"Google Chrome\" to activate"])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        });
    }
}

#[cfg(test)]
mod conn_lock_tests {
    use super::*;

    #[test]
    fn lock_conn_cancellable_aborts_contended_wait_fast_and_enforces_deadline() {
        let sock = Arc::new(SharedCdpSocket::new());
        let held = sock.lock_conn_cancellable(None, Duration::from_secs(1)).expect("initial acquire");

        let s1 = Arc::clone(&sock);
        let cancel = CancellationToken::new();
        let c_trig = cancel.clone();
        let h1 = std::thread::spawn(move || {
            let t0 = Instant::now();
            let err = match s1.lock_conn_cancellable(Some(&cancel), Duration::from_secs(30)) {
                Ok(_) => panic!("must fail when cancelled"),
                Err(e) => e,
            };
            (err, t0.elapsed())
        });
        std::thread::sleep(Duration::from_millis(40));
        c_trig.cancel();
        let (err1, el1) = h1.join().unwrap();
        assert!(err1.contains("OPERATION_CANCELLED"), "got {err1}");
        assert!(el1 < Duration::from_millis(250), "cancel wakeup too slow: {el1:?}");

        let t1 = Instant::now();
        let err2 = match sock.lock_conn_cancellable(None, Duration::from_millis(80)) {
            Ok(_) => panic!("must timeout while held"),
            Err(e) => e,
        };
        assert!(err2.contains("CHROME_CDP_SOCKET_BUSY_TIMEOUT"), "got {err2}");
        assert!(t1.elapsed() < Duration::from_millis(300));

        drop(held);
        assert!(sock.lock_conn_cancellable(None, Duration::from_millis(50)).is_ok());
    }
}
