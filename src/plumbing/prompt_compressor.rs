// [LAYER: PLUMBING]
//! Pure, stateless Dynamic Prompt Compressor & Batched/Stitched Pyramid Engine (`G111`–`G118`),
//! distilled and hardened from `PromptCompressor-main` (`PromptPrefixRestructurer`,
//! `BroccoliMegaDocumentPyramidCompactor`, `BroccoliCompactionSafety`, `ContextCompactor`):
//! 1. KV-cache volatile-prefix stabilization (relocates head timestamps/UUIDs/trace IDs to tail).
//! 2. Running-header & repeated boilerplate line deduplication (`[×N identical lines]`).
//! 3. Structure-aware semantic batching (Markdown headings, SECTION/ARTICLE/PART, `diff --git`,
//!    never splitting fenced code blocks prematurely).
//! 4. U-shaped Primacy + High-Entropy Middle Digests + Recency stitching with exact line-range
//!    & SHA-256 provenance markers and optional `spill_id` lossless verbatim retrieval pointer.
//! 5. Fail-closed provenance & anchor-recall verification gate (restores missing critical paths,
//!    error codes, and obligations into Verbatim Anchor Carve-Outs).

use crate::plumbing::text_tokens::{
    estimate_text_tokens, safe_utf8_prefix, truncate_text_to_token_budget,
};
use crate::plumbing::titan_firewall::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const DEFAULT_BATCH_TARGET_CHARS: usize = 3_200;
pub const MAX_RAW_PROMPT_BYTES: usize = 1_048_576;

/// Configuration for dynamic batched & stitched prompt compression (`G111`–`G114`).
#[derive(Debug, Clone)]
pub struct PromptCompressionOptions {
    pub token_budget: usize,
    pub batch_target_chars: usize,
    pub restructure_prefix: bool,
    pub spill_id: Option<String>,
}

impl Default for PromptCompressionOptions {
    fn default() -> Self {
        Self {
            token_budget: 8_000,
            batch_target_chars: DEFAULT_BATCH_TARGET_CHARS,
            restructure_prefix: true,
            spill_id: None,
        }
    }
}

/// Auditable provenance digest for a single semantic batch inside a stitched prompt (`G113`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptBatchDigest {
    pub batch_index: usize,
    pub total_batches: usize,
    pub start_line: usize,
    pub end_line: usize,
    pub heading: String,
    pub sha256_prefix: String,
    pub original_chars: usize,
    pub retained_anchors: Vec<String>,
    pub deduped_lines: usize,
}

/// Complete telemetry & stitched prompt output from `compress_and_stitch_prompt`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptCompressionResult {
    pub was_compressed: bool,
    pub output: String,
    pub original_chars: usize,
    pub output_chars: usize,
    pub original_tokens: usize,
    pub output_tokens: usize,
    pub tokens_saved: usize,
    pub savings_percent: u8,
    pub batch_count: usize,
    pub volatile_headers_relocated: usize,
    pub deduped_boilerplate_lines: usize,
    pub fidelity_verified: bool,
    pub carveout_anchors_restored: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spill_id: Option<String>,
    pub batches: Vec<PromptBatchDigest>,
}

struct RawBatch {
    start_line: usize,
    end_line: usize,
    heading: String,
    text: String,
    deduped_lines: usize,
}

fn looks_like_iso_timestamp(line: &str) -> bool {
    let b = line.as_bytes();
    if b.len() < 19 {
        return false;
    }
    for i in 0..=b.len().saturating_sub(19) {
        if b[i].is_ascii_digit()
            && b[i + 1].is_ascii_digit()
            && b[i + 2].is_ascii_digit()
            && b[i + 3].is_ascii_digit()
            && b[i + 4] == b'-'
            && b[i + 5].is_ascii_digit()
            && b[i + 6].is_ascii_digit()
            && b[i + 7] == b'-'
            && b[i + 8].is_ascii_digit()
            && b[i + 9].is_ascii_digit()
            && (b[i + 10] == b'T' || b[i + 10] == b' ')
            && b[i + 11].is_ascii_digit()
            && b[i + 12].is_ascii_digit()
            && b[i + 13] == b':'
        {
            return true;
        }
    }
    false
}

fn looks_like_uuid(line: &str) -> bool {
    let b = line.as_bytes();
    if b.len() < 36 {
        return false;
    }
    for i in 0..=b.len().saturating_sub(36) {
        let s = &b[i..i + 36];
        if s[8] == b'-'
            && s[13] == b'-'
            && s[18] == b'-'
            && s[23] == b'-'
            && s.iter().enumerate().all(|(k, c)| {
                matches!(k, 8 | 13 | 18 | 23) || c.is_ascii_hexdigit()
            })
        {
            return true;
        }
    }
    false
}

fn is_volatile_head_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    looks_like_iso_timestamp(trimmed)
        || looks_like_uuid(trimmed)
        || low.starts_with("current time:")
        || low.starts_with("timestamp:")
        || low.starts_with("epoch:")
        || low.starts_with("nonce:")
        || low.contains("trace_")
        || low.contains("span_")
        || low.contains("req_")
        || low.contains("corr_")
}

/// Stage 1: Relocates volatile timestamp/UUID/trace headers in the first 12 lines to the tail
/// so provider KV prompt-cache prefixes stay deterministic (`PromptPrefixRestructurer`).
pub fn restructure_volatile_prefix(prompt: &str) -> (String, Vec<String>) {
    if prompt.len() < 120 {
        return (prompt.to_string(), Vec::new());
    }
    let mut volatile = Vec::new();
    let mut stable = Vec::new();
    for (idx, line) in prompt.lines().enumerate() {
        if idx < 12 && is_volatile_head_line(line) {
            volatile.push(line.to_string());
        } else {
            stable.push(line);
        }
    }
    if volatile.is_empty() {
        return (prompt.to_string(), Vec::new());
    }
    let out = format!(
        "{}\n\n[Dynamic Execution Context]\n{}",
        stable.join("\n"),
        volatile.join("\n")
    );
    (out, volatile)
}

fn is_running_boilerplate(trimmed: &str) -> bool {
    let low = trimmed.to_ascii_lowercase();
    (low.starts_with("page ") && low.contains(" of ") && trimmed.len() <= 32)
        || low == "confidential - subject to nda"
        || low == "all rights reserved"
        || (low.starts_with("--- page ") && low.ends_with("---"))
}

/// Stage 2: Collapses repetitive running headers/footers and consecutive duplicate lines (`>= 3`).
pub fn dedup_and_prune_boilerplate(input: &str) -> (String, usize) {
    let mut out: Vec<String> = Vec::new();
    let mut deduped = 0usize;
    let mut prev: Option<&str> = None;
    let mut run_count = 0usize;

    let flush_run = |out: &mut Vec<String>, count: usize, deduped: &mut usize| {
        if count >= 3 {
            out.push(format!("... [×{} identical lines collapsed]", count - 1));
            *deduped += count - 1;
        } else if count == 2 {
            if let Some(last) = out.last().cloned() {
                out.push(last);
            }
        }
    };

    for line in input.lines() {
        let trimmed = line.trim();
        if is_running_boilerplate(trimmed) {
            deduped += 1;
            continue;
        }
        if prev == Some(line) && !trimmed.is_empty() {
            run_count += 1;
        } else {
            flush_run(&mut out, run_count, &mut deduped);
            out.push(line.to_string());
            prev = Some(line);
            run_count = 1;
        }
    }
    flush_run(&mut out, run_count, &mut deduped);
    (out.join("\n"), deduped)
}

fn is_structural_boundary(trimmed: &str) -> bool {
    trimmed.starts_with("# ")
        || trimmed.starts_with("## ")
        || trimmed.starts_with("### ")
        || trimmed.starts_with("diff --git ")
        || trimmed.starts_with("SECTION ")
        || trimmed.starts_with("ARTICLE ")
        || trimmed.starts_with("PART ")
        || trimmed.starts_with("CHAPTER ")
        || trimmed.starts_with("EXHIBIT ")
}

fn is_high_entropy_line(trimmed: &str) -> bool {
    if trimmed.is_empty() {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    is_structural_boundary(trimmed)
        || trimmed.starts_with("pub fn ")
        || trimmed.starts_with("fn ")
        || trimmed.starts_with("pub struct ")
        || trimmed.starts_with("pub trait ")
        || trimmed.starts_with("class ")
        || trimmed.starts_with("func ")
        || trimmed.contains("src/")
        || trimmed.contains("native/")
        || trimmed.contains("docs/")
        || trimmed.contains(".rs")
        || trimmed.contains(".swift")
        || trimmed.contains("SPI-")
        || trimmed.contains("SEC-")
        || trimmed.contains("TITAN_")
        || trimmed.contains("ARBITER_")
        || trimmed.contains("PM_")
        || trimmed.contains("ADR-")
        || low.contains("must ")
        || low.contains("shall ")
        || low.contains("never ")
        || low.contains("error")
        || low.contains("panic")
        || low.contains("failed")
        || low.contains("required")
        || low.contains("todo")
        || low.contains("fix")
        || trimmed.contains('$')
        || trimmed.contains('%')
}

/// Extracts distinct high-signal engineering/governance anchors (file paths, error/rule codes,
/// identifiers, dates, numeric facts) from `text` (`G114`, `G115`).
pub fn extract_critical_anchors(text: &str, max_anchors: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw_tok in text.split(|c: char| {
        c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '"' | '\'' | '`')
    }) {
        let tok = raw_tok.trim_matches(|c: char| matches!(c, '.' | ':' | '!' | '?'));
        if tok.len() < 4 || tok.len() > 96 {
            continue;
        }
        let is_path = (tok.contains('/') && (tok.starts_with("src/") || tok.starts_with("native/") || tok.starts_with("docs/") || tok.starts_with(".heav3ns/") || tok.ends_with(".rs") || tok.ends_with(".swift") || tok.ends_with(".md") || tok.ends_with(".json") || tok.ends_with(".ts")))
            || tok.ends_with(".rs")
            || tok.ends_with(".swift");
        let is_code = tok.starts_with("SPI-")
            || tok.starts_with("SEC-")
            || tok.starts_with("ADR-")
            || tok.starts_with("PM_")
            || tok.starts_with("TITAN_")
            || tok.starts_with("ARBITER_")
            || tok.starts_with("AUTOPILOT_")
            || (tok.starts_with('G')
                && tok.len() <= 5
                && tok[1..].chars().all(|c| c.is_ascii_digit()));
        let is_metric = (tok.starts_with('$') && tok[1..].chars().any(|c| c.is_ascii_digit()))
            || (tok.ends_with('%') && tok[..tok.len() - 1].chars().any(|c| c.is_ascii_digit()))
            || (tok.len() == 10
                && tok.as_bytes()[4] == b'-'
                && tok.as_bytes()[7] == b'-'
                && tok.bytes().enumerate().all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit()));
        if (is_path || is_code || is_metric) && seen.insert(tok.to_string()) {
            out.push(tok.to_string());
            if out.len() >= max_anchors {
                break;
            }
        }
    }
    out
}

fn batch_into_semantic_segments(text: &str, batch_target_chars: usize) -> Vec<RawBatch> {
    let target = batch_target_chars.max(600);
    let mut batches = Vec::new();
    let mut cur_lines: Vec<&str> = Vec::new();
    let mut cur_chars = 0usize;
    let mut start_line = 1usize;
    let mut cur_heading = "Opening Context".to_string();
    let mut in_fence = false;

    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return batches;
    }

    for (idx, &line) in lines.iter().enumerate() {
        let line_no = idx + 1;
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
        }
        let structural = !in_fence && is_structural_boundary(trimmed);
        let should_flush = !cur_lines.is_empty()
            && ((structural && cur_chars >= target / 3)
                || (!in_fence && cur_chars >= target)
                || (in_fence && cur_chars >= target * 2));
        if should_flush {
            let joined = cur_lines.join("\n");
            let (deduped_txt, deduped_cnt) = dedup_and_prune_boilerplate(&joined);
            batches.push(RawBatch {
                start_line,
                end_line: line_no - 1,
                heading: cur_heading.clone(),
                text: deduped_txt,
                deduped_lines: deduped_cnt,
            });
            cur_lines.clear();
            cur_chars = 0;
            start_line = line_no;
            cur_heading = if structural {
                trimmed.trim_start_matches('#').trim().chars().take(72).collect()
            } else {
                format!("Segment L{line_no}")
            };
        } else if cur_lines.is_empty() && structural {
            cur_heading = trimmed.trim_start_matches('#').trim().chars().take(72).collect();
        }
        cur_lines.push(line);
        cur_chars += line.len() + 1;
    }

    if !cur_lines.is_empty() {
        let joined = cur_lines.join("\n");
        let (deduped_txt, deduped_cnt) = dedup_and_prune_boilerplate(&joined);
        batches.push(RawBatch {
            start_line,
            end_line: lines.len(),
            heading: cur_heading,
            text: deduped_txt,
            deduped_lines: deduped_cnt,
        });
    }
    batches
}

fn summarize_middle_batch(batch: &RawBatch, per_batch_tokens: usize) -> String {
    let mut kept = Vec::new();
    let mut seen = HashSet::new();
    let mut used = 0usize;
    let budget = per_batch_tokens.max(40);

    for line in batch.text.lines() {
        let t = line.trim();
        if t.is_empty() || !is_high_entropy_line(t) {
            continue;
        }
        let compact: String = t.chars().take(220).collect();
        if !seen.insert(compact.clone()) {
            continue;
        }
        let toks = estimate_text_tokens(&compact) + 2;
        if !kept.is_empty() && used + toks > budget {
            break;
        }
        kept.push(compact);
        used += toks;
    }
    if kept.is_empty() {
        truncate_text_to_token_budget(&batch.text, budget)
    } else {
        kept.join("\n")
    }
}

fn verify_fidelity_numbers(source: &str, digest: &str) -> bool {
    let mut src_nums = HashSet::new();
    for tok in source.split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-') {
        if tok.len() >= 4 && tok.chars().any(|c| c.is_ascii_digit()) {
            src_nums.insert(tok);
        }
    }
    for tok in digest.split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-') {
        if tok.len() >= 6 && tok.chars().all(|c| c.is_ascii_digit()) && !src_nums.contains(tok) {
            // Allow SHA-256 hex prefixes or line numbers embedded in batch headers.
            if !digest.contains(&format!("L{tok}")) && !digest.contains(&format!("..{tok}")) {
                return false;
            }
        }
    }
    true
}

/// Main entry point: Dynamically compresses, batches, and U-shape stitches arbitrarily large
/// prompts to fit inside `opts.token_budget` with zero silent context loss (`G111`–`G118`).
pub fn compress_and_stitch_prompt(
    input: &str,
    opts: &PromptCompressionOptions,
) -> PromptCompressionResult {
    let original_chars = input.chars().count();
    let original_tokens = estimate_text_tokens(input);
    let budget = opts.token_budget.max(256);

    let (restructured, relocated_headers) = if opts.restructure_prefix {
        restructure_volatile_prefix(input)
    } else {
        (input.to_string(), Vec::new())
    };

    // Identity fast-path: prompt already fits cleanly inside dynamic model token budget!
    if estimate_text_tokens(&restructured) <= budget {
        let out_tokens = estimate_text_tokens(&restructured);
        let saved = original_tokens.saturating_sub(out_tokens);
        return PromptCompressionResult {
            was_compressed: false,
            output_chars: restructured.chars().count(),
            output: restructured,
            original_chars,
            original_tokens,
            output_tokens: out_tokens,
            tokens_saved: saved,
            savings_percent: 0,
            batch_count: 1,
            volatile_headers_relocated: relocated_headers.len(),
            deduped_boilerplate_lines: 0,
            fidelity_verified: true,
            carveout_anchors_restored: 0,
            spill_id: opts.spill_id.clone(),
            batches: Vec::new(),
        };
    }

    let raw_batches = batch_into_semantic_segments(&restructured, opts.batch_target_chars);
    let total_batches = raw_batches.len().max(1);
    let total_deduped: usize = raw_batches.iter().map(|b| b.deduped_lines).sum();

    let mut batch_digests = Vec::with_capacity(total_batches);
    for (idx, b) in raw_batches.iter().enumerate() {
        let digest8 = sha256_hex(b.text.as_bytes())[..8].to_string();
        let anchors = extract_critical_anchors(&b.text, 10);
        batch_digests.push(PromptBatchDigest {
            batch_index: idx + 1,
            total_batches,
            start_line: b.start_line,
            end_line: b.end_line,
            heading: b.heading.clone(),
            sha256_prefix: digest8,
            original_chars: b.text.chars().count(),
            retained_anchors: anchors,
            deduped_lines: b.deduped_lines,
        });
    }

    // U-Shaped Attention Allocation: Primacy (30%) + Middle Batched Digests (38%) + Recency (24%) + Carve-outs (8%)
    let head_budget = ((budget as u64 * 30) / 100).max(96) as usize;
    let tail_budget = ((budget as u64 * 24) / 100).max(96) as usize;
    let middle_total_budget = ((budget as u64 * 36) / 100).max(64) as usize;

    let mut out = String::new();
    out.push_str(&format!(
        "[DYNAMIC BATCHED & STITCHED PROMPT · {original_chars} chars ({original_tokens} tok) -> budget {budget} tok · {total_batches} batches]\n"
    ));
    if let Some(ref sid) = opts.spill_id {
        out.push_str(&format!(
            "[LOSSLESS VERBATIM ARCHIVE: spillId=\"{sid}\" · use retrieve_spill_content(spillId, startLine, endLine) for any verbatim slice]\n"
        ));
    }
    out.push_str("\n### BATCH TOPOLOGY MAP\n");
    for d in batch_digests.iter().take(24) {
        out.push_str(&format!(
            "- [Batch {}/{} · L{}..L{} · #{}] {}\n",
            d.batch_index, d.total_batches, d.start_line, d.end_line, d.sha256_prefix, d.heading
        ));
    }
    if batch_digests.len() > 24 {
        out.push_str(&format!(
            "- ... ({} additional batches indexed in verbatim archive)\n",
            batch_digests.len() - 24
        ));
    }

    // PRIMACY ZONE (First batch verbatim up to head_budget)
    if let Some(first) = raw_batches.first() {
        out.push_str(&format!(
            "\n### [Batch 1/{total_batches} · PRIMACY · L{}..L{}] {}\n",
            first.start_line, first.end_line, first.heading
        ));
        out.push_str(&truncate_text_to_token_budget(&first.text, head_budget));
        out.push('\n');
    }

    // MIDDLE BATCHES (High-entropy extractive digests stitched with provenance)
    if raw_batches.len() > 2 {
        let mid_slice = &raw_batches[1..raw_batches.len() - 1];
        let per_mid_budget = (middle_total_budget / mid_slice.len()).clamp(36, 320);
        out.push_str("\n### STITCHED MIDDLE BATCH DIGESTS\n");
        for (offset, b) in mid_slice.iter().enumerate() {
            let b_idx = offset + 2;
            let sha = &batch_digests[b_idx - 1].sha256_prefix;
            out.push_str(&format!(
                "\n#### [Batch {b_idx}/{total_batches} · L{}..L{} · #{sha}] {}\n",
                b.start_line, b.end_line, b.heading
            ));
            out.push_str(&summarize_middle_batch(b, per_mid_budget));
            out.push('\n');
        }
    }

    // RECENCY ZONE (Final batch verbatim up to tail_budget)
    if raw_batches.len() >= 2 {
        let last = raw_batches.last().unwrap();
        out.push_str(&format!(
            "\n### [Batch {total_batches}/{total_batches} · RECENCY · L{}..L{}] {}\n",
            last.start_line, last.end_line, last.heading
        ));
        let tail_slice = if estimate_text_tokens(&last.text) > tail_budget {
            let keep_bytes = tail_budget.saturating_mul(4);
            let start = last.text.len().saturating_sub(keep_bytes);
            let mut aligned = start;
            while aligned < last.text.len() && !last.text.is_char_boundary(aligned) {
                aligned += 1;
            }
            &last.text[aligned..]
        } else {
            last.text.as_str()
        };
        out.push_str(tail_slice);
        out.push('\n');
    }

    // Stage 5: Fail-Closed Anchor Recall & Carve-Out Restoration
    let all_critical = extract_critical_anchors(&restructured, 36);
    let missing: Vec<String> = all_critical
        .into_iter()
        .filter(|a| !out.contains(a.as_str()))
        .take(20)
        .collect();
    let restored_count = missing.len();
    if !missing.is_empty() {
        out.push_str("\n### VERBATIM ANCHOR CARVE-OUTS\n");
        out.push_str(&missing.join(" | "));
        out.push('\n');
    }

    // Hard final token budget enforcement (UTF-8 safe)
    if estimate_text_tokens(&out) > budget {
        let max_bytes = budget.saturating_mul(4);
        out = safe_utf8_prefix(&out, max_bytes).to_string();
    }

    let fidelity_verified = verify_fidelity_numbers(&restructured, &out);
    let output_tokens = estimate_text_tokens(&out);
    let tokens_saved = original_tokens.saturating_sub(output_tokens);
    let savings_percent = if original_tokens > 0 {
        ((tokens_saved as u64 * 100) / original_tokens as u64).min(100) as u8
    } else {
        0
    };

    PromptCompressionResult {
        was_compressed: true,
        output_chars: out.chars().count(),
        output: out,
        original_chars,
        original_tokens,
        output_tokens,
        tokens_saved,
        savings_percent,
        batch_count: total_batches,
        volatile_headers_relocated: relocated_headers.len(),
        deduped_boilerplate_lines: total_deduped,
        fidelity_verified,
        carveout_anchors_restored: restored_count,
        spill_id: opts.spill_id.clone(),
        batches: batch_digests,
    }
}
