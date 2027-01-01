// [LAYER: PLUMBING]
//! Interactive Game Design Bible, Psychology, Gameplay Loop & Ergonomics Concept Catalog.
//! Powers `game_director_audit(action='explain_concept')` with concise, actionable studio-grade
//! frameworks and famous exemplar case studies (Nintendo, Supergiant, Valve, FromSoftware, Riot).
//! Zero I/O, zero allocations at rest.

use serde_json::{json, Value};

#[derive(Debug, Clone, Copy)]
pub struct GameDesignConcept {
    pub id: &'static str,
    pub title: &'static str,
    pub category: &'static str,
    pub originators: &'static str,
    pub core_model: &'static str,
    pub audit_metrics: &'static str,
    pub anti_patterns: &'static str,
    pub famous_exemplars: &'static str,
    pub ergonomic_checklist: &'static [&'static str],
}

impl GameDesignConcept {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "category": self.category,
            "originators": self.originators,
            "coreModel": self.core_model,
            "auditMetrics": self.audit_metrics,
            "antiPatterns": self.anti_patterns,
            "famousExemplars": self.famous_exemplars,
            "ergonomicChecklist": self.ergonomic_checklist,
        })
    }

    pub fn compact_json(&self) -> Value {
        json!({ "id": self.id, "title": self.title, "category": self.category })
    }
}

pub static GAME_DESIGN_CONCEPTS: &[GameDesignConcept] = &[
    GameDesignConcept {
        id: "gdd_bible",
        title: "Living Game Design Document (GDD Bible) & Pillar/Anti-Pillar Discipline",
        category: "bible",
        originators: "Blizzard, Riot Games, Supergiant, Nintendo One-Page GDD",
        core_model: "A modern GDD is a living, queryable design contract—not a 200-page tomb. It anchors on a 1-sentence High Concept Razor, 3–5 Design Pillars, explicit Anti-Pillars (what the game deliberately refuses to be), Core Loops, Systems Math, 3Cs Feel, and Cuttable Scope Tiers.",
        audit_metrics: "Razor clarity, 3–5 Pillars + >=2 Anti-Pillars, Vertical Slice scope lock, zero dangling system references.",
        anti_patterns: "Kitchen-sink >6 pillars, zero Anti-Pillars (guaranteed scope creep), prose-only walls without quantitative bounds.",
        famous_exemplars: "Valve's Portal (razor: think with portals); Supergiant's Hades (pillar: death advances story); Nintendo's Mario 3D World one-page level sheets.",
        ergonomic_checklist: &[
            "Lead with a 1-sentence High Concept Razor & target fantasy",
            "Define 3–5 Core Pillars AND at least 2 explicit Anti-Pillars",
            "Separate Must-Have Vertical Slice from Should-Have and Cut-First backlog",
        ],
    },
    GameDesignConcept {
        id: "mda_framework",
        title: "MDA Framework (Mechanics -> Dynamics -> Aesthetics)",
        category: "bible",
        originators: "Robin Hunicke, Marc LeBlanc, Robert Zubek (GDC 2004)",
        core_model: "Designers author Mechanics (rules/data) which generate runtime Dynamics (emergent player behavior) which evoke Aesthetics (8 emotional responses: Sensation, Fantasy, Narrative, Challenge, Fellowship, Discovery, Expression, Submission). Players experience it in reverse: A -> D -> M.",
        audit_metrics: "Every target Aesthetic must trace back to concrete Dynamics and Mechanics; flags MDA Mismatch when rules incentivize unintended grind.",
        anti_patterns: "Designing mechanics in a vacuum; promising Discovery while rewarding repetitive optimal farming.",
        famous_exemplars: "DOOM Eternal's Glory Kill mechanic -> aggressive forward-pushing dynamic -> relentless power-fantasy Sensation; Dark Souls' bonfire -> tension-release Challenge.",
        ergonomic_checklist: &[
            "Pick 2–3 primary Aesthetics (never all 8)",
            "Map each primary Aesthetic to the exact Mechanic->Dynamic chain that creates it",
            "Audit for perverse incentives that break the intended emotional tone",
        ],
    },
    GameDesignConcept {
        id: "core_loops",
        title: "3-Tier Nested Gameplay Loops (Micro / Meso / Macro)",
        category: "loops",
        originators: "Halo '30 Seconds of Fun' (Jaime Griesemer), Raphael Koster, Tynan Sylvester",
        core_model: "Great games nest three closed feedback loops: Micro (3–45s action->feedback->micro-reward), Meso (5–35m encounter/run/day cycle with escalating stakes), and Macro (multi-hour meta-progression, mastery, narrative/world arcs).",
        audit_metrics: "Closed transition cycle per tier, explicit player action + sensory feedback + meaningful reward/risk tension, cadence aligned to genre.",
        anti_patterns: "Open-ended grind loops with no tension or closure; strong macro meta masking a boring 30-second micro-loop.",
        famous_exemplars: "Halo (shoot-grenade-melee 30s core), Hades (room clear -> boon draft -> House of Hades meta), Stardew Valley (daily chore -> seasonal goal -> town restoration).",
        ergonomic_checklist: &[
            "Verify the 30-second Micro-Loop is fun in greybox before adding meta-systems",
            "Ensure every loop step declares Action, Feedback Signal, and Risk/Reward Tension",
            "Give Meso-loops clear natural stopping points (campfires, acts, days, runs)",
        ],
    },
    GameDesignConcept {
        id: "sdt_pens",
        title: "Self-Determination Theory (SDT / PENS Intrinsic Motivation)",
        category: "psychology",
        originators: "Edward Deci, Richard Ryan, Scott Rigby (Immersyve PENS Model)",
        core_model: "Sustained player joy comes from three universal psychological needs: Autonomy (volitional choice of builds/routes/goals), Competence (clear mastery feedback & skill growth), and Relatedness (meaningful connection with players, NPCs, or world).",
        audit_metrics: "Explicit mechanical support for Autonomy, Competence, and Relatedness; guards against the Overjustification Effect where extrinsic grind undermines intrinsic play.",
        anti_patterns: "Linear corridor choices masquerading as agency; opaque failure states that destroy Competence; hollow leaderboard toxicity instead of Relatedness.",
        famous_exemplars: "Zelda: Breath of the Wild (Autonomy), Sekiro & Celeste (Competence), Hades NPC bonds & Deep Rock Galactic 'Rock and Stone!' (Relatedness).",
        ergonomic_checklist: &[
            "Give players meaningful non-trivial choices in build, route, or pace (Autonomy)",
            "Ensure failures clearly show WHY and HOW to improve next attempt (Competence)",
            "Anchor social/NPC interactions in shared expression or narrative meaning (Relatedness)",
        ],
    },
    GameDesignConcept {
        id: "flow_channel",
        title: "Csikszentmihalyi Flow Channel & Dynamic Difficulty Envelope",
        category: "psychology",
        originators: "Mihaly Csikszentmihalyi, Jenova Chen (flOw / Journey)",
        core_model: "Flow occurs in the narrow channel where perceived Challenge tracks growing player Skill. Too much challenge triggers Anxiety/Rage-Quit; too little triggers Boredom. Master pacing oscillates intensity in waves (tension -> release -> mastery peak).",
        audit_metrics: "Phase-by-phase difficulty curve analysis detecting Anxiety Spikes (jump > 3.5/10 without onboarding) and Boredom Plateaus (>= 3 flat/declining beats).",
        anti_patterns: "Flat difficulty curve; unannounced brick-wall difficulty spike; forced tutorial walls delaying first control.",
        famous_exemplars: "Left 4 Dead's AI Director (tension/relief sine wave), Resident Evil 2 safe rooms, Celeste's assist sliders & room pacing.",
        ergonomic_checklist: &[
            "Plot difficulty on a 1–10 scale across phases with deliberate breather valleys",
            "Never spike difficulty > +3.0 without a safe-space mechanic introduction first",
            "Provide opt-in mastery spikes (optional bosses/strawberries) alongside accessible main paths",
        ],
    },
    GameDesignConcept {
        id: "kishotenketsu",
        title: "Nintendo Kishōtenketsu 4-Step Level & Onboarding Cadence",
        category: "loops",
        originators: "Koichi Hayashida / Shigeru Miyamoto (Super Mario 3D World)",
        core_model: "Teach mechanics wordlessly in 4 acts: (1) Ki / Introduction in a zero-death safe space, (2) Shō / Development combining risk, (3) Ten / Twist combining two mechanics or inverting expectation, (4) Ketsu / Resolution celebratory mastery payoff.",
        audit_metrics: "Explicit 4-stage beat progression verified per onboarding chapter/level; flags text-wall tutorials.",
        anti_patterns: "Modal popup text tutorials before the player touches the controller; introducing >4 mechanics simultaneously.",
        famous_exemplars: "Super Mario 3D World (every stage), Portal test chambers, Celeste Chapters 1–7.",
        ergonomic_checklist: &[
            "Introduce every core mechanic in a safe, zero-penalty room first (Ki)",
            "Escalate with low-stakes obstacles (Shō) before adding a memorable twist (Ten)",
            "Close levels with an expressive victory payoff that tests mastery (Ketsu)",
        ],
    },
    GameDesignConcept {
        id: "machinations_economy",
        title: "Machinations Economy Architecture (Faucets, Sinks, Converters & Pacing)",
        category: "economy",
        originators: "Joris Dormans & Ernest Adams (Game Mechanics: Advanced Game Design)",
        core_model: "Model every currency/resource as a directed flow graph of Sources (faucets), Drains (sinks), Converters (crafting/upgrades), and Traders. Healthy economies maintain bounded inflation via repeatable sinks and prevent resource softlocks.",
        audit_metrics: "Sink-to-faucet coverage ratio, 30-step deterministic balance simulation, hyperinflation detection, softlock guard, time-to-first-unlock.",
        anti_patterns: "Infinite gold faucets with one-time shop sinks (late-game hyperinflation); non-renewable critical resources causing unwinnable softlocks.",
        famous_exemplars: "Path of Exile's crafting-currency sinks (Chaos/Exalted Orbs consumed on use), Slay the Spire's card-removal gold sink, Eve Online's ship destruction sink.",
        ergonomic_checklist: &[
            "Pair every repeatable currency faucet with at least one repeatable desirable sink",
            "Run `game_director_audit(action='simulate_economy')` to verify 30-step stability",
            "Guarantee a non-softlockable baseline recovery path for critical consumables",
        ],
    },
    GameDesignConcept {
        id: "three_cs_game_feel",
        title: "3Cs (Character, Camera, Controls) & Game Feel ('Juice')",
        category: "feel",
        originators: "Steve Swink (Game Feel), Jan Willem Nijman (Art of Screenshake), Ubisoft 3Cs",
        core_model: "Before content scales, nail the 3Cs: Character responsiveness, Camera framing/damping/lookahead, and Controls precision. Layer kinetic feedback ('Juice'): hitstop freeze-frames (30–80ms), input buffering (100–150ms), coyote time (80–120ms), anticipation/follow-through, audio pitch variation, and subtle recoil.",
        audit_metrics: "Explicit budgets for input buffer ms, coyote time ms, hitstop ms, telegraph window ms, camera damping, and fixed-timestep physics.",
        anti_patterns: "Frame-rate-dependent physics without delta-time; unbuffered dropped inputs; excessive screen-shake causing motion sickness without a toggle.",
        famous_exemplars: "Celeste (coyote time + corner correction), Street Fighter 6 (hitstop + block sparks), Hollow Knight (snappy zero-inertia aerial control).",
        ergonomic_checklist: &[
            "Implement input buffering (100–150ms) and coyote time (80–120ms) for action/platformers",
            "Pair every hit with crisp hitstop, audio transient, and readable telegraphing",
            "Expose screen-shake, motion-blur, and controller remapping toggles in Settings",
        ],
    },
    GameDesignConcept {
        id: "interesting_decisions",
        title: "Sid Meier's Interesting Decisions & Anti-Dominant-Strategy Choice Architecture",
        category: "loops",
        originators: "Sid Meier (Civilization), Keith Burgun",
        core_model: "A game is a series of interesting decisions—choices with genuine tradeoffs, situational context, and meaningful risk/reward where no single option dominates every situation.",
        audit_metrics: "Audits choice nodes for tradeoff presence, situational viability, and dominant-strategy collapse.",
        anti_patterns: "False choices (one strictly optimal weapon/build); blind coin-flip choices with zero player information.",
        famous_exemplars: "Slay the Spire (sometimes skipping a card is optimal), Into the Breach (save the building vs. protect the mech), Balatro (joker synergy pivots).",
        ergonomic_checklist: &[
            "Give players enough legible information to reason about risk vs. reward",
            "Ensure every major choice involves an opportunity cost or situational tradeoff",
            "Eliminate strictly dominated options or fold them into automatic QoL",
        ],
    },
    GameDesignConcept {
        id: "reinforcement_and_ethics",
        title: "Reinforcement Schedules, Octalysis & Ethical Anti-Dark-Pattern Guardrails",
        category: "psychology",
        originators: "B.F. Skinner (Schedules), Yu-kai Chou (Octalysis White/Black Hat), Celia Hodent (Gamer's Brain)",
        core_model: "Combine White-Hat intrinsic drives (Meaning, Accomplishment, Empowerment) with restrained variable rewards—while strictly banning predatory Black-Hat coercion (hidden lootbox odds, pay-to-win power walls, FOMO countdown anxiety, energy extortion, deceptive loss-aversion traps).",
        audit_metrics: "Intrinsic-to-extrinsic ratio, explicit pity/bad-luck protection, zero dark-pattern flags (hard P0 blocker in strict ethics mode).",
        anti_patterns: "Overjustification (replacing fun with chore dailies), opaque drop rates, punishing players for taking a day off.",
        famous_exemplars: "Deep Rock Galactic (free zero-FOMO battle pass archives), Balatro (pure skill/synergy joy, zero microtransactions), Hades (generous narrative progress on loss).",
        ergonomic_checklist: &[
            "Keep intrinsic gameplay loops rewarding even with zero extrinsic daily chores",
            "Publish transparent odds and hard pity counters for any RNG reward system",
            "Ban pay-to-win power walls, FOMO expiry extortion, and forced ad/energy gates",
        ],
    },
    GameDesignConcept {
        id: "zeigarnik_peak_end",
        title: "Zeigarnik Open-Loop Pull & Kahneman Peak-End Session Closure",
        category: "psychology",
        originators: "Bluma Zeigarnik, Daniel Kahneman",
        core_model: "Players remember a session by its emotional Peak and its End (Peak-End Rule), and return eagerly when one compelling, self-chosen curiosity remains open (Zeigarnik Effect)—without artificial stress or guilt.",
        audit_metrics: "Verifies deliberate session climax beats, clean save/campfire stopping points, and healthy curiosity hooks.",
        anti_patterns: "Sessions ending on tedious inventory cleanup or unfair attrition deaths; toxic 'lose your streak' guilt hooks.",
        famous_exemplars: "Outer Wilds (ship log rumor curiosity), Stardew Valley (save on sleep after selling harvest), Civilization ('Just one more turn' wonder completion).",
        ergonomic_checklist: &[
            "End meso-sessions on a satisfying payoff + clean save/rest boundary",
            "Surface 1–2 intriguing player-chosen next goals (rumor map, unlock preview)",
            "Never punish players with decay/loss penalties for logging off",
        ],
    },
    GameDesignConcept {
        id: "hud_cognitive_ergonomics",
        title: "Cognitive Load, Hick's/Miller's Law & Familiar App-Grade Navigation Ergonomics",
        category: "ergonomics",
        originators: "Celia Hodent (The Gamer's Brain), Don Norman, WCAG 2.1 / Game Accessibility Guidelines",
        core_model: "Respect working memory (Miller's 4±1 chunks) and decision latency (Hick's Law). Use progressive disclosure, diegetic/spatial feedback, consistent familiar navigation (tabbed top bar / radial wheel / keyboard+gamepad parity / instant pause-to-map), and multimodal colorblind-safe signifiers (shape + icon + sound, never color alone).",
        audit_metrics: "Tutorial mechanic burst <= 4, simultaneous HUD trackers <= 5, WCAG contrast & shape+audio redundancy, pause/remap/subtitle/audio-slider ergonomics.",
        anti_patterns: "Cluttered MMO-style HUD on turn 1; nested 5-deep modal menus; color-only enemy telegraphing; missing Pause or Mute.",
        famous_exemplars: "Dead Space (diegetic spine health), Steam Deck/Nintendo Switch crisp modal navigation, Hades/Supergiant crystal-clear icon+badge tooltips, Apex Legends 1-button ping.",
        ergonomic_checklist: &[
            "Limit active persistent HUD clusters to <= 5 glanceable elements",
            "Provide familiar instant navigation: Esc/Start Pause, M Map, Tab Inventory, R/Hold Quick-Restart",
            "Guarantee shape + motion + audio redundancy alongside color (colorblind-safe)",
        ],
    },
    GameDesignConcept {
        id: "bartle_quantic_taxonomy",
        title: "Player Motivation Profiles (Quantic Foundry 6-Cluster & Bartle Taxonomy)",
        category: "psychology",
        originators: "Richard Bartle (1996), Nick Yee / Quantic Foundry (12 Motivations / 6 Clusters)",
        core_model: "Design consciously for target player motivation clusters: Action (Destruction/Excitement), Social (Competition/Community), Mastery (Challenge/Strategy), Achievement (Completion/Power), Immersion (Fantasy/Story), Creativity (Design/Discovery).",
        audit_metrics: "Verifies declared target player archetypes align with core mechanics and genre pillars.",
        anti_patterns: "Trying to please every player type simultaneously (diluted identity); forcing PvP competition on pure Immersion/Cozy players.",
        famous_exemplars: "Factorio (Mastery + Creativity), Stardew Valley (Immersion + Achievement + Creativity), Street Fighter 6 (Mastery + Social Competition).",
        ergonomic_checklist: &[
            "Select 1 primary and 1–2 secondary Quantic Foundry motivation clusters",
            "Verify every core system directly serves those clusters without alienating them",
            "Provide opt-in side activities rather than mandatory cross-cluster chores",
        ],
    },
    GameDesignConcept {
        id: "vertical_slice_gates",
        title: "Production Stage Gates (Greybox -> First Playable -> Vertical Slice -> Gold)",
        category: "bible",
        originators: "AAA & Indie Production Standards (Insomniac, Supergiant, Valve Playtesting)",
        core_model: "De-risk fun early: prove the 30-second loop in ugly Greybox BEFORE art production, lock full representative quality in a 10–15 minute Vertical Slice, validate with blind playtests, and maintain explicit Cut-First scope buffers.",
        audit_metrics: "Milestone readiness gate calculation (`CONCEPT` -> `GREYBOX_READY` -> `VERTICAL_SLICE_READY` -> `PLAYTEST_READY` -> `GOLD_SHIP_READY`), Cuttable Scope Tiers.",
        anti_patterns: "Building 40 hours of art before validating core controls; zero cut-list leading to crunch or unfinished endings.",
        famous_exemplars: "Valve's weekly blind playtest cabal; Supergiant's Early Access vertical-slice iteration on Hades & Hades II.",
        ergonomic_checklist: &[
            "Validate core loop & 3Cs in playable Greybox before scaling content",
            "Define explicit quantitative exit criteria for Vertical Slice & Playtest gates",
            "Maintain a ranked Cut-First list so core quality is never compromised",
        ],
    },
    GameDesignConcept {
        id: "ftue_first_60_seconds",
        title: "FTUE First-60-Seconds Time-To-Fun & Zero-Friction Onboarding",
        category: "ergonomics",
        originators: "Nintendo EPD, Valve, Supercell, Celia Hodent",
        core_model: "Players form their core retention judgment inside the first 60 seconds. Hand over live controls within <=30s, deliver the first tactile joyful micro-payoff within <=120s, and teach through spatial affordances instead of blocking modal popups.",
        audit_metrics: "timeToFirstControlSec <= 30s (hard ceiling 60s), timeToFirstPayoffSec <= 120s, introModalCount <= 2, respawnRunbackSec <= 20s.",
        anti_patterns: "Unskippable 4-minute lore cutscene before moving; 6 modal popups explaining controls before touching the controller.",
        famous_exemplars: "Zelda: Breath of the Wild (wake -> walk out -> panoramic plateau reveal in 40s), Hades (instant first room combat), Super Mario Bros 1-1.",
        ergonomic_checklist: &[
            "Give players direct movement/action control inside <= 30 seconds",
            "Deliver the first unmistakable kinetic joy payoff inside <= 120 seconds",
            "Eliminate blocking tutorial modals in favor of safe-space visual signifiers",
        ],
    },
    GameDesignConcept {
        id: "combat_telegraph_and_ttk",
        title: "Human Visual Reaction Floor (200ms), Combat Telegraphs & Counterplay Triangles",
        category: "feel",
        originators: "FromSoftware, Capcom Fighting Systems, Bungie Combat Sandbox",
        core_model: "Human simple visual reaction time bottoms out at ~180-200ms and choice reaction time at ~280-320ms. Every reactive hazard/attack needs a readable >=200ms (>=280ms ideal) visual+audio startup telegraph, crisp active/recovery windows, and non-degenerate counterplay.",
        audit_metrics: "minTelegraphMs >= 200ms (hard blocker below), ideal >= 280ms, every combat archetype declares >= 1 explicit counter/weakness.",
        anti_patterns: "Zero-frame instant hits; silent off-screen attacks; uncountered S-tier meta units collapsing choice diversity.",
        famous_exemplars: "Sekiro (unmistakable Kanji + audio chime + posture spark), Street Fighter 6 (color+sound Drive Impact), Hades (ground flash + audio windup).",
        ergonomic_checklist: &[
            "Keep reactive enemy telegraphs >= 280ms (NEVER < 200ms human visual floor)",
            "Pair every visual windup with a distinct audio transient and silhouette change",
            "Verify every archetype/build has explicit counterplay in combat.archetypes",
        ],
    },
    GameDesignConcept {
        id: "spatial_weenie_wayfinding",
        title: "Spatial Grammar, 'Weenie' Landmarks, Lighting Leads & Shortcut Loops",
        category: "ergonomics",
        originators: "Walt Disney Imagineering, Nintendo BotW Triangle Rule, Valve Half-Life 2",
        core_model: "Guide players effortlessly without noisy HUD arrows using iconic distant vertical landmarks ('Weenies'), warm-vs-cool lighting path contrast, clear figure-ground silhouettes, and satisfying one-way shortcut loopbacks.",
        audit_metrics: "levelDesign landmarks, lightingLeads/sightlines, and shortcut loopbacks verified on exploration/action genres.",
        anti_patterns: "Same-brightness grey corridors requiring constant minimap staring; tedious linear backtracking with zero shortcuts.",
        famous_exemplars: "Dark Souls Firelink elevator loopbacks, Zelda BotW towers/shrines, Half-Life 2 lighting breadcrumbs, Ghost of Tsushima guiding wind.",
        ergonomic_checklist: &[
            "Anchor every zone around a recognizable skyline Landmark ('Weenie')",
            "Use warm/bright focal lighting to draw the eye naturally along primary routes",
            "Unlock satisfying one-way shortcuts back to hubs/checkpoints after hard wings",
        ],
    },
    GameDesignConcept {
        id: "blind_playtest_cabal",
        title: "Valve Blind Playtest Cabal & Quantitative UX Telemetry Protocol",
        category: "psychology",
        originators: "Valve Playtest Cabal, Supergiant Early Access, Riot UX Research",
        core_model: "Designers are blind to their own mental models. Run silent blind playtests (NEVER explain controls while players struggle), log confusion/death clusters, and gate milestones on PENS/SUS scores and FTUE timings.",
        audit_metrics: "Generated via game_director_audit(action='generate_playtest_plan'): FTUE timings, stuck-cluster ceiling <=15%, PENS Autonomy/Competence >=4/5.",
        anti_patterns: "Explaining controls during playtests; mistaking developer familiarity for intuitive UX; testing only with friends.",
        famous_exemplars: "Portal (iterative test-chamber playtesting eliminated every blind spot), Hades Early Access telemetry balancing.",
        ergonomic_checklist: &[
            "Enforce the Silent Observer Law — log confusion instead of rescuing testers",
            "Track time-to-first-control, death/stuck heatmaps, and Pause discoverability",
            "Require median PENS Autonomy & Competence >= 4.0/5 before Playtest promotion",
        ],
    },
];

pub fn list_concepts_compact() -> Vec<Value> {
    GAME_DESIGN_CONCEPTS.iter().map(|c| c.compact_json()).collect()
}

pub fn search_concepts(query: &str, limit: usize) -> Vec<Value> {
    let q = query.trim().to_ascii_lowercase();
    let cap = limit.clamp(1, 18);
    GAME_DESIGN_CONCEPTS
        .iter()
        .filter(|c| {
            q.is_empty()
                || c.id.contains(&q)
                || c.title.to_ascii_lowercase().contains(&q)
                || c.category.contains(&q)
                || c.core_model.to_ascii_lowercase().contains(&q)
                || c.famous_exemplars.to_ascii_lowercase().contains(&q)
        })
        .take(cap)
        .map(|c| c.to_json())
        .collect()
}
