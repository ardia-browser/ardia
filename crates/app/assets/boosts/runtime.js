if (!globalThis.ardiaBoosts) {
  const SELF = Math.random().toString(36).slice(2);
  const FONTS = {
    system: '-apple-system, BlinkMacSystemFont, "SF Pro Text", "Inter", system-ui, sans-serif',
    serif: '"Newsreader", "Iowan Old Style", Georgia, serif',
    mono: '"JetBrains Mono", ui-monospace, "SF Mono", Menlo, monospace',
    geometric: '"Plus Jakarta Sans", "Avenir Next", -apple-system, sans-serif',
    editorial: '"Instrument Serif", "New York", Georgia, serif',
    playful: '"Fredoka", ui-rounded, "Chalkboard SE", sans-serif',
  };
  const STATE_CLS = /^(?:is-|has-)?(?:active|hover|hovered|focus|focused|open|selected|visible|hidden|current)$/i;
  const GEN_CLS = /^(?:css|sc|jsx|emotion|styled|svelte|tw|ng-tns|_)[-_]?[a-z0-9]*\d/i;
  const BLOCK_TAGS = new Set(["ARTICLE", "ASIDE", "SECTION", "HEADER", "FOOTER", "NAV", "FIGURE", "FORM", "LI", "BLOCKQUOTE"]);
  const SECTION_TAGS = new Set(["SECTION", "ASIDE", "HEADER", "FOOTER", "NAV"]);
  const clamp01 = (v) => Math.max(0, Math.min(1, Number.isFinite(v) ? v : 0));
  const mix = (a, b, t) => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
  const hex = (c) => "#" + c.map((v) => Math.round(clamp01(v) * 255).toString(16).padStart(2, "0")).join("");
  const rgba = (c, a) => `rgba(${Math.round(clamp01(c[0]) * 255)},${Math.round(clamp01(c[1]) * 255)},${Math.round(clamp01(c[2]) * 255)},${a})`;
  const rgbToHsl = (r, g, b) => {
    const max = Math.max(r, g, b), min = Math.min(r, g, b), l = (max + min) / 2;
    if (max === min) return [0, 0, l];
    const d = max - min, s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    const h = max === r ? ((g - b) / d + (g < b ? 6 : 0)) / 6 : max === g ? ((b - r) / d + 2) / 6 : ((r - g) / d + 4) / 6;
    return [h, s, l];
  };
  const hslToRgb = (h, s, l) => {
    h = ((h % 1) + 1) % 1;
    if (s === 0) return [l, l, l];
    const q = l < 0.5 ? l * (1 + s) : l + s - l * s, p = 2 * l - q;
    const f = (t) => {
      t = t < 0 ? t + 1 : t > 1 ? t - 1 : t;
      return t < 1 / 6 ? p + (q - p) * 6 * t : t < 0.5 ? q : t < 2 / 3 ? p + (q - p) * (2 / 3 - t) * 6 : p;
    };
    return [f(h + 1 / 3), f(h), f(h - 1 / 3)];
  };
  const cssEscape = (s) => (typeof CSS !== "undefined" && CSS.escape ? CSS.escape(s) : String(s).replace(/([^\w-])/g, "\\$1"));
  const badToken = (t) => !t || t.length > 40 || /\d{3,}/.test(t) || GEN_CLS.test(t) || /[^\w-]/.test(t);
  const stableClasses = (el) => [...(el.classList || [])].filter((c) => !badToken(c) && !STATE_CLS.test(c));
  const MAX_SELECTOR_BYTES = 512;
  const storable = (sel) =>
    encodeURIComponent(sel).replace(/%../g, "x").length <= MAX_SELECTOR_BYTES && !/[\u0000-\u001f\u007f-\u009f{};<]|\/\*|\*\//.test(sel);
  const matchesOnly = (sel, el) => {
    try { if (!storable(sel)) return false; const m = document.querySelectorAll(sel); return m.length === 1 && m[0] === el; } catch { return false; }
  };
  const selectorFor = (el) => {
    if (!el || el.nodeType !== 1) return null;
    if (el.dataset && el.dataset.zapId) {
      const s = `[data-zap-id="${cssEscape(el.dataset.zapId)}"]`;
      if (matchesOnly(s, el)) return s;
    }
    if (el.id && !badToken(el.id) && /^[A-Za-z]/.test(el.id)) {
      const s = "#" + cssEscape(el.id);
      if (matchesOnly(s, el)) return s;
    }
    const tag = cssEscape(el.localName || el.tagName.toLowerCase());
    const cls = stableClasses(el);
    for (let n = 1; n <= Math.min(2, cls.length); n++) {
      const s = tag + cls.slice(0, n).map((c) => "." + cssEscape(c)).join("");
      if (matchesOnly(s, el)) return s;
    }
    const parts = [];
    for (let cur = el, d = 0; cur && cur !== document.documentElement && d < 20; cur = cur.parentElement, d++) {
      const t = cssEscape(cur.localName || cur.tagName.toLowerCase());
      const c = stableClasses(cur).slice(0, 1).map((x) => "." + cssEscape(x)).join("");
      let seg = t + c;
      if (cur.parentElement) {
        const sibs = [...cur.parentElement.children].filter((x) => x.localName === cur.localName);
        if (sibs.length > 1) seg += `:nth-of-type(${sibs.indexOf(cur) + 1})`;
      }
      parts.unshift(seg);
      const joined = parts.join(" > ");
      if (matchesOnly(joined, el)) return joined;
    }
    const last = parts.join(" > ");
    return matchesOnly(last, el) ? last : null;
  };
  const SHEETS = ["still", "theme", "hidden", "ghost", "root", "sizes", "marks", "user", "picked", "cursor"];
  const SHARED = ["still", "sizes", "marks"];
  const owned = new Map();
  const sheet = (name) => {
    if (!owned.has(name)) owned.set(name, new CSSStyleSheet());
    return owned.get(name);
  };
  const withOurs = (root, names) => {
    const ours = names.map(sheet);
    const now = [...root.adoptedStyleSheets];
    if (now.slice(-ours.length).every((one, at) => one === ours[at]) && now.length >= ours.length) return;
    root.adoptedStyleSheets = [...now.filter((one) => !ours.includes(one)), ...ours];
  };
  const sheets = {
    set(name, css) {
      const one = sheet(name);
      if (one.ardiaText === css) return;
      one.ardiaText = css;
      one.replaceSync(css);
      if (css) withOurs(document, SHEETS);
    },
    pause(names, paused) {
      for (const name of names) sheet(name).disabled = paused;
    },
    keep: () => withOurs(document, SHEETS),
    share: (root) => withOurs(root, SHARED),
    unshare(root) {
      const ours = SHARED.map(sheet);
      root.adoptedStyleSheets = [...root.adoptedStyleSheets].filter((one) => !ours.includes(one));
    },
  };
  const readable = makeReadable(sheets);
  const setUserCss = (css) => {
    const imports = /@import\b/i.test(css);
    sheets.set("user", imports ? "" : css);
    let node = document.getElementById("__ardia_boost_user_css");
    if (!imports) return node?.remove();
    if (!node) {
      node = Object.assign(document.createElement("style"), { id: "__ardia_boost_user_css" });
      (document.head || document.documentElement).appendChild(node);
    }
    if (node.textContent !== css) node.textContent = css;
  };
  const rooted = () => document.documentElement ? Promise.resolve() : new Promise((ready) => {
    const waiting = new MutationObserver(() => {
      if (!document.documentElement) return;
      waiting.disconnect();
      ready();
    });
    waiting.observe(document, { childList: true });
  });
  const take = () => { document.documentElement.dataset.ardiaBoostBy = SELF; };
  const mine = () => document.documentElement?.dataset.ardiaBoostBy === SELF;
  const setGrain = (amount) => {
    let g = document.querySelector("ardia-boost-grain");
    if (!amount || amount <= 0.005) { if (g) g.remove(); return; }
    if (!g) {
      g = document.createElement("ardia-boost-grain");
      document.documentElement.appendChild(g);
    }
    const op = (clamp01(amount) * 0.42).toFixed(3);
    g.style.cssText = `all:initial!important;position:fixed!important;inset:0!important;pointer-events:none!important;z-index:2147483645!important;mix-blend-mode:overlay!important;opacity:${op}!important;background-image:url("data:image/svg+xml,%3Csvg viewBox='0 0 160 160' xmlns='http://www.w3.org/2000/svg'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='0.88' numOctaves='3' stitchTiles='stitch'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' filter='url(%23n)' opacity='0.55'/%3E%3C/svg%3E")!important;`;
  };
  const buildTheme = (theme, uiDark) => {
    if (!theme || !Array.isArray(theme.stops) || !theme.stops.length) return null;
    const rgb1 = theme.stops[0];
    const rgb2 = theme.stops[1] || rgb1;
    const [h1, s1, l1] = rgbToHsl(rgb1[0], rgb1[1], rgb1[2]);
    const [h2, s2] = rgbToHsl(rgb2[0], rgb2[1], rgb2[2]);
    const t = clamp01(theme.intensity ?? 0.36);
    const dark = theme.mode === "dark" || (theme.mode === "auto" && !!uiDark);
    const background = ([r, g, b]) => {
      const [h, s] = rgbToHsl(r, g, b);
      return dark
        ? mix([0.09, 0.095, 0.11], hslToRgb(h, Math.min(0.65, s * 0.85), 0.15), 0.18 + t * 0.62)
        : mix([1, 1, 1], hslToRgb(h, Math.min(0.72, s * 0.85), Math.max(0.86, 0.97 - t * 0.08)), t * 0.85);
    };
    const bg = background(rgb1);
    const surf = dark
      ? mix([0.135, 0.14, 0.16], hslToRgb(h1, Math.min(0.6, s1 * 0.78), 0.21), 0.2 + t * 0.62)
      : mix([0.965, 0.965, 0.96], hslToRgb(h1, Math.min(0.65, s1 * 0.78), Math.max(0.8, 0.94 - t * 0.08)), 0.15 + t * 0.8);
    const ink = dark
      ? mix([0.95, 0.96, 0.98], hslToRgb(h1, Math.min(0.35, s1), 0.94), t * 0.35)
      : mix([0.086, 0.094, 0.114], hslToRgb(h1, Math.min(0.55, s1 * 0.7), 0.15), t * 0.55);
    const acc = hslToRgb(h1, Math.min(0.85, Math.max(0.36, s1)), dark ? Math.max(0.58, Math.min(0.74, l1 + 0.12)) : Math.max(0.36, Math.min(0.5, l1)));
    const acc2 = hslToRgb(h2, Math.min(0.85, Math.max(0.38, s2)), dark ? 0.64 : 0.46);
    const wash = theme.stops.length < 2 ? "" : theme.stops.map((stop) => hex(background(stop))).join(",");
    const css = `html[data-ardia-boost="1"]{color-scheme:${dark ? "dark" : "light"};--ardia-boost-bg:${hex(bg)};--ardia-boost-surface:${hex(surf)};--ardia-boost-ink:${hex(ink)};--ardia-boost-ink-2:${rgba(ink, 0.68)};--ardia-boost-border:${rgba(ink, 0.11)};--ardia-boost-accent:${hex(acc)};--ardia-boost-accent-2:${hex(acc2)};--ardia-boost-accent-soft:${rgba(acc, dark ? 0.16 : 0.12)};background-color:${hex(bg)}!important;color:${hex(ink)}!important}html[data-ardia-boost="1"] body{background-color:${hex(bg)}!important;color:${hex(ink)}!important}html[data-ardia-boost="1"] a{color:${hex(acc)}!important}html[data-ardia-boost="1"] article,html[data-ardia-boost="1"] aside,html[data-ardia-boost="1"] nav,html[data-ardia-boost="1"] header,html[data-ardia-boost="1"] footer{border-color:${rgba(ink, 0.11)}!important}${wash ? `html[data-ardia-boost="1"]{background-image:linear-gradient(135deg,${wash})!important;background-attachment:fixed!important}html[data-ardia-boost="1"] body{background-color:transparent!important}` : ""}`;
    return { css, look: { dark, background: bg, surface: surf, ink, accent: acc } };
  };
  const pickable = (el) => !!el && el.nodeType === 1 && el !== document.documentElement && el !== document.body && !/^ARDIA-BOOST-/.test(el.tagName);
  const fitsArea = (el, frac) => {
    const r = el.getBoundingClientRect();
    return r.width > 4 && r.height > 4 && r.width * r.height < (innerWidth || 1280) * (innerHeight || 800) * frac;
  };
  const blockOf = (el) => {
    if (el.dataset && el.dataset.zapBlock) {
      const m = document.querySelector(`[data-zap-id="${cssEscape(el.dataset.zapBlock)}"]`);
      if (pickable(m)) return m;
    }
    for (let cur = el, d = 0; cur && cur !== document.body && d < 6; cur = cur.parentElement, d++) {
      if (BLOCK_TAGS.has(cur.tagName) && fitsArea(cur, 0.82)) return cur;
    }
    return pickable(el.parentElement) && fitsArea(el.parentElement, 0.72) ? el.parentElement : el;
  };
  const sectionOf = (el) => {
    if (el.dataset && el.dataset.zapSection) {
      const m = document.querySelector(`[data-zap-id="${cssEscape(el.dataset.zapSection)}"]`);
      if (pickable(m)) return m;
    }
    for (let cur = el, d = 0; cur && cur !== document.body && d < 10; cur = cur.parentElement, d++) {
      if (SECTION_TAGS.has(cur.tagName) && fitsArea(cur, 0.92)) return cur;
    }
    return blockOf(el);
  };
  const resolveTargets = (el, level) => {
    if (!pickable(el)) return [];
    if (level <= 1) return [el];
    const block = blockOf(el);
    if (level === 2) return [block];
    if (level === 3) {
      const grp = (el.dataset && el.dataset.zapGroup) || (block.dataset && block.dataset.zapGroup);
      if (grp) {
        const all = [...document.querySelectorAll(`[data-zap-group="${cssEscape(grp)}"]`)].filter((n) => pickable(n) && n.offsetParent !== null);
        if (all.length > 1) return [all.includes(block) ? block : all[0], ...all.filter((n) => n !== (all.includes(block) ? block : all[0]))].slice(0, 32);
      }
      const cls = stableClasses(block)[0];
      const peers = cls
        ? [...document.querySelectorAll(`${cssEscape(block.localName)}.${cssEscape(cls)}`)].filter((n) => pickable(n) && fitsArea(n, 0.6))
        : block.parentElement
          ? [...block.parentElement.children].filter((n) => n.localName === block.localName && pickable(n))
          : [block];
      if (peers.length > 1) return [block, ...peers.filter((n) => n !== block)].slice(0, 32);
      return [block];
    }
    return [sectionOf(el)];
  };
  const labelFor = (el, level, count) => {
    if (!el) return "Element";
    if (el.dataset && el.dataset.zapLabel) return count > 1 ? `Similar ${el.dataset.zapLabel.toLowerCase()}s` : el.dataset.zapLabel;
    const aria = el.getAttribute && el.getAttribute("aria-label");
    if (aria && aria.trim()) return aria.trim().slice(0, 48);
    const cls = stableClasses(el)[0];
    const base = cls ? cls.replace(/[-_]+/g, " ") : el.localName;
    const named = base.charAt(0).toUpperCase() + base.slice(1);
    return count > 1 ? `Similar ${named.toLowerCase()}s` : level === 4 ? `${named} section` : named;
  };
  let ghostCallout = null;
  const clearGhostPreview = () => {
    for (const el of document.querySelectorAll('[data-ardia-boost-ghost="1"]')) {
      el.removeAttribute("data-ardia-boost-ghost");
    }
    if (ghostCallout) { ghostCallout.remove(); ghostCallout = null; }
    return true;
  };
  const ghostPreview = (selectors) => {
    clearGhostPreview();
    if (!Array.isArray(selectors) || !selectors.length) return true;
    let first = null;
    for (const sel of selectors) {
      try {
        for (const el of document.querySelectorAll(sel)) {
          el.setAttribute("data-ardia-boost-ghost", "1");
          if (!first) first = el;
        }
      } catch {}
    }
    if (first && first.getBoundingClientRect) {
      const r = first.getBoundingClientRect();
      ghostCallout = document.createElement("ardia-boost-ghost-callout");
      ghostCallout.style.cssText = "all:initial!important;position:fixed!important;inset:0!important;pointer-events:none!important;z-index:2147483646!important;";
      const root = ghostCallout.attachShadow ? ghostCallout.attachShadow({ mode: "closed" }) : ghostCallout;
      const pill = document.createElement("div");
      pill.textContent = "↩ Hidden · click chip to restore";
      pill.style.cssText = `position:fixed;left:${Math.max(8, r.left).toFixed(1)}px;top:${Math.max(8, r.top - 12).toFixed(1)}px;height:22px;padding:0 8px;border-radius:7px;background:#fff;border:1px dashed #E5484D;color:#CE2C31;font:600 10.5px/22px -apple-system,system-ui,sans-serif;box-shadow:0 4px 12px rgba(0,0,0,0.12);white-space:nowrap;`;
      root.appendChild(pill);
      document.documentElement.appendChild(ghostCallout);
    }
    return true;
  };
  let zap = null;
  let lastSync = 0;
  let endedZap = 0;
  let hasZaps = false;
  let lastHovered = null;
  const editable = (el) => !!el && (el.isContentEditable || /^(?:INPUT|TEXTAREA|SELECT)$/.test(el.tagName || ""));
  const stopZap = (generation = Infinity) => {
    if (generation !== Infinity) endedZap = Math.max(endedZap, generation);
    if (zap && zap.generation <= generation) zap.finish({ kind: "done" });
    return true;
  };
  const HIDE = ":not([data-ardia-boost-ghost=\"1\"]){display:none!important;position:absolute!important;clip-path:inset(50%)!important;opacity:0!important;pointer-events:none!important}";
  const api = {
    async apply(cfg, sync = lastSync) {
      await rooted();
      if (sync < lastSync) return { stale: true };
      lastSync = sync;
      take();
      hasZaps = !!(cfg && cfg.zappedSelectors && cfg.zappedSelectors.length);
      sheets.set("picked", "");
      if (!cfg || !cfg.enabled) {
        readable.stop();
        delete document.documentElement.dataset.ardiaBoost;
        for (const name of ["theme", "hidden", "ghost"]) sheets.set(name, "");
        setUserCss("");
        setGrain(0);
        return { applied: false };
      }
      document.documentElement.dataset.ardiaBoost = "1";
      const theme = buildTheme(cfg.theme, cfg.uiDark);
      const parts = theme ? [theme.css] : [];
      if (cfg.font && cfg.font !== "system" && FONTS[cfg.font]) {
        parts.push(`html[data-ardia-boost="1"],html[data-ardia-boost="1"] body,html[data-ardia-boost="1"] button,html[data-ardia-boost="1"] input{font-family:${FONTS[cfg.font]}!important}`);
      }
      if (cfg.textCase && cfg.textCase !== "none") {
        parts.push(`html[data-ardia-boost="1"] body{text-transform:${cfg.textCase}!important}`);
      }
      sheets.set("theme", parts.join("\n"));
      sheets.set("ghost", `[data-ardia-boost-ghost="1"]{opacity:0.48!important;outline:2px dashed #E5484D!important;outline-offset:2px!important;background:rgba(229,72,77,0.06)!important;pointer-events:none!important}`);
      sheets.set("hidden", (cfg.zappedSelectors || []).map((selector) => selector + HIDE).join("\n"));
      setUserCss(cfg.codeEnabled && cfg.css ? cfg.css : "");
      setGrain(cfg.theme ? cfg.theme.grain : 0);
      const sizePct = Math.max(85, Math.min(130, Number(cfg.sizePct) || 100));
      const font = (cfg.font !== "system" && FONTS[cfg.font]) || null;
      if (theme || font || sizePct !== 100) readable.start({ theme: theme && theme.look, font, sizePct, owns: mine });
      else readable.stop();
      return { applied: true };
    },
    ghostPreview,
    clearGhostPreview,
    stopZap,
    setZapIntensity(level) {
      if (zap) zap.setLevel(level);
      return zap ? zap.level : Math.max(1, Math.min(4, Math.round(level || 1)));
    },
    resolveTargets,
    readable,
    async startZap(initialLevel, undoKey, generation = Infinity) {
      await rooted();
      if (generation <= endedZap) return { kind: "done" };
      if (zap) zap.finish({ kind: "replaced" });
      take();
      return new Promise((resolve) => {
        const host = document.createElement("ardia-boost-zap");
        host.style.cssText = "all:initial!important;position:fixed!important;inset:0!important;pointer-events:none!important;z-index:2147483647!important;";
        const root = host.attachShadow ? host.attachShadow({ mode: "closed" }) : host;
        const style = document.createElement("style");
        style.textContent = `.p{position:fixed;left:0;top:0;box-sizing:border-box;border:2px solid #E5484D;background:rgba(229,72,77,0.09);box-shadow:0 0 0 3px rgba(229,72,77,0.15);border-radius:10px;display:none;transition:transform 110ms cubic-bezier(0.23,1,0.32,1),width 110ms cubic-bezier(0.23,1,0.32,1),height 110ms cubic-bezier(0.23,1,0.32,1)}.s{position:fixed;left:0;top:0;box-sizing:border-box;border:1.75px dashed #E5484D;background:rgba(229,72,77,0.055);border-radius:9px}.t{position:fixed;left:0;top:0;display:none;height:22px;padding:0 8px;border-radius:7px;background:#E5484D;color:#fff;font:600 11px/22px -apple-system,system-ui,sans-serif;white-space:nowrap;box-shadow:0 4px 12px rgba(229,72,77,0.3)}`;
        root.appendChild(style);
        const secWrap = document.createElement("div");
        const primary = document.createElement("div");
        primary.className = "p";
        const tag = document.createElement("div");
        tag.className = "t";
        root.appendChild(secWrap);
        root.appendChild(primary);
        root.appendChild(tag);
        sheets.set("cursor", `*,*::before,*::after{cursor:url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='22' height='22' viewBox='0 0 24 24'%3E%3Cpath d='M13.2 2L4 13.6h6.4L9.2 22 20 10.4h-6.4L13.2 2Z' fill='%23E5484D' stroke='%23FFFFFF' stroke-width='1.8' stroke-linejoin='round'/%3E%3C/svg%3E") 6 4,crosshair!important}`);
        let hovered = null;
        let targets = [];
        const session = {
          generation: generation === Infinity ? 0 : generation,
          level: Math.max(1, Math.min(4, Math.round(initialLevel || 1))),
          setLevel(next) {
            session.level = Math.max(1, Math.min(4, Math.round(next || 1)));
            draw();
          },
          finish(result) {
            if (zap !== session) return;
            zap = null;
            listen(false);
            host.remove();
            sheets.set("cursor", "");
            resolve(result);
          },
        };
        const draw = () => {
          targets = hovered && hovered.isConnected ? resolveTargets(hovered, session.level) : [];
          secWrap.replaceChildren();
          if (!targets.length) { primary.style.display = "none"; tag.style.display = "none"; return; }
          const r = targets[0].getBoundingClientRect();
          primary.style.display = "block";
          primary.style.transform = `translate3d(${(r.left - 3).toFixed(1)}px,${(r.top - 3).toFixed(1)}px,0)`;
          primary.style.width = `${(r.width + 6).toFixed(1)}px`;
          primary.style.height = `${(r.height + 6).toFixed(1)}px`;
          for (const el of targets.slice(1)) {
            const sr = el.getBoundingClientRect();
            const box = document.createElement("div");
            box.className = "s";
            box.style.transform = `translate3d(${(sr.left - 2).toFixed(1)}px,${(sr.top - 2).toFixed(1)}px,0)`;
            box.style.width = `${(sr.width + 4).toFixed(1)}px`;
            box.style.height = `${(sr.height + 4).toFixed(1)}px`;
            secWrap.appendChild(box);
          }
          const lbl = labelFor(targets[0], session.level, targets.length);
          tag.textContent = targets.length > 1 ? `⚡ ${lbl} (${targets.length})` : `⚡ ${lbl}`;
          tag.style.display = "block";
          const tx = Math.max(8, Math.min((innerWidth || 1280) - 180, r.left - 3));
          const ty = r.top >= 30 ? r.top - 26 : r.bottom + 6;
          tag.style.transform = `translate3d(${tx.toFixed(1)}px,${ty.toFixed(1)}px,0)`;
        };
        const block = (e) => { e.preventDefault(); e.stopImmediatePropagation(); };
        const onMove = (e) => {
          const under = document.elementFromPoint(e.clientX, e.clientY);
          const el = pickable(under) ? under : null;
          if (el !== hovered) { hovered = el; draw(); }
        };
        const onClick = (e) => {
          block(e);
          if (!e.isTrusted || e.button !== 0) return;
          onMove(e);
          const selectors = [...new Set(targets.map(selectorFor).filter(Boolean))];
          if (!selectors.length) return;
          const label = labelFor(targets[0], session.level, targets.length);
          sheets.set("picked", selectors.map((selector) => selector + HIDE).join("\n"));
          session.finish({ kind: "zapped", selectors, label });
        };
        const onKey = (e) => {
          if (!e.isTrusted) return;
          const held = e.ctrlKey || e.metaKey || e.altKey || e.shiftKey;
          const step = { "]": 1, ArrowUp: 1, "[": -1, ArrowDown: -1 }[e.key];
          const target = (e.composedPath && e.composedPath()[0]) || e.target;
          if (e.key === "Escape") { block(e); session.finish({ kind: "done" }); return; }
          if (editable(target)) return;
          if (step && !held) {
            block(e);
            session.setLevel(session.level + step);
            lastHovered = hovered;
            session.finish({ kind: "intensity", level: session.level });
          } else if (hasZaps && e.key.toLowerCase() === "z" && !e.altKey && !e.shiftKey && e.metaKey === (undoKey === "meta") && e.ctrlKey === (undoKey !== "meta")) {
            block(e);
            session.finish({ kind: "undo" });
          }
        };
        const onScroll = () => requestAnimationFrame(draw);
        const onHide = () => session.finish({ kind: "done" });
        const press = ["mousedown", "mouseup", "pointerdown", "pointerup", "contextmenu"];
        const listen = (on) => {
          const m = on ? "addEventListener" : "removeEventListener";
          window[m]("pointermove", onMove, true);
          window[m]("click", onClick, true);
          for (const ev of press) window[m](ev, block, true);
          window[m]("keydown", onKey, true);
          window[m]("scroll", onScroll, { capture: true, passive: true });
          window[m]("resize", onScroll);
          window[m]("pagehide", onHide);
        };
        zap = session;
        document.documentElement.appendChild(host);
        listen(true);
        hovered = lastHovered;
        lastHovered = null;
        draw();
      });
    },
  };
  globalThis.ardiaBoosts = api;
}
