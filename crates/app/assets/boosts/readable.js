const makeReadable = (sheets) => {
  const SURFACE = "data-ardia-boost-surface";
  const INK = "data-ardia-boost-ink";
  const SIZE = "data-ardia-boost-size";
  const FONT = "data-ardia-boost-font";
  const MARKS = [SURFACE, INK, SIZE, FONT];
  const KEPT_FONTS = /mono|courier|consolas|menlo|code|icon|symbol|awesome|glyph|emoji|dingbat|math/i;
  const PICTURES = /^[\s\ue000-\uf8ff\u{f0000}-\u{10ffff}]+$/u;
  const SKIPPED = new Set(["SCRIPT", "STYLE", "LINK", "META", "HEAD", "TITLE", "NOSCRIPT", "TEMPLATE", "BR", "IFRAME", "OBJECT", "EMBED", "CANVAS", "VIDEO", "IMG"]);
  const FIELDS = new Set(["INPUT", "TEXTAREA", "SELECT", "BUTTON"]);
  const FIRST = ":not(#ardia-boost):not(#ardia-boost):not(#ardia-boost)";
  const SLICE = 400;
  const SLICE_MS = 6;
  const ENOUGH = 4.5;
  const LIGHT_INK = [0.96, 0.965, 0.975];
  const DARK_INK = [0.09, 0.095, 0.11];
  const colors = new Map();
  let pixel = null;
  const parse = (text) => {
    const known = colors.get(text);
    if (known) return known;
    const plain = /^rgba?\(([\d.]+), ([\d.]+), ([\d.]+)(?:, ([\d.]+))?\)$/.exec(text);
    let color = plain && [plain[1] / 255, plain[2] / 255, plain[3] / 255, plain[4] === undefined ? 1 : Number(plain[4])];
    if (!color) {
      pixel ??= Object.assign(document.createElement("canvas"), { width: 1, height: 1 }).getContext("2d", { willReadFrequently: true });
      pixel.clearRect(0, 0, 1, 1);
      pixel.fillStyle = text;
      pixel.fillRect(0, 0, 1, 1);
      color = [...pixel.getImageData(0, 0, 1, 1).data].map((part) => part / 255);
    }
    if (colors.size > 4096) colors.clear();
    colors.set(text, color);
    return color;
  };
  const linear = (v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
  const luminance = (c) => 0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2]);
  const contrast = (a, b) => {
    const [x, y] = [luminance(a), luminance(b)];
    return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
  };
  const over = (top, under) => [0, 1, 2].map((i) => top[i] * top[3] + under[i] * (1 - top[3]));
  const near = (a, b) => [0, 1, 2].every((i) => Math.abs(a[i] - b[i]) < 0.012);
  const neutral = (c) => Math.max(c[0], c[1], c[2]) - Math.min(c[0], c[1], c[2]) < 0.2;
  const opposes = (c, dark) => (dark ? luminance(c) > 0.3 : luminance(c) < 0.18);
  const judge = (seen, look) => {
    const { background, image, color, under, fixed } = seen;
    let backdrop = under;
    let surface = false;
    if (image) backdrop = { color: null };
    else if (background[3] > 0.01) {
      const solid = under.color ? over(background, under.color) : background[3] > 0.98 ? background.slice(0, 3) : null;
      surface = !fixed && look.turned && background[3] > 0.5 && !!solid && neutral(background) && opposes(solid, look.dark);
      backdrop = surface ? { color: look.surface, themed: true } : { color: solid, themed: under.themed && background[3] < 0.3 };
    }
    const repainted = near(color, look.ink) || near(color, look.accent);
    let ink = null;
    if (!backdrop.color) ink = repainted ? "own" : null;
    else if ((repainted || (look.turned && backdrop.themed)) && contrast(over(color, backdrop.color), backdrop.color) < ENOUGH) {
      if (backdrop.themed) ink = "theme";
      else ink = contrast(LIGHT_INK, backdrop.color) > contrast(DARK_INK, backdrop.color) ? "light" : "dark";
    }
    return { surface, ink, backdrop };
  };

  let look = null;
  let scale = 1;
  let font = null;
  let run = 0;
  let timer = 0;
  let observer = null;
  let owns = () => true;
  let backdrops = new WeakMap();
  let natural = new WeakMap();
  let fixed = new WeakSet();
  let seen = new WeakMap();
  const lit = new Set();
  let sizes = new Set();
  let shadows = new Set();
  const waiting = new Set();

  const above = (el) => el.assignedSlot || el.parentElement || el.getRootNode().host || null;
  const reads = (el) => FIELDS.has(el.tagName) || [...el.childNodes].some((node) => node.nodeType === 3 && /\S/.test(node.data));
  const ignored = (el) => SKIPPED.has(el.tagName) || el.localName.startsWith("ardia-boost") || el.namespaceURI === "http://www.w3.org/2000/svg";
  function* walk(root) {
    const stack = [root];
    while (stack.length) {
      const el = stack.pop();
      if (ignored(el)) continue;
      yield el;
      for (let child = el.lastElementChild; child; child = child.previousElementSibling) stack.push(child);
      if (el.shadowRoot) {
        adopt(el.shadowRoot);
        for (let child = el.shadowRoot.lastElementChild; child; child = child.previousElementSibling) stack.push(child);
      }
    }
  }
  const adopt = (root) => {
    if (!shadows.has(root)) observer?.observe(root, WATCHED);
    shadows.add(root);
    sheets.share(root);
  };
  const WATCHED = { subtree: true, childList: true, attributes: true, attributeFilter: ["class", "style", "open", "hidden", "bgcolor"] };

  const sizeOf = (el) => parseFloat(getComputedStyle(el).fontSize) || 16;
  const writeSizes = () => sheets.set("sizes", [...sizes].map((size) => `[${SIZE}="${size}"]${FIRST}{font-size:${((size / 100) * scale).toFixed(2)}px!important}`).join("\n"));
  const measure = (elements) => {
    const fresh = elements.filter((el) => !natural.has(el));
    if (fresh.length) {
      sheets.pause(["root", "sizes"], true);
      for (const el of fresh) natural.set(el, sizeOf(el));
      sheets.pause(["root", "sizes"], false);
    }
    const wrong = elements.filter((el) => el !== document.documentElement && Math.abs(sizeOf(el) - natural.get(el) * scale) > 0.3);
    const before = sizes.size;
    for (const el of wrong) {
      const size = Math.round(natural.get(el) * 100);
      sizes.add(size);
      el.setAttribute(SIZE, size);
    }
    if (sizes.size !== before) writeSizes();
  };
  const dress = (elements) => {
    const own = elements.filter((el) => {
      const family = getComputedStyle(el).fontFamily;
      return family !== font.computed && !KEPT_FONTS.test(family) && !PICTURES.test(el.textContent || "-");
    });
    for (const el of own) el.setAttribute(FONT, "1");
  };
  const paint = (elements) => {
    const marks = [];
    for (const el of elements) {
      const style = getComputedStyle(el);
      if (el === document.documentElement || el === document.body) {
        backdrops.set(el, { color: look.background, themed: true });
        if (reads(el) && contrast(parse(style.color), look.background) < ENOUGH) marks.push([el, false, "theme"]);
        continue;
      }
      const parent = above(el);
      seen.set(el, style.backgroundColor);
      const verdict = judge({
        background: parse(style.backgroundColor),
        image: style.backgroundImage !== "none",
        color: parse(style.color),
        fixed: fixed.has(el),
        under: (parent && backdrops.get(parent)) || { color: look.background, themed: true },
      }, look);
      backdrops.set(el, verdict.backdrop);
      if (verdict.surface || (verdict.ink && reads(el))) marks.push([el, verdict.surface, reads(el) ? verdict.ink : null]);
    }
    for (const [el, surface, ink] of marks) {
      if (surface) el.setAttribute(SURFACE, "1");
      if (ink) el.setAttribute(INK, ink);
    }
    const lost = marks.filter(([el, surface]) => {
      if (!surface) return false;
      const style = getComputedStyle(el);
      return !near(parse(style.backgroundColor), look.surface) || (reads(el) && contrast(parse(style.color), look.surface) < ENOUGH);
    });
    for (const [el] of lost) fixed.add(el);
    return lost.length > 0;
  };
  const treat = (elements) => {
    const bare = (marks) => {
      for (const el of elements) for (const mark of marks) if (el.hasAttribute(mark)) el.removeAttribute(mark);
    };
    bare(MARKS);
    const texts = scale !== 1 || font ? elements.filter(reads) : [];
    if (scale !== 1) measure(texts);
    if (font) dress(texts);
    while (look && paint(elements)) bare([SURFACE, INK]);
  };
  const go = (roots, mine, still) => {
    const queue = roots.map(walk);
    const step = () => {
      if (mine !== run || !owns()) return;
      const until = performance.now() + SLICE_MS;
      while (queue.length && performance.now() < until) {
        const batch = [];
        while (batch.length < SLICE && queue.length) {
          const next = queue[0].next();
          if (next.done) queue.shift();
          else batch.push(next.value);
        }
        treat(batch);
      }
      if (queue.length) setTimeout(step, 0);
      else if (still) sheets.set("still", "");
    };
    step();
  };
  const flush = () => {
    timer = 0;
    if (!owns()) return stop();
    sheets.keep();
    const changed = [...waiting].filter((el) => el.isConnected);
    waiting.clear();
    if (changed.some((el) => el === document.documentElement || el === document.body)) return restart();
    for (const root of shadows) if (!root.host.isConnected) shadows.delete(root);
    const all = new Set(changed);
    const inside = (el) => {
      for (let up = above(el); up; up = above(up)) if (all.has(up)) return true;
      return false;
    };
    const tops = changed.filter((el) => !inside(el));
    for (const top of tops) {
      for (const el of walk(top)) {
        natural.delete(el);
        fixed.delete(el);
      }
    }
    if (tops.length) go(tops, run, false);
  };
  const styles = (node) => node.nodeName === "STYLE" || node.nodeName === "LINK" || (node.nodeType === 1 && !!node.querySelector("style, link"));
  const restyled = () => {
    clearTimeout(restyled.timer);
    restyled.timer = setTimeout(restart, 60);
  };
  const loaded = (event) => event.target.nodeName === "LINK" && restyled();
  const noticed = (records) => {
    for (const record of records) {
      if (record.type === "childList" && (record.target.nodeName === "STYLE" || [...record.addedNodes, ...record.removedNodes].some(styles))) restyled();
      if (record.type === "attributes") waiting.add(record.target);
      else {
        for (const node of record.addedNodes) {
          if (node.nodeType === 1) waiting.add(node);
          else if (node.nodeType === 3 && record.target.nodeType === 1) waiting.add(record.target);
        }
      }
    }
    if ((waiting.size || (shadows.size && records.some((record) => record.removedNodes.length))) && !timer) timer = setTimeout(flush, 30);
  };
  const clear = () => {
    for (const root of [document, ...shadows]) {
      for (const el of root.querySelectorAll(MARKS.map((mark) => `[${mark}]`).join(","))) for (const mark of MARKS) el.removeAttribute(mark);
    }
  };
  const settled = (event) => {
    if (!/color$/.test(event.propertyName) || event.target.nodeType !== 1) return;
    waiting.add(event.target);
    timer ||= setTimeout(flush, 30);
  };
  const pointed = (event) => {
    if (!look) return;
    for (let el = event.target, steps = 0; el?.nodeType === 1 && steps < 6; el = above(el), steps++) {
      const before = seen.get(el);
      if (before === undefined) continue;
      if (event.type === "pointerout" ? lit.delete(el) : !el.hasAttribute(SURFACE) && getComputedStyle(el).backgroundColor !== before) {
        if (event.type === "pointerover") lit.add(el);
        waiting.add(el);
      }
    }
    if (waiting.size) timer ||= setTimeout(flush, 0);
  };
  let wanted = null;
  const restart = () => wanted && start(wanted);
  const resized = () => {
    clearTimeout(resized.timer);
    resized.timer = setTimeout(restart, 150);
  };
  const start = (config) => {
    wanted = config;
    run += 1;
    owns = config.owns;
    sheets.set("still", "*,*::before,*::after{transition:none!important}");
    natural = new WeakMap();
    backdrops = new WeakMap();
    fixed = new WeakSet();
    seen = new WeakMap();
    lit.clear();
    sheets.pause(["theme", "root", "sizes"], true);
    const html = getComputedStyle(document.documentElement);
    const body = document.body && getComputedStyle(document.body);
    const canvas = [body, html].map((style) => style && parse(style.backgroundColor)).find((color) => color && color[3] > 0.5) ?? [1, 1, 1, 1];
    const own = (body ?? html).color;
    const root = sizeOf(document.documentElement);
    sheets.pause(["theme", "root", "sizes"], false);
    scale = config.sizePct / 100;
    look = config.theme && { ...config.theme, turned: opposes(canvas, config.theme.dark) };
    font = config.font && { computed: getComputedStyle(document.body ?? document.documentElement).fontFamily };
    sheets.set("root", scale === 1 ? "" : `html[data-ardia-boost="1"]{font-size:${(root * scale).toFixed(2)}px!important}`);
    writeSizes();
    const rule = (mark, css) => `html[data-ardia-boost="1"] [${mark}]${FIRST}{${css}}:host [${mark}]${FIRST}{${css}}`;
    const rgb = (c) => `rgb(${c.slice(0, 3).map((v) => Math.round(v * 255)).join(",")})`;
    sheets.set("marks", [
      ...(font ? [rule(FONT, `font-family:${config.font}!important`)] : []),
      ...(!look ? [] : [
      rule(SURFACE, `background-color:${rgb(look.surface)}!important`),
      rule(`${INK}="theme"`, `color:${rgb(look.ink)}!important`),
      rule(`${INK}="light"`, `color:${rgb(LIGHT_INK)}!important`),
      rule(`${INK}="dark"`, `color:${rgb(DARK_INK)}!important`),
      rule(`${INK}="own"`, `color:${own}!important`),
      `html[data-ardia-boost="1"][${INK}]{color:${rgb(look.ink)}!important}`,
      ]),
    ].join("\n"));
    if (!observer) {
      observer = new MutationObserver(noticed);
      observer.observe(document, WATCHED);
      window.addEventListener("resize", resized);
      window.addEventListener("transitionend", settled, true);
      for (const moved of ["pointerover", "pointerout"]) window.addEventListener(moved, pointed, { capture: true, passive: true });
      document.addEventListener("load", loaded, true);
      for (const ready of ["DOMContentLoaded", "load"]) window.addEventListener(ready, restart);
    }
    go([document.documentElement], run, true);
  };
  const stop = () => {
    wanted = null;
    run += 1;
    clearTimeout(timer);
    clearTimeout(resized.timer);
    clearTimeout(restyled.timer);
    timer = 0;
    waiting.clear();
    observer?.disconnect();
    observer = null;
    window.removeEventListener("resize", resized);
    window.removeEventListener("transitionend", settled, true);
    for (const moved of ["pointerover", "pointerout"]) window.removeEventListener(moved, pointed, { capture: true });
    document.removeEventListener("load", loaded, true);
    for (const ready of ["DOMContentLoaded", "load"]) window.removeEventListener(ready, restart);
    if (owns()) clear();
    for (const root of shadows) sheets.unshare(root);
    shadows = new Set();
    look = null;
    scale = 1;
    font = null;
    sizes = new Set();
    for (const name of ["still", "root", "sizes", "marks"]) sheets.set(name, "");
  };
  return { start, stop, running: () => observer !== null, watched: () => shadows.size };
};
