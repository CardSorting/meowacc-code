// [LAYER: PLUMBING]
//! Zero-allocation static 40-Genre Book Typesetting Factory (`BookGenreFactory`) + fast O(1)
//! keyword/alias search for high-throughput MCP & multi-agent orchestration. Zero I/O.

use serde_json::{json, Value};

/// Contract implemented by every book typesetting genre profile.
pub trait BookGenreProfile: Send + Sync {
    fn genre_id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn default_trim_inches(&self) -> (f64, f64);
    fn default_paper_type(&self) -> &'static str;
    /// `(thin_min_words, ideal_min_words, ideal_max_words, bloated_max_words)` per page.
    fn word_count_bounds(&self) -> (usize, usize, usize, usize);
    fn requires_epistemic_status(&self) -> bool;
    fn requires_exercises(&self) -> bool;
    fn requires_glossary(&self) -> bool;
    fn requires_references(&self) -> bool;
    fn typography_pairing(&self) -> &'static str;
    fn visual_guide(&self) -> &'static str;

    fn descriptor_json(&self) -> Value {
        let (tw, th) = self.default_trim_inches();
        let (thin, imin, imax, bloat) = self.word_count_bounds();
        json!({
            "genre": self.genre_id(),
            "displayName": self.display_name(),
            "defaultTrimInches": [tw, th],
            "defaultPaperType": self.default_paper_type(),
            "wordCountBounds": { "thinBelow": thin, "idealMin": imin, "idealMax": imax, "bloatedAbove": bloat },
            "requiresEpistemicStatus": self.requires_epistemic_status(),
            "requiresExercises": self.requires_exercises(),
            "requiresGlossary": self.requires_glossary(),
            "requiresReferences": self.requires_references(),
            "typographyPairing": self.typography_pairing(),
            "visualGuide": self.visual_guide(),
        })
    }

    fn compact_json(&self) -> Value {
        let (tw, th) = self.default_trim_inches();
        json!({ "genre": self.genre_id(), "trim": [tw, th], "paper": self.default_paper_type() })
    }
}

/// Static zero-allocation genre specification entry backing all 40 canonical book genres.
#[derive(Debug, Clone, Copy)]
pub struct BookGenreSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub trim: (f64, f64),
    pub paper: &'static str,
    pub bounds: (usize, usize, usize, usize),
    pub req_ep: bool,
    pub req_ex: bool,
    pub req_gl: bool,
    pub req_rf: bool,
    pub aliases: &'static [&'static str],
    pub typo: &'static str,
    pub guide: &'static str,
}

impl BookGenreProfile for BookGenreSpec {
    fn genre_id(&self) -> &'static str { self.id }
    fn display_name(&self) -> &'static str { self.name }
    fn default_trim_inches(&self) -> (f64, f64) { self.trim }
    fn default_paper_type(&self) -> &'static str { self.paper }
    fn word_count_bounds(&self) -> (usize, usize, usize, usize) { self.bounds }
    fn requires_epistemic_status(&self) -> bool { self.req_ep }
    fn requires_exercises(&self) -> bool { self.req_ex }
    fn requires_glossary(&self) -> bool { self.req_gl }
    fn requires_references(&self) -> bool { self.req_rf }
    fn typography_pairing(&self) -> &'static str { self.typo }
    fn visual_guide(&self) -> &'static str { self.guide }
}

macro_rules! genre {
    ($id:expr, $name:expr, $trim:expr, $paper:expr, $bounds:expr, ($ep:expr, $ex:expr, $gl:expr, $rf:expr), $aliases:expr, $typo:expr, $guide:expr) => {
        BookGenreSpec {
            id: $id, name: $name, trim: $trim, paper: $paper, bounds: $bounds,
            req_ep: $ep, req_ex: $ex, req_gl: $gl, req_rf: $rf,
            aliases: $aliases, typo: $typo, guide: $guide,
        }
    };
}

pub static BOOK_GENRE_SPECS: &[BookGenreSpec] = &[
    genre!("academic_workbook", "Academic Workbook & Textbook", (8.5, 11.0), "white", (80, 300, 500, 900), (true, true, true, true), &["academic", "workbook", "textbook", "coursebook"], "Display Serif + Book Serif 10.5pt + DIN Sans Badges", "4-level hierarchy, objectives callout boxes, bordered Bloom exercise cards, indented summaries, 2-col glossary, hanging references."),
    genre!("technical_manual", "Technical Manual & Engineering Reference", (7.0, 10.0), "white", (60, 250, 550, 1050), (true, false, true, true), &["technical", "manual", "reference", "engineering", "api guide", "handbook"], "Geometric Sans + Crisp Body + JetBrains Mono 9pt", "NOTE/WARNING/INVARIANT admonitions, alternating-row spec tables, KeepTogether CLI/code blocks, cross-referenced index."),
    genre!("cookbook_guide", "Cookbook & Illustrated How-To Guide", (6.0, 9.0), "color_premium", (40, 120, 350, 650), (false, false, false, false), &["cookbook", "culinary", "recipe", "baking", "kitchen"], "Editorial Display Serif + Bodoni Smallcaps + Georgia + Tracked Badges", "4-col PREP|BAKE|CHILL|YIELD badge bar, 2-col shaded ingredient grids, hanging numbered method steps, photo chapter openers."),
    genre!("literary_fiction", "Literary Fiction & Trade Narrative", (6.0, 9.0), "cream", (120, 260, 450, 800), (false, false, false, false), &["fiction", "novel", "literary", "narrative", "trade"], "Classic Old-Style Serif (Garamond/Caslon 11pt, 1.45 leading)", "Deep mirrored gutters (>=0.75\"), cream spine math (0.0025\"/pg), drop-cap leads, fleuron scene breaks, zero callout clutter."),
    genre!("nonfiction_business", "Trade Nonfiction, Business & Memoir", (6.0, 9.0), "white", (90, 240, 460, 850), (false, false, false, true), &["nonfiction", "business", "strategy", "leadership", "memoir", "essay"], "Editorial Serif + Bold Grotesque Subheads + Pull-Quote Italic", "Executive takeaway cards, numbered framework diagrams, chapter thesis epigraphs, concise endnotes & bibliography."),
    genre!("children_picture_book", "Children's Picture Book & Early Reader", (8.5, 8.5), "color_premium", (10, 25, 120, 250), (false, false, false, false), &["children", "picture book", "kids", "bedtime", "early_reader"], "Warm Rounded Humanist Sans/Serif (16-20pt, 1.55 leading)", "Full-bleed 300-DPI color illustrations across 32-page signature spreads, high-contrast scrim behind overlaid story text."),
    genre!("poetry_anthology", "Poetry Anthology & Chapbook", (5.5, 8.5), "cream", (10, 40, 180, 400), (false, false, false, false), &["poetry", "poems", "verse", "chapbook", "sonnets"], "Refined Literary Serif (Baskerville/Garamond 10.5pt) + Small-Caps", "Strict ragged-right stanza preservation (NEVER justify verse), intentional negative space, hanging turnover indents."),
    genre!("art_coffee_table", "Art Monograph & Coffee-Table Photobook", (10.0, 8.0), "color_premium", (20, 60, 220, 450), (false, false, false, true), &["art", "art book", "photobook", "coffee table", "exhibition", "gallery"], "Swiss Grotesque / Didone Display + 9pt Gallery Plate Captions", "Asymmetric Swiss gallery grid, full-bleed 300-DPI photographic plates, restrained colophon & plate index."),
    genre!("journal_planner", "Guided Journal, Planner & Reflection Book", (6.0, 9.0), "cream", (15, 40, 150, 350), (false, false, false, false), &["journal", "planner", "guided_journal", "daily log", "gratitude", "habit_tracker"], "Calm Serif Prompt Headers + Tracked Sans Date Labels", "7mm ruled/dot-grid write-in zones, short grounded prompts, flat-lay inner gutters, subtle low-ink rules."),
    genre!("research_monograph", "Scholarly Monograph, Thesis & Whitepaper", (7.0, 10.0), "white", (100, 320, 560, 1000), (true, false, true, true), &["monograph", "thesis", "dissertation", "whitepaper", "scholarly"], "STIX/Computer Modern 10pt + Small-Caps + Monospace DOIs", "Formal abstract & epistemic authority block, numbered theorems/figures, strict DOI bibliography, notation glossary."),
    genre!("rpg_sourcebook", "Tabletop RPG Sourcebook & Adventure Module", (8.5, 11.0), "color_premium", (80, 260, 520, 950), (false, false, true, false), &["rpg", "ttrpg", "sourcebook", "campaign", "dungeon", "bestiary"], "Display Fantasy/Sci-Fi Serif + 2-Col Serif + Tabular-Nums Stat Blocks", "2-column tinted layout, shaded stat-block & encounter callouts, alternating dice/loot tables, monster/spell glossary."),
    genre!("screenplay_script", "Screenplay, Teleplay & Stage Script", (8.5, 11.0), "white", (60, 140, 240, 380), (false, false, false, false), &["screenplay", "teleplay", "script", "stage play"], "Courier Prime 12pt Monospace (10 pitch, 1 page ~= 1 minute)", "1.5\" left binding margin, 1.0\" right/top/bottom margins, ALL-CAPS sluglines (INT./EXT.), indented cues & dialogue."),
    genre!("legal_policy_handbook", "Legal Compliance, Policy & Governance Handbook", (8.5, 11.0), "white", (100, 300, 550, 950), (true, false, true, true), &["legal", "policy", "compliance", "governance", "bylaws", "sop"], "Charter/Georgia 10.5pt + Numbered Clause Sans + Revision Table", "Hierarchical clause numbering (§1.1(a)), authority/effective-date colophon, compliance callouts & statutory citations."),
    genre!("travel_field_guide", "Travel & Nature Field Guide (Portable Digest)", (5.5, 8.5), "color_premium", (50, 150, 380, 700), (false, false, false, false), &["travel", "field guide", "atlas", "itinerary", "pocket guide", "birds of"], "Compact Legible Sans/Serif + Color-Coded Regional Eyebrow Tabs", "Portable 5.5\"x8.5\" digest trim, rating/season/budget badge bars, regional bleed tabs, 300-DPI locator maps."),
    genre!("biography_history", "Biography, History & Narrative Nonfiction", (6.14, 9.21), "cream", (100, 280, 520, 950), (false, false, true, true), &["biography", "history", "historical", "chronicle", "empire"], "Caslon/Baskerville 10.5pt + Small-Caps Timeline Headers + Endnotes", "Royal 6.14\"x9.21\" trim, chronological timeline sidebars, archival plate inserts, chapter endnotes & subject index."),
    genre!("textbook_stem", "STEM Textbook (Math, Physics, CS & Engineering)", (8.5, 11.0), "color_premium", (90, 260, 500, 900), (true, true, true, true), &["stem", "calculus", "physics", "algorithms", "linear algebra", "chemistry"], "STIX/Latin Modern + Geometric Sans + Monospace Code/Equations", "Worked-Example shaded boxes, margin definitions, numbered equations/figures, Bloom problem sets & notation glossary."),
    genre!("devotional_meditation", "Daily Devotional, Stoic & Meditation Reader", (5.0, 8.0), "cream", (40, 120, 280, 550), (false, false, false, false), &["devotional", "meditation", "stoic", "daily_reader", "mindfulness"], "Garamond/Sabon 11pt (1.5 leading) + Tracked Small-Caps Date Headers", "Pocket 5\"x8\" trim, dated daily single-page spread rhythm, opening epigraph italic block, closing reflection prompt."),
    genre!("music_sheet_songbook", "Music Songbook, Lead Sheets & Folio", (9.0, 12.0), "cream", (15, 40, 180, 400), (false, false, false, false), &["music", "songbook", "sheet music", "chord", "lead sheet", "folio"], "Engraved Music Display + Bold Chord Sans + High-Contrast Lyric Serif", "9\"x12\" concert folio, >=0.85\" flat-lay inner gutter, zero mid-song page-turn traps, chord-to-syllable alignment."),
    genre!("encyclopedia_dictionary", "Encyclopedia, Lexicon & Dictionary Reference", (8.5, 11.0), "white", (100, 350, 650, 1100), (false, false, true, true), &["encyclopedia", "dictionary", "lexicon", "compendium"], "Compact 9.5pt Reference Serif + Bold Run-In Headwords + Guide Words", "2-3 column alphabetical grid, column rules, bold pronunciation lead-ins, outer-margin guide words (AARDVARK - ABACUS)."),
    genre!("exam_prep_study_guide", "Exam Prep, Certification & Study Guide", (8.5, 11.0), "white", (80, 250, 480, 850), (true, true, true, false), &["exam", "exam prep", "study guide", "certification", "mcat", "lsat", "aws"], "High-Contrast Sans Headers + Legible Serif + Exam-Tip Callouts", "Diagnostic pre-tests, high-yield summary boxes, timed drill blocks with Bloom tags, detailed answer rationales."),
    genre!("magazine_periodical", "Editorial Magazine, Journal & Periodical", (8.5, 11.0), "color_premium", (60, 200, 450, 800), (false, false, false, false), &["magazine", "periodical", "quarterly issue", "editorial issue"], "High-Contrast Editorial Display + 3-Col Serif + Tracked Deck/Bylines", "Modular 3-column grid, full-bleed feature openers, drop caps, oversized pull quotes, issue folio footers."),
    genre!("kids_activity_puzzle", "Children's Activity, Coloring & Puzzle Book", (8.5, 11.0), "white", (10, 25, 100, 220), (false, false, false, false), &["activity book", "coloring book", "puzzle book", "maze", "word search"], "Large Rounded Friendly Sans (14-18pt) + Bold Numbered Headers", "Crisp 300-DPI black-line spreads, bleed-buffered single-sided pages, one-sentence prompts, visual answer key."),
    genre!("audiobook_companion_pdf", "Audiobook Companion PDF & Illustrated Guide", (8.5, 11.0), "white", (30, 80, 240, 500), (false, false, false, false), &["audiobook", "companion pdf", "listening guide"], "Clean Digital Sans + Book Serif + Timestamped Chapter-Sync Badges", "Screen-first RGB PDF, clickable chapter bookmarks, audio timestamp sync tables, printable worksheets & diagrams."),
    genre!("medical_clinical_protocol", "Medical, Clinical & Safety Protocol Manual", (7.0, 10.0), "white", (90, 260, 500, 900), (true, false, true, true), &["medical", "clinical", "pharmacology", "triage", "dosage", "healthcare"], "Clinical Sans + Monospace Dosage Units + High-Contrast Alert Boxes", "Evidence-grade tags ([Level 1A]), boxed contraindication/dosage alerts, triage trees, peer citations & glossary."),
    genre!("financial_annual_report", "Financial Annual Report, Investor Deck & Audit", (8.5, 11.0), "color_premium", (60, 180, 400, 750), (false, false, false, true), &["financial", "annual report", "10-k", "shareholder", "investor"], "Executive Serif + Tabular-Nums Sans Tables + Tracked KPI Numerals", "Right-aligned tabular-nums financial tables, executive KPI strips, disciplined footnote cross-references."),
    genre!("anthology_short_stories", "Short Story Anthology & Multi-Author Collection", (5.5, 8.5), "cream", (100, 240, 440, 800), (false, false, false, false), &["anthology", "short stories", "collected stories", "collection"], "Caslon/Garamond 10.5pt + Small-Caps Titles + Italic Author Bylines", "Distinct story-opener spreads with bylines, suppressed opener headers, verso book / recto story running headers."),
    genre!("scifi_fantasy_novel", "Sci-Fi & Fantasy Epic Novel", (6.0, 9.0), "cream", (120, 280, 480, 850), (false, false, true, false), &["scifi", "sci-fi", "fantasy", "epic", "space opera", "worldbuilding"], "Old-Style Book Serif + Ornate Display Chapter Heads + Map Plates", "Frontispiece world-map spread, dramatis personae & glossary appendix, custom scene-break glyphs, deep gutters."),
    genre!("mystery_thriller_novel", "Mystery, Crime & Suspense Thriller", (5.5, 8.5), "cream", (100, 240, 420, 750), (false, false, false, false), &["mystery", "thriller", "crime", "detective", "suspense", "noir"], "Crisp Modern Serif + Stark Tracked Sans Timestamp/Location Headers", "Brisk short chapters, stark date/location subheads, clean cliffhanger page turns, zero decorative clutter."),
    genre!("romance_commercial_fiction", "Romance & Commercial Trade Fiction", (5.25, 8.0), "cream", (110, 250, 430, 780), (false, false, false, false), &["romance", "commercial fiction", "women's fiction", "contemporary"], "Warm Flowing Old-Style Serif + Script/Italic Chapter Accents", "5.25\"x8\" comfortable handheld trim, generous 1.45 leading, delicate fleuron scene breaks, cream stock."),
    genre!("young_adult_novel", "Young Adult (YA) Fiction", (5.5, 8.5), "cream", (100, 230, 400, 720), (false, false, false, false), &["ya", "young adult", "teen fiction", "dystopian"], "Clean Modern Serif (11pt) + Bold Dynamic Sans Chapter Openers", "Engaging airy typography, stylized text-message/epistolary blocks when needed, brisk pacing."),
    genre!("middle_grade_chapter_book", "Middle Grade Illustrated Chapter Book", (5.5, 8.5), "white", (60, 150, 280, 500), (false, false, false, false), &["middle grade", "chapter book", "juvenile fiction"], "Open High-x-Height Serif (12-13pt, 1.55 leading) + Playful Display", "Generous margins & line spacing, chapter-head spot illustrations, short digestible chapters."),
    genre!("self_help_personal_growth", "Self-Help & Personal Development", (6.0, 9.0), "white", (80, 220, 430, 800), (false, false, false, false), &["self help", "self-help", "personal growth", "productivity", "habits"], "Approachable Serif + Bold Action-Step Sans + Shaded Reflection Boxes", "Actionable chapter checklists, bold pull-quote principles, end-of-chapter reflection prompts."),
    genre!("philosophy_critical_theory", "Philosophy, Ethics & Critical Theory", (6.0, 9.0), "cream", (110, 290, 520, 950), (false, false, true, true), &["philosophy", "ethics", "critical theory", "metaphysics", "epistemology"], "Classic Scholarly Serif (Garamond/Minion) + Small-Caps Footnotes", "Wide annotation margins, indented block-quote passages, rigorous footnote/bibliography & conceptual index."),
    genre!("architecture_design_monograph", "Architecture & Industrial Design Monograph", (10.0, 8.0), "color_premium", (25, 70, 240, 500), (false, false, false, true), &["architecture", "industrial design", "interior design", "urbanism"], "Swiss Neo-Grotesque + Precision Hairline Rules + Scale Spec Mono", "Strict 12-column Swiss grid, orthographic plan/elevation plates with metric scale bars, crisp project specs."),
    genre!("photography_portfolio", "Fine Art Photography Portfolio & Zine", (10.0, 8.0), "color_premium", (10, 30, 120, 300), (false, false, false, false), &["photography", "portfolio", "photo zine", "street photography"], "Ultra-Restrained 8.5pt Grotesque Captions + Silent White/Ink Grounds", "Full-bleed 300-DPI plates, generous breathing room, technical EXIF/print colophon at rear only."),
    genre!("language_learning_workbook", "Foreign Language & Script Learning Workbook", (8.5, 11.0), "white", (60, 180, 380, 750), (true, true, true, false), &["language learning", "spanish", "japanese", "french", "linguistics", "ipa"], "Multi-Script Unicode Serif/Sans + IPA Phonetic Mono + Drill Grids", "Bilingual parallel columns, phonetic/IPA pronunciation tables, stroke-order/write-in drill boxes, vocab glossary."),
    genre!("fitness_nutrition_guide", "Fitness, Strength Training & Nutrition Guide", (7.0, 10.0), "color_premium", (50, 150, 360, 680), (false, false, false, true), &["fitness", "workout", "nutrition", "strength", "yoga", "training"], "Athletic Condensed Sans + Crisp Body + Tabular-Nums Macro/Rep Grids", "SETS|REPS|REST|TEMPO badge bars, progressive training tables, 300-DPI form-check photo grids, macro charts."),
    genre!("diy_craft_woodworking", "DIY, Maker, Woodworking & Craft Manual", (8.5, 11.0), "color_premium", (50, 160, 380, 720), (false, false, true, false), &["diy", "woodworking", "craft", "maker", "knitting", "electronics"], "Industrial Slab/Sans + Numbered Step Badges + Monospace Dimensions", "Cut-list BOM tables, tool/safety callout strips, exploded assembly diagrams, imperial+metric dimension callouts."),
    genre!("gardening_botanical_guide", "Gardening, Permaculture & Botanical Guide", (7.0, 10.0), "color_premium", (50, 150, 360, 680), (false, false, true, true), &["gardening", "botanical", "permaculture", "flora", "horticulture"], "Organic Editorial Serif + Italic Latin Binomials + Zone/Sun Badges", "USDA Zone|Sun|Water|Soil badge bars, seasonal planting calendars, botanical plates with Latin taxonomy glossary."),
    genre!("catalog_lookbook_brand", "Brand Lookbook, Product Catalog & Pitch Book", (8.5, 11.0), "color_premium", (20, 60, 200, 420), (false, false, false, false), &["catalog", "lookbook", "brand book", "pitch book", "product catalog"], "Brand Display + Tabular-Nums SKU/Price Grid + Strict DESIGN.md Tokens", "Full-bleed hero spreads, modular SKU/pricing spec grids, strict brand color share, zero visual clutter."),
];

/// Zero-allocation Factory resolving explicit, inferred, or queried `BookGenreSpec` profiles.
pub struct BookGenreFactory;

impl BookGenreFactory {
    pub fn from_slug(raw: &str) -> Option<&'static BookGenreSpec> {
        let needle = raw.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return None;
        }
        BOOK_GENRE_SPECS.iter().find(|s| {
            s.id == needle || s.aliases.iter().any(|a| *a == needle)
        })
    }

    /// Infers the best genre profile from explicit override or `WorkbookRegistry` manifest signals.
    pub fn resolve(explicit: Option<&str>, registry: &Value) -> &'static BookGenreSpec {
        if let Some(slug) = explicit.filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("auto")) {
            if let Some(prof) = Self::from_slug(slug) {
                return prof;
            }
        }
        if let Some(g) = registry.pointer("/manifest/genre").and_then(Value::as_str) {
            if let Some(prof) = Self::from_slug(g) {
                return prof;
            }
        }
        let combined = format!(
            "{} {} {}",
            registry.pointer("/manifest/epistemic_status/field_type")
                .or_else(|| registry.pointer("/manifest/epistemicStatus/field_type"))
                .and_then(Value::as_str).unwrap_or(""),
            registry.pointer("/manifest/title").and_then(Value::as_str).unwrap_or(""),
            registry.pointer("/manifest/subtitle").and_then(Value::as_str).unwrap_or(""),
        )
        .to_ascii_lowercase();

        for spec in BOOK_GENRE_SPECS.iter().skip(1) {
            if spec.aliases.iter().any(|kw| kw.len() >= 3 && combined.contains(kw)) {
                return spec;
            }
        }
        &BOOK_GENRE_SPECS[0]
    }

    /// Fast O(N) substring search returning bounded matching genre descriptors for low-token MCP discovery.
    pub fn search(query: &str, limit: usize) -> Vec<Value> {
        let q = query.trim().to_ascii_lowercase();
        BOOK_GENRE_SPECS
            .iter()
            .filter(|s| {
                q.is_empty()
                    || s.id.contains(&q)
                    || s.name.to_ascii_lowercase().contains(&q)
                    || s.aliases.iter().any(|a| a.contains(&q))
            })
            .take(limit.max(1))
            .map(|s| s.descriptor_json())
            .collect()
    }

    pub fn list_genres() -> Vec<Value> {
        BOOK_GENRE_SPECS.iter().map(|s| s.descriptor_json()).collect()
    }

    pub fn list_genres_compact() -> Vec<Value> {
        BOOK_GENRE_SPECS.iter().map(|s| s.compact_json()).collect()
    }
}
