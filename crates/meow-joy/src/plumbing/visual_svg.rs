// [LAYER: PLUMBING]
//! Pure, deterministic, zero-dependency 16:9 SVG plate renderer for
//! "Show, Less Tell" visual documentation fallback.
//! Hard Invariant: 0% I/O, zero unsafe, zero external deps, strict XML escaping.

pub use crate::plumbing::visual_types::{
    ArenaCard, KpiCard, LanePanel, ScoreboardRow, VisualPlateKind, VisualPlateSpec, VisualTheme,
    render_mermaid_fallback,
};
use std::fmt::Write;

struct Palette {
    bg: &'static str,
    grid: &'static str,
    card_bg: &'static str,
    card_stroke: &'static str,
    fg: &'static str,
    muted: &'static str,
    cyan: &'static str,
    cyan_soft: &'static str,
    emerald: &'static str,
    emerald_soft: &'static str,
    coral: &'static str,
    coral_soft: &'static str,
    amber: &'static str,
    amber_soft: &'static str,
}

fn palette(theme: VisualTheme) -> Palette {
    match theme {
        VisualTheme::Dark => Palette {
            bg: "#0B1220",
            grid: "#162033",
            card_bg: "#111B2E",
            card_stroke: "#23324D",
            fg: "#F8FAFC",
            muted: "#94A3B8",
            cyan: "#38BDF8",
            cyan_soft: "#0E2A3F",
            emerald: "#10B981",
            emerald_soft: "#0A2E25",
            coral: "#F43F5E",
            coral_soft: "#33121E",
            amber: "#F59E0B",
            amber_soft: "#33250B",
        },
        VisualTheme::Light => Palette {
            bg: "#F8FAFC",
            grid: "#E2E8F0",
            card_bg: "#FFFFFF",
            card_stroke: "#CBD5E1",
            fg: "#0F172A",
            muted: "#475569",
            cyan: "#0284C7",
            cyan_soft: "#E0F2FE",
            emerald: "#059669",
            emerald_soft: "#D1FAE5",
            coral: "#E11D48",
            coral_soft: "#FFE4E6",
            amber: "#D97706",
            amber_soft: "#FEF3C7",
        },
    }
}

/// Strictly escapes XML character data and attribute values.
pub fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// UTF-8 safe single-line label truncation to prevent SVG text collisions.
pub fn fit_label(input: &str, max_chars: usize) -> String {
    let clean: String = input.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = clean.chars().count();
    if count <= max_chars || max_chars < 4 {
        return xml_escape(&clean);
    }
    let truncated: String = clean.chars().take(max_chars - 1).collect();
    xml_escape(&format!("{truncated}…"))
}

/// Renders a crisp, accessible, deterministic 1600×900 (16:9) SVG plate.
pub fn render_svg_plate(spec: &VisualPlateSpec, theme: VisualTheme) -> String {
    let p = palette(theme);
    let mut svg = String::with_capacity(8192);
    render_svg_canvas_open(&mut svg, &p, spec);
    render_svg_header(&mut svg, &p, spec);

    match &spec.kind {
        VisualPlateKind::Arena {
            cards,
            pipeline_steps,
        } => render_arena(&mut svg, &p, cards, pipeline_steps),
        VisualPlateKind::BeforeAfter { before, after } => {
            render_before_after(&mut svg, &p, before, after)
        }
        VisualPlateKind::DecisionGate {
            baseline_bug_steps,
            entry_label,
            gate_label,
            gate_sublabel,
            fast_path_label,
            fast_path_title,
            fast_path_pills,
            slow_path_label,
            slow_path_steps,
        } => render_decision_gate(
            &mut svg,
            &p,
            baseline_bug_steps,
            entry_label,
            gate_label,
            gate_sublabel,
            fast_path_label,
            fast_path_title,
            fast_path_pills,
            slow_path_label,
            slow_path_steps,
        ),
        VisualPlateKind::Scoreboard {
            baseline_legend,
            zenith_legend,
            rows,
            kpi_cards,
        } => render_scoreboard(
            &mut svg,
            &p,
            baseline_legend,
            zenith_legend,
            rows,
            kpi_cards,
        ),
    }

    // Subtle footer takeaway bar (Show, Less Tell single-sentence anchor + version stamp)
    let _ = writeln!(
        svg,
        r##"  <line x1="64" y1="844" x2="1536" y2="844" stroke="{stroke}" stroke-width="1"/>
  <text x="64" y="874" class="f-sans" font-size="15" font-weight="500" fill="{muted}">{takeaway}</text>
  <text x="1536" y="874" text-anchor="end" class="f-mono" font-size="13" fill="{muted}">MEOW-JOY · {ver} · SVG Fallback Plate</text>
</svg>"##,
        stroke = p.card_stroke,
        muted = p.muted,
        takeaway = fit_label(&spec.takeaway, 114),
        ver = fit_label(&spec.version, 16),
    );

    svg
}

fn render_svg_canvas_open(svg: &mut String, p: &Palette, spec: &VisualPlateSpec) {
    let _ = writeln!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 900" width="1600" height="900" role="img" aria-labelledby="title desc" data-plate-id="{id}" data-visual-version="{ver}">"##,
        id = xml_escape(&spec.id),
        ver = xml_escape(&spec.version),
    );
    let _ = writeln!(
        svg,
        "  <title id=\"title\">{}</title>",
        xml_escape(&spec.title)
    );
    let _ = writeln!(
        svg,
        "  <desc id=\"desc\">{}</desc>",
        xml_escape(&spec.takeaway)
    );
    let _ = writeln!(
        svg,
        r##"  <defs>
    <pattern id="grid" width="40" height="40" patternUnits="userSpaceOnUse">
      <path d="M 40 0 L 0 0 0 40" fill="none" stroke="{grid}" stroke-width="1"/>
    </pattern>
    <linearGradient id="zenithGrad" x1="0%" y1="0%" x2="100%" y2="0%">
      <stop offset="0%" stop-color="{emerald}"/>
      <stop offset="100%" stop-color="{cyan}"/>
    </linearGradient>
    <style>
      .f-sans {{ font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Inter, Roboto, sans-serif; }}
      .f-mono {{ font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace; }}
    </style>
  </defs>
  <rect width="1600" height="900" fill="{bg}"/>
  <rect width="1600" height="900" fill="url(#grid)" opacity="0.45"/>"##,
        grid = p.grid,
        emerald = p.emerald,
        cyan = p.cyan,
        bg = p.bg
    );
}

fn render_svg_header(svg: &mut String, p: &Palette, spec: &VisualPlateSpec) {
    let _ = writeln!(
        svg,
        r##"  <text x="64" y="88" class="f-sans" font-size="40" font-weight="800" fill="{fg}">{title}</text>
  <text x="64" y="126" class="f-sans" font-size="20" font-weight="500" fill="{cyan}">{sub}</text>"##,
        fg = p.fg,
        cyan = p.cyan,
        title = fit_label(&spec.title, 54),
        sub = fit_label(&spec.subtitle, 82),
    );
    if let Some(badge) = &spec.badge {
        let has_sub = spec
            .badge_sublabel
            .as_deref()
            .is_some_and(|s| !s.is_empty());
        let bh = if has_sub { 76 } else { 52 };
        let by = if has_sub { 50 } else { 60 };
        let _ = writeln!(
            svg,
            r##"  <rect x="1220" y="{by}" width="316" height="{bh}" rx="14" fill="{esoft}" stroke="{emerald}" stroke-width="2"/>
  <text x="1378" y="{ty}" text-anchor="middle" class="f-sans" font-size="24" font-weight="800" fill="{emerald}">{badge}</text>"##,
            by = by,
            bh = bh,
            esoft = p.emerald_soft,
            emerald = p.emerald,
            ty = by + 34,
            badge = fit_label(badge, 24),
        );
        if let Some(sub) = &spec.badge_sublabel {
            if !sub.is_empty() {
                let _ = writeln!(
                    svg,
                    r##"  <text x="1378" y="{sy}" text-anchor="middle" class="f-mono" font-size="14" fill="{muted}">{sub}</text>"##,
                    sy = by + 58,
                    muted = p.muted,
                    sub = fit_label(sub, 34),
                );
            }
        }
    }
}

fn render_arena(svg: &mut String, p: &Palette, cards: &[ArenaCard], pipeline_steps: &[String]) {
    let shown: Vec<&ArenaCard> = cards.iter().take(6).collect();
    let cols = if shown.len() <= 2 { 2 } else { 3 };
    let card_w = if cols == 2 { 716 } else { 468 };
    let gap_x = 34;
    let card_h = 224;
    let gap_y = 28;
    let start_x = 64;
    let start_y = 172;

    for (idx, card) in shown.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let x = start_x + col * (card_w + gap_x);
        let y = start_y + row * (card_h + gap_y);
        let accent = match idx % 4 {
            0 => p.cyan,
            1 => p.emerald,
            2 => p.amber,
            _ => p.cyan,
        };
        let _ = writeln!(
            svg,
            r##"  <rect x="{x}" y="{y}" width="{card_w}" height="{card_h}" rx="18" fill="{cbg}" stroke="{stroke}" stroke-width="2"/>
  <rect x="{x}" y="{y}" width="{card_w}" height="6" rx="3" fill="{accent}"/>
  <text x="{ix}" y="{iy}" class="f-mono" font-size="16" font-weight="700" fill="{accent}">{index}</text>
  <text x="{ix}" y="{ty}" class="f-sans" font-size="25" font-weight="700" fill="{fg}">{title}</text>
  <text x="{ix}" y="{dy}" class="f-sans" font-size="17" fill="{muted}">{detail}</text>"##,
            x = x,
            y = y,
            card_w = card_w,
            card_h = card_h,
            cbg = p.card_bg,
            stroke = p.card_stroke,
            accent = accent,
            ix = x + 28,
            iy = y + 48,
            ty = y + 96,
            dy = y + 138,
            fg = p.fg,
            muted = p.muted,
            index = fit_label(&card.index, 12),
            title = fit_label(&card.title, 30),
            detail = fit_label(&card.detail, 44),
        );
        if let Some(status) = &card.status {
            let _ = writeln!(
                svg,
                r##"  <rect x="{sx}" y="{sy}" width="126" height="32" rx="16" fill="{esoft}" stroke="{emerald}" stroke-width="1.5"/>
  <text x="{stx}" y="{sty}" text-anchor="middle" class="f-mono" font-size="14" font-weight="700" fill="{emerald}">{status}</text>"##,
                sx = x + 28,
                sy = y + 166,
                stx = x + 91,
                sty = y + 187,
                esoft = p.emerald_soft,
                emerald = p.emerald,
                status = fit_label(status, 14),
            );
        }
    }

    render_arena_pipeline(svg, p, pipeline_steps);
}

fn render_arena_pipeline(svg: &mut String, p: &Palette, pipeline_steps: &[String]) {
    let steps: Vec<&String> = pipeline_steps.iter().take(6).collect();
    if steps.is_empty() {
        return;
    }
    let track_y = 704;
    let n = steps.len();
    let total_w = 1472;
    let arrow_gap = 28;
    let step_w = (total_w - arrow_gap * (n.saturating_sub(1))) / n;
    for (i, step) in steps.iter().enumerate() {
        let sx = 64 + i * (step_w + arrow_gap);
        let (fill, stroke, text_col) = if i == 0 {
            (p.amber_soft, p.amber, p.amber)
        } else if i == 1 && n >= 4 {
            (p.coral_soft, p.coral, p.coral)
        } else if i + 1 == n {
            (p.emerald_soft, p.emerald, p.emerald)
        } else {
            (p.cyan_soft, p.cyan, p.fg)
        };
        let _ = writeln!(
            svg,
            r##"  <rect x="{sx}" y="{track_y}" width="{step_w}" height="64" rx="14" fill="{fill}" stroke="{stroke}" stroke-width="2"/>
  <text x="{tx}" y="{ty}" text-anchor="middle" class="f-sans" font-size="18" font-weight="700" fill="{text_col}">{label}</text>"##,
            sx = sx,
            track_y = track_y,
            step_w = step_w,
            fill = fill,
            stroke = stroke,
            tx = sx + step_w / 2,
            ty = track_y + 39,
            text_col = text_col,
            label = fit_label(step, 20),
        );
        if i + 1 < n {
            let ax1 = sx + step_w + 4;
            let ax2 = sx + step_w + arrow_gap - 4;
            let ay = track_y + 32;
            let _ = writeln!(
                svg,
                r##"  <line x1="{ax1}" y1="{ay}" x2="{ax2}" y2="{ay}" stroke="{muted}" stroke-width="2.5"/>
  <polygon points="{ax2},{ay} {axm},{ay1} {axm},{ay2}" fill="{muted}"/>"##,
                ax1 = ax1,
                ax2 = ax2,
                axm = ax2 - 7,
                ay = ay,
                ay1 = ay - 5,
                ay2 = ay + 5,
                muted = p.muted,
            );
        }
    }
}

fn render_before_after(svg: &mut String, p: &Palette, before: &LanePanel, after: &LanePanel) {
    // Left BEFORE card
    render_lane_card(
        svg,
        p,
        64,
        184,
        686,
        610,
        before,
        p.coral,
        p.coral_soft,
        "BEFORE",
    );
    // Center arrow
    let _ = writeln!(
        svg,
        r##"  <line x1="768" y1="489" x2="826" y2="489" stroke="{cyan}" stroke-width="5" stroke-linecap="round"/>
  <polygon points="834,489 816,476 816,502" fill="{cyan}"/>"##,
        cyan = p.cyan,
    );
    // Right AFTER card
    render_lane_card(
        svg,
        p,
        850,
        184,
        686,
        610,
        after,
        p.emerald,
        p.emerald_soft,
        "AFTER",
    );
}

#[allow(clippy::too_many_arguments)]
fn render_lane_card(
    svg: &mut String,
    p: &Palette,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    panel: &LanePanel,
    accent: &str,
    accent_soft: &str,
    tag: &str,
) {
    let _ = writeln!(
        svg,
        r##"  <rect x="{x}" y="{y}" width="{w}" height="{h}" rx="20" fill="{cbg}" stroke="{accent}" stroke-width="2.5"/>
  <rect x="{px}" y="{py}" width="110" height="36" rx="10" fill="{accent}"/>
  <text x="{ptx}" y="{pty}" text-anchor="middle" class="f-sans" font-size="16" font-weight="800" fill="#FFFFFF">{tag}</text>
  <text x="{hx}" y="{pty}" class="f-sans" font-size="24" font-weight="700" fill="{fg}">{header}</text>
  <text x="{px}" y="{ly}" class="f-mono" font-size="18" font-weight="600" fill="{cyan}">{lane}</text>"##,
        x = x,
        y = y,
        w = w,
        h = h,
        cbg = p.card_bg,
        accent = accent,
        px = x + 32,
        py = y + 28,
        ptx = x + 87,
        pty = y + 52,
        hx = x + 158,
        fg = p.fg,
        cyan = p.cyan,
        ly = y + 114,
        tag = tag,
        header = fit_label(&panel.header, 34),
        lane = fit_label(&panel.lane_title, 48),
    );

    let items: Vec<&String> = panel.items.iter().take(4).collect();
    for (idx, item) in items.iter().enumerate() {
        let iy = y + 144 + idx * 84;
        let (box_fill, box_stroke) = if tag == "BEFORE" && idx == 0 {
            (p.amber_soft, p.amber)
        } else if tag == "AFTER" && idx == 0 {
            (p.cyan_soft, p.cyan)
        } else {
            (accent_soft, accent)
        };
        let _ = writeln!(
            svg,
            r##"  <rect x="{bx}" y="{iy}" width="{bw}" height="64" rx="12" fill="{box_fill}" stroke="{box_stroke}" stroke-width="2"/>
  <text x="{tx}" y="{ty}" class="f-sans" font-size="19" font-weight="600" fill="{fg}">{item}</text>"##,
            bx = x + 32,
            iy = iy,
            bw = w - 64,
            box_fill = box_fill,
            box_stroke = box_stroke,
            tx = x + 54,
            ty = iy + 39,
            fg = p.fg,
            item = fit_label(item, 52),
        );
    }

    // Bottom metrics pill bar
    let my = y + h - 86;
    let _ = writeln!(
        svg,
        r##"  <rect x="{bx}" y="{my}" width="{bw}" height="56" rx="12" fill="{accent_soft}" stroke="{accent}" stroke-width="1.5"/>
  <text x="{tx1}" y="{ty}" class="f-mono" font-size="18" font-weight="700" fill="{accent}">{m1}</text>
  <text x="{tx2}" y="{ty}" text-anchor="end" class="f-mono" font-size="17" fill="{muted}">{m2}</text>"##,
        bx = x + 32,
        my = my,
        bw = w - 64,
        accent_soft = accent_soft,
        accent = accent,
        tx1 = x + 52,
        tx2 = x + w - 52,
        ty = my + 35,
        muted = p.muted,
        m1 = fit_label(&panel.metric_primary, 28),
        m2 = fit_label(&panel.metric_secondary, 28),
    );
}

#[allow(clippy::too_many_arguments)]
fn render_decision_gate(
    svg: &mut String,
    p: &Palette,
    baseline_bug_steps: &[String],
    entry_label: &str,
    gate_label: &str,
    gate_sublabel: &str,
    fast_path_label: &str,
    fast_path_title: &str,
    fast_path_pills: &[String],
    slow_path_label: &str,
    slow_path_steps: &[String],
) {
    // Top BASELINE BUG strip
    let _ = writeln!(
        svg,
        r##"  <rect x="64" y="166" width="1472" height="122" rx="16" fill="{csoft}" stroke="{coral}" stroke-width="2"/>
  <rect x="92" y="150" width="176" height="32" rx="8" fill="{coral}"/>
  <text x="180" y="171" text-anchor="middle" class="f-sans" font-size="15" font-weight="800" fill="#FFFFFF">BASELINE BUG</text>"##,
        csoft = p.coral_soft,
        coral = p.coral,
    );
    let bug_steps: Vec<&String> = baseline_bug_steps.iter().take(4).collect();
    for (i, st) in bug_steps.iter().enumerate() {
        let bx = 92 + i * 356;
        let is_last = i + 1 == bug_steps.len();
        let _ = writeln!(
            svg,
            r##"  <rect x="{bx}" y="202" width="308" height="58" rx="12" fill="{fill}" stroke="{stroke}" stroke-width="2"/>
  <text x="{tx}" y="238" text-anchor="middle" class="f-sans" font-size="18" font-weight="700" fill="{fg}">{label}</text>"##,
            bx = bx,
            fill = if is_last { p.coral_soft } else { p.card_bg },
            stroke = if is_last { p.coral } else { p.card_stroke },
            tx = bx + 154,
            fg = if is_last { p.coral } else { p.fg },
            label = fit_label(st, 28),
        );
        if !is_last {
            let ax = bx + 314;
            let _ = writeln!(
                svg,
                r##"  <line x1="{ax}" y1="231" x2="{ax2}" y2="231" stroke="{coral}" stroke-width="2.5"/>
  <polygon points="{ax2},231 {axm},225 {axm},237" fill="{coral}"/>"##,
                ax = ax,
                ax2 = ax + 36,
                axm = ax + 28,
                coral = p.coral,
            );
        }
    }

    // Lower ZENITH ARCHITECTURE container
    let _ = writeln!(
        svg,
        r##"  <rect x="64" y="324" width="1472" height="482" rx="20" fill="{cbg}" stroke="{stroke}" stroke-width="2"/>
  <text x="96" y="366" class="f-sans" font-size="16" font-weight="800" fill="{cyan}">● ZENITH ARCHITECTURE</text>
  <rect x="96" y="514" width="236" height="92" rx="14" fill="{bg}" stroke="{stroke}" stroke-width="2"/>
  <text x="214" y="566" text-anchor="middle" class="f-sans" font-size="19" font-weight="700" fill="{fg}">{entry}</text>
  <line x1="332" y1="560" x2="394" y2="560" stroke="{cyan}" stroke-width="3"/>
  <polygon points="402,560 388,552 388,568" fill="{cyan}"/>
  <polygon points="516,446 626,560 516,674 406,560" fill="{csoft}" stroke="{cyan}" stroke-width="3"/>
  <text x="516" y="550" text-anchor="middle" class="f-sans" font-size="21" font-weight="800" fill="{fg}">{gate}</text>
  <text x="516" y="582" text-anchor="middle" class="f-mono" font-size="15" fill="{cyan}">{gsub}</text>"##,
        cbg = p.card_bg,
        bg = p.bg,
        stroke = p.card_stroke,
        cyan = p.cyan,
        csoft = p.cyan_soft,
        fg = p.fg,
        entry = fit_label(entry_label, 24),
        gate = fit_label(gate_label, 20),
        gsub = fit_label(gate_sublabel, 20),
    );

    // Upper fast-path branch (Emerald)
    let _ = writeln!(
        svg,
        r##"  <path d="M 516 446 L 516 418 L 714 418" fill="none" stroke="{emerald}" stroke-width="3"/>
  <polygon points="722,418 708,410 708,426" fill="{emerald}"/>
  <text x="536" y="406" class="f-mono" font-size="14" font-weight="700" fill="{emerald}">{flabel}</text>
  <rect x="726" y="366" width="772" height="148" rx="16" fill="{esoft}" stroke="{emerald}" stroke-width="2.5"/>
  <text x="760" y="414" class="f-sans" font-size="24" font-weight="800" fill="{fg}">✓ {ftitle}</text>"##,
        emerald = p.emerald,
        esoft = p.emerald_soft,
        fg = p.fg,
        flabel = fit_label(fast_path_label, 24),
        ftitle = fit_label(fast_path_title, 40),
    );
    for (i, pill) in fast_path_pills.iter().take(3).enumerate() {
        let px = 760 + i * 240;
        let _ = writeln!(
            svg,
            r##"  <rect x="{px}" y="440" width="224" height="44" rx="22" fill="{cbg}" stroke="{emerald}" stroke-width="1.5"/>
  <text x="{ptx}" y="468" text-anchor="middle" class="f-mono" font-size="14" font-weight="700" fill="{emerald}">{pill}</text>"##,
            px = px,
            ptx = px + 112,
            cbg = p.card_bg,
            emerald = p.emerald,
            pill = fit_label(pill, 24),
        );
    }

    // Lower slow/invalidation branch (Amber -> Cyan -> Emerald)
    let _ = writeln!(
        svg,
        r##"  <path d="M 516 674 L 516 716 L 714 716" fill="none" stroke="{amber}" stroke-width="3"/>
  <polygon points="722,716 708,708 708,724" fill="{amber}"/>
  <text x="536" y="746" class="f-mono" font-size="14" font-weight="700" fill="{amber}">{slabel}</text>"##,
        amber = p.amber,
        slabel = fit_label(slow_path_label, 24),
    );
    let steps: Vec<&String> = slow_path_steps.iter().take(3).collect();
    for (i, st) in steps.iter().enumerate() {
        let sx = 726 + i * 264;
        let (fill, stroke, text_col) = match i {
            0 => (p.amber_soft, p.amber, p.amber),
            1 => (p.cyan_soft, p.cyan, p.cyan),
            _ => (p.emerald_soft, p.emerald, p.emerald),
        };
        let _ = writeln!(
            svg,
            r##"  <rect x="{sx}" y="680" width="234" height="72" rx="14" fill="{fill}" stroke="{stroke}" stroke-width="2"/>
  <text x="{tx}" y="723" text-anchor="middle" class="f-sans" font-size="17" font-weight="700" fill="{text_col}">{label}</text>"##,
            sx = sx,
            fill = fill,
            stroke = stroke,
            tx = sx + 117,
            text_col = text_col,
            label = fit_label(st, 24),
        );
        if i + 1 < steps.len() {
            let ax = sx + 238;
            let _ = writeln!(
                svg,
                r##"  <line x1="{ax}" y1="716" x2="{ax2}" y2="716" stroke="{muted}" stroke-width="2.5"/>
  <polygon points="{ax2},716 {axm},710 {axm},722" fill="{muted}"/>"##,
                ax = ax,
                ax2 = ax + 22,
                axm = ax + 15,
                muted = p.muted,
            );
        }
    }
}

fn render_scoreboard(
    svg: &mut String,
    p: &Palette,
    baseline_legend: &str,
    zenith_legend: &str,
    rows: &[ScoreboardRow],
    kpi_cards: &[KpiCard],
) {
    // Legend
    let _ = writeln!(
        svg,
        r##"  <circle cx="1140" cy="94" r="8" fill="{coral}"/>
  <text x="1158" y="100" class="f-sans" font-size="16" font-weight="600" fill="{muted}">{bl}</text>
  <circle cx="1290" cy="94" r="8" fill="{emerald}"/>
  <text x="1308" y="100" class="f-sans" font-size="16" font-weight="600" fill="{muted}">{zl}</text>"##,
        coral = p.coral,
        emerald = p.emerald,
        muted = p.muted,
        bl = fit_label(baseline_legend, 16),
        zl = fit_label(zenith_legend, 28),
    );

    // Left panel: horizontal paired bars
    let _ = writeln!(
        svg,
        r##"  <rect x="64" y="164" width="1068" height="642" rx="20" fill="{cbg}" stroke="{stroke}" stroke-width="2"/>
  <text x="1046" y="204" text-anchor="middle" class="f-mono" font-size="14" font-weight="700" fill="{muted}">SPEEDUP</text>"##,
        cbg = p.card_bg,
        stroke = p.card_stroke,
        muted = p.muted,
    );

    let shown: Vec<&ScoreboardRow> = rows.iter().take(6).collect();
    let max_val = shown
        .iter()
        .flat_map(|r| [r.baseline_value, r.zenith_value])
        .fold(1.0_f64, f64::max);
    let max_bar_w = 480.0_f64;

    for (idx, row) in shown.iter().enumerate() {
        let ry = 224 + idx * 94;
        let bw =
            ((row.baseline_value.max(0.0) / max_val) * max_bar_w).clamp(8.0, max_bar_w) as usize;
        let zw = ((row.zenith_value.max(0.0) / max_val) * max_bar_w).clamp(8.0, max_bar_w) as usize;
        let _ = writeln!(
            svg,
            r##"  <line x1="88" y1="{ry}" x2="1108" y2="{ry}" stroke="{stroke}" stroke-width="1" opacity="0.5"/>
  <text x="336" y="{ly}" text-anchor="end" class="f-mono" font-size="17" font-weight="600" fill="{fg}">{label}</text>
  <rect x="358" y="{by}" width="{bw}" height="24" rx="6" fill="{coral}"/>
  <text x="{btx}" y="{bty}" class="f-mono" font-size="16" font-weight="700" fill="{fg}">{bval}</text>
  <rect x="358" y="{zy}" width="{zw}" height="24" rx="6" fill="url(#zenithGrad)"/>
  <text x="{ztx}" y="{zty}" class="f-mono" font-size="16" font-weight="700" fill="{emerald}">{zval}</text>
  <rect x="984" y="{sy}" width="124" height="38" rx="19" fill="{esoft}" stroke="{emerald}" stroke-width="1.5"/>
  <text x="1046" y="{sty}" text-anchor="middle" class="f-mono" font-size="18" font-weight="800" fill="{emerald}">{speedup}</text>"##,
            ry = ry,
            stroke = p.card_stroke,
            ly = ry + 54,
            fg = p.fg,
            label = fit_label(&row.label, 24),
            by = ry + 18,
            bw = bw,
            coral = p.coral,
            btx = 370 + bw,
            bty = ry + 36,
            bval = fit_label(&format!("{:.1} {}", row.baseline_value, row.unit), 14),
            zy = ry + 50,
            zw = zw,
            ztx = 370 + zw,
            zty = ry + 68,
            emerald = p.emerald,
            zval = fit_label(&format!("{:.2} {}", row.zenith_value, row.unit), 14),
            sy = ry + 28,
            esoft = p.emerald_soft,
            sty = ry + 53,
            speedup = fit_label(&row.speedup_badge, 10),
        );
    }

    render_kpi_cards(svg, p, kpi_cards);
}

fn render_kpi_cards(svg: &mut String, p: &Palette, kpi_cards: &[KpiCard]) {
    for (idx, card) in kpi_cards.iter().take(3).enumerate() {
        let ky = 164 + idx * 222;
        let _ = writeln!(
            svg,
            r##"  <rect x="1164" y="{ky}" width="372" height="198" rx="20" fill="{cbg}" stroke="{stroke}" stroke-width="2"/>
  <rect x="1164" y="{ky}" width="372" height="6" rx="3" fill="url(#zenithGrad)"/>
  <text x="1196" y="{ly}" class="f-sans" font-size="18" font-weight="600" fill="{muted}">{label}</text>
  <text x="1196" y="{vy}" class="f-sans" font-size="40" font-weight="800" fill="{emerald}">{value}</text>
  <text x="1196" y="{dy}" class="f-mono" font-size="16" fill="{fg}">{detail}</text>"##,
            ky = ky,
            cbg = p.card_bg,
            stroke = p.card_stroke,
            ly = ky + 52,
            vy = ky + 114,
            dy = ky + 162,
            muted = p.muted,
            emerald = p.emerald,
            fg = p.fg,
            label = fit_label(&card.label, 26),
            value = fit_label(&card.value, 18),
            detail = fit_label(&card.detail, 32),
        );
    }
}
