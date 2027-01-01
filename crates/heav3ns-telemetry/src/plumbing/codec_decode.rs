// [LAYER: PLUMBING]
//! Pure stateless ASCII decoders for encoded-secret inspection (0% I/O):
//! - URL percent decoding (`%2D`)
//! - Standard & URL-safe Base64 decoding
//! - Hex-string decoding (`736b2d70726f6a...`)
//! - Literal `\uXXXX` and `\xXX` backslash-escape decoding.

/// Decodes `%XX` hex escapes in ASCII/UTF-8 text without panicking on malformed sequences.
pub fn percent_decode_ascii(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(hi), Some(lo)) = (hex_val(b[i + 1]), hex_val(b[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Decodes literal `\xXX` and `\u00XX` backslash escapes inside raw log/code text.
pub fn unescape_backslash_ascii(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1] == b'x' {
            if let (Some(hi), Some(lo)) = (hex_val(b[i + 2]), hex_val(b[i + 3])) {
                out.push((hi << 4) | lo);
                i += 4;
                continue;
            }
        }
        if b[i] == b'\\' && i + 5 < b.len() && b[i + 1] == b'u' && b[i + 2] == b'0' && b[i + 3] == b'0' {
            if let (Some(hi), Some(lo)) = (hex_val(b[i + 4]), hex_val(b[i + 5])) {
                out.push((hi << 4) | lo);
                i += 6;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Decodes an even-length hex token into UTF-8 text if all bytes are valid ASCII/UTF-8.
pub fn decode_hex_utf8(tok: &str) -> Option<String> {
    let b = tok.as_bytes();
    if b.len() < 24 || b.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(b.len() / 2);
    let mut i = 0;
    while i < b.len() {
        let hi = hex_val(b[i])?;
        let lo = hex_val(b[i + 1])?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    String::from_utf8(out).ok()
}

/// Decodes standard or URL-safe Base64 into a valid UTF-8 string if decodable.
pub fn decode_base64_utf8(tok: &str) -> Option<String> {
    let mut vals = Vec::with_capacity(tok.len());
    for &b in tok.as_bytes() {
        if b == b'=' {
            continue;
        }
        vals.push(b64_val(b)?);
    }
    let mut out = Vec::with_capacity((vals.len() * 3) / 4);
    for chunk in vals.chunks(4) {
        if chunk.len() < 2 {
            break;
        }
        out.push((chunk[0] << 2) | (chunk[1] >> 4));
        if chunk.len() >= 3 {
            out.push((chunk[1] << 4) | (chunk[2] >> 2));
        }
        if chunk.len() == 4 {
            out.push((chunk[2] << 6) | chunk[3]);
        }
    }
    String::from_utf8(out).ok()
}

fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}
