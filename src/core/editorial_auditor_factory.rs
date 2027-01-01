// [LAYER: CORE]
//! Factory-Pattern `EditorialAuditorFactory` producing strictly domain-isolated `IEditorialAuditor`
//! instances (`PrintBookAuditor`, `AcademicWorkbookAuditor`, `SequentialMangaAuditor`,
//! `WebEditorialAuditor`). Eliminates cross-domain context poisoning by ensuring each editorial
//! application only scans, scores, and emits artifacts relevant to its own domain.

use crate::domain::interfaces::editorial::{EditorialAuditContext, EditorialDomain, IEditorialAuditor};
use crate::plumbing::book_compiler::{audit_workbook_registry_for_genre, synthesize_workbook_director_sweep, BookGenreFactory};
use crate::plumbing::manga_compiler::{audit_manga_project_for_style, synthesize_manga_director_sweep, MangaStyleFactory};
use crate::plumbing::editorial_audit_leaf::{audit_docx_bytes, audit_epub_bytes, audit_image_bytes, audit_pdf_bytes, compute_kdp_spine_and_wrap, resolve_trim_preset, synthesize_director_sweep, verify_wrap_matches_interior};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Resolves the effective trim `(width_in, height_in)` from explicit override, trim preset, or domain default.
fn effective_trim(ctx: &EditorialAuditContext, default_trim: Option<(f64, f64)>) -> Option<(f64, f64)> {
    if let Some(ov) = ctx.trim_override_in {
        return Some(ov);
    }
    if let Some(ref preset) = ctx.trim_preset {
        if let Some(resolved) = resolve_trim_preset(preset) {
            return Some(resolved);
        }
    }
    default_trim
}

fn find_first_existing(cwd: &Path, candidates: &[&str]) -> Option<PathBuf> {
    for rel in candidates {
        let p = cwd.join(rel);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn dir_has_extension(dir: &Path, exts: &[&str]) -> bool {
    let Ok(rd) = fs::read_dir(dir) else { return false };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Some(e) = p.extension().and_then(|s| s.to_str()) {
                if exts.iter().any(|want| e.eq_ignore_ascii_case(want)) {
                    return true;
                }
            }
        }
    }
    false
}

/// Factory that classifies the workspace's editorial application domain (with provenance signals)
/// and instantiates the corresponding context-isolated `IEditorialAuditor`.
pub struct EditorialAuditorFactory;

impl EditorialAuditorFactory {
    /// Inspects workspace markers deterministically to classify the editorial domain without
    /// running heavy scans or polluting context.
    pub fn detect_domain(cwd: &Path) -> (EditorialDomain, Vec<String>) {
        let mut signals = Vec::new();
        if find_first_existing(cwd, &["manuscript/manga_project.json", "manga_project.json"]).is_some() {
            signals.push("found manga_project.json (MANGAFORGE sequential schema)".to_string());
            return (EditorialDomain::SequentialManga, signals);
        }
        if find_first_existing(cwd, &["manuscript/workbook_registry.json", "workbook_registry.json"]).is_some() {
            signals.push("found workbook_registry.json (abookcompiler normalized schema)".to_string());
            return (EditorialDomain::AcademicWorkbook, signals);
        }
        let dist = cwd.join("dist");
        if dir_has_extension(&dist, &["docx"]) {
            signals.push("found compiled .docx deliverable in dist/".to_string());
            return (EditorialDomain::AcademicWorkbook, signals);
        }
        if dir_has_extension(&dist, &["pdf", "epub"]) || cwd.join("assets/chapters").is_dir() {
            signals.push("found print/digital book deliverables in dist/ or assets/chapters/".to_string());
            return (EditorialDomain::PrintBook, signals);
        }
        if cwd.join("index.html").is_file()
            || cwd.join("DESIGN.md").is_file()
            || dir_has_extension(&cwd.join("src"), &["css", "tsx", "jsx", "html", "vue", "svelte"])
        {
            signals.push("found web/UI editorial assets (index.html / DESIGN.md / src/*.css|tsx)".to_string());
            return (EditorialDomain::WebEditorial, signals);
        }
        signals.push("no domain-specific manifest detected; defaulting to print_book profile".to_string());
        (EditorialDomain::PrintBook, signals)
    }

    /// Instantiates the concrete domain auditor for `requested_domain` (or auto-detects when `Auto`).
    pub fn create(requested: EditorialDomain, cwd: &Path) -> (Box<dyn IEditorialAuditor>, Vec<String>) {
        let (resolved, signals) = match requested {
            EditorialDomain::Auto => Self::detect_domain(cwd),
            explicit => (explicit, vec![format!("explicit domain='{}' selected", explicit.as_slug())]),
        };
        let auditor: Box<dyn IEditorialAuditor> = match resolved {
            EditorialDomain::PrintBook | EditorialDomain::Auto => Box::new(PrintBookAuditor),
            EditorialDomain::AcademicWorkbook => Box::new(AcademicWorkbookAuditor),
            EditorialDomain::SequentialManga => Box::new(SequentialMangaAuditor),
            EditorialDomain::WebEditorial => Box::new(WebEditorialAuditor),
        };
        (auditor, signals)
    }

    /// Returns metadata describing all registered factory domain auditors for tool discovery.
    pub fn list_domains() -> Value {
        json!({
            "domains": [
                {
                    "domain": "print_book",
                    "profile": "print_book_kdp_v2",
                    "defaultTrimInches": [6.0, 9.0],
                    "focus": "KDP/offset print interiors, paperback wrap spine math, EPUB 3.0, cover/chapter 300-DPI & Shannon entropy"
                },
                {
                    "domain": "academic_workbook",
                    "profile": "academic_workbook_v2",
                    "defaultTrimInches": [8.5, 11.0],
                    "focus": "WorkbookRegistry 4-level referential integrity, epistemic_status, orphan/duplicate/parent checks, prose pacing, OOXML .docx & print exports"
                },
                {
                    "domain": "sequential_manga",
                    "profile": "sequential_manga_b5_v2",
                    "defaultTrimInches": [7.17, 10.12],
                    "focus": "MangaProject assertions, VisualTone/CharacterVisualProfile lock, 2D grid overlap & bounds, RTL/LTR flow parity, B5/3mm bleed, text-free art + vector lettering separation"
                },
                {
                    "domain": "web_editorial",
                    "profile": "web_editorial_heav3ns_v2",
                    "defaultTrimInches": null,
                    "focus": "60-rule heav3ns_pass WCAG 2.1, anti-slop, DESIGN.md token health, and editorial web typography (zero false PDF blockers)"
                }
            ],
            "bookGenreCount": BookGenreFactory::list_genres_compact().len(),
            "mangaStyleCount": MangaStyleFactory::list_styles_compact().len(),
            "bookGenres": BookGenreFactory::list_genres_compact(),
            "mangaStyles": MangaStyleFactory::list_styles_compact(),
            "hint": "Use editorial_audit(action='search_profiles', query='<keyword>') for full typography/visual guides without flooding context.",
        })
    }
}

/// 1. Print Book / Cookbook / KDP / EPUB 3.0 Domain Auditor.
pub struct PrintBookAuditor;

impl IEditorialAuditor for PrintBookAuditor {
    fn domain(&self) -> EditorialDomain {
        EditorialDomain::PrintBook
    }

    fn profile_id(&self) -> &'static str {
        "print_book_kdp_v2"
    }

    fn default_trim_inches(&self) -> Option<(f64, f64)> {
        Some((6.0, 9.0))
    }

    fn audit_project(&self, ctx: &EditorialAuditContext) -> Result<Value, String> {
        self.run_scoped(ctx, "audit_project")
    }

    fn director_sweep(&self, ctx: &EditorialAuditContext) -> Result<Value, String> {
        self.run_scoped(ctx, "director_sweep")
    }
}

impl PrintBookAuditor {
    fn run_scoped(&self, ctx: &EditorialAuditContext, action: &str) -> Result<Value, String> {
        let (trim_w, trim_h) = effective_trim(ctx, self.default_trim_inches()).unwrap_or((6.0, 9.0));
        let dist = ctx.cwd.join("dist");
        let mut pdfs = Vec::new();
        let mut epubs = Vec::new();
        let mut images = Vec::new();
        let mut findings = Vec::new();
        let mut interior_pages: Option<usize> = None;

        if let Ok(entries) = fs::read_dir(&dist) {
            let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for p in paths.into_iter().take(ctx.max_items) {
                if !p.is_file() { continue; }
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                let Ok(bytes) = fs::read(&p) else { continue };
                match ext.as_str() {
                    "pdf" => {
                        let is_cover = name.to_ascii_lowercase().contains("cover") || name.to_ascii_lowercase().contains("wrap");
                        let rep = audit_pdf_bytes(&bytes, (ctx.check_trim && !is_cover).then_some((trim_w, trim_h)));
                        if !is_cover {
                            interior_pages = rep.get("pages").and_then(Value::as_u64).map(|n| n as usize);
                            if rep.get("hasOutlines").and_then(Value::as_bool) != Some(true) {
                                findings.push(format!("{name}: missing PDF outline bookmarks"));
                            }
                        }
                        if rep.get("passed").and_then(Value::as_bool) != Some(true) {
                            findings.push(format!("{name}: failed PDF audit"));
                        }
                        pdfs.push(json!({ "file": format!("dist/{name}"), "isCoverWrap": is_cover, "audit": rep }));
                    }
                    "epub" => {
                        let rep = audit_epub_bytes(&bytes);
                        if rep.get("passed").and_then(Value::as_bool) != Some(true) {
                            findings.push(format!("{name}: failed EPUB 3.0 audit"));
                        }
                        epubs.push(json!({ "file": format!("dist/{name}"), "audit": rep }));
                    }
                    "png" | "jpg" | "jpeg" | "webp" => {
                        let rep = audit_image_bytes(&bytes);
                        if rep.get("passed").and_then(Value::as_bool) != Some(true) {
                            findings.push(format!("{name}: failed image audit"));
                        }
                        images.push(json!({ "file": format!("dist/{name}"), "audit": rep }));
                    }
                    _ => {}
                }
            }
        } else {
            findings.push("dist/ directory not found in workspace".to_string());
        }

        let spine_spec = interior_pages.map(|p| compute_kdp_spine_and_wrap(p, &ctx.paper_type, trim_w, trim_h));
        if let Some(ref spec) = spine_spec {
            for pdf_entry in &pdfs {
                if pdf_entry["isCoverWrap"].as_bool() == Some(true) {
                    if let Err(msg) = verify_wrap_matches_interior(&pdf_entry["audit"], spec) {
                        findings.push(format!("{}: {msg}", pdf_entry["file"].as_str().unwrap_or("wrap.pdf")));
                    }
                }
            }
        }

        let mut chapter_art_count = 0usize;
        let mut chapter_art_flat_count = 0usize;
        let mut chapter_art_audits = Vec::new();
        if let Ok(rd) = fs::read_dir(ctx.cwd.join("assets/chapters")) {
            let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            paths.sort();
            for p in paths.into_iter().take(ctx.max_items) {
                if !p.is_file() { continue; }
                let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") { continue; }
                chapter_art_count += 1;
                if let Ok(bytes) = fs::read(&p) {
                    let rep = audit_image_bytes(&bytes);
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("chapter.img");
                    let failed = rep["passed"].as_bool() != Some(true);
                    let flat = rep["likelyFlatPlaceholder"].as_bool() == Some(true);
                    if failed {
                        findings.push(format!("assets/chapters/{name}: corrupt or unreadable chapter image"));
                    }
                    if flat {
                        chapter_art_flat_count += 1;
                    }
                    if ctx.include_raw_items || failed || flat || chapter_art_audits.len() < 8 {
                        chapter_art_audits.push(json!({ "file": format!("assets/chapters/{name}"), "audit": rep }));
                    }
                }
            }
        }

        // Only run heav3ns_pass if web/CSS files are present to avoid cross-domain noise on pure print repos
        let has_web_assets = ctx.cwd.join("index.html").is_file()
            || ctx.cwd.join("DESIGN.md").is_file()
            || dir_has_extension(&ctx.cwd.join("src"), &["css", "html", "tsx", "jsx"]);
        let design_audit = if has_web_assets {
            crate::core::heav3ns_pass_tool::run_workspace_design_audit(&ctx.cwd, None, false).ok()
        } else {
            None
        };
        let design_health = design_audit.as_ref().map(|d| &d["health"]);
        let director_sweep = synthesize_director_sweep(
            &pdfs,
            &epubs,
            &images,
            chapter_art_count,
            chapter_art_flat_count,
            &findings,
            design_health,
        );

        Ok(json!({
            "action": action,
            "domain": self.domain().as_slug(),
            "profile": self.profile_id(),
            "passed": findings.is_empty(),
            "interiorPages": interior_pages,
            "expectedWrapSpec": spine_spec,
            "directorSweep": director_sweep,
            "designAudit": design_audit,
            "pdfs": pdfs,
            "epubs": epubs,
            "images": images,
            "chapterArt": chapter_art_audits,
            "findings": findings,
        }))
    }
}

/// 2. Academic Workbook (`abookcompiler` WorkbookRegistry + OOXML `.docx` + Print) Domain Auditor.
pub struct AcademicWorkbookAuditor;

impl IEditorialAuditor for AcademicWorkbookAuditor {
    fn domain(&self) -> EditorialDomain {
        EditorialDomain::AcademicWorkbook
    }

    fn profile_id(&self) -> &'static str {
        "academic_workbook_v2"
    }

    fn default_trim_inches(&self) -> Option<(f64, f64)> {
        Some((8.5, 11.0))
    }

    fn audit_project(&self, ctx: &EditorialAuditContext) -> Result<Value, String> {
        self.run_scoped(ctx, "audit_project")
    }

    fn director_sweep(&self, ctx: &EditorialAuditContext) -> Result<Value, String> {
        self.run_scoped(ctx, "director_sweep")
    }
}

impl AcademicWorkbookAuditor {
    fn run_scoped(&self, ctx: &EditorialAuditContext, action: &str) -> Result<Value, String> {
        let mut findings = Vec::new();
        let wb_path = ctx
            .path
            .as_deref()
            .map(|p| ctx.cwd.join(p))
            .filter(|p| p.is_file())
            .or_else(|| find_first_existing(&ctx.cwd, &["manuscript/workbook_registry.json", "workbook_registry.json"]));

        let mut wb_audit: Option<Value> = None;
        if let Some(ref p) = wb_path {
            match fs::read_to_string(p).and_then(|s| serde_json::from_str::<Value>(&s).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))) {
                Ok(val) => {
                    let rep = audit_workbook_registry_for_genre(&val, ctx.genre.as_deref());
                    if let Some(arr) = rep["findings"].as_array() {
                        for f in arr.iter().filter_map(Value::as_str) {
                            findings.push(f.to_string());
                        }
                    }
                    wb_audit = Some(rep);
                }
                Err(e) => findings.push(format!("Failed to parse WorkbookRegistry JSON: {e}")),
            }
        } else {
            findings.push("Missing manuscript/workbook_registry.json in AcademicWorkbook workspace".to_string());
        }

        let (trim_w, trim_h) = effective_trim(ctx, self.default_trim_inches()).unwrap_or((8.5, 11.0));
        let mut docx_audits = Vec::new();
        let mut pdf_audits = Vec::new();
        if let Ok(entries) = fs::read_dir(ctx.cwd.join("dist")) {
            let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for p in paths.into_iter().take(ctx.max_items) {
                if !p.is_file() { continue; }
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                let Ok(bytes) = fs::read(&p) else { continue };
                match ext.as_str() {
                    "docx" => {
                        let rep = audit_docx_bytes(&bytes);
                        if rep["passed"].as_bool() != Some(true) {
                            findings.push(format!("dist/{name}: failed OOXML .docx audit"));
                        }
                        docx_audits.push(json!({ "file": format!("dist/{name}"), "audit": rep }));
                    }
                    "pdf" => {
                        let rep = audit_pdf_bytes(&bytes, ctx.check_trim.then_some((trim_w, trim_h)));
                        if rep["passed"].as_bool() != Some(true) {
                            findings.push(format!("dist/{name}: failed workbook PDF audit"));
                        }
                        pdf_audits.push(json!({ "file": format!("dist/{name}"), "audit": rep }));
                    }
                    _ => {}
                }
            }
        }

        let director_sweep = synthesize_workbook_director_sweep(wb_audit.as_ref(), &docx_audits, &pdf_audits, &findings);
        Ok(json!({
            "action": action,
            "domain": self.domain().as_slug(),
            "profile": self.profile_id(),
            "passed": findings.is_empty(),
            "directorSweep": director_sweep,
            "workbookAudit": wb_audit,
            "docxExports": docx_audits,
            "pdfs": pdf_audits,
            "findings": findings,
        }))
    }
}

/// 3. Sequential Manga / Graphic Narrative (`manga-compiler` / MANGAFORGE) Domain Auditor.
pub struct SequentialMangaAuditor;

impl IEditorialAuditor for SequentialMangaAuditor {
    fn domain(&self) -> EditorialDomain {
        EditorialDomain::SequentialManga
    }

    fn profile_id(&self) -> &'static str {
        "sequential_manga_b5_v2"
    }

    fn default_trim_inches(&self) -> Option<(f64, f64)> {
        Some((7.17, 10.12)) // B5_manga (182mm x 257mm)
    }

    fn audit_project(&self, ctx: &EditorialAuditContext) -> Result<Value, String> {
        self.run_scoped(ctx, "audit_project")
    }

    fn director_sweep(&self, ctx: &EditorialAuditContext) -> Result<Value, String> {
        self.run_scoped(ctx, "director_sweep")
    }
}

impl SequentialMangaAuditor {
    fn run_scoped(&self, ctx: &EditorialAuditContext, action: &str) -> Result<Value, String> {
        let mut findings = Vec::new();
        let mg_path = ctx
            .path
            .as_deref()
            .map(|p| ctx.cwd.join(p))
            .filter(|p| p.is_file())
            .or_else(|| find_first_existing(&ctx.cwd, &["manuscript/manga_project.json", "manga_project.json"]));

        let mut manga_audit: Option<Value> = None;
        if let Some(ref p) = mg_path {
            match fs::read_to_string(p).and_then(|s| serde_json::from_str::<Value>(&s).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))) {
                Ok(val) => {
                    let rep = audit_manga_project_for_style(&val, ctx.style.as_deref());
                    if let Some(arr) = rep["findings"].as_array() {
                        for f in arr.iter().filter_map(Value::as_str) {
                            findings.push(f.to_string());
                        }
                    }
                    manga_audit = Some(rep);
                }
                Err(e) => findings.push(format!("Failed to parse MangaProject JSON: {e}")),
            }
        } else {
            findings.push("Missing manuscript/manga_project.json in SequentialManga workspace".to_string());
        }

        let mut rendered_count = 0usize;
        let mut rendered_flat = 0usize;
        let mut rendered_samples = Vec::new();
        for dir_rel in ["assets/pages", "dist"] {
            if let Ok(rd) = fs::read_dir(ctx.cwd.join(dir_rel)) {
                let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                paths.sort();
                for p in paths.into_iter().take(ctx.max_items) {
                    if !p.is_file() { continue; }
                    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") { continue; }
                    rendered_count += 1;
                    if let Ok(bytes) = fs::read(&p) {
                        let rep = audit_image_bytes(&bytes);
                        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("page.img");
                        let failed = rep["passed"].as_bool() != Some(true);
                        let flat = rep["likelyFlatPlaceholder"].as_bool() == Some(true);
                        if failed {
                            findings.push(format!("{dir_rel}/{name}: corrupt rendered manga page image"));
                        }
                        if flat { rendered_flat += 1; }
                        if ctx.include_raw_items || failed || flat || rendered_samples.len() < 8 {
                            rendered_samples.push(json!({ "file": format!("{dir_rel}/{name}"), "audit": rep }));
                        }
                    }
                }
            }
        }

        let director_sweep = synthesize_manga_director_sweep(manga_audit.as_ref(), rendered_count, rendered_flat, &findings);
        Ok(json!({
            "action": action,
            "domain": self.domain().as_slug(),
            "profile": self.profile_id(),
            "passed": findings.is_empty(),
            "defaultTrimPreset": "B5_manga (7.17\"x10.12\", 3mm bleed)",
            "directorSweep": director_sweep,
            "mangaAudit": manga_audit,
            "renderedPages": rendered_samples,
            "findings": findings,
        }))
    }
}

/// 4. Web / UI Editorial (`heav3ns_pass` 60-Rule Design Craft) Domain Auditor — zero PDF blockers.
pub struct WebEditorialAuditor;

impl IEditorialAuditor for WebEditorialAuditor {
    fn domain(&self) -> EditorialDomain {
        EditorialDomain::WebEditorial
    }

    fn profile_id(&self) -> &'static str {
        "web_editorial_heav3ns_v2"
    }

    fn default_trim_inches(&self) -> Option<(f64, f64)> {
        None
    }

    fn audit_project(&self, ctx: &EditorialAuditContext) -> Result<Value, String> {
        self.run_scoped(ctx, "audit_project")
    }

    fn director_sweep(&self, ctx: &EditorialAuditContext) -> Result<Value, String> {
        self.run_scoped(ctx, "director_sweep")
    }
}

impl WebEditorialAuditor {
    fn run_scoped(&self, ctx: &EditorialAuditContext, action: &str) -> Result<Value, String> {
        let design_audit = crate::core::heav3ns_pass_tool::run_workspace_design_audit(&ctx.cwd, None, false)?;
        let health = &design_audit["health"];
        let score = health["score"].as_i64().unwrap_or(100) as i32;
        let errors = health["errorCount"].as_u64().unwrap_or(0);
        let passed = errors == 0;
        let mut findings = Vec::new();
        let mut notes = Vec::new();
        if errors > 0 {
            findings.push(format!("heav3ns_pass reported {errors} blocking WCAG/design error(s) (score {score}/100)"));
            notes.push(format!("[P0 BLOCKER · Web Editorial] Remediate {errors} heav3ns_pass error(s) and verify with heav3ns_pass(action='compare')"));
        } else if score < 90 {
            notes.push(format!("[P1 POLISH · Web Editorial] Design health is {score}/100; resolve topRemediationImpact items for A+ craft"));
        }
        let grade = if passed && score >= 92 {
            "A+ PUBLICATION_READY"
        } else if passed && score >= 82 {
            "A STRONG_DRAFT"
        } else if passed && score >= 70 {
            "B NEEDS_VISUAL_POLISH"
        } else {
            "C REWORK_REQUIRED"
        };

        Ok(json!({
            "action": action,
            "domain": self.domain().as_slug(),
            "profile": self.profile_id(),
            "passed": passed,
            "directorSweep": {
                "domain": "web_editorial",
                "directorGrade": grade,
                "overallAestheticScore": score.clamp(0, 100),
                "designHealth": health,
                "directorNotes": notes,
            },
            "designAudit": if ctx.include_raw_items { design_audit } else { Value::Null },
            "findings": findings,
        }))
    }
}
