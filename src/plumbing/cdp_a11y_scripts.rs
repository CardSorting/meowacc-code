// [LAYER: PLUMBING]
//! Pure stateless W3C AccName 1.2 + Shadow-DOM + Same-Origin Iframe + WCAG Landmark +
//! ARIA Combobox browser scripts for Chrome DevTools Protocol (`Runtime.evaluate`).
//! Zero I/O; cleanly separated from `cdp_protocol.rs` to maintain Tier-1 Optimal module bounds.

pub use crate::plumbing::cdp_a11y_action_scripts::{build_a11y_wait_predicate_script, build_aria_select_option_script, build_landmark_jump_script};

const A11Y_ENRICHED_SOM_JS_BODY: &str = r#"  const INTERACTIVE = 'a[href],button,input,select,textarea,summary,[role="button"],[role="link"],[role="tab"],[role="menuitem"],[role="menuitemcheckbox"],[role="menuitemradio"],[role="checkbox"],[role="radio"],[role="switch"],[role="combobox"],[role="textbox"],[role="searchbox"],[role="listbox"],[role="option"],[role="slider"],[role="spinbutton"],[role="treeitem"],[tabindex]:not([tabindex="-1"]),[contenteditable="true"]';
  const LANDMARK_SEL = 'header,nav,main,aside,footer,form[aria-label],form[aria-labelledby],section[aria-label],section[aria-labelledby],[role="banner"],[role="navigation"],[role="main"],[role="complementary"],[role="contentinfo"],[role="search"],[role="form"],[role="region"],[role="dialog"],[role="alertdialog"]';
  const results = [];
  const seen = new Set();
  const dialogs = [];
  const landmarks = [];
  const headings = [];
  const skipLinks = [];
  const liveRegions = [];
  const somMap = [];
  let offscreenAbove = 0;
  let offscreenBelow = 0;

  function cleanText(s, limit) {
    return String(s || '').replace(/\s+/g, ' ').trim().slice(0, limit);
  }
  function isInertOrHidden(el) {
    try {
      let cur = el;
      while (cur && cur.nodeType === 1) {
        if (cur.hasAttribute && (cur.hasAttribute('inert') || cur.hasAttribute('hidden') || cur.getAttribute('aria-hidden') === 'true')) return true;
        cur = cur.parentElement || (cur.getRootNode && cur.getRootNode().host) || null;
      }
    } catch (_) { /* best-effort DOM/iframe boundary */ }
    return false;
  }
  function resolveIdRefs(root, attrVal, limit) {
    if (!attrVal) return '';
    const parts = [];
    const doc = root.ownerDocument || document;
    for (const id of String(attrVal).trim().split(/\s+/)) {
      if (!id) continue;
      let ref = null;
      try { ref = (root.getElementById && root.getElementById(id)) || doc.getElementById(id); } catch (_) { /* best-effort DOM/iframe boundary */ }
      if (ref) {
        const t = cleanText(ref.innerText || ref.textContent, limit);
        if (t) parts.push(t);
      }
    }
    return cleanText(parts.join(' '), limit);
  }
  function computeAccName(el, root) {
    if (!el || !el.getAttribute) return '';
    const labelledBy = resolveIdRefs(root, el.getAttribute('aria-labelledby'), 120);
    if (labelledBy) return labelledBy;
    const ariaLabel = cleanText(el.getAttribute('aria-label'), 120);
    if (ariaLabel) return ariaLabel;
    if (el.id) {
      try {
        const doc = root.ownerDocument || document;
        const lbl = (root.querySelector && root.querySelector('label[for="' + CSS.escape(el.id) + '"]')) || doc.querySelector('label[for="' + CSS.escape(el.id) + '"]');
        if (lbl) {
          const t = cleanText(lbl.innerText || lbl.textContent, 120);
          if (t) return t;
        }
      } catch (_) { /* best-effort DOM/iframe boundary */ }
    }
    try {
      const wrapLabel = el.closest && el.closest('label');
      if (wrapLabel) {
        const t = cleanText(wrapLabel.innerText || wrapLabel.textContent, 120);
        if (t) return t;
      }
    } catch (_) { /* best-effort DOM/iframe boundary */ }
    const imgAlt = el.querySelector && el.querySelector('img[alt]') ? cleanText(el.querySelector('img[alt]').getAttribute('alt'), 120) : '';
    if (imgAlt) return imgAlt;
    return cleanText(el.getAttribute('placeholder') || el.getAttribute('title') || el.innerText || el.textContent || el.value || '', 120);
  }
  function inferLandmarkRole(el) {
    const r = (el.getAttribute && el.getAttribute('role') || '').toLowerCase();
    if (r) return r;
    const t = (el.tagName || '').toLowerCase();
    if (t === 'header') return 'banner';
    if (t === 'nav') return 'navigation';
    if (t === 'main') return 'main';
    if (t === 'aside') return 'complementary';
    if (t === 'footer') return 'contentinfo';
    if (t === 'form') return 'form';
    return 'region';
  }
  function findAncestorLandmark(el, root) {
    try {
      let cur = el.parentElement;
      while (cur && cur.nodeType === 1) {
        if (cur.matches && cur.matches(LANDMARK_SEL)) {
          const r = inferLandmarkRole(cur);
          const lbl = computeAccName(cur, root);
          return lbl ? (r + ':' + lbl.slice(0, 40)) : r;
        }
        cur = cur.parentElement;
      }
    } catch (_) { /* best-effort DOM/iframe boundary */ }
    return '';
  }
  function cssSelector(el) {
    if (el.id) return '#' + CSS.escape(el.id);
    const dt = el.getAttribute && (el.getAttribute('data-testid') || el.getAttribute('debug-id') || el.getAttribute('name'));
    if (dt) return el.tagName.toLowerCase() + '[' + (el.getAttribute('data-testid') ? 'data-testid' : (el.getAttribute('debug-id') ? 'debug-id' : 'name')) + '="' + dt.replace(/"/g, '\\"') + '"]';
    const aria = el.getAttribute && el.getAttribute('aria-label');
    if (aria && aria.length < 64) return el.tagName.toLowerCase() + '[aria-label="' + aria.replace(/"/g, '\\"') + '"]';
    return el.tagName.toLowerCase();
  }
  function collectRoots(root, offX, offY, out) {
    out.push({ root, offX, offY });
    const walker = (root.ownerDocument || document).createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
    let n;
    while ((n = walker.nextNode())) {
      if (n.shadowRoot) collectRoots(n.shadowRoot, offX, offY, out);
      if (n.tagName === 'IFRAME') {
        try {
          if (n.contentDocument && n.contentDocument.documentElement) {
            const fr = n.getBoundingClientRect();
            if (fr.width >= 8 && fr.height >= 8) {
              collectRoots(n.contentDocument, offX + fr.left, offY + fr.top, out);
            }
          }
        } catch (_) { /* best-effort DOM/iframe boundary */ }
      }
    }
  }
  const roots = [];
  try { collectRoots(document, 0, 0, roots); } catch (_) { roots.push({ root: document, offX: 0, offY: 0 }); }
  const vw = window.innerWidth || 1280;
  const vh = window.innerHeight || 800;

  for (const entry of roots) {
    const r = entry.root;
    const offX = entry.offX;
    const offY = entry.offY;
    try {
      for (const d of r.querySelectorAll('[role="dialog"],[role="alertdialog"],[role="alert"],dialog[open]')) {
        if (dialogs.length >= 6) break;
        if (isInertOrHidden(d)) continue;
        const t = cleanText(d.innerText || d.textContent, 240);
        if (t) dialogs.push(t);
      }
    } catch (_) { /* best-effort DOM/iframe boundary */ }
    try {
      for (const lm of r.querySelectorAll(LANDMARK_SEL)) {
        if (landmarks.length >= 16) break;
        if (isInertOrHidden(lm)) continue;
        const lr = lm.getBoundingClientRect ? lm.getBoundingClientRect() : null;
        if (!lr || lr.width < 16 || lr.height < 16) continue;
        const role = inferLandmarkRole(lm);
        const label = computeAccName(lm, r).slice(0, 64);
        let cnt = 0;
        try { cnt = lm.querySelectorAll(INTERACTIVE).length; } catch (_) { /* best-effort DOM/iframe boundary */ }
        landmarks.push({ role, label, interactiveCount: cnt, bounds: [Math.round(lr.left + offX), Math.round(lr.top + offY), Math.round(lr.width), Math.round(lr.height)] });
      }
    } catch (_) { /* best-effort DOM/iframe boundary */ }
    try {
      for (const h of r.querySelectorAll('h1,h2,h3,h4,h5,h6,[role="heading"]')) {
        if (headings.length >= 24) break;
        if (isInertOrHidden(h)) continue;
        const text = cleanText(h.innerText || h.textContent, 100);
        if (!text) continue;
        const tagLvl = /^H([1-6])$/.exec((h.tagName || '').toUpperCase());
        const level = Number(h.getAttribute('aria-level')) || (tagLvl ? Number(tagLvl[1]) : 2);
        headings.push({ level, text, landmark: findAncestorLandmark(h, r) });
      }
    } catch (_) { /* best-effort DOM/iframe boundary */ }
    try {
      for (const lr of r.querySelectorAll('[aria-live],[role="status"],[role="alert"],[role="log"]')) {
        if (liveRegions.length >= 10) break;
        if (isInertOrHidden(lr)) continue;
        const text = cleanText(lr.innerText || lr.textContent, 180);
        if (!text) continue;
        const role = (lr.getAttribute('role') || 'status').toLowerCase();
        const politeness = (lr.getAttribute('aria-live') || (role === 'alert' ? 'assertive' : 'polite')).toLowerCase();
        if (politeness !== 'off') liveRegions.push({ role, politeness, text });
      }
    } catch (_) { /* best-effort DOM/iframe boundary */ }

    if (results.length >= MAX) continue;
    let nodes = [];
    try { nodes = r.querySelectorAll(INTERACTIVE); } catch (_) { /* best-effort DOM/iframe boundary */ }
    for (const el of nodes) {
      if (results.length >= MAX) break;
      if (seen.has(el)) continue;
      seen.add(el);
      if (isInertOrHidden(el)) continue;
      const rect = el.getBoundingClientRect ? el.getBoundingClientRect() : null;
      if (!rect || rect.width < 2 || rect.height < 2) continue;
      const style = window.getComputedStyle ? window.getComputedStyle(el) : null;
      if (style && (style.visibility === 'hidden' || style.display === 'none' || Number(style.opacity) === 0)) continue;
      const gx = rect.left + offX;
      const gy = rect.top + offY;
      const inView = (gy + rect.height) >= 0 && gy <= vh && (gx + rect.width) >= 0 && gx <= vw;
      if (!inView) {
        if (gy + rect.height < 0) offscreenAbove++;
        else if (gy > vh) offscreenBelow++;
      }
      const tag = (el.tagName || '').toUpperCase();
      const inputType = (el.getAttribute && el.getAttribute('type') || '').toLowerCase();
      const role = (el.getAttribute && el.getAttribute('role')) || (tag === 'A' ? 'link' : tag === 'BUTTON' ? 'button' : tag === 'SELECT' ? 'combobox' : tag === 'TEXTAREA' ? 'textbox' : tag === 'INPUT' ? (inputType === 'checkbox' ? 'checkbox' : inputType === 'radio' ? 'radio' : inputType === 'search' ? 'searchbox' : inputType === 'submit' || inputType === 'button' ? 'button' : 'textbox') : tag.toLowerCase());
      const label = computeAccName(el, r);
      const description = resolveIdRefs(r, el.getAttribute && el.getAttribute('aria-describedby'), 140);
      const errorMessage = resolveIdRefs(r, el.getAttribute && el.getAttribute('aria-errormessage'), 140);
      const isSecret = inputType === 'password' || /password|passwd|secret|token|cvv|ssn/i.test((el.name || '') + ' ' + (el.id || '') + ' ' + label);
      const val = isSecret ? (el.value ? '[REDACTED_PASSWORD]' : '') : cleanText(typeof el.value === 'string' ? el.value : '', 120);
      const somId = results.length + 1;
      somMap.push({ el, offX, offY });
      const isDisabled = Boolean(el.disabled || (el.getAttribute && el.getAttribute('aria-disabled') === 'true'));
      const ariaChecked = el.getAttribute && el.getAttribute('aria-checked');
      const checkedVal = ariaChecked === 'mixed' ? 'mixed' : Boolean(el.checked || ariaChecked === 'true');
      const expAttr = el.getAttribute && el.getAttribute('aria-expanded');
      const selAttr = el.getAttribute && el.getAttribute('aria-selected');
      const prsAttr = el.getAttribute && el.getAttribute('aria-pressed');
      const invAttr = el.getAttribute && el.getAttribute('aria-invalid');
      const isInvalid = Boolean((invAttr && invAttr !== 'false') || (el.validity && el.validity.valid === false));
      const isRequired = Boolean(el.required || (el.getAttribute && el.getAttribute('aria-required') === 'true'));
      const href = tag === 'A' ? String(el.href || '').slice(0, 240) : '';
      if (role === 'link' && skipLinks.length < 6 && (/^skip\s+to\s+/i.test(label) || /^jump\s+to\s+/i.test(label) || label.toLowerCase().includes('skip nav'))) {
        skipLinks.push({ somId, label, href });
      }
      results.push({
        somId,
        id: el.id || ('som-' + somId),
        tag,
        role,
        inputType,
        label,
        description,
        errorMessage,
        value: val,
        href,
        selector: cssSelector(el),
        landmark: findAncestorLandmark(el, r),
        disabled: isDisabled,
        enabled: !isDisabled,
        focused: (r.activeElement || document.activeElement) === el,
        checked: checkedVal,
        expanded: expAttr === 'true' ? true : (expAttr === 'false' ? false : null),
        selected: selAttr === 'true' ? true : (selAttr === 'false' ? false : null),
        pressed: prsAttr || null,
        required: isRequired,
        invalid: isInvalid,
        readonly: Boolean(el.readOnly || (el.getAttribute && el.getAttribute('aria-readonly') === 'true')),
        busy: Boolean(el.getAttribute && el.getAttribute('aria-busy') === 'true'),
        sensitive: isSecret,
        hasPopup: (el.getAttribute && el.getAttribute('aria-haspopup')) || '',
        current: (el.getAttribute && el.getAttribute('aria-current')) || '',
        autocomplete: (el.getAttribute && el.getAttribute('autocomplete')) || '',
        controls: (el.getAttribute && el.getAttribute('aria-controls')) || '',
        owns: (el.getAttribute && el.getAttribute('aria-owns')) || '',
        activeDescendant: (el.getAttribute && el.getAttribute('aria-activedescendant')) || '',
        keyShortcuts: (el.getAttribute && (el.getAttribute('aria-keyshortcuts') || el.getAttribute('accesskey'))) || '',
        roleDescription: (el.getAttribute && el.getAttribute('aria-roledescription')) || '',
        valueText: isSecret ? '' : ((el.getAttribute && el.getAttribute('aria-valuetext')) || ''),
        inViewport: inView,
        bounds: [Math.round(gx), Math.round(gy), Math.round(rect.width), Math.round(rect.height)],
        center: [Math.round(gx + rect.width / 2), Math.round(gy + rect.height / 2)]
      });
    }
  }
  window.__heav3nsSomElements = somMap;
  try {
    if (!window.__heav3nsUnloadHooked) {
      window.__heav3nsUnloadHooked = true;
      window.__heav3nsUnloading = false;
      window.addEventListener('beforeunload', () => { window.__heav3nsUnloading = true; }, { capture: true });
      window.addEventListener('pagehide', () => { window.__heav3nsUnloading = true; }, { capture: true });
    }
  } catch (_) { /* best-effort DOM/iframe boundary */ }
  const bodyText = cleanText(document.body ? (document.body.innerText || document.body.textContent) : '', 4000);
  const chromeTop = Math.max(0, Math.min(240, Math.round((window.outerHeight || vh) - vh)));
  const winScreenBounds = [Math.round(window.screenX || 0), Math.round(window.screenY || 0), Math.round(window.outerWidth || vw), Math.round(window.outerHeight || vh)];
  let focusTrap = null;
  try {
    const trapSel = 'dialog[open],[aria-modal="true"],[role="dialog"],[role="alertdialog"],[role="menu"][aria-expanded="true"],[role="listbox"]';
    const trapNodes = [];
    for (const entry of roots) {
      try { for (const tn of entry.root.querySelectorAll(trapSel)) trapNodes.push({ n: tn, offX: entry.offX, offY: entry.offY }); } catch (_) { /* best-effort DOM/iframe boundary */ }
    }
    const visibleTrap = trapNodes.reverse().find((it) => {
      if (isInertOrHidden(it.n)) return false;
      const tr = it.n.getBoundingClientRect ? it.n.getBoundingClientRect() : null;
      if (!tr || tr.width < 24 || tr.height < 24) return false;
      const st = window.getComputedStyle ? window.getComputedStyle(it.n) : null;
      return !(st && (st.display === 'none' || st.visibility === 'hidden' || Number(st.opacity) === 0));
    });
    if (visibleTrap) {
      const tr = visibleTrap.n.getBoundingClientRect();
      const roleAttr = (visibleTrap.n.getAttribute && visibleTrap.n.getAttribute('role') || '').toLowerCase();
      const isAriaModal = visibleTrap.n.getAttribute && visibleTrap.n.getAttribute('aria-modal') === 'true';
      const isPopover = roleAttr === 'menu' || roleAttr === 'listbox';
      const trapKind = isPopover ? 'dropdown_popover' : (isAriaModal ? 'aria_modal' : 'modal_dialog');
      const trapLabel = computeAccName(visibleTrap.n, document) || 'Modal Dialog';
      let trappedCount = 0;
      try { trappedCount = visibleTrap.n.querySelectorAll(INTERACTIVE).length; } catch (_) { /* best-effort DOM/iframe boundary */ }
      focusTrap = {
        active: true,
        kind: trapKind,
        label: trapLabel.slice(0, 80),
        bounds: [Math.round(tr.left + visibleTrap.offX), Math.round(tr.top + visibleTrap.offY), Math.round(tr.width), Math.round(tr.height)],
        screenBounds: [Math.round(winScreenBounds[0] + tr.left + visibleTrap.offX), Math.round(winScreenBounds[1] + chromeTop + tr.top + visibleTrap.offY), Math.round(tr.width), Math.round(tr.height)],
        trappedElementCount: trappedCount,
        escapeHint: isPopover ? 'Select option or press Esc to close menu' : 'Interact inside modal or press Esc'
      };
    }
  } catch (_) { /* best-effort DOM/iframe boundary */ }
  let activeFocus = null;
  try {
    const ae = document.activeElement;
    if (ae && ae !== document.body && ae !== document.documentElement && ae.getBoundingClientRect) {
      const ar = ae.getBoundingClientRect();
      if (ar.width >= 2 && ar.height >= 2) {
        const aTag = (ae.tagName || '').toLowerCase();
        const aRole = (ae.getAttribute && ae.getAttribute('role')) || aTag;
        const aLabel = computeAccName(ae, document).slice(0, 80);
        activeFocus = {
          id: ae.id || aTag,
          role: aRole,
          label: aLabel,
          bounds: [Math.round(ar.left), Math.round(ar.top), Math.round(ar.width), Math.round(ar.height)],
          screenBounds: [Math.round(winScreenBounds[0] + ar.left), Math.round(winScreenBounds[1] + chromeTop + ar.top), Math.round(ar.width), Math.round(ar.height)]
        };
      }
    }
  } catch (_) { /* best-effort DOM/iframe boundary */ }
  return {
    url: String(location.href || ''),
    title: String(document.title || ''),
    readyState: String(document.readyState || ''),
    visibilityState: String(document.visibilityState || 'visible'),
    isUnloading: Boolean(window.__heav3nsUnloading),
    documentEpoch: String(Math.round((typeof performance !== 'undefined' && performance && typeof performance.timeOrigin === 'number') ? performance.timeOrigin : 0)),
    viewport: { width: vw, height: vh, scrollX: Math.round(window.scrollX || 0), scrollY: Math.round(window.scrollY || 0), offsetY: chromeTop },
    viewportOffsetY: chromeTop,
    windowScreenBounds: winScreenBounds,
    offscreenAbove,
    offscreenBelow,
    interactiveCount: results.length,
    interactiveElements: results,
    landmarks,
    headings,
    skipLinks,
    liveRegions,
    dialogs,
    focusTrap,
    activeFocus,
    textDigest: bodyText
  };
})()"#;

const A11Y_ROLE_RESOLVE_JS_BODY: &str = r#"  function cleanText(s) { return String(s || '').replace(/\s+/g, ' ').trim(); }
  function isInertOrHidden(el) {
    try {
      let c = el;
      while (c && c.nodeType === 1) {
        if (c.hasAttribute && (c.hasAttribute('inert') || c.hasAttribute('hidden') || c.getAttribute('aria-hidden') === 'true')) return true;
        c = c.parentElement || (c.getRootNode && c.getRootNode().host) || null;
      }
    } catch (_) { /* best-effort DOM/iframe boundary */ }
    return false;
  }
  function normRole(el) {
    const explicit = (el.getAttribute && el.getAttribute('role') || '').trim().toLowerCase();
    if (explicit) return explicit;
    const t = (el.tagName || '').toUpperCase();
    const ty = (el.getAttribute && el.getAttribute('type') || '').toLowerCase();
    if (t === 'A') return 'link';
    if (t === 'BUTTON') return 'button';
    if (t === 'SELECT') return 'combobox';
    if (t === 'TEXTAREA') return 'textbox';
    if (t === 'INPUT') {
      if (ty === 'checkbox') return 'checkbox';
      if (ty === 'radio') return 'radio';
      if (ty === 'search') return 'searchbox';
      if (ty === 'submit' || ty === 'button' || ty === 'reset') return 'button';
      return 'textbox';
    }
    return t.toLowerCase();
  }
  function accName(el, root) {
    if (!el || !el.getAttribute) return '';
    const lb = el.getAttribute('aria-labelledby');
    if (lb) {
      const doc = root.ownerDocument || document;
      const parts = lb.trim().split(/\s+/).map((id) => {
        const ref = (root.getElementById && root.getElementById(id)) || doc.getElementById(id);
        return ref ? cleanText(ref.innerText || ref.textContent) : '';
      }).filter(Boolean);
      if (parts.length) return parts.join(' ');
    }
    const al = cleanText(el.getAttribute('aria-label'));
    if (al) return al;
    if (el.id) {
      try {
        const doc = root.ownerDocument || document;
        const l = (root.querySelector && root.querySelector('label[for="' + CSS.escape(el.id) + '"]')) || doc.querySelector('label[for="' + CSS.escape(el.id) + '"]');
        if (l) return cleanText(l.innerText || l.textContent);
      } catch (_) { /* best-effort DOM/iframe boundary */ }
    }
    return cleanText(el.getAttribute('placeholder') || el.getAttribute('title') || el.innerText || el.textContent || el.value || '');
  }
  function matchesLandmark(el) {
    if (!wantLm) return true;
    try {
      let c = el;
      while (c && c.nodeType === 1) {
        const r = (c.getAttribute && c.getAttribute('role') || '').toLowerCase();
        const t = (c.tagName || '').toLowerCase();
        const lmRole = r || (t === 'nav' ? 'navigation' : t === 'header' ? 'banner' : t === 'footer' ? 'contentinfo' : t === 'aside' ? 'complementary' : t);
        if (lmRole === wantLm || (c.getAttribute && cleanText(c.getAttribute('aria-label')).toLowerCase().includes(wantLm))) return true;
        c = c.parentElement;
      }
    } catch (_) { /* best-effort DOM/iframe boundary */ }
    return false;
  }
  function collectRoots(root, offX, offY, out) {
    out.push({ root, offX, offY });
    const w = (root.ownerDocument || document).createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
    let n;
    while ((n = w.nextNode())) {
      if (n.shadowRoot) collectRoots(n.shadowRoot, offX, offY, out);
      if (n.tagName === 'IFRAME') {
        try {
          if (n.contentDocument && n.contentDocument.documentElement) {
            const fr = n.getBoundingClientRect();
            collectRoots(n.contentDocument, offX + fr.left, offY + fr.top, out);
          }
        } catch (_) { /* best-effort DOM/iframe boundary */ }
      }
    }
  }
  const roots = [];
  try { collectRoots(document, 0, 0, roots); } catch (_) { roots.push({ root: document, offX: 0, offY: 0 }); }

  let hit = null;
  if (somId && Array.isArray(window.__heav3nsSomElements) && window.__heav3nsSomElements[somId - 1]) {
    const entry = window.__heav3nsSomElements[somId - 1];
    const cand = entry && entry.el ? entry.el : entry;
    if (cand && cand.isConnected) hit = { el: cand, offX: entry.offX || 0, offY: entry.offY || 0 };
  }
  if (!hit && sel) {
    for (const r of roots) {
      try {
        const c = r.root.querySelector(sel);
        if (c && !isInertOrHidden(c)) { hit = { el: c, offX: r.offX, offY: r.offY }; break; }
      } catch (_) { /* best-effort DOM/iframe boundary */ }
    }
  }
  if (!hit && (wantRole || lbl)) {
    const exactMatches = [];
    const partialMatches = [];
    for (const r of roots) {
      const w = (r.root.ownerDocument || document).createTreeWalker(r.root, NodeFilter.SHOW_ELEMENT);
      let n;
      while ((n = w.nextNode())) {
        if (isInertOrHidden(n)) continue;
        const rect = n.getBoundingClientRect ? n.getBoundingClientRect() : null;
        if (!rect || rect.width < 2 || rect.height < 2) continue;
        if (wantRole && normRole(n) !== wantRole) continue;
        if (!matchesLandmark(n)) continue;
        const nm = accName(n, r.root).toLowerCase();
        if (!lbl) {
          exactMatches.push({ el: n, offX: r.offX, offY: r.offY });
        } else if (nm === lbl) {
          exactMatches.push({ el: n, offX: r.offX, offY: r.offY });
        } else if (nm.length > 0 && nm.length <= 200 && nm.includes(lbl)) {
          partialMatches.push({ el: n, offX: r.offX, offY: r.offY });
        }
      }
    }
    const pool = exactMatches.length ? exactMatches : partialMatches;
    hit = pool[nthIdx] || pool[0] || null;
  }
  if (!hit) return { found: false };
  const el = hit.el;
  try {
    const r0 = el.getBoundingClientRect();
    const outOfView = r0.top < 24 || r0.bottom > (window.innerHeight - 24) || r0.left < 16 || r0.right > (window.innerWidth - 16);
    if (outOfView) el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
  } catch (_) { /* best-effort DOM/iframe boundary */ }
  if (doFocus) { try { el.focus(); } catch (_) { /* best-effort DOM/iframe boundary */ } }
  if (doClear) {
    try {
      if ('value' in el) { el.value = ''; el.dispatchEvent(new Event('input', { bubbles: true })); }
      else if (el.isContentEditable) { el.textContent = ''; }
    } catch (_) { /* best-effort DOM/iframe boundary */ }
  }
  const rect = el.getBoundingClientRect();
  const gx = rect.left + hit.offX;
  const gy = rect.top + hit.offY;
  const inputType = (el.getAttribute && el.getAttribute('type') || '').toLowerCase();
  const tag = (el.tagName || '').toUpperCase();
  const resolvedRole = normRole(el);
  const text = accName(el, document).slice(0, 120);
  const chromeTop = Math.max(0, Math.min(240, Math.round((window.outerHeight || window.innerHeight || 800) - (window.innerHeight || 800))));
  const wx = Math.round(window.screenX || 0);
  const wy = Math.round(window.screenY || 0);
  const cx = Math.round(gx + rect.width / 2);
  const cy = Math.round(gy + rect.height / 2);
  const isDisabled = Boolean(el.disabled || (el.getAttribute && el.getAttribute('aria-disabled') === 'true'));
  const isDraggable = Boolean(el.draggable || (el.closest && el.closest('[draggable="true"]')));
  let surfaceKind = 'standard_dom';
  if (tag === 'CANVAS') {
    const hint = ((el.getAttribute && (el.getAttribute('data-renderer') || el.getAttribute('data-context') || el.id || el.className)) || '').toString().toLowerCase();
    surfaceKind = hint.includes('webgl2') ? 'webgl2' : hint.includes('webgl') || hint.includes('three') || hint.includes('gl') ? 'webgl' : hint.includes('webgpu') ? 'webgpu' : 'canvas_2d';
  } else if (tag === 'SVG') {
    surfaceKind = 'svg_canvas';
  } else if (tag.includes('-') && !el.shadowRoot) {
    surfaceKind = 'closed_shadow_host';
  }
  let occluded = false;
  let occludedBy = '';
  try {
    if (hit.offX === 0 && hit.offY === 0 && cx >= 0 && cy >= 0 && cx <= (window.innerWidth || 1280) && cy <= (window.innerHeight || 800)) {
      const rootNode = (el.getRootNode && el.getRootNode()) || document;
      const topHit = (rootNode.elementFromPoint && rootNode.elementFromPoint(cx, cy)) || document.elementFromPoint(cx, cy);
      if (topHit && topHit !== el && !el.contains(topHit) && !topHit.contains(el)) {
        const sameLabel = el.id && topHit.tagName === 'LABEL' && topHit.htmlFor === el.id;
        if (!sameLabel) {
          occluded = true;
          occludedBy = (normRole(topHit) + ' "' + accName(topHit, document).slice(0, 60) + '"').trim();
        }
      }
    }
  } catch (_) { /* best-effort DOM/iframe boundary */ }
  return {
    found: true,
    x: cx,
    y: cy,
    screenX: wx + cx,
    screenY: wy + chromeTop + cy,
    width: Math.round(rect.width),
    height: Math.round(rect.height),
    bounds: [Math.round(gx), Math.round(gy), Math.round(rect.width), Math.round(rect.height)],
    screenBounds: [Math.round(wx + gx), Math.round(wy + chromeTop + gy), Math.round(rect.width), Math.round(rect.height)],
    windowScreenBounds: [wx, wy, Math.round(window.outerWidth || window.innerWidth || 1280), Math.round(window.outerHeight || window.innerHeight || 800)],
    id: String(el.id || ''),
    tag,
    role: resolvedRole,
    label: text,
    disabled: isDisabled,
    occluded,
    occludedBy,
    isDraggable,
    surfaceKind,
    isPassword: inputType === 'password'
  };
})()"#;

/// Generates an accessibility-first Set-of-Marks DOM snapshot script that:
/// - Pierces both open `ShadowRoot`s and accessible same-origin `<iframe>`s (translating bounds to top viewport)
/// - Computes W3C AccName 1.2 accessible names (`aria-labelledby`, `aria-label`, `<label for>`, wrapping `<label>`, `img[alt]`, `placeholder`, `title`, `innerText`)
/// - Excludes `[inert]` and `[aria-hidden="true"]` subtrees so background ghost elements behind modals are never targeted
/// - Extracts full WAI-ARIA states (`expanded`, `selected`, `pressed`, `invalid`, `required`, `readonly`, `busy`, `current`, `hasPopup`, `errorMessage`, `description`, `autocomplete`, `landmark`)
/// - Captures WCAG Landmarks, Heading Outline (`h1`-`h6`), Skip Links, and ARIA Live Regions (`aria-live`, `role=status|alert|log`)
pub fn build_a11y_enriched_som_script(max_elements: usize) -> String {
    let cap = max_elements.clamp(8, 250);
    format!("(() => {{\n  const MAX = {cap};\n{A11Y_ENRICHED_SOM_JS_BODY}")
}

/// Generates a Playwright `getByRole` + Shadow-DOM + Same-Origin Iframe element resolver script.
/// Supports `som_id`, `role` + `name` (with optional `landmark` scope & `nth`), `selector`, and `label`.
#[allow(clippy::too_many_arguments)]
pub fn build_a11y_role_resolve_script(
    som_id: Option<u64>,
    selector: Option<&str>,
    label: Option<&str>,
    role: Option<&str>,
    landmark: Option<&str>,
    nth: usize,
    focus: bool,
    clear: bool,
) -> String {
    let som_json = som_id.map(|v| v.to_string()).unwrap_or_else(|| "null".to_string());
    let sel_json = serde_json::to_string(selector.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let lbl_json = serde_json::to_string(label.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let role_json = serde_json::to_string(role.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let lm_json = serde_json::to_string(landmark.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    format!(
        "(() => {{\n  const somId = {som_json};\n  const sel = {sel_json};\n  const lbl = {lbl_json}.trim().toLowerCase();\n  const wantRole = {role_json}.trim().toLowerCase();\n  const wantLm = {lm_json}.trim().toLowerCase();\n  const nthIdx = {nth};\n  const doFocus = {focus};\n  const doClear = {clear};\n{A11Y_ROLE_RESOLVE_JS_BODY}"
    )
}
