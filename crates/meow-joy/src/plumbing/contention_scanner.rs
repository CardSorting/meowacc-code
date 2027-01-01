// [LAYER: PLUMBING]
//! Pure, deterministic static analyzer for runtime contention, deadlock, saturation,
//! and raw-pointer ABA-leak vectors (`SEC-701..SEC-705`).
//! Hard Invariant: 0% I/O, zero unsafe, zero imports from domain/core/infrastructure/ui.

use crate::plumbing::secret_redactor::DeterministicSecretRedactor;
use crate::plumbing::security_scanner::{DiscoveredAssetKind, RawSecuritySignal};
use std::collections::HashMap;

fn is_comment_line(trimmed: &str) -> bool {
    trimmed.starts_with("//")
        || trimmed.starts_with('#')
        || trimmed.starts_with('*')
        || trimmed.starts_with("/*")
}

fn redacted_excerpt(line: &str) -> String {
    let redacted = DeterministicSecretRedactor::redact(line.trim());
    if redacted.len() > 140 {
        format!("{}...", &redacted[..137])
    } else {
        redacted
    }
}

fn push_capped(
    counts: &mut HashMap<&'static str, usize>,
    rule_id: &'static str,
    is_test: bool,
    sig: RawSecuritySignal,
    out: &mut Vec<RawSecuritySignal>,
) {
    let entry = counts.entry(rule_id).or_insert(0);
    if *entry >= 3 {
        return;
    }
    *entry += 1;
    let mut s = sig;
    if is_test {
        s.severity = "info".to_string();
        s.confidence = "low".to_string();
    }
    out.push(s);
}

/// Scans a single source file for runtime contention, deadlock, saturation, and ABA-leak patterns.
pub fn scan_contention_and_saturation_signals(
    rel_path: &str,
    lower_path: &str,
    content: &str,
    kind: DiscoveredAssetKind,
    is_test: bool,
    out: &mut Vec<RawSecuritySignal>,
) {
    if !matches!(
        kind,
        DiscoveredAssetKind::SourceCode | DiscoveredAssetKind::Script
    ) {
        return;
    }
    let is_js_ts = lower_path.ends_with(".ts")
        || lower_path.ends_with(".tsx")
        || lower_path.ends_with(".mts")
        || lower_path.ends_with(".js")
        || lower_path.ends_with(".mjs");
    let is_rust = lower_path.ends_with(".rs");
    if !is_js_ts && !is_rust {
        return;
    }

    let lines: Vec<&str> = content.lines().collect();
    let mut counts: HashMap<&'static str, usize> = HashMap::new();

    if is_js_ts {
        scan_js_ts_contention(rel_path, content, &lines, is_test, &mut counts, out);
    }
    if is_rust {
        scan_rust_contention(rel_path, content, &lines, is_test, &mut counts, out);
    }
}

struct JsScanCtx<'a> {
    rel_path: &'a str,
    lines: &'a [&'a str],
    is_test: bool,
    has_alarm_cache: bool,
    has_inflight_guard: bool,
}

fn check_sec_701_fetch(
    ctx: &JsScanCtx<'_>,
    idx: usize,
    trimmed: &str,
    counts: &mut HashMap<&'static str, usize>,
    out: &mut Vec<RawSecuritySignal>,
) {
    if !(trimmed.contains("stub.fetch(")
        || trimmed.contains("portHandle.fetch(")
        || trimmed.contains("container.fetch(")
        || trimmed.contains("doStub.fetch("))
    {
        return;
    }
    let win_start = idx.saturating_sub(5);
    let win_end = (idx + 15).min(ctx.lines.len());
    let window = ctx.lines[win_start..win_end].join("\n");
    let has_timeout = window.contains("AbortSignal.timeout")
        || window.contains("AbortController")
        || window.contains("signal:")
        || window.contains("signal,")
        || window.contains("Promise.race");
    if has_timeout {
        return;
    }
    push_capped(
        counts,
        "SEC-701",
        ctx.is_test,
        RawSecuritySignal {
            rule_id: "SEC-701".to_string(),
            category: "observability_and_resilience".to_string(),
            root_cause_class: "RuntimeDeadlockSaturation".to_string(),
            severity: "high".to_string(),
            confidence: "medium".to_string(),
            file: ctx.rel_path.to_string(),
            line: idx + 1,
            title: "Unbounded Worker/Durable Object RPC fetch without timeout signal".to_string(),
            message: "Worker/DO `fetch()` call lacks `AbortSignal.timeout(...)`, `AbortController`, or `Promise.race` deadline, risking hung isolate slots and cascading saturation.".to_string(),
            redacted_snippet: redacted_excerpt(trimmed),
            detection_limitation: "Static 20-line call-window heuristic; an outer caller wrapper may enforce a deadline.".to_string(),
            remediation_hint: "Pass `signal: AbortSignal.timeout(...)` or wrap the RPC call in a bounded caller-side deadline race.".to_string(),
        },
        out,
    );
}

fn check_sec_702_hotkey(
    ctx: &JsScanCtx<'_>,
    idx: usize,
    trimmed: &str,
    lower_t: &str,
    counts: &mut HashMap<&'static str, usize>,
    out: &mut Vec<RawSecuritySignal>,
) {
    let is_global_id = lower_t.contains("idfromname(\"global")
        || lower_t.contains("idfromname('global")
        || lower_t.contains("idfromname(`global");
    if !is_global_id || trimmed.contains("${") {
        return;
    }
    let win_start = idx.saturating_sub(3);
    let win_end = (idx + 4).min(ctx.lines.len());
    let window = ctx.lines[win_start..win_end]
        .join("\n")
        .to_ascii_lowercase();
    if window.contains("shard") {
        return;
    }
    push_capped(
        counts,
        "SEC-702",
        ctx.is_test,
        RawSecuritySignal {
            rule_id: "SEC-702".to_string(),
            category: "observability_and_resilience".to_string(),
            root_cause_class: "SingleActorHotKeyContention".to_string(),
            severity: "medium".to_string(),
            confidence: "medium".to_string(),
            file: ctx.rel_path.to_string(),
            line: idx + 1,
            title: "Unsharded global singleton Durable Object hot-key".to_string(),
            message: "Global singleton `idFromName(\"global...\")` routes all traffic through one single-threaded Durable Object SQLite queue, creating a contention bottleneck.".to_string(),
            redacted_snippet: redacted_excerpt(trimmed),
            detection_limitation: "Static literal check on `idFromName`; intentional low-QPS control-plane singletons may be acceptable.".to_string(),
            remediation_hint: "Shard hot-path rate-limit/coordination keys with an FNV-1a bucket suffix (e.g., `global-shard-${bucket % 16}`).".to_string(),
        },
        out,
    );
}

fn check_sec_703_alarm(
    ctx: &JsScanCtx<'_>,
    idx: usize,
    trimmed: &str,
    lower_t: &str,
    counts: &mut HashMap<&'static str, usize>,
    out: &mut Vec<RawSecuritySignal>,
) {
    if !lower_t.contains("storage.getalarm(") || ctx.has_alarm_cache {
        return;
    }
    push_capped(
        counts,
        "SEC-703",
        ctx.is_test,
        RawSecuritySignal {
            rule_id: "SEC-703".to_string(),
            category: "observability_and_resilience".to_string(),
            root_cause_class: "UncoalescedStorageRoundTrip".to_string(),
            severity: "medium".to_string(),
            confidence: "medium".to_string(),
            file: ctx.rel_path.to_string(),
            line: idx + 1,
            title: "Uncoalesced `storage.getAlarm()` without in-memory alarm state".to_string(),
            message: "Calling `storage.getAlarm()` without an in-memory cached alarm timestamp triggers extra Durable Object SQLite round-trips on hot requests.".to_string(),
            redacted_snippet: redacted_excerpt(trimmed),
            detection_limitation: "Static file-level check for alarm caching fields (`cachedAlarm`, `alarmScheduled`, `nextAlarmAt`, `alarmArmed`).".to_string(),
            remediation_hint: "Coalesce alarm scheduling in memory (`alarmArmed` / `nextAlarmAt`) and only call `setAlarm` when no future alarm is armed.".to_string(),
        },
        out,
    );
}

fn check_sec_705_inflight(
    ctx: &JsScanCtx<'_>,
    idx: usize,
    trimmed: &str,
    lower_t: &str,
    counts: &mut HashMap<&'static str, usize>,
    out: &mut Vec<RawSecuritySignal>,
) {
    if !((lower_t.contains("inflight") || lower_t.contains("in_flight"))
        && trimmed.contains("new Map")
        && !ctx.has_inflight_guard)
    {
        return;
    }
    push_capped(
        counts,
        "SEC-705",
        ctx.is_test,
        RawSecuritySignal {
            rule_id: "SEC-705".to_string(),
            category: "observability_and_resilience".to_string(),
            root_cause_class: "RuntimeDeadlockSaturation".to_string(),
            severity: "medium".to_string(),
            confidence: "medium".to_string(),
            file: ctx.rel_path.to_string(),
            line: idx + 1,
            title: "Single-flight `inFlight` Map without bounded deadline or saturation cap".to_string(),
            message: "Single-flight coalescing map lacks a timeout/deadline race or `maxInflight` saturation cap; a hung leader promise can stall all coalesced waiters indefinitely.".to_string(),
            redacted_snippet: redacted_excerpt(trimmed),
            detection_limitation: "Static file-level check for `AbortSignal.timeout`, `Promise.race`, `deadline`, or `maxInflight`.".to_string(),
            remediation_hint: "Bound coalesced waiters with a caller-side `Promise.race` deadline and enforce an explicit `MAX_INFLIGHT` saturation guard.".to_string(),
        },
        out,
    );
}

fn scan_js_ts_contention(
    rel_path: &str,
    content: &str,
    lines: &[&str],
    is_test: bool,
    counts: &mut HashMap<&'static str, usize>,
    out: &mut Vec<RawSecuritySignal>,
) {
    let ctx = JsScanCtx {
        rel_path,
        lines,
        is_test,
        has_alarm_cache: content.contains("cachedAlarm")
            || content.contains("alarmScheduled")
            || content.contains("nextAlarmAt")
            || content.contains("alarmArmed")
            || content.contains("hasAlarm")
            || content.contains("alarmSet"),
        has_inflight_guard: content.contains("AbortSignal.timeout")
            || content.contains("Promise.race")
            || content.contains("setTimeout")
            || content.contains("deadline")
            || content.contains("watchdog")
            || content.contains("maxInflight")
            || content.contains("MAX_INFLIGHT"),
    };

    for (idx, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || is_comment_line(trimmed) {
            continue;
        }
        let lower_t = trimmed.to_ascii_lowercase();
        check_sec_701_fetch(&ctx, idx, trimmed, counts, out);
        check_sec_702_hotkey(&ctx, idx, trimmed, &lower_t, counts, out);
        check_sec_703_alarm(&ctx, idx, trimmed, &lower_t, counts, out);
        check_sec_705_inflight(&ctx, idx, trimmed, &lower_t, counts, out);
    }
}

fn scan_rust_contention(
    rel_path: &str,
    content: &str,
    lines: &[&str],
    is_test: bool,
    counts: &mut HashMap<&'static str, usize>,
    out: &mut Vec<RawSecuritySignal>,
) {
    let has_ptr_cast = content.contains("Arc::as_ptr")
        || content.contains("Rc::as_ptr")
        || content.contains("Box::as_ptr")
        || content.contains("std::ptr::from_ref")
        || content.contains("as *const")
        || content.contains("as *mut");
    let has_weak_witness = content.contains("Weak<");
    let has_condvar = content.contains("Condvar");
    let has_wait_timeout = content.contains("wait_timeout");

    for (idx, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || is_comment_line(trimmed) {
            continue;
        }
        let line_no = idx + 1;

        if (trimmed.contains("HashMap<usize,") || trimmed.contains("BTreeMap<usize,"))
            && has_ptr_cast
            && !has_weak_witness
        {
            push_capped(
                counts,
                "SEC-704",
                is_test,
                RawSecuritySignal {
                    rule_id: "SEC-704".to_string(),
                    category: "observability_and_resilience".to_string(),
                    root_cause_class: "RawPointerRegistryAbaLeak".to_string(),
                    severity: "high".to_string(),
                    confidence: "medium".to_string(),
                    file: rel_path.to_string(),
                    line: line_no,
                    title: "Raw-pointer `usize` registry without `Weak<T>` ownership witness".to_string(),
                    message: "Keying a `HashMap<usize, ...>` by raw pointer address (`Arc::as_ptr(...) as usize`) without a `Weak<T>` witness risks ABA pointer reuse and leaked stale entries.".to_string(),
                    redacted_snippet: redacted_excerpt(trimmed),
                    detection_limitation: "Static file-level check for `usize`-keyed maps paired with pointer casts and missing `Weak<`.".to_string(),
                    remediation_hint: "Store a `Weak<T>` witness (or monotonic generation ID + `Drop` cleanup) and verify `Weak::strong_count` / `upgrade()` before reusing or evicting entries.".to_string(),
                },
                out,
            );
        }

        if has_condvar
            && trimmed.contains(".wait(")
            && !trimmed.contains("wait_timeout")
            && !has_wait_timeout
        {
            push_capped(
                counts,
                "SEC-705",
                is_test,
                RawSecuritySignal {
                    rule_id: "SEC-705".to_string(),
                    category: "observability_and_resilience".to_string(),
                    root_cause_class: "RuntimeDeadlockSaturation".to_string(),
                    severity: "medium".to_string(),
                    confidence: "medium".to_string(),
                    file: rel_path.to_string(),
                    line: line_no,
                    title: "Unbounded `Condvar::wait()` without `wait_timeout` deadline".to_string(),
                    message: "Calling `Condvar::wait()` without `wait_timeout` can block worker threads forever if the leader panics or stalls.".to_string(),
                    redacted_snippet: redacted_excerpt(trimmed),
                    detection_limitation: "Static file-level check for `Condvar` + `.wait(` without `wait_timeout`.".to_string(),
                    remediation_hint: "Replace `.wait(...)` with `.wait_timeout(...)` or `.wait_timeout_while(...)` and return an explicit timeout error on deadline expiry.".to_string(),
                },
                out,
            );
        }
    }
}
