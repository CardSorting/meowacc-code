// [LAYER: PLUMBING]
//! Pure stateless UTF-8 & redaction-tag-safe middle-out text compaction primitive
//! preserving attention-sink head (goal) and tail (outcome/verification) for ultra-compact
//! local models (`0.5B–3B` NanoEdge, `1.58 bpw` BitNet, `2.0–2.65 bpw` TrellisMX; 0% I/O).

/// Compacts text middle-out to at most `max_bytes` while preserving attention-sink head (goal)
/// and tail (outcome/verification), never splitting multi-byte UTF-8 or `[REDACTED:...]`/`<...>` tags.
pub fn compact_middle_out_tag_safe(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    if max_bytes < 40 {
        return safe_prefix_tag_clean(text, max_bytes).to_string();
    }
    let usable = max_bytes.saturating_sub(24);
    let head_budget = (usable * 55) / 100;
    let tail_budget = usable.saturating_sub(head_budget);

    let head = safe_prefix_tag_clean(text, head_budget);
    let tail = safe_suffix_tag_clean(text, tail_budget);
    let omitted = text
        .len()
        .saturating_sub(head.len().saturating_add(tail.len()));
    if omitted == 0 {
        return text.to_string();
    }
    let candidate = format!("{head} ...[+{omitted}b]... {tail}");
    if candidate.len() <= max_bytes {
        candidate
    } else {
        safe_prefix_tag_clean(&candidate, max_bytes).to_string()
    }
}

fn safe_prefix_tag_clean(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let slice = trim_unclosed_open(&s[..end], '[', ']');
    trim_unclosed_open(slice, '<', '>')
}

fn safe_suffix_tag_clean(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut start = s.len().saturating_sub(max_bytes);
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    let slice = trim_orphan_close(&s[start..], '[', ']');
    trim_orphan_close(slice, '<', '>')
}

fn trim_unclosed_open(slice: &str, open_ch: char, close_ch: char) -> &str {
    if let Some(open) = slice.rfind(open_ch) {
        if !slice[open..].contains(close_ch) {
            return slice[..open].trim_end();
        }
    }
    slice
}

fn trim_orphan_close(slice: &str, open_ch: char, close_ch: char) -> &str {
    if let Some(close) = slice.find(close_ch) {
        if !slice[..close].contains(open_ch) {
            return slice[close + 1..].trim_start();
        }
    }
    slice
}
