// [LAYER: PLUMBING]
//! Contained, expandable Game Director pure-logic subsystem (`src/plumbing/game_director/`).
//! Provides the 28-Genre `GameGenreFactory`, Industry GDD Bible + MDA + Directed Loop Graph +
//! Nonlinear Machinations Economy + 3-Cohort Sensitivity + Exact RNG Pity & Combat TTK/EHP Math,
//! Advanced Game Psychology + FTUE + Ludo-Narrative + Anti-Dark-Pattern Guardrails, Combat Reaction
//! Floor & Spatial Wayfinding + Blind Playtest Generator, Real Engine Code/Asset Inspector,
//! 8-Pillar Director Sweep + Diff Comparator, Interactive HTML5 Command Center Dashboard,
//! Bidirectional Markdown/Blueprint Compiler, 18-Concept Catalog, and 5-Wave Swarm Planner.

pub mod balance_sensitivity;
pub mod combat_and_spatial_auditor;
pub mod compiler_and_ingestor;
pub mod concepts_catalog;
pub mod director_sweep;
pub mod engine_artifact_auditor;
pub mod gdd_auditor;
pub mod genre_factory;
pub mod html_dashboard_compiler;
pub mod loop_and_economy_math;
pub mod narrative_and_ergonomics_auditor;
pub mod psychology_auditor;
pub mod swarm_planner;

pub use crate::plumbing::game_director::balance_sensitivity::{analyze_combat_ttk_matrix, run_cohort_economy_stress_test};
pub use crate::plumbing::game_director::combat_and_spatial_auditor::{audit_combat_and_spatial, generate_playtest_plan};
pub use crate::plumbing::game_director::compiler_and_ingestor::{compile_gdd_blueprint, compile_gdd_markdown, ingest_markdown_to_gdd, scaffold_gdd_template};
pub use crate::plumbing::game_director::concepts_catalog::{list_concepts_compact, search_concepts};
pub use crate::plumbing::game_director::director_sweep::{compare_director_sweeps, synthesize_game_director_sweep};
pub use crate::plumbing::game_director::engine_artifact_auditor::{audit_engine_artifacts, GameImageSample, GameSourceSample};
pub use crate::plumbing::game_director::gdd_auditor::audit_gdd_bible;
pub use crate::plumbing::game_director::genre_factory::{GameGenreFactory, GameGenreProfile, GameGenreSpec};
pub use crate::plumbing::game_director::html_dashboard_compiler::compile_gdd_html;
pub use crate::plumbing::game_director::loop_and_economy_math::{compute_rng_pity_math, simulate_machinations_economy};
pub use crate::plumbing::game_director::narrative_and_ergonomics_auditor::audit_narrative_and_navigation_ergonomics;
pub use crate::plumbing::game_director::psychology_auditor::audit_game_psychology;
pub use crate::plumbing::game_director::swarm_planner::plan_game_swarm_waves;
