// [LAYER: PLUMBING]
//! 8-Pillar Game Asset Director Sweep Synthesizer, Asset Production Readiness Gate,
//! `statusBanner`, Delta-Aware `topRemediationImpact`, and `compare_asset_sweeps`. Zero I/O.

use serde_json::{json, Value};

fn score_i32(v: Option<&Value>, ptr: &str, default: i32) -> i32 {
    v.and_then(|x| x.pointer(ptr))
        .and_then(Value::as_i64)
        .map(|n| n as i32)
        .unwrap_or(default)
}

fn grade_from_score(passed: bool, score: i32) -> &'static str {
    if passed && score >= 95 {
        "S+ STUDIO_SHOWCASE"
    } else if passed && score >= 88 {
        "A+ SHIP_READY"
    } else if passed && score >= 80 {
        "A VERTICAL_SLICE_POLISHED"
    } else if passed && score >= 70 {
        "B NEEDS_ASSET_POLISH"
    } else {
        "C REWORK_REQUIRED"
    }
}

fn asset_gate(passed: bool, score: i32, media_count: usize, flat_count: usize) -> &'static str {
    if !passed || score < 55 {
        "ASSET_REWORK"
    } else if media_count == 0 {
        "MANIFEST_DRAFT"
    } else if flat_count > 0 {
        "PLACEHOLDER_BLOCKOUT"
    } else if score >= 90 {
        "GOLD_MASTER_ASSETS"
    } else if score >= 82 {
        "BETA_ASSET_COMPLETE"
    } else {
        "VERTICAL_SLICE_ART_LOCK"
    }
}

/// Synthesizes the 8-Pillar Game Asset Director Sweep unifying the GLXB manifest audit,
/// binary PNG/WebP/WAV/OGG inspection, adaptive stem parity, VRAM budget, and `heav3ns_pass` UI health.
#[allow(clippy::too_many_arguments)]
pub fn synthesize_game_asset_sweep(
    domain_slug: &str,
    style_slug: &str,
    manifest_audit: Option<&Value>,
    image_count: usize,
    flat_image_count: usize,
    non_pot_count: usize,
    missing_alpha_count: usize,
    audio_count: usize,
    stem_parity: Option<&Value>,
    total_vram_mb: f64,
    vram_budget_mb: f64,
    design_health: Option<&Value>,
    blocking_findings: &[String],
) -> Value {
    let mut notes: Vec<String> = Vec::new();
    let mut impact_items: Vec<(i32, Value)> = Vec::new();

    let mut p_art = score_i32(manifest_audit, "/scores/artBibleAndStyleCohesion", 72);
    let mut p_sil = score_i32(manifest_audit, "/scores/silhouetteAndReadability", 84);
    let mut p_geom: i32 = 100;
    let mut p_rich: i32 = 100;
    let mut p_aud = score_i32(manifest_audit, "/scores/audioAndAdaptiveMusic", 82);
    let mut p_vram: i32 = 100;
    let p_tandem = score_i32(manifest_audit, "/scores/tandemPipelineReadiness", 75);
    let mut p_sync = score_i32(manifest_audit, "/scores/gddSyncAndLicensing", 82);

    if let Some(m) = manifest_audit {
        if let Some(arr) = m["directorCritique"].as_array() {
            for c in arr.iter().filter_map(Value::as_str) {
                notes.push(c.to_string());
            }
        }
    } else {
        p_art = p_art.min(62);
        notes.push("[P1 POLISH · Asset Manifest] Missing assets/game_asset_manifest.jsonb; run game_asset_audit(action='scaffold_manifest') to lock Art & Audio Bible".to_string());
    }

    if missing_alpha_count > 0 {
        p_sil -= (missing_alpha_count as i32 * 14).min(36);
        notes.push(format!("[P0 BLOCKER · Alpha Channel] {missing_alpha_count} sprite/UI image(s) lack RGBA transparency"));
    }
    if non_pot_count > 0 && (domain_slug == "pixel_sprite_2d" || domain_slug == "pbr_3d_materials") {
        p_geom -= (non_pot_count as i32 * 8).min(24);
        notes.push(format!("[P1 POLISH · POT Atlas] {non_pot_count} texture(s) are not Power-of-Two dimensions"));
    }
    if flat_image_count > 0 {
        p_rich -= (flat_image_count as i32 * 18).min(50);
        notes.push(format!("[P1 POLISH · Visual Richness] {flat_image_count}/{image_count} image(s) look like flat low-entropy placeholders; regenerate via Google Flow (flow.google.com) or xai_native"));
    }
    if total_vram_mb > vram_budget_mb {
        p_vram -= 28;
        notes.push(format!("[P1 POLISH · VRAM Budget] Estimated GPU VRAM {total_vram_mb:.1} MB exceeds domain ceiling {vram_budget_mb:.1} MB; downscale/pack atlases"));
    }
    if let Some(sp) = stem_parity {
        if sp["verticalRemixSynced"].as_bool() == Some(false) {
            p_aud -= 22;
            notes.push(format!(
                "[P1 POLISH · Adaptive Stems] WAV BGM stems drift by {:.2}s (>0.5s); regenerate bar-aligned stems on Flow Music (flowmusic.app)",
                sp["maxDurationDriftSec"].as_f64().unwrap_or(0.0)
            ));
        }
    }
    if domain_slug == "audio_music" && audio_count == 0 {
        p_aud -= 35;
    }

    let mut design_clean = true;
    if let Some(dh) = design_health {
        if dh["filesScanned"].as_u64().unwrap_or(0) > 0 && dh["errorCount"].as_u64().unwrap_or(0) > 0 {
            design_clean = false;
            p_sil = p_sil.min(72);
            notes.push("[P0 BLOCKER · UI Contrast] heav3ns_pass reported blocking HUD/UI contrast errors".to_string());
        }
    }

    for f in blocking_findings {
        p_sync -= 12;
        notes.insert(0, format!("[P0 BLOCKER · Game Assets] {f}"));
        impact_items.push((18, json!({
            "priority": "P0",
            "estimatedScoreGain": 18,
            "pillar": "gddSyncAndLicensing",
            "ownerBot": "game-asset-creator",
            "action": f,
        })));
    }

    let p_art = p_art.clamp(0, 100);
    let p_sil = p_sil.clamp(0, 100);
    let p_geom = p_geom.clamp(0, 100);
    let p_rich = p_rich.clamp(0, 100);
    let p_aud = p_aud.clamp(0, 100);
    let p_vram = p_vram.clamp(0, 100);
    let p_tandem = p_tandem.clamp(0, 100);
    let p_sync = p_sync.clamp(0, 100);

    for (name, val, owner, hint) in [
        ("artBibleAndStyleCohesion", p_art, "game-asset-creator", "Lock 5-hex palette, lighting, camera & style_anchor.png in assets/game_asset_manifest.jsonb"),
        ("silhouetteAndReadability", p_sil, "game-asset-creator", "Ensure RGBA transparency & colorblind-safe silhouette separation on sprites/HUD"),
        ("spriteAndGeometryFidelity", p_geom, "game-asset-creator", "Align sprite sheets & PBR maps to Power-of-Two dimensions & exact frame divisibility"),
        ("visualRichnessAndEntropy", p_rich, "game-asset-creator", "Replace flat placeholders via Google Flow (flow.google.com) or xai_native(action='edit_image')"),
        ("audioAndAdaptiveMusic", p_aud, "game-asset-creator", "Generate bar-synced adaptive BGM stems & SFX via Flow Music (flowmusic.app) + xai_native TTS"),
        ("vramAndPerformanceBudget", p_vram, "code-architect", "Pack textures into POT atlases and keep total RGBA8 VRAM under domain budget"),
        ("tandemPipelineReadiness", p_tandem, "game-asset-creator", "Run compile_prompt_pack to bind every slot to Google Flow / Flow Music / xai_native routes"),
        ("gddSyncAndLicensing", p_sync, "game-director", "Sync manifest slots with design/game_design_bible.jsonb archetypes & verify provenance tags"),
    ] {
        if val < 90 {
            let gain = ((100 - val) / 3).max(3);
            impact_items.push((gain, json!({
                "priority": if val < 70 { "P0" } else if val < 85 { "P1" } else { "P2" },
                "estimatedScoreGain": gain,
                "pillar": name,
                "currentScore": val,
                "ownerBot": owner,
                "action": hint,
            })));
        }
    }
    impact_items.sort_by(|a, b| b.0.cmp(&a.0));
    let top_remediation: Vec<Value> = impact_items.into_iter().take(5).map(|(_, v)| v).collect();

    let mut overall = ((p_art as f64 * 0.15)
        + (p_sil as f64 * 0.14)
        + (p_geom as f64 * 0.13)
        + (p_rich as f64 * 0.13)
        + (p_aud as f64 * 0.14)
        + (p_vram as f64 * 0.10)
        + (p_tandem as f64 * 0.11)
        + (p_sync as f64 * 0.10))
        .round() as i32;
    if !blocking_findings.is_empty() {
        overall = overall.min(68);
    } else if !design_clean {
        overall = overall.min(76);
    }
    let overall = overall.clamp(0, 100);
    let passed = blocking_findings.is_empty() && design_clean;
    let grade = grade_from_score(passed, overall);
    let gate = asset_gate(passed, overall, image_count + audio_count, flat_image_count);
    let status_banner = format!(
        "[{grade} · {overall}/100 · {gate}] {domain_slug}/{style_slug} — {image_count} img · {audio_count} audio · VRAM {total_vram_mb:.1}/{vram_budget_mb:.0}MB · {} blocker(s)",
        blocking_findings.len()
    );

    json!({
        "statusBanner": status_banner,
        "domain": domain_slug,
        "style": style_slug,
        "directorGrade": grade,
        "assetReadinessGate": gate,
        "overallAssetScore": overall,
        "telemetry": {
            "imagesAudited": image_count,
            "flatPlaceholders": flat_image_count,
            "audioAudited": audio_count,
            "estimatedTotalVramMb": (total_vram_mb * 100.0).round() / 100.0,
            "vramBudgetMb": vram_budget_mb,
            "adaptiveStemParity": stem_parity.cloned().unwrap_or(Value::Null),
        },
        "pillars": {
            "artBibleAndStyleCohesion": p_art,
            "silhouetteAndReadability": p_sil,
            "spriteAndGeometryFidelity": p_geom,
            "visualRichnessAndEntropy": p_rich,
            "audioAndAdaptiveMusic": p_aud,
            "vramAndPerformanceBudget": p_vram,
            "tandemPipelineReadiness": p_tandem,
            "gddSyncAndLicensing": p_sync,
        },
        "topRemediationImpact": top_remediation,
        "directorNotes": notes,
    })
}

/// Compares baseline vs. post-iteration Asset Director Sweeps to prove non-regression & craft lift.
pub fn compare_asset_sweeps(before: &Value, after: &Value) -> Value {
    let bs = before.get("directorSweep").unwrap_or(before);
    let asw = after.get("directorSweep").unwrap_or(after);
    let b_score = bs["overallAssetScore"].as_i64().unwrap_or(0);
    let a_score = asw["overallAssetScore"].as_i64().unwrap_or(0);
    let delta = a_score - b_score;
    let b_blk = before.get("findings").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
    let a_blk = after.get("findings").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);

    let mut pillar_deltas = serde_json::Map::new();
    for k in [
        "artBibleAndStyleCohesion",
        "silhouetteAndReadability",
        "spriteAndGeometryFidelity",
        "visualRichnessAndEntropy",
        "audioAndAdaptiveMusic",
        "vramAndPerformanceBudget",
        "tandemPipelineReadiness",
        "gddSyncAndLicensing",
    ] {
        let bv = bs.pointer(&format!("/pillars/{k}")).and_then(Value::as_i64).unwrap_or(0);
        let av = asw.pointer(&format!("/pillars/{k}")).and_then(Value::as_i64).unwrap_or(0);
        pillar_deltas.insert(k.to_string(), json!({ "before": bv, "after": av, "delta": av - bv }));
    }
    let verdict = if a_blk > b_blk || delta < 0 { "REGRESSED" } else if delta > 0 || a_blk < b_blk { "IMPROVED" } else { "UNCHANGED" };
    json!({
        "action": "compare_sweeps",
        "verdict": verdict,
        "nonRegressionPassed": verdict != "REGRESSED",
        "overallScore": { "before": b_score, "after": a_score, "delta": delta },
        "blockingFindings": { "before": b_blk, "after": a_blk, "delta": (a_blk as i64) - (b_blk as i64) },
        "gradeTransition": { "before": bs["directorGrade"], "after": asw["directorGrade"] },
        "pillarDeltas": pillar_deltas,
    })
}
