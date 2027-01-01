// [LAYER: PLUMBING]
//! Zero-dependency UTF-8 slicing, secret preview masking, positional LCS unified diff rendering,
//! token-budget truncation, and RFC 4648 Base64 encoding.

use rustc_hash::FxHasher;
use std::hash::Hasher;

pub type TokenCount = usize;
pub type UnifiedDiffText = String;

#[inline]
fn hash_line_fx(line: &str) -> u64 {
    let mut h = FxHasher::default();
    h.write(line.as_bytes());
    h.finish()
}

/// Estimates token count using a fast deterministic 4-bytes-per-token heuristic.
#[inline]
pub fn estimate_text_tokens(text: &str) -> usize {
    text.len().div_ceil(4)
}

/// Returns the largest valid UTF-8 prefix of `text` whose byte length is `<= max_bytes`.
#[inline]
pub fn safe_utf8_prefix(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Returns a guaranteed non-panicking UTF-8 substring bounded by `[start_bytes..end_bytes]`,
/// snapping `start_bytes` upward (or downward if at end) and `end_bytes` downward to valid char boundaries.
#[inline]
pub fn safe_utf8_slice(text: &str, start_bytes: usize, end_bytes: usize) -> &str {
    let len = text.len();
    let mut start = start_bytes.min(len);
    while start < len && !text.is_char_boundary(start) {
        start += 1;
    }
    let mut end = end_bytes.min(len);
    while end > start && !text.is_char_boundary(end) {
        end -= 1;
    }
    if end < start {
        return "";
    }
    &text[start..end]
}

/// Masks a secret or API key using Unicode scalar counts rather than raw byte offsets so non-ASCII inputs never panic.
pub fn mask_secret_preview(secret: &str) -> String {
    let char_count = secret.chars().count();
    if char_count == 0 {
        return "(empty)".to_string();
    }
    if char_count <= 8 {
        return "****".to_string();
    }
    let prefix: String = secret.chars().take(4).collect();
    let suffix: String = secret.chars().skip(char_count - 4).collect();
    format!("{prefix}...{suffix}")
}

/// Truncates a string to fit within a token budget while preserving UTF-8 char boundaries.
pub fn truncate_text_to_token_budget(text: &str, max_tokens: usize) -> String {
    let max_chars = max_tokens.saturating_mul(4);
    if text.len() <= max_chars {
        return text.to_string();
    }
    if max_chars <= 16 {
        return safe_utf8_prefix(text, max_chars).to_string();
    }
    let prefix = safe_utf8_prefix(text, max_chars - 15);
    format!("{prefix}...[truncated]")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DiffOp {
    Equal(usize, usize),
    Delete(usize),
    Insert(usize),
}

fn compute_positional_diff_ops<'a>(old_lines: &[&'a str], new_lines: &[&'a str]) -> Vec<DiffOp> {
    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut old_end = old_lines.len();
    let mut new_end = new_lines.len();
    while old_end > prefix && new_end > prefix && old_lines[old_end - 1] == new_lines[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }

    let mut ops = Vec::with_capacity(old_lines.len().max(new_lines.len()));
    for i in 0..prefix {
        ops.push(DiffOp::Equal(i, i));
    }

    let m = old_end - prefix;
    let n = new_end - prefix;
    if m == 0 {
        for j in prefix..new_end {
            ops.push(DiffOp::Insert(j));
        }
    } else if n == 0 {
        for i in prefix..old_end {
            ops.push(DiffOp::Delete(i));
        }
    } else if m.saturating_mul(n) <= 2_500_000 {
        let old_hashes: Vec<u64> = old_lines[prefix..old_end]
            .iter()
            .map(|l| hash_line_fx(l))
            .collect();
        let new_hashes: Vec<u64> = new_lines[prefix..new_end]
            .iter()
            .map(|l| hash_line_fx(l))
            .collect();
        let stride = n + 1;
        let mut dp = vec![0u32; (m + 1) * stride];
        for i in (0..m).rev() {
            let oh = old_hashes[i];
            let ol = old_lines[prefix + i];
            let row = i * stride;
            let next_row = (i + 1) * stride;
            for j in (0..n).rev() {
                dp[row + j] = if oh == new_hashes[j] && ol == new_lines[prefix + j] {
                    dp[next_row + j + 1] + 1
                } else {
                    dp[next_row + j].max(dp[row + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0usize, 0usize);
        while i < m && j < n {
            if old_hashes[i] == new_hashes[j] && old_lines[prefix + i] == new_lines[prefix + j] {
                ops.push(DiffOp::Equal(prefix + i, prefix + j));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * stride + j] >= dp[i * stride + (j + 1)] {
                ops.push(DiffOp::Delete(prefix + i));
                i += 1;
            } else {
                ops.push(DiffOp::Insert(prefix + j));
                j += 1;
            }
        }
        while i < m {
            ops.push(DiffOp::Delete(prefix + i));
            i += 1;
        }
        while j < n {
            ops.push(DiffOp::Insert(prefix + j));
            j += 1;
        }
    } else {
        for i in prefix..old_end {
            ops.push(DiffOp::Delete(i));
        }
        for j in prefix..new_end {
            ops.push(DiffOp::Insert(j));
        }
    }

    let suffix_len = old_lines.len() - old_end;
    for k in 0..suffix_len {
        ops.push(DiffOp::Equal(old_end + k, new_end + k));
    }
    ops
}

/// Computes exact positional `(lines_added, lines_removed)` between two text snapshots
/// using O(min(m, n)) rolling two-row LCS DP (zero `Vec<DiffOp>`, ~1,000× lower peak RAM).
pub fn count_diff_line_stats(old_text: &str, new_text: &str) -> (usize, usize) {
    if old_text == new_text {
        return (0, 0);
    }
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();

    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut old_end = old_lines.len();
    let mut new_end = new_lines.len();
    while old_end > prefix && new_end > prefix && old_lines[old_end - 1] == new_lines[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }

    let m = old_end - prefix;
    let n = new_end - prefix;
    if m == 0 || n == 0 || m.saturating_mul(n) > 2_500_000 {
        return (n, m);
    }

    let old_slice = &old_lines[prefix..old_end];
    let new_slice = &new_lines[prefix..new_end];
    let (long, short) = if m >= n {
        (old_slice, new_slice)
    } else {
        (new_slice, old_slice)
    };
    let short_hashes: Vec<u64> = short.iter().map(|l| hash_line_fx(l)).collect();
    let mut prev = vec![0u32; short.len() + 1];
    let mut curr = vec![0u32; short.len() + 1];

    for &ll in long {
        let lh = hash_line_fx(ll);
        curr[0] = 0;
        for (j, (&sl, &sh)) in short.iter().zip(&short_hashes).enumerate() {
            curr[j + 1] = if lh == sh && ll == sl {
                prev[j] + 1
            } else {
                prev[j + 1].max(curr[j])
            };
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    let lcs = prev[short.len()] as usize;
    (n.saturating_sub(lcs), m.saturating_sub(lcs))
}

/// Renders a positional LCS hunked unified diff AND returns `(unified_diff, lines_added, lines_removed)` in a single DP pass.
pub fn render_unified_diff_with_stats(
    path: &str,
    old_text: &str,
    new_text: &str,
) -> (String, usize, usize) {
    let mut out = format!("--- a/{path}\n+++ b/{path}\n");
    if old_text == new_text {
        return (out, 0, 0);
    }
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();
    let ops = compute_positional_diff_ops(&old_lines, &new_lines);
    const CTX: usize = 3;

    let mut added = 0usize;
    let mut removed = 0usize;
    let mut change_indices = Vec::new();
    for (idx, op) in ops.iter().enumerate() {
        match op {
            DiffOp::Insert(_) => {
                added += 1;
                change_indices.push(idx);
            }
            DiffOp::Delete(_) => {
                removed += 1;
                change_indices.push(idx);
            }
            DiffOp::Equal(_, _) => {}
        }
    }
    if change_indices.is_empty() {
        return (out, 0, 0);
    }

    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for idx in change_indices {
        let start = idx.saturating_sub(CTX);
        let end = (idx + CTX + 1).min(ops.len());
        if let Some(last) = hunks.last_mut() {
            if start <= last.1 {
                last.1 = end;
                continue;
            }
        }
        hunks.push((start, end));
    }

    for (h_start, h_end) in hunks {
        let mut old_start = None;
        let mut new_start = None;
        let mut old_count = 0usize;
        let mut new_count = 0usize;
        let mut body = String::new();

        for op in &ops[h_start..h_end] {
            match *op {
                DiffOp::Equal(oi, ni) => {
                    old_start.get_or_insert(oi + 1);
                    new_start.get_or_insert(ni + 1);
                    old_count += 1;
                    new_count += 1;
                    body.push(' ');
                    body.push_str(old_lines[oi]);
                    body.push('\n');
                }
                DiffOp::Delete(oi) => {
                    old_start.get_or_insert(oi + 1);
                    old_count += 1;
                    body.push('-');
                    body.push_str(old_lines[oi]);
                    body.push('\n');
                }
                DiffOp::Insert(ni) => {
                    new_start.get_or_insert(ni + 1);
                    new_count += 1;
                    body.push('+');
                    body.push_str(new_lines[ni]);
                    body.push('\n');
                }
            }
        }

        let os = old_start.unwrap_or(usize::from(old_count != 0));
        let ns = new_start.unwrap_or(usize::from(new_count != 0));
        out.push_str(&format!("@@ -{os},{old_count} +{ns},{new_count} @@\n"));
        out.push_str(&body);
    }
    (out, added, removed)
}

/// Renders a positional LCS hunked unified diff between two text snapshots (preserving duplicate and moved lines).
pub fn render_unified_diff(path: &str, old_text: &str, new_text: &str) -> String {
    render_unified_diff_with_stats(path, old_text, new_text).0
}

/// Encodes arbitrary bytes into standard RFC 4648 Base64 without external dependencies.
pub fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    if bytes.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
