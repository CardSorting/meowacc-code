// [LAYER: PLUMBING]
//! Pure-Rust 60-rule Design Quality, Anti-Slop, WCAG 2.1 Contrast (CSS + Tailwind), Accessibility,
//! Motion, and DESIGN.md Token Drift rule engine + deterministic 7-rule safe auto-fixer.
//! Stateless leaf module — zero filesystem I/O.

use crate::plumbing::heav3ns_pass_color::{parse_css_color, parse_tailwind_token};
pub use crate::plumbing::heav3ns_pass_config::DesignFinding;
use crate::plumbing::heav3ns_pass_config::{extract_css_custom_properties, parse_ignores, resolve_css_color_value, DesignTokens, Heav3nsPassConfig, IgnoreDirective};
use crate::plumbing::heav3ns_pass_slop::{extract_css_prop_value, scan_slop_rules};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleCatalogEntry {
    pub id: &'static str,
    pub category: &'static str,
    pub severity: &'static str,
    pub immediate: bool,
    pub fixable: bool,
    pub blast_radius: f64,
    pub description: &'static str,
    pub rationale: &'static str,
    pub bad: &'static str,
    pub good: &'static str,
}

#[derive(Debug, Clone, Default)]
pub struct FileScanOutcome {
    pub findings: Vec<DesignFinding>,
    pub line_count: usize,
    pub suppressed_count: usize,
    pub suppressed_errors: usize,
    pub blanket_waivers: usize,
    pub unused_ignores: Vec<IgnoreDirective>,
}

pub const RULE_CATALOG: &[RuleCatalogEntry] = &[
    // ── Accessibility (7 rules) ────────────────────────────────────────────────
    RuleCatalogEntry { id: "focus-outline-removed", category: "a11y", severity: "error", immediate: true, fixable: false, blast_radius: 1.45, description: "Removes focus outline without a visible :focus-visible replacement", rationale: "WCAG 2.4.7 requires a visible keyboard focus indicator on every interactive control.", bad: "button:focus { outline: none; }", good: "button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }" },
    RuleCatalogEntry { id: "missing-alt-text", category: "a11y", severity: "error", immediate: true, fixable: false, blast_radius: 1.25, description: "<img> element missing alt attribute", rationale: "Screen readers announce raw filenames when alt is omitted.", bad: "<img src=\"/hero.webp\" />", good: "<img src=\"/hero.webp\" alt=\"Workspace overview\" />" },
    RuleCatalogEntry { id: "non-semantic-click", category: "a11y", severity: "error", immediate: true, fixable: false, blast_radius: 1.35, description: "Clickable <div>/<span> without semantic <button> or keyboard role+tabIndex", rationale: "Native <button> provides keyboard focus, Enter/Space activation, and semantics.", bad: "<div onClick={save}>Save</div>", good: "<button type=\"button\" onClick={save}>Save</button>" },
    RuleCatalogEntry { id: "missing-form-label", category: "a11y", severity: "error", immediate: true, fixable: false, blast_radius: 1.30, description: "Form <input> lacks id, aria-label, or aria-labelledby", rationale: "Placeholders disappear as soon as the user types.", bad: "<input type=\"email\" placeholder=\"Email\" />", good: "<label htmlFor=\"email\">Email</label><input id=\"email\" type=\"email\" />" },
    RuleCatalogEntry { id: "zoom-disabled", category: "a11y", severity: "error", immediate: true, fixable: true, blast_radius: 1.40, description: "Viewport meta disables pinch-to-zoom (user-scalable=no or maximum-scale=1)", rationale: "WCAG 1.4.4 mandates 200% text resize without loss of functionality.", bad: "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1, user-scalable=no\">", good: "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">" },
    RuleCatalogEntry { id: "missing-lang-attr", category: "a11y", severity: "warning", immediate: true, fixable: true, blast_radius: 1.15, description: "<html> element missing lang attribute", rationale: "WCAG 3.1.1 requires the primary human language to be declared.", bad: "<html>", good: "<html lang=\"en\">" },
    RuleCatalogEntry { id: "positive-tabindex", category: "a11y", severity: "warning", immediate: true, fixable: true, blast_radius: 1.15, description: "Positive tabindex (> 0) disrupts natural DOM keyboard focus order", rationale: "Use DOM order with tabindex=\"0\" or tabindex=\"-1\" exclusively.", bad: "<button tabindex=\"5\">Submit</button>", good: "<button tabindex=\"0\">Submit</button>" },
    // ── Quality (17 rules) ─────────────────────────────────────────────────────
    RuleCatalogEntry { id: "low-contrast", category: "quality", severity: "error", immediate: true, fixable: false, blast_radius: 1.45, description: "Text/background pair fails WCAG 2.1 AA contrast (4.5:1 normal, 3:1 large)", rationale: "Low contrast excludes low-vision readers and degrades legibility.", bad: "<div class=\"bg-slate-100 text-slate-400\">Details</div>", good: "<div class=\"bg-slate-100 text-slate-700\">Details</div>" },
    RuleCatalogEntry { id: "gray-on-color", category: "quality", severity: "warning", immediate: true, fixable: false, blast_radius: 1.10, description: "Neutral gray text on saturated colored surface looks muddy", rationale: "Tint secondary text from the surface hue instead of dropping neutral gray onto color.", bad: "<div class=\"bg-blue-600 text-gray-300\">Muted</div>", good: "<div class=\"bg-blue-600 text-blue-100\">Muted</div>" },
    RuleCatalogEntry { id: "tiny-text", category: "quality", severity: "warning", immediate: true, fixable: false, blast_radius: 1.10, description: "Font size below 12px legibility floor", rationale: "Keep body copy >= 16px and UI labels >= 12px.", bad: "font-size: 10px;", good: "font-size: 0.875rem;" },
    RuleCatalogEntry { id: "tight-leading", category: "quality", severity: "warning", immediate: false, fixable: false, blast_radius: 1.05, description: "Body/paragraph line-height below 1.25 crowds lines", rationale: "Body copy reads comfortably at 1.45–1.65 line-height.", bad: "p { line-height: 1.05; }", good: "p { line-height: 1.55; }" },
    RuleCatalogEntry { id: "line-length", category: "quality", severity: "warning", immediate: false, fixable: false, blast_radius: 1.05, description: "Prose measure wider than 85ch forces excessive eye travel", rationale: "Keep readable body measure between 60ch and 75ch.", bad: ".article { max-width: 120ch; }", good: ".article { max-width: 68ch; }" },
    RuleCatalogEntry { id: "justified-text", category: "quality", severity: "warning", immediate: false, fixable: false, blast_radius: 1.05, description: "Full justification creates uneven whitespace rivers on web", rationale: "Left/start-aligned copy scans faster and aids dyslexic readers.", bad: "p { text-align: justify; }", good: "p { text-align: start; }" },
    RuleCatalogEntry { id: "all-caps-body", category: "quality", severity: "warning", immediate: false, fixable: false, blast_radius: 1.05, description: "All-caps body paragraph slows reading speed", rationale: "Reserve uppercase for short micro-labels.", bad: "p { text-transform: uppercase; }", good: "p { text-transform: none; }" },
    RuleCatalogEntry { id: "wide-tracking", category: "quality", severity: "warning", immediate: false, fixable: false, blast_radius: 1.00, description: "Wide letter-spacing (> 0.12em) on body prose breaks word shapes", rationale: "Reserve wide tracking strictly for short uppercase labels.", bad: "p { letter-spacing: 0.2em; }", good: "p { letter-spacing: normal; }" },
    RuleCatalogEntry { id: "skipped-heading", category: "quality", severity: "warning", immediate: true, fixable: false, blast_radius: 1.15, description: "Skipped heading level (e.g. h1 -> h3) breaks document outline", rationale: "Maintain sequential h1 -> h2 -> h3 levels and style size via CSS.", bad: "<h1>Title</h1><h3>Sub</h3>", good: "<h1>Title</h1><h2>Sub</h2>" },
    RuleCatalogEntry { id: "broken-image", category: "quality", severity: "error", immediate: true, fixable: false, blast_radius: 1.30, description: "Empty src or placeholder image URL (via.placeholder.com, placehold.it)", rationale: "Ship real dimension-annotated assets.", bad: "<img src=\"https://via.placeholder.com/600x400\" alt=\"hero\" />", good: "<img src=\"/images/hero.webp\" alt=\"Workspace\" />" },
    RuleCatalogEntry { id: "hard-offset-shadow", category: "quality", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Zero-blur hard offset neobrutalist shadow", rationale: "Use soft directional elevation unless brutalism is explicitly specified.", bad: "box-shadow: 4px 4px 0 #000;", good: "box-shadow: 0 4px 16px rgba(0,0,0,0.08);" },
    RuleCatalogEntry { id: "hover-layout-shift", category: "quality", severity: "warning", immediate: true, fixable: false, blast_radius: 1.15, description: "Geometry-mutating property inside :hover causes layout shift", rationale: "Animate transform, opacity, or box-shadow on hover.", bad: ".btn:hover { padding: 14px; }", good: ".btn:hover { transform: translateY(-1px); }" },
    RuleCatalogEntry { id: "cramped-padding", category: "quality", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Cramped padding (p-0 / p-1) on .card container", rationale: "Give card containers comfortable internal breathing room (16-24px).", bad: "<div class=\"card p-1\">...</div>", good: "<div class=\"card p-5\">...</div>" },
    RuleCatalogEntry { id: "organic-clip-path", category: "quality", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "High-vertex clip-path polygon masking organic imagery", rationale: "Use a clean alpha-matted PNG/WebP cutout.", bad: "clip-path: polygon(10% 0%,90% 5%,100% 50%,85% 95%,15% 100%,0% 55%);", good: "/* Alpha-matted asset */" },
    RuleCatalogEntry { id: "content-hidden-at-rest", category: "quality", severity: "error", immediate: true, fixable: false, blast_radius: 1.40, description: "Primary surface/heading set to opacity: 0 at rest", rationale: "Pages stay blank if JS/scroll reveal fails; default to visible.", bad: ".hero-section { opacity: 0; }", good: ".hero-section { opacity: 1; }" },
    RuleCatalogEntry { id: "viewport-vh-trap", category: "quality", severity: "warning", immediate: true, fixable: true, blast_radius: 1.15, description: "100vh clips behind mobile browser address bars; use 100dvh", rationale: "Dynamic viewport height adapts cleanly on mobile Safari/Chrome.", bad: "min-height: 100vh;", good: "min-height: 100dvh;" },
    RuleCatalogEntry { id: "z-index-war", category: "quality", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Arbitrary magic z-index >= 1000 indicates unmanaged stacking contexts", rationale: "Use a small semantic z-index scale.", bad: "z-index: 99999;", good: "z-index: var(--z-modal);" },
    RuleCatalogEntry { id: "important-override-spam", category: "quality", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Excessive !important overrides (>= 5) indicating brittle specificity", rationale: "Refactor selector specificity instead of escalating !important.", bad: "color: red !important;", good: "color: var(--ink-danger);" },
    RuleCatalogEntry { id: "img-missing-dimensions", category: "quality", severity: "warning", immediate: true, fixable: false, blast_radius: 1.15, description: "<img> element missing explicit width and height attributes (causes CLS layout jump)", rationale: "House Rule 6: declare width and height on every image so nothing jumps while loading.", bad: "<img src=\"/hero.webp\" alt=\"Studio\" />", good: "<img src=\"/hero.webp\" alt=\"Studio\" width=\"1200\" height=\"800\" />" },
    RuleCatalogEntry { id: "missing-tabular-nums", category: "quality", severity: "warning", immediate: false, fixable: false, blast_radius: 1.10, description: "Data table or KPI block lacks font-variant-numeric: tabular-nums", rationale: "Proportional figures jump horizontally and misalign columns.", bad: "table { font-size: 14px; }", good: "table { font-variant-numeric: tabular-nums; }" },
    RuleCatalogEntry { id: "unthemed-browser-surfaces", category: "quality", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.05, description: "Themed stylesheet defines custom palette tokens without styling ::selection, accent-color, or scrollbar-color", rationale: "House Rules 8 & 21: grey system scrollbars and default browser selection break a designed surface.", bad: ":root { --bg: #0b0f17; --accent: #e8b86d; }", good: ":root { --bg: #0b0f17; --accent: #e8b86d; scrollbar-color: var(--accent) var(--bg); } ::selection { background: var(--accent); }" },
    RuleCatalogEntry { id: "arbitrary-off-grid-spacing", category: "quality", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Arbitrary off-grid Tailwind spacing (e.g. mt-[13px], p-[11px]) outside 4px/8px scale", rationale: "Use consistent scale steps instead of hand-typed arbitrary pixel nudges.", bad: "<div class=\"mt-[13px] p-[11px]\">", good: "<div class=\"mt-3 p-3\">" },
    // ── Motion (3 rules) ───────────────────────────────────────────────────────
    RuleCatalogEntry { id: "missing-reduced-motion", category: "motion", severity: "warning", immediate: false, fixable: false, blast_radius: 1.25, description: "@keyframes declared without @media (prefers-reduced-motion: reduce)", rationale: "Respect vestibular accessibility preferences.", bad: "@keyframes slide { from { opacity: 0; } to { opacity: 1; } }", good: "@media (prefers-reduced-motion: reduce) { .panel { animation: none; } }" },
    RuleCatalogEntry { id: "transition-all", category: "motion", severity: "warning", immediate: true, fixable: true, blast_radius: 1.20, description: "transition: all / transition-all causes layout thrashing", rationale: "Animate explicit GPU-composited properties (transform, opacity).", bad: "transition: all 200ms ease;", good: "transition: transform 200ms ease, opacity 200ms ease;" },
    RuleCatalogEntry { id: "will-change-overuse", category: "motion", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "will-change: all wastes GPU compositor layer memory", rationale: "Target a single property only during active animation.", bad: "will-change: all;", good: ".drawer.is-dragging { will-change: transform; }" },
    // ── Tokens (3 rules) ───────────────────────────────────────────────────────
    RuleCatalogEntry { id: "design-system-color", category: "tokens", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Hardcoded hex color outside DESIGN.md palette", rationale: "Reference semantic variables or documented palette tokens.", bad: "color: #3a7bd5;", good: "color: var(--accent-primary);" },
    RuleCatalogEntry { id: "design-system-font", category: "tokens", severity: "warning", immediate: false, fixable: false, blast_radius: 1.10, description: "Font family not declared in DESIGN.md typography", rationale: "Maintain brand typographic consistency.", bad: "font-family: 'Montserrat', sans-serif;", good: "font-family: var(--font-display);" },
    RuleCatalogEntry { id: "raw-hex-drift", category: "tokens", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Hardcoded hex colors mixed alongside CSS custom properties", rationale: "Prefer semantic CSS variables when tokens are active.", bad: "color: #333333;", good: "color: var(--ink-primary);" },
    // ── Slop (30 rules) ────────────────────────────────────────────────────────
    RuleCatalogEntry { id: "overused-font", category: "slop", severity: "warning", immediate: true, fixable: false, blast_radius: 1.20, description: "Relies on overused AI default font (Inter, Roboto, Fraunces, Geist, Plus Jakarta Sans, Space Grotesk)", rationale: "Choose an intentional typeface rooted in the product's world.", bad: "font-family: 'Inter', sans-serif;", good: "font-family: 'Instrument Sans', system-ui, sans-serif;" },
    RuleCatalogEntry { id: "gradient-text", category: "slop", severity: "warning", immediate: true, fixable: false, blast_radius: 1.20, description: "Decorative background-clip: text / bg-clip-text gradient headline", rationale: "Use solid ink with typographic weight and scale.", bad: "background-clip: text; color: transparent;", good: "color: var(--ink-primary);" },
    RuleCatalogEntry { id: "ai-color-palette", category: "slop", severity: "warning", immediate: true, fixable: false, blast_radius: 1.25, description: "Cliché AI neon purple/violet/cyan gradient palette", rationale: "Ground palette in the product's own world.", bad: "linear-gradient(135deg, #7c3aed, #06b6d4)", good: "var(--surface-canvas)" },
    RuleCatalogEntry { id: "cream-palette", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Reflexive warm cream/beige canvas background", rationale: "Choose canvas tone intentionally from the brief.", bad: "body { background-color: #faf7f0; }", good: "body { background-color: var(--surface-ground); }" },
    RuleCatalogEntry { id: "side-tab", category: "slop", severity: "warning", immediate: true, fixable: false, blast_radius: 1.15, description: "One-sided thick accent border (border-l-4) on a rounded card", rationale: "Use a full border or subtle surface tint.", bad: "<div class=\"rounded-xl border-l-4\">", good: "<div class=\"rounded-xl border\">" },
    RuleCatalogEntry { id: "border-accent-on-rounded", category: "slop", severity: "warning", immediate: false, fixable: false, blast_radius: 1.05, description: "Thick top/bottom accent border on a rounded card", rationale: "Keep border uniform on rounded corners.", bad: ".card { border-top: 4px solid #3b82f6; border-radius: 12px; }", good: ".card { border: 1px solid var(--border); border-radius: 12px; }" },
    RuleCatalogEntry { id: "nested-cards", category: "slop", severity: "warning", immediate: true, fixable: false, blast_radius: 1.20, description: "Cards nested inside cards create visual noise", rationale: "Flatten hierarchy with spacing and dividers.", bad: "<div class=\"card\"><div class=\"card\">", good: "<section class=\"card\"><div class=\"divide-y\">" },
    RuleCatalogEntry { id: "bounce-easing", category: "slop", severity: "advisory", immediate: false, fixable: true, blast_radius: 1.00, description: "Bounce or elastic overshoot easing", rationale: "Use exponential ease-out cubic-bezier(0.16, 1, 0.3, 1).", bad: "cubic-bezier(0.68, -0.55, 0.265, 1.55)", good: "cubic-bezier(0.16, 1, 0.3, 1)" },
    RuleCatalogEntry { id: "pulsing-dot", category: "slop", severity: "warning", immediate: true, fixable: false, blast_radius: 1.10, description: "Decorative pulsing/pinging status dot", rationale: "Reserve pulse animations for live streaming telemetry.", bad: "<span class=\"rounded-full animate-ping\">", good: "<span class=\"rounded-full\">" },
    RuleCatalogEntry { id: "blinking-cursor", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Fake blinking terminal cursor in hero copy", rationale: "Let real inputs draw their own caret.", bad: "<span class=\"blinking-cursor\">|</span>", good: "<!-- Clean headline -->" },
    RuleCatalogEntry { id: "dark-glow", category: "slop", severity: "warning", immediate: true, fixable: false, blast_radius: 1.15, description: "Zero-offset colored neon box-shadow halo", rationale: "Use directional neutral elevation shadows.", bad: "box-shadow: 0 0 40px rgba(139, 92, 246, 0.6);", good: "box-shadow: 0 8px 24px rgba(0, 0, 0, 0.18);" },
    RuleCatalogEntry { id: "radial-halo", category: "slop", severity: "warning", immediate: false, fixable: false, blast_radius: 1.05, description: "Blurred ambient background halo orb (blur-3xl)", rationale: "Use composition and real imagery instead of floating blur orbs.", bad: "<div class=\"blur-3xl rounded-full\">", good: "<!-- Structured surface contrast -->" },
    RuleCatalogEntry { id: "radial-spotlight-glow", category: "slop", severity: "warning", immediate: false, fixable: false, blast_radius: 1.05, description: "Decorative purple/cyan radial spotlight gradient", rationale: "Use clean surface hierarchy.", bad: "radial-gradient(circle, #7c3aed, transparent)", good: "var(--surface-elevated)" },
    RuleCatalogEntry { id: "marquee", category: "slop", severity: "warning", immediate: false, fixable: false, blast_radius: 1.10, description: "Auto-scrolling marquee fails WCAG Pause/Stop/Hide", rationale: "Use a calm static grid.", bad: "<div class=\"animate-marquee\">", good: "<ul class=\"grid\">" },
    RuleCatalogEntry { id: "hero-eyebrow-chip", category: "slop", severity: "warning", immediate: true, fixable: false, blast_radius: 1.10, description: "Hero eyebrow/pill badge floating above headline", rationale: "Lead directly with the headline.", bad: "<span class=\"hero-pill\">v2.0</span><h1>", good: "<h1>" },
    RuleCatalogEntry { id: "kicker-above-heading", category: "slop", severity: "warning", immediate: true, fixable: false, blast_radius: 1.05, description: "Uppercase tracked kicker label above every heading", rationale: "Let the heading carry the section.", bad: "<p class=\"uppercase tracking-widest\">FEATURES</p><h2>", good: "<h2>" },
    RuleCatalogEntry { id: "numbered-section-labels", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Decorative 01/02/03 section markers", rationale: "Number only genuinely sequential steps.", bad: "<span class=\"section-number\">01</span>", good: "<h2>Features</h2>" },
    RuleCatalogEntry { id: "icon-tile-stack", category: "slop", severity: "warning", immediate: false, fixable: false, blast_radius: 1.05, description: "Rounded-square icon tile stacked above every card heading", rationale: "Vary visual structure beyond identical icon-tile grids.", bad: "<div class=\"w-12 rounded-xl\"><svg/></div><h3>", good: "<h3>Fast</h3>" },
    RuleCatalogEntry { id: "italic-serif-display", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Formulaic single italic-serif word inside h1", rationale: "Use authentic typographic contrast.", bad: "<h1>Build <em class=\"font-serif italic\">magic</em></h1>", good: "<h1>Build reliable systems</h1>" },
    RuleCatalogEntry { id: "oversized-h1", category: "slop", severity: "warning", immediate: false, fixable: false, blast_radius: 1.05, description: "Display headline above 6rem (96px)", rationale: "Craft Floor caps display headlines at 6rem.", bad: "h1 { font-size: 8rem; }", good: "h1 { font-size: clamp(2.5rem, 5vw, 4.5rem); }" },
    RuleCatalogEntry { id: "extreme-negative-tracking", category: "slop", severity: "warning", immediate: true, fixable: true, blast_radius: 1.10, description: "Letter-spacing tighter than -0.04em causes glyph collision", rationale: "Craft Floor tracking minimum is -0.04em.", bad: "letter-spacing: -0.08em;", good: "letter-spacing: -0.03em;" },
    RuleCatalogEntry { id: "gpt-thin-border-wide-shadow", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Hairline border combined with wide shadow-xl/2xl", rationale: "Declare elevation once: border OR shadow.", bad: "<div class=\"border shadow-2xl\">", good: "<div class=\"border\">" },
    RuleCatalogEntry { id: "repeating-stripes-gradient", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Decorative repeating-linear-gradient stripe fill", rationale: "Use clean flat surfaces.", bad: "repeating-linear-gradient(45deg, ...)", good: "var(--surface-subtle)" },
    RuleCatalogEntry { id: "codex-grid-background", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Synthetic two-axis CSS grid-line backdrop", rationale: "Reserve grid backdrops for real canvases.", bad: "linear-gradient(...1px, transparent 1px), linear-gradient(...)", good: "var(--surface-canvas)" },
    RuleCatalogEntry { id: "shape-assembled-illustration", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Large inline SVG assembled from 14+ primitive shapes", rationale: "Use genuine artwork or photography for hero visuals.", bad: "<svg viewBox=\"0 0 800 600\">...15 primitives...</svg>", good: "<img src=\"/artwork/hero.webp\" alt=\"...\" />" },
    RuleCatalogEntry { id: "glassmorphism-soup", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.05, description: "Heavy backdrop-filter: blur(...) overuse (>= 4 layers)", rationale: "Simplify surface hierarchy for legibility.", bad: "backdrop-filter: blur(20px);", good: "background: var(--surface-elevated);" },
    RuleCatalogEntry { id: "placeholder-lorem-copy", category: "slop", severity: "error", immediate: true, fixable: false, blast_radius: 1.30, description: "Unfinished Lorem ipsum placeholder text left in output", rationale: "Ship real copy in every state.", bad: "<p>Lorem ipsum dolor sit amet</p>", good: "<p>Real product copy</p>" },
    RuleCatalogEntry { id: "marketing-buzzword", category: "slop", severity: "warning", immediate: false, fixable: false, blast_radius: 1.05, description: "Generic AI marketing buzzwords (supercharge, revolutionize, seamless)", rationale: "Replace hype with concrete product capabilities.", bad: "<p>Supercharge your workflow</p>", good: "<p>Run audits in 15ms locally</p>" },
    RuleCatalogEntry { id: "theater-slop-phrase", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Empty theater slogans (crafted with precision, built for the future)", rationale: "State factual product truth.", bad: "<p>Crafted with precision.</p>", good: "<p>Deterministic WCAG 2.1 linter.</p>" },
    RuleCatalogEntry { id: "em-dash-overuse", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Heavy em-dash cadence (6+ in one UI file)", rationale: "Prefer crisp sentences and periods.", bad: "Fast — reliable — effortless — ...", good: "Fast, reliable, and effortless." },
    RuleCatalogEntry { id: "aphoristic-cadence", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Aphoristic 'Not just X. It's Y.' AI copy cadence", rationale: "State what the product IS directly.", bad: "Not just a linter. It's a partner.", good: "A deterministic design linter." },
    RuleCatalogEntry { id: "monotonous-spacing", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Monotonous uniform Tailwind spacing across >= 10 utilities", rationale: "Vary rhythm between tight groups and generous sections.", bad: "gap-6 p-6 on every container", good: "gap-2 inside groups, py-16 between sections" },
    RuleCatalogEntry { id: "flat-type-hierarchy", category: "slop", severity: "warning", immediate: false, fixable: false, blast_radius: 1.10, description: "h1 / body font-size ratio below 1.25x", rationale: "Establish clear typographic scale contrast (>= 1.5x).", bad: "body { font-size: 16px; } h1 { font-size: 18px; }", good: "body { font-size: 16px; } h1 { font-size: 2.5rem; }" },
    RuleCatalogEntry { id: "tasteful-default-font", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.05, description: "Wave-2 tasteful-default font (Bricolage Grotesque, Manrope, Satoshi, General Sans, Newsreader, Playfair, Syne, Montserrat, Poppins)", rationale: "Choose type from the subject's own world or explicitly allowlist the brand's real face.", bad: "font-family: 'Bricolage Grotesque', sans-serif;", good: "/* Pinned brand typeface in DESIGN.md / sauce-allow */" },
    RuleCatalogEntry { id: "bracket-section-label", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Wave-2 decorative bracketed section tags ([ Work ], (04))", rationale: "Let the heading carry the section without bracket ornaments.", bad: "<span>[ Services ]</span><h2>What we do</h2>", good: "<h2>Services</h2>" },
    RuleCatalogEntry { id: "tasteful-slop-copy", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.00, description: "Wave-2 tasteful-default copy (thoughtfully crafted, no fluff, built for people who)", rationale: "State specifically what, for whom, and from when.", bad: "<p>Thoughtfully crafted with no fluff.</p>", good: "<p>Ships in 48 hours from Portland.</p>" },
    RuleCatalogEntry { id: "emoji-in-ui-chrome", category: "slop", severity: "error", immediate: true, fixable: false, blast_radius: 1.25, description: "Emoji used as UI chrome icon in buttons, headings, or navigation", rationale: "Use one consistent line icon set at uniform stroke weight, or plain text.", bad: "<button>🚀 Launch</button>", good: "<button>Launch</button>" },
    RuleCatalogEntry { id: "greeting-page-title", category: "slop", severity: "warning", immediate: true, fixable: false, blast_radius: 1.15, description: "Dashboard title opens with generic 'Welcome back' greeting instead of the answer", rationale: "The heading is the answer: state what needs attention now.", bad: "<h1>Welcome back, Maya!</h1>", good: "<h1>Three shipments will not make Friday</h1>" },
    RuleCatalogEntry { id: "fake-placeholder-data", category: "slop", severity: "error", immediate: true, fixable: false, blast_radius: 1.30, description: "Fake placeholder data ($123,456, John Doe, Acme Corp, Trusted by 10,000+) left in UI", rationale: "Replace placeholder figures and names with real domain content.", bad: "<span>$123,456</span>", good: "<span>$48,210 (Q3 audited)</span>" },
    RuleCatalogEntry { id: "shout-exclamation-ui", category: "slop", severity: "warning", immediate: true, fixable: false, blast_radius: 1.05, description: "Double exclamation marks (!!) in interface controls, headings, or toasts", rationale: "Use calm, direct interface statements.", bad: "<button>Save now!!</button>", good: "<button>Save changes</button>" },
    RuleCatalogEntry { id: "grain-overlay-slop", category: "slop", severity: "advisory", immediate: false, fixable: false, blast_radius: 1.05, description: "Full-page SVG feTurbulence / noise grain film laid over text", rationale: "Apply grain only on a dedicated shader or 3D canvas (Earned Atmosphere), never over typography.", bad: "<div class=\"grain-overlay\"></div>", good: "/* Clean matte ground */" },
];

pub fn rule_blast_radius(rule_id: &str) -> f64 {
    RULE_CATALOG
        .iter()
        .find(|r| r.id == rule_id)
        .map(|r| r.blast_radius)
        .unwrap_or(1.0)
}

fn extract_class_attr_values(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let lower = line.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("class") {
        let start = pos + rel;
        let tail = &line[start..];
        if let Some(eq) = tail.find('=') {
            let after_eq = tail[eq + 1..].trim_start();
            let q = after_eq.as_bytes().first().copied();
            if matches!(q, Some(b'"' | b'\'' | b'`')) {
                let qch = q.unwrap() as char;
                if let Some(end) = after_eq[1..].find(qch) {
                    out.push(&after_eq[1..1 + end]);
                }
            }
        }
        pos = start + 5;
    }
    out
}

struct QualityEmitter<'a> {
    lines: &'a [&'a str],
    rel_file: &'a str,
    immediate_only: bool,
    cfg: &'a Heav3nsPassConfig,
    raw: Vec<DesignFinding>,
}

impl<'a> QualityEmitter<'a> {
    fn push(&mut self, rule: (&str, &str, &str), flags: (bool, bool), line_idx: usize, msg: String) {
        let (rule_id, cat, sev) = rule;
        let (immediate, fixable) = flags;
        if (self.immediate_only && !immediate) || self.cfg.is_rule_off(rule_id) {
            return;
        }
        let eff_sev = self.cfg.severity_override(rule_id).unwrap_or(sev);
        let cur = self.lines.get(line_idx).copied().unwrap_or("");
        self.raw.push(DesignFinding {
            rule_id: rule_id.to_string(),
            category: cat.to_string(),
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

struct StyleContext<'a> {
    css_vars: &'a BTreeMap<String, String>,
    tokens: Option<&'a DesignTokens>,
    has_design_tokens: bool,
    has_focus_visible: bool,
    has_reduced_motion: bool,
    has_css_vars: bool,
}

#[derive(Default)]
struct StyleScanState {
    important_count: usize,
    keyframes_line: Option<usize>,
    in_body_or_p: bool,
    in_hover: bool,
    in_primary_surface: bool,
    block_fg: Option<(String, usize)>,
    block_bg: Option<(String, usize)>,
}

fn scan_tailwind_class_line(emit: &mut QualityEmitter<'_>, idx: usize, line: &str) {
    for cls_str in extract_class_attr_values(line) {
        let mut bg_tok: Option<(&str, crate::plumbing::heav3ns_pass_color::RgbColor)> = None;
        let mut fg_tok: Option<(&str, crate::plumbing::heav3ns_pass_color::RgbColor)> = None;
        let (mut is_large, mut has_card, mut has_cramped) = (false, false, false);
        let (mut has_focus_ring, mut has_focus_outline_none) = (false, false);

        for cls in cls_str.split_whitespace() {
            if cls == "card" { has_card = true; }
            if cls == "p-0" || cls == "p-1" { has_cramped = true; }
            if cls == "focus:outline-none" { has_focus_outline_none = true; }
            if cls.contains("focus-visible:ring") || cls.contains("focus:ring") || cls.contains("focus-visible:outline") {
                has_focus_ring = true;
            }
            if cls == "transition-all" {
                emit.push(("transition-all", "motion", "warning"), (true, true), idx, "Tailwind `transition-all` animates all properties. Prefer `transition-colors` or `transition-transform`.".into());
            }
            if matches!(cls, "text-2xl" | "text-3xl" | "text-4xl" | "text-5xl" | "text-6xl" | "text-7xl") {
                is_large = true;
            }
            if let Some(rest) = cls.strip_prefix("bg-").filter(|_| !cls.contains(':')) {
                if let Some(c) = parse_tailwind_token(rest) { bg_tok = Some((cls, c)); }
            } else if let Some(rest) = cls.strip_prefix("text-").filter(|_| !cls.contains(':')) {
                if let Some(c) = parse_tailwind_token(rest) { fg_tok = Some((cls, c)); }
            }
            if let Some(px) = cls.strip_prefix("text-[").and_then(|s| s.strip_suffix("px]")).and_then(|n| n.parse::<f64>().ok()) {
                if px > 0.0 && px < 12.0 {
                    emit.push(("tiny-text", "quality", "warning"), (true, false), idx, format!("Tiny arbitrary Tailwind font size (`{cls}`). Use `text-xs` (12px) or larger."));
                }
            }
            if let Some(z_str) = cls.strip_prefix("z-[").and_then(|s| s.strip_suffix(']')) {
                if z_str.parse::<i64>().is_ok_and(|z| z >= 1000) {
                    emit.push(("z-index-war", "quality", "advisory"), (false, false), idx, format!("Arbitrary high z-index (`{cls}`). Use a semantic stacking scale."));
                }
            }
            for pfx in ["mt-[", "mb-[", "ml-[", "mr-[", "mx-[", "my-[", "m-[", "pt-[", "pb-[", "pl-[", "pr-[", "px-[", "py-[", "p-[", "gap-["] {
                if let Some(px) = cls.strip_prefix(pfx).and_then(|s| s.strip_suffix("px]")).and_then(|n| n.parse::<u32>().ok()) {
                    if px > 2 && px % 4 != 0 {
                        emit.push(("arbitrary-off-grid-spacing", "quality", "advisory"), (false, false), idx, format!("Off-grid arbitrary spacing (`{cls}`). Use 4px/8px scale steps."));
                    }
                }
            }
        }

        if has_focus_outline_none && !has_focus_ring {
            emit.push(("focus-outline-removed", "a11y", "error"), (true, false), idx, "Tailwind `focus:outline-none` without `focus-visible:ring` replacement.".into());
        }
        if has_card && has_cramped {
            emit.push(("cramped-padding", "quality", "advisory"), (false, false), idx, "Cramped padding (`p-0`/`p-1`) on a `.card` container.".into());
        }
        if let (Some((bg_cls, bg_c)), Some((fg_cls, fg_c))) = (bg_tok, fg_tok) {
            if bg_c.a >= 0.8 {
                let ratio = fg_c.contrast_ratio(&bg_c);
                let min = if is_large { 3.0 } else { 4.5 };
                if ratio < min {
                    emit.push(("low-contrast", "quality", "error"), (true, false), idx, format!("Low WCAG contrast ({ratio:.2}:1 < {min}:1) for `{fg_cls}` on `{bg_cls}`."));
                }
            }
            if bg_c.is_chromatic_surface() && fg_c.is_grayish() {
                emit.push(("gray-on-color", "quality", "warning"), (true, false), idx, format!("Neutral gray `{fg_cls}` on colored surface `{bg_cls}`. Tint text from surface hue."));
            }
        }
    }
}

fn scan_markup_line(emit: &mut QualityEmitter<'_>, idx: usize, l: &str, prev_heading_lvl: &mut u8) {
    if l.contains("user-scalable=no") || l.contains("user-scalable=0") || l.contains("maximum-scale=1.0") || l.contains("maximum-scale=1\"") {
        emit.push(("zoom-disabled", "a11y", "error"), (true, true), idx, "Viewport meta disables user pinch-to-zoom (WCAG 1.4.4).".into());
    }
    if l.contains("<html") && !l.contains("lang=") {
        emit.push(("missing-lang-attr", "a11y", "warning"), (true, true), idx, "`<html>` element missing `lang` attribute (WCAG 3.1.1).".into());
    }
    if let Some(ti_idx) = l.find("tabindex=") {
        let tail = l[ti_idx + 9..].trim_start_matches(['"', '\'', '{']);
        let digits: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.parse::<u32>().is_ok_and(|n| n > 0) {
            emit.push(("positive-tabindex", "a11y", "warning"), (true, true), idx, format!("Positive tabindex ({digits}) disrupts keyboard focus order. Use `0`."));
        }
    }
    if (l.contains("<div") || l.contains("<span"))
        && (l.contains("onclick=") || l.contains("onclick={") || l.contains("@click=") || l.contains("on:click="))
        && !(l.contains("role=") && l.contains("tabindex"))
    {
        emit.push(("non-semantic-click", "a11y", "error"), (true, false), idx, "Clickable `<div>`/`<span>` without semantic `<button>` or keyboard role+tabIndex.".into());
    }
    if l.contains("<img ") && !l.contains("alt=") {
        emit.push(("missing-alt-text", "a11y", "error"), (true, false), idx, "`<img>` element missing `alt` attribute.".into());
    }
    if l.contains("<img ") && (!l.contains("width=") || !l.contains("height=")) {
        emit.push(("img-missing-dimensions", "quality", "warning"), (true, false), idx, "`<img>` missing explicit `width` and `height` attributes (causes CLS layout jump).".into());
    }
    if l.contains("<img")
        && (l.contains("src=\"\"") || l.contains("src=''") || l.contains("src=\"#\"")
            || l.contains("via.placeholder.com") || l.contains("placehold.it") || l.contains("placehold.co") || l.contains("dummyimage.com"))
    {
        emit.push(("broken-image", "quality", "error"), (true, false), idx, "Broken or placeholder image `src` detected. Ship a real asset.".into());
    }
    if l.contains("<input ")
        && !l.contains("type=\"hidden\"") && !l.contains("type=\"submit\"") && !l.contains("type=\"button\"") && !l.contains("type=\"reset\"")
        && !l.contains("aria-label") && !l.contains("id=")
    {
        emit.push(("missing-form-label", "a11y", "error"), (true, false), idx, "`<input>` has no `id` (for `<label>`), `aria-label`, or `aria-labelledby`.".into());
    }
    for lvl in 1u8..=6 {
        let tag = format!("<h{lvl}");
        if l.contains(&tag) {
            if *prev_heading_lvl > 0 && lvl > *prev_heading_lvl + 1 {
                emit.push(("skipped-heading", "quality", "warning"), (true, false), idx, format!("Skipped heading level: `<h{lvl}>` follows `<h{}>`.", *prev_heading_lvl));
            }
            *prev_heading_lvl = lvl;
        }
    }
}

fn scan_style_properties_line(
    emit: &mut QualityEmitter<'_>,
    idx: usize,
    line: &str,
    l: &str,
    has_focus_visible: bool,
    st: &mut StyleScanState,
) {
    let trimmed = l.trim();
    if (trimmed.starts_with("body") || trimmed.starts_with("p ") || trimmed.starts_with("p{")) && trimmed.contains('{') {
        st.in_body_or_p = true;
    }
    if trimmed.contains(":hover") && trimmed.contains('{') { st.in_hover = true; }
    if (trimmed.starts_with("main") || trimmed.starts_with("section") || trimmed.starts_with("article") || trimmed.starts_with("h1") || trimmed.starts_with(".hero")) && trimmed.contains('{') {
        st.in_primary_surface = true;
    }
    if (l.contains("outline: none") || l.contains("outline:none") || l.contains("outline: 0")) && !has_focus_visible && !l.contains("box-shadow") {
        emit.push(("focus-outline-removed", "a11y", "error"), (true, false), idx, "Focus outline removed without `:focus-visible` replacement.".into());
    }
    if l.contains("transition: all") || l.contains("transition:all") {
        emit.push(("transition-all", "motion", "warning"), (true, true), idx, "`transition: all` triggers layout thrash. Specify explicit properties (`transform, opacity`).".into());
    }
    if l.contains("will-change: all") || l.contains("will-change:all") {
        emit.push(("will-change-overuse", "motion", "advisory"), (false, false), idx, "`will-change: all` wastes GPU layer memory.".into());
    }
    if l.contains("100vh") && !l.contains("100dvh") && !l.contains("100svh") {
        emit.push(("viewport-vh-trap", "quality", "warning"), (true, true), idx, "`100vh` clips under mobile browser chrome. Upgrade to `100dvh`.".into());
    }
    if l.contains("@keyframes") && st.keyframes_line.is_none() { st.keyframes_line = Some(idx); }
    if l.contains("!important") { st.important_count += 1; }
    if l.contains("text-align: justify") || l.contains("text-align:justify") || l.contains("text-justify") {
        emit.push(("justified-text", "quality", "warning"), (false, false), idx, "Justified text creates uneven word spacing rivers. Use `text-align: start`.".into());
    }
    if let Some(mw) = extract_css_prop_value(line, "max-width") {
        if mw.strip_suffix("ch").and_then(|n| n.trim().parse::<f64>().ok()).is_some_and(|ch| ch > 85.0) {
            emit.push(("line-length", "quality", "warning"), (false, false), idx, format!("Excessive prose line measure (`{mw}`). Optimal width is 60ch–75ch."));
        }
    }
    if let Some(fs) = extract_css_prop_value(line, "font-size") {
        if fs.strip_suffix("px").and_then(|n| n.trim().parse::<f64>().ok()).is_some_and(|px| px > 0.0 && px < 12.0) {
            emit.push(("tiny-text", "quality", "warning"), (true, false), idx, format!("Tiny text (`{fs}`). Keep readable UI text at >= 12px (body >= 16px)."));
        }
    }
    if st.in_body_or_p {
        if let Some(lh) = extract_css_prop_value(line, "line-height") {
            if lh.parse::<f64>().is_ok_and(|v| v > 0.0 && v < 1.25) {
                emit.push(("tight-leading", "quality", "warning"), (false, false), idx, format!("Tight line-height (`{lh}`) on body/paragraph text. Aim for 1.45–1.65."));
            }
        }
        if l.contains("text-transform: uppercase") || l.contains("text-transform:uppercase") {
            emit.push(("all-caps-body", "quality", "warning"), (false, false), idx, "Body/paragraph styled with `text-transform: uppercase`.".into());
        }
        if let Some(ls) = extract_css_prop_value(line, "letter-spacing") {
            if ls.strip_suffix("em").and_then(|n| n.trim().parse::<f64>().ok()).is_some_and(|em| em >= 0.2) {
                emit.push(("wide-tracking", "quality", "warning"), (false, false), idx, format!("Excessively wide letter-spacing (`{ls}`) on body/paragraph text."));
            }
        }
    }
    if st.in_hover && (l.contains("padding:") || l.contains("margin:") || l.contains("border-width:") || l.contains("font-weight:")) {
        emit.push(("hover-layout-shift", "quality", "warning"), (true, false), idx, "Geometry-mutating property inside `:hover` causes layout shift. Use `transform` or `box-shadow`.".into());
    }
    if st.in_primary_surface && (l.contains("opacity: 0;") || l.contains("opacity:0;") || l.ends_with("opacity: 0") || l.contains("opacity: 0}")) {
        emit.push(("content-hidden-at-rest", "quality", "error"), (true, false), idx, "Primary surface or heading set to `opacity: 0` at rest. Keep content visible by default.".into());
    }
    if let Some(sh) = extract_css_prop_value(line, "box-shadow") {
        let parts: Vec<&str> = sh.split_whitespace().collect();
        if parts.len() >= 4 && parts[0].ends_with("px") && parts[1].ends_with("px") && (parts[2] == "0" || parts[2] == "0px") && parts[0] != "0px" && parts[1] != "0px" {
            emit.push(("hard-offset-shadow", "quality", "advisory"), (false, false), idx, format!("Hard zero-blur offset shadow (`{sh}`). Verify neobrutalist aesthetic is intentional."));
        }
    }
    if l.contains("clip-path:") && l.contains("polygon(") && l.matches(',').count() >= 5 {
        emit.push(("organic-clip-path", "quality", "advisory"), (false, false), idx, "High-vertex `clip-path: polygon(...)` detected. Prefer an alpha-matted cutout asset.".into());
    }
    if let Some(z) = extract_css_prop_value(line, "z-index") {
        if z.parse::<i64>().is_ok_and(|n| n >= 1000) {
            emit.push(("z-index-war", "quality", "advisory"), (false, false), idx, format!("Arbitrary high z-index ({z}). Replace with a semantic stacking scale."));
        }
    }
}

fn scan_style_contrast_and_tokens(
    emit: &mut QualityEmitter<'_>,
    idx: usize,
    line: &str,
    trimmed: &str,
    ctx: &StyleContext<'_>,
    st: &mut StyleScanState,
) {
    if let Some(col) = extract_css_prop_value(line, "color") {
        let expr = if col.to_ascii_lowercase().starts_with("var(") { col.trim() } else { col.split_whitespace().next().unwrap_or(col) };
        if resolve_css_color_value(expr, ctx.css_vars).is_some() {
            st.block_fg = Some((expr.to_string(), idx));
        }
    }
    if let Some(bg) = extract_css_prop_value(line, "background-color").or_else(|| extract_css_prop_value(line, "background")) {
        let expr = if bg.to_ascii_lowercase().starts_with("var(") { bg.trim() } else { bg.split_whitespace().next().unwrap_or(bg) };
        if resolve_css_color_value(expr, ctx.css_vars).is_some() {
            st.block_bg = Some((expr.to_string(), idx));
        }
    }
    if line.contains('}') {
        if let (Some((fg_s, fg_line)), Some((bg_s, _))) = (st.block_fg.take(), st.block_bg.take()) {
            if let (Some((fg, fg_res)), Some((bg, bg_res))) = (
                resolve_css_color_value(&fg_s, ctx.css_vars),
                resolve_css_color_value(&bg_s, ctx.css_vars),
            ) {
                if bg.a >= 0.8 {
                    let ratio = fg.contrast_ratio(&bg);
                    if ratio < 4.5 {
                        let label = if fg_s != fg_res || bg_s != bg_res {
                            format!("`{fg_s}` ({fg_res}) on `{bg_s}` ({bg_res})")
                        } else {
                            format!("`{fg_s}` on `{bg_s}`")
                        };
                        emit.push(("low-contrast", "quality", "error"), (true, false), fg_line, format!("WCAG 2.1 AA contrast failure: {label} = {ratio:.2}:1 (minimum 4.5:1)."));
                    }
                    if bg.is_chromatic_surface() && fg.is_grayish() {
                        emit.push(("gray-on-color", "quality", "warning"), (true, false), fg_line, format!("Neutral gray `{fg_s}` on colored surface `{bg_s}`. Tint text from the surface hue."));
                    }
                }
            }
        }
        st.in_body_or_p = false;
        st.in_hover = false;
        st.in_primary_surface = false;
    }

    if let Some(toks) = ctx.tokens {
        if !toks.colors.is_empty() && !trimmed.starts_with("--") {
            for prop in ["color", "background-color", "border-color"] {
                if let Some(val) = extract_css_prop_value(line, prop) {
                    let first = val.split_whitespace().next().unwrap_or(val);
                    if first.starts_with('#') {
                        if let Some(c) = parse_css_color(first) {
                            let hex = c.to_hex();
                            if hex != "#ffffff" && hex != "#000000" && !toks.colors.contains(&hex) {
                                emit.push(("design-system-color", "tokens", "advisory"), (false, false), idx, format!("Color `{first}` ({hex}) is not declared in DESIGN.md."));
                            }
                        }
                    }
                }
            }
        }
        if !toks.fonts.is_empty() {
            if let Some(ff) = extract_css_prop_value(line, "font-family") {
                let first = ff.split(',').next().unwrap_or("").trim().trim_matches(|c| matches!(c, '\'' | '"' | '`')).to_ascii_lowercase();
                if !first.is_empty() && !first.starts_with("var(")
                    && !matches!(first.as_str(), "sans-serif" | "serif" | "monospace" | "system-ui" | "inherit" | "ui-sans-serif" | "ui-monospace")
                    && !toks.fonts.contains(&first)
                {
                    emit.push(("design-system-font", "tokens", "warning"), (false, false), idx, format!("Font \"{first}\" is not listed in DESIGN.md."));
                }
            }
        }
    }
    if ctx.has_design_tokens && ctx.has_css_vars && line.contains('#') && !trimmed.starts_with("--")
        && extract_css_prop_value(line, "color").is_some_and(|v| v.starts_with('#'))
    {
        emit.push(("raw-hex-drift", "tokens", "advisory"), (false, false), idx, "Hardcoded hex color alongside CSS custom properties; prefer semantic token.".into());
    }
}

fn scan_whole_file_quality_rules(
    emit: &mut QualityEmitter<'_>,
    ctx: &StyleContext<'_>,
    lower_all: &str,
    lines: &[&str],
    ext: &str,
    is_markup: bool,
    st: &StyleScanState,
) {
    if let Some(kf_line) = st.keyframes_line {
        if !ctx.has_reduced_motion {
            emit.push(("missing-reduced-motion", "motion", "warning"), (false, false), kf_line, "@keyframes animation declared without `@media (prefers-reduced-motion: reduce)`.".into());
        }
    }
    if st.important_count >= 5 {
        emit.push(("important-override-spam", "quality", "advisory"), (false, false), 0, format!("{} `!important` overrides in file; refactor CSS specificity.", st.important_count));
    }
    if is_markup && lower_all.contains("<table") && !lower_all.contains("tabular-nums") {
        let tbl_line = lines.iter().position(|l| l.to_ascii_lowercase().contains("<table")).unwrap_or(0);
        emit.push(("missing-tabular-nums", "quality", "warning"), (false, false), tbl_line, "`<table>` lacks `tabular-nums` (`font-variant-numeric: tabular-nums`) so numeric columns stay aligned.".into());
    }
    if matches!(ext, "css" | "scss")
        && lower_all.contains(":root")
        && (lower_all.contains("--bg") || lower_all.contains("--surface") || lower_all.contains("--accent"))
        && !lower_all.contains("::selection")
        && !lower_all.contains("scrollbar-color")
        && !lower_all.contains("::-webkit-scrollbar")
        && !lower_all.contains("accent-color")
    {
        let root_line = lines.iter().position(|l| l.to_ascii_lowercase().contains(":root")).unwrap_or(0);
        emit.push(("unthemed-browser-surfaces", "quality", "advisory"), (false, false), root_line, "Themed stylesheet defines palette tokens without styling `::selection`, `accent-color`, or `scrollbar-color`.".into());
    }
}

fn apply_ignore_directives(content: &str, raw: Vec<DesignFinding>, line_count: usize) -> FileScanOutcome {
    let mut directives = parse_ignores(content);
    let mut kept = Vec::with_capacity(raw.len());
    let mut suppressed_count = 0usize;
    let mut suppressed_errors = 0usize;

    for f in raw {
        let mut matched = false;
        for d in &mut directives {
            if !d.rules.as_ref().is_none_or(|set| set.contains(&f.rule_id)) {
                continue;
            }
            if d.kind == "file" || d.target_line == Some(f.line) {
                d.used = true;
                matched = true;
                break;
            }
        }
        if matched {
            suppressed_count += 1;
            if f.severity == "error" {
                suppressed_errors += 1;
            }
        } else {
            kept.push(f);
        }
    }

    let blanket_waivers = directives.iter().filter(|d| d.rules.is_none()).count();
    let unused_ignores: Vec<IgnoreDirective> = directives.into_iter().filter(|d| !d.used).collect();
    FileScanOutcome { findings: kept, line_count, suppressed_count, suppressed_errors, blanket_waivers, unused_ignores }
}

/// Scans a single UI/style source file with full 60-rule coverage, static `var(--*)` cascade
/// resolution (zero-Chrome WCAG 2.1 contrast on tokenized CSS), `.heav3ns.json` overrides,
/// `DESIGN.md` token drift checks, and comment-aware ignore tracking.
pub fn scan_design_content_with_vars(
    content: &str,
    rel_file: &str,
    tokens: Option<&DesignTokens>,
    cfg: &Heav3nsPassConfig,
    workspace_vars: Option<&BTreeMap<String, String>>,
    immediate_only: bool,
) -> FileScanOutcome {
    let lines: Vec<&str> = content.lines().collect();
    let lower_all = content.to_ascii_lowercase();
    let ext = rel_file.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let is_markup = matches!(ext.as_str(), "html" | "htm" | "xhtml" | "jsx" | "tsx" | "vue" | "svelte" | "astro" | "mdx");
    let is_style = matches!(ext.as_str(), "css" | "scss" | "sass" | "less") || is_markup;

    let mut css_vars: BTreeMap<String, String> = workspace_vars.cloned().unwrap_or_default();
    if is_style && content.contains("--") {
        extract_css_custom_properties(content, &mut css_vars);
    }

    let mut raw: Vec<DesignFinding> = Vec::new();
    scan_slop_rules(content, &lines, rel_file, is_markup, is_style, immediate_only, cfg, &mut raw);

    let mut emit = QualityEmitter { lines: &lines, rel_file, immediate_only, cfg, raw };
    let style_ctx = StyleContext {
        css_vars: &css_vars,
        tokens,
        has_design_tokens: tokens.is_some_and(DesignTokens::has_tokens),
        has_focus_visible: lower_all.contains(":focus-visible") || lower_all.contains("focus-visible:ring") || lower_all.contains("focus-visible:outline"),
        has_reduced_motion: lower_all.contains("prefers-reduced-motion"),
        has_css_vars: lower_all.contains("--") && lower_all.contains("var(--"),
    };
    let mut style_state = StyleScanState::default();
    let mut prev_heading_lvl = 0u8;

    for (idx, &line) in lines.iter().enumerate() {
        let l = line.to_ascii_lowercase();
        let trimmed = l.trim();
        scan_tailwind_class_line(&mut emit, idx, line);
        if is_markup {
            scan_markup_line(&mut emit, idx, &l, &mut prev_heading_lvl);
        }
        if is_style {
            scan_style_properties_line(&mut emit, idx, line, &l, style_ctx.has_focus_visible, &mut style_state);
            scan_style_contrast_and_tokens(&mut emit, idx, line, trimmed, &style_ctx, &mut style_state);
        }
    }
    scan_whole_file_quality_rules(&mut emit, &style_ctx, &lower_all, &lines, &ext, is_markup, &style_state);
    apply_ignore_directives(content, emit.raw, lines.len())
}

/// Convenience wrapper using only file-local CSS custom properties.
pub fn scan_design_content_full(
    content: &str,
    rel_file: &str,
    tokens: Option<&DesignTokens>,
    cfg: &Heav3nsPassConfig,
    immediate_only: bool,
) -> FileScanOutcome {
    scan_design_content_with_vars(content, rel_file, tokens, cfg, None, immediate_only)
}

/// Convenience wrapper for callers without custom config or DESIGN.md tokens.
pub fn scan_design_content(content: &str, rel_file: &str, has_design_tokens: bool) -> (Vec<DesignFinding>, usize) {
    let dummy_tokens = if has_design_tokens {
        let mut t = DesignTokens::default();
        t.colors.insert("#000000".to_string());
        Some(t)
    } else {
        None
    };
    let res = scan_design_content_full(content, rel_file, dummy_tokens.as_ref(), &Heav3nsPassConfig::default(), false);
    (res.findings, res.line_count)
}

/// Applies all 7 safe, deterministic, zero-behavior-break auto-fixes:
/// `transition-all`, `viewport-vh-trap`, `zoom-disabled`, `missing-lang-attr`,
/// `positive-tabindex`, `bounce-easing`, and `extreme-negative-tracking`.
pub fn apply_safe_design_fixes(content: &str) -> (String, usize) {
    let mut out_lines: Vec<String> = Vec::new();
    let mut count = 0usize;

    for line in content.lines() {
        let mut cur = line.to_string();
        let trimmed = cur.trim_start();
        let is_comment = trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with('*') || trimmed.starts_with("<!--");
        if !is_comment {
            for (from, to) in [
                ("transition: all ", "transition: transform 200ms ease, opacity 200ms ease /* heav3ns-fixed */ "),
                ("transition:all ", "transition: transform 200ms ease, opacity 200ms ease /* heav3ns-fixed */ "),
                ("transition: all;", "transition: transform, opacity;"),
                ("transition-all", "transition-colors"),
                ("100vh", "100dvh"),
                (", user-scalable=no", ""),
                ("user-scalable=no,", ""),
                ("user-scalable=no", ""),
                (", maximum-scale=1.0", ""),
                (", maximum-scale=1", ""),
                ("<html>", "<html lang=\"en\">"),
                ("animate-bounce", ""),
            ] {
                if cur.contains(from) {
                    let hits = cur.matches(from).count();
                    cur = cur.replace(from, to);
                    count += hits;
                }
            }
            // Fix extreme negative letter-spacing (< -0.04em)
            if let Some(ls) = extract_css_prop_value(&cur, "letter-spacing").map(str::to_string) {
                if let Some(em) = ls.strip_suffix("em").and_then(|n| n.trim().parse::<f64>().ok()) {
                    if em < -0.04 {
                        cur = cur.replacen(&ls, "-0.03em", 1);
                        count += 1;
                    }
                }
            }
            // Fix positive tabindex="N" -> tabindex="0"
            let lower = cur.to_ascii_lowercase();
            if let Some(ti) = lower.find("tabindex=") {
                let after = &cur[ti + 9..];
                if let Some(q) = after.chars().next().filter(|&c| c == '"' || c == '\'') {
                    let digits: String = after[1..].chars().take_while(|c| c.is_ascii_digit()).collect();
                    if digits.parse::<u32>().is_ok_and(|n| n > 0) {
                        let old = format!("{q}{digits}{q}");
                        let new = format!("{q}0{q}");
                        if cur.contains(&old) {
                            cur = cur.replacen(&old, &new, 1);
                            count += 1;
                        }
                    }
                }
            }
            // Fix bounce cubic-bezier with negative control point
            if let Some(cb_start) = cur.find("cubic-bezier(") {
                if let Some(cb_end_rel) = cur[cb_start..].find(')') {
                    let seg = cur[cb_start..cb_start + cb_end_rel + 1].to_string();
                    if seg.contains(", -") || seg.contains(",-") {
                        cur = cur.replacen(&seg, "cubic-bezier(0.16, 1, 0.3, 1)", 1);
                        count += 1;
                    }
                }
            }
        }
        out_lines.push(cur);
    }

    let mut result = out_lines.join("\n");
    if content.ends_with('\n') {
        result.push('\n');
    }
    (result, count)
}
