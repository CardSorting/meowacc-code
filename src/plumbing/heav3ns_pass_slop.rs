// [LAYER: PLUMBING]
//! Pure-Rust 31-rule AI Slop detector migrated natively from `heav3ns-pass/src/rules/slop.mjs`.
//! Stateless leaf module — zero filesystem I/O, zero external regex crates.

use crate::plumbing::heav3ns_pass_color::parse_css_color;
use crate::plumbing::heav3ns_pass_config::{DesignFinding, Heav3nsPassConfig};
use std::collections::HashMap;

const OVERUSED_FONTS: &[&str] = &[
    "inter",
    "roboto",
    "fraunces",
    "geist",
    "plus jakarta sans",
    "space grotesk",
];

const TASTEFUL_DEFAULT_FONTS: &[&str] = &[
    "bricolage grotesque",
    "manrope",
    "satoshi",
    "general sans",
    "newsreader",
    "playfair display",
    "syne",
    "montserrat",
    "poppins",
];

const TASTEFUL_SLOP_COPY: &[&str] = &[
    "thoughtfully crafted",
    "no fluff",
    "built for people who",
    "available for work",
    "designed with intention",
];

const FAKE_PLACEHOLDER_DATA: &[&str] = &[
    "$123,456",
    "john doe",
    "jane doe",
    "acme corp",
    "trusted by 10,000+",
    "10x faster",
];

const UI_CHROME_EMOJIS: &[char] = &['🚀', '✨', '🔥', '💡', '⚡', '🎯', '🏠', '🎉', '👋'];

const BUZZWORDS: &[&str] = &[
    "supercharge",
    "revolutionize",
    "unleash",
    "game-changer",
    "game changer",
    "game-changing",
    "next-gen",
    "next-generation",
    "elevate your",
    "seamlessly integrate",
    "seamless workflow",
    "seamless experience",
    "cutting-edge",
    "unlock the power",
    "reimagine",
    "ai-powered future",
    "10x your",
];

const THEATER_SLOP: &[&str] = &[
    "built for the future",
    "crafted with precision",
    "crafted with care",
    "crafted with passion",
    "designed for modern teams",
    "redefining what's possible",
    "redefining whats possible",
];

pub fn extract_css_prop_value<'a>(line: &'a str, prop: &str) -> Option<&'a str> {
    let lower = line.to_ascii_lowercase();
    let needle = format!("{prop}:");
    let idx = lower.find(&needle)?;
    if idx > 0 {
        let prev = lower.as_bytes()[idx - 1];
        if prev.is_ascii_alphanumeric() || prev == b'-' {
            return None;
        }
    }
    let rest = &line[idx + needle.len()..];
    let end = rest.find([';', '}']).unwrap_or(rest.len());
    Some(rest[..end].trim())
}

fn contains_word_phrase(haystack_lower: &str, phrase: &str) -> bool {
    let mut pos = 0usize;
    while let Some(rel) = haystack_lower[pos..].find(phrase) {
        let start = pos + rel;
        let end = start + phrase.len();
        let left_ok = start == 0 || !haystack_lower.as_bytes()[start - 1].is_ascii_alphanumeric();
        let right_ok = end == haystack_lower.len() || !haystack_lower.as_bytes()[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        pos = start + 1;
    }
    false
}

fn extract_hex_tokens(s: &str) -> Vec<&str> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'#' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                i += 1;
            }
            let len = i - start - 1;
            if matches!(len, 3 | 4 | 6 | 8) {
                out.push(&s[start..i]);
            }
        } else {
            i += 1;
        }
    }
    out
}

fn parse_px_or_rem(val: &str) -> Option<f64> {
    let v = val.trim().to_ascii_lowercase();
    if let Some(n) = v.strip_suffix("rem") {
        n.trim().parse::<f64>().ok().map(|x| x * 16.0)
    } else if let Some(n) = v.strip_suffix("px") {
        n.trim().parse::<f64>().ok()
    } else {
        None
    }
}

struct SlopEmitter<'a> {
    lines: &'a [&'a str],
    rel_file: &'a str,
    immediate_only: bool,
    cfg: &'a Heav3nsPassConfig,
    out: &'a mut Vec<DesignFinding>,
}

impl<'a> SlopEmitter<'a> {
    fn push(&mut self, rule_id: &str, sev: &str, flags: (bool, bool), line_idx: usize, msg: String) {
        let (immediate, fixable) = flags;
        if (self.immediate_only && !immediate) || self.cfg.is_rule_off(rule_id) {
            return;
        }
        let eff_sev = self.cfg.severity_override(rule_id).unwrap_or(sev);
        let cur = self.lines.get(line_idx).copied().unwrap_or("");
        self.out.push(DesignFinding {
            rule_id: rule_id.to_string(),
            category: "slop".to_string(),
            severity: eff_sev.to_string(),
            file: self.rel_file.to_string(),
            line: line_idx + 1,
            message: msg,
            fixable,
            immediate,
            snippet: cur.trim().chars().take(120).collect(),
        });
    }
}

#[derive(Default)]
struct SlopFileState {
    backdrop_count: usize,
    em_dash_count: usize,
    first_em_dash_line: usize,
    body_font_px: Option<f64>,
    h1_font_px: Option<(f64, usize)>,
    in_body_block: bool,
    in_h1_block: bool,
    spacing_counts: HashMap<String, usize>,
    spacing_total: usize,
    first_spacing_line: usize,
}

fn scan_slop_fonts_and_colors(
    emit: &mut SlopEmitter<'_>,
    idx: usize,
    line: &str,
    l: &str,
    cfg: &Heav3nsPassConfig,
) {
    if l.contains("lorem ipsum") {
        emit.push("placeholder-lorem-copy", "error", (true, false), idx, "Placeholder 'Lorem ipsum' copy left in deliverable.".into());
    }
    if l.contains("font-family") || l.contains("fonts.googleapis.com") || l.contains("font-inter") || l.contains("font-roboto") || l.contains("font-geist") {
        for &font in OVERUSED_FONTS {
            if cfg.allows_value("overused-font", font) { continue; }
            let plus_form = font.replace(' ', "+");
            if contains_word_phrase(l, font) || l.contains(&plus_form) {
                emit.push("overused-font", "warning", (true, false), idx, format!("Overused default font \"{font}\" detected. Choose a distinctive typeface or allowlist it in .heav3ns.json."));
                break;
            }
        }
    }
    if l.contains("font-family") || l.contains("fonts.googleapis.com") {
        for &font in TASTEFUL_DEFAULT_FONTS {
            if cfg.allows_value("tasteful-default-font", font) { continue; }
            let plus_form = font.replace(' ', "+");
            if contains_word_phrase(l, font) || l.contains(&plus_form) {
                emit.push("tasteful-default-font", "advisory", (false, false), idx, format!("Wave-2 tasteful-default font \"{font}\" detected. Confirm it belongs to this subject's world or allowlist via sauce-allow / .heav3ns.json."));
                break;
            }
        }
    }
    if l.contains("feturbulence") || l.contains("grain-overlay") || l.contains("noise-overlay") || l.contains("noise.svg") {
        emit.push("grain-overlay-slop", "advisory", (false, false), idx, "Full-page noise/grain film detected. Apply subtle grain only on a dedicated shader/3D canvas (Earned Atmosphere), never over text.".into());
    }
    if l.contains("background-clip: text") || l.contains("background-clip:text") || l.contains("bg-clip-text") {
        emit.push("gradient-text", "warning", (true, false), idx, "Gradient text detected (`background-clip: text` / `bg-clip-text`). Use solid ink with typographic hierarchy.".into());
    }
    if (l.contains("from-purple-") || l.contains("from-violet-") || l.contains("from-indigo-"))
        && (l.contains("to-blue-") || l.contains("to-cyan-") || l.contains("to-pink-") || l.contains("to-fuchsia-") || l.contains("to-purple-") || l.contains("to-violet-"))
    {
        emit.push("ai-color-palette", "warning", (true, false), idx, "AI cliché purple/violet Tailwind gradient detected.".into());
    } else if l.contains("linear-gradient(") {
        let hexes = extract_hex_tokens(line);
        let (mut has_purple, mut has_cyan) = (false, false);
        for h in &hexes {
            if let Some(c) = parse_css_color(h) {
                let (p, cy) = c.is_ai_purple_or_cyan();
                has_purple |= p;
                has_cyan |= cy;
            }
        }
        if has_purple && (has_cyan || hexes.len() >= 2) {
            emit.push("ai-color-palette", "warning", (true, false), idx, "Purple/cyan linear-gradient detected — high-signal AI palette cliché.".into());
        }
    } else if let Some(col) = extract_css_prop_value(line, "color") {
        if parse_css_color(col).is_some_and(|rgb| rgb.is_ai_slop_purple()) {
            emit.push("ai-color-palette", "warning", (true, false), idx, format!("AI-slop neon purple/indigo hue detected (`{col}`)."));
        }
    }
    if (l.contains("body") || l.contains(":root") || l.contains("html")) && l.contains("background") {
        if let Some(bg) = extract_css_prop_value(line, "background-color").or_else(|| extract_css_prop_value(line, "background")) {
            let tok = bg.split_whitespace().next().unwrap_or(bg);
            if parse_css_color(tok).is_some_and(|c| c.is_cream_palette()) {
                emit.push("cream-palette", "advisory", (false, false), idx, format!("Warm cream/beige page canvas ({tok}) detected; ensure it is required by the brief."));
            }
        }
    }
}

fn scan_slop_style_and_effects(
    emit: &mut SlopEmitter<'_>,
    idx: usize,
    line: &str,
    l: &str,
    is_style: bool,
    st: &mut SlopFileState,
) {
    let has_rounded = l.contains("rounded") || l.contains("border-radius");
    if (has_rounded && (l.contains("border-l-2") || l.contains("border-l-4") || l.contains("border-l-8") || l.contains("border-r-2") || l.contains("border-r-4") || l.contains("border-r-8")))
        || (l.contains("border-left:") && l.contains("border-radius:"))
        || (l.contains("border-right:") && l.contains("border-radius:"))
    {
        emit.push("side-tab", "warning", (true, false), idx, "Side-tab accent border on a rounded container. Use a full border or subtle tint.".into());
    }
    if (l.contains("border-top:") || l.contains("border-bottom:")) && l.contains("border-radius:") && (l.contains("3px") || l.contains("4px") || l.contains("5px") || l.contains("6px")) {
        emit.push("border-accent-on-rounded", "warning", (false, false), idx, "Thick single-edge border (`border-top`/`border-bottom`) on a rounded card clashes with corner geometry.".into());
    }
    if l.contains("animate-bounce") || (l.contains("cubic-bezier(") && (l.contains(", -") || l.contains(",-"))) {
        emit.push("bounce-easing", "advisory", (false, true), idx, "Overshoot/bounce easing detected. Prefer exponential ease-out `cubic-bezier(0.16, 1, 0.3, 1)`.".into());
    }
    if l.contains("rounded-full") && (l.contains("animate-ping") || l.contains("animate-pulse")) {
        emit.push("pulsing-dot", "warning", (true, false), idx, "Decorative pulsing/pinging status dot detected. Reserve pulse for live streaming telemetry.".into());
    }
    if l.contains("blinking-cursor") || l.contains("blinking_cursor") || l.contains("typewriter-cursor") || l.contains("cursor-blink") {
        emit.push("blinking-cursor", "advisory", (false, false), idx, "Decorative blinking cursor class/animation detected outside a real input field.".into());
    }
    if let Some(sh) = extract_css_prop_value(line, "box-shadow") {
        let shl = sh.to_ascii_lowercase();
        if shl.starts_with("0 0 ") || shl.starts_with("0px 0px ") {
            let hexes = extract_hex_tokens(sh);
            let colored = hexes.iter().any(|h| parse_css_color(h).is_some_and(|c| (c.r - c.g).abs() > 8.0 || (c.g - c.b).abs() > 8.0))
                || shl.contains("rgba(139,") || shl.contains("rgba(124,") || shl.contains("rgba(99,") || shl.contains("rgba(6,");
            if colored {
                emit.push("dark-glow", "warning", (true, false), idx, "Zero-offset colored glow shadow (`box-shadow: 0 0 ...`). Use directional neutral elevation.".into());
            }
        }
    }
    if (l.contains("blur-2xl") || l.contains("blur-3xl")) && (l.contains("rounded-full") || l.contains("pointer-events-none")) {
        emit.push("radial-halo", "warning", (false, false), idx, "Ambient blurred halo orb (`blur-2xl`/`blur-3xl`) detected. Remove decorative glow blobs.".into());
    }
    if l.contains("radial-gradient(") && l.contains("transparent") && (l.contains("#7c3aed") || l.contains("#8b5cf6") || l.contains("#6366f1") || l.contains("#06b6d4") || l.contains("rgba(124,")) {
        emit.push("radial-spotlight-glow", "warning", (false, false), idx, "Decorative purple/cyan radial spotlight gradient detected.".into());
    }
    if l.contains("<marquee") || l.contains("animate-marquee") || l.contains("marquee-track") || l.contains("infinite-marquee") {
        emit.push("marquee", "warning", (false, false), idx, "Auto-scrolling marquee detected. Prefer a static, scannable layout.".into());
    }
    if let Some(fs) = extract_css_prop_value(line, "font-size") {
        if let Some(px) = parse_px_or_rem(fs) {
            if px > 96.0 {
                emit.push("oversized-h1", "warning", (false, false), idx, format!("Oversized font-size (`{fs}` > 6rem / 96px). Verify wrapping and above-the-fold framing."));
            }
            if st.in_body_block { st.body_font_px = Some(px); }
            if st.in_h1_block { st.h1_font_px = Some((px, idx)); }
        }
    }
    if let Some(ls) = extract_css_prop_value(line, "letter-spacing") {
        if ls.strip_suffix("em").and_then(|n| n.trim().parse::<f64>().ok()).is_some_and(|em| em < -0.04) {
            emit.push("extreme-negative-tracking", "warning", (true, true), idx, format!("Crushed letter-spacing (`{ls}`). Craft floor minimum is -0.04em."));
        }
    }
    if l.contains("border") && (l.contains("shadow-xl") || l.contains("shadow-2xl")) && l.contains("class") {
        emit.push("gpt-thin-border-wide-shadow", "advisory", (false, false), idx, "Double elevation (`border` + `shadow-xl`/`shadow-2xl`). Commit to either border or shadow.".into());
    }
    if l.contains("repeating-linear-gradient(") {
        emit.push("repeating-stripes-gradient", "advisory", (false, false), idx, "Decorative `repeating-linear-gradient` stripe pattern detected.".into());
    }
    if l.contains("1px, transparent 1px") && l.matches("linear-gradient(").count() >= 2 {
        emit.push("codex-grid-background", "advisory", (false, false), idx, "Decorative two-axis CSS grid-line background detected.".into());
    }
    if l.contains("backdrop-filter") && l.contains("blur(") { st.backdrop_count += 1; }
    if is_style {
        let trimmed = l.trim();
        if trimmed.starts_with("body") && trimmed.contains('{') { st.in_body_block = true; }
        if trimmed.starts_with("h1") && trimmed.contains('{') { st.in_h1_block = true; }
        if trimmed.contains('}') {
            st.in_body_block = false;
            st.in_h1_block = false;
        }
    }
    for tok in line.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ';')) {
        if let Some(step) = tok.strip_prefix("gap-").or_else(|| tok.strip_prefix("p-")).or_else(|| tok.strip_prefix("m-")) {
            if !step.is_empty() && step.bytes().all(|b| b.is_ascii_digit()) {
                if st.spacing_total == 0 { st.first_spacing_line = idx; }
                st.spacing_total += 1;
                *st.spacing_counts.entry(step.to_string()).or_insert(0) += 1;
            }
        }
    }
}

fn scan_slop_markup_copy(
    emit: &mut SlopEmitter<'_>,
    lines: &[&str],
    idx: usize,
    line: &str,
    l: &str,
    st: &mut SlopFileState,
) {
    if l.contains("eyebrow") || l.contains("hero-badge") || l.contains("hero-pill") {
        emit.push("hero-eyebrow-chip", "warning", (true, false), idx, "Hero eyebrow/pill badge detected above heading. Delete the kicker and lead with the headline.".into());
    }
    if l.contains("uppercase") && (l.contains("tracking-wider") || l.contains("tracking-widest")) {
        let next_l = lines.get(idx + 1).map(|s| s.to_ascii_lowercase()).unwrap_or_default();
        if l.contains("<h1") || l.contains("<h2") || l.contains("<h3") || next_l.contains("<h1") || next_l.contains("<h2") || next_l.contains("<h3") {
            emit.push("kicker-above-heading", "warning", (true, false), idx, "Uppercase tracked kicker label directly above a heading. Let the heading lead.".into());
        }
    }
    if l.contains("section-number") || ((l.contains(">01<") || l.contains(">02<") || l.contains(">03<")) && lines.get(idx + 1).is_some_and(|n| n.to_ascii_lowercase().contains("<h"))) {
        emit.push("numbered-section-labels", "advisory", (false, false), idx, "Decorative `01`/`02` section marker above heading.".into());
    }
    if (l.contains("w-10") || l.contains("w-12") || l.contains("size-10") || l.contains("size-12")) && (l.contains("rounded-lg") || l.contains("rounded-xl") || l.contains("rounded-2xl")) && (l.contains("<svg") || l.contains("icon")) {
        emit.push("icon-tile-stack", "warning", (false, false), idx, "Rounded-square icon tile stacked above card heading. Vary visual structure.".into());
    }
    if l.contains("<h1") && l.contains("font-serif") && l.contains("italic") {
        emit.push("italic-serif-display", "advisory", (false, false), idx, "Formulaic italic-serif accent word inside `<h1>` display headline.".into());
    }
    for &bw in BUZZWORDS {
        if contains_word_phrase(l, bw) {
            emit.push("marketing-buzzword", "warning", (false, false), idx, format!("Generic marketing buzzword \"{bw}\". Replace with concrete product language."));
            break;
        }
    }
    for &th in THEATER_SLOP {
        if l.contains(th) {
            emit.push("theater-slop-phrase", "advisory", (false, false), idx, format!("Empty theater copy \"{th}\". Replace with factual product truth."));
            break;
        }
    }
    if (line.contains("Not just ") || line.contains("Not merely ") || line.contains("Not only "))
        && (line.contains(". It's ") || line.contains(". Its ") || line.contains(". We're ") || line.contains(". A "))
    {
        emit.push("aphoristic-cadence", "advisory", (false, false), idx, "Aphoristic AI copy cadence ('Not just X. It's Y.'). State what the product does directly.".into());
    }
    for &tc in TASTEFUL_SLOP_COPY {
        if l.contains(tc) {
            emit.push("tasteful-slop-copy", "advisory", (false, false), idx, format!("Wave-2 tasteful-default copy \"{tc}\". State specifically what, for whom, and from when."));
            break;
        }
    }
    for &fp in FAKE_PLACEHOLDER_DATA {
        if l.contains(fp) {
            emit.push("fake-placeholder-data", "error", (true, false), idx, format!("Fake placeholder datum \"{fp}\" left in UI output. Replace with real domain content."));
            break;
        }
    }
    if (l.contains("<span") || l.contains("<p") || l.contains("<div"))
        && ((line.contains("[ ") && line.contains(" ]")) || line.contains("(01)") || line.contains("(02)") || line.contains("(03)") || line.contains("(04)"))
    {
        emit.push("bracket-section-label", "advisory", (false, false), idx, "Wave-2 decorative bracketed section label (`[ Work ]` / `(04)`). Let the heading carry the section.".into());
    }
    if (l.contains("<button") || l.contains("<h1") || l.contains("<h2") || l.contains("<h3") || l.contains("<nav") || l.contains("<a "))
        && line.chars().any(|c| UI_CHROME_EMOJIS.contains(&c))
    {
        emit.push("emoji-in-ui-chrome", "error", (true, false), idx, "Emoji used as UI chrome icon in button/heading/nav. Use one consistent line icon set or plain text.".into());
    }
    if (l.contains("<h1") || l.contains("<h2")) && l.contains("welcome back") {
        emit.push("greeting-page-title", "warning", (true, false), idx, "Dashboard title uses generic 'Welcome back' greeting. Make the heading answer the user's first question.".into());
    }
    if (l.contains("<button") || l.contains("<h1") || l.contains("<h2") || l.contains("toast")) && line.contains("!!") {
        emit.push("shout-exclamation-ui", "warning", (true, false), idx, "Double exclamation marks (`!!`) in UI chrome. Use calm, plain statements.".into());
    }
    let dashes = line.matches('—').count();
    if dashes > 0 {
        if st.em_dash_count == 0 { st.first_em_dash_line = idx; }
        st.em_dash_count += dashes;
    }
}

fn scan_slop_whole_file(
    emit: &mut SlopEmitter<'_>,
    lower_all: &str,
    lines: &[&str],
    is_markup: bool,
    st: &SlopFileState,
) {
    if is_markup {
        if lower_all.matches("class=\"card").count() + lower_all.matches("classname=\"card").count() >= 2 {
            for (idx, line) in lines.iter().enumerate() {
                let ll = line.to_ascii_lowercase();
                if ll.contains("card") && ll.contains("<div") {
                    let window = lines[idx..lines.len().min(idx + 5)].join(" ").to_ascii_lowercase();
                    if window.matches("card").count() >= 2 && !window.split("card").next().unwrap_or("").contains("</div>") {
                        emit.push("nested-cards", "warning", (true, false), idx, "Nested `.card` inside `.card` detected. Flatten hierarchy using spacing and typography.".into());
                        break;
                    }
                }
            }
        }
        if lower_all.contains("<svg") && lower_all.contains("viewbox") {
            let prims = lower_all.matches("<circle").count()
                + lower_all.matches("<rect").count()
                + lower_all.matches("<ellipse").count()
                + lower_all.matches("<polygon").count()
                + lower_all.matches("<line").count()
                + lower_all.matches("<path").count();
            if prims >= 14 {
                let svg_line = lines.iter().position(|l| l.to_ascii_lowercase().contains("<svg")).unwrap_or(0);
                emit.push("shape-assembled-illustration", "advisory", (false, false), svg_line, format!("Large inline SVG assembled from {prims} primitives. Verify it is not placeholder clip art."));
            }
        }
        if st.em_dash_count >= 6 {
            emit.push("em-dash-overuse", "advisory", (false, false), st.first_em_dash_line, format!("Em-dash overuse ({} occurrences in file). Tighten UI copy.", st.em_dash_count));
        }
    }
    if st.backdrop_count >= 4 {
        emit.push("glassmorphism-soup", "advisory", (false, false), 0, format!("{} `backdrop-filter: blur(...)` layers detected; simplify surface hierarchy.", st.backdrop_count));
    }
    if st.spacing_total >= 10 && st.spacing_counts.len() <= 2 {
        if let Some((step, count)) = st.spacing_counts.iter().max_by_key(|(_, &c)| c) {
            if (*count as f64) / (st.spacing_total as f64) >= 0.85 {
                emit.push("monotonous-spacing", "advisory", (false, false), st.first_spacing_line, format!("Monotonous spacing: {count}/{} utilities reuse scale step `{step}`.", st.spacing_total));
            }
        }
    }
    if let (Some(b_px), Some((h_px, h_line))) = (st.body_font_px, st.h1_font_px) {
        if b_px > 0.0 && (h_px / b_px) < 1.25 {
            emit.push("flat-type-hierarchy", "warning", (false, false), h_line, format!("Flat type hierarchy: `h1` ({h_px}px) is only {:.2}x body ({b_px}px). Use >= 1.5x contrast.", h_px / b_px));
        }
    }
}

/// Runs all 31 AI-slop rules over a single file's content.
#[allow(clippy::too_many_arguments)]
pub fn scan_slop_rules(
    content: &str,
    lines: &[&str],
    rel_file: &str,
    is_markup: bool,
    is_style: bool,
    immediate_only: bool,
    cfg: &Heav3nsPassConfig,
    out: &mut Vec<DesignFinding>,
) {
    let lower_all = content.to_ascii_lowercase();
    let mut emit = SlopEmitter { lines, rel_file, immediate_only, cfg, out };
    let mut state = SlopFileState::default();

    for (idx, &line) in lines.iter().enumerate() {
        let l = line.to_ascii_lowercase();
        scan_slop_fonts_and_colors(&mut emit, idx, line, &l, cfg);
        scan_slop_style_and_effects(&mut emit, idx, line, &l, is_style, &mut state);
        if is_markup {
            scan_slop_markup_copy(&mut emit, lines, idx, line, &l, &mut state);
        }
    }
    scan_slop_whole_file(&mut emit, &lower_all, lines, is_markup, &state);
}
