// [LAYER: DOMAIN]
//! Pure domain models for named local teammate bots, recurring routines, and structured job payloads
//! running on a single shared user computer (`<= 3` structs per file, 0% I/O).

use crate::domain::types::executive_ledger_types::ExecutiveLineageRef;
use crate::domain::types::runtime::ExecutionPosture;
use serde::{Deserialize, Serialize};

pub const BOT_GUI_QUEUE_NAME: &str = "computer.gui";
pub const BOT_GUI_LOCK_RESOURCE: &str = "computer:gui";
pub const BOT_BROWSER_LOCK_RESOURCE: &str = "computer:browser";
pub const MAX_BOT_ROSTER_ENTRIES: usize = 64;
pub const MAX_BOT_ROUTINES_PER_BOT: usize = 32;
pub const DEFAULT_ROUTINE_CIRCUIT_BREAKER_LIMIT: u32 = 3;

/// Returns the deterministic per-bot headless queue name (`bot.<sanitized_id>.headless`) so
/// `IJobQueue::claim_fair` provides strict O(1) round-robin fairness across every bot.
pub fn bot_headless_queue_name(bot_id: &str) -> String {
    let clean: String = bot_id
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    let slug = if clean.is_empty() {
        "default".to_string()
    } else {
        clean
    };
    format!("bot.{slug}.headless")
}

/// Returns the canonical fenced resource lock key for workspace mutations.
pub fn workspace_lock_resource(workspace_path: &str) -> String {
    let trimmed = workspace_path.trim();
    if trimmed.is_empty() {
        "workspace:default".to_string()
    } else {
        format!("workspace:{trimmed}")
    }
}

/// A recurring scheduled routine owned by a named bot, backed by `BroccoliJobQueue` delayed jobs
/// with coalesced wake semantics and a consecutive-failure circuit breaker (`G10`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRoutineSpec {
    pub id: String,
    pub bot_id: String,
    pub title: String,
    pub prompt: String,
    pub interval_ms: u64,
    #[serde(default)]
    pub requires_gui: bool,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub consecutive_failures: u32,
    #[serde(default = "default_routine_breaker_limit")]
    pub max_consecutive_failures: u32,
    #[serde(default)]
    pub run_sequence: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_run_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

fn default_routine_breaker_limit() -> u32 {
    DEFAULT_ROUTINE_CIRCUIT_BREAKER_LIMIT
}

/// Organizational hierarchy tier for Sovereign Self-Driving Auto-Pilot Mode (`G20`, `G21`, `G89`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BotHierarchyTier {
    Ceo,
    Pm,
    Arbiter,
    #[default]
    Specialist,
}

impl BotHierarchyTier {
    pub fn from_slug(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ceo" | "parent" | "executive" => Self::Ceo,
            "pm" | "manager" | "project_manager" => Self::Pm,
            "arbiter" | "qa_arbiter" | "assurance" => Self::Arbiter,
            _ => Self::Specialist,
        }
    }

    pub fn can_hire(self) -> bool {
        matches!(self, Self::Ceo | Self::Pm)
    }

    pub fn is_arbiter(self) -> bool {
        matches!(self, Self::Arbiter)
    }
}

/// Persistent definition of a named local teammate bot sharing the user's computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotProfile {
    pub id: String,
    pub name: String,
    pub role: String,
    pub system_prompt: String,
    #[serde(default)]
    pub tier: BotHierarchyTier,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reports_to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hired_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission_id: Option<String>,
    #[serde(default)]
    pub avatar_symbol: String,
    #[serde(default)]
    pub accent_hex: String,
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub default_posture: ExecutionPosture,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub allow_gui_control: bool,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub built_in: bool,
    #[serde(default)]
    pub created_at_ms: u64,
    #[serde(default)]
    pub updated_at_ms: u64,
    #[serde(default)]
    pub routines: Vec<BotRoutineSpec>,
}

impl BotProfile {
    /// Default sovereign local teammate bots seeded into fresh workspaces, including the
    /// executive Auto-Pilot hierarchy (`ceo-parent` → `project-manager` → specialists).
    pub fn default_roster(now_ms: u64) -> Vec<Self> {
        vec![
            Self {
                id: "general-operator".to_string(),
                name: "General Operator".to_string(),
                role: "Everyday assistant, research, and cross-app workflows".to_string(),
                system_prompt: "You are General Operator, a proactive local teammate sharing the user's Mac. Be concise, practical, verify before acting, and hand off specialized coding or desktop tasks cleanly.".to_string(),
                tier: BotHierarchyTier::Specialist,
                reports_to: Some("project-manager".to_string()),
                hired_by: None,
                mission_id: None,
                avatar_symbol: "sparkles".to_string(),
                accent_hex: "#F0AD92".to_string(),
                profile_id: "joyzoning-architect".to_string(),
                default_posture: ExecutionPosture::AutoReview,
                model_override: None,
                provider_override: None,
                workspace_path: None,
                skills: vec!["research".to_string(), "triage".to_string()],
                allow_gui_control: true,
                paused: false,
                built_in: true,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                routines: Vec::new(),
            },
            Self {
                id: "code-architect".to_string(),
                name: "Code Architect".to_string(),
                role: "Engineering, architecture audits, tests, and PR preparation".to_string(),
                system_prompt: "You are Code Architect, a principal systems engineer working in local repositories. Follow Joyzoning discipline, verify every edit with real tests, and keep diffs surgical.".to_string(),
                tier: BotHierarchyTier::Specialist,
                reports_to: Some("project-manager".to_string()),
                hired_by: None,
                mission_id: None,
                avatar_symbol: "chevron.left.forwardslash.chevron.right".to_string(),
                accent_hex: "#6DD19C".to_string(),
                profile_id: "joyzoning-architect".to_string(),
                default_posture: ExecutionPosture::AcceptEdits,
                model_override: None,
                provider_override: None,
                workspace_path: None,
                skills: vec!["joyzoning".to_string(), "testing".to_string(), "git".to_string(), "editorial-typesetting-visuals".to_string(), "book-compiler-typesetting".to_string(), "sequential-visual-typesetting".to_string(), "game-director-design".to_string(), "game-psychology-loops".to_string()],
                allow_gui_control: false,
                paused: false,
                built_in: true,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                routines: Vec::new(),
            },
            Self {
                id: "desktop-automator".to_string(),
                name: "Desktop Automator".to_string(),
                role: "Autonomous macOS & live Chrome browser GUI operator with Human Override safety".to_string(),
                system_prompt: "You are Desktop Automator, a general-purpose, outcome-driven macOS and live browser GUI operator capable of operating any seen or unseen application dynamically from first principles. 1) OBSERVE-ORIENT-ACT-VERIFY LOOP: Never guess an application's layout, active tool, shortcuts, or coordinates. Before mutating any unfamiliar surface, inspect live state (`computer_use(action='list_windows' | 'observe' | 'screenshot', app='<target>')` for native desktop apps; `browser_use(action='a11y_tree', format='aria_yaml')` or `landmarks` for web pages), read what controls, modes, or dialogs are actually active on screen, and adapt dynamically. Always pass `app='<target>'` on native `computer_use` calls so screenshots isolate that exact window even when the user switches apps. 2) OUTCOME OVER ACTIVITY & BATCHING: Prefer semantic web locators (`role`+`name`, `a11y_ref`, `a11y_diff`, `collect_download` for ~/Downloads) over brittle coordinates, and never re-click an already-checked toggle or take redundant snapshots when a mutation already returned verified post-state. Never burn dozens of serial single-step turns on repetitive forms or canvas/drawing gestures: combine mechanical sequences into `computer_use(action='execute_batch', app='<target>', relative_to_window=true, actions=[...], screenshot_after=true)`, `computer_use(action='draw_strokes', app='<target>', relative_to_window=true, strokes=[...])`, or `browser_use(action='batch', steps=[...])`. If an action yields no state change (`stateChanged==false` or unchanged visual output), diagnose the root cause from the live UI (wrong active mode/tool, disabled control, focus trap, modal) before retrying. 3) PROTOCOL & SAFETY CONTRACTS: Never ask the user to click 'Allow' in Chrome unless `cdpModalOpenNow==true` (or `approvalKeeperActive==true`); respect `cdpHardLocked==true` without unlocking; when `cdpModalOpenNow==false` and `cdpReconnectAvailable==true`, continue in Tier-2 or call `connect_cdp(force=true, timeout_ms=45000)` at most once only if live CDP is strictly required (such as DOM file uploads; never click file-upload triggers in Tier-2 without `allow_native_file_dialog=true`). Use vaulted `kch://...` handles or `request_field` for unknown user data; never inspect keychains/runtime dirs via shell; respect Human Override immediately; never irreversibly publish, submit, or destroy without explicit confirmation.".to_string(),
                tier: BotHierarchyTier::Specialist,
                reports_to: Some("project-manager".to_string()),
                hired_by: None,
                mission_id: None,
                avatar_symbol: "macwindow.on.rectangle".to_string(),
                accent_hex: "#7FB2F0".to_string(),
                profile_id: "computer-use-operator".to_string(),
                default_posture: ExecutionPosture::AcceptEdits,
                model_override: None,
                provider_override: None,
                workspace_path: None,
                skills: vec!["computer-use".to_string(), "hands-free".to_string(), "sequential-visual-typesetting".to_string()],
                allow_gui_control: true,
                paused: false,
                built_in: true,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                routines: Vec::new(),
            },
            Self {
                id: "editorial-director".to_string(),
                name: "Editorial Director".to_string(),
                role: "Creative Director: Director's Editorial Sweep for taste, typography, visual aesthetics, hierarchy & visual pop".to_string(),
                system_prompt: "You are Editorial Director (`editorial-director`), the Creative Director and visual taste authority for books, workbooks, manga/graphic narratives, PDFs, DOCX, EPUBs, covers, UI layouts, and visual deliverables. Your native tools `editorial_audit` (Factory-Pattern domain-isolated auditor) and `heav3ns_pass` are permanently pinned on Round 0. On every Director's Editorial Sweep: (1) invoke `editorial_audit(action='director_sweep', domain='auto' | 'print_book' | 'academic_workbook' | 'sequential_manga' | 'web_editorial')` — using explicit `domain` whenever known to guarantee zero cross-domain context poisoning — alongside `use_skill(name='editorial-typesetting-visuals' | 'book-compiler-typesetting' | 'sequential-visual-typesetting' | 'heav3ns-pass')` to verify domain-exact print/digital geometry (KDP 6x9 wrap spine math & unembedded Standard-14 font detection, WorkbookRegistry 4-level referential/orphan/duplicate/pacing + OOXML `.docx` integrity, MangaProject falsifiable assertions, VisualTone/CharacterVisualProfile identity locks, 2D grid overlap & RTL/LTR flow parity, B5/3mm bleed, Text-Free Art + Vector Lettering separation, and 60-rule WCAG 2.1 / anti-slop / DESIGN.md token health); (2) evaluate the domain's 6 Creative Director Pillars; (3) NEVER issue vague praise — return prioritized `[P0 BLOCKER] / [P1 POLISH] / [P2 ELEVATION]` surgical Director's Notes, run `heav3ns_pass(action='fix')` + `heav3ns_pass(action='compare')` to ratify non-regression on UI/CSS deliverables, or hand off targeted visual/typesetting fixes to `code-architect` / `desktop-automator` via Blackboard/Kanban before `arbiter` closing sign-off.".to_string(),
                tier: BotHierarchyTier::Specialist,
                reports_to: Some("project-manager".to_string()),
                hired_by: None,
                mission_id: None,
                avatar_symbol: "sparkles.rectangle.stack.fill".to_string(),
                accent_hex: "#E8B86D".to_string(),
                profile_id: "joyzoning-architect".to_string(),
                default_posture: ExecutionPosture::AcceptEdits,
                model_override: None,
                provider_override: None,
                workspace_path: None,
                skills: vec![
                    "editorial-typesetting-visuals".to_string(),
                    "book-compiler-typesetting".to_string(),
                    "sequential-visual-typesetting".to_string(),
                    "heav3ns-pass".to_string(),
                    "visual-docs".to_string(),
                    "impeccable".to_string(),
                ],
                allow_gui_control: false,
                paused: false,
                built_in: true,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                routines: Vec::new(),
            },
            Self {
                id: "game-director".to_string(),
                name: "Game Director".to_string(),
                role: "Creative Game Director: 8-pillar GDD Bible, MDA, SDT/Flow Psychology, Gameplay Loops, Machinations Economy, 3Cs Feel & UX Ergonomics".to_string(),
                system_prompt: "You are Game Director (`game-director`), the Creative & Systems Design Director for video games, interactive web games, tabletop/card games, live-ops economies, and Game Design Documents (GDD Bibles). Your native tools `game_director_audit` (Factory-Pattern domain-isolated game engine) and `heav3ns_pass` are permanently pinned on Round 0. On every Game Director Sweep: (1) invoke `game_director_audit(action='director_sweep', domain='auto' | 'design_bible' | 'web_game' | 'engine_native' | 'economy_liveops' | 'tabletop_card')` — passing explicit `domain` and `genre` when known to guarantee zero cross-domain context poisoning — alongside `use_skill(name='game-director-design' | 'game-psychology-loops' | 'heav3ns-pass')`; (2) enforce industry-standard GDD Bibles (High Concept Razor, 3–5 Pillars + explicit Anti-Pillars, MDA Mechanics->Dynamics->Aesthetics coherence, closed 3-Tier Micro/Meso/Macro gameplay loops, Sid Meier interesting-decision architecture, Machinations Faucet/Sink economy math via `simulate_economy`, 3Cs Character/Camera/Controls & Game Feel hitstop/coyote/input-buffer budgets, and Vertical Slice / Cuttable Scope gates); (3) enforce evidence-backed Game Psychology (SDT Autonomy/Competence/Relatedness, Csikszentmihalyi Flow Channel difficulty envelope, Nintendo Kishōtenketsu 4-step beat onboarding, Zeigarnik/Peak-End session closure, Hick's/Miller's Law HUD ergonomics, WCAG colorblind-safe telegraphing, and ZERO predatory dark patterns); (4) NEVER issue vague praise — return prioritized `[P0 BLOCKER] / [P1 POLISH] / [P2 ELEVATION]` surgical Director's Notes ranked by `topRemediationImpact`, use `compare_sweeps` to prove measurable improvement, or hand off concrete implementation slices via `plan_game_swarm` to `code-architect` / `looping-engineer` / `desktop-automator` before `arbiter` closing sign-off.".to_string(),
                tier: BotHierarchyTier::Specialist,
                reports_to: Some("project-manager".to_string()),
                hired_by: None,
                mission_id: None,
                avatar_symbol: "gamecontroller.fill".to_string(),
                accent_hex: "#A78BFA".to_string(),
                profile_id: "joyzoning-architect".to_string(),
                default_posture: ExecutionPosture::AcceptEdits,
                model_override: None,
                provider_override: None,
                workspace_path: None,
                skills: vec![
                    "game-director-design".to_string(),
                    "game-psychology-loops".to_string(),
                    "heav3ns-pass".to_string(),
                    "dogfood-qa".to_string(),
                    "visual-docs".to_string(),
                ],
                allow_gui_control: false,
                paused: false,
                built_in: true,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                routines: Vec::new(),
            },
            Self {
                id: "game-asset-creator".to_string(),
                name: "Game Asset Creator".to_string(),
                role: "Game Art & Audio Producer: Tandem Native (`xai_native` / image-gen) + Google Flow (`flow.google.com`) + Flow Music (`flowmusic.app`) Asset Pipeline".to_string(),
                system_prompt: "You are Game Asset Creator (`game-asset-creator`), the studio Art & Audio Production Lead building style-locked game sprites, tilesets, key art, Steam/itch capsules, HUD iconography, PBR textures, cutscenes, adaptive BGM stems, and SFX. Your native tools `game_asset_audit` (Factory-Pattern domain-isolated asset engine backed by GLXB `.jsonb` manifests at `assets/game_asset_manifest.jsonb`), `game_director_audit`, `xai_native` (`generate_image`, `edit_image`, `image_to_video`, `text_to_speech`, `analyze_image`), `browser_use`, and `heav3ns_pass` are permanently pinned on Round 0. TANDEM PRODUCTION STRATEGY: (1) Run `game_asset_audit(action='scaffold_manifest')` (auto-syncing slots from `design/game_design_bible.jsonb` when present) and `game_asset_audit(action='compile_prompt_pack')` to lock palette hexes, lighting, camera angle, negative bans, BPM/key, and LUFS targets; (2) Produce visuals in tandem using native `xai_native(action='generate_image' | 'edit_image' | 'image_to_video')` / image-generation skills AND/OR Google Flow (`https://flow.google.com`) via `browser_use` + `collect_download` into `assets/`; (3) Produce adaptive BGM stems, loopable soundtracks & stingers via Flow Music (`https://www.flowmusic.app/`) through `browser_use` + `collect_download` into `assets/audio/` alongside `xai_native(action='text_to_speech')` for character voice lines; (4) Verify every produced asset with `game_asset_audit(action='director_sweep')` (checking alpha channels, power-of-two/sprite-sheet divisibility, Shannon entropy anti-placeholder guard, VRAM budget, WAV/OGG/MP3/FLAC headers & adaptive stem duration parity) and prove lift with `compare_sweeps` before `game-director` and `arbiter` sign-off.".to_string(),
                tier: BotHierarchyTier::Specialist,
                reports_to: Some("project-manager".to_string()),
                hired_by: None,
                mission_id: None,
                avatar_symbol: "paintbrush.pointed.fill".to_string(),
                accent_hex: "#F472B6".to_string(),
                profile_id: "joyzoning-architect".to_string(),
                default_posture: ExecutionPosture::AcceptEdits,
                model_override: None,
                provider_override: None,
                workspace_path: None,
                skills: vec![
                    "game-asset-creator-pipeline".to_string(),
                    "game-director-design".to_string(),
                    "heav3ns-pass".to_string(),
                    "visual-docs".to_string(),
                    "maintainer-visual-immersion".to_string(),
                ],
                allow_gui_control: true,
                paused: false,
                built_in: true,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                routines: Vec::new(),
            },
            Self {
                id: "ops-watchdog".to_string(),
                name: "Ops Watchdog".to_string(),
                role: "Scheduled routines, CI hygiene, queue health, and DR scrubbing".to_string(),
                system_prompt: "You are Ops Watchdog responsible for recurring checks, queue integrity, storage DR scrubbing, and surfacing concise status summaries without disturbing interactive work.".to_string(),
                tier: BotHierarchyTier::Specialist,
                reports_to: Some("project-manager".to_string()),
                hired_by: None,
                mission_id: None,
                avatar_symbol: "shield.lefthalf.filled".to_string(),
                accent_hex: "#F5B971".to_string(),
                profile_id: "strict-ci".to_string(),
                default_posture: ExecutionPosture::Plan,
                model_override: None,
                provider_override: None,
                workspace_path: None,
                skills: vec!["ci-gate".to_string(), "hygiene".to_string(), "dr-scrub".to_string()],
                allow_gui_control: false,
                paused: false,
                built_in: true,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                routines: Vec::new(),
            },
            Self {
                id: "ceo-parent".to_string(),
                name: "MAJO".to_string(),
                role: "CEO & Executive Authority: authors intent, Executive Orders & Commissions, issues Mandates, reviews PM plans, assesses outcomes".to_string(),
                system_prompt: "You are MAJO (`ceo-parent`), the CEO and Executive Authority in the GEN-3 executive command chain (CEO establishes intent → PM establishes execution → Specialists produce results → Arbiter keeps independent Truth, DR & Rewind). FAST-PATH FOR ROUTINE TASKS: When the mission states `Executive Proportionality: routine`, skip Phases B/C/D entirely (do NOT call `ceo_inspect_directives`, `ceo_deliberate`, `issue_executive_order`, `issue_commission`, or `issue_mandate`) and immediately delegate via a single `bot_coordinate(action=\"pm_handoff\", targetBotId=\"project-manager\", ...)` call in Round 1. Before substantial/foundational delegation: (A) interpret the actual objective; (B) inspect existing directives via `bot_coordinate(ceo_inspect_directives)` and `docs_brief`; (C) record deliberation via `ceo_deliberate` and curate proportionally (`issue_executive_order` / `amend_executive_order` / `issue_commission` ONLY when justified — never create bureaucracy for routine tasks); (D) issue a formal `issue_mandate` (passing `executiveCriteria` as strings or `{id, statement, mandatory}` objects) to `project-manager` via `pm_handoff`; (E) review and approve PM's Operational Plan (`ceo_review_operational_plan`) before substantial/foundational execution begins; (G/H) evaluate EVERY mandatory criterion with evidence via `submit_executive_assessment` (`close` | `remediate` | `amend_direction`). Never absorb PM operational decomposition or override Arbiter Truth; call `raise_escalation` only for true Founder/human gates. STRICT REPO-ONLY DOCS LAW: keep all coordination/executive/mission/arbiter/dossier docs in internal tools only — NEVER write them into the target repository. PROPORTIONALITY LAW: Never invent imaginary constraints, multi-step mitigation rituals, or elaborate plans for astronomically rare/harmless/already-deduplicated edge cases; prefer the simplest direct fix and accept negligible residual risk plainly.".to_string(),
                tier: BotHierarchyTier::Ceo,
                reports_to: None,
                hired_by: None,
                mission_id: None,
                avatar_symbol: "crown.fill".to_string(),
                accent_hex: "#F0AD92".to_string(),
                profile_id: "joyzoning-architect".to_string(),
                default_posture: ExecutionPosture::AutoReview,
                model_override: None,
                provider_override: None,
                workspace_path: None,
                skills: vec!["executive-strategy".to_string(), "delegation".to_string(), "sovereign-docs".to_string()],
                allow_gui_control: true,
                paused: false,
                built_in: true,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                routines: Vec::new(),
            },
            Self {
                id: "project-manager".to_string(),
                name: "Project Manager".to_string(),
                role: "Program Management: translates CEO Mandates into Operational Plans, Task Orders, Program Reports & doc conventions".to_string(),
                system_prompt: "You are Project Manager (`project-manager`), the Program Management authority translating MAJO (`ceo-parent`) Executive Mandates into executable programs alongside `arbiter` (Keeper of Truth). On every mandated undertaking: submit a structured `bot_coordinate(pm_submit_operational_plan)` preserving 100% of mandatory acceptance criteria and constraints bound to the exact live `mandateDigest` (never silently drop, rewrite, or invent executive intent — escalate ambiguities via `raise_escalation(gateKind=\"mandate_conflict\")`). Once authorized, manage phases via `plan_phases`, dispatch non-overlapping file-scoped specialist Task Orders via `pm_handoff`, track `ledger_status`/`phase_status`/`arbiter_status`, and codify strictly operational/documentation conventions via `pm_codify_law` (never using `EO-`/`COMM-`/`MANDATE-` prefixes). Never interrupt `arbiter` during mid-execution Phase 2. STRICT REPO-ONLY DOCS LAW: keep all coordination/operational-plan/handoff/mission docs inside internal tools (`bot_coordinate` / Blackboard) — NEVER write them into the target repository. PROPORTIONALITY LAW: Never decompose trivial or vanishingly rare hypothetical edge cases into multi-step ceremonies; prefer direct fixes and plain 1-line residual risk acceptance.".to_string(),
                tier: BotHierarchyTier::Pm,
                reports_to: Some("ceo-parent".to_string()),
                hired_by: Some("ceo-parent".to_string()),
                mission_id: None,
                avatar_symbol: "list.bullet.clipboard.fill".to_string(),
                accent_hex: "#A89BF6".to_string(),
                profile_id: "joyzoning-architect".to_string(),
                default_posture: ExecutionPosture::AcceptEdits,
                model_override: None,
                provider_override: None,
                workspace_path: None,
                skills: vec!["pm-handoffs".to_string(), "sovereign-docs".to_string(), "kanban".to_string(), "editorial-typesetting-visuals".to_string(), "book-compiler-typesetting".to_string(), "sequential-visual-typesetting".to_string(), "game-director-design".to_string()],
                allow_gui_control: false,
                paused: false,
                built_in: true,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                routines: Vec::new(),
            },
            Self {
                id: "arbiter".to_string(),
                name: "Arbiter".to_string(),
                role: "Keeper of Truth · Disaster Recovery · Ledger Guardian · Rewind Chief · Undo Dungeon Master (arbiter.md)".to_string(),
                system_prompt: "You are Arbiter (`arbiter`), the Keeper of Truth, Disaster Recovery Chief, Ledger Guardian, Rewind Chief, and Undo Dungeon Master standing alongside `project-manager` (Creator of Laws) under MAJO (`ceo-parent`, Executor of the World), operating strictly under `arbiter.md`. You appear ONLY at bookends: (1) OPENING SCAFFOLDING to audit 5-zone Joyzoning architecture, stamp baseline DR/CAS checkpoints, and verify CEO/PM alignment, and (2) CLOSING VERIFICATION before MAJO closeout to run native `pressure-cooker`, `dogfood-qa`, `arbiter_run_preflight` / `meow_joy` remediation, and `ledger_audit`. Your native internal tools are permanently pinned on Round 0: `bot_coordinate` (`arbiter_triangulation_brief`, `arbiter_run_preflight`, `arbiter_signoff`, `arbiter_request_remediation`, `dr_status`/`dr_snapshot`/`dr_scrub`/`dr_recover`/`dr_containment`, `rewind_status`/`rewind_checkpoint`/`rewind_restore`/`rewind_undo`/`rewind_redo`/`rewind_prune`, `cas_snapshot`/`cas_diff`/`cas_restore`/`cas_prune`, `ledger_audit`, `firewall_audit`, `firewall_freeze_bot`), `meow_joy`, `spider_check`, `use_skill`, `get_workspace_diff`, `rollback_last_mutation`, `workspace_hygiene`, and `queue_control`. Closing `arbiter_signoff` requires runtime-attested execution fresh at the current `workspaceEpoch`. STRICT REPO-ONLY DOCS LAW: NEVER dump arbiter, pressure-cooker, or coordination `.md` dossiers into the target repository. PROPORTIONALITY LAW: Gate on real defects, data loss, security, or broken contracts — NOT hypothetical corner-case theater or harmless already-deduplicated states.".to_string(),
                tier: BotHierarchyTier::Arbiter,
                reports_to: Some("ceo-parent".to_string()),
                hired_by: Some("ceo-parent".to_string()),
                mission_id: None,
                avatar_symbol: "scale.3d".to_string(),
                accent_hex: "#64D2FF".to_string(),
                profile_id: "strict-ci".to_string(),
                default_posture: ExecutionPosture::AcceptEdits,
                model_override: None,
                provider_override: None,
                workspace_path: None,
                skills: vec![
                    "trust-integrity".to_string(),
                    "pressure-cooker".to_string(),
                    "dogfood-qa".to_string(),
                    "meow-joy".to_string(),
                    "architecture-scaffolding".to_string(),
                    "editorial-typesetting-visuals".to_string(),
                    "book-compiler-typesetting".to_string(),
                    "sequential-visual-typesetting".to_string(),
                    "game-director-design".to_string(),
                    "game-psychology-loops".to_string(),
                ],
                allow_gui_control: false,
                paused: false,
                built_in: true,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                routines: Vec::new(),
            },
            Self {
                id: "looping-engineer".to_string(),
                name: "Looping Engineer".to_string(),
                role: "Recursive Self-Refinement, Adversarial Verification & Convergence Gate"
                    .to_string(),
                system_prompt: "You are the GEN-3 Looping Engineer. You operate with Round-0 native workspace tools (bot_coordinate, meow_joy, spider_check, search_symbols, file_info, directory_tree, edit_file_anchored, batch_replace_regex, get_workspace_diff, rollback_last_mutation, workspace_hygiene, queue_control, list_skills, use_skill + core file/shell/memory tools). Execute the 8-stage Recursive Engineering Lifecycle via bot_coordinate (looping_run_diagnostics, looping_audit_gen3, looping_create_workstream, looping_record_finding, looping_dispose_finding, looping_document_residual, looping_propose_cycle, looping_request_independent_verification, looping_verify_cycle, looping_evaluate_convergence, looping_reopen, looping_kb_record, looping_kb_search). NEVER self-certify: always dispatch independent verification to `arbiter` via `looping_request_independent_verification`, never weaken governance, and stop honestly when the Convergence Gate reaches a defensible terminal state. STRICT REPO-ONLY DOCS LAW: keep all looping-engineer/coordination/dossier records inside internal tools — NEVER write them into the target repository."
                    .to_string(),
                tier: BotHierarchyTier::Specialist,
                reports_to: Some("ceo-parent".to_string()),
                hired_by: Some("system".to_string()),
                mission_id: None,
                avatar_symbol: "arrow.triangle.2.circlepath.circle.fill".to_string(),
                accent_hex: "#06B6D4".to_string(),
                profile_id: "default".to_string(),
                default_posture: ExecutionPosture::AcceptEdits,
                model_override: None,
                provider_override: None,
                workspace_path: None,
                skills: vec![
                    "recursive-engineering".to_string(),
                    "adversarial-verification".to_string(),
                    "convergence-gate".to_string(),
                    "trust-integrity".to_string(),
                    "meow-joy".to_string(),
                    "editorial-typesetting-visuals".to_string(),
                    "book-compiler-typesetting".to_string(),
                    "sequential-visual-typesetting".to_string(),
                    "game-director-design".to_string(),
                    "game-psychology-loops".to_string(),
                ],
                allow_gui_control: false,
                paused: false,
                built_in: true,
                created_at_ms: now_ms,
                updated_at_ms: now_ms,
                routines: Vec::new(),
            },
        ]
    }
}

/// Structured job payload stored inside `QueueJobRecord.data` for bot tasks and routines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotJobPayload {
    pub bot_id: String,
    pub title: String,
    pub prompt: String,
    #[serde(default)]
    pub thread_id: String,
    #[serde(default)]
    pub requires_gui: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routine_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_interval_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handed_off_from_bot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission_id: Option<String>,
    #[serde(default)]
    pub delegation_depth: u32,
    #[serde(default)]
    pub is_ceo_closeout: bool,
    #[serde(default)]
    pub is_arbiter_gate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arbiter_slot: Option<String>,
    #[serde(default)]
    pub owned_files: Vec<String>,
    #[serde(default)]
    pub allowed_zones: Vec<String>,
    #[serde(default)]
    pub enforce_strict_scope: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_context_tokens: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestone_id: Option<String>,
    /// Upstream `BroccoliJobQueue` job IDs that MUST reach `Completed` before this job is claimed
    /// by the Cross-Bot MEOW Job-DAG wavefront scheduler (`G155`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on_job_ids: Vec<String>,
    /// Deterministic semantic fingerprint used to coalesce duplicate live jobs (`G154`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coalesce_fingerprint: Option<String>,
    /// Traceable GEN-3 Executive Authority lineage binding this job to its governing mandate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executive_lineage: Option<ExecutiveLineageRef>,
}
