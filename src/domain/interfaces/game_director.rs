// [LAYER: DOMAIN]
//! Pure domain contract for the Factory-Pattern `game_director_audit` subsystem (`0%` I/O, `<= 3` structs).
//! Isolates game production domains (`DesignBible`, `WebGame`, `EngineNative`, `EconomyAndLiveOps`,
//! `TabletopAndCard`) so `game-director` and specialist bots never suffer cross-domain context poisoning.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// Canonical game production domains supported by `GameDirectorAuditorFactory`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GameDomain {
    #[default]
    Auto,
    DesignBible,
    WebGame,
    EngineNative,
    EconomyAndLiveOps,
    TabletopAndCard,
}

impl GameDomain {
    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "auto" | "detect" => Some(Self::Auto),
            "gdd" | "design" | "design_bible" | "bible" | "preproduction" | "concept" => {
                Some(Self::DesignBible)
            }
            "web" | "web_game" | "html5" | "canvas" | "webgl" | "phaser" | "pixi" | "threejs" => {
                Some(Self::WebGame)
            }
            "engine" | "engine_native" | "native" | "godot" | "unity" | "unreal" | "bevy" | "rust" | "love2d" | "pygame" => {
                Some(Self::EngineNative)
            }
            "economy" | "economy_liveops" | "liveops" | "balance" | "machinations" | "progression" | "monetization" => {
                Some(Self::EconomyAndLiveOps)
            }
            "tabletop" | "tabletop_card" | "boardgame" | "board_game" | "card" | "tcg" | "ttrpg" => {
                Some(Self::TabletopAndCard)
            }
            _ => None,
        }
    }

    pub fn as_slug(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::DesignBible => "design_bible",
            Self::WebGame => "web_game",
            Self::EngineNative => "engine_native",
            Self::EconomyAndLiveOps => "economy_liveops",
            Self::TabletopAndCard => "tabletop_card",
        }
    }
}

/// Strictly scoped, token-disciplined request context passed into a concrete `IGameDirectorAuditor`.
#[derive(Debug, Clone)]
pub struct GameAuditContext {
    pub cwd: PathBuf,
    pub requested_domain: GameDomain,
    pub genre: Option<String>,
    pub target_platform: Option<String>,
    pub milestone_gate: Option<String>,
    pub path: Option<String>,
    pub include_raw_items: bool,
    pub strict_ethics: bool,
    pub max_items: usize,
}

/// Contractual sovereignty interface for domain-isolated Game Director auditors created by
/// `GameDirectorAuditorFactory`.
pub trait IGameDirectorAuditor: Send + Sync {
    fn domain(&self) -> GameDomain;
    fn profile_id(&self) -> &'static str;
    fn target_frame_budget_ms(&self) -> Option<f64>;
    fn audit_project(&self, ctx: &GameAuditContext) -> Result<Value, String>;
    fn director_sweep(&self, ctx: &GameAuditContext) -> Result<Value, String>;
}
