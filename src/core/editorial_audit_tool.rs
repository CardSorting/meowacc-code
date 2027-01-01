// [LAYER: CORE]
//! Native read-only Factory-Pattern `editorial_audit` tool for bots (`editorial-director`, `arbiter`,
//! `looping-engineer`, `code-architect`, `project-manager`) and MCP clients. Routes workspace sweeps
//! through `EditorialAuditorFactory` to enforce strict domain isolation (`print_book`,
//! `academic_workbook`, `sequential_manga`, `web_editorial`) and prevent cross-domain context poisoning.

use crate::core::editorial_auditor_factory::EditorialAuditorFactory;
use crate::domain::interfaces::editorial::{EditorialAuditContext, EditorialDomain};
use crate::domain::interfaces::IProjectContextBridge;
use crate::domain::types::context_bridge_ledger_types::KnowledgeStatus;
use crate::plumbing::book_compiler::{audit_workbook_registry_for_genre, compile_book_blueprint, compile_book_html, ingest_markdown_to_workbook_registry, plan_book_swarm_waves, plan_manga_swarm_waves, BookGenreFactory};
use crate::plumbing::manga_compiler::{audit_manga_project_for_style, build_text_free_page_prompt, compile_manga_fxl_manifest, compile_manga_page_html, compute_vector_lettering_boxes, ingest_markdown_to_manga_project, render_vector_lettering_svg_overlay, MangaStyleFactory};
use crate::plumbing::editorial_audit_leaf::{audit_docx_bytes, audit_epub_bytes, audit_image_bytes, audit_pdf_bytes, compute_kdp_spine_and_wrap, resolve_trim_preset};
use crate::plumbing::secret_redactor::{CredentialDenyScope, DeterministicSecretRedactor};
use crate::plumbing::titan_firewall::sha256_hex;
use serde_json::{json, Value};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

const MAX_BOUNDED_AUDIT_ITEMS: usize = 64;

fn resolve_confined_file(cwd: &Path, raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("editorial_audit requires non-empty 'path'".to_string());
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute() || trimmed.starts_with('~') {
        return Err(format!("EDITORIAL_AUDIT_OUTSIDE_WORKSPACE: path must be workspace-relative: '{trimmed}'"));
    }
    for comp in rel.components() {
        if matches!(comp, Component::ParentDir | Component::RootDir | Component::Prefix(_)) {
            return Err(format!("EDITORIAL_AUDIT_TRAVERSAL_BLOCKED: '{trimmed}'"));
        }
    }
    if let Some(label) = DeterministicSecretRedactor::classify_sensitive_path(trimmed, CredentialDenyScope::ModelContext) {
        return Err(format!("EDITORIAL_AUDIT_SENSITIVE_BLOCKED: {label}"));
    }
    let canon_ws = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let full = canon_ws.join(rel);
    if !full.starts_with(&canon_ws) {
        return Err(format!("EDITORIAL_AUDIT_OUTSIDE_WORKSPACE: '{trimmed}'"));
    }
    Ok(full)
}

fn parse_trim_args(args: &Value) -> (Option<(f64, f64)>, Option<String>) {
    let preset = args
        .get("trim_preset")
        .or_else(|| args.get("trimPreset"))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let w = args.get("trim_width_in").and_then(Value::as_f64);
    let h = args.get("trim_height_in").and_then(Value::as_f64);
    let explicit = match (w, h) {
        (Some(tw), Some(th)) if tw > 0.0 && th > 0.0 => Some((tw, th)),
        _ => None,
    };
    (explicit, preset)
}

fn scoped_project_id(scope_key: Option<&str>) -> Option<&str> {
    scope_key
        .map(str::trim)
        .and_then(|k| k.strip_prefix("project:"))
        .filter(|id| !id.is_empty())
}

fn locked_project_editorial_domain(
    bridge: &Arc<dyn IProjectContextBridge>,
    project_id: &str,
) -> Option<EditorialDomain> {
    let snap = bridge.snapshot_for_project(project_id);
    let active = snap.knowledge_entries.iter().rev().find(|e| {
        e.fact_key == "editorial:domain" && e.status == KnowledgeStatus::Active
    })?;
    EditorialDomain::from_slug(&active.value).filter(|d| *d != EditorialDomain::Auto)
}

fn reconcile_editorial_outcome_to_bridge(
    bridge: &Arc<dyn IProjectContextBridge>,
    project_id: &str,
    domain_slug: &str,
    out: &mut Value,
) {
    let passed = out.get("passed").and_then(Value::as_bool).unwrap_or(false);
    let grade = out
        .pointer("/directorSweep/directorGrade")
        .and_then(Value::as_str)
        .unwrap_or(if passed { "PASS" } else { "REWORK_REQUIRED" });
    let score = out
        .pointer("/directorSweep/overallAestheticScore")
        .or_else(|| out.get("structuralScore"))
        .and_then(Value::as_i64)
        .unwrap_or(if passed { 100 } else { 0 });
    let findings: Vec<String> = out
        .get("findings")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).take(3).map(String::from).collect())
        .unwrap_or_default();
    let blockers_val = if findings.is_empty() { "none".to_string() } else { findings.join("; ") };
    let grade_val = format!("{grade} (score={score}/100, passed={passed})");
    let evidence_hash = sha256_hex(format!("{domain_slug}|{grade_val}|{blockers_val}").as_bytes());
    let ev = &evidence_hash[..16];

    let _ = bridge.upsert_knowledge_fact(project_id, "editorial:domain", domain_slug, "editorial-director", None, Some(ev));
    let _ = bridge.upsert_knowledge_fact(project_id, "editorial:grade", &grade_val, "editorial-director", None, Some(ev));
    let _ = bridge.upsert_knowledge_fact(project_id, "editorial:blockers", &blockers_val, "editorial-director", None, Some(ev));

    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "bridgeReconciled".to_string(),
            json!({
                "projectId": project_id,
                "domainLocked": domain_slug,
                "evidenceHash": ev,
                "reconciledFacts": ["editorial:domain", "editorial:grade", "editorial:blockers"],
            }),
        );
    }
}

/// Dispatches native `editorial_audit` actions without an attached project bridge.
pub fn dispatch_editorial_audit_tool(args: &Value, cwd: &Path) -> Result<(Value, bool), String> {
    dispatch_editorial_audit_tool_with_bridge(args, cwd, None, None)
}

/// Dispatches native `editorial_audit` actions via the domain-isolated `EditorialAuditorFactory`,
/// honoring `ContextScope` isolation and reconciling canonical editorial facts (`editorial:domain`,
/// `editorial:grade`, `editorial:blockers`) into `IProjectContextBridge` for `project:*` scopes.
pub fn dispatch_editorial_audit_tool_with_bridge(
    args: &Value,
    cwd: &Path,
    bridge: Option<&Arc<dyn IProjectContextBridge>>,
    scope_key: Option<&str>,
) -> Result<(Value, bool), String> {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("audit_project")
        .trim()
        .to_ascii_lowercase();
    let paper = args.get("paper_type").or_else(|| args.get("paperType")).and_then(Value::as_str).unwrap_or("white");
    let (trim_override, trim_preset) = parse_trim_args(args);
    let (resolved_w, resolved_h) = trim_override
        .or_else(|| trim_preset.as_deref().and_then(resolve_trim_preset))
        .unwrap_or((6.0, 9.0));

    match action.as_str() {
        "list_domains" => Ok((EditorialAuditorFactory::list_domains(), false)),
        "search_profiles" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(6).clamp(1, 20) as usize;
            let books = BookGenreFactory::search(query, limit);
            let manga = MangaStyleFactory::search(query, limit);
            Ok((
                json!({
                    "action": "search_profiles",
                    "query": query,
                    "bookGenres": books,
                    "mangaStyles": manga,
                }),
                false,
            ))
        }
        "plan_editorial_swarm" => {
            let explicit_genre = args.get("genre").and_then(Value::as_str);
            let explicit_style = args.get("style").and_then(Value::as_str);
            let raw_path = args.get("path").and_then(Value::as_str).unwrap_or("");
            let is_manga = explicit_style.is_some()
                || raw_path.contains("manga")
                || (raw_path.is_empty() && cwd.join("manuscript/manga_project.json").is_file());
            let target = if !raw_path.is_empty() {
                raw_path
            } else if is_manga {
                "manuscript/manga_project.json"
            } else {
                "manuscript/workbook_registry.json"
            };
            let full = resolve_confined_file(cwd, target)?;
            let text = fs::read_to_string(&full).map_err(|e| format!("Failed to read manuscript '{target}': {e}"))?;
            let val: Value = serde_json::from_str(&text).map_err(|e| format!("Invalid JSON '{target}': {e}"))?;
            let plan = if is_manga {
                plan_manga_swarm_waves(&val, explicit_style)
            } else {
                plan_book_swarm_waves(&val, explicit_genre)
            };
            Ok((plan, false))
        }
        "detect_domain" => {
            let (domain, signals) = EditorialAuditorFactory::detect_domain(cwd);
            let (auditor, _) = EditorialAuditorFactory::create(domain, cwd);
            Ok((
                json!({
                    "action": "detect_domain",
                    "domain": domain.as_slug(),
                    "profile": auditor.profile_id(),
                    "defaultTrimInches": auditor.default_trim_inches().map(|(w, h)| json!([w, h])),
                    "detectionSignals": signals,
                }),
                false,
            ))
        }
        "spine_math" => {
            let pages = args.get("pages").and_then(Value::as_u64).unwrap_or(0) as usize;
            if pages == 0 {
                return Err("spine_math requires positive integer 'pages'".to_string());
            }
            Ok((compute_kdp_spine_and_wrap(pages, paper, resolved_w, resolved_h), false))
        }
        "audit_pdf" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("");
            let full = resolve_confined_file(cwd, raw)?;
            let bytes = fs::read(&full).map_err(|e| format!("Failed to read PDF '{raw}': {e}"))?;
            let expected = args.get("check_trim").and_then(Value::as_bool).unwrap_or(true).then_some((resolved_w, resolved_h));
            Ok((audit_pdf_bytes(&bytes, expected), false))
        }
        "audit_image" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("");
            let full = resolve_confined_file(cwd, raw)?;
            let bytes = fs::read(&full).map_err(|e| format!("Failed to read image '{raw}': {e}"))?;
            Ok((audit_image_bytes(&bytes), false))
        }
        "audit_epub" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("");
            let full = resolve_confined_file(cwd, raw)?;
            let bytes = fs::read(&full).map_err(|e| format!("Failed to read EPUB '{raw}': {e}"))?;
            Ok((audit_epub_bytes(&bytes), false))
        }
        "audit_docx" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("");
            let full = resolve_confined_file(cwd, raw)?;
            let bytes = fs::read(&full).map_err(|e| format!("Failed to read DOCX '{raw}': {e}"))?;
            Ok((audit_docx_bytes(&bytes), false))
        }
        "audit_workbook" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("manuscript/workbook_registry.json");
            let genre = args.get("genre").and_then(Value::as_str);
            let full = resolve_confined_file(cwd, raw)?;
            let text = fs::read_to_string(&full).map_err(|e| format!("Failed to read WorkbookRegistry '{raw}': {e}"))?;
            let val: Value = serde_json::from_str(&text).map_err(|e| format!("Invalid WorkbookRegistry JSON '{raw}': {e}"))?;
            let mut out = audit_workbook_registry_for_genre(&val, genre);
            if let (Some(b), Some(pid)) = (bridge, scoped_project_id(scope_key)) {
                reconcile_editorial_outcome_to_bridge(b, pid, "academic_workbook", &mut out);
            }
            Ok((out, false))
        }
        "compile_book_blueprint" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("manuscript/workbook_registry.json");
            let genre = args.get("genre").and_then(Value::as_str);
            let full = resolve_confined_file(cwd, raw)?;
            let text = fs::read_to_string(&full).map_err(|e| format!("Failed to read WorkbookRegistry '{raw}': {e}"))?;
            let val: Value = serde_json::from_str(&text).map_err(|e| format!("Invalid WorkbookRegistry JSON '{raw}': {e}"))?;
            Ok((compile_book_blueprint(&val, genre), false))
        }
        "compile_book_html" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("manuscript/workbook_registry.json");
            let genre = args.get("genre").and_then(Value::as_str);
            let full = resolve_confined_file(cwd, raw)?;
            let text = fs::read_to_string(&full).map_err(|e| format!("Failed to read WorkbookRegistry '{raw}': {e}"))?;
            let val: Value = serde_json::from_str(&text).map_err(|e| format!("Invalid WorkbookRegistry JSON '{raw}': {e}"))?;
            let html = compile_book_html(&val, genre);
            Ok((json!({ "action": "compile_book_html", "sizeBytes": html.len(), "html": html }), false))
        }
        "ingest_markdown_book" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("manuscript/book.md");
            let genre = args.get("genre").and_then(Value::as_str);
            let full = resolve_confined_file(cwd, raw)?;
            let md = fs::read_to_string(&full).map_err(|e| format!("Failed to read Markdown manuscript '{raw}': {e}"))?;
            let registry = ingest_markdown_to_workbook_registry(&md, genre);
            let audit = audit_workbook_registry_for_genre(&registry, genre);
            let blueprint = compile_book_blueprint(&registry, genre);
            Ok((json!({ "action": "ingest_markdown_book", "registry": registry, "audit": audit, "blueprint": blueprint }), false))
        }
        "audit_manga" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("manuscript/manga_project.json");
            let style = args.get("style").and_then(Value::as_str);
            let full = resolve_confined_file(cwd, raw)?;
            let text = fs::read_to_string(&full).map_err(|e| format!("Failed to read MangaProject '{raw}': {e}"))?;
            let val: Value = serde_json::from_str(&text).map_err(|e| format!("Invalid MangaProject JSON '{raw}': {e}"))?;
            let mut out = audit_manga_project_for_style(&val, style);
            if let (Some(b), Some(pid)) = (bridge, scoped_project_id(scope_key)) {
                reconcile_editorial_outcome_to_bridge(b, pid, "sequential_manga", &mut out);
            }
            Ok((out, false))
        }
        "compile_manga_prompts" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("manuscript/manga_project.json");
            let explicit_style = args.get("style").and_then(Value::as_str);
            let full = resolve_confined_file(cwd, raw)?;
            let text = fs::read_to_string(&full).map_err(|e| format!("Failed to read MangaProject '{raw}': {e}"))?;
            let val: Value = serde_json::from_str(&text).map_err(|e| format!("Invalid MangaProject JSON '{raw}': {e}"))?;
            let style = MangaStyleFactory::resolve(explicit_style, &val);
            let vt = val.pointer("/metadata/visualTone").cloned().unwrap_or_else(|| json!({}));
            let chars = val.get("characters").and_then(Value::as_array).cloned().unwrap_or_default();
            let assertion = val.get("assertion");
            let rdir = val.pointer("/metadata/readingDirection").and_then(Value::as_str).unwrap_or(style.default_reading_direction());
            let mut compiled_pages = Vec::new();
            if let Some(chapters) = val.get("chapters").and_then(Value::as_array) {
                for ch in chapters {
                    let ch_id = ch.get("id").and_then(Value::as_str).unwrap_or("chapter");
                    if let Some(pages) = ch.get("pages").and_then(Value::as_array) {
                        for page in pages {
                            let pno = page.get("pageNumber").and_then(Value::as_u64).unwrap_or(1);
                            compiled_pages.push(json!({
                                "chapterId": ch_id,
                                "pageNumber": pno,
                                "style": style.style_id(),
                                "textFreeArtPrompt": build_text_free_page_prompt(page, &vt, &chars, assertion, rdir, style.as_ref()),
                                "vectorLetteringBoxes": compute_vector_lettering_boxes(page, style.as_ref()),
                                "vectorLetteringSvg": render_vector_lettering_svg_overlay(page, style.as_ref()),
                                "compositeHtml": compile_manga_page_html(page, style.as_ref(), &format!("assets/pages/{ch_id}-p{pno:03}.png")),
                            }));
                        }
                    }
                }
            }
            let fxl = compile_manga_fxl_manifest(&val, style.as_ref());
            Ok((json!({ "action": "compile_manga_prompts", "style": style.style_id(), "styleProfile": style.descriptor_json(), "epubFxlManifest": fxl, "pages": compiled_pages }), false))
        }
        "ingest_markdown_manga" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("manuscript/script.md");
            let explicit_style = args.get("style").and_then(Value::as_str);
            let full = resolve_confined_file(cwd, raw)?;
            let md = fs::read_to_string(&full).map_err(|e| format!("Failed to read Markdown manga script '{raw}': {e}"))?;
            let project = ingest_markdown_to_manga_project(&md, explicit_style);
            let style = MangaStyleFactory::resolve(explicit_style, &project);
            let audit = audit_manga_project_for_style(&project, explicit_style);
            let fxl = compile_manga_fxl_manifest(&project, style.as_ref());
            Ok((json!({ "action": "ingest_markdown_manga", "style": style.style_id(), "project": project, "audit": audit, "epubFxlManifest": fxl }), false))
        }
        "audit_project" | "director_sweep" => {
            let raw_domain = args.get("domain").and_then(Value::as_str).unwrap_or("auto");
            let mut requested = EditorialDomain::from_slug(raw_domain).ok_or_else(|| {
                format!("Unknown editorial domain '{raw_domain}'; expected auto | print_book | academic_workbook | sequential_manga | web_editorial")
            })?;
            let mut locked_from_bridge = false;
            if requested == EditorialDomain::Auto {
                if let (Some(b), Some(pid)) = (bridge, scoped_project_id(scope_key)) {
                    if let Some(locked) = locked_project_editorial_domain(b, pid) {
                        requested = locked;
                        locked_from_bridge = true;
                    }
                }
            }
            let path_opt = match args.get("path").and_then(Value::as_str) {
                Some(raw) if !raw.trim().is_empty() => {
                    resolve_confined_file(cwd, raw)?;
                    Some(raw.trim().to_string())
                }
                _ => None,
            };
            let ctx = EditorialAuditContext {
                cwd: cwd.to_path_buf(),
                requested_domain: requested,
                paper_type: paper.to_string(),
                trim_override_in: trim_override,
                trim_preset,
                genre: args.get("genre").and_then(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                style: args.get("style").and_then(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                check_trim: args.get("check_trim").and_then(Value::as_bool).unwrap_or(true),
                path: path_opt,
                include_raw_items: args.get("include_raw_items").or_else(|| args.get("includeRawItems")).and_then(Value::as_bool).unwrap_or(false),
                max_items: MAX_BOUNDED_AUDIT_ITEMS,
            };
            let (auditor, mut signals) = EditorialAuditorFactory::create(requested, cwd);
            if locked_from_bridge {
                signals.push("honored locked editorial:domain from ProjectContextBridge (zero cross-turn domain drift)".to_string());
            }
            let mut out = if action == "director_sweep" {
                auditor.director_sweep(&ctx)?
            } else {
                auditor.audit_project(&ctx)?
            };
            if let Some(obj) = out.as_object_mut() {
                obj.insert("detectionSignals".to_string(), json!(signals));
            }
            if let (Some(b), Some(pid)) = (bridge, scoped_project_id(scope_key)) {
                reconcile_editorial_outcome_to_bridge(b, pid, auditor.domain().as_slug(), &mut out);
            }
            Ok((out, false))
        }
        other => Err(format!(
            "Unknown editorial_audit action '{other}'; expected director_sweep | audit_project | detect_domain | list_domains | audit_workbook | audit_manga | audit_docx | audit_pdf | audit_image | audit_epub | spine_math"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plumbing::hash_and_math::now_ms;

    #[test]
    fn editorial_audit_verifies_pdf_wrap_math_png_webp_epub_and_6_pillar_sweep() {
        let dir = std::env::temp_dir().join(format!("heav3ns_editorial_audit_{}", now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("dist")).unwrap();
        fs::create_dir_all(dir.join("assets/chapters")).unwrap();

        let pdf = b"%PDF-1.4\n1 0 obj << /Type /Pages /Count 42 >> endobj\n2 0 obj << /Type /Page /MediaBox [0 0 432 648] >> endobj\n3 0 obj << /Type /Outlines >> endobj\n4 0 obj << /Subtype /Link /BaseFont /ABCDEF+Georgia /BaseFont /GHIJKL+BigCaslon /FontDescriptor 5 0 R /Subtype /Image >> endobj\n%%EOF\n";
        fs::write(dir.join("dist/book-interior.pdf"), pdf).unwrap();

        // Matching paperback wrap PDF: 42 white pages -> 12.3446" x 9.25" = 888.81pt x 666pt
        let wrap = b"%PDF-1.4\n1 0 obj << /Type /Pages /Count 1 >> endobj\n2 0 obj << /Type /Page /MediaBox [0 0 888.81 666] >> endobj\n%%EOF\n";
        fs::write(dir.join("dist/paperback-wrap.pdf"), wrap).unwrap();

        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&1600u32.to_be_bytes());
        png.extend_from_slice(&2560u32.to_be_bytes());
        png.extend_from_slice(&[8, 2, 0, 0, 0]);
        fs::write(dir.join("dist/cover.png"), &png).unwrap();

        // Valid WebP VP8X chapter art (1200x800)
        let mut webp = vec![0u8; 32];
        webp[0..4].copy_from_slice(b"RIFF");
        webp[8..12].copy_from_slice(b"WEBP");
        webp[12..16].copy_from_slice(b"VP8X");
        let w_m1: u32 = 1199;
        let h_m1: u32 = 799;
        webp[24] = (w_m1 & 0xFF) as u8;
        webp[25] = ((w_m1 >> 8) & 0xFF) as u8;
        webp[26] = ((w_m1 >> 16) & 0xFF) as u8;
        webp[27] = (h_m1 & 0xFF) as u8;
        webp[28] = ((h_m1 >> 8) & 0xFF) as u8;
        webp[29] = ((h_m1 >> 16) & 0xFF) as u8;
        fs::write(dir.join("assets/chapters/ch01.webp"), &webp).unwrap();

        let mut epub = Vec::new();
        epub.extend_from_slice(b"PK\x03\x04\x14\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x08\x00\x00\x00mimetypeapplication/epub+zipMETA-INF/container.xmlOEBPS/content.opfnav.xhtmlstyle.cssPK\x05\x06");
        fs::write(dir.join("dist/book.epub"), &epub).unwrap();

        let (res, is_err) = dispatch_editorial_audit_tool(&json!({"action": "director_sweep"}), &dir).unwrap();
        assert!(!is_err);
        assert_eq!(res["domain"], json!("print_book"));
        assert_eq!(res["passed"], json!(true), "got: {res}");
        assert_eq!(res["interiorPages"], json!(42));
        assert_eq!(res["images"][0]["audit"]["isKdpEbookCover"], json!(true));
        assert_eq!(res["chapterArt"][0]["audit"]["format"], json!("webp"));
        assert_eq!(res["chapterArt"][0]["audit"]["width"], json!(1200));
        assert_eq!(res["expectedWrapSpec"]["spineInches"], json!(0.0946));
        assert!(res["directorSweep"]["pillars"]["typographicVoice"].as_i64().is_some());
        assert!(res["directorSweep"]["pillars"]["bookstoreAppeal"].as_i64().is_some());

        // Mixed embedded + unembedded Standard-14 font blindspot must now be caught!
        let leaky_pdf = b"%PDF-1.4\n1 0 obj << /Type /Pages /Count 2 >> endobj\n2 0 obj << /Type /Page /MediaBox [0 0 432 648] >> endobj\n3 0 obj << /BaseFont /ABCDEF+Georgia /BaseFont /Helvetica /FontDescriptor 4 0 R >> endobj\n%%EOF\n";
        let leaky_rep = audit_pdf_bytes(leaky_pdf, Some((6.0, 9.0)));
        assert_eq!(leaky_rep["unembeddedStandardFonts"], json!(["Helvetica"]));
        assert!(leaky_rep["directorCritique"].as_array().unwrap().iter().any(|c| c.as_str().unwrap().contains("Helvetica")));

        // Mismatched paperback wrap PDF must fail audit!
        let bad_wrap = b"%PDF-1.4\n1 0 obj << /Type /Pages /Count 1 >> endobj\n2 0 obj << /Type /Page /MediaBox [0 0 940 666] >> endobj\n%%EOF\n";
        fs::write(dir.join("dist/paperback-wrap.pdf"), bad_wrap).unwrap();
        let (bad_res, _) = dispatch_editorial_audit_tool(&json!({"action": "director_sweep"}), &dir).unwrap();
        assert_eq!(bad_res["passed"], json!(false), "stale wrap must fail");

        // Verify built-in `editorial-director` specialist is present and pinned on Round 0
        let roster = crate::domain::types::bot_types::BotProfile::default_roster(1);
        assert!(roster.iter().any(|b| b.id == "editorial-director"));
        let mem = std::sync::Arc::new(std::sync::Mutex::new(crate::domain::memory::MemoryStore::new()));
        let reg = crate::core::tool_registry::ToolRegistry::new(mem);
        reg.pin_tools_for_bot("editorial-director", crate::domain::types::bot_types::BotHierarchyTier::Specialist);
        let active: Vec<String> = reg
            .current_active_tool_schemas(false)
            .into_iter()
            .filter_map(|s| s["function"]["name"].as_str().map(String::from))
            .collect();
        assert!(active.iter().any(|n| n == "editorial_audit"));
        assert!(active.iter().any(|n| n == "heav3ns_pass"));

        assert!(dispatch_editorial_audit_tool(&json!({"action": "audit_pdf", "path": "../outside.pdf"}), &dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn editorial_factory_isolates_workbook_manga_and_web_domains_without_context_poisoning() {
        let base = std::env::temp_dir().join(format!("heav3ns_factory_iso_{}", now_ms()));
        let _ = fs::remove_dir_all(&base);

        // 1. AcademicWorkbook workspace (with OOXML .docx) must auto-detect academic_workbook & emit zero print/manga noise
        let wb_dir = base.join("wb");
        fs::create_dir_all(wb_dir.join("manuscript")).unwrap();
        fs::create_dir_all(wb_dir.join("dist")).unwrap();
        let workbook = json!({
            "manifest": {
                "workbook_id": "wb_01",
                "title": "Applied Systems Typesetting",
                "subtitle": "A Sovereign Workbook",
                "edition": "1st Edition",
                "year": 2026,
                "author": { "name": "Editorial Team", "status": "real" },
                "institution": { "name": "HEAV3NS Press", "status": "accredited" },
                "epistemic_status": { "field_type": "Engineering", "authority_basis": "Empirical", "disclaimer": "Operational edition." },
                "front_matter": { "preface": "Welcome.", "learning_objectives": ["Master 2-pass layout"], "usage_instructions": "Read sequentially." },
                "chapter_order": ["ch_1"],
                "glossary_ids": ["gl_1"],
                "reference_ids": ["ref_1"]
            },
            "chapters": { "ch_1": { "chapter_id": "ch_1", "chapter_number": 1, "title": "Foundations", "chapter_objectives": ["Obj 1"], "section_order": ["sec_1"], "chapter_exercise_ids": [], "review_question_ids": ["rq_1"], "status": "final" } },
            "sections": { "sec_1": { "section_id": "sec_1", "chapter_id": "ch_1", "section_number": "1.1", "title": "Grid", "subsection_order": ["sub_1"], "summary": "Grid synthesis." } },
            "subsections": { "sub_1": { "subsection_id": "sub_1", "section_id": "sec_1", "subsection_number": "1.1.1", "title": "Margins", "summary": "Explain mirrored gutters.", "pages": [{ "page_id": "p_1", "content": "Mirrored gutters preserve inner legibility across recto and verso print spreads." }], "exercise_ids": ["ex_1"] } },
            "exercises": { "ex_1": { "exercise_id": "ex_1", "type": "essay", "prompt": "Compute gutter.", "epistemic_intent": "application" } },
            "review_questions": { "rq_1": { "review_question_id": "rq_1", "chapter_id": "ch_1", "prompt": "Why even pages?" } },
            "glossary": { "gl_1": { "glossary_id": "gl_1", "term": "Recto", "definition": "Odd right-hand page." } },
            "references": { "ref_1": { "reference_id": "ref_1", "citation": "Bringhurst (2012). Elements of Typographic Style.", "usage_note": "Core canon" } }
        });
        fs::write(wb_dir.join("manuscript/workbook_registry.json"), workbook.to_string()).unwrap();
        let docx = b"PK\x03\x04\x14\x00[Content_Types].xml_rels/.relsword/document.xmlword/styles.xmlPK\x05\x06";
        fs::write(wb_dir.join("dist/workbook.docx"), docx).unwrap();

        let (wb_sweep, _) = dispatch_editorial_audit_tool(&json!({"action": "director_sweep"}), &wb_dir).unwrap();
        assert_eq!(wb_sweep["domain"], json!("academic_workbook"));
        assert_eq!(wb_sweep["passed"], json!(true), "got: {wb_sweep}");
        assert!(wb_sweep["directorSweep"]["pillars"]["pedagogicalHierarchy"].as_i64().is_some());
        assert!(wb_sweep.get("chapterArt").is_none(), "workbook sweep must not leak print_book chapterArt");
        assert!(wb_sweep["docxExports"][0]["audit"]["passed"] == json!(true));

        // 2. SequentialManga workspace must auto-detect sequential_manga & catch 2D grid overlap + RTL/LTR mismatch
        let mg_dir = base.join("mg");
        fs::create_dir_all(mg_dir.join("manuscript")).unwrap();
        let manga_overlap = json!({
            "metadata": {
                "title": "Rain Over Neo-Kobe",
                "readingDirection": "right-to-left",
                "visualTone": { "linework": "clean", "shading": "screentone", "palette": "monochrome", "aestheticNotes": "Sharp ink contrast" }
            },
            "assertion": { "claim": "Silence reveals tension faster than exposition.", "scope": "Urban solitude." },
            "characters": [{ "id": "c1", "name": "Ren", "role": "protagonist", "visualProfile": { "ageAppearance": "20s", "features": "Cropped hair", "styleNotes": "Sharp eyes" } }],
            "chapters": [{
                "id": "chap-01",
                "title": "Chapter 1",
                "chapterAssertion": { "claim": "Rain isolates the courier.", "relationshipToMainAssertion": "Motif" },
                "pages": [{
                    "pageNumber": 1,
                    "pageType": "composite",
                    "pageIntent": "establish",
                    "panels": [
                        { "panelId": "p1", "panelType": "environmental", "visualDescription": "Skyline", "camera": "wide", "focus": "environment", "motion": "static", "dialogue": { "type": "caption", "text": "20XX.", "tone": "flat" }, "symbolicLayer": { "present": false, "notes": "" } },
                        { "panelId": "p2", "panelType": "reaction", "visualDescription": "Ren looks up", "camera": "close-up", "focus": "character", "motion": "implied", "dialogue": { "type": "none", "text": "", "tone": "neutral" }, "symbolicLayer": { "present": false, "notes": "" } }
                    ],
                    "pageAssembly": {
                        "mode": "merge",
                        "canvas": { "aspectRatio": "B5_manga", "bleed": "3mm" },
                        "readingOrder": ["p1", "p2"],
                        "layout": {
                            "grid": { "columns": 2, "rows": 3, "flow": "left-to-right" },
                            "placements": [
                                { "panelId": "p1", "x": 1, "y": 1, "w": 2, "h": 2 },
                                { "panelId": "p2", "x": 1, "y": 2, "w": 2, "h": 1 }
                            ]
                        }
                    }
                }]
            }]
        });
        fs::write(mg_dir.join("manuscript/manga_project.json"), manga_overlap.to_string()).unwrap();

        let (mg_sweep, _) = dispatch_editorial_audit_tool(&json!({"action": "director_sweep"}), &mg_dir).unwrap();
        assert_eq!(mg_sweep["domain"], json!("sequential_manga"));
        assert_eq!(mg_sweep["passed"], json!(false), "overlap + RTL/LTR mismatch must block");
        assert_eq!(mg_sweep["mangaAudit"]["stats"]["gridOverlaps"], json!(1));
        assert_eq!(mg_sweep["mangaAudit"]["stats"]["readingFlowMismatches"], json!(1));
        assert!(mg_sweep["directorSweep"]["pillars"]["gridAndGeometry"].as_i64().is_some());
        assert!(mg_sweep.get("expectedWrapSpec").is_none(), "manga sweep must not leak KDP 6x9 wrap spec");

        // 3. WebEditorial workspace must auto-detect web_editorial & never fail on missing dist/*.pdf
        let web_dir = base.join("web");
        fs::create_dir_all(&web_dir).unwrap();
        fs::write(web_dir.join("index.html"), "<!doctype html><html><body><main><h1>Hello</h1></main></body></html>").unwrap();
        let (web_sweep, _) = dispatch_editorial_audit_tool(&json!({"action": "director_sweep"}), &web_dir).unwrap();
        assert_eq!(web_sweep["domain"], json!("web_editorial"));
        assert_eq!(web_sweep["passed"], json!(true), "web editorial sweep must not fail on missing PDF: {web_sweep}");

        // 4. Verify list_domains & trim_preset support
        let (domains, _) = dispatch_editorial_audit_tool(&json!({"action": "list_domains"}), &base).unwrap();
        assert_eq!(domains["domains"].as_array().unwrap().len(), 4);
        let (b5_spine, _) = dispatch_editorial_audit_tool(&json!({"action": "spine_math", "pages": 180, "trim_preset": "b5_manga"}), &base).unwrap();
        assert_eq!(b5_spine["trimInches"], json!([7.17, 10.12]));
        let (pic_spine, _) = dispatch_editorial_audit_tool(&json!({"action": "spine_math", "pages": 32, "paper_type": "color_premium", "trim_preset": "square_8_5x8_5"}), &base).unwrap();
        assert_eq!(pic_spine["paperType"], json!("color_premium"));
        assert_eq!(pic_spine["trimInches"], json!([8.5, 8.5]));
        assert_eq!(pic_spine["spineInches"], json!(0.0751));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn editorial_bridge_reconciles_domain_lock_blocks_cross_bot_dupes_and_preserves_active_gc() {
        let dir = std::env::temp_dir().join(format!("heav3ns_reconcile_zenith_{}", now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("manuscript")).unwrap();
        fs::write(
            dir.join("manuscript/manga_project.json"),
            json!({
                "metadata": { "title": "Zenith Manga", "readingDirection": "right-to-left", "visualTone": { "linework": "clean", "shading": "screentone", "palette": "monochrome", "aestheticNotes": "Crisp" } },
                "assertion": { "claim": "Motion implies silence.", "scope": "One-shot" },
                "characters": [{ "id": "c1", "name": "Aoi", "role": "protagonist", "visualProfile": { "ageAppearance": "20s", "features": "Short hair", "styleNotes": "Ink" } }],
                "chapters": [{ "id": "ch1", "title": "Ch1", "chapterAssertion": { "claim": "Opens quiet.", "relationshipToMainAssertion": "Core" }, "pages": [{ "pageNumber": 1, "pageType": "composite", "pageIntent": "establish", "panels": [{ "panelId": "p1", "panelType": "environmental", "visualDescription": "Roof", "camera": "wide", "focus": "environment", "motion": "static", "dialogue": { "type": "none", "text": "", "tone": "neutral" }, "symbolicLayer": { "present": false, "notes": "" } }], "pageAssembly": { "mode": "merge", "canvas": { "aspectRatio": "B5_manga", "bleed": "3mm" }, "readingOrder": ["p1"], "layout": { "grid": { "columns": 2, "rows": 3, "flow": "right-to-left" }, "placements": [{ "panelId": "p1", "x": 1, "y": 1, "w": 2, "h": 1 }] } } }] }]
            }).to_string(),
        ).unwrap();

        let bridge: Arc<dyn IProjectContextBridge> = Arc::new(
            crate::infrastructure::project_context_bridge::FileProjectContextBridge::open_for_workspace(&dir, None),
        );

        // 1. DirectPrivate scope must NEVER write to ProjectContextBridge
        let (priv_out, _) = dispatch_editorial_audit_tool_with_bridge(
            &json!({"action": "director_sweep"}), &dir, Some(&bridge), Some("direct:chat-1"),
        ).unwrap();
        assert!(priv_out.get("bridgeReconciled").is_none(), "DirectPrivate must not pollute project bridge");

        // 2. ProjectScoped sweep reconciles `editorial:domain`, `editorial:grade`, `editorial:blockers`
        let (proj_out, _) = dispatch_editorial_audit_tool_with_bridge(
            &json!({"action": "director_sweep"}), &dir, Some(&bridge), Some("project:manga-vol1"),
        ).unwrap();
        assert_eq!(proj_out["bridgeReconciled"]["domainLocked"], json!("sequential_manga"));
        let snap = bridge.snapshot_for_project("manga-vol1");
        assert!(snap.knowledge_entries.iter().any(|e| e.fact_key == "editorial:domain" && e.status == KnowledgeStatus::Active && e.value == "sequential_manga"));

        // 3. Even if manga_project.json is temporarily moved and a print PDF appears, locked bridge domain prevents domain drift!
        fs::remove_file(dir.join("manuscript/manga_project.json")).unwrap();
        fs::create_dir_all(dir.join("dist")).unwrap();
        fs::write(dir.join("dist/temp.pdf"), b"%PDF-1.4\n%%EOF\n").unwrap();
        let (locked_out, _) = dispatch_editorial_audit_tool_with_bridge(
            &json!({"action": "director_sweep"}), &dir, Some(&bridge), Some("project:manga-vol1"),
        ).unwrap();
        assert_eq!(locked_out["domain"], json!("sequential_manga"), "bridge domain lock must prevent cross-turn flip-flop");

        // 4. Tiered tombstone-first GC: flood 110 superseded revisions of another key; `editorial:domain` Active truth MUST survive!
        for i in 0..110u32 {
            let _ = bridge.upsert_knowledge_fact("manga-vol1", "scratch:counter", &format!("v{i}"), "looping-engineer", None, None);
        }
        let post_gc = bridge.snapshot_for_project("manga-vol1");
        assert!(
            post_gc.knowledge_entries.iter().any(|e| e.fact_key == "editorial:domain" && e.status == KnowledgeStatus::Active),
            "tiered GC must evict Superseded revisions before touching Active canonical facts"
        );

        // 5. Cross-bot anti-duplicate work guard in session_settlement_bridge
        let queue = crate::infrastructure::broccoli_queue::BroccoliJobQueue::in_memory(
            crate::domain::types::queue_types::QueuePolicy::default(),
        );
        use crate::domain::interfaces::IJobQueue;
        use crate::domain::types::bot_types::{bot_headless_queue_name, BotJobPayload};
        let p_arch = BotJobPayload {
            bot_id: "code-architect".to_string(),
            title: "Build chapter layout".to_string(),
            mission_id: Some("M-ZENITH".to_string()),
            owned_files: vec!["src/build_book.py".to_string()],
            coalesce_fingerprint: Some("fp-arch".to_string()),
            ..Default::default()
        };
        queue
            .add(
                &bot_headless_queue_name("code-architect"),
                serde_json::to_value(&p_arch).unwrap(),
                crate::domain::types::queue_types::QueueJobOptions::default(),
            )
            .unwrap();
        let p_loop = BotJobPayload {
            bot_id: "looping-engineer".to_string(),
            title: "Duplicate build chapter layout".to_string(),
            mission_id: Some("M-ZENITH".to_string()),
            owned_files: vec!["./src/build_book.py".to_string()],
            coalesce_fingerprint: Some("fp-loop".to_string()),
            ..Default::default()
        };
        let dup = crate::core::session_settlement_bridge::find_settled_or_live_duplicate(
            &queue, &bot_headless_queue_name("looping-engineer"), &p_loop, "fp-loop",
        );
        assert!(dup.is_some(), "cross-bot overlapping owned_files in same mission MUST deduplicate");

        // Review bots (`editorial-director` / `arbiter`) are NEVER falsely blocked by writer ownership!
        let p_dir = BotJobPayload {
            bot_id: "editorial-director".to_string(),
            title: "Editorial sweep".to_string(),
            mission_id: Some("M-ZENITH".to_string()),
            owned_files: vec!["src/build_book.py".to_string()],
            coalesce_fingerprint: Some("fp-dir".to_string()),
            ..Default::default()
        };
        let review_dup = crate::core::session_settlement_bridge::find_settled_or_live_duplicate(
            &queue, &bot_headless_queue_name("editorial-director"), &p_dir, "fp-dir",
        );
        assert!(review_dup.is_none(), "editorial-director review must not be blocked by writer claim");

        let _ = fs::remove_dir_all(&dir);
    }
}
