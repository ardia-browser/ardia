export const MAX_HIDING_FILTER = 1024;
export const PICKER_SECTION_START = "! Ardia Hidden Items";
export const PICKER_SECTION_END = "! End Ardia Hidden Items";
export const HIDE_ITEMS_SINGLE_ROW_MIN_WIDTH = 360;
export const MATERIAL_HIDE_ITEMS_SINGLE_ROW_MIN_WIDTH = 380;
export const HIDE_ITEMS_STACK_FONT_SCALE = 1.2;

export function hideItemsBarStacked(width: number, fontScale: number, material: boolean): boolean {
  const minWidth = material ? MATERIAL_HIDE_ITEMS_SINGLE_ROW_MIN_WIDTH : HIDE_ITEMS_SINGLE_ROW_MIN_WIDTH;
  return width < minWidth || fontScale >= HIDE_ITEMS_STACK_FONT_SCALE;
}

const HOST_LABEL = /^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$/;

export const UNSUPPORTED_COSMETIC_MARKERS = [
  "#?#",
  "#$#",
  "#%#",
  "#@?#",
  "#@$#",
  "#@%#",
  "##+js(",
  "#@#+js(",
  "##^",
  "#@#^",
  "#$?#",
  "#@$?#",
] as const;

export function stripFragment(url: string | null | undefined): string {
  if (!url) return "";
  const hash = url.indexOf("#");
  return hash >= 0 ? url.slice(0, hash) : url;
}

export function normalizeHidingHost(host: string | null | undefined): string | null {
  if (!host) return null;
  const trimmed = host.trim().toLowerCase().replace(/\.$/, "");
  if (!trimmed || trimmed.length > 253 || !trimmed.includes(".") || trimmed.startsWith(".") || trimmed.includes("..")) return null;
  const labels = trimmed.split(".");
  if (labels.some((label) => !HOST_LABEL.test(label))) return null;
  return trimmed;
}

export function urlHostname(url: string | null | undefined): string | null {
  if (!url) return null;
  try {
    const parsed = new URL(url);
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return null;
    return normalizeHidingHost(parsed.hostname);
  } catch {
    return null;
  }
}

export function hasUnsupportedCosmeticSyntax(value: string): boolean {
  return value.includes("#@#") || UNSUPPORTED_COSMETIC_MARKERS.some((marker) => value.includes(marker));
}

export function inPickerGrammar(selector: string): boolean {
  if (!selector || selector.length > MAX_HIDING_FILTER) return false;
  if (/[\x00-\x1f\x7f\\{}]/.test(selector) || selector.startsWith(",") || selector.endsWith(",")) return false;
  if (hasUnsupportedCosmeticSyntax(selector)) return false;
  let rest = selector;
  while (rest.length > 0) {
    if (rest.startsWith("[")) {
      const end = rest.indexOf("]");
      if (end < 0) return false;
      const inside = rest.slice(1, end);
      const eq = inside.indexOf('="');
      if (eq <= 0 || !inside.endsWith('"')) return false;
      const name = inside.slice(0, eq);
      const value = inside.slice(eq + 2, -1);
      if (!/^[A-Za-z0-9_-]+$/.test(name) || /["'\\{}[\]]/.test(value) || hasUnsupportedCosmeticSyntax(value)) return false;
      rest = rest.slice(end + 1);
    } else if (rest.startsWith(":nth-of-type(")) {
      const end = rest.indexOf(")");
      if (end <= 13) return false;
      const digits = rest.slice(13, end);
      if (!/^[0-9]+$/.test(digits)) return false;
      rest = rest.slice(end + 1);
    } else {
      const code = rest.codePointAt(0)!;
      const ch = String.fromCodePoint(code);
      if (!(/^[A-Za-z0-9_.#> -]$/.test(ch) || code >= 0x80)) return false;
      rest = rest.slice(ch.length);
    }
  }
  return true;
}

export function maxSelectorLengthForHost(host: string | null | undefined): number {
  const cleanHost = normalizeHidingHost(host);
  return cleanHost ? Math.max(0, MAX_HIDING_FILTER - cleanHost.length - 2) : MAX_HIDING_FILTER;
}

export function hidingFilter(host: string | null | undefined, selector: string): string | null {
  const cleanHost = normalizeHidingHost(host);
  const cleanSelector = selector.trim();
  if (!cleanHost || !cleanSelector || !inPickerGrammar(cleanSelector)) return null;
  const filter = `${cleanHost}##${cleanSelector}`;
  return filter.length <= MAX_HIDING_FILTER ? filter : null;
}

function parseCosmeticLine(line: string): { host: string; selector: string } | null {
  const trimmed = line.trim();
  if (!trimmed || trimmed.startsWith("!") || trimmed.startsWith("#")) return null;
  if (hasUnsupportedCosmeticSyntax(trimmed)) return null;
  const at = trimmed.indexOf("##");
  if (at <= 0) return null;
  const rawHost = trimmed.slice(0, at);
  if (rawHost.includes(",") || rawHost.includes("~")) return null;
  const host = normalizeHidingHost(rawHost);
  const selector = trimmed.slice(at + 2).trim();
  if (!host || !selector) return null;
  return { host, selector };
}

function findPickerSection(lines: readonly string[]): { start: number; end: number } | null {
  const start = lines.findIndex((line) => line.trim() === PICKER_SECTION_START);
  if (start < 0) return null;
  for (let i = start + 1; i < lines.length; i++) {
    if (lines[i]!.trim() === PICKER_SECTION_END) return { start, end: i };
  }
  return { start, end: lines.length };
}

export function hiddenSelectorsForHost(myFilters: string, host: string | null | undefined): string[] {
  const target = normalizeHidingHost(host);
  if (!target || !myFilters) return [];
  const lines = myFilters.split(/\r?\n/);
  const section = findPickerSection(lines);
  if (!section) return [];
  const found: string[] = [];
  for (let i = section.start + 1; i < section.end; i++) {
    const parsed = parseCosmeticLine(lines[i]!);
    if (parsed && parsed.host === target) found.push(parsed.selector);
  }
  return found;
}

export type AddHiddenFiltersResult = {
  text: string;
  added: number;
  existing: number;
  rejected: string[];
};

export function addHiddenFilters(myFilters: string, host: string | null | undefined, selectors: readonly string[]): AddHiddenFiltersResult {
  const existingLines = myFilters ? myFilters.split(/\r?\n/) : [];
  const before = new Set(existingLines.map((line) => line.trim()).filter(Boolean));
  const seen = new Set(before);
  const additions: string[] = [];
  const rejected: string[] = [];
  const matchedExisting = new Set<string>();
  for (const selector of selectors) {
    const rule = hidingFilter(host, selector);
    if (!rule) {
      rejected.push(selector);
      continue;
    }
    if (seen.has(rule)) {
      if (before.has(rule)) matchedExisting.add(rule);
      continue;
    }
    seen.add(rule);
    additions.push(rule);
  }
  const existing = matchedExisting.size;
  if (!additions.length) return { text: myFilters, added: 0, existing, rejected };
  const section = findPickerSection(existingLines);
  if (section) {
    const next = [...existingLines];
    if (section.end < next.length) {
      next.splice(section.end, 0, ...additions);
    } else {
      while (next.length > section.start + 1 && next[next.length - 1] === "") next.pop();
      next.push(...additions, PICKER_SECTION_END);
    }
    return { text: next.join("\n"), added: additions.length, existing, rejected };
  }
  const block = [PICKER_SECTION_START, ...additions, PICKER_SECTION_END].join("\n");
  const base = myFilters.replace(/(?:\r?\n)+$/, "");
  const text = base ? `${base}\n${block}` : block;
  return { text, added: additions.length, existing, rejected };
}

export function removeHiddenFiltersForHost(myFilters: string, host: string | null | undefined): { text: string; removedSelectors: string[] } {
  const target = normalizeHidingHost(host);
  if (!target || !myFilters) return { text: myFilters, removedSelectors: [] };
  const lines = myFilters.split(/\r?\n/);
  const section = findPickerSection(lines);
  if (!section) return { text: myFilters, removedSelectors: [] };
  const removedSelectors: string[] = [];
  const keptSection: string[] = [];
  for (let i = section.start + 1; i < section.end; i++) {
    const line = lines[i]!;
    const parsed = parseCosmeticLine(line);
    if (parsed && parsed.host === target) removedSelectors.push(parsed.selector);
    else keptSection.push(line);
  }
  if (!removedSelectors.length) return { text: myFilters, removedSelectors: [] };
  const before = lines.slice(0, section.start);
  const after = section.end < lines.length ? lines.slice(section.end + 1) : [];
  const hasRemaining = keptSection.some((line) => line.trim().length > 0);
  const combined = hasRemaining ? [...before, PICKER_SECTION_START, ...keptSection, PICKER_SECTION_END, ...after] : [...before, ...after];
  return { text: combined.join("\n").replace(/(?:\r?\n)+$/, ""), removedSelectors };
}

export type PickerSelectionResult = { selected: boolean; tag: string | null };
export type PickerHideResult = { selector: string | null; count: number; failed?: boolean };
export type PickerDoneResult = { hidden: string[] };
export type PickerCancelResult = { cancelled: boolean };

const PICKER_BOOTSTRAP = `(() => {
  const KEY = Symbol.for("ardia.mobileElementPicker");
  if (window[KEY]) return window[KEY];
  const LOOK = {
    outline: "rgb(52, 120, 246)",
    fill: "rgba(52, 120, 246, 0.16)",
    pill: "rgb(52, 120, 246)",
    pillText: "#FFFFFF",
    shadow: "0 4px 16px rgba(0, 0, 0, 0.28)"
  };
  const MAX_DEPTH = 32;
  const ATTRIBUTES = ["data-testid", "data-test-id", "data-test", "data-qa", "data-component", "data-module"];
  const UNSUPPORTED = ["#?#", "#$#", "#%#", "#@?#", "#@$#", "#@%#", "##+js(", "#@#+js(", "##^", "#@#^", "#$?#", "#@$?#", "#@#"];
  const STATE_CLASS = /^(?:is-|has-)?(?:active|hover|hovered|focus|focused|open|opened|selected|visible|show|shown|hidden|current|loaded|loading)$/i;
  const GENERATED = /^(?:css|sc|jsx|emotion|styled|svelte|tw|ember|ng-tns|_)[-_]?[a-z0-9]*\\d/i;
  const SAFE_IDENT = /^[A-Za-z_][A-Za-z0-9_-]*$/;
  const generated = (token) => !token || token.length > 40 || !SAFE_IDENT.test(token) || /\\d{3,}/.test(token) || GENERATED.test(token) || (/\\d/.test(token) && /[a-z]/i.test(token) && token.length >= 6 && !/[-_]/.test(token));
  const safeTag = (el) => SAFE_IDENT.test(el.localName) ? el.localName : null;
  const stableId = (el) => !!el.id && !generated(el.id) && /^[A-Za-z]/.test(el.id);
  const hasUnsupported = (s) => UNSUPPORTED.some((m) => s.includes(m));
  const matchesOnly = (selector, el) => {
    try {
      const found = document.querySelectorAll(selector);
      return found.length === 1 && found[0] === el;
    } catch (e) {
      return false;
    }
  };
  const classesOf = (el) =>
    [...el.classList]
      .filter((c) => !generated(c) && !STATE_CLASS.test(c))
      .map((c) => [c, document.getElementsByClassName(c).length])
      .sort((a, b) => a[1] - b[1])
      .map(([c]) => c);
  const segmentOf = (el, classes) => {
    const tag = safeTag(el);
    if (!tag) return null;
    let segment = tag + classes.map((c) => "." + c).join("");
    const parent = el.parentElement;
    if (!parent) return segment;
    const sameTag = [...parent.children].filter((c) => c.localName === el.localName);
    const alike = sameTag.filter((c) => c.matches(segment));
    if (alike.length > 1) segment += ":nth-of-type(" + (sameTag.indexOf(el) + 1) + ")";
    return segment;
  };
  const attributeOf = (el) => {
    for (const name of ATTRIBUTES) {
      const value = el.getAttribute(name);
      if (value && value.length <= 60 && !/[\\x00-\\x1f\\x7f{}\\[\\]\\n\\r"'\\\\]/.test(value) && !hasUnsupported(value)) {
        return "[" + name + '="' + value + '"]';
      }
    }
    return null;
  };
  const anchored = (parts) => parts.length > 1 || /[.#[]/.test(parts[0]);
  const selectorFor = (el, maxLength) => {
    const fits = (candidate) => !!candidate && candidate.length <= maxLength && !hasUnsupported(candidate) && matchesOnly(candidate, el);
    if (stableId(el) && fits("#" + el.id)) return "#" + el.id;
    const tag = safeTag(el);
    if (!tag) return null;
    const attribute = attributeOf(el);
    if (attribute && fits(tag + attribute)) return tag + attribute;
    const classes = classesOf(el);
    for (let n = 1; n <= Math.min(3, classes.length); n++) {
      const candidate = tag + classes.slice(0, n).map((c) => "." + c).join("");
      if (fits(candidate)) return candidate;
    }
    const parts = [];
    let node = el;
    for (let depth = 0; node && node !== document.documentElement && depth < MAX_DEPTH; depth++) {
      if (node !== el && stableId(node) && document.querySelectorAll("#" + node.id).length === 1) {
        parts.unshift("#" + node.id);
        if (matchesOnly(parts.join(" > "), el)) break;
        parts.shift();
      }
      const own = node === el && attribute ? tag + attribute : null;
      const seg = own || segmentOf(node, classesOf(node).slice(0, 2));
      if (!seg) return null;
      parts.unshift(seg);
      if (anchored(parts) && matchesOnly(parts.join(" > "), el)) break;
      node = node.parentElement;
    }
    let best = parts.join(" > ");
    for (let i = 1; i < parts.length; i++) {
      const shorter = parts.slice(i).join(" > ");
      if (anchored(parts.slice(i)) && matchesOnly(shorter, el)) best = shorter;
      else break;
    }
    if (fits(best)) return best;
    const compactParts = [];
    node = el;
    for (let depth = 0; node && node !== document.documentElement && depth < MAX_DEPTH; depth++) {
      if (node !== el && stableId(node) && document.querySelectorAll("#" + node.id).length === 1) {
        compactParts.unshift("#" + node.id);
        if (matchesOnly(compactParts.join(" > "), el)) break;
        compactParts.shift();
      }
      const seg = segmentOf(node, []);
      if (!seg) return null;
      compactParts.unshift(seg);
      if (anchored(compactParts) && matchesOnly(compactParts.join(" > "), el)) break;
      node = node.parentElement;
    }
    let compact = compactParts.join(" > ");
    for (let i = 1; i < compactParts.length; i++) {
      const shorter = compactParts.slice(i).join(" > ");
      if (anchored(compactParts.slice(i)) && matchesOnly(shorter, el)) compact = shorter;
      else break;
    }
    return fits(compact) ? compact : null;
  };
  const supportsAdopted =
    typeof CSSStyleSheet === "function" &&
    typeof CSSStyleSheet.prototype.replaceSync === "function" &&
    "adoptedStyleSheets" in document &&
    Array.isArray(document.adoptedStyleSheets);
  let pickerSheet = null;
  let bottomClearance = 112;
  let maxSelectorLength = ${MAX_HIDING_FILTER};
  const committedRecords = new Map();
  const restoreRecord = (rec) => {
    if (!rec || !rec.el || !rec.el.style) return;
    if (rec.prevDisplay) rec.el.style.setProperty("display", rec.prevDisplay, rec.prevPriority || "");
    else rec.el.style.removeProperty("display");
  };
  const clearInline = (selector) => {
    const saved = committedRecords.get(selector);
    if (saved) {
      committedRecords.delete(selector);
      for (let i = saved.length - 1; i >= 0; i--) restoreRecord(saved[i]);
    }
    for (let i = sessionHidden.length - 1; i >= 0; i--) {
      if (sessionHidden[i].selector === selector) {
        restoreRecord(sessionHidden[i]);
        sessionHidden.splice(i, 1);
      }
    }
  };
  const pickable = (el) => !!el && el.nodeType === 1 && el !== document.documentElement && el !== document.body && el.localName !== "ardia-element-picker";
  const describe = (el) => {
    if (!el) return null;
    const cls = classesOf(el).slice(0, 2).map((c) => "." + c).join("");
    return el.localName + cls;
  };

  let active = false;
  let host = null;
  let box = null;
  let hideBtn = null;
  let current = null;
  let narrower = [];
  let sessionHidden = [];
  let touchStart = null;
  let suppressClickUntil = 0;

  const isOverlayEvent = (e) => {
    if (!host) return false;
    if (e.target === host) return true;
    if (typeof e.composedPath === "function" && e.composedPath().includes(host)) return true;
    return false;
  };

  const renderOverlay = () => {
    if (!box || !hideBtn) return;
    if (!current || !current.isConnected) {
      box.style.display = "none";
      hideBtn.style.display = "none";
      return;
    }
    const r = current.getBoundingClientRect();
    box.style.display = "block";
    box.style.left = r.left + "px";
    box.style.top = r.top + "px";
    box.style.width = r.width + "px";
    box.style.height = r.height + "px";
    hideBtn.style.display = "block";
    const vw = window.innerWidth || 390;
    const vh = window.innerHeight || 844;
    const btnWidth = 76;
    const btnHeight = 34;
    const left = Math.max(8, Math.min(r.left + r.width / 2 - btnWidth / 2, vw - btnWidth - 8));
    const top = r.top >= btnHeight + 12 ? r.top - btnHeight - 8 : Math.max(12, Math.min(vh - btnHeight - bottomClearance, Math.max(12, r.top + 8)));
    hideBtn.style.left = left + "px";
    hideBtn.style.top = top + "px";
  };

  const selectAt = (x, y) => {
    const el = typeof document.elementFromPoint === "function" ? document.elementFromPoint(x, y) : null;
    if (!pickable(el)) return;
    current = el;
    narrower = [];
    renderOverlay();
  };

  const hideCurrent = () => {
    if (!current || !current.isConnected) return { selector: null, count: sessionHidden.length, failed: false };
    const el = current;
    const selector = selectorFor(el, maxSelectorLength);
    if (!selector) {
      current = null;
      narrower = [];
      renderOverlay();
      return { selector: null, count: sessionHidden.length, failed: true };
    }
    const prevDisplay = el.style.getPropertyValue("display");
    const prevPriority = el.style.getPropertyPriority("display");
    el.style.setProperty("display", "none", "important");
    sessionHidden.push({ selector, el, prevDisplay, prevPriority });
    current = null;
    narrower = [];
    renderOverlay();
    return { selector, count: sessionHidden.length, failed: false };
  };

  const onTouchStart = (e) => {
    if (isOverlayEvent(e)) return;
    const t = e.touches && e.touches[0];
    if (!t) return;
    touchStart = { x: t.clientX, y: t.clientY, moved: false };
  };

  const onTouchMove = (e) => {
    if (!touchStart || !e.touches || !e.touches[0]) return;
    const t = e.touches[0];
    if (Math.hypot(t.clientX - touchStart.x, t.clientY - touchStart.y) > 10) touchStart.moved = true;
  };

  const onTouchEnd = (e) => {
    if (isOverlayEvent(e)) {
      touchStart = null;
      return;
    }
    const start = touchStart;
    touchStart = null;
    if (!start || start.moved) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    suppressClickUntil = Date.now() + 450;
    const t = (e.changedTouches && e.changedTouches[0]) || start;
    selectAt(t.clientX, t.clientY);
  };

  const onClick = (e) => {
    if (isOverlayEvent(e)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if (Date.now() < suppressClickUntil) return;
    selectAt(e.clientX, e.clientY);
  };

  const onScroll = () => renderOverlay();

  const listen = (on) => {
    const method = on ? "addEventListener" : "removeEventListener";
    window[method]("touchstart", onTouchStart, { capture: true, passive: true });
    window[method]("touchmove", onTouchMove, { capture: true, passive: true });
    window[method]("touchend", onTouchEnd, { capture: true, passive: false });
    window[method]("click", onClick, true);
    window[method]("scroll", onScroll, { capture: true, passive: true });
    window[method]("resize", onScroll);
  };

  const teardown = () => {
    active = false;
    listen(false);
    if (host) {
      host.remove();
      host = null;
    }
    box = null;
    hideBtn = null;
    current = null;
    narrower = [];
    touchStart = null;
  };

  const rollbackRecord = (rec) => {
    restoreRecord(rec);
  };

  const api = {
    start(clearance, maxLen) {
      if (active) teardown();
      if (typeof clearance === "number" && Number.isFinite(clearance)) bottomClearance = Math.max(80, clearance);
      if (typeof maxLen === "number" && Number.isFinite(maxLen) && maxLen > 0) maxSelectorLength = Math.min(${MAX_HIDING_FILTER}, Math.floor(maxLen));
      else maxSelectorLength = ${MAX_HIDING_FILTER};
      sessionHidden = [];
      host = document.createElement("ardia-element-picker");
      host.style.cssText = "all: initial !important; display: block !important; position: fixed !important; inset: 0 !important; pointer-events: none !important; z-index: 2147483647 !important;";
      const root = host.attachShadow({ mode: "closed" });
      const pickerCss =
        "ardia-box{position:fixed;box-sizing:border-box;border:2px solid " + LOOK.outline + ";background:" + LOOK.fill + ";border-radius:6px;display:none;pointer-events:none;transition:left 60ms ease-out,top 60ms ease-out,width 60ms ease-out,height 60ms ease-out}" +
        "button{position:fixed;display:none;pointer-events:auto;border:0;border-radius:999px;padding:8px 18px;background:" + LOOK.pill + ";color:" + LOOK.pillText + ";font:600 14px/18px -apple-system,system-ui,sans-serif;box-shadow:" + LOOK.shadow + ";cursor:pointer}";
      if (supportsAdopted && "adoptedStyleSheets" in root) {
        if (!pickerSheet) {
          pickerSheet = new CSSStyleSheet();
          pickerSheet.replaceSync(pickerCss);
        }
        root.adoptedStyleSheets = [pickerSheet];
      } else {
        const style = document.createElement("style");
        style.textContent = pickerCss;
        root.appendChild(style);
      }
      box = document.createElement("ardia-box");
      hideBtn = document.createElement("button");
      hideBtn.type = "button";
      hideBtn.textContent = "Hide";
      hideBtn.addEventListener("click", (e) => {
        e.preventDefault();
        e.stopPropagation();
        hideCurrent();
      });
      root.appendChild(box);
      root.appendChild(hideBtn);
      document.documentElement.appendChild(host);
      active = true;
      listen(true);
      return true;
    },
    hideSelected() {
      return hideCurrent();
    },
    wider() {
      if (!current || !current.isConnected) return { selected: false, tag: null };
      const parent = current.parentElement;
      if (pickable(parent)) {
        narrower.push(current);
        current = parent;
        renderOverlay();
      }
      return { selected: !!current, tag: describe(current) };
    },
    narrower() {
      if (!current || !current.isConnected) return { selected: false, tag: null };
      let child = null;
      while (narrower.length > 0) {
        const candidate = narrower.pop();
        if (candidate && candidate.isConnected && current.contains(candidate) && pickable(candidate)) {
          child = candidate;
          break;
        }
      }
      if (!child) child = [...current.children].find((c) => pickable(c) && c.getBoundingClientRect().width > 0) || null;
      if (child && pickable(child)) {
        current = child;
        renderOverlay();
      }
      return { selected: !!current, tag: describe(current) };
    },
    undo() {
      const rec = sessionHidden.pop() || null;
      if (rec) rollbackRecord(rec);
      return { selector: rec ? rec.selector : null, count: sessionHidden.length };
    },
    done() {
      const hidden = [];
      for (const rec of sessionHidden) {
        hidden.push(rec.selector);
        const list = committedRecords.get(rec.selector) || [];
        list.push(rec);
        committedRecords.set(rec.selector, list);
      }
      sessionHidden = [];
      teardown();
      return { hidden };
    },
    cancel() {
      while (sessionHidden.length > 0) {
        const rec = sessionHidden.pop();
        if (rec) rollbackRecord(rec);
      }
      teardown();
      return { cancelled: true };
    },
    unhide(selectors) {
      for (const selector of selectors) clearInline(selector);
      return true;
    }
  };
  window[KEY] = api;
  return api;
})()`;

export const pickerStartScript = (bottomClearance = 112, maxSelectorLength = MAX_HIDING_FILTER) =>
  `${PICKER_BOOTSTRAP}.start(${Math.max(80, Math.round(bottomClearance))}, ${Math.max(1, Math.min(MAX_HIDING_FILTER, Math.floor(maxSelectorLength)))})`;
export const pickerHideSelectedScript = () => `${PICKER_BOOTSTRAP}.hideSelected()`;
export const pickerWiderScript = () => `${PICKER_BOOTSTRAP}.wider()`;
export const pickerNarrowerScript = () => `${PICKER_BOOTSTRAP}.narrower()`;
export const pickerUndoScript = () => `${PICKER_BOOTSTRAP}.undo()`;
export const pickerDoneScript = () => `${PICKER_BOOTSTRAP}.done()`;
export const pickerCancelScript = () => `${PICKER_BOOTSTRAP}.cancel()`;
export const pickerUnhideScript = (selectors: readonly string[]) => `${PICKER_BOOTSTRAP}.unhide(${JSON.stringify(selectors)})`;
