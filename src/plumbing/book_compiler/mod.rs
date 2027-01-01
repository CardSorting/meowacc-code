// [LAYER: PLUMBING]
//! Modular Book & Workbook Compiler subsystem (`src/plumbing/book_compiler/`) with a
//! Genre Factory Pattern (`BookGenreFactory`) isolating typography, trim, pacing, and structural
//! contracts across `AcademicWorkbook`, `TechnicalManual`, `CookbookGuide`, and `LiteraryFiction`.

pub mod director_sweep;
pub mod manuscript_compiler;
pub mod markdown_ingestor;
pub mod profile_factory;
pub mod registry_auditor;
pub mod swarm_planner;

pub use crate::plumbing::book_compiler::director_sweep::synthesize_workbook_director_sweep;
pub use crate::plumbing::book_compiler::manuscript_compiler::{compile_book_blueprint, compile_book_html};
pub use crate::plumbing::book_compiler::markdown_ingestor::ingest_markdown_to_workbook_registry;
pub use crate::plumbing::book_compiler::profile_factory::{
    BookGenreFactory, BookGenreProfile,
};
pub use crate::plumbing::book_compiler::registry_auditor::{
    audit_workbook_registry, audit_workbook_registry_for_genre,
};
pub use crate::plumbing::book_compiler::swarm_planner::{
    plan_book_swarm_waves, plan_manga_swarm_waves,
};
