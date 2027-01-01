// [LAYER: PLUMBING]
//! Modular Sequential Visual & Manga Compiler subsystem (`src/plumbing/manga_compiler/`) with a
//! Style Factory Pattern (`MangaStyleFactory`) isolating canvas geometry, bleed, reading flow,
//! bubble-density ceilings, and visual guides across `B5Manga`, `TankobonManga`,
//! `VerticalWebtoon`, `WesternComic`, and `BandeDessinee`.

pub mod geometry_solver;
pub mod project_auditor;
pub mod script_ingestor;
pub mod style_factory;

pub use crate::plumbing::manga_compiler::geometry_solver::{
    build_text_free_page_prompt, compile_manga_fxl_manifest, compile_manga_page_html,
    compute_best_manga_page_ratio_for_grid, compute_vector_lettering_boxes,
    render_vector_lettering_svg_overlay,
};
pub use crate::plumbing::manga_compiler::project_auditor::{
    audit_manga_project, audit_manga_project_for_style, synthesize_manga_director_sweep,
};
pub use crate::plumbing::manga_compiler::script_ingestor::ingest_markdown_to_manga_project;
pub use crate::plumbing::manga_compiler::style_factory::{MangaStyleFactory, MangaStyleProfile};
