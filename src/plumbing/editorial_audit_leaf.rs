// [LAYER: PLUMBING]
//! Pure stateless binary, print-geometry, and visual-aesthetics auditors for PDFs, PNG/JPEG/WebP
//! covers & chapter art, EPUB 3.0 archives, Amazon KDP spine/wrap compliance, and the 6-pillar
//! Creative Director's Editorial Sweep. Zero external crate dependencies, zero filesystem I/O.

use serde_json::{json, Value};
use std::collections::BTreeSet;

pub const KDP_WHITE_SPINE_PER_PAGE_IN: f64 = 0.002252;
pub const KDP_CREAM_SPINE_PER_PAGE_IN: f64 = 0.0025;
pub const KDP_COLOR_PREMIUM_SPINE_PER_PAGE_IN: f64 = 0.002347;
pub const KDP_BLEED_IN: f64 = 0.125;
pub const PT_PER_IN: f64 = 72.0;

const STANDARD_14_PDF_FONTS: &[&str] = &[
    "Helvetica",
    "Helvetica-Bold",
    "Helvetica-Oblique",
    "Helvetica-BoldOblique",
    "Times-Roman",
    "Times-Bold",
    "Times-Italic",
    "Times-BoldItalic",
    "Courier",
    "Courier-Bold",
    "Courier-Oblique",
    "Courier-BoldOblique",
    "Symbol",
    "ZapfDingbats",
];

/// Resolves 14 canonical print, workbook, manga, comic, art, and zine trim presets in inches.
pub fn resolve_trim_preset(preset: &str) -> Option<(f64, f64)> {
    match preset.trim().to_ascii_lowercase().as_str() {
        "kdp_6x9" | "6x9" | "trade" | "graphic_novel_trade" => Some((6.0, 9.0)),
        "us_letter" | "letter" | "8.5x11" | "workbook" => Some((8.5, 11.0)),
        "b5_manga" | "b5" | "manga" => Some((7.17, 10.12)),
        "tankobon" | "tankobon_manga" | "5x7.5" => Some((5.0, 7.5)),
        "a4" => Some((8.27, 11.69)),
        "pocket_5x8" | "5x8" => Some((5.0, 8.0)),
        "digest_5_5x8_5" | "digest" | "5.5x8.5" | "poetry" => Some((5.5, 8.5)),
        "technical_7x10" | "7x10" | "manual" | "monograph" => Some((7.0, 10.0)),
        "square_8_5x8_5" | "8.5x8.5" | "picture_book" | "children" => Some((8.5, 8.5)),
        "landscape_10x8" | "10x8" | "art_book" | "coffee_table" => Some((10.0, 8.0)),
        "western_comic" | "comic" | "6.625x10.25" => Some((6.625, 10.25)),
        "bande_dessinee" | "bd" | "album" => Some((8.46, 11.42)),
        "a5_zine" | "a5" | "zine" => Some((5.83, 8.27)),
        "royal_6_14x9_21" | "royal" => Some((6.14, 9.21)),
        "bunkobon" | "light_novel" | "a6" => Some((4.13, 5.83)),
        "mass_market_4_25x6_87" | "mass_market" | "mmpb" => Some((4.25, 6.87)),
        "crown_quarto_7_44x9_69" | "crown_quarto" => Some((7.44, 9.69)),
        "social_4x5" | "4x5" | "carousel" => Some((4.0, 5.0)),
        _ => None,
    }
}

/// Computes exact KDP paperback spine width and full-bleed wrap dimensions for a given trim,
/// page count, and paper stock (`white` | `cream` | `color_standard` | `color_premium`).
pub fn compute_kdp_spine_and_wrap(pages: usize, paper_type: &str, trim_w_in: f64, trim_h_in: f64) -> Value {
    let (norm_paper, per_page) = match paper_type.trim().to_ascii_lowercase().as_str() {
        "cream" => ("cream", KDP_CREAM_SPINE_PER_PAGE_IN),
        "color_premium" | "premium_color" | "color" => ("color_premium", KDP_COLOR_PREMIUM_SPINE_PER_PAGE_IN),
        "color_standard" | "standard_color" => ("color_standard", KDP_WHITE_SPINE_PER_PAGE_IN),
        _ => ("white", KDP_WHITE_SPINE_PER_PAGE_IN),
    };
    let spine_in = (pages as f64) * per_page;
    let full_w_in = (trim_w_in * 2.0) + spine_in + (KDP_BLEED_IN * 2.0);
    let full_h_in = trim_h_in + (KDP_BLEED_IN * 2.0);
    json!({
        "pages": pages,
        "evenPageCount": pages > 0 && pages % 2 == 0,
        "paperType": norm_paper,
        "trimInches": [trim_w_in, trim_h_in],
        "spineInches": (spine_in * 10000.0).round() / 10000.0,
        "bleedInches": KDP_BLEED_IN,
        "fullWrapInches": [
            (full_w_in * 10000.0).round() / 10000.0,
            (full_h_in * 10000.0).round() / 10000.0
        ],
        "fullWrapPoints": [
            (full_w_in * PT_PER_IN * 100.0).round() / 100.0,
            (full_h_in * PT_PER_IN * 100.0).round() / 100.0
        ],
        "spineTextAllowed": pages >= 79,
    })
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn count_subslice(haystack: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() || needle.len() > haystack.len() {
        return 0;
    }
    let mut count = 0;
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            count += 1;
            i += needle.len();
        } else {
            i += 1;
        }
    }
    count
}

/// Scans all `/MediaBox [x0 y0 x1 y1]` rectangles in a PDF to detect trim drift across pages.
fn parse_all_mediaboxes(bytes: &[u8]) -> Vec<(f64, f64)> {
    let mut boxes = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = find_subslice(&bytes[pos..], b"/MediaBox") {
        let idx = pos + rel;
        let tail = &bytes[idx + 9..bytes.len().min(idx + 96)];
        if let Some(open) = tail.iter().position(|&b| b == b'[') {
            if let Some(close) = tail[open + 1..].iter().position(|&b| b == b']') {
                if let Ok(inside) = std::str::from_utf8(&tail[open + 1..open + 1 + close]) {
                    let nums: Vec<f64> = inside
                        .split_whitespace()
                        .filter_map(|t| t.parse::<f64>().ok())
                        .collect();
                    if nums.len() >= 4 {
                        boxes.push(((nums[2] - nums[0]).abs(), (nums[3] - nums[1]).abs()));
                    }
                }
            }
        }
        pos = idx + 9;
        if boxes.len() >= 512 {
            break;
        }
    }
    boxes
}

fn parse_pdf_page_count(bytes: &[u8]) -> usize {
    let mut max_count = 0usize;
    let mut pos = 0;
    while let Some(rel) = find_subslice(&bytes[pos..], b"/Count") {
        let mut start = pos + rel + 6;
        if start < bytes.len() && bytes[start].is_ascii_whitespace() {
            while start < bytes.len() && bytes[start].is_ascii_whitespace() {
                start += 1;
            }
            let end = bytes[start..]
                .iter()
                .position(|b| !b.is_ascii_digit())
                .map(|o| start + o)
                .unwrap_or(bytes.len());
            if let Ok(s) = std::str::from_utf8(&bytes[start..end]) {
                if let Ok(n) = s.parse::<usize>() {
                    max_count = max_count.max(n);
                }
            }
        }
        pos = start.max(pos + rel + 6);
    }
    if max_count > 0 {
        max_count
    } else {
        count_subslice(bytes, b"/Type /Page ")
            .max(count_subslice(bytes, b"/Type/Page\n"))
            .max(count_subslice(bytes, b"/Type /Page\n"))
            .max(count_subslice(bytes, b"/Type/Page/"))
    }
}

fn extract_pdf_fonts(bytes: &[u8]) -> (Vec<String>, Vec<String>) {
    let mut all_fonts = BTreeSet::new();
    let mut unembedded_std = BTreeSet::new();
    let mut pos = 0;
    while let Some(rel) = find_subslice(&bytes[pos..], b"/BaseFont") {
        let mut i = pos + rel + 9;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'/' {
            i += 1;
            let start = i;
            while i < bytes.len()
                && !bytes[i].is_ascii_whitespace()
                && !matches!(bytes[i], b'/' | b'>' | b']' | b'(' | b')' | b'<')
            {
                i += 1;
            }
            if let Ok(raw) = std::str::from_utf8(&bytes[start..i]) {
                let is_subset = raw.contains('+');
                let clean = raw.split_once('+').map(|(_, rhs)| rhs).unwrap_or(raw).trim();
                if !clean.is_empty() {
                    all_fonts.insert(clean.to_string());
                    if !is_subset && STANDARD_14_PDF_FONTS.contains(&clean) {
                        unembedded_std.insert(clean.to_string());
                    }
                }
            }
        }
        pos = i.max(pos + 9);
    }
    (all_fonts.into_iter().collect(), unembedded_std.into_iter().collect())
}

/// Computes Shannon entropy (bits/byte in `0.0..=8.0`) over a bounded byte sample to distinguish
/// flat geometric placeholders from rich photographic/illustrated artwork.
pub fn compute_shannon_entropy(bytes: &[u8]) -> f64 {
    if bytes.is_empty() {
        return 0.0;
    }
    let sample = if bytes.len() > 65536 { &bytes[..65536] } else { bytes };
    let mut freq = [0u32; 256];
    for &b in sample {
        freq[b as usize] += 1;
    }
    let len = sample.len() as f64;
    let mut h = 0.0f64;
    for &c in &freq {
        if c > 0 {
            let p = (c as f64) / len;
            h -= p * p.log2();
        }
    }
    (h * 1000.0).round() / 1000.0
}

/// Audits a PDF binary for header/EOF integrity, multi-page MediaBox trim consistency, TrimBox/BleedBox,
/// encryption lockout, page count, outlines, links, embedded typography diversity, unembedded Standard-14
/// fonts, color spaces, embedded images, and objective aesthetic score.
pub fn audit_pdf_bytes(bytes: &[u8], expected_trim_in: Option<(f64, f64)>) -> Value {
    let valid_header = bytes.starts_with(b"%PDF-");
    let has_eof = find_subslice(bytes, b"%%EOF").is_some();
    let is_encrypted = find_subslice(bytes, b"/Encrypt").is_some();
    let has_outlines = find_subslice(bytes, b"/Outlines").is_some();
    let has_trim_box = find_subslice(bytes, b"/TrimBox").is_some();
    let has_bleed_box = find_subslice(bytes, b"/BleedBox").is_some();
    let link_count = count_subslice(bytes, b"/Subtype /Link") + count_subslice(bytes, b"/Subtype/Link");
    let embedded_images = count_subslice(bytes, b"/Subtype /Image") + count_subslice(bytes, b"/Subtype/Image");
    let has_font_descriptors = find_subslice(bytes, b"/FontDescriptor").is_some();
    let has_transparency = find_subslice(bytes, b"/SMask").is_some();
    let (fonts, unembedded_std_fonts) = extract_pdf_fonts(bytes);
    let pages = parse_pdf_page_count(bytes);

    let mut color_spaces: Vec<&str> = Vec::new();
    for (needle, label) in [
        (b"/DeviceCMYK".as_slice(), "DeviceCMYK"),
        (b"/DeviceRGB".as_slice(), "DeviceRGB"),
        (b"/DeviceGray".as_slice(), "DeviceGray"),
        (b"/ICCBased".as_slice(), "ICCBased"),
    ] {
        if find_subslice(bytes, needle).is_some() {
            color_spaces.push(label);
        }
    }

    let all_boxes = parse_all_mediaboxes(bytes);
    let mediabox = all_boxes.first().copied();
    let distinct_trims: Vec<(f64, f64)> = {
        let mut uniq: Vec<(f64, f64)> = Vec::new();
        for &(w, h) in &all_boxes {
            let ti = ((w / PT_PER_IN * 1000.0).round() / 1000.0, (h / PT_PER_IN * 1000.0).round() / 1000.0);
            if !uniq.iter().any(|&(uw, uh)| (uw - ti.0).abs() <= 0.02 && (uh - ti.1).abs() <= 0.02) {
                uniq.push(ti);
            }
        }
        uniq
    };
    let consistent_trim = distinct_trims.len() <= 1;

    let mut findings: Vec<String> = Vec::new();
    let mut critique: Vec<String> = Vec::new();
    let mut score: i32 = 100;

    if !valid_header { findings.push("Missing %PDF- header".to_string()); score -= 40; }
    if !has_eof { findings.push("Missing %%EOF trailer".to_string()); score -= 30; }
    if is_encrypted { findings.push("PDF is encrypted (/Encrypt); KDP and print workflows require unencrypted PDFs".to_string()); score -= 35; }
    if pages == 0 { findings.push("Could not detect any PDF pages".to_string()); score -= 40; }
    if pages > 1 && pages % 2 != 0 {
        findings.push(format!("Odd interior page count ({pages}); print books must be even"));
        score -= 10;
    }
    if !consistent_trim {
        findings.push(format!("Inconsistent page trim sizes detected across PDF ({} distinct MediaBoxes)", distinct_trims.len()));
        score -= 12;
    }
    let trim_in = mediabox.map(|(w, h)| ((w / PT_PER_IN * 1000.0).round() / 1000.0, (h / PT_PER_IN * 1000.0).round() / 1000.0));
    if let (Some((ew, eh)), Some((aw, ah))) = (expected_trim_in, trim_in) {
        if (aw - ew).abs() > 0.05 || (ah - eh).abs() > 0.05 {
            findings.push(format!("MediaBox {aw:.3}\"x{ah:.3}\" differs from expected {ew:.3}\"x{eh:.3}\""));
            score -= 15;
        }
    }
    if !unembedded_std_fonts.is_empty() {
        critique.push(format!(
            "Unembedded Standard-14 font(s) detected ({}); embed all fonts to prevent KDP preflight rejection and glyph substitution",
            unembedded_std_fonts.join(", ")
        ));
        score -= 12;
    }
    if pages > 4 {
        if !has_outlines {
            critique.push("Add nested PDF outline bookmarks (/Outlines) for effortless sidebar navigation".to_string());
            score -= 12;
        }
        if link_count == 0 {
            critique.push("Add clickable internal hyperlinks from Table of Contents and Index entries".to_string());
            score -= 10;
        }
        if fonts.len() < 2 || !has_font_descriptors {
            critique.push(format!(
                "Weak typographic hierarchy ({} font(s), embedded={has_font_descriptors}): pair a display serif, body serif, and sans micro-label font",
                fonts.len()
            ));
            score -= 15;
        }
        if embedded_images == 0 {
            critique.push("No embedded interior images detected; adding chapter photography or spot illustrations increases visual pop".to_string());
            score -= 8;
        }
    }

    let has_mixed_color_spaces = color_spaces.contains(&"DeviceCMYK") && color_spaces.contains(&"DeviceRGB");
    if has_mixed_color_spaces {
        critique.push("Mixed DeviceCMYK and DeviceRGB color spaces detected; normalize print interior to a single ICC/CMYK color space".to_string());
        score -= 5;
    }

    json!({
        "passed": findings.is_empty(),
        "sizeBytes": bytes.len(),
        "validHeader": valid_header,
        "hasEof": has_eof,
        "isEncrypted": is_encrypted,
        "pages": pages,
        "evenPageCount": pages > 0 && pages % 2 == 0,
        "hasOutlines": has_outlines,
        "hasTrimBox": has_trim_box,
        "hasBleedBox": has_bleed_box,
        "consistentTrim": consistent_trim,
        "distinctTrimBoxes": distinct_trims.iter().map(|(w, h)| json!([w, h])).collect::<Vec<_>>(),
        "linkAnnotations": link_count,
        "distinctFonts": fonts,
        "unembeddedStandardFonts": unembedded_std_fonts,
        "hasEmbeddedFonts": has_font_descriptors,
        "colorSpaces": color_spaces,
        "hasMixedColorSpaces": has_mixed_color_spaces,
        "hasTransparency": has_transparency,
        "embeddedImageCount": embedded_images,
        "mediaBoxPoints": mediabox.map(|(w, h)| json!([w, h])),
        "trimInches": trim_in.map(|(w, h)| json!([w, h])),
        "aestheticScore": score.clamp(0, 100),
        "directorCritique": critique,
        "findings": findings,
    })
}

/// Audits a PNG, JPEG, or WebP image binary for exact pixel dimensions, color space, print DPI,
/// Shannon byte-stream entropy, and flat geometric placeholder detection.
pub fn audit_image_bytes(bytes: &[u8]) -> Value {
    let entropy = compute_shannon_entropy(bytes);
    let eval_dims = |format: &str, w: u32, h: u32, color_info: &str| -> Value {
        let pixels = (w as f64) * (h as f64);
        let bpp = if pixels > 0.0 { ((bytes.len() as f64 / pixels) * 10000.0).round() / 10000.0 } else { 0.0 };
        let aspect = if h > 0 { ((w as f64 / h as f64) * 1000.0).round() / 1000.0 } else { 0.0 };
        let dpi_6x9 = ((w as f64 / 6.0).min(h as f64 / 9.0)).round() as u32;
        let print_300_ready = dpi_6x9 >= 300;
        let is_kdp_aspect = (aspect - 0.625).abs() <= 0.03;
        let likely_flat = (pixels >= 500_000.0 && bpp < 0.025) || (pixels >= 250_000.0 && entropy < 4.2 && bpp < 0.06);
        let mut critique = Vec::new();
        if likely_flat {
            critique.push(format!(
                "Low visual richness ({bpp} B/px, Shannon entropy {entropy} bits/B) suggests a flat geometric placeholder rather than rich cover photography/illustration"
            ));
        }
        if w == 1600 && h == 2560 && !print_300_ready {
            critique.push("Resolution is KDP eBook compliant (1600x2560) but below 300 DPI for 6x9 print".to_string());
        } else if w < 800 || h < 600 {
            critique.push(format!("Low resolution ({w}x{h}px); target >= 1600px on long edge for crisp print/retina rendering"));
        }
        json!({
            "passed": w > 0 && h > 0,
            "format": format,
            "colorInfo": color_info,
            "width": w,
            "height": h,
            "aspectRatio": aspect,
            "sizeBytes": bytes.len(),
            "bytesPerPixel": bpp,
            "shannonEntropyBits": entropy,
            "likelyFlatPlaceholder": likely_flat,
            "effectiveDpiAt6x9": dpi_6x9,
            "print300DpiReady": print_300_ready,
            "isKdpEbookCover": w == 1600 && h == 2560,
            "isKdpAspectRatio": is_kdp_aspect,
            "directorCritique": critique,
            "findings": Vec::<String>::new(),
        })
    };

    // 1. PNG
    if bytes.len() >= 26 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        let bit_depth = bytes[24];
        let color_type = match bytes[25] {
            0 => "Grayscale",
            2 => "RGB",
            3 => "IndexedPalette",
            4 => "GrayAlpha",
            6 => "RGBA",
            _ => "Unknown",
        };
        return eval_dims("png", w, h, &format!("{color_type}/{bit_depth}bit"));
    }

    // 2. JPEG (SOF0/1/2)
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut i = 2usize;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xFF { i += 1; continue; }
            let marker = bytes[i + 1];
            if matches!(marker, 0xC0..=0xC2) {
                let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
                let mode = if marker == 0xC2 { "Progressive" } else { "Baseline" };
                return eval_dims("jpeg", w, h, mode);
            }
            if i + 3 >= bytes.len() { break; }
            let seg_len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
            if seg_len < 2 { break; }
            i += 2 + seg_len;
        }
    }

    // 3. WebP (RIFF....WEBP -> VP8X / VP8L / VP8 )
    if bytes.len() >= 30 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let chunk = &bytes[12..16];
        if chunk == b"VP8X" {
            let w = 1 + (bytes[24] as u32 | ((bytes[25] as u32) << 8) | ((bytes[26] as u32) << 16));
            let h = 1 + (bytes[27] as u32 | ((bytes[28] as u32) << 8) | ((bytes[29] as u32) << 16));
            return eval_dims("webp", w, h, "VP8X");
        } else if chunk == b"VP8L" && bytes[20] == 0x2F {
            let b0 = bytes[21] as u32;
            let b1 = bytes[22] as u32;
            let b2 = bytes[23] as u32;
            let b3 = bytes[24] as u32;
            let w = 1 + (b0 | ((b1 & 0x3F) << 8));
            let h = 1 + (((b1 & 0xC0) >> 6) | (b2 << 2) | ((b3 & 0x0F) << 10));
            return eval_dims("webp", w, h, "VP8L-Lossless");
        } else if chunk == b"VP8 " && bytes[23] == 0x9D && bytes[24] == 0x01 && bytes[25] == 0x2A {
            let w = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF) as u32;
            let h = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF) as u32;
            return eval_dims("webp", w, h, "VP8-Lossy");
        }
    }

    json!({
        "passed": false,
        "format": "unknown",
        "sizeBytes": bytes.len(),
        "shannonEntropyBits": entropy,
        "findings": ["Unrecognized or truncated PNG/JPEG/WebP image header"],
    })
}

/// Audits an EPUB 3.0 ZIP container: uncompressed first `mimetype`, ZIP EOCD truncation check,
/// `META-INF/container.xml`, OPF package, EPUB 3 navigation doc, and stylesheet presence.
pub fn audit_epub_bytes(bytes: &[u8]) -> Value {
    let mut findings: Vec<String> = Vec::new();
    let mut critique: Vec<String> = Vec::new();
    let is_zip = bytes.len() >= 38 && &bytes[0..4] == b"PK\x03\x04";
    let has_eocd = find_subslice(bytes, b"PK\x05\x06").is_some();
    let mut mimetype_stored_first = false;
    if !is_zip {
        findings.push("Not a valid ZIP/EPUB archive".to_string());
    } else {
        let comp_method = u16::from_le_bytes([bytes[8], bytes[9]]);
        let name_len = u16::from_le_bytes([bytes[26], bytes[27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[28], bytes[29]]) as usize;
        let name_end = 30 + name_len;
        let data_start = name_end + extra_len;
        let data_end = data_start + 20;
        if data_end <= bytes.len()
            && comp_method == 0
            && &bytes[30..name_end] == b"mimetype"
            && &bytes[data_start..data_end] == b"application/epub+zip"
        {
            mimetype_stored_first = true;
        } else {
            findings.push("First ZIP entry must be uncompressed 'mimetype' containing 'application/epub+zip'".to_string());
        }
    }
    let has_container = find_subslice(bytes, b"META-INF/container.xml").is_some();
    let has_opf = find_subslice(bytes, b".opf").is_some();
    let has_nav = find_subslice(bytes, b"nav.xhtml").is_some() || find_subslice(bytes, b"toc.ncx").is_some();
    let has_css = find_subslice(bytes, b".css").is_some();
    if !has_container { findings.push("Missing META-INF/container.xml".to_string()); }
    if !has_opf { findings.push("Missing OPF package document".to_string()); }
    if !has_nav { critique.push("EPUB navigation document (nav.xhtml / toc.ncx) not detected".to_string()); }
    if !has_css { critique.push("No CSS stylesheet detected inside EPUB package".to_string()); }
    if is_zip && !has_eocd {
        critique.push("ZIP End-of-Central-Directory (EOCD) signature absent; verify archive is not truncated".to_string());
    }
    json!({
        "passed": findings.is_empty(),
        "sizeBytes": bytes.len(),
        "mimetypeStoredFirst": mimetype_stored_first,
        "hasZipEocd": has_eocd,
        "hasContainerXml": has_container,
        "hasOpf": has_opf,
        "hasNavigationDoc": has_nav,
        "hasStylesheet": has_css,
        "directorCritique": critique,
        "findings": findings,
    })
}

/// Audits an OOXML `.docx` ZIP binary (`abookcompiler` export) for ZIP/EOCD integrity,
/// `[Content_Types].xml`, `_rels/.rels`, `word/document.xml`, and `word/styles.xml`.
pub fn audit_docx_bytes(bytes: &[u8]) -> Value {
    let mut findings: Vec<String> = Vec::new();
    let mut critique: Vec<String> = Vec::new();
    let is_zip = bytes.len() >= 30 && &bytes[0..4] == b"PK\x03\x04";
    let has_eocd = find_subslice(bytes, b"PK\x05\x06").is_some();
    let has_content_types = find_subslice(bytes, b"[Content_Types].xml").is_some();
    let has_rels = find_subslice(bytes, b"_rels/.rels").is_some();
    let has_document_xml = find_subslice(bytes, b"word/document.xml").is_some();
    let has_styles_xml = find_subslice(bytes, b"word/styles.xml").is_some();
    if !is_zip {
        findings.push("Not a valid ZIP/OOXML .docx archive".to_string());
    }
    if is_zip && !has_eocd {
        findings.push("ZIP End-of-Central-Directory (EOCD) missing; .docx archive may be truncated".to_string());
    }
    if !has_content_types { findings.push("Missing [Content_Types].xml in .docx archive".to_string()); }
    if !has_rels { findings.push("Missing _rels/.rels in .docx archive".to_string()); }
    if !has_document_xml { findings.push("Missing word/document.xml in .docx archive".to_string()); }
    if !has_styles_xml {
        critique.push("[P1 POLISH · DOCX] word/styles.xml not detected; include explicit heading & body styles".to_string());
    }
    json!({
        "passed": findings.is_empty(),
        "format": "docx",
        "sizeBytes": bytes.len(),
        "hasZipEocd": has_eocd,
        "hasContentTypes": has_content_types,
        "hasRels": has_rels,
        "hasDocumentXml": has_document_xml,
        "hasStylesXml": has_styles_xml,
        "directorCritique": critique,
        "findings": findings,
    })
}

/// Verifies whether a paperback wrap PDF's MediaBox matches `expectedWrapSpec.fullWrapInches` (±0.05").
pub fn verify_wrap_matches_interior(wrap_audit: &Value, expected_wrap_spec: &Value) -> Result<(), String> {
    let Some(actual) = wrap_audit.get("trimInches").and_then(Value::as_array) else {
        return Err("Paperback wrap PDF missing MediaBox dimensions".to_string());
    };
    let Some(expected) = expected_wrap_spec.get("fullWrapInches").and_then(Value::as_array) else {
        return Ok(());
    };
    if actual.len() < 2 || expected.len() < 2 {
        return Ok(());
    }
    let (aw, ah) = (actual[0].as_f64().unwrap_or(0.0), actual[1].as_f64().unwrap_or(0.0));
    let (ew, eh) = (expected[0].as_f64().unwrap_or(0.0), expected[1].as_f64().unwrap_or(0.0));
    if (aw - ew).abs() > 0.05 || (ah - eh).abs() > 0.05 {
        return Err(format!(
            "Paperback wrap MediaBox {aw:.3}\"x{ah:.3}\" does not match interior spine math {ew:.3}\"x{eh:.3}\" (rebuild wrap for current page count)"
        ));
    }
    Ok(())
}

/// Synthesizes a 6-pillar Creative Director's Editorial Sweep scorecard unifying binary print/digital
/// production audits, chapter art richness, and live `heav3ns_pass` design craft health.
pub fn synthesize_director_sweep(
    pdfs: &[Value],
    epubs: &[Value],
    images: &[Value],
    chapter_art_count: usize,
    chapter_art_flat_count: usize,
    blocking_findings: &[String],
    design_health: Option<&Value>,
) -> Value {
    let mut notes: Vec<String> = Vec::new();
    let mut p_typo: i32 = 100;
    let mut p_grid: i32 = 100;
    let mut p_pop: i32 = 100;
    let mut p_nav: i32 = 100;
    let mut p_prod: i32 = 100;

    let interior = pdfs.iter().find(|p| {
        let f = p.get("file").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
        !f.contains("cover") && !f.contains("wrap")
    });
    let mut typo_ok = false;
    let mut nav_ok = false;

    if let Some(int) = interior {
        let a = &int["audit"];
        let font_n = a.get("distinctFonts").and_then(Value::as_array).map(|v| v.len()).unwrap_or(0);
        let emb = a.get("hasEmbeddedFonts").and_then(Value::as_bool).unwrap_or(false);
        let unemb_n = a.get("unembeddedStandardFonts").and_then(Value::as_array).map(|v| v.len()).unwrap_or(0);
        let consistent = a.get("consistentTrim").and_then(Value::as_bool).unwrap_or(true);
        let has_outlines = a.get("hasOutlines").and_then(Value::as_bool).unwrap_or(false);
        let links = a.get("linkAnnotations").and_then(Value::as_u64).unwrap_or(0);
        let img_n = a.get("embeddedImageCount").and_then(Value::as_u64).unwrap_or(0);

        typo_ok = font_n >= 2 && emb && unemb_n == 0;
        nav_ok = has_outlines && links > 0;
        if font_n < 2 || !emb { p_typo -= 25; }
        if unemb_n > 0 { p_typo -= 15; p_prod -= 15; }
        if !consistent { p_grid -= 25; p_prod -= 15; }
        if !has_outlines { p_nav -= 30; }
        if links == 0 { p_nav -= 20; }
        if img_n == 0 { p_pop -= 12; }

        if let Some(arr) = a.get("directorCritique").and_then(Value::as_array) {
            for c in arr {
                if let Some(s) = c.as_str() {
                    notes.push(format!("[P1 POLISH · Interior] {s}"));
                }
            }
        }
    } else {
        p_typo -= 40;
        p_grid -= 40;
        p_nav -= 40;
        p_prod -= 50;
        notes.push("[P0 BLOCKER · Interior] Missing interior PDF deliverable in dist/".to_string());
    }

    let mut cover_pop_ok = false;
    for img in images {
        let a = &img["audit"];
        let is_ebook = a.get("isKdpEbookCover").and_then(Value::as_bool).unwrap_or(false);
        let flat = a.get("likelyFlatPlaceholder").and_then(Value::as_bool).unwrap_or(false);
        if is_ebook && !flat {
            cover_pop_ok = true;
        }
        if flat {
            p_pop -= 30;
            notes.push(format!(
                "[P0 BLOCKER · Cover Pop] {}: flat low-entropy placeholder detected; replace with rich artwork/photography",
                img["file"].as_str().unwrap_or("cover")
            ));
        }
    }
    if chapter_art_count == 0 {
        p_pop -= 8;
        notes.push("[P2 ELEVATION · Visual Pop] assets/chapters/ has 0 chapter photos; adding bespoke chapter photography elevates bookstore appeal".to_string());
    } else if chapter_art_flat_count > 0 {
        p_pop -= (chapter_art_flat_count as i32 * 8).min(24);
        notes.push(format!("[P1 POLISH · Chapter Art] {chapter_art_flat_count}/{chapter_art_count} chapter images look like flat placeholders; replace with rich photography"));
    }

    for f in blocking_findings {
        p_prod -= 18;
        notes.insert(0, format!("[P0 BLOCKER · Production] {f}"));
    }

    // Live coupling with native `heav3ns_pass` UI/CSS/HTML design health
    let mut design_craft_clean = true;
    if let Some(dh) = design_health {
        let files_scanned = dh.get("filesScanned").and_then(Value::as_u64).unwrap_or(0);
        if files_scanned > 0 {
            let d_score = dh.get("score").and_then(Value::as_i64).unwrap_or(100) as i32;
            let d_errors = dh.get("errorCount").and_then(Value::as_u64).unwrap_or(0);
            if d_errors > 0 {
                design_craft_clean = false;
                p_pop = p_pop.min(74);
                notes.push(format!(
                    "[P0 BLOCKER · Design Craft] heav3ns_pass detected {d_errors} blocking WCAG/design error(s) (score {d_score}/100); run heav3ns_pass(action='check') and remediate"
                ));
            } else if d_score < 85 {
                p_grid = p_grid.min(d_score + 5);
                notes.push(format!(
                    "[P1 POLISH · Design Craft] heav3ns_pass design health is {d_score}/100; fix topRemediationImpact items to reach A+ craft"
                ));
            }
        }
    }

    let p_typo = p_typo.clamp(0, 100);
    let p_grid = p_grid.clamp(0, 100);
    let p_pop = p_pop.clamp(0, 100);
    let p_nav = p_nav.clamp(0, 100);
    let p_prod = p_prod.clamp(0, 100);
    let p_appeal = ((p_typo as f64 * 0.25)
        + (p_grid as f64 * 0.15)
        + (p_pop as f64 * 0.30)
        + (p_nav as f64 * 0.10)
        + (p_prod as f64 * 0.20))
        .round() as i32;

    let mut final_score = ((p_typo as f64 * 0.20)
        + (p_grid as f64 * 0.15)
        + (p_pop as f64 * 0.20)
        + (p_nav as f64 * 0.15)
        + (p_prod as f64 * 0.20)
        + (p_appeal as f64 * 0.10))
        .round() as i32;

    if !blocking_findings.is_empty() {
        final_score = final_score.min(68);
    } else if !design_craft_clean {
        final_score = final_score.min(76);
    }
    let final_score = final_score.clamp(0, 100);

    let grade = if blocking_findings.is_empty() && design_craft_clean && final_score >= 92 {
        "A+ BOOKSTORE_READY"
    } else if blocking_findings.is_empty() && design_craft_clean && final_score >= 82 {
        "A PUBLICATION_READY"
    } else if blocking_findings.is_empty() && final_score >= 70 {
        "B NEEDS_VISUAL_POLISH"
    } else {
        "C REWORK_REQUIRED"
    };

    json!({
        "directorGrade": grade,
        "overallAestheticScore": final_score,
        "chapterArtCount": chapter_art_count,
        "chapterArtFlatCount": chapter_art_flat_count,
        "pillars": {
            "typographicVoice": p_typo,
            "whitespaceAndGrid": p_grid,
            "focalContrastAndPop": p_pop,
            "navigationErgonomics": p_nav,
            "productionFidelity": p_prod,
            "bookstoreAppeal": p_appeal,
        },
        "tasteChecklist": {
            "typographyHierarchy": typo_ok,
            "navigationErgonomics": nav_ok,
            "coverVisualPop": cover_pop_ok,
            "epubPackaged": !epubs.is_empty(),
            "printGeometryClean": blocking_findings.is_empty(),
            "designCraftClean": design_craft_clean,
        },
        "designHealth": design_health.cloned().unwrap_or(Value::Null),
        "directorNotes": notes,
    })
}
