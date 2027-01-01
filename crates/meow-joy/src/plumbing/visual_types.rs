// [LAYER: PLUMBING]
//! Pure data models and Tier-4 Mermaid fallback generator for visual documentation plates.
//! Hard Invariant: 0% I/O, zero unsafe, zero imports outside `std`/`serde`.

use serde::{Deserialize, Serialize};
use std::fmt::Write;

pub fn default_visual_version() -> String {
    "v1.0.0".to_string()
}

/// Parsed semantic version tuple `(major, minor, patch)` for deterministic ordering
/// (`v10.0.0 > v2.0.0`, never lexicographic).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SemVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SemVersion {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let rest = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        if rest.is_empty() {
            return None;
        }
        let mut parts = rest.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = match parts.next() {
            Some(p) => p.parse::<u64>().ok()?,
            None => 0,
        };
        let patch = match parts.next() {
            Some(p) => p.parse::<u64>().ok()?,
            None => 0,
        };
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
        })
    }

    pub fn format_tag(&self) -> String {
        format!("v{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Extracts `<!-- [DOC-VERSION: vX.Y.Z] -->` from the leading header lines of a Markdown file.
pub fn extract_doc_version_header(content: &str) -> Option<String> {
    for line in content.lines().take(12) {
        let trimmed = line.trim();
        if let Some(idx) = trimmed.find("[DOC-VERSION:") {
            let after = &trimmed[idx + "[DOC-VERSION:".len()..];
            if let Some(end) = after.find(']') {
                let candidate = after[..end].trim();
                if let Some(ver) = SemVersion::parse(candidate) {
                    return Some(ver.format_tag());
                }
            }
        }
    }
    None
}

/// Splits a versioned filename such as `01_arena_v1.2.0.svg`, `report-v2.md`, or `hud.v3.png`
/// into `(logical_family_stem, SemVersion, lowercase_ext)`.
pub fn split_versioned_filename(filename: &str) -> Option<(String, SemVersion, String)> {
    let dot = filename.rfind('.')?;
    let stem = &filename[..dot];
    let ext = filename[dot + 1..].to_ascii_lowercase();
    if stem.is_empty() || ext.is_empty() {
        return None;
    }
    // Look for separator `_v`, `-v`, or `.v` (case-insensitive `v`) near the end of stem.
    for sep_idx in stem
        .char_indices()
        .rev()
        .filter_map(|(i, c)| matches!(c, '_' | '-' | '.').then_some(i))
    {
        let base = &stem[..sep_idx];
        let tail = &stem[sep_idx + 1..];
        if !base.is_empty() && (tail.starts_with('v') || tail.starts_with('V')) && tail.len() >= 2 {
            if let Some(ver) = SemVersion::parse(tail) {
                return Some((base.to_string(), ver, ext));
            }
        }
    }
    None
}

/// Stamps or replaces a clean SemVer suffix (`_vX.Y.Z`) on a visual filename.
pub fn apply_version_to_filename(filename: &str, version: &str) -> String {
    let Some(ver) = SemVersion::parse(version) else {
        return filename.to_string();
    };
    let tag = ver.format_tag();
    if let Some((base_stem, _, ext)) = split_versioned_filename(filename) {
        return format!("{base_stem}_{tag}.{ext}");
    }
    if let Some(dot) = filename.rfind('.') {
        format!("{}_{}{}", &filename[..dot], tag, &filename[dot..])
    } else {
        format!("{filename}_{tag}.svg")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SweepCandidateKind {
    Doc,
    Visual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SweepCandidateReason {
    SupersededVersion,
    OrphanVisual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualSweepCandidate {
    pub path: String,
    pub kind: SweepCandidateKind,
    pub reason: SweepCandidateReason,
    pub version: Option<String>,
    pub superseded_by: Option<String>,
    pub family: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivedAssetEntry {
    pub original_path: String,
    pub archived_rel_path: String,
    pub kind: SweepCandidateKind,
    pub reason: SweepCandidateReason,
    pub version: Option<String>,
    pub superseded_by: Option<String>,
    pub bytes: u64,
    pub blake3: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveSealManifest {
    pub schema_version: u32,
    pub seal_id: String,
    pub created_at_epoch_secs: u64,
    pub source_root: String,
    pub reason: String,
    pub sealed: bool,
    pub merkle_root: String,
    pub entry_count: usize,
    pub total_bytes: u64,
    pub entries: Vec<ArchivedAssetEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualSweepReport {
    pub root_dir: String,
    pub archive_dir: String,
    pub dry_run: bool,
    pub include_orphans: bool,
    pub candidates_found: usize,
    pub archived_count: usize,
    pub preserved_active_count: usize,
    pub candidates: Vec<VisualSweepCandidate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seal: Option<ArchiveSealManifest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveBundleStatus {
    pub seal_id: String,
    pub bundle_dir: String,
    pub verified: bool,
    pub entry_count: usize,
    pub merkle_root: String,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveVerifyReport {
    pub archive_dir: String,
    pub passed: bool,
    pub bundles_checked: usize,
    pub bundles_verified: usize,
    pub bundles: Vec<ArchiveBundleStatus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VisualTheme {
    #[default]
    Dark,
    Light,
}

impl VisualTheme {
    pub fn from_str_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "dark" | "slate" | "midnight" => Some(Self::Dark),
            "light" | "print" | "paper" => Some(Self::Light),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArenaCard {
    pub index: String,
    pub title: String,
    pub detail: String,
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanePanel {
    pub header: String,
    pub lane_title: String,
    pub items: Vec<String>,
    pub metric_primary: String,
    pub metric_secondary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreboardRow {
    pub label: String,
    pub baseline_value: f64,
    pub zenith_value: f64,
    pub unit: String,
    pub speedup_badge: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KpiCard {
    pub label: String,
    pub value: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "archetype", rename_all = "kebab-case")]
pub enum VisualPlateKind {
    #[serde(rename_all = "camelCase")]
    Arena {
        cards: Vec<ArenaCard>,
        pipeline_steps: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    BeforeAfter { before: LanePanel, after: LanePanel },
    #[serde(rename_all = "camelCase")]
    DecisionGate {
        baseline_bug_steps: Vec<String>,
        entry_label: String,
        gate_label: String,
        gate_sublabel: String,
        fast_path_label: String,
        fast_path_title: String,
        fast_path_pills: Vec<String>,
        slow_path_label: String,
        slow_path_steps: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    Scoreboard {
        baseline_legend: String,
        zenith_legend: String,
        rows: Vec<ScoreboardRow>,
        kpi_cards: Vec<KpiCard>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualPlateSpec {
    pub id: String,
    pub filename: String,
    #[serde(default = "default_visual_version")]
    pub version: String,
    pub title: String,
    pub subtitle: String,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub badge_sublabel: Option<String>,
    pub takeaway: String,
    #[serde(flatten)]
    pub kind: VisualPlateKind,
}

fn mq(s: &str) -> String {
    s.replace('"', "'").replace(['\r', '\n'], " ")
}

fn mermaid_arena(out: &mut String, cards: &[ArenaCard], pipeline_steps: &[String]) {
    out.push_str("flowchart TD\n");
    for (i, c) in cards.iter().take(6).enumerate() {
        let _ = writeln!(out, "  C{i}[\"{} · {}\"]", mq(&c.index), mq(&c.title));
    }
    if pipeline_steps.is_empty() {
        return;
    }
    for (i, st) in pipeline_steps.iter().take(6).enumerate() {
        let _ = writeln!(out, "  P{i}[\"{}\"]", mq(st));
        if i > 0 {
            let _ = writeln!(out, "  P{} --> P{i}", i - 1);
        }
    }
    for i in 0..cards.len().min(6) {
        let _ = writeln!(out, "  C{i} --> P0");
    }
}

fn mermaid_before_after(out: &mut String, before: &LanePanel, after: &LanePanel) {
    out.push_str("flowchart LR\n");
    let _ = writeln!(
        out,
        "  subgraph BEFORE[\"{}\"]\n    B0[\"{}\"]\n    BM[\"{}\"]\n    B0 --> BM\n  end",
        mq(&before.header),
        mq(&before.lane_title),
        mq(&before.metric_primary)
    );
    let _ = writeln!(
        out,
        "  subgraph AFTER[\"{}\"]\n    A0[\"{}\"]\n    AM[\"{}\"]\n    A0 --> AM\n  end",
        mq(&after.header),
        mq(&after.lane_title),
        mq(&after.metric_primary)
    );
    out.push_str("  BEFORE --> AFTER\n");
}

fn mermaid_decision_gate(
    out: &mut String,
    entry_label: &str,
    gate_label: &str,
    fast_path_label: &str,
    fast_path_title: &str,
    slow_path_label: &str,
    slow_path_steps: &[String],
) {
    out.push_str("flowchart LR\n");
    let _ = writeln!(
        out,
        "  E[\"{}\"] --> G{{\"{}\"}}",
        mq(entry_label),
        mq(gate_label)
    );
    let _ = writeln!(
        out,
        "  G -->|\"{}\"| F[\"{}\"]",
        mq(fast_path_label),
        mq(fast_path_title)
    );
    for (i, st) in slow_path_steps.iter().take(3).enumerate() {
        let _ = writeln!(out, "  S{i}[\"{}\"]", mq(st));
        if i == 0 {
            let _ = writeln!(out, "  G -->|\"{}\"| S0", mq(slow_path_label));
        } else {
            let _ = writeln!(out, "  S{} --> S{i}", i - 1);
        }
    }
}

fn mermaid_scoreboard(out: &mut String, rows: &[ScoreboardRow]) {
    out.push_str("flowchart LR\n");
    for (i, r) in rows.iter().take(6).enumerate() {
        let _ = writeln!(
            out,
            "  R{i}[\"{}: {:.1} {} -> {:.2} {} ({})\"]",
            mq(&r.label),
            r.baseline_value,
            mq(&r.unit),
            r.zenith_value,
            mq(&r.unit),
            mq(&r.speedup_badge)
        );
    }
}

/// Renders a strictly validated Tier-4 Mermaid diagram fallback (quoted labels, supported types only).
pub fn render_mermaid_fallback(spec: &VisualPlateSpec) -> String {
    let mut out = String::from("```mermaid\n");
    match &spec.kind {
        VisualPlateKind::Arena {
            cards,
            pipeline_steps,
        } => mermaid_arena(&mut out, cards, pipeline_steps),
        VisualPlateKind::BeforeAfter { before, after } => {
            mermaid_before_after(&mut out, before, after)
        }
        VisualPlateKind::DecisionGate {
            entry_label,
            gate_label,
            fast_path_label,
            fast_path_title,
            slow_path_label,
            slow_path_steps,
            ..
        } => mermaid_decision_gate(
            &mut out,
            entry_label,
            gate_label,
            fast_path_label,
            fast_path_title,
            slow_path_label,
            slow_path_steps,
        ),
        VisualPlateKind::Scoreboard { rows, .. } => mermaid_scoreboard(&mut out, rows),
    }
    out.push_str("```\n");
    out
}
