// [LAYER: DOMAIN]
//! Pure Domain Documentation Sovereignty & Diátaxis Guardrails verifier (`docs_rules`).
//! Supersedes Node.js `bin/docs-check.mjs` with zero regex header duplication, fenced-code-safe
//! relative link resolution, optional `docs.config.json` taxonomy enforcement, and 0% I/O.

use crate::domain::visual_docs::{VisualReadiness, evaluate_visual_readiness};
use crate::plumbing::comment_styles::extract_header_tag;
use crate::plumbing::path_utils::normalize_slashes;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocsTaxonomyRule {
    pub prefix: String,
    pub hub: String,
    pub key: String,
    #[serde(default)]
    pub skip: Vec<String>,
    #[serde(default)]
    pub sections: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DocsCheckConfig {
    pub required_docs: Vec<String>,
    pub required_docs_readme_sections: Vec<String>,
    pub required_docs_readme_links: Vec<String>,
    pub require_mermaid_in_docs_readme: bool,
    pub require_visual_alt_text: bool,
    pub taxonomy_rules: Vec<DocsTaxonomyRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrokenDocLink {
    pub file: String,
    pub target: String,
    pub resolved: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocsCheckReport {
    pub passed: bool,
    pub root_dir: String,
    pub required_docs_checked: usize,
    pub markdown_files_scanned: usize,
    pub links_checked: usize,
    pub missing_docs: Vec<String>,
    pub missing_headers: Vec<String>,
    pub missing_sections: Vec<String>,
    pub broken_links: Vec<BrokenDocLink>,
    pub taxonomy_counts: BTreeMap<String, usize>,
    pub duration_ms: f64,
    #[serde(default)]
    pub visual_readiness: VisualReadiness,
}

#[derive(Debug, Clone)]
pub struct DocsWorkspaceSnapshot {
    pub all_paths: HashSet<String>,
    pub all_dirs: HashSet<String>,
    pub markdown_files: Vec<(String, String)>,
}

/// Evaluates documentation sovereignty purely in-memory against a pre-scanned snapshot.
/// `exists_fallback` allows the caller (Infrastructure) to verify confined targets inside
/// dot-directories (e.g. `.agents/...`) that are intentionally excluded from the markdown walk.
pub fn evaluate_docs_sovereignty(
    root_dir: &str,
    snapshot: &DocsWorkspaceSnapshot,
    config: &DocsCheckConfig,
    duration_ms: f64,
    exists_fallback: impl Fn(&str) -> bool,
) -> DocsCheckReport {
    let md_map: HashMap<&str, &str> = snapshot
        .markdown_files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();

    let mut missing_docs = Vec::new();
    for req in &config.required_docs {
        let norm = normalize_slashes(req).trim_start_matches("./").to_string();
        if !snapshot.all_paths.contains(&norm) {
            missing_docs.push(norm);
        }
    }

    let mut missing_headers = Vec::new();
    for (rel, content) in &snapshot.markdown_files {
        let (_, norm_zone) = extract_header_tag(content);
        if norm_zone.is_none() {
            missing_headers.push(rel.clone());
        }
    }

    let mut missing_sections = Vec::new();
    if let Some(&docs_readme) = md_map.get("docs/README.md") {
        for sec in &config.required_docs_readme_sections {
            if !docs_readme.contains(sec.as_str()) {
                missing_sections.push(format!("docs/README.md missing section: {sec}"));
            }
        }
        for req_link in &config.required_docs_readme_links {
            if !docs_readme.contains(req_link.as_str()) {
                missing_sections.push(format!("docs/README.md missing required link: {req_link}"));
            }
        }
        if config.require_mermaid_in_docs_readme && !docs_readme.contains("```mermaid") {
            missing_sections.push("docs/README.md missing Mermaid diagram".to_string());
        }
    }

    let mut taxonomy_counts: BTreeMap<String, usize> = BTreeMap::new();
    for rule in &config.taxonomy_rules {
        taxonomy_counts.entry(rule.key.clone()).or_insert(0);
        let hub_content = md_map.get(rule.hub.as_str()).copied().unwrap_or("");
        for (rel, content) in &snapshot.markdown_files {
            let Some(base) = rel.strip_prefix(&rule.prefix) else {
                continue;
            };
            if rule.skip.iter().any(|s| s == base) || base.contains('/') {
                continue;
            }
            *taxonomy_counts.entry(rule.key.clone()).or_insert(0) += 1;
            if !hub_content.contains(base) {
                missing_sections.push(format!("{} missing index link to: {base}", rule.hub));
            }
            for sec in &rule.sections {
                if !content.contains(sec.as_str()) {
                    missing_sections.push(format!("{rel} missing required section: {sec}"));
                }
            }
        }
    }

    let mut broken_links = Vec::new();
    let mut links_checked = 0usize;
    for (rel, raw_content) in &snapshot.markdown_files {
        let stripped = strip_fenced_and_inline_code(raw_content);
        for raw_target in extract_markdown_links(&stripped) {
            let trimmed = raw_target.trim();
            if trimmed.is_empty()
                || trimmed.starts_with("http://")
                || trimmed.starts_with("https://")
                || trimmed.starts_with("mailto:")
                || trimmed.starts_with("file://")
                || trimmed.starts_with("conversation://")
                || trimmed.starts_with('#')
            {
                continue;
            }
            let no_anchor = trimmed
                .split('#')
                .next()
                .unwrap_or("")
                .trim_end_matches('/');
            if no_anchor.is_empty() {
                continue;
            }
            links_checked += 1;
            let resolved = if let Some(abs_rel) = no_anchor.strip_prefix('/') {
                abs_rel.trim_start_matches('/').to_string()
            } else {
                resolve_doc_relative_path(rel, no_anchor)
            };

            let exists = snapshot.all_paths.contains(&resolved)
                || snapshot.all_paths.contains(&format!("{resolved}.md"))
                || snapshot.all_dirs.contains(&resolved)
                || exists_fallback(&resolved);
            if !exists {
                broken_links.push(BrokenDocLink {
                    file: rel.clone(),
                    target: trimmed.to_string(),
                    resolved,
                });
            }
        }
    }

    let prelim_passed = missing_docs.is_empty()
        && missing_headers.is_empty()
        && missing_sections.is_empty()
        && broken_links.is_empty();

    let visual_readiness =
        evaluate_visual_readiness(&snapshot.markdown_files, &snapshot.all_paths, prelim_passed);
    if config.require_visual_alt_text {
        for alt_err in &visual_readiness.missing_alt_text {
            missing_sections.push(format!("missing visual alt-text: {alt_err}"));
        }
    }

    let passed = missing_docs.is_empty()
        && missing_headers.is_empty()
        && missing_sections.is_empty()
        && broken_links.is_empty();

    DocsCheckReport {
        passed,
        root_dir: root_dir.to_string(),
        required_docs_checked: config.required_docs.len(),
        markdown_files_scanned: snapshot.markdown_files.len(),
        links_checked,
        missing_docs,
        missing_headers,
        missing_sections,
        broken_links,
        taxonomy_counts,
        duration_ms,
        visual_readiness,
    }
}

fn strip_fenced_and_inline_code(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_fence = false;
    for line in raw.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            out.push('\n');
            continue;
        }
        if in_fence {
            out.push('\n');
            continue;
        }
        let mut in_tick = false;
        for ch in line.chars() {
            if ch == '`' {
                if !in_tick {
                    // Preserve a non-empty placeholder so backtick-labeled links like [`file.rs`](path)
                    // remain valid links while inline code spans like `[fake](missing)` are neutralized.
                    out.push('_');
                }
                in_tick = !in_tick;
            } else if !in_tick {
                out.push(ch);
            }
        }
        out.push('\n');
    }
    out
}

fn extract_markdown_links(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut links = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(close_br) = text[i + 1..].find(']') {
                let label = &text[i + 1..i + 1 + close_br];
                let br_end = i + 1 + close_br;
                if !label.is_empty()
                    && !label.contains('\n')
                    && br_end + 1 < bytes.len()
                    && bytes[br_end + 1] == b'('
                {
                    if let Some(close_par) = text[br_end + 2..].find(')') {
                        let target = &text[br_end + 2..br_end + 2 + close_par];
                        if !target.contains('\n') {
                            links.push(target.to_string());
                        }
                        i = br_end + 2 + close_par + 1;
                        continue;
                    }
                }
            }
        }
        let ch = text[i..].chars().next().unwrap();
        i += ch.len_utf8();
    }
    links
}

fn resolve_doc_relative_path(from_file: &str, target: &str) -> String {
    let clean_from = normalize_slashes(from_file);
    let mut stack: Vec<&str> = clean_from
        .trim_start_matches("./")
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if !stack.is_empty() {
        stack.pop();
    }
    let clean_target = normalize_slashes(target);
    for seg in clean_target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    stack.join("/")
}
