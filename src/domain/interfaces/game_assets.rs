// [LAYER: DOMAIN]
//! Pure domain contract for the Factory-Pattern `game_asset_audit` subsystem (`0%` I/O, `<= 3` structs).
//! Isolates game asset production domains (`PixelAndSprite2D`, `IllustrationAndKeyArt`,
//! `AudioAndAdaptiveMusic`, `UiHudAndIconography`, `ShaderAndPbr3D`) so `game-asset-creator`
//! and specialist bots never suffer cross-domain context poisoning.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// Canonical game asset production domains supported by `GameAssetAuditorFactory`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GameAssetDomain {
    #[default]
    Auto,
    PixelAndSprite2D,
    IllustrationAndKeyArt,
    AudioAndAdaptiveMusic,
    UiHudAndIconography,
    ShaderAndPbr3D,
}

impl GameAssetDomain {
    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "auto" | "detect" => Some(Self::Auto),
            "pixel" | "pixel_sprite_2d" | "sprite" | "sprites" | "tileset" | "2d" => {
                Some(Self::PixelAndSprite2D)
            }
            "keyart" | "key_art" | "illustration" | "illustration_key_art" | "capsule" | "cover" | "concept" | "cutscene" => {
                Some(Self::IllustrationAndKeyArt)
            }
            "audio" | "music" | "audio_music" | "bgm" | "sfx" | "stems" | "flowmusic" | "soundtrack" => {
                Some(Self::AudioAndAdaptiveMusic)
            }
            "ui" | "hud" | "ui_hud_icons" | "icons" | "glyphs" | "nine_slice" => {
                Some(Self::UiHudAndIconography)
            }
            "3d" | "pbr" | "pbr_3d_materials" | "shader" | "textures" | "materials" => {
                Some(Self::ShaderAndPbr3D)
            }
            _ => None,
        }
    }

    pub fn as_slug(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::PixelAndSprite2D => "pixel_sprite_2d",
            Self::IllustrationAndKeyArt => "illustration_key_art",
            Self::AudioAndAdaptiveMusic => "audio_music",
            Self::UiHudAndIconography => "ui_hud_icons",
            Self::ShaderAndPbr3D => "pbr_3d_materials",
        }
    }
}

/// Strictly scoped, token-disciplined request context passed into a concrete `IGameAssetAuditor`.
#[derive(Debug, Clone)]
pub struct GameAssetAuditContext {
    pub cwd: PathBuf,
    pub requested_domain: GameAssetDomain,
    pub style: Option<String>,
    pub provider_preference: Option<String>,
    pub path: Option<String>,
    pub vram_budget_mb: f64,
    pub include_raw_items: bool,
    pub max_items: usize,
}

/// Contractual sovereignty interface for domain-isolated Game Asset auditors created by
/// `GameAssetAuditorFactory`.
pub trait IGameAssetAuditor: Send + Sync {
    fn domain(&self) -> GameAssetDomain;
    fn profile_id(&self) -> &'static str;
    fn default_vram_budget_mb(&self) -> f64;
    fn audit_project(&self, ctx: &GameAssetAuditContext) -> Result<Value, String>;
    fn director_sweep(&self, ctx: &GameAssetAuditContext) -> Result<Value, String>;
}
