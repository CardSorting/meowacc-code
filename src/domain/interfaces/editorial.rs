// [LAYER: DOMAIN]
//! Pure domain contract for the Factory-Pattern `editorial_audit` subsystem (`0%` I/O, `<= 3` structs).
//! Isolates publication domains (`PrintBook`, `AcademicWorkbook`, `SequentialManga`, `WebEditorial`)
//! so `editorial-director` and specialist bots never suffer cross-domain context poisoning.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// Canonical editorial application domains supported by `EditorialAuditorFactory`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EditorialDomain {
    #[default]
    Auto,
    PrintBook,
    AcademicWorkbook,
    SequentialManga,
    WebEditorial,
}

impl EditorialDomain {
    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "auto" | "detect" => Some(Self::Auto),
            "print" | "print_book" | "book" | "kdp" | "cookbook" | "epub" => Some(Self::PrintBook),
            "workbook" | "academic_workbook" | "academic" | "textbook" | "docx" => Some(Self::AcademicWorkbook),
            "manga" | "sequential_manga" | "sequential" | "comic" | "graphic_novel" | "mangaforge" => Some(Self::SequentialManga),
            "web" | "web_editorial" | "ui" | "site" | "dashboard" | "html" => Some(Self::WebEditorial),
            _ => None,
        }
    }

    pub fn as_slug(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::PrintBook => "print_book",
            Self::AcademicWorkbook => "academic_workbook",
            Self::SequentialManga => "sequential_manga",
            Self::WebEditorial => "web_editorial",
        }
    }
}

/// Strictly scoped, token-disciplined request context passed into a concrete `IEditorialAuditor`.
#[derive(Debug, Clone)]
pub struct EditorialAuditContext {
    pub cwd: PathBuf,
    pub requested_domain: EditorialDomain,
    pub paper_type: String,
    pub trim_override_in: Option<(f64, f64)>,
    pub trim_preset: Option<String>,
    pub genre: Option<String>,
    pub style: Option<String>,
    pub check_trim: bool,
    pub path: Option<String>,
    pub include_raw_items: bool,
    pub max_items: usize,
}

/// Contractual sovereignty interface for domain-isolated editorial auditors created by
/// `EditorialAuditorFactory`.
pub trait IEditorialAuditor: Send + Sync {
    fn domain(&self) -> EditorialDomain;
    fn profile_id(&self) -> &'static str;
    fn default_trim_inches(&self) -> Option<(f64, f64)>;
    fn audit_project(&self, ctx: &EditorialAuditContext) -> Result<Value, String>;
    fn director_sweep(&self, ctx: &EditorialAuditContext) -> Result<Value, String>;
}
