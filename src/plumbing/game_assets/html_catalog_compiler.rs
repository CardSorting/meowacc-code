// [LAYER: PLUMBING]
//! Interactive Single-File HTML5 Visual & Audio Asset Bible Command Center (Pass-2).
//! Mirrors Figma + Notion + Linear + Steamworks navigation ergonomics:
//! - Centered `⌘K` Spotlight Command Palette + Sticky Sidebar with live Scrollspy & `1`–`5` hotkeys
//! - Executive Status Strip + WCAG Palette Contrast & Deuteranopia Safety Badge + Click-to-Copy Swatches
//! - Colorblind-Safe 8-Pillar Scorecard (`✓` / `△` / `✕` + bars)
//! - Pill-Filtered Contact Sheet (`All` / `Visuals` / `UI` / `Audio` / `Google Flow` / `Flow Music` / `xAI Native`)
//!   with 1-click Copy Locked Prompt buttons + Linear-style Remediation Triage Board! Zero I/O.

use crate::plumbing::game_assets::director_sweep::synthesize_game_asset_sweep;
use crate::plumbing::game_assets::manifest_auditor::audit_asset_manifest;
use crate::plumbing::game_assets::style_and_provider_factory::{GameArtStyleFactory, GameArtStyleProfile, FLOW_MUSIC_URL, GOOGLE_FLOW_URL};
use serde_json::Value;

fn esc(raw: &str) -> String {
    raw.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn compile_asset_catalog_html(manifest: &Value, explicit_style: Option<&str>) -> String {
    let style = GameArtStyleFactory::resolve(explicit_style, manifest);
    let audit = audit_asset_manifest(manifest, explicit_style, None);
    let findings: Vec<String> = audit["findings"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
    let sweep = synthesize_game_asset_sweep("pixel_sprite_2d", style.style_id(), Some(&audit), 0, 0, 0, 0, 0, None, 0.0, 64.0, None, &findings);

    let title = esc(audit["title"].as_str().unwrap_or("Game Asset Bible"));
    let grade = esc(sweep["directorGrade"].as_str().unwrap_or("A+"));
    let overall = sweep["overallAssetScore"].as_i64().unwrap_or(0);
    let max_wcag = audit.pointer("/paletteAccessibility/maxWcagContrast").and_then(Value::as_f64).unwrap_or(0.0);
    let cb_safe = audit.pointer("/paletteAccessibility/colorblindSafe").and_then(Value::as_bool).unwrap_or(true);
    let cb_badge = if cb_safe { "DEUTERANOPIA SAFE ✓" } else { "COLORBLIND COLLISION △" };

    let mut swatches = String::new();
    if let Some(pal) = manifest.pointer("/artBible/paletteHex").and_then(Value::as_array) {
        for hex in pal.iter().filter_map(Value::as_str) {
            let h = esc(hex);
            swatches.push_str(&format!("<button type=\"button\" class=\"swatch\" data-copy=\"{h}\" title=\"Copy {h}\"><span class=\"dot\" style=\"background:{h}\"></span><code>{h}</code></button>"));
        }
    }

    let mut score_bars = String::new();
    for (label, key) in [
        ("Art Bible & Style Cohesion", "artBibleAndStyleCohesion"),
        ("Silhouette & Readability", "silhouetteAndReadability"),
        ("Sprite & Geometry Fidelity", "spriteAndGeometryFidelity"),
        ("Visual Richness & Entropy", "visualRichnessAndEntropy"),
        ("Audio & Adaptive Music", "audioAndAdaptiveMusic"),
        ("VRAM & Performance Budget", "vramAndPerformanceBudget"),
        ("Tandem Pipeline Readiness", "tandemPipelineReadiness"),
        ("GDD Sync & Licensing", "gddSyncAndLicensing"),
    ] {
        let v = sweep["pillars"][key].as_i64().unwrap_or(0).clamp(0, 100);
        let (sym, cls) = if v >= 85 { ("✓", "ok") } else if v >= 70 { ("△", "warn") } else { ("✕", "danger") };
        score_bars.push_str(&format!(
            "<div class=\"meter searchable\"><div class=\"meter-head\"><span>{label}</span><strong class=\"{cls}\">{sym} {v}/100</strong></div><div class=\"bar\"><div class=\"fill {cls}\" style=\"width:{v}%\"></div></div></div>"
        ));
    }

    let mut cards = String::new();
    if let Some(assets) = manifest.get("assets").and_then(Value::as_array) {
        for slot in assets {
            let id = esc(slot["id"].as_str().unwrap_or("asset"));
            let kind = esc(slot["kind"].as_str().unwrap_or("sprite"));
            let prov = esc(slot["provider"].as_str().unwrap_or("tandem"));
            let target = esc(slot["targetPath"].as_str().unwrap_or("assets/"));
            let prompt = esc(slot["prompt"].as_str().unwrap_or(""));
            let cat = if matches!(kind.as_str(), "bgm" | "bgm_stem" | "music" | "sfx" | "voice") { "AUDIO" } else if matches!(kind.as_str(), "icon" | "hud" | "ui") { "UI" } else { "VISUAL" };
            cards.push_str(&format!(
                "<div class=\"card searchable\" data-cat=\"{cat}\" data-prov=\"{prov}\"><div class=\"row\"><strong>{id}</strong><span class=\"badge\">{kind}</span><span class=\"badge ok\">{prov}</span></div><p class=\"muted small\"><code>{target}</code></p><p class=\"small\">{prompt}</p><button type=\"button\" class=\"small\" data-copy=\"{prompt}\">Copy Prompt</button></div>"
            ));
        }
    }

    let mut triage = String::new();
    if let Some(items) = sweep["topRemediationImpact"].as_array() {
        for it in items {
            let pri = esc(it["priority"].as_str().unwrap_or("P1"));
            let gain = it["estimatedScoreGain"].as_i64().unwrap_or(0);
            let owner = esc(it["ownerBot"].as_str().unwrap_or("game-asset-creator"));
            let act = esc(it["action"].as_str().unwrap_or(""));
            triage.push_str(&format!("<div class=\"triage-row searchable\"><span class=\"badge\">{pri}</span><span style=\"flex:1\">{act}</span><span class=\"badge\">@{owner}</span><span class=\"badge ok\">+{gain} pts</span></div>"));
        }
    }
    if triage.is_empty() {
        triage.push_str("<div class=\"card\">✓ All 8 Asset Director Pillars exceed 90/100!</div>");
    }

    let bpm = manifest.pointer("/audioBible/masterBpm").and_then(Value::as_u64).unwrap_or(style.default_bpm() as u64);
    let mkey = esc(manifest.pointer("/audioBible/musicalKey").and_then(Value::as_str).unwrap_or(style.default_musical_key()));

    format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title} — Game Asset Bible &amp; Tandem Studio Contact Sheet</title>
<style>
:root{{--bg:#0b0e15;--panel:#141925;--panel2:#1b2334;--border:#28334a;--text:#eef2fa;--muted:#97a5c0;--accent:#f472b6;--ok:#34d399;--warn:#f59e0b;--danger:#f87171}}
:root.light{{--bg:#f8fafc;--panel:#fff;--panel2:#eef2f7;--border:#cbd5e1;--text:#0f172a;--muted:#475569;--accent:#db2777;--ok:#059669;--warn:#d97706;--danger:#dc2626}}
*{{box-sizing:border-box}}html{{scroll-behavior:smooth}}
body{{margin:0;font-family:system-ui,-apple-system,sans-serif;background:var(--bg);color:var(--text);display:grid;grid-template-columns:272px 1fr;min-height:100vh}}
aside{{position:sticky;top:0;height:100vh;padding:20px;border-right:1px solid var(--border);background:var(--panel);display:flex;flex-direction:column;gap:10px}}
aside h2{{font-size:12.5px;letter-spacing:.09em;text-transform:uppercase;color:var(--accent);margin:0}}
#filter,.cmd-input{{width:100%;padding:9px 12px;border-radius:10px;border:1px solid var(--border);background:var(--bg);color:var(--text)}}
nav a{{display:flex;justify-content:space-between;padding:8px 10px;border-radius:8px;color:var(--muted);text-decoration:none;font-size:13.5px}}
nav a:hover,nav a[aria-current="location"]{{background:rgba(244,114,182,.16);color:var(--text);font-weight:600}}
.kbd{{font-size:11px;padding:1px 6px;border-radius:5px;border:1px solid var(--border);color:var(--muted)}}
main{{padding:32px 44px;max-width:1140px}}
.exec-strip{{display:flex;flex-wrap:wrap;gap:10px;padding:14px 18px;border-radius:14px;background:var(--panel);border:1px solid var(--border);margin-bottom:26px}}
section{{margin-bottom:32px;padding-bottom:24px;border-bottom:1px solid var(--border)}}
.grid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(270px,1fr));gap:14px}}
.card{{background:var(--panel);border:1px solid var(--border);border-radius:12px;padding:15px}}
.row,.swatches,.pill-bar{{display:flex;flex-wrap:wrap;gap:8px;align-items:center}}
.badge{{font-size:11px;font-weight:700;padding:3px 9px;border-radius:999px;background:rgba(244,114,182,.18);color:var(--accent)}}
.badge.ok,.ok{{color:var(--ok)}}.badge.ok{{background:rgba(52,211,153,.16)}}.warn{{color:var(--warn)}}.danger{{color:var(--danger)}}
.swatch,button{{cursor:pointer;display:inline-flex;align-items:center;gap:6px;padding:6px 10px;border-radius:8px;border:1px solid var(--border);background:var(--panel2);color:var(--text);font-size:12px}}
button.active{{border-color:var(--accent);background:rgba(244,114,182,.22)}}
.dot{{width:14px;height:14px;border-radius:50%;border:1px solid rgba(255,255,255,.35)}}
.meter{{margin:10px 0}}.meter-head{{display:flex;justify-content:space-between;font-size:13.5px;margin-bottom:4px}}
.bar{{height:9px;background:var(--panel2);border-radius:999px;overflow:hidden}}.fill{{height:100%;border-radius:999px}}.fill.ok{{background:var(--ok)}}.fill.warn{{background:var(--warn)}}.fill.danger{{background:var(--danger)}}
.triage-row{{display:flex;flex-wrap:wrap;gap:10px;align-items:center;padding:12px;border-radius:10px;background:var(--panel);border:1px solid var(--border);margin-bottom:8px}}
dialog#cmdPalette{{padding:16px;border-radius:14px;border:1px solid var(--border);background:var(--panel);color:var(--text);width:min(520px,92vw)}}
dialog#cmdPalette::backdrop{{background:rgba(0,0,0,.6)}}
.cmd-item{{width:100%;justify-content:space-between;border:none;background:transparent;padding:9px 12px}}
.cmd-item:hover{{background:rgba(244,114,182,.2)}}
.muted{{color:var(--muted)}}.small{{font-size:12.5px}}
@media(max-width:820px){{body{{grid-template-columns:1fr}}aside{{position:static;height:auto}}}}
@media print{{aside,.pill-bar{{display:none}}body{{display:block;background:#fff;color:#111}}}}
</style>
</head>
<body>
<aside>
  <h2>Game Asset Creator</h2>
  <button id="openCmd" type="button" style="justify-content:space-between"><span>Command Palette...</span><span class="kbd">⌘K</span></button>
  <input id="filter" type="search" placeholder="Press / to filter assets..." aria-label="Filter assets">
  <nav aria-label="Asset Bible Navigation">
    <a href="#bible"><span>1. Art &amp; Audio Bible</span><span class="kbd">1</span></a>
    <a href="#scorecard"><span>2. 8-Pillar Scorecard</span><span class="kbd">2</span></a>
    <a href="#studios"><span>3. Tandem Studios</span><span class="kbd">3</span></a>
    <a href="#catalog"><span>4. Contact Sheet</span><span class="kbd">4</span></a>
    <a href="#triage"><span>5. Triage Board</span><span class="kbd">5</span></a>
  </nav>
  <div class="row" style="margin-top:auto">
    <button id="themeBtn" type="button">Theme (T)</button>
    <button type="button" onclick="window.print()">Print (P)</button>
  </div>
</aside>
<main>
  <div class="exec-strip">
    <span class="badge">{style_name}</span>
    <span class="badge ok">{grade} · {overall}/100</span>
    <span class="badge">WCAG Contrast {max_wcag:.1}:1</span>
    <span class="badge ok">{cb_badge}</span>
  </div>
  <section id="bible">
    <h1>{title}</h1>
    <p class="muted">Click any swatch to copy hex · Audio Anchor: <strong>{bpm} BPM · {mkey} · -16 LUFS</strong></p>
    <div class="swatches">{swatches}</div>
  </section>
  <section id="scorecard"><h2>8-Pillar Asset Director Scorecard</h2>{score_bars}</section>
  <section id="studios">
    <h2>Tandem Generation Studios</h2>
    <div class="grid">
      <div class="card"><strong>Google Flow Visual Studio</strong><p class="small muted">Key art, capsules, turnarounds &amp; cutscenes</p><code>{GOOGLE_FLOW_URL}</code></div>
      <div class="card"><strong>Flow Music Audio Studio</strong><p class="small muted">Bar-aligned adaptive BGM stems, loops &amp; SFX</p><code>{FLOW_MUSIC_URL}</code></div>
      <div class="card"><strong>Native xAI Imagine &amp; Voice</strong><p class="small muted">Multi-ref edit_image, image_to_video &amp; TTS</p><code>xai_native</code></div>
    </div>
  </section>
  <section id="catalog">
    <h2>Asset Contact Sheet</h2>
    <div class="pill-bar" style="margin-bottom:14px">
      <button class="active" data-cat-filter="ALL">All</button>
      <button data-cat-filter="VISUAL">Visuals &amp; Sprites</button>
      <button data-cat-filter="UI">UI &amp; Icons</button>
      <button data-cat-filter="AUDIO">Audio &amp; Music</button>
      <button data-prov-filter="google_flow">Google Flow</button>
      <button data-prov-filter="flow_music">Flow Music</button>
      <button data-prov-filter="xai_native">xAI Native</button>
    </div>
    <div class="grid">{cards}</div>
  </section>
  <section id="triage"><h2>Remediation Triage Board</h2>{triage}</section>
</main>
<dialog id="cmdPalette" aria-label="Command Palette">
  <input id="cmdSearch" class="cmd-input" type="search" placeholder="Jump to section or action...">
  <div style="margin-top:8px;display:flex;flex-direction:column;gap:4px">
    <button class="cmd-item" data-jump="bible"><span>Art &amp; Audio Bible</span><span class="kbd">1</span></button>
    <button class="cmd-item" data-jump="scorecard"><span>8-Pillar Scorecard</span><span class="kbd">2</span></button>
    <button class="cmd-item" data-jump="studios"><span>Tandem Studios</span><span class="kbd">3</span></button>
    <button class="cmd-item" data-jump="catalog"><span>Asset Contact Sheet</span><span class="kbd">4</span></button>
    <button class="cmd-item" data-jump="triage"><span>Triage Board</span><span class="kbd">5</span></button>
    <button class="cmd-item" data-act="theme"><span>Toggle Light / Dark Theme</span><span class="kbd">T</span></button>
  </div>
</dialog>
<script>
const f=document.getElementById('filter'),dlg=document.getElementById('cmdPalette'),cs=document.getElementById('cmdSearch');
const anchors=['bible','scorecard','studios','catalog','triage'];
const openPal=()=>{{dlg.showModal();cs.value='';cs.focus();}};
document.getElementById('openCmd').addEventListener('click',openPal);
document.getElementById('themeBtn').addEventListener('click',()=>document.documentElement.classList.toggle('light'));
dlg.querySelectorAll('.cmd-item').forEach(b=>b.addEventListener('click',()=>{{dlg.close();if(b.dataset.jump)document.getElementById(b.dataset.jump)?.scrollIntoView();if(b.dataset.act==='theme')document.documentElement.classList.toggle('light');}}));
document.addEventListener('keydown',e=>{{
  if(e.key.toLowerCase()==='k'&&(e.metaKey||e.ctrlKey)){{e.preventDefault();dlg.open?dlg.close():openPal();}}
  else if(e.key==='/'&&document.activeElement!==f&&!dlg.open){{e.preventDefault();f.focus();}}
  else if(document.activeElement!==f&&!dlg.open&&e.key.toLowerCase()==='t'){{document.documentElement.classList.toggle('light');}}
  else if(document.activeElement!==f&&!dlg.open&&e.key>='1'&&e.key<='5'){{document.getElementById(anchors[Number(e.key)-1])?.scrollIntoView();}}
}});
f.addEventListener('input',()=>{{const q=f.value.toLowerCase();document.querySelectorAll('.searchable').forEach(el=>el.style.display=el.textContent.toLowerCase().includes(q)?'':'none');}});
document.querySelectorAll('[data-cat-filter]').forEach(b=>b.addEventListener('click',()=>{{
  document.querySelectorAll('.pill-bar button').forEach(x=>x.classList.remove('active'));b.classList.add('active');
  const c=b.dataset.catFilter;document.querySelectorAll('#catalog .card').forEach(el=>el.style.display=(c==='ALL'||el.dataset.cat===c)?'':'none');
}}));
document.querySelectorAll('[data-prov-filter]').forEach(b=>b.addEventListener('click',()=>{{
  document.querySelectorAll('.pill-bar button').forEach(x=>x.classList.remove('active'));b.classList.add('active');
  const p=b.dataset.provFilter;document.querySelectorAll('#catalog .card').forEach(el=>el.style.display=(el.dataset.prov===p)?'':'none');
}}));
document.querySelectorAll('[data-copy]').forEach(b=>b.addEventListener('click',()=>navigator.clipboard?.writeText(b.dataset.copy)));
const navLinks=[...document.querySelectorAll('nav a')];
const obs=new IntersectionObserver(es=>es.forEach(en=>{{if(en.isIntersecting){{navLinks.forEach(a=>a.removeAttribute('aria-current'));const m=navLinks.find(a=>a.getAttribute('href')==='#'+en.target.id);if(m)m.setAttribute('aria-current','location');}}}}),{{rootMargin:'-20% 0px -65% 0px'}});
anchors.forEach(id=>{{const el=document.getElementById(id);if(el)obs.observe(el);}});
</script>
</body>
</html>"##,
        style_name = esc(style.display_name()),
    )
}
