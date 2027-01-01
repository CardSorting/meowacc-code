// [LAYER: PLUMBING]
//! Zero-allocation static 28-Genre Game Architecture Factory (`GameGenreFactory`) + fast O(1)
//! keyword/alias search for high-throughput MCP & multi-bot game production. Zero I/O.

use serde_json::{json, Value};

/// Contract implemented by every canonical game genre profile.
pub trait GameGenreProfile: Send + Sync {
    fn genre_id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn micro_loop_sec(&self) -> (u32, u32);
    fn meso_loop_min(&self) -> (u32, u32);
    fn macro_loop_hr(&self) -> (u32, u32);
    fn target_fps(&self) -> u32;
    fn requires_realtime_feel(&self) -> bool;
    fn requires_economy_sinks(&self) -> bool;
    fn ideal_sink_faucet_ratio(&self) -> (f64, f64);
    fn primary_mda(&self) -> &'static [&'static str];
    fn primary_sdt(&self) -> &'static str;
    fn exemplars(&self) -> &'static str;
    fn loop_guide(&self) -> &'static str;
    fn ergonomics_guide(&self) -> &'static str;

    fn descriptor_json(&self) -> Value {
        let (mi_lo, mi_hi) = self.micro_loop_sec();
        let (me_lo, me_hi) = self.meso_loop_min();
        let (ma_lo, ma_hi) = self.macro_loop_hr();
        let (s_lo, s_hi) = self.ideal_sink_faucet_ratio();
        json!({
            "genre": self.genre_id(),
            "displayName": self.display_name(),
            "loopCadence": {
                "microSeconds": [mi_lo, mi_hi],
                "mesoMinutes": [me_lo, me_hi],
                "macroHours": [ma_lo, ma_hi],
            },
            "targetFps": self.target_fps(),
            "requiresRealtimeFeel": self.requires_realtime_feel(),
            "requiresEconomySinks": self.requires_economy_sinks(),
            "idealSinkToFaucetRatio": [s_lo, s_hi],
            "primaryMdaAesthetics": self.primary_mda(),
            "primarySdtNeed": self.primary_sdt(),
            "industryExemplars": self.exemplars(),
            "loopArchitectureGuide": self.loop_guide(),
            "ergonomicsAndNavigationGuide": self.ergonomics_guide(),
        })
    }

    fn compact_json(&self) -> Value {
        json!({
            "genre": self.genre_id(),
            "displayName": self.display_name(),
            "targetFps": self.target_fps(),
            "primaryMda": self.primary_mda(),
            "exemplars": self.exemplars(),
        })
    }
}

/// Static zero-allocation genre specification backing all 28 canonical game genres.
#[derive(Debug, Clone, Copy)]
pub struct GameGenreSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub micro_s: (u32, u32),
    pub meso_m: (u32, u32),
    pub macro_h: (u32, u32),
    pub fps: u32,
    pub realtime_feel: bool,
    pub economy_sinks: bool,
    pub sink_ratio: (f64, f64),
    pub mda: &'static [&'static str],
    pub sdt: &'static str,
    pub aliases: &'static [&'static str],
    pub exemplars: &'static str,
    pub loop_guide: &'static str,
    pub ergo_guide: &'static str,
}

impl GameGenreProfile for GameGenreSpec {
    fn genre_id(&self) -> &'static str { self.id }
    fn display_name(&self) -> &'static str { self.name }
    fn micro_loop_sec(&self) -> (u32, u32) { self.micro_s }
    fn meso_loop_min(&self) -> (u32, u32) { self.meso_m }
    fn macro_loop_hr(&self) -> (u32, u32) { self.macro_h }
    fn target_fps(&self) -> u32 { self.fps }
    fn requires_realtime_feel(&self) -> bool { self.realtime_feel }
    fn requires_economy_sinks(&self) -> bool { self.economy_sinks }
    fn ideal_sink_faucet_ratio(&self) -> (f64, f64) { self.sink_ratio }
    fn primary_mda(&self) -> &'static [&'static str] { self.mda }
    fn primary_sdt(&self) -> &'static str { self.sdt }
    fn exemplars(&self) -> &'static str { self.exemplars }
    fn loop_guide(&self) -> &'static str { self.loop_guide }
    fn ergonomics_guide(&self) -> &'static str { self.ergo_guide }
}

macro_rules! game_genre {
    ($id:expr, $name:expr, $mi:expr, $me:expr, $ma:expr, $fps:expr, ($rt:expr, $ec:expr), $sr:expr, $mda:expr, $sdt:expr, $al:expr, $ex:expr, $lg:expr, $eg:expr) => {
        GameGenreSpec {
            id: $id, name: $name, micro_s: $mi, meso_m: $me, macro_h: $ma, fps: $fps,
            realtime_feel: $rt, economy_sinks: $ec, sink_ratio: $sr, mda: $mda, sdt: $sdt,
            aliases: $al, exemplars: $ex, loop_guide: $lg, ergo_guide: $eg,
        }
    };
}

pub static GAME_GENRE_SPECS: &[GameGenreSpec] = &[
    game_genre!("roguelike_action", "Action Roguelike / Roguelite", (10, 35), (15, 35), (10, 80), 60, (true, true), (0.75, 1.05), &["challenge", "discovery", "sensation"], "competence", &["roguelike", "roguelite", "action roguelike", "hades", "dead cells"], "Hades, Dead Cells, Risk of Rain 2", "Room clear -> Boon synergy choice -> Boss gate -> Hub meta-progression with narrative/dialogue reward on death.", "Instant 1-click run restart, clear boon rarity/synergy tooltips, colorblind-safe AoE telegraphs, zero dead-end upgrade menus."),
    game_genre!("roguelike_deckbuilder", "Roguelike Deckbuilder", (15, 45), (20, 45), (15, 150), 60, (false, true), (0.80, 1.10), &["challenge", "discovery", "expression"], "autonomy", &["deckbuilder", "card roguelike", "slay the spire", "balatro", "monster train"], "Slay the Spire, Balatro, Monster Train", "Draw & enemy intent read -> Energy/combo play -> Draft/skip/remove card -> Act path risk-reward -> Ascension meta.", "Exact enemy intent icons above heads, hover-preview damage math, instant deck/discard peek, undo-free clear end-turn guard."),
    game_genre!("precision_platformer", "Precision Platformer", (3, 18), (4, 12), (6, 30), 60, (true, false), (0.0, 1.0), &["sensation", "challenge", "expression"], "competence", &["platformer", "precision platformer", "celeste", "super meat boy", "mario"], "Celeste, Super Mario 3D World, Super Meat Boy", "Read room geometry -> Dash/jump execution -> Instant sub-400ms respawn -> Kishōtenketsu mechanic twist -> Optional berry mastery.", "Mandatory 80-120ms coyote time, 100-150ms jump buffer, corner-correction, Assist Mode sliders, silhouette readability."),
    game_genre!("metroidvania", "Metroidvania & Ability-Gated Exploration", (8, 30), (10, 25), (12, 50), 60, (true, true), (0.65, 1.0), &["discovery", "challenge", "fantasy"], "autonomy", &["metroidvania", "hollow knight", "ori", "metroid", "castlevania"], "Hollow Knight, Metroid Dread, Ori", "Traverse & combat -> Spot locked traversal gate -> Unlock movement ability -> Backtrack shortcut loop -> Biome boss.", "Auto-updating fog-of-war minimap with custom map pins, clear visual gate language, bench/fast-travel proximity pacing."),
    game_genre!("soulslike_action_rpg", "Soulslike Action RPG", (8, 30), (12, 30), (25, 100), 60, (true, true), (0.70, 1.05), &["challenge", "fantasy", "discovery"], "competence", &["soulslike", "souls", "elden ring", "dark souls", "sekiro"], "Elden Ring, Sekiro, Lies of P", "Read telegraph -> Commit stamina/parry -> Punish window -> Bonfire risk-reward currency bank -> Shortcut loop.", "Crisp animation startup/active/recovery frames, fair input queue (never double-roll trap), lock-on clarity, diegetic stamina bar."),
    game_genre!("arpg_loot", "Isometric Action RPG / Loot Crawler", (5, 25), (10, 25), (30, 300), 60, (true, true), (0.80, 1.10), &["sensation", "expression", "challenge"], "autonomy", &["arpg", "diablo", "path of exile", "loot", "hack and slash"], "Path of Exile, Diablo IV, Last Epoch", "Pack clear -> Loot drop dopamine spike -> Build/craft affix optimization -> Endgame map/rift tier climb.", "Built-in loot filter, stat-delta compare tooltips, 1-click stash affinity/sort, legible ground telegraph contrast."),
    game_genre!("tactical_turn_based", "Tactical Turn-Based Strategy", (20, 60), (15, 40), (20, 100), 60, (false, true), (0.75, 1.05), &["challenge", "expression", "narrative"], "competence", &["tactics", "turn based", "xcom", "into the breach", "fire emblem"], "Into the Breach, XCOM 2, Fire Emblem", "Inspect deterministic preview -> Position/flank/combo -> Enemy counter-turn -> Squad progression & permadeath/injury layer.", "Deterministic hit/push preview lines, clear movement/attack tile borders, undo-move before commit, fast enemy-turn toggle."),
    game_genre!("survival_crafting", "Survival & Base-Building Sandbox", (15, 45), (15, 35), (25, 200), 60, (true, true), (0.85, 1.15), &["discovery", "expression", "challenge"], "autonomy", &["survival", "crafting", "valheim", "subnautica", "terraria", "minecraft"], "Subnautica, Valheim, Terraria", "Gather resource -> Craft tier tool -> Expand shelter/logistics -> Push deeper biome -> Boss/tech tier unlock.", "Craft-from-nearby-chests, clear recipe pin tracker on HUD, non-punitive hunger/comfort buff framing (Valheim rest bonus)."),
    game_genre!("automation_factory", "Automation & Logistics Factory Sim", (15, 60), (20, 50), (40, 500), 60, (false, true), (0.90, 1.10), &["challenge", "expression", "discovery"], "competence", &["automation", "factory", "factorio", "satisfactory", "dyson sphere"], "Factorio, Satisfactory, Shapez 2", "Diagnose throughput bottleneck -> Design modular blueprint -> Scale power/logistics -> Unlock next science pack.", "Copy/paste blueprints, rate-calculator overlay, drag-to-build snapping, zero-friction deconstruct/undo."),
    game_genre!("cozy_life_sim", "Cozy Life & Farming Sim", (15, 60), (12, 20), (30, 150), 60, (false, true), (0.65, 0.95), &["submission", "expression", "fellowship"], "relatedness", &["cozy", "farming", "life sim", "stardew", "animal crossing"], "Stardew Valley, Animal Crossing, Dave the Diver", "Morning chores -> Choose daily focus (crop/mine/social) -> Evening ship/sell -> Seasonal festival & town restoration.", "Warm low-stress day clock, clear calendar/gift memory UI, zero hard fail-states, tactile harvest pop & audio chime."),
    game_genre!("fps_arena_movement", "Movement / Arena FPS", (3, 15), (8, 18), (10, 100), 120, (true, false), (0.0, 1.0), &["sensation", "challenge", "expression"], "competence", &["fps", "shooter", "boomer shooter", "ultrakill", "doom", "apex"], "DOOM Eternal, ULTRAKILL, Titanfall 2", "Target priority -> Movement tech & weapon swap -> Resource refill via aggressive play (push-forward combat) -> Rank/wave mastery.", "Raw mouse input, FOV slider (80-110), crisp hitmarkers + directional damage arcs, audio-cued ammo/cooldown thresholds."),
    game_genre!("extraction_shooter", "Extraction Shooter / Risk-Reward Raid", (10, 40), (15, 35), (25, 250), 60, (true, true), (0.85, 1.15), &["challenge", "discovery", "fellowship"], "autonomy", &["extraction", "tarkov", "hunt showdown", "raid"], "Hunt: Showdown, Escape from Tarkov, Deep Rock Galactic", "Loadout wager -> Raid recon & objective -> PvPvE tension -> Extract or lose gear -> Hideout/trader meta economy.", "Fast re-gear presets, crisp compass/extract timers, transparent gear-loss vs. insurance rules, zero pay-to-win ammo."),
    game_genre!("fighting_game", "Competitive Fighting Game", (2, 10), (3, 8), (15, 500), 60, (true, false), (0.0, 1.0), &["challenge", "sensation", "expression"], "competence", &["fighting", "fgc", "street fighter", "guilty gear", "tekken"], "Street Fighter 6, Guilty Gear Strive", "Footsies neutral -> Whiff punish / mixup -> Combo conversion & meter spend -> Round adaptation -> Ranked mastery.", "Rollback netcode, frame-data bar in training mode, modern/classic control onboarding, unmistakable hitstop/block sparks."),
    game_genre!("puzzle_thinky", "Logic & Thinky Puzzle Game", (10, 45), (5, 20), (4, 25), 60, (false, false), (0.0, 1.0), &["discovery", "challenge", "submission"], "competence", &["puzzle", "thinky", "portal", "baba is you", "witness", "tetris"], "Portal, Baba Is You, The Witness, Tetris Effect", "Observe minimal ruleset -> Form mental hypothesis -> Test -> 'Aha!' rule synthesis -> Kishōtenketsu mechanic twist.", "Instant 1-key Undo and Reset, zero pixel-hunting, pure visual rule teaching without text-wall tutorials."),
    game_genre!("survival_horror", "Survival Horror", (10, 40), (15, 30), (8, 25), 60, (true, true), (0.85, 1.20), &["sensation", "narrative", "challenge"], "competence", &["horror", "survival horror", "resident evil", "signalis", "alien isolation"], "Resident Evil 2 Remake, Signalis, Alien: Isolation", "Scout tight corridor -> Ammo/flee triage -> Puzzle key retrieval -> Safe-room tension release (save/stash).", "Diegetic inventory/health cues, readable map room-cleared coloring (RE2 red->blue), audio spatialization, fear/release pacing."),
    game_genre!("narrative_adventure", "Narrative Adventure & Interactive Fiction", (15, 60), (15, 30), (6, 30), 60, (false, false), (0.0, 1.0), &["narrative", "fantasy", "discovery"], "relatedness", &["narrative", "visual novel", "adventure", "disco elysium", "outer wilds", "detective"], "Disco Elysium, Outer Wilds, Obra Dinn", "Explore/converse -> Uncover clue/perspective -> Make value-laden choice -> Witness systemic world/character consequence.", "Scannable dialogue log, clue/rumor mind-map (Outer Wilds ship log), readable serif/sans sizing, rewind/chapter select."),
    game_genre!("bullet_heaven_survivors", "Bullet Heaven / Reverse Bullet-Hell", (5, 15), (15, 30), (10, 80), 60, (true, true), (0.70, 1.05), &["sensation", "expression", "submission"], "competence", &["bullet heaven", "vampire survivors", "brotato", "horde survival"], "Vampire Survivors, Brotato, Holocure", "Kite horde -> Magnetize XP gems -> Level-up weapon evolution choice -> Power fantasy crescendo -> Meta unlocks.", "1-hand WASD/stick accessibility, clear weapon evolution chart in pause menu, visual-effects opacity slider for late-game readability."),
    game_genre!("rts_strategy", "Real-Time Strategy (RTS)", (5, 25), (15, 40), (20, 300), 60, (true, true), (0.85, 1.10), &["challenge", "expression", "fantasy"], "competence", &["rts", "starcraft", "age of empires", "real time strategy"], "StarCraft II, Age of Empires IV, Beyond All Reason", "Macro economy cycle -> Scout opponent tech -> Micro army engagement -> Map control & expansion.", "Responsive control groups, idle-worker hotkey, clear unit silhouette/counter triangles, minimal-latency command queuing."),
    game_genre!("grand_strategy_4x", "4X & Grand Strategy", (20, 90), (30, 90), (40, 500), 60, (false, true), (0.80, 1.05), &["expression", "discovery", "challenge"], "autonomy", &["4x", "grand strategy", "civilization", "stellaris", "crusader kings"], "Civilization VI, Stellaris, Crusader Kings III", "eXplore -> eXpand -> eXploit -> eXterminate/Diplomacy -> Era pivot -> 'One More Turn' Zeigarnik queue.", "Nested hyperlink tooltips (CK3/Civ style), turn-blocker notification stack, lens map modes, clear victory tracker."),
    game_genre!("immersive_sim", "Immersive Sim & Systemic Sandbox", (15, 45), (15, 35), (15, 50), 60, (true, true), (0.70, 1.0), &["discovery", "expression", "fantasy"], "autonomy", &["immersive sim", "deus ex", "dishonored", "prey", "zelda totk"], "Dishonored 2, Prey (2017), Zelda: TotK", "Survey systemic space -> Combine orthogonal tools (physics/stealth/hack) -> Improvise solution -> Adapt to emergent fallout.", "Consistent systemic affordances (wood burns, water conducts), quick-save/load, diegetic sightlines & sound meters."),
    game_genre!("rhythm_music", "Rhythm & Music Action", (2, 10), (3, 6), (8, 100), 120, (true, false), (0.0, 1.0), &["sensation", "challenge", "expression"], "competence", &["rhythm", "music", "hi-fi rush", "crypt of the necrodancer", "osu"], "Hi-Fi Rush, Beat Saber, Rhythm Heaven", "Lock onto audio beat -> Hit/parry on timing window -> Multiplier flow state -> Stage rank S+ mastery.", "Audio/visual latency calibration wizard, unmistakable beat-pulse HUD, generous visual telegraph, instant song retry."),
    game_genre!("moba_team_arena", "MOBA / Hero Team Arena", (8, 30), (20, 40), (30, 1000), 60, (true, true), (0.85, 1.05), &["challenge", "fellowship", "expression"], "relatedness", &["moba", "league", "dota", "deadlock", "hero shooter"], "League of Legends, Dota 2, Deadlock", "Lane CS/poke trade -> Objective contest -> Item spike & teamfight -> Base siege -> Ranked/champion mastery.", "Smart ping wheel (zero-voice coordination), clear ability range indicators, death recap breakdown, mute/safety controls."),
    game_genre!("battle_royale", "Battle Royale", (10, 35), (15, 25), (20, 300), 60, (true, false), (0.0, 1.0), &["challenge", "fellowship", "sensation"], "relatedness", &["battle royale", "fortnite", "apex legends", "pubg"], "Apex Legends, Fortnite", "Drop location gamble -> Rapid loot escalation -> Ring rotation -> High-stakes final circle -> Instant re-queue.", "Contextual 1-button ping system (Apex standard), auto-equip better attachments, clear zone timer & squad health."),
    game_genre!("gacha_liveops_rpg", "Live-Ops / Squad Collection RPG", (15, 45), (10, 25), (30, 500), 60, (false, true), (0.85, 1.15), &["fantasy", "expression", "discovery"], "autonomy", &["gacha", "liveops", "live ops", "squad rpg", "genshin", "honkai"], "Honkai: Star Rail, Arknights, Genshin Impact", "Daily quick loop -> Elemental/role squad synergy -> Story/event arc -> Transparent pity roster growth.", "Mandatory published drop-rates & hard pity counter, respect player time (sweep/auto-clear), zero pay-to-win walls."),
    game_genre!("idle_incremental", "Idle & Incremental Systems", (5, 20), (5, 20), (10, 200), 60, (false, true), (0.75, 1.05), &["submission", "discovery", "expression"], "competence", &["idle", "incremental", "clicker", "cookie clicker", "universal paperclips"], "Universal Paperclips, Cookie Clicker, Melvor Idle", "Click/produce -> Buy exponent generator -> Unlock automation layer -> Prestige reset multiplier -> Paradigm shift.", "Scientific/readable number notation, clear ROI/payback display, offline progress cap summary, zero ad-wall extortion."),
    game_genre!("racing_sim_arcade", "Arcade & Sim Racing", (3, 12), (4, 10), (15, 200), 120, (true, true), (0.70, 1.0), &["sensation", "challenge", "expression"], "competence", &["racing", "driving", "mario kart", "forza", "trackmania"], "Mario Kart 8, Trackmania, Forza Horizon", "Apex read -> Brake/drift/boost -> Corner exit speed carry -> Lap delta ghost chase -> Track mastery.", "Speed-reactive FOV & audio pitch, optional racing-line assist, instant checkpoint/lap reset, split-delta HUD."),
    game_genre!("tabletop_card_battler", "Tabletop Board & Card Game", (15, 60), (20, 60), (5, 100), 30, (false, true), (0.75, 1.10), &["fellowship", "challenge", "expression"], "relatedness", &["tabletop", "board game", "card game", "tcg", "wingspan", "root", "magic"], "Wingspan, Root, Magic: The Gathering, Terraforming Mars", "Upkeep/draw -> Tight action economy choice -> Player interaction/blocking -> Engine payoff -> Clear victory trigger.", "Iconography-first player boards, quick-reference turn-order cards, <10 min teach time, zero runaway-leader stalemates."),
    game_genre!("party_social_deduction", "Party & Social Deduction", (10, 30), (8, 18), (5, 80), 60, (false, false), (0.0, 1.0), &["fellowship", "narrative", "sensation"], "relatedness", &["party", "social deduction", "among us", "jackbox", "overcooked"], "Among Us, Overcooked, Jackbox Party Pack", "Fast task/chaos micro-play -> Social observation -> Hilarious accusation/vote climax -> Instant rematch.", "Drop-in lobby codes, <60s rule comprehension, dead-player engagement tasks, accessibility color+shape+name tags."),
];

/// Zero-allocation Factory resolving explicit, inferred, or queried `GameGenreSpec` profiles.
pub struct GameGenreFactory;

impl GameGenreFactory {
    pub fn from_slug(raw: &str) -> Option<&'static GameGenreSpec> {
        let needle = raw.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return None;
        }
        GAME_GENRE_SPECS
            .iter()
            .find(|s| s.id == needle || s.aliases.iter().any(|a| *a == needle))
    }

    /// Infers the best genre profile from explicit override or `GameDesignBible` JSON signals.
    pub fn resolve(explicit: Option<&str>, gdd: &Value) -> &'static GameGenreSpec {
        if let Some(slug) = explicit.filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("auto")) {
            if let Some(prof) = Self::from_slug(slug) {
                return prof;
            }
        }
        for ptr in ["/meta/genre", "/metadata/genre", "/genre", "/highConcept/genre", "/high_concept/genre"] {
            if let Some(g) = gdd.pointer(ptr).and_then(Value::as_str) {
                if let Some(prof) = Self::from_slug(g) {
                    return prof;
                }
            }
        }
        let haystack = format!(
            "{} {} {} {}",
            gdd.pointer("/meta/title").or_else(|| gdd.get("title")).and_then(Value::as_str).unwrap_or(""),
            gdd.pointer("/highConcept/hook").or_else(|| gdd.pointer("/high_concept/hook")).and_then(Value::as_str).unwrap_or(""),
            gdd.pointer("/highConcept/genre").or_else(|| gdd.pointer("/high_concept/genre")).and_then(Value::as_str).unwrap_or(""),
            gdd.pointer("/meta/subgenre").and_then(Value::as_str).unwrap_or("")
        )
        .to_ascii_lowercase();
        for spec in GAME_GENRE_SPECS {
            if haystack.contains(spec.id) || spec.aliases.iter().any(|a| haystack.contains(a)) {
                return spec;
            }
        }
        &GAME_GENRE_SPECS[0]
    }

    pub fn list_genres_compact() -> Vec<Value> {
        GAME_GENRE_SPECS.iter().map(|s| s.compact_json()).collect()
    }

    pub fn search(query: &str, limit: usize) -> Vec<Value> {
        let q = query.trim().to_ascii_lowercase();
        let cap = limit.clamp(1, 28);
        GAME_GENRE_SPECS
            .iter()
            .filter(|s| {
                q.is_empty()
                    || s.id.contains(&q)
                    || s.name.to_ascii_lowercase().contains(&q)
                    || s.exemplars.to_ascii_lowercase().contains(&q)
                    || s.loop_guide.to_ascii_lowercase().contains(&q)
                    || s.mda.iter().any(|m| m.contains(&q))
                    || s.aliases.iter().any(|a| a.contains(&q))
            })
            .take(cap)
            .map(|s| s.descriptor_json())
            .collect()
    }
}
