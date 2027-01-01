// [LAYER: PLUMBING]
//! Pure stateless WCAG Landmark/Skip-Link Jump, Shadow-DOM + `aria-controls`/`aria-owns` Combobox
//! Option Selection, and Playwright-style Accessibility `wait_for` Predicate scripts for CDP.

/// Generates a Shadow-DOM & Same-Origin-Iframe aware WCAG Landmark / Heading / Skip-Link
/// 1-shot navigation script (VoiceOver Rotor / NVDA style).
pub fn build_landmark_jump_script(
    landmark: Option<&str>,
    heading: Option<&str>,
    name: Option<&str>,
    skip_link: bool,
    nth: usize,
) -> String {
    let lm_j = serde_json::to_string(landmark.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let hd_j = serde_json::to_string(heading.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let nm_j = serde_json::to_string(name.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    format!(
        r##"(() => {{
  const wantLm = {lm_j}.trim().toLowerCase();
  const wantHd = {hd_j}.trim().toLowerCase();
  const wantNm = {nm_j}.trim().toLowerCase();
  const wantSkip = {skip_link};
  const nthIdx = {nth};
  const clean = (s) => String(s || '').replace(/\s+/g, ' ').trim();
  function isHidden(el) {{
    try {{
      let c = el;
      while (c && c.nodeType === 1) {{
        if (c.hasAttribute && (c.hasAttribute('inert') || c.hasAttribute('hidden') || c.getAttribute('aria-hidden') === 'true')) return true;
        c = c.parentElement || (c.getRootNode && c.getRootNode().host) || null;
      }}
    }} catch (_) {{}}
    return false;
  }}
  function collectRoots(root, out) {{
    out.push(root);
    const w = (root.ownerDocument || document).createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
    let n;
    while ((n = w.nextNode())) {{
      if (n.shadowRoot) collectRoots(n.shadowRoot, out);
      if (n.tagName === 'IFRAME') {{
        try {{ if (n.contentDocument && n.contentDocument.documentElement) collectRoots(n.contentDocument, out); }} catch (_) {{}}
      }}
    }}
  }}
  const roots = [];
  try {{ collectRoots(document, roots); }} catch (_) {{ roots.push(document); }}

  if (wantSkip) {{
    for (const r of roots) {{
      for (const a of r.querySelectorAll('a[href^="#"],a[href]')) {{
        const lbl = clean(a.getAttribute('aria-label') || a.innerText || a.textContent).toLowerCase();
        if (/^skip\s+to\s+/i.test(lbl) || /^jump\s+to\s+/i.test(lbl) || lbl.includes('skip nav') || lbl.includes('skip main')) {{
          a.click();
          const href = a.getAttribute('href') || '';
          const anchorId = href.startsWith('#') ? href.slice(1) : '';
          const dest = anchorId ? (r.getElementById ? r.getElementById(anchorId) : document.getElementById(anchorId)) : null;
          if (dest) {{
            try {{ dest.scrollIntoView({{ block: 'start', behavior: 'smooth' }}); }} catch (_) {{}}
            try {{ if (!dest.hasAttribute('tabindex')) dest.setAttribute('tabindex', '-1'); dest.focus({{ preventScroll: true }}); }} catch (_) {{}}
          }}
          return {{ jumped: true, kind: 'skip_link', label: clean(a.innerText || a.textContent), href }};
        }}
      }}
    }}
  }}

  const matches = [];
  let kind = '';
  if (wantHd) {{
    kind = 'heading';
    for (const r of roots) {{
      for (const h of r.querySelectorAll('h1,h2,h3,h4,h5,h6,[role="heading"]')) {{
        if (isHidden(h)) continue;
        const t = clean(h.innerText || h.textContent).toLowerCase();
        if (t === wantHd || t.includes(wantHd)) matches.push(h);
      }}
    }}
  }}
  if (!matches.length && wantLm) {{
    kind = 'landmark';
    const map = {{
      banner: 'header,[role="banner"]',
      navigation: 'nav,[role="navigation"]',
      main: 'main,[role="main"]',
      complementary: 'aside,[role="complementary"]',
      contentinfo: 'footer,[role="contentinfo"]',
      search: '[role="search"],form[role="search"]',
      form: 'form,[role="form"]',
      dialog: 'dialog[open],[role="dialog"],[role="alertdialog"]',
      region: 'section[aria-label],section[aria-labelledby],[role="region"]'
    }};
    const sel = map[wantLm] || ('[role="' + wantLm + '"]');
    for (const r of roots) {{
      for (const c of r.querySelectorAll(sel)) {{
        if (isHidden(c)) continue;
        if (!wantNm) matches.push(c);
        else {{
          const lbl = clean(c.getAttribute('aria-label') || c.innerText || c.textContent).toLowerCase();
          if (lbl.includes(wantNm)) matches.push(c);
        }}
      }}
    }}
  }}
  const target = matches[nthIdx] || matches[0] || null;
  if (!target) return {{ jumped: false, error: 'Matching WCAG landmark, heading, or skip link not found' }};
  try {{ target.scrollIntoView({{ block: 'start', inline: 'nearest', behavior: 'smooth' }}); }} catch (_) {{}}
  try {{
    if (!target.hasAttribute('tabindex')) target.setAttribute('tabindex', '-1');
    target.focus({{ preventScroll: true }});
  }} catch (_) {{}}
  const r = target.getBoundingClientRect();
  return {{
    jumped: true,
    kind,
    matchCount: matches.length,
    tag: (target.tagName || '').toLowerCase(),
    role: (target.getAttribute && target.getAttribute('role')) || (target.tagName || '').toLowerCase(),
    label: clean((target.getAttribute && target.getAttribute('aria-label')) || target.innerText || target.textContent).slice(0, 100),
    bounds: [Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height)]
  }};
}})()"##
    )
}

/// Generates a Shadow-DOM + Same-Origin-Iframe + `aria-controls`/`aria-owns` aware `select_option`
/// script supporting native `<select>` AND WAI-ARIA `[role="combobox"]` / `[role="listbox"]` /
/// `[role="option"]` custom widgets (MUI, Radix, Shadcn, HeadlessUI, Angular Material, Web Components).
pub fn build_aria_select_option_script(
    selector: Option<&str>,
    label: Option<&str>,
    landmark: Option<&str>,
    desired: &str,
) -> String {
    let sel_j = serde_json::to_string(selector.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let lbl_j = serde_json::to_string(label.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let lm_j = serde_json::to_string(landmark.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let want_j = serde_json::to_string(desired).unwrap_or_else(|_| "\"\"".into());
    format!(
        r##"(() => {{
  const sel = {sel_j}.trim();
  const lbl = {lbl_j}.trim().toLowerCase();
  const wantLm = {lm_j}.trim().toLowerCase();
  const want = {want_j}.trim().toLowerCase();
  const clean = (s) => String(s || '').replace(/\s+/g, ' ').trim();
  function isDisabled(el) {{
    return Boolean(el.disabled || (el.getAttribute && el.getAttribute('aria-disabled') === 'true'));
  }}
  function matchesLm(el) {{
    if (!wantLm) return true;
    let c = el;
    while (c && c.nodeType === 1) {{
      const r = (c.getAttribute && c.getAttribute('role') || '').toLowerCase();
      const t = (c.tagName || '').toLowerCase();
      const lm = r || (t === 'nav' ? 'navigation' : t === 'header' ? 'banner' : t === 'footer' ? 'contentinfo' : t);
      if (lm === wantLm || (c.getAttribute && clean(c.getAttribute('aria-label')).toLowerCase().includes(wantLm))) return true;
      c = c.parentElement || (c.getRootNode && c.getRootNode().host) || null;
    }}
    return false;
  }}
  function collectRoots(root, out) {{
    out.push(root);
    const w = (root.ownerDocument || document).createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
    let n;
    while ((n = w.nextNode())) {{
      if (n.shadowRoot) collectRoots(n.shadowRoot, out);
      if (n.tagName === 'IFRAME') {{
        try {{ if (n.contentDocument && n.contentDocument.documentElement) collectRoots(n.contentDocument, out); }} catch (_) {{}}
      }}
    }}
  }}
  const roots = [];
  try {{ collectRoots(document, roots); }} catch (_) {{ roots.push(document); }}
  const qAll = (s) => roots.flatMap((r) => {{ try {{ return Array.from(r.querySelectorAll(s)); }} catch (_) {{ return []; }} }});
  const qOne = (s) => {{ for (const r of roots) {{ try {{ const e = r.querySelector(s); if (e) return e; }} catch (_) {{}} }} return null; }};

  // 1. Native <select> across Shadow DOM & same-origin iframes
  let selectEl = sel ? qOne(sel) : null;
  if (!selectEl && lbl) {{
    selectEl = qAll('select').find((s) => matchesLm(s) && clean(s.getAttribute('aria-label') || s.name || s.id).toLowerCase().includes(lbl));
  }}
  if (!selectEl && !sel && !lbl) selectEl = qAll('select').find(matchesLm) || null;
  if (selectEl && selectEl.tagName === 'SELECT') {{
    for (const opt of selectEl.options) {{
      if (opt.disabled) continue;
      if (opt.value.toLowerCase() === want || clean(opt.textContent).toLowerCase() === want || clean(opt.textContent).toLowerCase().includes(want)) {{
        selectEl.value = opt.value;
        selectEl.dispatchEvent(new Event('input', {{ bubbles: true }}));
        selectEl.dispatchEvent(new Event('change', {{ bubbles: true }}));
        return {{ ok: true, mode: 'native_select', selectedValue: opt.value, selectedText: clean(opt.textContent) }};
      }}
    }}
    return {{ ok: false, error: 'Option not matched in native <select>' }};
  }}

  function matchOptionIn(containerList) {{
    const opts = containerList.filter((o) => !isDisabled(o));
    return opts.find((o) => {{
      const t = clean(o.getAttribute('aria-label') || o.innerText || o.textContent || o.getAttribute('data-value')).toLowerCase();
      return t === want;
    }}) || opts.find((o) => {{
      const t = clean(o.getAttribute('aria-label') || o.innerText || o.textContent || o.getAttribute('data-value')).toLowerCase();
      return t.length > 0 && t.includes(want);
    }}) || null;
  }}

  // 2. Find combobox trigger and follow aria-controls / aria-owns to its dedicated listbox!
  const combo = (sel ? qOne(sel) : null) || qAll('[role="combobox"],[aria-haspopup="listbox"],[aria-haspopup="menu"]').find((c) => matchesLm(c) && (!lbl || clean(c.getAttribute('aria-label') || c.innerText || c.textContent).toLowerCase().includes(lbl)));
  function scopedOptionsFor(trigger) {{
    if (!trigger || !trigger.getAttribute) return qAll('[role="option"],[role="menuitemradio"],[role="menuitem"]');
    const refIds = ((trigger.getAttribute('aria-controls') || '') + ' ' + (trigger.getAttribute('aria-owns') || '')).trim().split(/\s+/).filter(Boolean);
    const out = [];
    for (const id of refIds) {{
      for (const r of roots) {{
        const box = r.getElementById ? r.getElementById(id) : null;
        if (box) out.push(...Array.from(box.querySelectorAll('[role="option"],[role="menuitemradio"],[role="menuitem"]')));
      }}
    }}
    return out.length ? out : qAll('[role="option"],[role="menuitemradio"],[role="menuitem"]');
  }}

  const existingHit = matchOptionIn(scopedOptionsFor(combo));
  if (existingHit) {{
    existingHit.scrollIntoView({{ block: 'nearest' }});
    existingHit.click();
    return {{ ok: true, mode: 'aria_option', selectedValue: existingHit.getAttribute('data-value') || clean(existingHit.innerText || existingHit.textContent), selectedText: clean(existingHit.innerText || existingHit.textContent) }};
  }}

  if (combo && !isDisabled(combo)) {{
    combo.click();
    const freshRoots = [];
    try {{ collectRoots(document, freshRoots); }} catch (_) {{ freshRoots.push(document); }}
    const freshOpts = freshRoots.flatMap((r) => {{ try {{ return Array.from(r.querySelectorAll('[role="option"],[role="menuitemradio"],[role="menuitem"]')); }} catch (_) {{ return []; }} }});
    const hit2 = matchOptionIn(scopedOptionsFor(combo).concat(freshOpts));
    if (hit2) {{
      hit2.scrollIntoView({{ block: 'nearest' }});
      hit2.click();
      return {{ ok: true, mode: 'aria_combobox_opened_and_selected', selectedValue: hit2.getAttribute('data-value') || clean(hit2.innerText || hit2.textContent), selectedText: clean(hit2.innerText || hit2.textContent) }};
    }}
    return {{ ok: false, openedCombobox: true, error: 'Expanded ARIA combobox but option was not immediately present; call a11y_diff or select_option again' }};
  }}
  return {{ ok: false, error: 'Neither native <select> nor ARIA combobox/option matched' }};
}})()"##
    )
}

const A11Y_WAIT_PREDICATE_JS_BODY: &str = r##"  const clean = (x) => String(x || '').replace(/\s+/g, ' ').trim().toLowerCase();
  if (u && !String(location.href || '').toLowerCase().includes(u)) return false;
  if (s && !document.querySelector(s)) return false;
  if (t && !(document.body && (document.body.innerText || '').toLowerCase().includes(t))) return false;
  if (!wantRole && !wantName && !wantLm && !wantState) return true;

  function collectRoots(root, out) {
    out.push(root);
    const w = (root.ownerDocument || document).createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
    let n;
    while ((n = w.nextNode())) {
      if (n.shadowRoot) collectRoots(n.shadowRoot, out);
      if (n.tagName === 'IFRAME') {
        try { if (n.contentDocument && n.contentDocument.documentElement) collectRoots(n.contentDocument, out); } catch (_) { /* cross-origin iframe ignored */ }
      }
    }
  }
  const roots = [];
  try { collectRoots(document, roots); } catch (_) { roots.push(document); }

  if (wantState === 'no_busy') {
    for (const r of roots) {
      if (r.querySelector('[aria-busy="true"]')) return false;
    }
    return true;
  }
  if (wantState === 'modal_closed') {
    for (const r of roots) {
      for (const d of r.querySelectorAll('dialog[open],[aria-modal="true"],[role="dialog"],[role="alertdialog"]')) {
        const rc = d.getBoundingClientRect ? d.getBoundingClientRect() : null;
        if (rc && rc.width > 16 && rc.height > 16) return false;
      }
    }
    return true;
  }
  if (wantState === 'live_text') {
    for (const r of roots) {
      for (const lr of r.querySelectorAll('[aria-live],[role="status"],[role="alert"],[role="log"]')) {
        const lt = clean(lr.innerText || lr.textContent);
        if (lt && (!wantName || lt.includes(wantName))) return true;
      }
    }
    return false;
  }

  function normRole(el) {
    const r = (el.getAttribute && el.getAttribute('role') || '').trim().toLowerCase();
    if (r) return r;
    const tag = (el.tagName || '').toUpperCase();
    const ty = (el.getAttribute && el.getAttribute('type') || '').toLowerCase();
    if (tag === 'A') return 'link';
    if (tag === 'BUTTON') return 'button';
    if (tag === 'SELECT') return 'combobox';
    if (tag === 'TEXTAREA') return 'textbox';
    if (tag === 'INPUT') return ty === 'checkbox' ? 'checkbox' : ty === 'radio' ? 'radio' : ty === 'search' ? 'searchbox' : (ty === 'submit' || ty === 'button' ? 'button' : 'textbox');
    return tag.toLowerCase();
  }
  function isVisible(el) {
    const rc = el.getBoundingClientRect ? el.getBoundingClientRect() : null;
    if (!rc || rc.width < 2 || rc.height < 2) return false;
    const st = window.getComputedStyle ? window.getComputedStyle(el) : null;
    return !(st && (st.display === 'none' || st.visibility === 'hidden' || Number(st.opacity) === 0));
  }
  function inLm(el) {
    if (!wantLm) return true;
    let c = el;
    while (c && c.nodeType === 1) {
      const r = (c.getAttribute && c.getAttribute('role') || '').toLowerCase();
      const tg = (c.tagName || '').toLowerCase();
      const lm = r || (tg === 'nav' ? 'navigation' : tg === 'header' ? 'banner' : tg === 'footer' ? 'contentinfo' : tg);
      if (lm === wantLm) return true;
      c = c.parentElement || (c.getRootNode && c.getRootNode().host) || null;
    }
    return false;
  }

  let matchedEl = null;
  for (const r of roots) {
    const w = (r.ownerDocument || document).createTreeWalker(r, NodeFilter.SHOW_ELEMENT);
    let n;
    while ((n = w.nextNode())) {
      if (wantRole && normRole(n) !== wantRole) continue;
      if (!inLm(n)) continue;
      const nm = clean((n.getAttribute && n.getAttribute('aria-label')) || n.innerText || n.textContent || n.placeholder || '');
      if (wantName && !nm.includes(wantName)) continue;
      matchedEl = n;
      break;
    }
    if (matchedEl) break;
  }

  if (wantState === 'hidden') return !matchedEl || !isVisible(matchedEl);
  if (!matchedEl) return false;
  if (!isVisible(matchedEl)) return false;
  const dis = Boolean(matchedEl.disabled || (matchedEl.getAttribute && matchedEl.getAttribute('aria-disabled') === 'true'));
  const exp = matchedEl.getAttribute && matchedEl.getAttribute('aria-expanded');
  const chk = Boolean(matchedEl.checked || (matchedEl.getAttribute && matchedEl.getAttribute('aria-checked') === 'true'));
  if (wantState === 'enabled') return !dis;
  if (wantState === 'disabled') return dis;
  if (wantState === 'expanded') return exp === 'true';
  if (wantState === 'collapsed') return exp === 'false';
  if (wantState === 'checked') return chk;
  if (wantState === 'unchecked') return !chk;
  return true;
})()"##;

/// Generates a Playwright-style accessibility wait predicate script for `wait_for`, supporting
/// `role`, `name`, `landmark`, `state` (`visible` | `hidden` | `enabled` | `disabled` | `expanded` |
/// `collapsed` | `checked` | `unchecked` | `no_busy` | `modal_closed` | `live_text`), plus
/// `selector`, `text`, and `url_contains` across open Shadow DOM & same-origin iframes.
#[allow(clippy::too_many_arguments)]
pub fn build_a11y_wait_predicate_script(
    selector: &str,
    text: &str,
    url_sub: &str,
    role: &str,
    name: &str,
    landmark: &str,
    state: &str,
) -> String {
    let sel_j = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".into());
    let txt_j = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
    let url_j = serde_json::to_string(url_sub).unwrap_or_else(|_| "\"\"".into());
    let role_j = serde_json::to_string(role).unwrap_or_else(|_| "\"\"".into());
    let name_j = serde_json::to_string(name).unwrap_or_else(|_| "\"\"".into());
    let lm_j = serde_json::to_string(landmark).unwrap_or_else(|_| "\"\"".into());
    let state_j = serde_json::to_string(state).unwrap_or_else(|_| "\"\"".into());
    format!(
        "(() => {{\n  const s = {sel_j};\n  const t = {txt_j}.toLowerCase();\n  const u = {url_j}.toLowerCase();\n  const wantRole = {role_j}.trim().toLowerCase();\n  const wantName = {name_j}.trim().toLowerCase();\n  const wantLm = {lm_j}.trim().toLowerCase();\n  const wantState = {state_j}.trim().toLowerCase();\n{A11Y_WAIT_PREDICATE_JS_BODY}"
    )
}
