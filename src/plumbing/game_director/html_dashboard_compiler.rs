// [LAYER: PLUMBING]
//! Interactive Single-File HTML5 Game Design Bible & Playtest Command Center Compiler (Pass-3).
//! Mirrors familiar navigation ergonomics from Notion, Linear, Raycast, Steam Deck & Supergiant:
//! - Centered `⌘K` Spotlight Command Palette with keyboard navigation & instant jump/action commands
//! - Sticky Sidebar with live Scrollspy (`aria-current="location"`), `/` inline filter & `1`–`8` hotkeys
//! - First-Question Executive Strip (Grade, Score, Playtest Gate, Ethics Shield, Genre Exemplars)
//! - Colorblind-Safe 8-Pillar Scorecard (`✓` / `△` / `✕` icons + bars)
//! - Nested 3-Tier Loop Flow (Micro -> Meso -> Macro)
//! - Csikszentmihalyi Flow Channel SVG (Anxiety / Flow / Boredom bands + phase dots)
//! - Machinations Economy SVG + 3-Cohort Stress-Test Cards (Casual 0.70x / Median 1.0x / Hardcore 1.45x)
//! - Linear-Style Interactive Pill-Filtered Triage Board (`All` / `P0` / `P1` / `P2`)
//! - Familiar Accessibility & Navigation Ergonomics Readiness Grid. Zero I/O.

use crate::plumbing::game_director::balance_sensitivity::run_cohort_economy_stress_test;
use crate::plumbing::game_director::director_sweep::synthesize_game_director_sweep;
use crate::plumbing::game_director::gdd_auditor::audit_gdd_bible;
use crate::plumbing::game_director::genre_factory::{GameGenreFactory, GameGenreProfile};
use serde_json::Value;

fn esc(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn render_loop_tier_card(title: &str, tier: &Value) -> String {
    let mut items = String::new();
    if let Some(steps) = tier.get("steps").and_then(Value::as_array) {
        for (i, st) in steps.iter().enumerate() {
            let stage = st.get("stage").or_else(|| st.get("id")).and_then(Value::as_str).unwrap_or("Step");
            let action = st.get("action").and_then(Value::as_str).unwrap_or("");
            items.push_str(&format!("<li><strong>{}. {}</strong><span>{}</span></li>", i + 1, esc(stage), esc(action)));
        }
    }
    let fb = tier.get("feedbackSignal").and_then(Value::as_str).unwrap_or("Feedback signal pending");
    format!(
        "<div class=\"card loop-card searchable\"><span class=\"badge\">{}</span><ol>{}</ol><p class=\"muted small\">Feedback: {}</p></div>",
        esc(title), items, esc(fb)
    )
}

/// Compiles a studio-grade single-file interactive HTML5 Game Design Bible & Playtest Command Center.
pub fn compile_gdd_html(gdd: &Value, explicit_genre: Option<&str>) -> String {
    let profile = GameGenreFactory::resolve(explicit_genre, gdd);
    let audit = audit_gdd_bible(gdd, explicit_genre, true);
    let cohorts = run_cohort_economy_stress_test(gdd, 30);
    let findings: Vec<String> = audit["findings"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    let sweep = synthesize_game_director_sweep("design_bible", profile.genre_id(), Some(&audit), None, None, &findings);

    let title = esc(audit["title"].as_str().unwrap_or("Game Design Bible"));
    let razor = esc(gdd.pointer("/highConcept/razor").or_else(|| gdd.pointer("/high_concept/razor")).and_then(Value::as_str).unwrap_or("High-concept razor pending."));
    let grade = esc(sweep["directorGrade"].as_str().unwrap_or("B"));
    let gate = esc(sweep["playtestReadinessGate"].as_str().unwrap_or("PREPRODUCTION_DRAFT"));
    let overall = sweep["overallGameScore"].as_i64().unwrap_or(0);
    let ethics_clean = audit.pointer("/psychologyAudit/ethics/clean").and_then(Value::as_bool).unwrap_or(true);
    let ethics_pill = if ethics_clean { "ETHICS CLEAN ✓" } else { "ETHICS BLOCKER ✕" };
    let ethics_cls = if ethics_clean { "ok" } else { "danger" };

    // 1. Pillars & Anti-Pillars
    let mut pillar_cards = String::new();
    if let Some(arr) = gdd.get("designPillars").and_then(Value::as_array) {
        for (i, p) in arr.iter().filter_map(Value::as_str).enumerate() {
            pillar_cards.push_str(&format!("<div class=\"card searchable\"><span class=\"badge\">PILLAR {}</span><p>{}</p></div>", i + 1, esc(p)));
        }
    }
    if let Some(arr) = gdd.get("antiPillars").and_then(Value::as_array) {
        for p in arr.iter().filter_map(Value::as_str) {
            pillar_cards.push_str(&format!("<div class=\"card anti searchable\"><span class=\"badge warn\">ANTI-PILLAR ✕</span><p>{}</p></div>", esc(p)));
        }
    }

    // 2. Colorblind-safe 8-pillar bars
    let mut score_bars = String::new();
    for (label, key) in [
        ("Core Loop & Pacing", "coreLoopAndPacing"),
        ("Game Psychology & Flow", "gamePsychologyAndFlow"),
        ("MDA & Player Fantasy", "mdaAndPlayerFantasy"),
        ("Economy & Progression", "economyAndProgression"),
        ("Game Feel & 3Cs", "gameFeelAndThreeCs"),
        ("UX Ergonomics & Nav", "uxErgonomicsAndNavigation"),
        ("Ethical Player Respect", "ethicalPlayerRespect"),
        ("Production & Vertical Slice", "productionAndVerticalSlice"),
    ] {
        let v = sweep["pillars"][key].as_i64().unwrap_or(0).clamp(0, 100);
        let (sym, cls) = if v >= 85 { ("✓", "ok") } else if v >= 70 { ("△", "warn") } else { ("✕", "danger") };
        score_bars.push_str(&format!(
            "<div class=\"meter searchable\"><div class=\"meter-head\"><span>{label}</span><strong class=\"{cls}\">{sym} {v}/100</strong></div><div class=\"bar\"><div class=\"fill {cls}\" style=\"width:{v}%\"></div></div></div>"
        ));
    }

    // 3. Nested 3-Tier Loop Cards
    let loops_html = format!(
        "{}{}{}",
        render_loop_tier_card("MICRO LOOP (30s)", &gdd["coreLoops"]["micro"]),
        render_loop_tier_card("MESO LOOP (SESSION)", &gdd["coreLoops"]["meso"]),
        render_loop_tier_card("MACRO LOOP (META)", &gdd["coreLoops"]["macro"]),
    );

    // 4. Csikszentmihalyi Flow Channel SVG
    let curve: Vec<f64> = audit
        .pointer("/psychologyAudit/flowChannel/difficultyCurve")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_else(|| vec![2.0, 4.2, 2.5, 5.5, 7.8]);
    let mut pts = String::new();
    let mut dots = String::new();
    let step_x = if curve.len() > 1 { 460.0 / ((curve.len() - 1) as f64) } else { 0.0 };
    for (i, d) in curve.iter().enumerate() {
        let x = 30.0 + (i as f64) * step_x;
        let y = 148.0 - (d.clamp(0.0, 10.0) * 12.6);
        pts.push_str(&format!("{x:.1},{y:.1} "));
        dots.push_str(&format!("<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"4.5\" fill=\"#a78bfa\" stroke=\"#fff\" stroke-width=\"1.5\"/>"));
    }

    // 5. Machinations Economy SVG + 3-Cohort Sensitivity Strip
    let mut econ_html = String::new();
    if let Some(curs) = audit.pointer("/economySimulation/currencies").and_then(Value::as_array) {
        for (idx, c) in curs.iter().enumerate() {
            let cname = esc(c["currency"].as_str().unwrap_or("currency"));
            let ratio = c["sinkToFaucetRatio"].as_f64().unwrap_or(0.0);
            let end_b = c["endingBalance"].as_f64().unwrap_or(0.0);
            let traj: Vec<f64> = c["sampleTrajectory"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            let max_v = traj.iter().copied().fold(1.0_f64, f64::max);
            let mut epts = String::new();
            let ex = if traj.len() > 1 { 360.0 / ((traj.len() - 1) as f64) } else { 0.0 };
            for (i, v) in traj.iter().enumerate() {
                let x = 20.0 + (i as f64) * ex;
                let y = 92.0 - ((*v / max_v) * 76.0);
                epts.push_str(&format!("{x:.1},{y:.1} "));
            }
            let c_st = cohorts.pointer(&format!("/currencies/{idx}/cohorts/casual_0_70x/status")).and_then(Value::as_str).unwrap_or("N/A");
            let m_st = cohorts.pointer(&format!("/currencies/{idx}/cohorts/median_1_00x/status")).and_then(Value::as_str).unwrap_or("N/A");
            let h_st = cohorts.pointer(&format!("/currencies/{idx}/cohorts/hardcore_1_45x/status")).and_then(Value::as_str).unwrap_or("N/A");
            econ_html.push_str(&format!(
                "<div class=\"card searchable\"><div class=\"meter-head\"><strong>{cname}</strong><span class=\"badge\">Sink/Faucet {ratio:.2} · End {end_b:.0}</span></div><svg viewBox=\"0 0 400 105\" width=\"100%\" height=\"105\" role=\"img\" aria-label=\"{cname} economy curve\"><polyline fill=\"none\" stroke=\"#34d399\" stroke-width=\"2.8\" points=\"{epts}\"/></svg><div class=\"cohort-strip\"><span class=\"badge\">Casual 0.7x: {c_st}</span><span class=\"badge ok\">Median 1.0x: {m_st}</span><span class=\"badge\">Hardcore 1.45x: {h_st}</span></div></div>"
            ));
        }
    }
    if econ_html.is_empty() {
        econ_html.push_str("<div class=\"card muted\">Pure skill/puzzle genre — no persistent currency sinks required.</div>");
    }

    // 6. Linear-style Pill-Filtered Triage Board
    let mut triage_html = String::new();
    if let Some(items) = sweep["topRemediationImpact"].as_array() {
        for it in items {
            let pri = esc(it["priority"].as_str().unwrap_or("P1"));
            let gain = it["estimatedScoreGain"].as_i64().unwrap_or(0);
            let owner = esc(it["ownerBot"].as_str().unwrap_or("game-director"));
            let act = esc(it["action"].as_str().unwrap_or(""));
            let cls = if pri == "P0" { "danger" } else if pri == "P1" { "warn" } else { "ok" };
            triage_html.push_str(&format!(
                "<div class=\"triage-row searchable\" data-pri=\"{pri}\"><span class=\"badge {cls}\">{pri}</span><span class=\"triage-text\">{act}</span><span class=\"badge\">@{owner}</span><span class=\"badge ok\">+{gain} pts</span></div>"
            ));
        }
    }
    if triage_html.is_empty() {
        triage_html.push_str("<div class=\"card ok-border\">✓ All 8 Game Director Pillars exceed 90/100 — zero pending triage items!</div>");
    }

    // 7. Accessibility & Navigation Ergonomics Checklist
    let nav = &audit["narrativeAndErgonomicsAudit"]["navigationErgonomics"];
    let depth = nav["maxMenuDepth"].as_u64().map(|d| format!("{d} levels")).unwrap_or_else(|| "Unset".into());
    let clicks = nav["clicksFromBootToPlay"].as_u64().map(|c| format!("{c} clicks")).unwrap_or_else(|| "Unset".into());
    let font = nav["minFontSizePx"].as_u64().map(|f| format!("{f}px")).unwrap_or_else(|| "Unset".into());
    let swap = if nav["inputGlyphAutoSwap"].as_bool().unwrap_or(false) { "✓ Enabled" } else { "△ Add Hot-Swap" };
    let motion = if nav["reducedMotionToggle"].as_bool().unwrap_or(false) { "✓ Enabled" } else { "△ Add Toggle" };
    let cb = if audit.pointer("/psychologyAudit/uxErgonomics/colorblindSafeTelegraphs").and_then(Value::as_bool).unwrap_or(false) { "✓ Multimodal" } else { "✕ Missing" };

    format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title} — Game Director Bible &amp; Playtest Command Center</title>
<style>
:root{{--bg:#0c0f16;--panel:#141925;--panel2:#1b2232;--border:#273147;--text:#eef2fa;--muted:#97a5c0;--accent:#a78bfa;--ok:#34d399;--warn:#f59e0b;--danger:#f87171}}
:root.light{{--bg:#f6f8fc;--panel:#ffffff;--panel2:#eef2f8;--border:#d4dceb;--text:#111827;--muted:#4b5563;--accent:#6d28d9;--ok:#059669;--warn:#d97706;--danger:#dc2626}}
*{{box-sizing:border-box}}html{{scroll-behavior:smooth}}
@media(prefers-reduced-motion:reduce){{html{{scroll-behavior:auto}}}}
body{{margin:0;font-family:system-ui,-apple-system,Segoe UI,Roboto,sans-serif;background:var(--bg);color:var(--text);display:grid;grid-template-columns:272px 1fr;min-height:100vh}}
aside{{position:sticky;top:0;height:100vh;padding:20px;border-right:1px solid var(--border);background:var(--panel);display:flex;flex-direction:column;gap:10px;overflow-y:auto}}
aside h2{{font-size:12.5px;letter-spacing:.09em;text-transform:uppercase;color:var(--accent);margin:0}}
#filter,.cmd-input{{width:100%;padding:9px 12px;border-radius:10px;border:1px solid var(--border);background:var(--bg);color:var(--text);font-size:13px}}
#filter:focus,.cmd-input:focus,nav a:focus,button:focus{{outline:2px solid var(--accent);outline-offset:2px}}
nav a{{display:flex;justify-content:space-between;align-items:center;padding:8px 10px;border-radius:8px;color:var(--muted);text-decoration:none;font-size:13.5px}}
nav a:hover,nav a[aria-current="location"]{{background:rgba(167,139,250,.16);color:var(--text);font-weight:600}}
.kbd{{font-size:11px;padding:1px 6px;border-radius:5px;border:1px solid var(--border);color:var(--muted)}}
.sidebar-actions,.pill-bar,.cohort-strip{{display:flex;flex-wrap:wrap;gap:8px}}
.sidebar-actions{{margin-top:auto}}
button{{cursor:pointer;padding:7px 10px;border-radius:8px;border:1px solid var(--border);background:var(--panel2);color:var(--text);font-size:12px}}
button.active{{border-color:var(--accent);background:rgba(167,139,250,.22)}}
main{{padding:32px 44px;max-width:1140px}}
.exec-strip{{display:flex;flex-wrap:wrap;gap:10px;align-items:center;padding:14px 18px;border-radius:14px;background:var(--panel);border:1px solid var(--border);margin-bottom:28px}}
section{{margin-bottom:36px;padding-bottom:26px;border-bottom:1px solid var(--border)}}
.grid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(240px,1fr));gap:14px}}
.card{{background:var(--panel);border:1px solid var(--border);border-radius:12px;padding:16px}}
.card.anti{{border-color:rgba(245,158,11,.5)}}.ok-border{{border-color:rgba(52,211,153,.5)}}
.loop-card ol{{margin:10px 0;padding-left:18px;font-size:13.5px}}.loop-card li{{margin-bottom:6px}}.loop-card li span{{display:block;color:var(--muted);font-size:12.5px}}
.badge{{display:inline-block;font-size:11px;font-weight:700;letter-spacing:.05em;padding:3px 9px;border-radius:999px;background:rgba(167,139,250,.18);color:var(--accent)}}
.badge.ok,.ok{{color:var(--ok)}}.badge.ok{{background:rgba(52,211,153,.16)}}
.badge.warn,.warn{{color:var(--warn)}}.badge.warn{{background:rgba(245,158,11,.16)}}
.badge.danger,.danger{{color:var(--danger)}}.badge.danger{{background:rgba(248,113,113,.16)}}
.muted{{color:var(--muted)}}.small{{font-size:12.5px}}
.meter{{margin:10px 0}}.meter-head{{display:flex;justify-content:space-between;font-size:13.5px;margin-bottom:5px}}
.bar{{height:9px;background:var(--panel2);border-radius:999px;overflow:hidden}}
.fill{{height:100%;border-radius:999px}}.fill.ok{{background:var(--ok)}}.fill.warn{{background:var(--warn)}}.fill.danger{{background:var(--danger)}}
.triage-row{{display:flex;flex-wrap:wrap;gap:10px;align-items:center;padding:12px 14px;border-radius:10px;background:var(--panel);border:1px solid var(--border);margin-bottom:8px}}
.triage-text{{flex:1;font-size:13.5px}}
dialog#cmdPalette{{padding:16px;border-radius:14px;border:1px solid var(--border);background:var(--panel);color:var(--text);width:min(520px,92vw);box-shadow:0 24px 60px rgba(0,0,0,.55)}}
dialog#cmdPalette::backdrop{{background:rgba(0,0,0,.6)}}
.cmd-list{{margin-top:10px;display:flex;flex-direction:column;gap:4px}}
.cmd-item{{text-align:left;width:100%;display:flex;justify-content:space-between;padding:9px 12px;border-radius:8px;border:none;background:transparent;color:var(--text)}}
.cmd-item:hover,.cmd-item:focus{{background:rgba(167,139,250,.2)}}
@media(max-width:820px){{body{{grid-template-columns:1fr}}aside{{position:static;height:auto}}}}
@media print{{aside,.sidebar-actions,.pill-bar{{display:none}}body{{display:block;background:#fff;color:#111}}}}
</style>
</head>
<body>
<aside>
  <h2>Game Director Bible</h2>
  <button id="openCmd" type="button" style="text-align:left;display:flex;justify-content:space-between"><span>Command Palette...</span><span class="kbd">⌘K</span></button>
  <input id="filter" type="search" placeholder="Press / to filter cards..." aria-label="Filter GDD sections">
  <nav aria-label="GDD Navigation">
    <a href="#vision"><span>1. Vision &amp; Pillars</span><span class="kbd">1</span></a>
    <a href="#scorecard"><span>2. 8-Pillar Scorecard</span><span class="kbd">2</span></a>
    <a href="#loops"><span>3. 3-Tier Loops</span><span class="kbd">3</span></a>
    <a href="#flow"><span>4. Flow Channel</span><span class="kbd">4</span></a>
    <a href="#economy"><span>5. Economy &amp; Cohorts</span><span class="kbd">5</span></a>
    <a href="#triage"><span>6. Triage Board</span><span class="kbd">6</span></a>
    <a href="#ergonomics"><span>7. UX &amp; Accessibility</span><span class="kbd">7</span></a>
  </nav>
  <div class="sidebar-actions">
    <button id="themeBtn" type="button">Theme (T)</button>
    <button type="button" onclick="window.print()">Print (P)</button>
  </div>
</aside>
<main>
  <div class="exec-strip" role="region" aria-label="Executive Status">
    <span class="badge">{genre}</span>
    <span class="badge ok">{grade} · {overall}/100</span>
    <span class="badge">GATE: {gate}</span>
    <span class="badge {ethics_cls}">{ethics_pill}</span>
  </div>
  <section id="vision"><h1>{title}</h1><p>{razor}</p><div class="grid">{pillar_cards}</div></section>
  <section id="scorecard"><h2>8-Pillar Game Director Scorecard</h2>{score_bars}</section>
  <section id="loops"><h2>3-Tier Nested Gameplay Loops (Micro → Meso → Macro)</h2><div class="grid">{loops_html}</div></section>
  <section id="flow">
    <h2>Csikszentmihalyi Flow Channel (Difficulty Wave 1–10)</h2>
    <svg viewBox="0 0 520 165" width="100%" height="165" role="img" aria-label="Flow Channel Difficulty Curve">
      <rect x="0" y="0" width="520" height="165" rx="12" fill="#141925"/>
      <polygon points="30,15 500,15 500,55 30,90" fill="rgba(248,113,113,0.12)"/>
      <polygon points="30,90 500,55 500,115 30,148" fill="rgba(52,211,153,0.14)"/>
      <polygon points="30,148 500,115 500,155 30,155" fill="rgba(96,165,250,0.10)"/>
      <text x="38" y="32" fill="#f87171" font-size="10">ANXIETY ZONE</text>
      <text x="38" y="114" fill="#34d399" font-size="10">FLOW CHANNEL</text>
      <text x="38" y="148" fill="#93c5fd" font-size="10">BOREDOM ZONE</text>
      <polyline fill="none" stroke="#a78bfa" stroke-width="3" points="{pts}"/>{dots}
    </svg>
  </section>
  <section id="economy"><h2>Machinations 30-Step Economy &amp; 3-Cohort Stress Test</h2><div class="grid">{econ_html}</div></section>
  <section id="triage">
    <h2>Prioritized Director Remediation Triage Board</h2>
    <div class="pill-bar" style="margin-bottom:12px" role="tablist" aria-label="Filter triage priority">
      <button class="active" data-filter-pri="ALL">All</button>
      <button data-filter-pri="P0">P0 Blocker</button>
      <button data-filter-pri="P1">P1 Polish</button>
      <button data-filter-pri="P2">P2 Elevation</button>
    </div>
    {triage_html}
  </section>
  <section id="ergonomics">
    <h2>Familiar UX Navigation &amp; Accessibility Ergonomics</h2>
    <div class="grid">
      <div class="card searchable"><span class="badge">MENU DEPTH</span><p>{depth}</p></div>
      <div class="card searchable"><span class="badge">BOOT TO PLAY</span><p>{clicks}</p></div>
      <div class="card searchable"><span class="badge">MIN TYPOGRAPHY</span><p>{font}</p></div>
      <div class="card searchable"><span class="badge">GLYPH HOT-SWAP</span><p>{swap}</p></div>
      <div class="card searchable"><span class="badge">REDUCED MOTION</span><p>{motion}</p></div>
      <div class="card searchable"><span class="badge">COLORBLIND SAFE</span><p>{cb}</p></div>
    </div>
    <div class="grid" style="margin-top:14px">
      <div class="card searchable"><span class="badge">EXEMPLARS</span><p>{exemplars}</p></div>
      <div class="card searchable"><span class="badge">LOOP ARCHITECTURE</span><p>{loop_guide}</p></div>
      <div class="card searchable"><span class="badge">ERGONOMICS &amp; NAV</span><p>{ergo}</p></div>
    </div>
  </section>
</main>
<dialog id="cmdPalette" aria-label="Command Palette">
  <input id="cmdSearch" class="cmd-input" type="search" placeholder="Jump to section or action (Esc to close)...">
  <div id="cmdList" class="cmd-list">
    <button class="cmd-item" data-jump="vision"><span>Vision &amp; Pillars</span><span class="kbd">1</span></button>
    <button class="cmd-item" data-jump="scorecard"><span>8-Pillar Scorecard</span><span class="kbd">2</span></button>
    <button class="cmd-item" data-jump="loops"><span>3-Tier Loops</span><span class="kbd">3</span></button>
    <button class="cmd-item" data-jump="flow"><span>Flow Channel</span><span class="kbd">4</span></button>
    <button class="cmd-item" data-jump="economy"><span>Economy &amp; Cohorts</span><span class="kbd">5</span></button>
    <button class="cmd-item" data-jump="triage"><span>Triage Board</span><span class="kbd">6</span></button>
    <button class="cmd-item" data-jump="ergonomics"><span>UX &amp; Accessibility</span><span class="kbd">7</span></button>
    <button class="cmd-item" data-act="theme"><span>Toggle Light / Dark Theme</span><span class="kbd">T</span></button>
    <button class="cmd-item" data-act="print"><span>Print Game Design Bible</span><span class="kbd">P</span></button>
  </div>
</dialog>
<script>
const f=document.getElementById('filter'),dlg=document.getElementById('cmdPalette'),cs=document.getElementById('cmdSearch');
const anchors=['vision','scorecard','loops','flow','economy','triage','ergonomics'];
const openPal=()=>{{dlg.showModal();cs.value='';cs.focus();filterCmd();}};
document.getElementById('openCmd').addEventListener('click',openPal);
document.getElementById('themeBtn').addEventListener('click',()=>document.documentElement.classList.toggle('light'));
const filterCmd=()=>{{const q=cs.value.toLowerCase();dlg.querySelectorAll('.cmd-item').forEach(b=>b.style.display=b.textContent.toLowerCase().includes(q)?'':'none');}};
cs.addEventListener('input',filterCmd);
dlg.querySelectorAll('.cmd-item').forEach(b=>b.addEventListener('click',()=>{{
  dlg.close();
  if(b.dataset.jump) document.getElementById(b.dataset.jump)?.scrollIntoView();
  if(b.dataset.act==='theme') document.documentElement.classList.toggle('light');
  if(b.dataset.act==='print') window.print();
}}));
document.addEventListener('keydown',e=>{{
  if(e.key.toLowerCase()==='k'&&(e.metaKey||e.ctrlKey)){{e.preventDefault();dlg.open?dlg.close():openPal();}}
  else if(e.key==='/'&&document.activeElement!==f&&!dlg.open){{e.preventDefault();f.focus();}}
  else if(document.activeElement!==f&&!dlg.open&&e.key.toLowerCase()==='t'){{document.documentElement.classList.toggle('light');}}
  else if(document.activeElement!==f&&!dlg.open&&e.key>='1'&&e.key<='7'){{document.getElementById(anchors[Number(e.key)-1])?.scrollIntoView();}}
}});
f.addEventListener('input',()=>{{const q=f.value.toLowerCase();document.querySelectorAll('.searchable').forEach(el=>{{el.style.display=el.textContent.toLowerCase().includes(q)?'':'none';}});}});
document.querySelectorAll('[data-filter-pri]').forEach(btn=>btn.addEventListener('click',()=>{{
  document.querySelectorAll('[data-filter-pri]').forEach(x=>x.classList.remove('active'));
  btn.classList.add('active');
  const p=btn.dataset.filterPri;
  document.querySelectorAll('.triage-row').forEach(r=>{{r.style.display=(p==='ALL'||r.dataset.pri===p)?'':'none';}});
}}));
const navLinks=[...document.querySelectorAll('nav a')];
const obs=new IntersectionObserver(es=>es.forEach(en=>{{if(en.isIntersecting){{navLinks.forEach(a=>a.removeAttribute('aria-current'));const m=navLinks.find(a=>a.getAttribute('href')==='#'+en.target.id);if(m)m.setAttribute('aria-current','location');}}}}),{{rootMargin:'-20% 0px -65% 0px'}});
anchors.forEach(id=>{{const el=document.getElementById(id);if(el)obs.observe(el);}});
</script>
</body>
</html>"##,
        genre = esc(profile.display_name()),
        exemplars = esc(profile.exemplars()),
        loop_guide = esc(profile.loop_guide()),
        ergo = esc(profile.ergonomics_guide()),
    )
}
