// [LAYER: PLUMBING]
//! Contained, expandable Game Asset Creator pure-logic subsystem (`src/plumbing/game_assets/`).
//! Provides the 24-Style `GameArtStyleFactory`, Tandem Provider Router (`flow.google.com`,
//! `flowmusic.app`, `xai_native`, `image-generator`), Storefront Capsule Validator + Shelf-Pack
//! POT Texture Atlas Planner + Animation Telegraph Auditor, Palette WCAG/Deuteranopia + 16-bit
//! WAV PCM Signal Inspector, GLXB `.jsonb` Manifest Auditor, 8-Pillar Sweep + Diff Comparator,
//! Interactive HTML5 Contact Sheet Command Center, Markdown Bible Exporter & 4-Wave Swarm Planner.

pub mod atlas_and_storefront_engine;
pub mod concepts_catalog;
pub mod director_sweep;
pub mod html_catalog_compiler;
pub mod manifest_auditor;
pub mod media_binary_auditor;
pub mod palette_and_waveform_analyzer;
pub mod prompt_and_flow_compiler;
pub mod style_and_provider_factory;
pub mod swarm_planner;

pub use crate::plumbing::game_assets::atlas_and_storefront_engine::{audit_animation_frame_timing, list_storefront_presets_json, plan_sprite_atlas, verify_storefront_asset};
pub use crate::plumbing::game_assets::concepts_catalog::{list_concepts_compact, search_concepts};
pub use crate::plumbing::game_assets::director_sweep::{compare_asset_sweeps, synthesize_game_asset_sweep};
pub use crate::plumbing::game_assets::html_catalog_compiler::compile_asset_catalog_html;
pub use crate::plumbing::game_assets::manifest_auditor::audit_asset_manifest;
pub use crate::plumbing::game_assets::media_binary_auditor::{audit_adaptive_stem_parity, audit_game_audio_asset, audit_game_image_asset, AssetBinarySample};
pub use crate::plumbing::game_assets::palette_and_waveform_analyzer::{analyze_wav_pcm_signal, audit_palette_accessibility};
pub use crate::plumbing::game_assets::prompt_and_flow_compiler::{compile_art_bible_markdown, compile_tandem_prompt_pack, scaffold_asset_manifest};
pub use crate::plumbing::game_assets::style_and_provider_factory::{resolve_tandem_provider_route, GameArtStyleFactory, GameArtStyleProfile, FLOW_MUSIC_URL, GOOGLE_FLOW_URL};
pub use crate::plumbing::game_assets::swarm_planner::plan_asset_swarm_waves;
