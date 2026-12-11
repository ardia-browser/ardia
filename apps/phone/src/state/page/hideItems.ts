export const MAX_HIDING_FILTER = 1024;

const HOST_PATTERN = /^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)*$/;

export function normalizeHidingHost(host: string | null | undefined): string | null {
  if (!host) return null;
  const normalized = host.trim().toLowerCase().replace(/\.$/, "");
  if (!normalized || normalized.length > 253 || !HOST_PATTERN.test(normalized)) return null;
  return normalized;
}

export function inPickerGrammar(selector: string): boolean {
  if (!selector || /[\r\n\f]/.test(selector)) return false;
  let plain = "";
  for (let i = 0; i < selector.length; i++) {
    const ch = selector[i]!;
    if (ch === "\\") {
      let hex = 0;
      while (hex < 6 && i + 1 < selector.length && /^[0-9a-fA-F]$/.test(selector[i + 1]!)) {
        i += 1;
        hex += 1;
      }
      if (hex > 0) {
        if (selector[i + 1] === " ") i += 1;
      } else {
        i += 1;
        if (i >= selector.length || /[\r\n\f]/.test(selector[i]!)) return false;
      }
      plain += "a";
    } else {
      plain += ch;
    }
  }
  let rest = plain;
  while (rest.length > 0) {
    if (rest.startsWith("[")) {
      const end = rest.indexOf("]");
      if (end < 0) return false;
      const inside = rest.slice(1, end);
      const eq = inside.indexOf('="');
      if (eq <= 0 || !inside.endsWith('"')) return false;
      const name = inside.slice(0, eq);
      const value = inside.slice(eq + 2, -1);
      if (!/^[A-Za-z0-9_-]+$/.test(name) || /["\\]/.test(value)) return false;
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

export function hidingFilter(host: string | null | undefined, selector: string): string | null {
  const cleanHost = normalizeHidingHost(host);
  const cleanSelector = selector.trim();
  if (!cleanHost || !cleanSelector || !inPickerGrammar(cleanSelector)) return null;
  const filter = `${cleanHost}##${cleanSelector}`;
  return filter.length <= MAX_HIDING_FILTER ? filter : null;
}

const UNSUPPORTED_MARKERS = ["#?#", "#$#", "#%#", "#@?#", "#@$#", "#@%#", "##+js(", "#@#+js(", "##^", "#@#^", "#$?#", "#@$?#"];

function parseCosmeticLine(line: string): { host: string; selector: string } | null {
  const trimmed = line.trim();
  if (!trimmed || trimmed.startsWith("!") || trimmed.startsWith("#")) return null;
  if (trimmed.includes("#@#")) return null;
  if (UNSUPPORTED_MARKERS.some((marker) => trimmed.includes(marker))) return null;
  const at = trimmed.indexOf("##");
  if (at <= 0) return null;
  const rawHost = trimmed.slice(0, at);
  if (rawHost.includes(",") || rawHost.includes("~")) return null;
  const host = normalizeHidingHost(rawHost);
  const selector = trimmed.slice(at + 2).trim();
  if (!host || !selector) return null;
  return { host, selector };
}

export function hiddenSelectorsForHost(myFilters: string, host: string | null | undefined): string[] {
  const target = normalizeHidingHost(host);
  if (!target || !myFilters) return [];
  const found: string[] = [];
  for (const line of myFilters.split(/\r?\n/)) {
    const parsed = parseCosmeticLine(line);
    if (parsed && parsed.host === target) found.push(parsed.selector);
  }
  return found;
}

export function addHiddenFilters(myFilters: string, host: string, selectors: readonly string[]): string {
  const existingLines = myFilters ? myFilters.split(/\r?\n/) : [];
  const seen = new Set(existingLines.map((line) => line.trim()).filter(Boolean));
  const additions: string[] = [];
  for (const selector of selectors) {
    const rule = hidingFilter(host, selector);
    if (!rule || seen.has(rule)) continue;
    seen.add(rule);
    additions.push(rule);
  }
  if (!additions.length) return myFilters;
  const trimmed = myFilters.trimEnd();
  return trimmed ? `${trimmed}\n${additions.join("\n")}` : additions.join("\n");
}

export function removeHiddenFiltersForHost(myFilters: string, host: string): { text: string; removedSelectors: string[] } {
  const target = normalizeHidingHost(host);
  if (!target || !myFilters) return { text: myFilters, removedSelectors: [] };
  const kept: string[] = [];
  const removedSelectors: string[] = [];
  for (const line of myFilters.split(/\r?\n/)) {
    const parsed = parseCosmeticLine(line);
    if (parsed && parsed.host === target) removedSelectors.push(parsed.selector);
    else kept.push(line);
  }
  return { text: kept.join("\n").replace(/\n+$/, ""), removedSelectors };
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
  const STATE_CLASS = /^(?:is-|has-)?(?:active|hover|hovered|focus|focused|open|opened|selected|visible|show|shown|hidden|current|loaded|loading)$/i;
  const GENERATED = /^(?:css|sc|jsx|emotion|styled|svelte|tw|ember|ng-tns|_)[-_]?[a-z0-9]*\\d/i;
  const esc = (s) => (typeof CSS !== "undefined" && typeof CSS.escape === "function" ? CSS.escape(s) : String(s).replace(/([^\\w-])/g, "\\\\$1"));
  const generated = (token) => !token || token.length > 40 || /\\d{3,}/.test(token) || GENERATED.test(token) || (/\\d/.test(token) && /[a-z]/i.test(token) && token.length >= 6 && !/[-_]/.test(token)) || /[^\\w-]/.test(token);
  const stableId = (el) => !!el.id && !generated(el.id) && /^[A-Za-z]/.test(el.id);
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
    let segment = esc(el.localName) + classes.map((c) => "." + esc(c)).join("");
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
      if (value && value.length <= 60 && !/[{}\\]\\n\\r"\\\\]/.test(value)) return "[" + name + '="' + value + '"]';
    }
    return null;
  };
  const anchored = (parts) => parts.length > 1 || /[.#[]/.test(parts[0]);
  const selectorFor = (el) => {
    if (stableId(el) && matchesOnly("#" + esc(el.id), el)) return "#" + esc(el.id);
    const tag = esc(el.localName);
    const attribute = attributeOf(el);
    if (attribute && matchesOnly(tag + attribute, el)) return tag + attribute;
    const classes = classesOf(el);
    for (let n = 1; n <= Math.min(3, classes.length); n++) {
      const candidate = tag + classes.slice(0, n).map((c) => "." + esc(c)).join("");
      if (matchesOnly(candidate, el)) return candidate;
    }
    const parts = [];
    let node = el;
    for (let depth = 0; node && node !== document.documentElement && depth < MAX_DEPTH; depth++) {
      if (node !== el && stableId(node) && document.querySelectorAll("#" + esc(node.id)).length === 1) {
        parts.unshift("#" + esc(node.id));
        if (matchesOnly(parts.join(" > "), el)) break;
        parts.shift();
      }
      const own = node === el && attribute ? tag + attribute : null;
      parts.unshift(own || segmentOf(node, classesOf(node).slice(0, 2)));
      if (anchored(parts) && matchesOnly(parts.join(" > "), el)) break;
      node = node.parentElement;
    }
    let best = parts.join(" > ");
    for (let i = 1; i < parts.length; i++) {
      const shorter = parts.slice(i).join(" > ");
      if (anchored(parts.slice(i)) && matchesOnly(shorter, el)) best = shorter;
      else break;
    }
    return matchesOnly(best, el) ? best : null;
  };
  const supportsAdopted =
    typeof CSSStyleSheet === "function" &&
    typeof CSSStyleSheet.prototype.replaceSync === "function" &&
    "adoptedStyleSheets" in document &&
    Array.isArray(document.adoptedStyleSheets);
  let hidingSheet = null;
  let hidingStyleEl = null;
  let pickerSheet = null;
  let bottomClearance = 112;
  const rules = new Set();
  const writeRules = () => {
    const css = [...rules].map((s) => s + " { display: none !important; }").join("\\n");
    if (supportsAdopted) {
      if (!hidingSheet) hidingSheet = new CSSStyleSheet();
      hidingSheet.replaceSync(css);
      const others = document.adoptedStyleSheets.filter((s) => s !== hidingSheet);
      document.adoptedStyleSheets = rules.size > 0 ? [...others, hidingSheet] : others;
    } else {
      if (!hidingStyleEl) {
        hidingStyleEl = document.createElement("style");
        hidingStyleEl.setAttribute("data-ardia-hidden-items", "1");
      }
      hidingStyleEl.textContent = css;
      if (rules.size > 0 && !hidingStyleEl.isConnected) (document.head || document.documentElement).appendChild(hidingStyleEl);
      if (rules.size === 0 && hidingStyleEl.isConnected) hidingStyleEl.remove();
    }
  };
  const clearInline = (selector) => {
    try {
      for (const el of document.querySelectorAll(selector)) {
        if (el.style.getPropertyValue("display") === "none") el.style.removeProperty("display");
      }
    } catch (e) {}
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
    const selector = selectorFor(el);
    if (!selector) {
      current = null;
      narrower = [];
      renderOverlay();
      return { selector: null, count: sessionHidden.length, failed: true };
    }
    el.style.setProperty("display", "none", "important");
    rules.add(selector);
    writeRules();
    sessionHidden.push(selector);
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

  const api = {
    start(clearance) {
      if (active) teardown();
      if (typeof clearance === "number" && Number.isFinite(clearance)) bottomClearance = Math.max(80, clearance);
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
      if (!current) return { selected: false, tag: null };
      const parent = current.parentElement;
      if (pickable(parent)) {
        narrower.push(current);
        current = parent;
        renderOverlay();
      }
      return { selected: !!current, tag: describe(current) };
    },
    narrower() {
      if (!current) return { selected: false, tag: null };
      const child = narrower.pop() || [...current.children].find((c) => pickable(c) && c.getBoundingClientRect().width > 0);
      if (child && pickable(child)) {
        current = child;
        renderOverlay();
      }
      return { selected: !!current, tag: describe(current) };
    },
    undo() {
      const selector = sessionHidden.pop() || null;
      if (selector) {
        rules.delete(selector);
        writeRules();
        clearInline(selector);
      }
      return { selector, count: sessionHidden.length };
    },
    done() {
      const hidden = [...sessionHidden];
      sessionHidden = [];
      teardown();
      return { hidden };
    },
    cancel() {
      while (sessionHidden.length > 0) {
        const selector = sessionHidden.pop();
        if (selector) {
          rules.delete(selector);
          clearInline(selector);
        }
      }
      writeRules();
      teardown();
      return { cancelled: true };
    },
    unhide(selectors) {
      for (const selector of selectors) {
        rules.delete(selector);
        clearInline(selector);
      }
      writeRules();
      return true;
    }
  };
  window[KEY] = api;
  return api;
})()`;

export const pickerStartScript = (bottomClearance = 112) => `${PICKER_BOOTSTRAP}.start(${Math.max(80, Math.round(bottomClearance))})`;
export const pickerHideSelectedScript = () => `${PICKER_BOOTSTRAP}.hideSelected()`;
export const pickerWiderScript = () => `${PICKER_BOOTSTRAP}.wider()`;
export const pickerNarrowerScript = () => `${PICKER_BOOTSTRAP}.narrower()`;
export const pickerUndoScript = () => `${PICKER_BOOTSTRAP}.undo()`;
export const pickerDoneScript = () => `${PICKER_BOOTSTRAP}.done()`;
export const pickerCancelScript = () => `${PICKER_BOOTSTRAP}.cancel()`;
export const pickerUnhideScript = (selectors: readonly string[]) => `${PICKER_BOOTSTRAP}.unhide(${JSON.stringify(selectors)})`;
