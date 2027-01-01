// [LAYER: PLUMBING]
//! Sequential Storytelling Style & Format Factory (`MangaStyleFactory`) covering 9 industry formats:
//! `B5Manga`, `TankobonManga`, `VerticalWebtoon`, `WesternComic`, `BandeDessinee`, `YonkomaStrip`,
//! `GraphicNovelTrade`, `StoryboardAnimatic`, and `ZineMinicomic`.

use serde_json::{json, Value};

/// Contract implemented by every sequential visual / manga / comic / storyboard style profile.
pub trait MangaStyleProfile: Send + Sync {
    fn style_id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    /// Physical or logical page dimensions in millimeters `(width_mm, height_mm)`.
    fn page_dimensions_mm(&self) -> (f64, f64);
    /// Bleed margin in millimeters (`0.0` for digital-first webtoons & animatics).
    fn bleed_mm(&self) -> f64;
    fn requires_print_bleed(&self) -> bool;
    /// Expected reading direction (`"right-to-left"` or `"left-to-right"`).
    fn default_reading_direction(&self) -> &'static str;
    fn default_grid(&self) -> (i64, i64);
    fn max_words_per_bubble(&self) -> usize;
    fn min_grid_coverage_pct(&self) -> i64;
    fn requires_even_spreads(&self) -> bool;
    /// Saddle-stitch formats (zines, floppy comics) require total pages divisible by 4.
    fn requires_saddle_stitch_mod4(&self) -> bool { false }
    fn visual_guide(&self) -> &'static str;

    fn descriptor_json(&self) -> Value {
        let (w, h) = self.page_dimensions_mm();
        let (cols, rows) = self.default_grid();
        json!({
            "style": self.style_id(),
            "displayName": self.display_name(),
            "pageDimensionsMm": [w, h],
            "bleedMm": self.bleed_mm(),
            "requiresPrintBleed": self.requires_print_bleed(),
            "defaultReadingDirection": self.default_reading_direction(),
            "defaultGrid": { "columns": cols, "rows": rows },
            "maxWordsPerBubble": self.max_words_per_bubble(),
            "minGridCoveragePct": self.min_grid_coverage_pct(),
            "requiresEvenSpreads": self.requires_even_spreads(),
            "requiresSaddleStitchMod4": self.requires_saddle_stitch_mod4(),
            "visualGuide": self.visual_guide(),
        })
    }
}

macro_rules! define_manga_style {
    ($struct_name:ident, $id:expr, $name:expr, $dims:expr, $bleed:expr, $req_bleed:expr, $dir:expr, $grid:expr, $max_w:expr, $min_cov:expr, $even:expr, $mod4:expr, $guide:expr) => {
        pub struct $struct_name;
        impl MangaStyleProfile for $struct_name {
            fn style_id(&self) -> &'static str { $id }
            fn display_name(&self) -> &'static str { $name }
            fn page_dimensions_mm(&self) -> (f64, f64) { $dims }
            fn bleed_mm(&self) -> f64 { $bleed }
            fn requires_print_bleed(&self) -> bool { $req_bleed }
            fn default_reading_direction(&self) -> &'static str { $dir }
            fn default_grid(&self) -> (i64, i64) { $grid }
            fn max_words_per_bubble(&self) -> usize { $max_w }
            fn min_grid_coverage_pct(&self) -> i64 { $min_cov }
            fn requires_even_spreads(&self) -> bool { $even }
            fn requires_saddle_stitch_mod4(&self) -> bool { $mod4 }
            fn visual_guide(&self) -> &'static str { $guide }
        }
    };
}

define_manga_style!(
    B5MangaStyle, "b5_manga", "B5 Japanese Manga (Magazine / Doujinshi)",
    (182.0, 257.0), 3.0, true, "right-to-left", (2, 3), 35, 65, true, false,
    "RTL top-to-bottom eye scan, clean/expressive ink with screentone/high-contrast shading, crisp white gutters, dramatic mekuri page-turn reveals, text-free art + vector balloons."
);

define_manga_style!(
    TankobonMangaStyle, "tankobon_manga", "Tankobon Pocket Manga Volume (5\"x7.5\")",
    (128.0, 182.0), 3.0, true, "right-to-left", (2, 3), 32, 65, true, false,
    "Compact pocket trim demands bolder silhouettes, tighter <=32-word dialogue balloons, generous inner spine safety margins, and high-contrast monochrome screentones."
);

define_manga_style!(
    VerticalWebtoonStyle, "vertical_webtoon", "Vertical Scroll Webtoon / Manhwa (Mobile)",
    (100.0, 300.0), 0.0, false, "left-to-right", (1, 4), 25, 40, false, false,
    "Single-column vertical scroll cadence with intentional negative-space breathing gaps between beats, full-color/soft-painterly palette, ultra-crisp <=25-word mobile bubbles, zero print bleed."
);

define_manga_style!(
    WesternComicStyle, "western_comic", "Western Comic Book (6.625\"x10.25\")",
    (168.0, 260.0), 3.175, true, "left-to-right", (3, 3), 40, 70, true, true,
    "LTR 3x3 widescreen/tiered panel grammar, bold spotting blacks & dynamic perspective, <=40-word vector balloons with caption narration boxes, 0.125\" (3.175mm) full bleed, mod-4 saddle-stitch spreads."
);

define_manga_style!(
    BandeDessineeStyle, "bande_dessinee", "European Bande Dessinee / Graphic Album (A4)",
    (215.0, 290.0), 3.0, true, "left-to-right", (3, 4), 45, 75, true, false,
    "Architectural 3x4 ligne-claire waffle grid on large-format album pages, uniform crisp ink linework, rich flat/painterly color, dense literary dialogue up to 45 words/balloon."
);

define_manga_style!(
    YonkomaStripStyle, "yonkoma_strip", "4-Koma Vertical Strip (Kishotenketsu)",
    (128.0, 182.0), 3.0, true, "right-to-left", (1, 4), 22, 80, true, false,
    "4 equal-height vertical beat panels (Setup -> Develop -> Twist -> Punchline), snappy <=22-word dialogue, clean uniform borders, high silhouette clarity."
);

define_manga_style!(
    GraphicNovelTradeStyle, "graphic_novel_trade", "Trade Graphic Novel (6\"x9\" Bookstore/KDP)",
    (152.4, 228.6), 3.175, true, "left-to-right", (2, 3), 38, 65, true, false,
    "6\"x9\" KDP/bookstore trade trim with 0.125\" bleed, balanced 2x3 cinematic grid, expressive linework + limited accent or full-color palette, generous inner spine safety gutter."
);

define_manga_style!(
    StoryboardAnimaticStyle, "storyboard_animatic", "16:9 Cinema Storyboard & Animatic Pre-Vis",
    (297.0, 167.0), 0.0, false, "left-to-right", (3, 2), 30, 60, false, false,
    "Widescreen 16:9 3x2 shot-list grid, explicit camera/lens/motion callouts, directional motion arrows, concise <=30-word dialogue/action captions below frames, zero print bleed."
);

define_manga_style!(
    ZineMinicomicStyle, "zine_minicomic", "Indie Zine & Risograph Minicomic (A5 / Half-Letter)",
    (148.0, 210.0), 3.0, true, "left-to-right", (2, 2), 28, 60, true, true,
    "Bold 2x2 A5 half-letter spreads for saddle-stitch risograph/indie print (mod-4 page count), rough/expressive ink with 1-2 spot accent colors, punchy <=28-word lettering."
);

define_manga_style!(
    LightNovelIllustratedStyle, "light_novel_illustrated", "Light Novel & Bunkobon Illustrated Plate (5\"x7.5\")",
    (128.0, 182.0), 3.0, true, "left-to-right", (1, 1), 20, 75, true, false,
    "Full-bleed color opening frontispiece + crisp monochrome spot-plate illustrations interleaved with light-novel prose, <=20-word captions, clean inner binding margin."
);

define_manga_style!(
    ChildrenComicReaderStyle, "children_comic_reader", "Children's Graphic Novel & Early Comic Reader (6\"x9\")",
    (152.4, 228.6), 3.175, true, "left-to-right", (2, 2), 18, 65, true, false,
    "Open 2x2 low-density panel grid with thick clean borders, bright expressive color palette, large-print <=18-word speech balloons for early readers, 0.125\" full bleed."
);

define_manga_style!(
    SocialCarouselComicStyle, "social_carousel_comic", "Social Carousel Webcomic & Visual Explainer (4:5 Portrait)",
    (108.0, 135.0), 0.0, false, "left-to-right", (1, 2), 20, 60, false, false,
    "1080x1350 (4:5) swipeable social slide cadence, bold hook on Slide 1, clean 1x2 or 2x2 high-contrast panels, <=20-word ultra-legible mobile bubbles, zero print bleed."
);

define_manga_style!(
    JoseiShojoMangaStyle, "josei_shojo_manga", "Josei & Shojo Shinshoban Manga (112x176mm)",
    (112.0, 176.0), 3.0, true, "right-to-left", (2, 3), 30, 60, true, false,
    "Expressive delicate linework, soft floral/atmospheric screentones, fluid borderless emotional bleed panels, intimate close-up cadence, <=30-word balloons."
);

define_manga_style!(
    ManhuaFullColorStyle, "manhua_full_color", "Full-Color Manhua & Action Graphic Serial (A5)",
    (145.0, 210.0), 3.0, true, "left-to-right", (2, 3), 28, 65, true, false,
    "LTR dynamic cinematic/diagonal action framing, rich painterly full-color lighting, kinetic speedlines, crisp <=28-word balloons with SFX-safe gutters."
);

define_manga_style!(
    InfographicVisualEssayStyle, "infographic_visual_essay", "Graphic Nonfiction & Infographic Visual Essay (A4)",
    (210.0, 297.0), 3.0, true, "left-to-right", (2, 3), 45, 70, true, false,
    "Editorial visual journalism combining clean diagrams, annotated callout panels, and sequential visual metaphors, <=45-word structured captions, high-legibility hierarchy."
);

define_manga_style!(
    SilentWordlessBookStyle, "silent_wordless_book", "Silent / Wordless Graphic Narrative (Square 210x210mm)",
    (210.0, 210.0), 3.0, true, "left-to-right", (2, 2), 0, 70, true, false,
    "100% wordless visual storytelling (0 speech bubbles allowed); carries narrative purely through silhouette, lighting, gesture, environmental continuity, and symbolic motifs."
);

define_manga_style!(
    KomaVerticalNovelStyle, "koma_vertical_novel", "Webtoon Print Adaptation (6\"x9\" Recomposed Vertical)",
    (152.4, 228.6), 3.175, true, "left-to-right", (2, 4), 28, 65, true, false,
    "Recomposed vertical-scroll webtoon adapted into 6\"x9\" print spreads with 2x4 tiered cadence, preserving vertical beat rhythm and crisp <=28-word mobile-origin balloons."
);

define_manga_style!(
    MechaScifiWidescreenStyle, "mecha_scifi_widescreen", "Widescreen Architectural / Mecha Graphic Album (11\"x8.5\")",
    (279.4, 215.9), 3.0, true, "left-to-right", (3, 2), 35, 70, true, false,
    "Landscape 11\"x8.5\" panoramic architectural album, 3x2 cinematic letterbox panels, ultra-detailed mechanical linework, high-contrast ink + limited accent color."
);

define_manga_style!(
    EducationalMangaGuideStyle, "educational_manga_guide", "Educational & STEM Manga Guide (A5)",
    (148.0, 210.0), 3.0, true, "left-to-right", (2, 3), 40, 65, true, false,
    "Hybrid character dialogue + technical diagram callout panels, clear pedagogical beat progression, <=40-word explanatory balloons paired with crisp vector labels."
);

define_manga_style!(
    MotionComic16x9Style, "motion_comic_16x9", "Digital Motion Comic & Visual Story (16:9 HD)",
    (320.0, 180.0), 0.0, false, "left-to-right", (2, 1), 22, 60, false, false,
    "16:9 HD horizontal parallax-ready beats, separated foreground/background depth cues, concise <=22-word timed subtitle/balloon overlays, zero print bleed."
);

define_manga_style!(
    ManhwaPrintA5Style, "manhwa_print_a5", "Korean Print Manhwa Tankobon (A5 148x210mm)",
    (148.0, 210.0), 3.0, true, "left-to-right", (2, 3), 32, 65, true, false,
    "LTR A5 print manhwa combining sleek clean ink linework, crisp grayscreen/color washes, dynamic vertical-bias panel cuts, <=32-word balloons."
);

define_manga_style!(
    NewspaperSundayStripStyle, "newspaper_sunday_strip", "Sunday Full-Color Broadsheet Strip (10\"x7\")",
    (254.0, 177.8), 0.0, false, "left-to-right", (4, 3), 26, 70, false, false,
    "Classic 4x3 horizontal Sunday strip with top title banner, punchy visual gag/adventure beats, bold flat spot colors, <=26-word crisp hand-lettered balloons."
);

define_manga_style!(
    TechnicalArchitectureComicStyle, "technical_architecture_comic", "Visual Systems & Engineering Comic Zine (A5)",
    (148.0, 210.0), 3.0, true, "left-to-right", (2, 2), 42, 65, true, true,
    "Wizard-Zine style technical explainer combining hand-drawn architecture diagrams, friendly mascot annotations, <=42-word explanatory callouts, mod-4 saddle-stitch spreads."
);

define_manga_style!(
    InteractiveChoiceComicStyle, "interactive_choice_comic", "Branching Choose-Your-Path Graphic Novel (6\"x9\")",
    (152.4, 228.6), 3.175, true, "left-to-right", (2, 3), 30, 65, true, false,
    "6\"x9\" numbered panel-jump grid with high-contrast directional choice badges ('Turn to p.42'), clear state-tracking icons, <=30-word crisp balloons."
);

/// Factory resolving explicit or project-inferred `MangaStyleProfile` instances.
pub struct MangaStyleFactory;

impl MangaStyleFactory {
    pub fn from_slug(raw: &str) -> Option<Box<dyn MangaStyleProfile>> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "b5" | "b5_manga" | "manga" | "shonen" | "seinen" | "doujinshi" => Some(Box::new(B5MangaStyle)),
            "tankobon" | "tankobon_manga" | "pocket_manga" => Some(Box::new(TankobonMangaStyle)),
            "webtoon" | "vertical_webtoon" | "manhwa" | "manhua" | "scroll" => Some(Box::new(VerticalWebtoonStyle)),
            "western" | "western_comic" | "comic" | "american_comic" | "floppy" => Some(Box::new(WesternComicStyle)),
            "bd" | "bande_dessinee" | "graphic_album" | "european" | "ligne_claire" => Some(Box::new(BandeDessineeStyle)),
            "yonkoma" | "yonkoma_strip" | "4koma" | "4-koma" | "strip" | "newspaper" => Some(Box::new(YonkomaStripStyle)),
            "graphic_novel" | "graphic_novel_trade" | "trade_gn" | "indie_gn" | "kdp_gn" => Some(Box::new(GraphicNovelTradeStyle)),
            "storyboard" | "storyboard_animatic" | "animatic" | "previs" | "film_board" => Some(Box::new(StoryboardAnimaticStyle)),
            "zine" | "zine_minicomic" | "minicomic" | "risograph" | "a5_zine" => Some(Box::new(ZineMinicomicStyle)),
            "light_novel" | "light_novel_illustrated" | "bunkobon" | "ln" => Some(Box::new(LightNovelIllustratedStyle)),
            "children_comic" | "children_comic_reader" | "kids_comic" | "middle_grade_gn" => Some(Box::new(ChildrenComicReaderStyle)),
            "social" | "social_carousel_comic" | "carousel" | "instagram_comic" | "web_strip" => Some(Box::new(SocialCarouselComicStyle)),
            "josei" | "shojo" | "josei_shojo_manga" | "shinshoban" => Some(Box::new(JoseiShojoMangaStyle)),
            "manhua_color" | "manhua_full_color" | "color_manhua" => Some(Box::new(ManhuaFullColorStyle)),
            "infographic" | "infographic_visual_essay" | "visual_essay" | "graphic_nonfiction" => Some(Box::new(InfographicVisualEssayStyle)),
            "silent_book" | "silent_wordless_book" | "wordless" | "pantomime" => Some(Box::new(SilentWordlessBookStyle)),
            "webtoon_print" | "koma_vertical_novel" | "print_webtoon" => Some(Box::new(KomaVerticalNovelStyle)),
            "widescreen" | "mecha_scifi_widescreen" | "landscape_album" | "mecha" => Some(Box::new(MechaScifiWidescreenStyle)),
            "edu_manga" | "educational_manga_guide" | "manga_guide" | "stem_manga" => Some(Box::new(EducationalMangaGuideStyle)),
            "motion_comic" | "motion_comic_16x9" | "youtube_comic" => Some(Box::new(MotionComic16x9Style)),
            "manhwa_print" | "manhwa_print_a5" | "korean_print" => Some(Box::new(ManhwaPrintA5Style)),
            "sunday_strip" | "newspaper_sunday_strip" | "broadsheet" => Some(Box::new(NewspaperSundayStripStyle)),
            "tech_zine" | "technical_architecture_comic" | "wizard_zine" | "engineering_comic" => Some(Box::new(TechnicalArchitectureComicStyle)),
            "interactive_comic" | "interactive_choice_comic" | "cyoa_comic" | "branching_comic" => Some(Box::new(InteractiveChoiceComicStyle)),
            _ => None,
        }
    }

    /// Infers the exact sequential style profile from explicit override or `MangaProject` metadata/canvas signals.
    pub fn resolve(explicit: Option<&str>, project: &Value) -> Box<dyn MangaStyleProfile> {
        if let Some(slug) = explicit.filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("auto")) {
            if let Some(prof) = Self::from_slug(slug) {
                return prof;
            }
        }
        if let Some(fmt) = project
            .pointer("/metadata/style")
            .or_else(|| project.pointer("/metadata/format"))
            .and_then(Value::as_str)
        {
            if let Some(prof) = Self::from_slug(fmt) {
                return prof;
            }
        }
        let first_canvas = project
            .pointer("/chapters/0/pages/0/pageAssembly/canvas/aspectRatio")
            .or_else(|| project.pointer("/chapters/0/pages/0/page_assembly/canvas/aspect_ratio"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        for (needle, slug) in [
            ("webtoon", "vertical_webtoon"),
            ("scroll", "vertical_webtoon"),
            ("yonkoma", "yonkoma_strip"),
            ("4koma", "yonkoma_strip"),
            ("storyboard", "storyboard_animatic"),
            ("16:9", "storyboard_animatic"),
            ("zine", "zine_minicomic"),
            ("a5", "zine_minicomic"),
            ("bunkobon", "light_novel_illustrated"),
            ("4:5", "social_carousel_comic"),
            ("carousel", "social_carousel_comic"),
            ("shinshoban", "josei_shojo_manga"),
            ("wordless", "silent_wordless_book"),
            ("infographic", "infographic_visual_essay"),
            ("motion_comic", "motion_comic_16x9"),
            ("manga_guide", "educational_manga_guide"),
            ("widescreen", "mecha_scifi_widescreen"),
            ("sunday", "newspaper_sunday_strip"),
            ("wizard_zine", "technical_architecture_comic"),
            ("branching", "interactive_choice_comic"),
            ("kids", "children_comic_reader"),
            ("6x9", "graphic_novel_trade"),
            ("tankobon", "tankobon_manga"),
            ("bande", "bande_dessinee"),
            ("album", "bande_dessinee"),
            ("western", "western_comic"),
            ("comic", "western_comic"),
        ] {
            if first_canvas.contains(needle) {
                if let Some(prof) = Self::from_slug(slug) {
                    return prof;
                }
            }
        }
        if let Some(genres) = project.pointer("/metadata/genre").and_then(Value::as_array) {
            for g in genres.iter().filter_map(Value::as_str) {
                if let Some(prof) = Self::from_slug(g) {
                    return prof;
                }
            }
        }
        let rdir = project
            .pointer("/metadata/readingDirection")
            .or_else(|| project.pointer("/metadata/reading_direction"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if rdir == "left-to-right" {
            return Box::new(GraphicNovelTradeStyle);
        }
        Box::new(B5MangaStyle)
    }

    pub fn list_styles() -> Vec<Value> {
        vec![
            B5MangaStyle.descriptor_json(),
            TankobonMangaStyle.descriptor_json(),
            VerticalWebtoonStyle.descriptor_json(),
            WesternComicStyle.descriptor_json(),
            BandeDessineeStyle.descriptor_json(),
            YonkomaStripStyle.descriptor_json(),
            GraphicNovelTradeStyle.descriptor_json(),
            StoryboardAnimaticStyle.descriptor_json(),
            ZineMinicomicStyle.descriptor_json(),
            LightNovelIllustratedStyle.descriptor_json(),
            ChildrenComicReaderStyle.descriptor_json(),
            SocialCarouselComicStyle.descriptor_json(),
            JoseiShojoMangaStyle.descriptor_json(),
            ManhuaFullColorStyle.descriptor_json(),
            InfographicVisualEssayStyle.descriptor_json(),
            SilentWordlessBookStyle.descriptor_json(),
            KomaVerticalNovelStyle.descriptor_json(),
            MechaScifiWidescreenStyle.descriptor_json(),
            EducationalMangaGuideStyle.descriptor_json(),
            MotionComic16x9Style.descriptor_json(),
            ManhwaPrintA5Style.descriptor_json(),
            NewspaperSundayStripStyle.descriptor_json(),
            TechnicalArchitectureComicStyle.descriptor_json(),
            InteractiveChoiceComicStyle.descriptor_json(),
        ]
    }

    pub fn list_styles_compact() -> Vec<Value> {
        Self::list_styles()
            .into_iter()
            .map(|d| json!({ "style": d["style"], "dimsMm": d["pageDimensionsMm"], "dir": d["defaultReadingDirection"], "maxBubbleWords": d["maxWordsPerBubble"] }))
            .collect()
    }

    pub fn search(query: &str, limit: usize) -> Vec<Value> {
        let q = query.trim().to_ascii_lowercase();
        Self::list_styles()
            .into_iter()
            .filter(|d| {
                q.is_empty()
                    || d["style"].as_str().unwrap_or("").contains(&q)
                    || d["displayName"].as_str().unwrap_or("").to_ascii_lowercase().contains(&q)
                    || d["visualGuide"].as_str().unwrap_or("").to_ascii_lowercase().contains(&q)
            })
            .take(limit.max(1))
            .collect()
    }
}
