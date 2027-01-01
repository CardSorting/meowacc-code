// [LAYER: PLUMBING]
//! Pure stateless zero-width Unicode obfuscation normalizer with exact original byte-offset mapping.

/// Returns `true` if `c` is an invisible zero-width or soft-hyphen obfuscation character.
pub fn is_zero_width_char(c: char) -> bool {
    matches!(
        c,
        '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\u{00AD}'
    )
}

/// Returns `true` if `s` contains any zero-width obfuscation character.
pub fn has_zero_width(s: &str) -> bool {
    s.chars().any(is_zero_width_char)
}

/// Strips zero-width characters from `s` and returns `(cleaned, orig_byte_map)` so any
/// match `[start..end)` in `cleaned` can be mapped back to exact UTF-8 boundaries in `s`.
pub fn strip_zero_width_with_map(s: &str) -> (String, Vec<usize>) {
    let mut clean = String::with_capacity(s.len());
    let mut map = Vec::with_capacity(s.len());
    for (byte_idx, ch) in s.char_indices() {
        if is_zero_width_char(ch) {
            continue;
        }
        let before = clean.len();
        clean.push(ch);
        for _ in before..clean.len() {
            map.push(byte_idx);
        }
    }
    (clean, map)
}

/// Maps a `[start..end)` span from zero-width-stripped text back to exact boundaries in `orig`.
pub fn remap_span_to_original(
    orig: &str,
    byte_map: &[usize],
    start: usize,
    end: usize,
) -> Option<(usize, usize)> {
    let os = *byte_map.get(start)?;
    let oe = *byte_map.get(end.checked_sub(1)?)?;
    let end_char_len = orig[oe..].chars().next()?.len_utf8();
    let real_end = oe + end_char_len;
    if real_end <= orig.len() && orig.is_char_boundary(os) && orig.is_char_boundary(real_end) {
        Some((os, real_end))
    } else {
        None
    }
}
