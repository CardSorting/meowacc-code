// [LAYER: PLUMBING]
//! Pure, stateless sovereign documentation & deterministic knowledgebase grounder (`G22`, `G45`):
//! Parses `docs.config.json`, `ROADMAP.md`, `docs/CODE_TO_DOC_MAP.md`, `docs/wiki/README.md`,
//! `docs/kb/README.md`, and `docs/CONSTITUTION.md` to produce a Diátaxis-structured onboarding
//! dossier (Mental Models, Wiki chapters, 1-to-1 ADRs & Playbooks, KB symptom triage,
//! Constitutional laws, allowed Joyzoning zones, and mandatory verification gates).

use crate::plumbing::hash_and_math::fnv1a_32;
use serde_json::Value;

/// Raw bounded document texts read by an infrastructure adapter (`WorkspaceDocsGrounder`).
#[derive(Debug, Clone, Default)]
pub struct SovereignDocsSources<'a> {
    pub docs_config_json: Option<&'a str>,
    pub roadmap_md: Option<&'a str>,
    pub code_to_doc_map_md: Option<&'a str>,
    pub wiki_readme_md: Option<&'a str>,
    pub kb_readme_md: Option<&'a str>,
    pub constitution_md: Option<&'a str>,
    pub postmortems_readme_md: Option<&'a str>,
    pub arbiter_md: Option<&'a str>,
    /// When `true`, `verification_commands` are tailored to the detected repo ecosystems below.
    pub ecosystem_detected: bool,
    pub has_cargo: bool,
    pub has_package_json: bool,
    pub has_npm_verify: bool,
    pub has_swift_package: bool,
    pub has_swift_at_root: bool,
    pub has_pyproject: bool,
    /// Optional list of verified existing relative doc paths on disk.
    pub existing_docs: Option<&'a [String]>,
}

/// Pure deterministic Diátaxis onboarding dossier synthesized from `/docs` (`G22`, `G45`, `G64`, `G89`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroundedDocsBrief {
    pub digest: String,
    pub required_docs_count: usize,
    pub allowed_zones: Vec<String>,
    pub wiki_chapters: Vec<String>,
    pub adrs: Vec<String>,
    pub playbooks: Vec<String>,
    pub kb_symptoms: Vec<String>,
    pub constitutional_laws: Vec<String>,
    pub postmortems: Vec<String>,
    pub matched_docs: Vec<String>,
    pub active_roadmap_items: Vec<String>,
    pub verification_commands: Vec<String>,
    pub arbiter_doctrine_present: bool,
    pub rendered_markdown: String,
}

/// Infers canonical Joyzoning zones (`PLUMBING`, `DOMAIN`, `INFRASTRUCTURE`, `CORE`, `UI`) from
/// a list of workspace-relative file paths (`G45`, `G46`).
pub fn infer_zones_from_paths(paths: &[String]) -> Vec<String> {
    let mut zones = Vec::new();
    for raw in paths {
        let norm = raw.trim().trim_start_matches("./").replace('\\', "/");
        let zone = if norm.starts_with("src/plumbing/") || norm.starts_with("src/utils/") {
            Some("PLUMBING")
        } else if norm.starts_with("src/domain/") {
            Some("DOMAIN")
        } else if norm.starts_with("src/infrastructure/") {
            Some("INFRASTRUCTURE")
        } else if norm.starts_with("src/core/") {
            Some("CORE")
        } else if norm.starts_with("src/ui/")
            || norm.starts_with("native/")
            || norm.starts_with("docs/")
            || norm == "src/lib.rs"
            || norm == "src/main.rs"
            || norm.ends_with(".md")
        {
            Some("UI")
        } else {
            None
        };
        if let Some(z) = zone {
            if !zones.iter().any(|existing| existing == z) {
                zones.push(z.to_string());
            }
        }
    }
    zones.sort();
    zones
}

fn parse_required_docs(docs_config_json: Option<&str>) -> Vec<String> {
    let Some(cfg_str) = docs_config_json else { return Vec::new() };
    let Ok(val) = serde_json::from_str::<Value>(cfg_str) else { return Vec::new() };
    val.get("requiredDocs")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

fn collect_grounded_doc_buckets(
    owned_files: &[String],
    keywords: &[String],
    required_docs: &[String],
    sources: &SovereignDocsSources<'_>,
) -> (Vec<String>, Vec<String>, Vec<String>, Vec<String>) {
    let mut matched_docs: Vec<String> = [
        "AGENTS.md",
        "SOUL.md",
        "docs/CONSTITUTION.md",
        "docs/PROJECT_MAP.md",
        "docs/CODE_TO_DOC_MAP.md",
        "docs/architecture/current.md",
    ]
    .into_iter()
    .filter(|p| sources.existing_docs.is_none_or(|list| list.iter().any(|e| e == p)))
    .map(str::to_string)
    .collect();
    let mut wiki_chapters: Vec<String> = if sources
        .existing_docs
        .is_none_or(|list| list.iter().any(|e| e == "docs/wiki/mental-models.md"))
    {
        vec!["docs/wiki/mental-models.md".to_string()]
    } else {
        Vec::new()
    };
    let (mut adrs, mut playbooks) = (Vec::new(), Vec::new());

    if let Some(wiki_md) = sources.wiki_readme_md {
        for line in wiki_md.lines() {
            let low = line.to_ascii_lowercase();
            if keywords.iter().any(|k| low.contains(k)) || low.contains("mental-models.md") {
                for doc in extract_doc_paths_from_line(line, Some("docs/wiki/")) {
                    if doc.starts_with("docs/wiki/")
                        && doc != "docs/wiki/README.md"
                        && !wiki_chapters.contains(&doc)
                        && wiki_chapters.len() < 6
                    {
                        wiki_chapters.push(doc);
                    }
                }
            }
        }
    }
    if let Some(map_md) = sources.code_to_doc_map_md {
        for line in map_md.lines() {
            let low = line.to_ascii_lowercase();
            let hits_file = owned_files.iter().any(|f| {
                let norm = f.trim().trim_start_matches("./").to_ascii_lowercase();
                let stem = norm.rsplit('/').next().unwrap_or(&norm);
                !norm.is_empty() && (low.contains(&norm) || (!stem.is_empty() && low.contains(stem)))
            });
            if hits_file || keywords.iter().any(|k| low.contains(k)) {
                for token in extract_doc_paths_from_line(line, Some("docs/")) {
                    classify_doc_bucket(&token, &mut wiki_chapters, &mut adrs, &mut playbooks, &mut matched_docs);
                }
            }
        }
    }
    for doc in required_docs {
        let low = doc.to_ascii_lowercase();
        if keywords.iter().any(|k| low.contains(k)) {
            classify_doc_bucket(doc, &mut wiki_chapters, &mut adrs, &mut playbooks, &mut matched_docs);
        }
    }
    if playbooks.is_empty() {
        playbooks.push("docs/playbooks/architectural-violation-remediation.md".to_string());
    }
    (wiki_chapters, adrs, playbooks, matched_docs)
}

fn extract_constitutional_laws(constitution_md: Option<&str>) -> Vec<String> {
    let Some(const_md) = constitution_md else { return Vec::new() };
    let mut laws: Vec<String> = const_md
        .lines()
        .map(str::trim)
        .filter(|t| (t.starts_with("## ") || t.starts_with("### ")) && !t.to_ascii_lowercase().contains("table of contents"))
        .take(7)
        .map(|t| t.trim_start_matches('#').trim().chars().take(110).collect())
        .collect();
    if laws.is_empty() {
        laws = const_md
            .lines()
            .map(str::trim)
            .filter(|t| t.split_once(". ").is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())))
            .take(7)
            .map(|t| t.chars().take(110).collect())
            .collect();
    }
    laws
}

fn extract_governance_and_roadmap(
    keywords: &[String],
    sources: &SovereignDocsSources<'_>,
) -> (Vec<String>, Vec<String>, Vec<String>, Vec<String>) {
    let kb_symptoms: Vec<String> = sources
        .kb_readme_md
        .map(|md| {
            md.lines()
                .map(str::trim)
                .filter(|t| t.starts_with('|') && !t.contains(":---") && !t.contains("What you see"))
                .filter(|t| {
                    let low = t.to_ascii_lowercase();
                    low.contains("spi-206") || low.contains("spi-208") || keywords.iter().any(|k| low.contains(k))
                })
                .take(5)
                .map(|t| t.chars().take(160).collect())
                .collect()
        })
        .unwrap_or_default();
    let constitutional_laws = extract_constitutional_laws(sources.constitution_md);
    let postmortems: Vec<String> = sources
        .postmortems_readme_md
        .map(|md| {
            md.lines()
                .map(str::trim)
                .filter(|t| t.contains("PM-0") && (t.starts_with('|') || t.starts_with('-')))
                .take(5)
                .map(|t| t.chars().take(150).collect())
                .collect()
        })
        .unwrap_or_default();
    let active_roadmap_items: Vec<String> = sources
        .roadmap_md
        .map(|md| {
            md.lines()
                .map(str::trim)
                .filter(|t| t.starts_with("- [ ]") || t.starts_with("* [ ]"))
                .take(6)
                .map(|t| t.chars().take(140).collect())
                .collect()
        })
        .unwrap_or_default();
    (kb_symptoms, constitutional_laws, postmortems, active_roadmap_items)
}

fn build_grounded_verification_commands(
    owned_files: &[String],
    keywords: &[String],
    sources: &SovereignDocsSources<'_>,
) -> Vec<String> {
    let mut cmds = Vec::new();
    let swift_relevant = owned_files.iter().any(|f| f.ends_with(".swift") || f.starts_with("native/"))
        || keywords.iter().any(|k| matches!(k.as_str(), "swift" | "macos" | "appkit" | "native"));
    if !sources.ecosystem_detected {
        cmds.push("cargo test --lib --quiet".to_string());
        cmds.push("cargo clippy --lib --bins -- -D warnings".to_string());
        cmds.push("meow-joy check . --rot --theme zenith --format compact".to_string());
        cmds.push("meow-joy docs-check .".to_string());
        if swift_relevant {
            cmds.push("cd native && swift test".to_string());
        }
        return cmds;
    }
    if sources.has_cargo {
        cmds.push("cargo test --lib --quiet".to_string());
        cmds.push("cargo clippy --lib --bins -- -D warnings".to_string());
    }
    if sources.has_package_json {
        cmds.push(if sources.has_npm_verify { "npm run verify" } else { "npm test" }.to_string());
    }
    let any_manifest = sources.has_cargo || sources.has_package_json || sources.has_swift_package || sources.has_pyproject;
    if (sources.has_swift_package && (swift_relevant || (!sources.has_cargo && !sources.has_package_json)))
        || (!any_manifest && swift_relevant)
    {
        cmds.push(if sources.has_swift_at_root { "swift test" } else { "cd native && swift test" }.to_string());
    }
    if sources.has_pyproject {
        cmds.push("pytest".to_string());
    }
    if sources.docs_config_json.is_some() {
        cmds.push("meow-joy check . --rot --theme zenith --format compact".to_string());
        cmds.push("meow-joy docs-check .".to_string());
    }
    cmds
}

struct GroundedRenderSpec<'a> {
    role: &'a str,
    allowed_zones: &'a [String],
    required_docs_count: usize,
    wiki_chapters: &'a [String],
    adrs: &'a [String],
    playbooks: &'a [String],
    matched_docs: &'a [String],
    constitutional_laws: &'a [String],
    kb_symptoms: &'a [String],
    postmortems: &'a [String],
    active_roadmap_items: &'a [String],
    verification_commands: &'a [String],
    arbiter_doctrine_present: bool,
}

fn render_grounded_docs_markdown(spec: &GroundedRenderSpec<'_>) -> String {
    let zones_str = if spec.allowed_zones.is_empty() {
        "UNSCOPED (planning only)".to_string()
    } else {
        spec.allowed_zones.join(", ")
    };
    let mut rendered = format!(
        "# Sovereign Onboarding Dossier (`HEAV3NS-MICRO`)\n\
         > Role: **{}** · Allowed Zones: **{zones_str}** · Required Docs Indexed: `{}`\n\n",
        spec.role, spec.required_docs_count
    );
    rendered.push_str("## 1. Wiki Mental Models & Encyclopedia (`docs/wiki/`)\n");
    for w in spec.wiki_chapters { rendered.push_str(&format!("- `{w}`\n")); }
    if !spec.adrs.is_empty() {
        rendered.push_str("\n## 2. Governing ADRs (`docs/adr/`)\n");
        for a in spec.adrs { rendered.push_str(&format!("- `{a}`\n")); }
    }
    rendered.push_str("\n## 3. Operational Playbooks & Core Docs\n");
    for p in spec.playbooks { rendered.push_str(&format!("- `{p}`\n")); }
    for d in spec.matched_docs.iter().take(8) { rendered.push_str(&format!("- `{d}`\n")); }
    if !spec.constitutional_laws.is_empty() {
        rendered.push_str("\n## 4. Constitutional Invariants (`docs/CONSTITUTION.md`)\n");
        for law in spec.constitutional_laws { rendered.push_str(&format!("- {law}\n")); }
    }
    if !spec.kb_symptoms.is_empty() {
        rendered.push_str("\n## 5. KB Symptom Triage (`docs/kb/README.md`)\n");
        for row in spec.kb_symptoms { rendered.push_str(&format!("- {row}\n")); }
    }
    if !spec.postmortems.is_empty() {
        rendered.push_str("\n## 6. Institutional Postmortem Guardrails (`docs/postmortems/`)\n");
        for pm in spec.postmortems { rendered.push_str(&format!("- {pm}\n")); }
    }
    if !spec.active_roadmap_items.is_empty() {
        rendered.push_str("\n## 7. Active Roadmap Alignment (`ROADMAP.md`)\n");
        for item in spec.active_roadmap_items { rendered.push_str(&format!("{item}\n")); }
    }
    rendered.push_str("\n## 8. Mandatory Verification Gates\n");
    for cmd in spec.verification_commands { rendered.push_str(&format!("- `{cmd}`\n")); }
    if spec.arbiter_doctrine_present {
        rendered.push_str(
            "\n## 9. Sovereign Arbiter Doctrine (`arbiter.md` — TRUST & INTEGRITY)\n\
             - Triangulation: `MAJO (CEO)` ↔ `Project Manager (PM)` ↔ `Arbiter` (Opening Scaffolding + Closing Pressure-Cooker / Dogfood-QA / MEOW-JOY Remediation).\n\
             - Epistemic Law: Classify every claim (`Observed`/`Verified`/`Demonstrated` vs `Inferred`/`Hypothesis`/`Assumption`/`Unknown`/`Contradicted`); never self-certify or promote speculation to proof.\n",
        );
    }
    rendered
}

/// Deterministically synthesizes a Diátaxis onboarding dossier from raw `/docs` sources (`G45`).
pub fn synthesize_sovereign_docs_brief(
    role: &str,
    skills: &[String],
    owned_files: &[String],
    sources: &SovereignDocsSources<'_>,
) -> GroundedDocsBrief {
    let required_docs = parse_required_docs(sources.docs_config_json);
    let allowed_zones = infer_zones_from_paths(owned_files);
    let keywords = collect_keywords(role, skills, owned_files, &allowed_zones);
    let (wiki_chapters, adrs, playbooks, mut matched_docs) =
        collect_grounded_doc_buckets(owned_files, &keywords, &required_docs, sources);
    let (kb_symptoms, constitutional_laws, postmortems, active_roadmap_items) =
        extract_governance_and_roadmap(&keywords, sources);
    let verification_commands = build_grounded_verification_commands(owned_files, &keywords, sources);
    let arbiter_doctrine_present = sources.arbiter_md.is_some_and(|s| !s.trim().is_empty());
    let rendered = heav3ns_shield::strip_trojan_unicode(&render_grounded_docs_markdown(
        &GroundedRenderSpec {
            role,
            allowed_zones: &allowed_zones,
            required_docs_count: required_docs.len(),
            wiki_chapters: &wiki_chapters,
            adrs: &adrs,
            playbooks: &playbooks,
            matched_docs: &matched_docs,
            constitutional_laws: &constitutional_laws,
            kb_symptoms: &kb_symptoms,
            postmortems: &postmortems,
            active_roadmap_items: &active_roadmap_items,
            verification_commands: &verification_commands,
            arbiter_doctrine_present,
        },
    ));
    if arbiter_doctrine_present && !matched_docs.iter().any(|d| d == "arbiter.md") {
        matched_docs.push("arbiter.md".to_string());
    }
    let digest = format!("{:08x}", fnv1a_32(rendered.as_bytes()));
    GroundedDocsBrief {
        digest,
        required_docs_count: required_docs.len(),
        allowed_zones,
        wiki_chapters,
        adrs,
        playbooks,
        kb_symptoms,
        constitutional_laws,
        postmortems,
        matched_docs,
        active_roadmap_items,
        verification_commands,
        arbiter_doctrine_present,
        rendered_markdown: rendered,
    }
}

fn collect_keywords(
    role: &str,
    skills: &[String],
    owned_files: &[String],
    allowed_zones: &[String],
) -> Vec<String> {
    let mut keywords: Vec<String> = Vec::new();
    let push_words = |src: &str, out: &mut Vec<String>| {
        for w in src.split(|c: char| !c.is_ascii_alphanumeric()) {
            let low = w.to_ascii_lowercase();
            if low.len() >= 3 && !matches!(low.as_str(), "src" | "the" | "and" | "for" | "with") {
                out.push(low);
            }
        }
    };
    push_words(role, &mut keywords);
    for s in skills {
        push_words(s, &mut keywords);
    }
    for f in owned_files {
        push_words(f, &mut keywords);
    }
    for z in allowed_zones {
        keywords.push(z.to_ascii_lowercase());
    }
    keywords.sort();
    keywords.dedup();
    keywords
}

fn classify_doc_bucket(
    doc: &str,
    wiki_chapters: &mut Vec<String>,
    adrs: &mut Vec<String>,
    playbooks: &mut Vec<String>,
    matched_docs: &mut Vec<String>,
) {
    if doc.starts_with("docs/wiki/") && doc != "docs/wiki/README.md" {
        if !wiki_chapters.iter().any(|x| x == doc) && wiki_chapters.len() < 6 {
            wiki_chapters.push(doc.to_string());
        }
    } else if doc.starts_with("docs/adr/") && !doc.ends_with("README.md") && !doc.contains("0000-") {
        if !adrs.iter().any(|x| x == doc) && adrs.len() < 8 {
            adrs.push(doc.to_string());
        }
    } else if doc.starts_with("docs/playbooks/") && !doc.ends_with("README.md") {
        if !playbooks.iter().any(|x| x == doc) && playbooks.len() < 6 {
            playbooks.push(doc.to_string());
        }
    } else if !matched_docs.iter().any(|x| x == doc) && matched_docs.len() < 16 {
        matched_docs.push(doc.to_string());
    }
}

fn extract_doc_paths_from_line(line: &str, default_dir: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    for raw in line.split(|c: char| {
        c.is_whitespace() || matches!(c, '`' | '(' | ')' | '[' | ']' | '|' | ',' | ';' | '"' | '\'')
    }) {
        let clean = raw.trim_start_matches("./");
        if !clean.ends_with(".md") || clean.contains("..") {
            continue;
        }
        let normalized = if clean.starts_with("docs/")
            || matches!(clean, "README.md" | "AGENTS.md" | "SOUL.md" | "ROADMAP.md" | "CHANGELOG.md")
        {
            clean.to_string()
        } else if let Some(prefix) = default_dir {
            format!("{prefix}{clean}")
        } else {
            continue;
        };
        if !out.iter().any(|x| x == &normalized) {
            out.push(normalized);
        }
    }
    out
}

/// Detects whether an execution error indicates a hard external/auth/approval gate that the
/// autonomous team cannot resolve alone and MUST escalate to the human user (`G23`),
/// parsed via `pragmatism_lexicon::parse_escalation_signal` with negation awareness.
pub fn classify_auto_escalation_error(err: &str) -> Option<&'static str> {
    crate::plumbing::pragmatism_lexicon::parse_escalation_signal(err).map(|(_, slug)| slug)
}

/// Checks whether a workspace-relative path falls within a PM-assigned `owned_files` scope list (`G47`).
/// Supports exact relative file matches and directory prefix scopes ending with `/`.
pub fn is_path_within_scope(rel_path: &str, allowed_scope: &[String]) -> bool {
    let norm = rel_path.trim().trim_start_matches("./").replace('\\', "/");
    if norm.is_empty() || norm.contains("..") {
        return false;
    }
    allowed_scope.iter().any(|entry| {
        let e = entry.trim().trim_start_matches("./").replace('\\', "/");
        if e.is_empty() {
            return false;
        }
        if e.ends_with('/') {
            norm.starts_with(&e)
        } else {
            norm == e
        }
    })
}

/// Inspects a shell command executed by a strictly scope-confined specialist bot (`G61`).
/// Allows read-only / build / test / lint commands (`cargo test`, `swift test`, `meow-joy`, etc.),
/// while failing closed if shell redirection (`>` / `>>`) or mutating file commands
/// (`rm`, `mv`, `cp`, `tee`, `touch`, `sed -i`, `perl -i`) target paths outside `allowed_scope`.
pub fn inspect_shell_write_scope(command: &str, allowed_scope: &[String]) -> Result<(), String> {
    if allowed_scope.is_empty() {
        return Ok(());
    }
    for segment in split_shell_segments(command) {
        let tokens: Vec<&str> = segment.split_whitespace().collect();
        if tokens.is_empty() {
            continue;
        }
        // 1. Check output redirections (`>`, `>>`, `1>`, `1>>`), ignoring `>&2`, `2>&1`, `/dev/null`.
        for (i, tok) in tokens.iter().enumerate() {
            if matches!(*tok, ">" | ">>" | "1>" | "1>>") {
                let target = tokens
                    .get(i + 1)
                    .map(|t| t.trim_matches(|c| c == '\'' || c == '"'))
                    .unwrap_or("");
                if !is_benign_redirect_target(target) && !is_path_within_scope(target, allowed_scope)
                {
                    return Err(format!("shell-redirect:{target}"));
                }
            } else if let Some(rest) = tok
                .strip_prefix(">>")
                .or_else(|| tok.strip_prefix('>'))
                .filter(|r| !r.is_empty() && !r.starts_with('&'))
            {
                let target = rest.trim_matches(|c| c == '\'' || c == '"');
                if !is_benign_redirect_target(target) && !is_path_within_scope(target, allowed_scope)
                {
                    return Err(format!("shell-redirect:{target}"));
                }
            }
        }
        // 2. Check mutating file commands (`rm`, `mv`, `cp`, `tee`, `touch`, `sed -i`, `perl -i`).
        let bin = tokens[0].rsplit('/').next().unwrap_or(tokens[0]);
        let args: Vec<&str> = tokens[1..]
            .iter()
            .copied()
            .filter(|t| !matches!(*t, ">" | ">>" | "1>" | "1>>" | "2>&1" | ">&2"))
            .collect();
        match bin {
            "rm" | "touch" => {
                for a in args.iter().filter(|a| !a.starts_with('-')) {
                    let clean = a.trim_matches(|c| c == '\'' || c == '"');
                    if !is_path_within_scope(clean, allowed_scope) {
                        return Err(clean.to_string());
                    }
                }
            }
            "tee" => {
                for a in args.iter().filter(|a| !a.starts_with('-')) {
                    let clean = a.trim_matches(|c| c == '\'' || c == '"');
                    if !is_benign_redirect_target(clean)
                        && !is_path_within_scope(clean, allowed_scope)
                    {
                        return Err(clean.to_string());
                    }
                }
            }
            "mv" => {
                // Both source(s) and destination are mutated by `mv`.
                for a in args.iter().filter(|a| !a.starts_with('-')) {
                    let clean = a.trim_matches(|c| c == '\'' || c == '"');
                    if !is_path_within_scope(clean, allowed_scope) {
                        return Err(clean.to_string());
                    }
                }
            }
            "cp" => {
                // Last non-flag argument is destination.
                if let Some(dest) = args.iter().rev().find(|a| !a.starts_with('-')) {
                    let clean = dest.trim_matches(|c| c == '\'' || c == '"');
                    if !is_path_within_scope(clean, allowed_scope) {
                        return Err(clean.to_string());
                    }
                }
            }
            "sed" | "perl" => {
                let in_place = args.iter().any(|a| *a == "-i" || a.starts_with("-i"));
                if in_place {
                    if let Some(last) = args.last() {
                        let clean = last.trim_matches(|c| c == '\'' || c == '"');
                        if !is_path_within_scope(clean, allowed_scope) {
                            return Err(clean.to_string());
                        }
                    } else {
                        return Err(format!("{bin}-in-place"));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn is_benign_redirect_target(target: &str) -> bool {
    target.is_empty()
        || target == "/dev/null"
        || target.starts_with("/tmp/")
        || target.starts_with("&")
}

fn split_shell_segments(command: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = command.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' && !in_double {
            in_single = !in_single;
            i += 1;
            continue;
        }
        if b == b'"' && !in_single {
            in_double = !in_double;
            i += 1;
            continue;
        }
        if !in_single && !in_double {
            let is_sep = b == b';'
                || b == b'\n'
                || b == b'|'
                || (b == b'&' && bytes.get(i + 1) == Some(&b'&'));
            if is_sep {
                let seg = command[start..i].trim();
                if !seg.is_empty() {
                    out.push(seg);
                }
                i += if (b == b'&' && bytes.get(i + 1) == Some(&b'&'))
                    || (b == b'|' && bytes.get(i + 1) == Some(&b'|'))
                {
                    2
                } else {
                    1
                };
                start = i;
                continue;
            }
        }
        i += 1;
    }
    let tail = command[start..].trim();
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}
