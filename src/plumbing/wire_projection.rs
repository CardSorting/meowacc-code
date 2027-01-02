// [LAYER: PLUMBING]
//! Zero-loss LLM wire projection, ANSI/progress-bar scrubbing, and runtime envelope stripping
//! (`PLUMBING` leaf — zero upward imports, zero I/O, bounded linear scans).

use crate::plumbing::cua_context_budget::{is_cua_wire_tool, project_cua_tool_output_for_wire};
use crate::plumbing::text_tokens::{canonical_tool_name, safe_utf8_prefix};
use serde_json::{Map, Value};
use std::path::Path;

const RUNTIME_XML_TAGS: &[&str] = &[
    "workspace_context",
    "context_update",
    "upstream_handoff",
    "system_note",
];

const RUNTIME_BRACKET_PREFIXES: &[&str] = &[
    "[PROJECT CONTEXT BRIDGE:",
    "[WORKSPACE BLACKBOARD",
    "[CUA SESSION BRIDGE",
    "[PEER WORKSPACE AWARENESS",
    "[CONTEXT ARCHIVE:",
    "[AUTO-ROLL",
    "[PHASE ANCHOR",
    "[CUA FINALITY COMPACTION ANCHOR]",
    "[IMMUTABLE MISSION GOAL",
];

/// Strips runtime-injected XML envelopes (`<workspace_context>`, `<context_update>`,
/// `<upstream_handoff>`, `<system_note>`) and trailing runtime bridge blocks from a `Role::User`
/// message so adaptive reasoning and model routing inspect ONLY the user's real task intent.
pub fn strip_runtime_envelopes(input: &str) -> String {
    let mut text = input.to_string();
    for tag in RUNTIME_XML_TAGS {
        let open_prefix = format!("<{tag}");
        let close_tag = format!("</{tag}>");
        loop {
            let Some(start) = text.find(&open_prefix) else {
                break;
            };
            let after_open = start + open_prefix.len();
            let valid_open = text
                .as_bytes()
                .get(after_open)
                .is_some_and(|&b| b == b'>' || b == b' ' || b == b'\n' || b == b'\t');
            if !valid_open {
                break;
            }
            if let Some(rel_end) = text[after_open..].find(&close_tag) {
                let end = after_open + rel_end + close_tag.len();
                text.replace_range(start..end, "");
            } else {
                // Unclosed runtime envelope at head/tail: drop through end of string.
                text.truncate(start);
                break;
            }
        }
    }
    // Strip trailing runtime-appended bracket sections (e.g., `\n\n[WORKSPACE BLACKBOARD...`).
    for prefix in RUNTIME_BRACKET_PREFIXES {
        let needle = format!("\n\n{prefix}");
        if let Some(idx) = text.find(&needle) {
            text.truncate(idx);
        }
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        input.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

/// Returns `true` for ultra-short, single-line pure conversational / greeting / acknowledgment
/// prompts (zero code paths, fences, error cues, or engineering verbs) that should use `"low"`
/// reasoning effort instead of burning `"medium"`/`"high"` thinking tokens.
pub fn is_lightweight_conversational_prompt(clean_prompt: &str) -> bool {
    let trimmed = clean_prompt.trim();
    if trimmed.is_empty() || trimmed.len() > 96 || trimmed.contains('\n') || trimmed.contains("```") {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    let stripped = low.trim_matches(|c: char| !c.is_ascii_alphanumeric() && !c.is_whitespace());
    if matches!(
        stripped,
        "hi" | "hello"
            | "hey"
            | "yo"
            | "sup"
            | "ping"
            | "test"
            | "thanks"
            | "thank you"
            | "thx"
            | "ty"
            | "ok"
            | "okay"
            | "k"
            | "kk"
            | "got it"
            | "sounds good"
            | "cool"
            | "nice"
            | "great"
            | "awesome"
            | "yes"
            | "no"
            | "yep"
            | "nope"
            | "sure"
            | "bye"
            | "goodbye"
            | "good morning"
            | "good afternoon"
            | "good evening"
            | "who are you"
            | "what can you do"
            | "help"
            | "status"
    ) {
        return true;
    }
    false
}

/// Projects `bot_coordinate`'s 149-parameter schema down to ONLY the actions & parameters
/// applicable to `bot_owner_id`, slashing per-round schema overhead by 65–91% for Specialist,
/// PM, Arbiter, CEO, and Looping-Engineer bots while keeping full argument validation intact.
pub fn project_bot_coordinate_schema_for_bot(bot_owner_id: &str, schema: &Value) -> Value {
    let id = bot_owner_id.trim().to_ascii_lowercase();
    if id.is_empty() || id == "studio-main" || id == "default" {
        return schema.clone();
    }
    const COMMON_PARAMS: &[&str] = &[
        "action", "files", "ttlMs", "category", "title", "summary", "targetBotId", "prompt",
        "lane", "priority", "jobId", "dependsOnJobIds", "column", "botId", "text", "tokenBudget",
        "batchId", "query", "maxBatches", "maxBytes", "detail", "suggestedAction", "gateKind",
        "missionId", "role", "skills", "reason",
    ];
    let (action_hint, extra_params): (&str, &[&str]) = if id == "ceo-parent" {
        (
            "executive_status|executive_audit|ceo_inspect_directives|ceo_deliberate|issue_executive_order|amend_executive_order|issue_commission|amend_commission|issue_mandate|ceo_review_operational_plan|submit_executive_assessment|hire_bot|handoff_job|kanban_status|read_blackboard|phase_status|arbiter_status|docs_brief|compress_context|pool_status|pool_query|pool_retrieve|pool_sweep|raise_escalation",
            &[
                "name", "tier", "allowGui", "allPools", "orderId", "commissionId", "commissionIds",
                "mandateId", "mandateDigest", "planId", "weight", "decision", "disposition",
                "executivePriority", "inspectedEpoch", "intendedOutcome", "governingDirectionSummary",
                "delegationScope", "affectedZones", "existingDirectivesSufficient", "conflictsOrGaps",
                "newDirectionNeeded", "authorityAndConstraints", "citedDirectiveIds", "missionAndOutcome",
                "strategicObjectives", "institutionalRequirements", "authorityAndResponsibilities",
                "constraints", "prohibitions", "requiredDeliverables", "reportingAndEscalation",
                "completionConditions", "scopeDomains", "supersedesId", "operationalResponsibilities",
                "requiredMethodologies", "qualityStandards", "technicalRequirements",
                "verificationObligations", "authorityBoundaries", "failureHandling",
                "reportingExpectations", "justification", "deliberationId", "requiresPmPlanApproval",
                "approve", "feedback", "unresolvedRisks", "deviations", "continuityNotes",
                "resultingAmendmentIds", "founderWaiverNote", "executiveCriteria", "criterionEvaluations",
                "standing", "cadence", "acceptanceCriteria",
            ],
        )
    } else if id == "project-manager" || id.ends_with("-lead") {
        (
            "pm_handoff|pm_codify_law|pm_submit_operational_plan|plan_phases|phase_status|update_milestone|verify_phase_gate|update_scope|ledger_status|hire_bot|handoff_job|kanban_status|move_card|claim_files|release_files|post_contract|resolve_contract|read_blackboard|mark_docs_synced|docs_brief|compress_context|pool_status|pool_query|pool_retrieve|pool_sweep|raise_escalation",
            &[
                "phaseId", "milestoneId", "phases", "autoRoll", "status", "passed", "evidence",
                "lawId", "lawText", "orderId", "commissionId", "mandateId", "mandateDigest",
                "dependencies", "assumptions", "risks", "escalations", "preservedCriteriaIds",
                "preservedConstraintIds", "workstreams", "restatedObjective", "nonGoals",
                "acceptanceCriteria", "maxContextTokens", "handoffId", "delegationDepth",
                "name", "tier", "allowGui", "allPools",
            ],
        )
    } else if id == "arbiter" {
        (
            "arbiter_status|arbiter_triangulation_brief|arbiter_run_preflight|arbiter_signoff|arbiter_request_remediation|dr_status|dr_snapshot|dr_scrub|dr_recover|dr_containment|rewind_status|rewind_checkpoint|rewind_restore|rewind_undo|rewind_redo|rewind_prune|cas_snapshot|cas_diff|cas_restore|cas_prune|ledger_audit|firewall_audit|firewall_freeze_bot|governor_status|governor_sweep|read_blackboard|kanban_status|docs_brief|pool_status|pool_query|pool_retrieve|pool_sweep|raise_escalation",
            &[
                "evidence", "evidenceItems", "slot", "verdict", "verificationLevel",
                "coverageStatement", "coverageGaps", "meowJoyClean", "dogfoodQaPassed",
                "pressureCookerApplied", "ceoPmAligned", "findingsRemediated", "findings",
                "requiredActions", "sourcePath", "snapshotKey", "snapshotId", "baseSnapshotId",
                "targetSnapshotId", "checkpointId", "label", "force", "safeMode",
                "disableCompression", "disableSharding", "maxAgeMs", "maxCheckpoints",
                "keepMinSnapshots", "allPools",
            ],
        )
    } else if id == "looping-engineer" {
        (
            "looping_status|looping_audit_gen3|looping_run_diagnostics|looping_create_workstream|looping_record_finding|looping_dispose_finding|looping_document_residual|looping_propose_cycle|looping_verify_cycle|looping_request_independent_verification|looping_evaluate_convergence|looping_reopen|looping_kb_record|looping_kb_search|claim_files|release_files|post_contract|resolve_contract|read_blackboard|mark_docs_synced|docs_brief|compress_context|pool_status|pool_query|pool_retrieve|raise_escalation",
            &[
                "workstreamId", "objective", "findingId", "severity", "evidenceLevel",
                "disposition", "limitation", "trigger", "kind", "reviewerId", "receipts",
                "measuredImprovement", "netLinesAdded", "newModulesAdded",
                "complexityJustification", "proposedPatch", "residualRisks", "evidence",
            ],
        )
    } else {
        (
            "claim_files|release_files|post_contract|resolve_contract|read_blackboard|handoff_job|kanban_status|move_card|mark_docs_synced|docs_brief|compress_context|pool_status|pool_query|pool_retrieve|raise_escalation",
            &[],
        )
    };

    let mut cloned = schema.clone();
    if let Some(props) = cloned
        .pointer_mut("/function/parameters/properties")
        .and_then(Value::as_object_mut)
    {
        props.retain(|k, _| {
            COMMON_PARAMS.contains(&k.as_str()) || extra_params.contains(&k.as_str())
        });
        if let Some(act) = props.get_mut("action").and_then(Value::as_object_mut) {
            act.insert("description".to_string(), Value::String(action_hint.to_string()));
        }
    }
    cloned
}

/// Strips ANSI CSI/OSC terminal escape codes and collapses `\r` progress-bar overwrites
/// (e.g. `cargo`, `npm`, `pytest`, `curl` spinners) while preserving all real `\n` lines.
pub fn strip_ansi_and_carriage_progress(input: &str) -> String {
    if !input.contains('\x1b') && !input.contains('\r') {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let mut no_ansi = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            if i + 1 < bytes.len() {
                match bytes[i + 1] {
                    // CSI: ESC [ ... final byte 0x40..=0x7E
                    b'[' => {
                        i += 2;
                        while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                            i += 1;
                        }
                        if i < bytes.len() {
                            i += 1;
                        }
                        continue;
                    }
                    // OSC: ESC ] ... BEL (0x07) or ST (ESC \)
                    b']' => {
                        i += 2;
                        while i < bytes.len() {
                            if bytes[i] == 0x07 {
                                i += 1;
                                break;
                            }
                            if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                                i += 2;
                                break;
                            }
                            i += 1;
                        }
                        continue;
                    }
                    // 2-byte ESC sequence
                    _ => {
                        i += 2;
                        continue;
                    }
                }
            }
            i += 1;
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        no_ansi.push(ch);
        i += ch.len_utf8();
    }
    if !no_ansi.contains('\r') {
        return no_ansi;
    }
    let mut out = String::with_capacity(no_ansi.len());
    for (idx, raw_line) in no_ansi.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if let Some((_, last_seg)) = line.rsplit_once('\r') {
            out.push_str(last_seg);
        } else {
            out.push_str(line);
        }
    }
    out
}

fn relativize_path_str(raw: &str, ws_prefix: Option<&str>) -> String {
    let norm = raw.replace('\\', "/");
    if let Some(prefix) = ws_prefix {
        if let Some(rest) = norm.strip_prefix(prefix) {
            let clean = rest.trim_start_matches('/');
            return if clean.is_empty() {
                ".".to_string()
            } else {
                clean.to_string()
            };
        }
    }
    norm.strip_prefix("./").unwrap_or(&norm).to_string()
}

fn format_compact_byte_size(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1}MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1_024 {
        format!("{}KB", (bytes + 512) / 1_024)
    } else {
        format!("{bytes}B")
    }
}

/// Projects tool execution output into a dense, zero-loss LLM wire payload without modifying
/// `ToolExecutionRecord.output` (preserving full telemetry for UI streaming, receipts, and tests).
pub fn project_coding_tool_output_for_wire(
    tool_name: &str,
    raw: &Value,
    workspace_root: Option<&Path>,
) -> Value {
    if is_cua_wire_tool(tool_name) {
        return project_cua_tool_output_for_wire(tool_name, raw);
    }
    let Some(obj) = raw.as_object() else {
        return raw.clone();
    };
    let ws_prefix_owned = workspace_root.map(|p| {
        let s = p.to_string_lossy().replace('\\', "/");
        s.trim_end_matches('/').to_string()
    });
    let ws_prefix = ws_prefix_owned.as_deref();

    let mut t: Map<String, Value> = obj.clone();
    // Strip UI-only diff & duplicate absolute path when relativePath is already present.
    if t.contains_key("relativePath") {
        t.remove("diff");
        t.remove("path");
    } else if let Some(p) = t.get("path").and_then(Value::as_str) {
        let rel = relativize_path_str(p, ws_prefix);
        if rel != p {
            t.insert("path".to_string(), Value::String(rel));
        }
    }

    // Strip nominal default-false / internal cache telemetry fields.
    for key in ["diffTruncated", "autoHealed", "truncated", "timedOut", "timed_out"] {
        if t.get(key) == Some(&Value::Bool(false)) {
            t.remove(key);
        }
    }
    if t.get("escapeDriftCorrected") == Some(&Value::Null) {
        t.remove("escapeDriftCorrected");
    }
    if t.get("confidence").and_then(Value::as_f64) == Some(1.0) {
        t.remove("confidence");
    }
    t.remove("servedFromMemory");
    if t.get("success") == Some(&Value::Bool(true)) && t.len() > 1 {
        t.remove("success");
    }

    let canon = canonical_tool_name(tool_name);
    match canon {
        "view_file" => {
            if t.get("unchangedSincePriorRead") == Some(&Value::Bool(true)) {
                if let Some(c) = t.get("content").and_then(Value::as_str) {
                    if c.len() > 1_200 {
                        let s = t.get("startLine").and_then(Value::as_u64).unwrap_or(1);
                        let e = t.get("endLine").and_then(Value::as_u64).unwrap_or(s);
                        t.insert(
                            "content".to_string(),
                            Value::String(format!(
                                "[unchanged since prior read in this turn; reuse lines {s}..{e} already in context]"
                            )),
                        );
                    }
                }
            }
        }
        "run_command" => {
            for key in [
                "paddedRoom",
                "sandboxBackend",
                "containerId",
                "isolationTier",
                "mountMode",
                "egressPolicy",
                "sandboxed",
            ] {
                t.remove(key);
            }
            for stream_key in ["stdout", "stderr"] {
                if let Some(s) = t.get(stream_key).and_then(Value::as_str) {
                    let cleaned = strip_ansi_and_carriage_progress(s);
                    if cleaned != s {
                        t.insert(stream_key.to_string(), Value::String(cleaned));
                    }
                }
            }
            let stderr_empty = t
                .get("stderr")
                .and_then(Value::as_str)
                .is_some_and(|s| s.trim().is_empty());
            if stderr_empty {
                t.remove("stderr");
            }
            if t.get("stdout")
                .and_then(Value::as_str)
                .is_some_and(|s| s.is_empty())
                && t.contains_key("stderr")
            {
                t.remove("stdout");
            }
            if t.get("exitCode").and_then(Value::as_i64) == Some(0) && !t.contains_key("stderr") {
                t.remove("exitCode");
            }
        }
        "list_dir" => {
            if let Some(entries) = t.get("entries").and_then(Value::as_array) {
                let compact: Vec<Value> = entries
                    .iter()
                    .filter_map(|e| {
                        let name = e.get("name").and_then(Value::as_str)?;
                        let is_dir = e.get("isDir").and_then(Value::as_bool).unwrap_or(false);
                        if is_dir {
                            Some(Value::String(format!("{name}/")))
                        } else {
                            let sz = e.get("size").and_then(Value::as_u64).unwrap_or(0);
                            Some(Value::String(format!(
                                "{name} ({})",
                                format_compact_byte_size(sz)
                            )))
                        }
                    })
                    .collect();
                if compact.len() == entries.len() {
                    if t.get("totalSeen").and_then(Value::as_u64) == Some(entries.len() as u64) {
                        t.remove("totalSeen");
                    }
                    t.insert("entries".to_string(), Value::Array(compact));
                }
            }
        }
        "grep_search" => {
            if let Some(matches) = t.get("matches").and_then(Value::as_array) {
                let compact: Vec<Value> = matches
                    .iter()
                    .filter_map(|m| {
                        let file = m
                            .get("file")
                            .or_else(|| m.get("path"))
                            .and_then(Value::as_str)?;
                        let rel = relativize_path_str(file, ws_prefix);
                        let line_no = m.get("line").and_then(Value::as_u64).unwrap_or(0);
                        let snippet = m
                            .get("content")
                            .or_else(|| m.get("text"))
                            .or_else(|| m.get("snippet"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim();
                        let bounded = if snippet.len() > 200 {
                            format!("{}...", safe_utf8_prefix(snippet, 197))
                        } else {
                            snippet.to_string()
                        };
                        Some(Value::String(format!("{rel}:{line_no}: {bounded}")))
                    })
                    .collect();
                if compact.len() == matches.len() {
                    t.insert("matches".to_string(), Value::Array(compact));
                }
            }
        }
        "search_symbols" => {
            if let Some(symbols) = t.get("symbols").and_then(Value::as_array) {
                let compact: Vec<Value> = symbols
                    .iter()
                    .filter_map(|s| {
                        let name = s.get("name").and_then(Value::as_str)?;
                        let kind = s.get("kind").and_then(Value::as_str).unwrap_or("sym");
                        let file = s
                            .get("file")
                            .or_else(|| s.get("path"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let rel = relativize_path_str(file, ws_prefix);
                        let line_no = s.get("line").and_then(Value::as_u64).unwrap_or(0);
                        Some(Value::String(format!("{rel}:{line_no} {kind} {name}")))
                    })
                    .collect();
                if compact.len() == symbols.len() {
                    t.insert("symbols".to_string(), Value::Array(compact));
                }
            }
        }
        "find_files" => {
            if let Some(files) = t.get("files").and_then(Value::as_array) {
                let compact: Vec<Value> = files
                    .iter()
                    .filter_map(|f| f.as_str().map(|s| Value::String(relativize_path_str(s, ws_prefix))))
                    .collect();
                if compact.len() == files.len() {
                    t.insert("files".to_string(), Value::Array(compact));
                }
            }
        }
        "execute_tools" => {
            for k in ["waveCount", "coalescedCount", "maxConcurrentObserved"] {
                t.remove(k);
            }
            if t.get("haltedEarly") == Some(&Value::Bool(false)) {
                t.remove("haltedEarly");
            }
            if let Some(steps) = t.get("steps").and_then(Value::as_array) {
                let projected: Vec<Value> = steps
                    .iter()
                    .map(|st| {
                        let Some(sobj) = st.as_object() else {
                            return st.clone();
                        };
                        let mut s = sobj.clone();
                        let st_tool = s.get("tool").and_then(Value::as_str).unwrap_or("").to_string();
                        if let Some(raw_out) = s.get("output").cloned() {
                            let parsed_out = match raw_out {
                                Value::String(ref txt)
                                    if (txt.starts_with('{') || txt.starts_with('['))
                                        && s.get("spillId").is_none_or(Value::is_null) =>
                                {
                                    serde_json::from_str::<Value>(txt).unwrap_or(raw_out)
                                }
                                other => other,
                            };
                            let wire_step = project_coding_tool_output_for_wire(
                                &st_tool,
                                &parsed_out,
                                workspace_root,
                            );
                            s.insert("output".to_string(), wire_step);
                        }
                        if s.get("denied") == Some(&Value::Bool(false)) {
                            s.remove("denied");
                        }
                        if s.get("error") == Some(&Value::Null) {
                            s.remove("error");
                        }
                        if s.get("spillId") == Some(&Value::Null) {
                            s.remove("spillId");
                        }
                        s.remove("durationMs");
                        s.remove("sandboxed");
                        if s.get("exitCode").and_then(Value::as_i64) == Some(0) {
                            s.remove("exitCode");
                        }
                        Value::Object(s)
                    })
                    .collect();
                t.insert("steps".to_string(), Value::Array(projected));
            }
        }
        _ => {}
    }

    Value::Object(t)
}

/// Pure leaf helper building a line- and char-bounded preview of a multiline text payload
/// (e.g. `view_file.content` or `run_command.stdout`) while returning the full unescaped
/// lines for archival into the `ToolOutputGovernor` spill vault.
pub fn build_multiline_text_spill_preview(
    redacted_text: &str,
    spill_id: &str,
    max_lines: usize,
    max_chars: usize,
) -> Option<(String, Vec<String>)> {
    let raw_lines: Vec<&str> = redacted_text.lines().collect();
    if raw_lines.len() <= max_lines && redacted_text.len() <= max_chars {
        return None;
    }
    let owned: Vec<String> = raw_lines.iter().map(|s| (*s).to_string()).collect();
    let head_n = (max_lines * 3 / 5).max(20).min(raw_lines.len());
    let tail_n = (max_lines / 5)
        .max(10)
        .min(raw_lines.len().saturating_sub(head_n));
    let omitted = raw_lines.len().saturating_sub(head_n + tail_n);
    let notice = format!(
        "... [{omitted} lines omitted; retrieve_spill_content(spillId='{spill_id}', startLine={}, endLine={})]",
        head_n + 1,
        (head_n + 150).min(raw_lines.len())
    );
    let mut preview = if raw_lines.len() <= 1 {
        let keep = max_chars.saturating_sub(notice.len() + 2);
        format!("{}\n{notice}", safe_utf8_prefix(redacted_text, keep))
    } else {
        let mut parts = Vec::with_capacity(head_n + tail_n + 1);
        parts.extend_from_slice(&raw_lines[..head_n]);
        parts.push(notice.as_str());
        if tail_n > 0 {
            parts.extend_from_slice(&raw_lines[raw_lines.len() - tail_n..]);
        }
        parts.join("\n")
    };
    if preview.len() > max_chars {
        let keep = max_chars.saturating_sub(notice.len() + 1);
        preview = format!("{}\n{notice}", safe_utf8_prefix(&preview, keep));
    }
    Some((preview, owned))
}

/// Pure leaf helper capping oversized JSON array fields (`matches`, `entries`, `files`, `symbols`)
/// on exact element boundaries while returning all redacted elements for spill vault pagination.
pub fn build_array_spill_preview<F>(
    arr: &[Value],
    max_items: usize,
    max_chars: usize,
    redact: F,
) -> Option<(Vec<Value>, usize, Vec<String>)>
where
    F: Fn(&str) -> String,
{
    let est_len = serde_json::to_string(arr).map(|s| s.len()).unwrap_or(0);
    if arr.len() <= max_items && est_len <= max_chars {
        return None;
    }
    let owned: Vec<String> = arr
        .iter()
        .map(|v| match v.as_str() {
            Some(s) => redact(s),
            None => redact(&serde_json::to_string(v).unwrap_or_default()),
        })
        .collect();
    let mut kept = Vec::new();
    let mut used = 0usize;
    for item in arr.iter().take(max_items) {
        let sz = serde_json::to_string(item).map(|s| s.len() + 2).unwrap_or(16);
        if !kept.is_empty() && used + sz > max_chars {
            break;
        }
        used += sz;
        kept.push(item.clone());
    }
    let omitted = arr.len().saturating_sub(kept.len());
    Some((kept, omitted, owned))
}
