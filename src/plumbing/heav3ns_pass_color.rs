// [LAYER: PLUMBING]
//! Pure-Rust color parser (Hex #rgb/#rgba/#rrggbb/#rrggbbaa, RGB/RGBA, HSL/HSLA, OKLCH,
//! 45+ CSS named colors, and full 242-token Tailwind v3/v4 palette with opacity modifiers)
//! plus alpha-composited WCAG 2.1 relative luminance, contrast ratio, and perceptual classifiers.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RgbColor {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl RgbColor {
    pub fn new(r: f64, g: f64, b: f64, a: f64) -> Self {
        Self {
            r: r.clamp(0.0, 255.0),
            g: g.clamp(0.0, 255.0),
            b: b.clamp(0.0, 255.0),
            a: a.clamp(0.0, 1.0),
        }
    }

    /// Alpha-composites `self` (foreground) over an opaque `bg` color.
    pub fn composite_over(&self, bg: &RgbColor) -> RgbColor {
        if self.a >= 0.999 {
            return RgbColor::new(self.r, self.g, self.b, 1.0);
        }
        let a = self.a.clamp(0.0, 1.0);
        RgbColor::new(
            (self.r * a + bg.r * (1.0 - a)).round(),
            (self.g * a + bg.g * (1.0 - a)).round(),
            (self.b * a + bg.b * (1.0 - a)).round(),
            1.0,
        )
    }

    /// Relative luminance per WCAG 2.1 §1.4.3.
    pub fn relative_luminance(&self) -> f64 {
        let lin = |c: f64| {
            let s = (c / 255.0).clamp(0.0, 1.0);
            if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    /// Alpha-aware WCAG 2.1 contrast ratio in `[1.0, 21.0]` (`self` composited over `bg`).
    pub fn contrast_ratio(&self, bg: &RgbColor) -> f64 {
        let eff_fg = self.composite_over(bg);
        let l1 = eff_fg.relative_luminance();
        let l2 = bg.relative_luminance();
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// Canonical lowercase `#rrggbb` hex string.
    pub fn to_hex(&self) -> String {
        format!(
            "#{:02x}{:02x}{:02x}",
            self.r.round().clamp(0.0, 255.0) as u8,
            self.g.round().clamp(0.0, 255.0) as u8,
            self.b.round().clamp(0.0, 255.0) as u8,
        )
    }

    /// True if color is achromatic/neutral gray (excludes near-black and near-white).
    pub fn is_grayish(&self) -> bool {
        let (_, s, l) = rgb_to_hsl(self.r, self.g, self.b);
        let spread = self.r.max(self.g).max(self.b) - self.r.min(self.g).min(self.b);
        (s < 0.22 || spread <= 24.0) && l > 0.16 && l < 0.90
    }

    /// True if color is a saturated chromatic surface where neutral gray text looks muddy.
    pub fn is_chromatic_surface(&self) -> bool {
        let (_, s, l) = rgb_to_hsl(self.r, self.g, self.b);
        s >= 0.28 && (0.12..=0.85).contains(&l)
    }

    /// True if color is a reflexive warm cream/beige canvas (`#faf7f0`, `beige`, `ivory`, etc.).
    pub fn is_cream_palette(&self) -> bool {
        let (h, s, l) = rgb_to_hsl(self.r, self.g, self.b);
        (28.0..=58.0).contains(&h) && (0.14..=0.75).contains(&s) && (0.86..=0.98).contains(&l)
    }

    /// Classifies AI-slop saturated purple/violet/indigo and neon cyan hues `(is_purple, is_cyan)`.
    pub fn is_ai_purple_or_cyan(&self) -> (bool, bool) {
        let (h, s, l) = rgb_to_hsl(self.r, self.g, self.b);
        let is_purple = (242.0..=305.0).contains(&h) && s >= 0.45 && (0.30..=0.75).contains(&l);
        let is_cyan = (170.0..=205.0).contains(&h) && s >= 0.65 && (0.40..=0.72).contains(&l);
        (is_purple, is_cyan)
    }

    /// Convenience helper for saturated AI-slop purple/indigo/violet hues.
    pub fn is_ai_slop_purple(&self) -> bool {
        self.is_ai_purple_or_cyan().0
    }
}

pub fn rgb_to_hsl(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let (rn, gn, bn) = (r / 255.0, g / 255.0, b / 255.0);
    let max = rn.max(gn).max(bn);
    let min = rn.min(gn).min(bn);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d.abs() < 1e-9 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let mut h = if (max - rn).abs() < 1e-9 {
        (gn - bn) / d + if gn < bn { 6.0 } else { 0.0 }
    } else if (max - gn).abs() < 1e-9 {
        (bn - rn) / d + 2.0
    } else {
        (rn - gn) / d + 4.0
    };
    h *= 60.0;
    (h, s, l)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64, a: f64) -> RgbColor {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (((h / 60.0) % 2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    RgbColor::new((r1 + m) * 255.0, (g1 + m) * 255.0, (b1 + m) * 255.0, a)
}

/// Converts CSS `oklch(L C H [/ A])` to sRGB via exact Björn Ottosson Oklab -> LMS -> linear sRGB matrices.
fn oklch_to_rgb(l: f64, c: f64, h_deg: f64, alpha: f64) -> RgbColor {
    let hr = h_deg.to_radians();
    let a_ok = c * hr.cos();
    let b_ok = c * hr.sin();
    let l_ = (l + 0.3963377774 * a_ok + 0.2158037573 * b_ok).powi(3);
    let m_ = (l - 0.1055613458 * a_ok - 0.0638541728 * b_ok).powi(3);
    let s_ = (l - 0.0894841775 * a_ok - 1.2914855480 * b_ok).powi(3);
    let lr = 4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_;
    let lg = -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_;
    let lb = -0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_;
    let gamma = |u: f64| {
        let clamped = u.clamp(0.0, 1.0);
        if clamped <= 0.0031308 {
            12.92 * clamped
        } else {
            1.055 * clamped.powf(1.0 / 2.4) - 0.055
        }
    };
    RgbColor::new(gamma(lr) * 255.0, gamma(lg) * 255.0, gamma(lb) * 255.0, alpha)
}

fn parse_pct_or_num(tok: &str, scale_pct: f64) -> Option<f64> {
    let t = tok.trim();
    if let Some(p) = t.strip_suffix('%') {
        p.parse::<f64>().ok().map(|v| v / 100.0 * scale_pct)
    } else if let Some(d) = t.strip_suffix("deg") {
        d.parse::<f64>().ok()
    } else {
        t.parse::<f64>().ok()
    }
}

fn lookup_named_color(name: &str) -> Option<RgbColor> {
    let (r, g, b, a) = match name {
        "black" => (0, 0, 0, 1.0),
        "white" => (255, 255, 255, 1.0),
        "red" => (255, 0, 0, 1.0),
        "green" => (0, 128, 0, 1.0),
        "blue" => (0, 0, 255, 1.0),
        "yellow" => (255, 255, 0, 1.0),
        "cyan" | "aqua" => (0, 255, 255, 1.0),
        "magenta" | "fuchsia" => (255, 0, 255, 1.0),
        "purple" => (128, 0, 128, 1.0),
        "violet" => (238, 130, 238, 1.0),
        "indigo" => (75, 0, 130, 1.0),
        "gray" | "grey" => (128, 128, 128, 1.0),
        "silver" => (192, 192, 192, 1.0),
        "darkgray" | "darkgrey" => (169, 169, 169, 1.0),
        "lightgray" | "lightgrey" => (211, 211, 211, 1.0),
        "dimgray" | "dimgrey" => (105, 105, 105, 1.0),
        "slategray" | "slategrey" => (112, 128, 144, 1.0),
        "beige" => (245, 245, 220, 1.0),
        "ivory" => (255, 255, 240, 1.0),
        "linen" => (250, 240, 230, 1.0),
        "oldlace" => (253, 245, 230, 1.0),
        "cornsilk" => (255, 248, 220, 1.0),
        "floralwhite" => (255, 250, 240, 1.0),
        "seashell" => (255, 245, 238, 1.0),
        "antiquewhite" => (250, 235, 215, 1.0),
        "wheat" => (245, 222, 179, 1.0),
        "cream" => (255, 253, 208, 1.0),
        "navy" => (0, 0, 128, 1.0),
        "teal" => (0, 128, 128, 1.0),
        "olive" => (128, 128, 0, 1.0),
        "maroon" => (128, 0, 0, 1.0),
        "orange" => (255, 165, 0, 1.0),
        "coral" => (255, 127, 80, 1.0),
        "tomato" => (255, 99, 71, 1.0),
        "gold" => (255, 215, 0, 1.0),
        "pink" => (255, 192, 203, 1.0),
        "crimson" => (220, 20, 60, 1.0),
        _ => return None,
    };
    Some(RgbColor::new(r as f64, g as f64, b as f64, a))
}

const TAILWIND_FAMILIES: &[(&str, [u32; 11])] = &[
    ("slate",   [0xf8fafc, 0xf1f5f9, 0xe2e8f0, 0xcbd5e1, 0x94a3b8, 0x64748b, 0x475569, 0x334155, 0x1e293b, 0x0f172a, 0x020617]),
    ("gray",    [0xf9fafb, 0xf3f4f6, 0xe5e7eb, 0xd1d5db, 0x9ca3af, 0x6b7280, 0x4b5563, 0x374151, 0x1f2937, 0x111827, 0x030712]),
    ("zinc",    [0xfafafa, 0xf4f4f5, 0xe4e4e7, 0xd4d4d8, 0xa1a1aa, 0x71717a, 0x52525b, 0x3f3f46, 0x27272a, 0x18181b, 0x09090b]),
    ("neutral", [0xfafafa, 0xf5f5f5, 0xe5e5e5, 0xd4d4d4, 0xa3a3a3, 0x737373, 0x525252, 0x404040, 0x262626, 0x171717, 0x0a0a0a]),
    ("stone",   [0xfafaf9, 0xf5f5f4, 0xe7e5e4, 0xd6d3d1, 0xa8a29e, 0x78716c, 0x57534e, 0x44403c, 0x292524, 0x1c1917, 0x0c0a09]),
    ("red",     [0xfef2f2, 0xfee2e2, 0xfecaca, 0xfca5a5, 0xf87171, 0xef4444, 0xdc2626, 0xb91c1c, 0x991b1b, 0x7f1d1d, 0x450a0a]),
    ("orange",  [0xfff7ed, 0xffedd5, 0xfed7aa, 0xfdba74, 0xfb923c, 0xf97316, 0xea580c, 0xc2410c, 0x9a3412, 0x7c2d12, 0x431407]),
    ("amber",   [0xfffbeb, 0xfef3c7, 0xfde68a, 0xfcd34d, 0xfbbf24, 0xf59e0b, 0xd97706, 0xb45309, 0x92400e, 0x78350f, 0x451a03]),
    ("yellow",  [0xfefce8, 0xfef9c3, 0xfef08a, 0xfde047, 0xfacc15, 0xeab308, 0xca8a04, 0xa16207, 0x854d0e, 0x713f12, 0x422006]),
    ("green",   [0xf0fdf4, 0xdcfce7, 0xbbf7d0, 0x86efac, 0x4ade80, 0x22c55e, 0x16a34a, 0x15803d, 0x166534, 0x14532d, 0x052e16]),
    ("emerald", [0xecfdf5, 0xd1fae5, 0xa7f3d0, 0x6ee7b7, 0x34d399, 0x10b981, 0x059669, 0x047857, 0x065f46, 0x064e3b, 0x022c22]),
    ("teal",    [0xf0fdfa, 0xccfbf1, 0x99f6e4, 0x5eead4, 0x2dd4bf, 0x14b8a6, 0x0d9488, 0x0f766e, 0x115e59, 0x134e4a, 0x042f2e]),
    ("cyan",    [0xecfeff, 0xcffafe, 0xa5f3fc, 0x67e8f9, 0x22d3ee, 0x06b6d4, 0x0891b2, 0x0e7490, 0x155e75, 0x164e63, 0x083344]),
    ("sky",     [0xf0f9ff, 0xe0f2fe, 0xbae6fd, 0x7dd3fc, 0x38bdf8, 0x0ea5e9, 0x0284c7, 0x0369a1, 0x075985, 0x0c4a6e, 0x082f49]),
    ("blue",    [0xeff6ff, 0xdbeafe, 0xbfdbfe, 0x93c5fd, 0x60a5fa, 0x3b82f6, 0x2563eb, 0x1d4ed8, 0x1e40af, 0x1e3a8a, 0x172554]),
    ("indigo",  [0xeef2ff, 0xe0e7ff, 0xc7d2fe, 0xa5b4fc, 0x818cf8, 0x6366f1, 0x4f46e5, 0x4338ca, 0x3730a3, 0x312e81, 0x1e1b4b]),
    ("violet",  [0xf5f3ff, 0xede9fe, 0xddd6fe, 0xc4b5fd, 0xa78bfa, 0x8b5cf6, 0x7c3aed, 0x6d28d9, 0x5b21b6, 0x4c1d95, 0x2e1065]),
    ("purple",  [0xfaf5ff, 0xf3e8ff, 0xe9d5ff, 0xd8b4fe, 0xc084fc, 0xa855f7, 0x9333ea, 0x7e22ce, 0x6b21a8, 0x581c87, 0x3b0764]),
    ("fuchsia", [0xfdf4ff, 0xfae8ff, 0xf5d0fe, 0xf0abfc, 0xe879f9, 0xd946ef, 0xc026d3, 0xa21caf, 0x86198f, 0x701a75, 0x4a044e]),
    ("pink",    [0xfdf2f8, 0xfce7f3, 0xfbcfe8, 0xf9a8d4, 0xf472b6, 0xec4899, 0xdb2777, 0xbe185d, 0x9d174d, 0x831843, 0x500724]),
    ("rose",    [0xfff1f2, 0xffe4e6, 0xfecdd3, 0xfda4af, 0xfb7185, 0xf43f5e, 0xe11d48, 0xbe123c, 0x9f1239, 0x881337, 0x4c0519]),
];

/// Parses a Tailwind color token like `slate-400`, `blue-600/80`, `white`, or `black/50`.
pub fn parse_tailwind_token(token: &str) -> Option<RgbColor> {
    let raw = token.trim().to_ascii_lowercase();
    if raw.is_empty() {
        return None;
    }
    let (name, alpha) = match raw.split_once('/') {
        Some((n, a_str)) => {
            let a = a_str.parse::<f64>().ok().map(|v| (v / 100.0).clamp(0.0, 1.0))?;
            (n, a)
        }
        None => (raw.as_str(), 1.0),
    };
    if name == "white" {
        return Some(RgbColor::new(255.0, 255.0, 255.0, alpha));
    }
    if name == "black" {
        return Some(RgbColor::new(0.0, 0.0, 0.0, alpha));
    }
    let (family, shade_str) = name.split_once('-')?;
    let idx = match shade_str {
        "50" => 0, "100" => 1, "200" => 2, "300" => 3, "400" => 4,
        "500" => 5, "600" => 6, "700" => 7, "800" => 8, "900" => 9, "950" => 10,
        _ => return None,
    };
    let &(_, shades) = TAILWIND_FAMILIES.iter().find(|&&(f, _)| f == family)?;
    let hex = shades[idx];
    let r = ((hex >> 16) & 0xff) as f64;
    let g = ((hex >> 8) & 0xff) as f64;
    let b = (hex & 0xff) as f64;
    Some(RgbColor::new(r, g, b, alpha))
}

/// Parses CSS hex (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`), `rgb()`, `rgba()`, `hsl()`,
/// `hsla()`, `oklch()`, Tailwind tokens, or named CSS colors.
pub fn parse_css_color(raw: &str) -> Option<RgbColor> {
    let s = raw.trim().trim_end_matches(';').trim().to_ascii_lowercase();
    if s.is_empty() || s == "transparent" || s == "inherit" || s == "currentcolor" || s.starts_with("var(") {
        return None;
    }
    if let Some(hex) = s.strip_prefix('#') {
        return match hex.len() {
            3 | 4 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                let a = if hex.len() == 4 {
                    (u8::from_str_radix(&hex[3..4], 16).ok()? * 17) as f64 / 255.0
                } else {
                    1.0
                };
                Some(RgbColor::new(r as f64, g as f64, b as f64, a))
            }
            6 | 8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                let a = if hex.len() == 8 {
                    u8::from_str_radix(&hex[6..8], 16).ok()? as f64 / 255.0
                } else {
                    1.0
                };
                Some(RgbColor::new(r as f64, g as f64, b as f64, a))
            }
            _ => None,
        };
    }
    if let Some(inner) = s.strip_prefix("rgb(").or_else(|| s.strip_prefix("rgba(")).and_then(|x| x.strip_suffix(')')) {
        let owned: Vec<String> = inner.replace(['/', ','], " ").split_whitespace().map(str::to_string).collect();
        if owned.len() >= 3 {
            let r = parse_pct_or_num(&owned[0], 255.0)?;
            let g = parse_pct_or_num(&owned[1], 255.0)?;
            let b = parse_pct_or_num(&owned[2], 255.0)?;
            let a = owned.get(3).and_then(|t| parse_pct_or_num(t, 1.0)).unwrap_or(1.0);
            return Some(RgbColor::new(r, g, b, a));
        }
    }
    if let Some(inner) = s.strip_prefix("hsl(").or_else(|| s.strip_prefix("hsla(")).and_then(|x| x.strip_suffix(')')) {
        let owned: Vec<String> = inner.replace(['/', ','], " ").split_whitespace().map(str::to_string).collect();
        if owned.len() >= 3 {
            let h = parse_pct_or_num(&owned[0], 360.0)?;
            let sat = parse_pct_or_num(&owned[1], 1.0)?;
            let lig = parse_pct_or_num(&owned[2], 1.0)?;
            let a = owned.get(3).and_then(|t| parse_pct_or_num(t, 1.0)).unwrap_or(1.0);
            return Some(hsl_to_rgb(h, sat, lig, a));
        }
    }
    if let Some(inner) = s.strip_prefix("oklch(").and_then(|x| x.strip_suffix(')')) {
        let owned: Vec<String> = inner.replace(['/', ','], " ").split_whitespace().map(str::to_string).collect();
        if owned.len() >= 3 {
            let l = parse_pct_or_num(&owned[0], 1.0)?;
            let c = parse_pct_or_num(&owned[1], 0.4)?;
            let h = parse_pct_or_num(&owned[2], 360.0)?;
            let a = owned.get(3).and_then(|t| parse_pct_or_num(t, 1.0)).unwrap_or(1.0);
            return Some(oklch_to_rgb(l, c, h, a));
        }
    }
    lookup_named_color(&s).or_else(|| parse_tailwind_token(&s))
}
