const root = document.getElementById("root");
const SVG_NS = "http://www.w3.org/2000/svg";
const PANEL_CACHE_KEY = "ardia.cloudVault.panelCache.v1";
const CONNECT_DEFER_MS = 220;
const VERIFY_EMAIL =
  "verify your email address with the link in your inbox, then sign in again to finish setting up your vault";

const TOKEN_VARS = {
  surface: "--ardia-surface",
  "surface-hover": "--ardia-surface-hover",
  elevated: "--ardia-elevated",
  foreground: "--ardia-foreground",
  muted: "--ardia-muted",
  accent: "--ardia-accent",
  "accent-foreground": "--ardia-accent-foreground",
  border: "--ardia-border",
  subtle: "--ardia-subtle",
  danger: "--ardia-danger",
  warning: "--ardia-warning",
  success: "--ardia-success",
};

const BW_SERVERS = {
  us: "https://vault.bitwarden.com",
  eu: "https://vault.bitwarden.eu",
};

const DEFAULT_PROVIDERS = [
  { id: "1password", name: "1Password", aliases: ["1password", "op"] },
  { id: "bitwarden", name: "Bitwarden", aliases: ["bitwarden", "bw"] },
  { id: "protonpass", name: "Proton Pass", aliases: ["protonpass", "proton-pass", "pass-cli", "proton"] },
  { id: "apple-passwords", name: "Apple Passwords", aliases: ["apple-passwords", "apple"] },
];

let snapshot = null;
let providersCache = null;
let query = "";
let selectedId = null;
let selectedDetail = null;
let draft = null;
let showDraftPassword = false;
let confirmDeleteId = null;
let providersOpen = false;
let expandedProvider = null;
let localError = null;
let localToast = null;
let localToastTimer = null;
let dismissedBannerKey = null;
let unlockPassword = "";
let reauthPassword = "";
let port = null;
let lastThemeRevision = null;
let lastRenderedSheetKey = null;
let lastRenderedToastKey = null;
let showConnecting = false;
let connectingTimer = null;

const providerForms = {
  "1password": { account: "", autoPush: false },
  bitwarden: {
    method: "password",
    serverPreset: "us",
    customServer: "",
    email: "",
    masterPassword: "",
    twoStepMethod: "",
    code: "",
    clientId: "",
    clientSecret: "",
    autoPush: false,
  },
  protonpass: { method: "browser", token: "", extraPassword: "", autoPush: false },
  "apple-passwords": { csvPath: "", watchOpen: false },
};

function el(tag, attrs = {}, children = []) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(attrs)) {
    if (value === null || value === undefined || value === false) continue;
    if (key === "className") node.className = value;
    else if (key === "text") node.textContent = value;
    else if (key === "fieldId") node.dataset.fieldId = String(value);
    else if (key.startsWith("on") && typeof value === "function") {
      node.addEventListener(key.slice(2).toLowerCase(), value);
    } else if (key === "value") node.value = value;
    else if (key === "disabled") node.disabled = Boolean(value);
    else if (key === "checked") node.checked = Boolean(value);
    else node.setAttribute(key, String(value));
  }
  for (const child of Array.isArray(children) ? children : [children]) {
    if (child !== null && child !== undefined && child !== false) {
      node.appendChild(typeof child === "string" ? document.createTextNode(child) : child);
    }
  }
  return node;
}

function svgEl(tag, attrs = {}) {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [key, value] of Object.entries(attrs)) {
    node.setAttribute(key, String(value));
  }
  return node;
}

function icon(name, className = "") {
  const svg = svgEl("svg", {
    viewBox: "0 0 16 16",
    fill: "none",
    stroke: "currentColor",
    "stroke-width": "1.5",
    "stroke-linecap": "round",
    "stroke-linejoin": "round",
    "aria-hidden": "true",
  });
  if (className) svg.setAttribute("class", className);
  const add = (tag, attrs) => svg.appendChild(svgEl(tag, attrs));
  if (name === "search") {
    add("circle", { cx: 7, cy: 7, r: 4.5 });
    add("path", { d: "M10.4 10.4L13.8 13.8" });
  } else if (name === "sync") {
    add("path", { d: "M13.5 8a5.5 5.5 0 0 1-9.6 3.6" });
    add("path", { d: "M2.5 8a5.5 5.5 0 0 1 9.6-3.6" });
    add("polyline", { points: "12.5 2.5 12.5 5.2 9.8 5.2" });
    add("polyline", { points: "3.5 13.5 3.5 10.8 6.2 10.8" });
  } else if (name === "lock") {
    add("rect", { x: 3.25, y: 7.25, width: 9.5, height: 6.5, rx: 1.8 });
    add("path", { d: "M5.5 7.25V5.25a2.5 2.5 0 0 1 5 0v2" });
  } else if (name === "plus") {
    add("path", { d: "M8 3.2v9.6M3.2 8h9.6" });
  } else if (name === "copy") {
    add("rect", { x: 5.5, y: 5.5, width: 7.5, height: 8, rx: 1.5 });
    add("path", { d: "M10.5 5.5V4a1.5 1.5 0 0 0-1.5-1.5H4.5A1.5 1.5 0 0 0 3 4v6.5A1.5 1.5 0 0 0 4.5 12h1" });
  } else if (name === "key") {
    add("circle", { cx: 5.5, cy: 8.5, r: 2.8 });
    add("path", { d: "M8.2 7.5L13.5 2.5M11.3 4.6l1.7 1.7M9.7 6.1l1.4 1.4" });
  } else if (name === "edit") {
    add("path", { d: "M11.2 2.4l2.4 2.4-7.4 7.4-3.1.7.7-3.1 7.4-7.4z" });
  } else if (name === "trash") {
    add("path", { d: "M3.2 4.5h9.6M6 4.5V3.2a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1v1.3" });
    add("path", { d: "M4.5 4.5l.6 8.1a1.2 1.2 0 0 0 1.2 1.1h3.4a1.2 1.2 0 0 0 1.2-1.1l.6-8.1" });
  } else if (name === "plug") {
    add("path", { d: "M6 2.5v3M10 2.5v3M4.5 5.5h7v2.2a3.5 3.5 0 0 1-7 0V5.5zM8 11.2V14" });
  } else if (name === "sliders") {
    add("path", { d: "M2.5 4.5h11M2.5 8h11M2.5 11.5h11" });
    add("circle", { cx: 5.5, cy: 4.5, r: 1.4, fill: "var(--ardia-surface)" });
    add("circle", { cx: 10.5, cy: 8, r: 1.4, fill: "var(--ardia-surface)" });
    add("circle", { cx: 6.5, cy: 11.5, r: 1.4, fill: "var(--ardia-surface)" });
  } else if (name === "chevron") {
    add("polyline", { points: "6 3.5 10.5 8 6 12.5" });
  } else if (name === "close") {
    add("path", { d: "M4.2 4.2l7.6 7.6M11.8 4.2l-7.6 7.6" });
  } else if (name === "check") {
    add("polyline", { points: "3.2 8.4 6.5 11.6 12.8 4.8" });
  } else if (name === "alert") {
    add("circle", { cx: 8, cy: 8, r: 5.8 });
    add("path", { d: "M8 5.2v3.3M8 10.8h.01" });
  } else if (name === "eye") {
    add("path", { d: "M1.8 8s2.3-4 6.2-4 6.2 4 6.2 4-2.3 4-6.2 4-6.2-4-6.2-4z" });
    add("circle", { cx: 8, cy: 8, r: 1.7 });
  } else if (name === "eyeOff") {
    add("path", { d: "M2.4 2.4l11.2 11.2M6.7 6.8a1.7 1.7 0 0 0 2.5 2.4" });
    add("path", { d: "M4.1 4.8C2.6 6 1.8 8 1.8 8s2.3 4 6.2 4c1.3 0 2.5-.4 3.5-1M11.9 11.2C13.4 10 14.2 8 14.2 8s-2.3-4-6.2-4c-.7 0-1.4.1-2 .3" });
  } else if (name === "card") {
    add("rect", { x: 2, y: 3.5, width: 12, height: 9, rx: 1.8 });
    add("path", { d: "M2 6.7h12M4.5 9.8h2.6" });
  } else if (name === "note") {
    add("rect", { x: 3, y: 2.2, width: 10, height: 11.6, rx: 1.6 });
    add("path", { d: "M5.5 5.6h5M5.5 8.2h5M5.5 10.8h3.2" });
  } else if (name === "upload") {
    add("path", { d: "M8 10.5V3M5 5.8L8 2.8l3 3M2.8 11.2v1.3A1.2 1.2 0 0 0 4 13.7h8a1.2 1.2 0 0 0 1.2-1.2v-1.3" });
  } else if (name === "download") {
    add("path", { d: "M8 2.8v7.7M5 7.7L8 10.7l3-3M2.8 11.2v1.3A1.2 1.2 0 0 0 4 13.7h8a1.2 1.2 0 0 0 1.2-1.2v-1.3" });
  } else if (name === "external") {
    add("path", { d: "M9.2 2.8h4v4M13.2 2.8L7.4 8.6M11.5 9.2v2.8a1.2 1.2 0 0 1-1.2 1.2H4a1.2 1.2 0 0 1-1.2-1.2V5.7A1.2 1.2 0 0 1 4 4.5h2.8" });
  }
  return svg;
}

function applyTheme(theme) {
  if (!theme || typeof theme !== "object") return;
  if (typeof theme.revision === "number" && theme.revision === lastThemeRevision) return;
  lastThemeRevision = typeof theme.revision === "number" ? theme.revision : lastThemeRevision;
  const doc = document.documentElement;
  const dark = Boolean(theme.dark);
  doc.dataset.theme = dark ? "dark" : "light";
  doc.style.colorScheme = dark ? "dark" : "light";
  const tokens = theme.tokens && typeof theme.tokens === "object" ? theme.tokens : null;
  if (!tokens) return;
  for (const [tokenKey, cssVar] of Object.entries(TOKEN_VARS)) {
    const value = tokens[tokenKey];
    if (typeof value === "string" && value.trim()) {
      doc.style.setProperty(cssVar, value.trim());
    }
  }
  if (typeof tokens.subtle === "string" && tokens.subtle.trim()) {
    doc.style.setProperty("--group-fill", tokens.subtle.trim());
  }
  if (typeof tokens["surface-hover"] === "string" && tokens["surface-hover"].trim()) {
    doc.style.setProperty("--row-hover", tokens["surface-hover"].trim());
  }
}

function flashToast(text, tone = "success") {
  localToast = { text, tone };
  dismissedBannerKey = null;
  if (localToastTimer) clearTimeout(localToastTimer);
  localToastTimer = setTimeout(() => {
    localToast = null;
    localToastTimer = null;
    render();
  }, 2600);
  render();
}

function button(label, onClick, variant = "", opts = {}) {
  const parts = ["btn"];
  if (variant) parts.push(`btn-${variant}`);
  if (opts.pill) parts.push("btn-pill");
  if (opts.full) parts.push("btn-full");
  const children = [];
  if (opts.icon) children.push(icon(opts.icon, "btn-svg"));
  children.push(label);
  return el(
    "button",
    {
      type: opts.type || "button",
      className: parts.join(" "),
      disabled: opts.disabled,
      onClick,
    },
    children,
  );
}

function toggleSwitch(checked, onChange, labelText, disabled = false) {
  return el("div", { className: "switch-row" }, [
    el("span", { className: "switch-label", text: labelText }),
    el("button", {
      type: "button",
      role: "switch",
      "aria-checked": checked ? "true" : "false",
      "aria-label": labelText,
      className: "switch",
      disabled,
      onClick: () => onChange(!checked),
    }),
  ]);
}

function sanitizeThemeForCache(theme) {
  if (!theme || typeof theme !== "object") return null;
  const tokens = {};
  if (theme.tokens && typeof theme.tokens === "object") {
    for (const tokenKey of Object.keys(TOKEN_VARS)) {
      const value = theme.tokens[tokenKey];
      if (typeof value === "string" && value.trim()) tokens[tokenKey] = value.trim();
    }
  }
  return {
    dark: Boolean(theme.dark),
    tokens,
    revision: typeof theme.revision === "number" ? theme.revision : 0,
  };
}

function sanitizeItemForCache(item) {
  if (!item || typeof item !== "object" || typeof item.id !== "string") return null;
  const out = {
    id: item.id,
    kind: typeof item.kind === "string" ? item.kind : "login",
    title: typeof item.title === "string" ? item.title : "",
    subtitle: typeof item.subtitle === "string" ? item.subtitle : "",
    urls: Array.isArray(item.urls) ? item.urls.filter((url) => typeof url === "string") : [],
    hasTotp: Boolean(item.hasTotp),
  };
  if (typeof item.username === "string") out.username = item.username;
  if (typeof item.favorite === "boolean") out.favorite = item.favorite;
  if (typeof item.folder === "string") out.folder = item.folder;
  if (typeof item.source === "string") out.source = item.source;
  return out;
}

function sanitizePendingImportForCache(entry) {
  if (!entry || typeof entry !== "object" || typeof entry.id !== "string") return null;
  const unsupportedCounts = {};
  if (entry.unsupportedCounts && typeof entry.unsupportedCounts === "object") {
    for (const [key, value] of Object.entries(entry.unsupportedCounts)) {
      if (typeof value === "number" && Number.isFinite(value) && value > 0) {
        unsupportedCounts[key] = Math.floor(value);
      }
    }
  }
  return {
    id: entry.id,
    receivedAt: typeof entry.receivedAt === "number" ? entry.receivedAt : 0,
    exporterName: typeof entry.exporterName === "string" ? entry.exporterName : "Apple Passwords",
    exporterRelyingParty: typeof entry.exporterRelyingParty === "string" ? entry.exporterRelyingParty : "",
    formatVersion: typeof entry.formatVersion === "string" ? entry.formatVersion : "",
    accountCount: typeof entry.accountCount === "number" ? entry.accountCount : 0,
    itemCount: typeof entry.itemCount === "number" ? entry.itemCount : 0,
    totalItemsInExport:
      typeof entry.totalItemsInExport === "number"
        ? entry.totalItemsInExport
        : typeof entry.itemCount === "number"
          ? entry.itemCount
          : 0,
    supportedItemCount:
      typeof entry.supportedItemCount === "number"
        ? entry.supportedItemCount
        : typeof entry.itemCount === "number"
          ? entry.itemCount
          : 0,
    unsupportedCounts,
    truncated: Boolean(entry.truncated),
    error: typeof entry.error === "string" ? entry.error : null,
  };
}

function originOfUrl(url) {
  if (typeof url !== "string" || !url) return "";
  try {
    const parsed = new URL(url);
    return parsed.protocol === "http:" || parsed.protocol === "https:" ? parsed.origin : "";
  } catch {
    return "";
  }
}

function hostOfOrigin(origin) {
  if (!origin) return "";
  try {
    return new URL(origin).host;
  } catch {
    return "";
  }
}

function readPanelCache() {
  try {
    const raw = localStorage.getItem(PANEL_CACHE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? parsed : null;
  } catch {
    return null;
  }
}

function wipePanelCacheKeepTheme(themeOverride) {
  try {
    const existing = readPanelCache();
    const theme = sanitizeThemeForCache(themeOverride || snapshot?.theme || existing?.theme);
    if (theme) {
      localStorage.setItem(PANEL_CACHE_KEY, JSON.stringify({ version: 1, theme }));
    } else {
      localStorage.removeItem(PANEL_CACHE_KEY);
    }
  } catch {}
}

function writePanelCache(next) {
  if (!next || !next.view) return;
  if (next.view.phase !== "unlocked") {
    wipePanelCacheKeepTheme(next.theme);
    return;
  }
  try {
    const existing = readPanelCache();
    const theme = sanitizeThemeForCache(next.theme || existing?.theme);
    const items = Array.isArray(next.items) ? next.items.map(sanitizeItemForCache).filter(Boolean) : [];
    const pendingImports = Array.isArray(next.credentialExchange?.pending)
      ? next.credentialExchange.pending.map(sanitizePendingImportForCache).filter(Boolean)
      : [];
    const activeOrigin = originOfUrl(next.activeUrl);
    const forSite = Array.isArray(next.forSite) ? next.forSite.filter((id) => typeof id === "string") : [];
    localStorage.setItem(
      PANEL_CACHE_KEY,
      JSON.stringify({
        version: 1,
        theme,
        phase: "unlocked",
        email: typeof next.view.email === "string" ? next.view.email : "",
        serverUrl: typeof next.view.server === "string" ? next.view.server : "",
        syncText: typeof next.syncText === "string" ? next.syncText : "",
        items,
        pendingImports,
        activeOrigin,
        forSite,
      }),
    );
  } catch {}
}

function hydrateFromCache() {
  const cached = readPanelCache();
  if (cached?.theme) {
    applyTheme(cached.theme);
  }
  if (cached && cached.phase === "unlocked") {
    const activeOrigin = typeof cached.activeOrigin === "string" ? cached.activeOrigin : "";
    const items = Array.isArray(cached.items) ? cached.items.map(sanitizeItemForCache).filter(Boolean) : [];
    const pendingImports = Array.isArray(cached.pendingImports)
      ? cached.pendingImports.map(sanitizePendingImportForCache).filter(Boolean)
      : [];
    const forSite = Array.isArray(cached.forSite) ? cached.forSite.filter((id) => typeof id === "string") : [];
    snapshot = {
      ok: true,
      view: {
        phase: "unlocked",
        server: typeof cached.serverUrl === "string" ? cached.serverUrl : "",
        email: typeof cached.email === "string" ? cached.email : "",
        idleMinutes: 15,
        busy: null,
        error: null,
        notice: null,
        lastSyncAt: null,
        sessionExpired: false,
        pending: 0,
        damaged: 0,
        captures: [],
      },
      theme: cached.theme || null,
      syncText: typeof cached.syncText === "string" ? cached.syncText : "",
      companionReady: true,
      activeUrl: activeOrigin || null,
      activeHost: hostOfOrigin(activeOrigin),
      forSite,
      items,
      providers: [],
      credentialExchange: {
        supported: false,
        platform: "",
        maxItems: 2000,
        maxBytes: 4 * 1024 * 1024,
        pending: pendingImports,
        lastResult: null,
        lastError: null,
      },
    };
    render();
    return;
  }
  connectingTimer = setTimeout(() => {
    connectingTimer = null;
    if (!snapshot) {
      showConnecting = true;
      render();
    }
  }, CONNECT_DEFER_MS);
}

async function openExtensionOptions() {
  const res = await callUi("openSettings");
  if (!res?.openedInApp) {
    if (chrome.tabs && typeof chrome.tabs.create === "function" && chrome.runtime && typeof chrome.runtime.getURL === "function") {
      chrome.tabs.create({ url: chrome.runtime.getURL("options.html") });
    }
  }
}

function extractProviders(source) {
  if (!source) return null;
  if (Array.isArray(source)) return source;
  if (typeof source === "object") {
    return Object.entries(source).map(([id, value]) => ({ id, ...(value && typeof value === "object" ? value : {}) }));
  }
  return null;
}

function normalizedProviders() {
  const raw = extractProviders(snapshot?.providers) || extractProviders(providersCache) || [];
  return DEFAULT_PROVIDERS.map((spec) => {
    const found = raw.find((entry) => {
      const id = String(entry?.id || entry?.provider || "").toLowerCase();
      return spec.aliases.includes(id);
    });
    const id = found?.id || spec.id;
    return {
      id,
      key: spec.id,
      name: found?.name || found?.label || spec.name,
      installed: found ? (found.installed !== undefined ? Boolean(found.installed) : found.available !== false) : true,
      connected: Boolean(found?.connected),
      autoPush: Boolean(found?.autoPush),
      account: found?.account || "",
      server: found?.server || "",
      detail: found?.detail || found?.message || "",
      warning: found?.warning || "",
      lastError: found?.lastError || found?.error || "",
      watchedPath: found?.csvPath || found?.watchedPath || found?.path || "",
      itemCount: typeof found?.itemCount === "number" ? found.itemCount : typeof found?.count === "number" ? found.count : null,
      lastSyncAt: found?.lastSyncAt || null,
    };
  });
}

function hasConnectedProvider() {
  return normalizedProviders().some((provider) => provider.connected);
}

function hashTone(seed) {
  const text = String(seed || "v");
  let hash = 0;
  for (let i = 0; i < text.length; i += 1) {
    hash = (hash * 31 + text.charCodeAt(i)) >>> 0;
  }
  return hash % 6;
}

function monogramOf(title, subtitle) {
  const source = String(title || subtitle || "?").trim().replace(/^https?:\/\/(www\.)?/i, "");
  const parts = source.split(/[\s._/-]+/).filter(Boolean);
  if (parts.length >= 2) return `${parts[0][0]}${parts[1][0]}`.toUpperCase();
  return source.slice(0, 2).toUpperCase() || "?";
}

function renderAvatar(summary, large = false) {
  const tone = hashTone(summary.title || summary.subtitle || summary.id);
  const cls = `avatar-tile avatar-tone-${tone}${large ? " avatar-tile-lg" : ""}`;
  if (summary.kind === "card") return el("div", { className: cls }, [icon("card", "btn-svg")]);
  if (summary.kind === "note") return el("div", { className: cls }, [icon("note", "btn-svg")]);
  return el("div", { className: cls, text: monogramOf(summary.title, summary.subtitle) });
}

function applySnapshot(next) {
  if (connectingTimer) {
    clearTimeout(connectingTimer);
    connectingTimer = null;
  }
  showConnecting = false;
  const prevPhase = snapshot?.view?.phase;
  snapshot = next;
  if (next.theme) applyTheme(next.theme);
  if (next.providers) providersCache = next.providers;
  if (next.view.phase !== "unlocked") {
    selectedId = null;
    selectedDetail = null;
    draft = null;
    providersOpen = false;
    confirmDeleteId = null;
    query = "";
  }
  if (!query || next.view.phase !== "unlocked") {
    writePanelCache(next);
  }
  if (prevPhase !== next.view.phase) {
    unlockPassword = "";
    reauthPassword = "";
  }
  if (selectedId && !next.items.some((item) => item.id === selectedId)) {
    selectedId = null;
    selectedDetail = null;
    confirmDeleteId = null;
  }
  render();
}

async function callUi(action, params = {}) {
  if (action === "lock" || action === "signOut") {
    wipePanelCacheKeepTheme();
  }
  try {
    const reply = await chrome.runtime.sendMessage({ channel: "ui", action, params });
    if (reply && reply.providers) providersCache = reply.providers;
    if (reply && reply.theme) applyTheme(reply.theme);
    if (reply && reply.ok && reply.view) {
      localError = null;
      applySnapshot(reply);
    } else if (reply && reply.ok === false && reply.reason) {
      localError = reply.reason;
      dismissedBannerKey = null;
      render();
    }
    return reply;
  } catch {
    localError = "Cloud Vault isn't available right now.";
    dismissedBannerKey = null;
    render();
    return null;
  }
}

async function refreshState() {
  await callUi("state", { query });
}

async function selectItem(id) {
  selectedId = id;
  selectedDetail = null;
  draft = null;
  providersOpen = false;
  confirmDeleteId = null;
  render();
  const reply = await callUi("item", { id });
  if (reply && reply.ok && reply.item && selectedId === id) {
    selectedDetail = reply.item;
    render();
  }
}

function openNewLogin() {
  const defaultUrl =
    snapshot?.activeUrl && /^https:/.test(snapshot.activeUrl) && snapshot.activeHost ? `https://${snapshot.activeHost}` : "";
  draft = { title: "", url: defaultUrl, username: "", password: "", totp: "" };
  showDraftPassword = false;
  selectedId = null;
  selectedDetail = null;
  providersOpen = false;
  confirmDeleteId = null;
  render();
}

async function openProvidersSheet() {
  providersOpen = true;
  selectedId = null;
  selectedDetail = null;
  draft = null;
  confirmDeleteId = null;
  render();
  const reply = await callUi("providers.list");
  if (reply && reply.ok) render();
}

function closeSheets() {
  if (!draft && !selectedId && !providersOpen) return false;
  draft = null;
  selectedId = null;
  selectedDetail = null;
  providersOpen = false;
  confirmDeleteId = null;
  showDraftPassword = false;
  render();
  return true;
}

async function copyField(itemId, field, label) {
  const reply = await callUi("copy", { itemId, field });
  if (reply && reply.ok && reply.copied !== false) {
    flashToast(`${label} copied`, "success");
  }
}

async function importCsvFile(file) {
  if (!file) return;
  try {
    const csv = await file.text();
    const reply = await callUi("providers.importCsv", { csvText: csv, csv, filename: file.name });
    if (reply && reply.ok) {
      const added = reply.summary?.added ?? reply.imported ?? reply.count;
      flashToast(typeof added === "number" ? `Imported ${added} item${added === 1 ? "" : "s"}` : "Passwords imported", "success");
      await refreshState();
    }
  } catch {
    localError = "Couldn't read that CSV file.";
    render();
  }
}

async function exportCsvFile() {
  const reply = await callUi("providers.exportCsv");
  if (!reply || !reply.ok) return;
  const csv =
    typeof reply.csvText === "string"
      ? reply.csvText
      : typeof reply.csv === "string"
        ? reply.csv
        : typeof reply.content === "string"
          ? reply.content
          : typeof reply.text === "string"
            ? reply.text
            : "";
  if (!csv) {
    flashToast("No items to export", "muted");
    return;
  }
  const blob = new Blob([csv], { type: "text/csv;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const link = el("a", { href: url, download: reply.filename || "cloud-vault-passwords.csv" });
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  flashToast("CSV exported", "success");
}

function renderSignedOut() {
  const unverified = snapshot?.view?.error === VERIFY_EMAIL;
  return el("div", { className: "empty-state" }, [
    el("img", { className: "empty-brand-icon", src: "icons/icon-128.png", alt: "Cloud Vault" }),
    el("div", { className: "empty-title", text: "Sign in to Cloud Vault" }),
    el("div", {
      className: "empty-body",
      text: "Sign in, create your encrypted vault, or connect 1Password, Bitwarden, Proton Pass, and Apple Passwords in Cloud Vault Settings.",
    }),
    el("div", { className: "empty-actions" }, [
      button("Open Plugin Settings", openExtensionOptions, "primary", { full: true, icon: "sliders" }),
      unverified
        ? button("Resend Verification Email", () => callUi("resendVerification", { email: snapshot?.view?.email || "" }), "", { full: true })
        : null,
    ]),
  ]);
}

function renderLocked() {
  const submit = async (event) => {
    event.preventDefault();
    const password = unlockPassword;
    unlockPassword = "";
    await callUi("unlock", { password });
  };
  return el("div", { className: "empty-state" }, [
    el("div", { className: "empty-icon-tile" }, [icon("lock", "btn-svg")]),
    el("div", { className: "empty-title", text: "Cloud Vault is locked" }),
    el("div", { className: "empty-body", text: snapshot.view.email || snapshot.view.server || "Enter your master password to unlock." }),
    el("form", { className: "lock-card", onSubmit: submit }, [
      el("input", {
        className: "input mono",
        type: "password",
        placeholder: "Master password",
        autocomplete: "current-password",
        fieldId: "unlock-password",
        value: unlockPassword,
        onInput: (event) => {
          unlockPassword = event.target.value;
        },
      }),
      button("Unlock Vault", null, "primary", { type: "submit", full: true }),
      button("Open Plugin Settings", openExtensionOptions, "quiet", { full: true }),
    ]),
  ]);
}

function renderReauthBanner() {
  const submit = async (event) => {
    event.preventDefault();
    const password = reauthPassword;
    reauthPassword = "";
    await callUi("reauthenticate", { password });
  };
  return el("form", { className: "inline-banner inline-banner-danger", onSubmit: submit }, [
    el("div", {
      className: "banner-copy banner-copy-danger",
      text: "Session expired — sign in again to resume sync. Local changes stay safe on this Mac.",
    }),
    el("div", { className: "input-row" }, [
      el("input", {
        className: "input mono",
        type: "password",
        placeholder: "Master password",
        autocomplete: "current-password",
        fieldId: "reauth-password",
        value: reauthPassword,
        onInput: (event) => {
          reauthPassword = event.target.value;
        },
      }),
      button("Sign In", null, "primary", { type: "submit" }),
    ]),
  ]);
}

function renderCredentialExchangeBanner(phase, topSpacing = false) {
  const pending = snapshot?.credentialExchange?.pending || [];
  if (pending.length === 0) return null;
  return el(
    "div",
    { className: topSpacing ? "inline-banner inline-banner-accent inline-banner-top" : "inline-banner inline-banner-accent" },
    pending.map((entry) => {
      const source = entry.exporterName || "Apple Passwords";
      const count = typeof entry.itemCount === "number" ? entry.itemCount : 0;
      const title = `${source} sent ${count} item${count === 1 ? "" : "s"}`;
      const hints = [];
      if (phase === "locked") hints.push("Unlock your vault to import");
      else if (phase === "signedOut") hints.push("Sign in to Cloud Vault to import");
      else hints.push("Ready to import into your vault");
      const passkeys = entry.unsupportedCounts?.passkey || 0;
      if (passkeys > 0) hints.push(`${passkeys} passkey${passkeys === 1 ? "" : "s"} unsupported`);
      if (entry.truncated) hints.push("export reached 2,000 item limit");
      return el("div", { className: "exchange-banner-item" }, [
        el("div", { className: "exchange-banner-meta" }, [
          el("div", { className: "exchange-banner-title", text: title }),
          el("div", { className: "exchange-banner-sub", text: hints.join(" · ") }),
        ]),
        el("div", { className: "actions" }, [
          phase === "unlocked"
            ? button(
                "Import Now",
                async () => {
                  const reply = await callUi("importCredentialExchange", { id: entry.id });
                  if (reply && reply.ok && reply.result?.summaryText) {
                    flashToast(reply.result.summaryText, "success");
                  }
                },
                "primary",
                { pill: true },
              )
            : null,
          button(
            "Dismiss",
            async () => {
              const reply = await callUi("dismissCredentialExchange", { id: entry.id });
              if (reply && reply.ok) flashToast("Import dismissed", "muted");
            },
            "quiet",
            { pill: true },
          ),
        ]),
      ]);
    }),
  );
}

function renderCaptures() {
  const captures = snapshot.view.captures || [];
  if (captures.length === 0) return null;
  return el(
    "div",
    { className: "inline-banner inline-banner-warning" },
    captures.map((capture) => {
      const host = capture.origin.replace(/^https?:\/\//, "");
      return el("div", { className: "capture-item" }, [
        el("div", {
          className: "capture-text",
          text: `${capture.updates ? "Update" : "Save"} ${capture.username || "login"} for ${host}?`,
        }),
        el("div", { className: "actions" }, [
          button("Save", () => callUi("saveCapture", { origin: capture.origin, username: capture.username }), "primary", { pill: true }),
          button("Dismiss", () => callUi("dismissCapture", { origin: capture.origin, username: capture.username }), "quiet", { pill: true }),
        ]),
      ]);
    }),
  );
}

function renderRow(summary, siteMatch) {
  return el(
    "div",
    {
      role: "button",
      tabindex: "0",
      className: summary.id === selectedId ? "vault-row selected" : "vault-row",
      onClick: () => selectItem(summary.id),
      onKeydown: (event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          selectItem(summary.id);
        }
      },
    },
    [
      renderAvatar(summary, false),
      el("div", { className: "row-main" }, [
        el("div", { className: "row-title", text: summary.title }),
        el("div", { className: "row-sub", text: summary.subtitle || summary.kind }),
      ]),
      siteMatch && summary.kind === "login"
        ? button(
            "Fill",
            (event) => {
              event.stopPropagation();
              callUi("fill", { itemId: summary.id });
              flashToast("Filling login…", "muted");
            },
            "primary",
            { pill: true },
          )
        : icon("chevron", "row-chevron"),
    ],
  );
}

function renderGroupSection(title, items, siteMatchFn) {
  return el("div", { className: "section-block" }, [
    el("div", { className: "section-header" }, [
      el("div", { className: "section-label", text: title }),
      el("div", { className: "section-count", text: String(items.length) }),
    ]),
    el(
      "div",
      { className: "group-card" },
      items.map((item) => renderRow(item, siteMatchFn(item))),
    ),
  ]);
}

function renderEmptyVault() {
  if (query) {
    return el("div", { className: "empty-state empty-state-unlocked" }, [
      el("div", { className: "empty-icon-tile" }, [icon("search", "btn-svg")]),
      el("div", { className: "empty-title", text: "No matches found" }),
      el("div", { className: "empty-body", text: `No items matched “${query}”.` }),
      el("div", { className: "empty-actions" }, [
        button("Clear Search", () => {
          query = "";
          refreshState().catch(() => {});
        }),
      ]),
    ]);
  }
  return el("div", { className: "empty-state empty-state-unlocked" }, [
    el("div", { className: "empty-icon-tile" }, [icon("key", "btn-svg")]),
    el("div", { className: "empty-title", text: "Your vault is empty" }),
    el("div", {
      className: "empty-body",
      text: "Save your first login or import from 1Password, Bitwarden, Proton Pass, or Apple Passwords.",
    }),
    el("div", { className: "empty-actions" }, [
      button("New Login", openNewLogin, "primary", { full: true, icon: "plus" }),
      button("Import or Connect Manager…", openProvidersSheet, "", { full: true, icon: "plug" }),
    ]),
  ]);
}

function renderDock() {
  const busySync = Boolean(snapshot?.view?.busy && /sync/i.test(snapshot.view.busy));
  const connected = hasConnectedProvider();
  return el("div", { className: "dock-wrap" }, [
    el("div", { className: "dock glass", role: "toolbar", "aria-label": "Vault actions" }, [
      el("div", { className: "dock-tools" }, [
        el(
          "button",
          {
            type: "button",
            className: "dock-icon-btn",
            title: snapshot?.syncText ? `Sync · ${snapshot.syncText}` : "Sync Vault",
            "aria-label": "Sync Vault",
            disabled: busySync,
            onClick: async () => {
              const reply = await callUi("sync");
              if (reply && reply.ok && !reply.view?.error) flashToast("Vault synced", "success");
            },
          },
          [icon("sync", busySync ? "spin" : "")],
        ),
        el(
          "button",
          {
            type: "button",
            className: "dock-icon-btn",
            title: "Lock Vault",
            "aria-label": "Lock Vault",
            onClick: () => callUi("lock"),
          },
          [icon("lock")],
        ),
        el(
          "button",
          {
            type: "button",
            className: "dock-icon-btn",
            title: "Import & Connected Managers",
            "aria-label": "Import and Connected Managers",
            onClick: openProvidersSheet,
          },
          [icon("plug"), connected ? el("span", { className: "dock-badge-dot" }) : null],
        ),
        el(
          "button",
          {
            type: "button",
            className: "dock-icon-btn",
            title: "Cloud Vault Settings",
            "aria-label": "Cloud Vault Settings",
            onClick: openExtensionOptions,
          },
          [icon("sliders")],
        ),
      ]),
      el(
        "button",
        {
          type: "button",
          className: "dock-new-btn",
          onClick: openNewLogin,
        },
        [icon("plus"), "New"],
      ),
    ]),
  ]);
}

function sheetShell(sheetKey, titleNode, bodyNodes, footerNode) {
  const animate = sheetKey !== lastRenderedSheetKey;
  lastRenderedSheetKey = sheetKey;
  return el(
    "div",
    {
      className: animate ? "sheet-backdrop sheet-backdrop-animate" : "sheet-backdrop",
      onClick: (event) => {
        if (event.target === event.currentTarget) closeSheets();
      },
    },
    [
      el("div", { className: animate ? "sheet glass sheet-animate" : "sheet glass", role: "dialog", "aria-modal": "true" }, [
        el("div", { className: "sheet-header" }, [
          titleNode,
          el(
            "button",
            {
              type: "button",
              className: "close-btn",
              "aria-label": "Close",
              onClick: closeSheets,
            },
            [icon("close")],
          ),
        ]),
        el("div", { className: "sheet-body" }, bodyNodes),
        footerNode || null,
      ]),
    ],
  );
}

function renderDetailSheet() {
  if (!selectedDetail) {
    return sheetShell(
      `detail-${selectedId}`,
      el("div", { className: "sheet-title-block" }, [el("div", { className: "sheet-title", text: "Loading item…" })]),
      [el("div", { className: "provider-detail", text: "Decrypting from your local vault…" })],
      null,
    );
  }
  const item = selectedDetail;
  const isLogin = item.kind === "login";
  const isCard = item.kind === "card";
  const detailRows = [];
  if (isLogin && item.username) {
    detailRows.push(
      el("div", { className: "detail-row" }, [
        el("div", { className: "detail-meta" }, [
          el("div", { className: "detail-label", text: "Username" }),
          el("div", { className: "detail-value", text: item.username }),
        ]),
        button("Copy", () => copyField(item.id, "username", "Username"), "", { icon: "copy" }),
      ]),
    );
  }
  if (isLogin) {
    detailRows.push(
      el("div", { className: "detail-row" }, [
        el("div", { className: "detail-meta" }, [
          el("div", { className: "detail-label", text: "Password" }),
          el("div", { className: "detail-value mono", text: "••••••••••••" }),
        ]),
        button("Copy", () => copyField(item.id, "password", "Password"), "", { icon: "copy" }),
      ]),
    );
  }
  if (isLogin && item.hasTotp) {
    detailRows.push(
      el("div", { className: "detail-row" }, [
        el("div", { className: "detail-meta" }, [
          el("div", { className: "detail-label", text: "Verification Code" }),
          el("div", { className: "detail-value mono", text: "6-digit TOTP" }),
        ]),
        button("Copy Code", () => copyField(item.id, "totp", "Verification code"), "", { icon: "copy" }),
      ]),
    );
  }
  if (isLogin && item.urls && item.urls.length > 0) {
    detailRows.push(
      el("div", { className: "detail-row" }, [
        el("div", { className: "detail-meta" }, [
          el("div", { className: "detail-label", text: item.urls.length === 1 ? "Website" : "Websites" }),
          el("div", { className: "detail-value mono", text: item.urls.join(", ") }),
        ]),
      ]),
    );
  }
  if (isCard) {
    detailRows.push(
      el("div", { className: "detail-row" }, [
        el("div", { className: "detail-meta" }, [
          el("div", { className: "detail-label", text: "Card Number" }),
          el("div", { className: "detail-value mono", text: "•••• •••• ••••" }),
        ]),
        button("Copy", () => copyField(item.id, "number", "Card number"), "", { icon: "copy" }),
      ]),
      el("div", { className: "detail-row" }, [
        el("div", { className: "detail-meta" }, [
          el("div", { className: "detail-label", text: "Security Code" }),
          el("div", { className: "detail-value mono", text: "•••" }),
        ]),
        button("Copy", () => copyField(item.id, "code", "Security code"), "", { icon: "copy" }),
      ]),
    );
  }

  const confirming = confirmDeleteId === item.id;
  return sheetShell(
    `detail-${item.id}`,
    el("div", { className: "sheet-title-row" }, [
      renderAvatar(item, true),
      el("div", { className: "sheet-title-block" }, [
        el("div", { className: "sheet-title", text: item.title }),
        el("div", {
          className: "sheet-subtitle",
          text: isLogin && item.urls && item.urls[0] ? item.urls[0].replace(/^https?:\/\//, "") : item.kind,
        }),
      ]),
    ]),
    [
      isLogin
        ? button(
            "Fill Login",
            () => {
              callUi("fill", { itemId: item.id });
              flashToast("Filling login…", "muted");
              closeSheets();
            },
            "primary",
            { full: true, icon: "key" },
          )
        : null,
      detailRows.length > 0 ? el("div", { className: "detail-list" }, detailRows) : null,
    ],
    el("div", { className: "sheet-footer" }, [
      button(
        confirming ? "Confirm Delete" : "Delete",
        async () => {
          if (!confirming) {
            confirmDeleteId = item.id;
            render();
            return;
          }
          const id = item.id;
          closeSheets();
          await callUi("remove", { itemId: id });
          flashToast("Item deleted", "muted");
        },
        "danger",
        { icon: "trash" },
      ),
      isLogin && item.draft
        ? button(
            "Edit",
            () => {
              draft = { ...item.draft };
              showDraftPassword = false;
              confirmDeleteId = null;
              render();
            },
            "",
            { icon: "edit" },
          )
        : el("span"),
    ]),
  );
}

function renderEditorSheet() {
  const save = async (event) => {
    event.preventDefault();
    const current = draft;
    const reply = await callUi("save", current);
    if (reply && reply.savedId) {
      draft = null;
      showDraftPassword = false;
      selectedId = reply.savedId;
      selectedDetail = null;
      const detail = await callUi("item", { id: reply.savedId });
      if (detail && detail.ok && detail.item) selectedDetail = detail.item;
      flashToast(current.id ? "Login updated" : "Login saved", "success");
      render();
    }
  };
  const textField = (key, label, placeholder, opts = {}) =>
    el("div", { className: "field-group" }, [
      el("label", { className: "field-label", text: label }),
      el("input", {
        className: opts.mono ? "input mono" : "input",
        type: opts.type || "text",
        placeholder,
        fieldId: `draft-${key}`,
        value: draft[key] || "",
        onInput: (event) => {
          draft = { ...draft, [key]: event.target.value };
        },
      }),
    ]);

  const formId = "cloud-vault-editor-form";
  return sheetShell(
    draft.id ? `edit-${draft.id}` : "edit-new",
    el("div", { className: "sheet-title-block" }, [
      el("div", { className: "sheet-title", text: draft.id ? "Edit Login" : "New Login" }),
      el("div", { className: "sheet-subtitle", text: "Encrypted locally before syncing" }),
    ]),
    [
      el("form", { id: formId, className: "provider-form", onSubmit: save }, [
        textField("title", "Title", "GitHub"),
        textField("url", "Website", "https://github.com", { type: "url" }),
        textField("username", "Username or email", "you@example.com"),
        el("div", { className: "field-group" }, [
          el("label", { className: "field-label", text: "Password" }),
          el("div", { className: "input-row" }, [
            el("input", {
              className: "input mono",
              type: showDraftPassword ? "text" : "password",
              placeholder: "Password",
              fieldId: "draft-password",
              value: draft.password || "",
              onInput: (event) => {
                draft = { ...draft, password: event.target.value };
              },
            }),
            el(
              "button",
              {
                type: "button",
                className: "icon-btn",
                title: showDraftPassword ? "Hide password" : "Show password",
                "aria-label": showDraftPassword ? "Hide password" : "Show password",
                onClick: () => {
                  showDraftPassword = !showDraftPassword;
                  render();
                },
              },
              [icon(showDraftPassword ? "eyeOff" : "eye")],
            ),
            button("Generate", async () => {
              const reply = await callUi("generate");
              if (reply && reply.ok && typeof reply.password === "string" && draft) {
                draft = { ...draft, password: reply.password };
                showDraftPassword = true;
                render();
              }
            }),
          ]),
        ]),
        textField("totp", "Verification code (optional)", "otpauth:// or secret key", { mono: true }),
      ]),
    ],
    el("div", { className: "sheet-footer" }, [
      button("Cancel", closeSheets),
      el("button", { type: "submit", form: formId, className: "btn btn-primary", text: "Save Login" }),
    ]),
  );
}

function renderProviderCardItem(provider) {
  const isOpen = expandedProvider === provider.key;
  const cx = snapshot?.credentialExchange;
  const cxSupported = Boolean(cx?.supported);
  const statusText = provider.connected
    ? "Connected"
    : provider.key === "apple-passwords"
      ? cxSupported
        ? "Native"
        : "CSV"
      : provider.installed
        ? "Ready"
        : "Not Installed";
  const pillCls = provider.connected
    ? "status-pill status-pill-connected"
    : provider.key === "apple-passwords" && cxSupported
      ? "status-pill status-pill-accent"
      : !provider.installed && provider.key !== "apple-passwords"
        ? "status-pill status-pill-warning"
        : "status-pill";
  const detailParts = [];
  if (provider.account) detailParts.push(provider.account);
  if (provider.itemCount !== null && (provider.connected || provider.itemCount > 0)) {
    detailParts.push(`${provider.itemCount} item${provider.itemCount === 1 ? "" : "s"}`);
  }
  if (provider.key === "apple-passwords" && cx?.lastResult?.summaryText) {
    detailParts.push(cx.lastResult.summaryText);
  } else if (provider.lastError) detailParts.push(provider.lastError);
  else if (provider.warning) detailParts.push(provider.warning);
  else if (provider.detail) detailParts.push(provider.detail);
  else if (provider.key === "apple-passwords") detailParts.push(provider.watchedPath || "Export directly from Passwords or import CSV");
  else if (!provider.installed) detailParts.push("Install the CLI to connect");
  else if (!provider.connected) detailParts.push("Connect to import and keep logins in sync");

  const body = [
    el("div", { className: "provider-head" }, [
      el("div", { className: "provider-meta" }, [
        el("div", { className: "provider-name-row" }, [
          el("span", { className: "provider-name", text: provider.name }),
          el("span", { className: pillCls, text: statusText }),
        ]),
        el("div", { className: "provider-detail", text: detailParts.join(" · ") }),
      ]),
      provider.key !== "apple-passwords" && !provider.connected
        ? button(isOpen ? "Hide" : "Connect", () => {
            expandedProvider = isOpen ? null : provider.key;
            render();
          }, isOpen ? "quiet" : "")
        : null,
    ]),
  ];

  if (provider.key === "apple-passwords") {
    const fileInput = el("input", {
      className: "hidden-file-input",
      type: "file",
      accept: ".csv,text/csv",
      onChange: (event) => {
        const file = event.target.files && event.target.files[0];
        event.target.value = "";
        importCsvFile(file);
      },
    });
    const state = providerForms["apple-passwords"];
    const maxItemsLabel = (cx?.maxItems || 2000).toLocaleString("en-US");
    const maxMiB = Math.max(1, Math.round((cx?.maxBytes || 4 * 1024 * 1024) / (1024 * 1024)));
    body.push(
      el("div", { className: "exchange-callout" }, [
        el("div", { className: "exchange-callout-title", text: "File → Export All Items to App → Ardia Vault" }),
        el("div", {
          className: "exchange-callout-body",
          text: `macOS 26+: imports up to ${maxItemsLabel} items (${maxMiB} MiB) including logins, verification codes, cards, addresses, and notes. On older macOS, use CSV below.`,
        }),
      ]),
      fileInput,
      el("div", { className: "actions" }, [
        button("Import CSV", () => fileInput.click(), "primary", { icon: "upload" }),
        button("Export CSV", exportCsvFile, "", { icon: "download" }),
        button("Open Passwords", () => callUi("providers.openApplePasswords"), "", { icon: "external" }),
        button(state.watchOpen || provider.connected ? "Hide Watch" : "Watch CSV…", () => {
          state.watchOpen = !state.watchOpen;
          render();
        }, "quiet"),
      ]),
    );
    if (state.watchOpen || provider.connected) {
      const watchPath = state.csvPath || provider.watchedPath || "";
      body.push(
        el("div", { className: "provider-form" }, [
          el("div", { className: "field-group" }, [
            el("label", { className: "field-label", text: "Watched CSV path (optional ongoing sync)" }),
            el("input", {
              className: "input mono",
              type: "text",
              placeholder: "~/Documents/Passwords.csv",
              fieldId: "sp-apple-csv",
              value: watchPath,
              onInput: (event) => {
                state.csvPath = event.target.value;
              },
            }),
          ]),
          el("div", { className: "actions" }, [
            button(
              provider.connected ? "Update Watch" : "Watch & Sync",
              async () => {
                const csvPath = (state.csvPath || provider.watchedPath || "").trim();
                const reply = await callUi("providers.connect", { id: provider.id, csvPath });
                if (reply && reply.ok) flashToast("Apple Passwords watch saved", "success");
              },
              "primary",
            ),
            provider.connected
              ? button("Sync Now", async () => {
                  const reply = await callUi("providers.sync", { id: provider.id, interactive: true });
                  if (reply && reply.ok) flashToast("Apple Passwords synced", "success");
                })
              : null,
            provider.connected
              ? button(
                  "Disconnect",
                  async () => {
                    const reply = await callUi("providers.disconnect", { id: provider.id });
                    if (reply && reply.ok) flashToast("Stopped watching CSV", "muted");
                  },
                  "danger",
                )
              : null,
          ]),
        ]),
      );
    }
    return el("div", { className: "provider-item" }, body);
  }

  if (provider.connected) {
    body.push(
      toggleSwitch(
        provider.autoPush,
        async (nextValue) => {
          const reply = await callUi("providers.connect", {
            id: provider.id,
            account: provider.account || undefined,
            server: provider.server || undefined,
            autoPush: nextValue,
          });
          if (reply && reply.ok) flashToast(nextValue ? "Auto-push enabled" : "Auto-push disabled", "muted");
        },
        `Auto-push edits to ${provider.name}`,
      ),
      el("div", { className: "actions" }, [
        button(
          "Sync Now",
          async () => {
            const reply = await callUi("providers.sync", { id: provider.id, interactive: true });
            if (reply && reply.ok) flashToast(`${provider.name} synced`, "success");
          },
          "primary",
          { icon: "sync" },
        ),
        button(
          "Disconnect",
          async () => {
            const reply = await callUi("providers.disconnect", { id: provider.id });
            if (reply && reply.ok) flashToast(`Disconnected ${provider.name}`, "muted");
          },
          "danger",
        ),
      ]),
    );
    return el("div", { className: "provider-item" }, body);
  }

  if (!isOpen) return el("div", { className: "provider-item" }, body);

  if (provider.key === "1password") {
    const form = providerForms["1password"];
    body.push(
      el(
        "form",
        {
          className: "provider-form",
          onSubmit: async (event) => {
            event.preventDefault();
            const reply = await callUi("providers.connect", {
              id: provider.id,
              account: form.account.trim() || undefined,
              autoPush: form.autoPush,
            });
            if (reply && reply.ok) {
              expandedProvider = null;
              flashToast("1Password connected", "success");
            }
          },
        },
        [
          el("div", { className: "field-group" }, [
            el("label", { className: "field-label", text: "Account shorthand (optional)" }),
            el("input", {
              className: "input",
              type: "text",
              placeholder: "my.1password.com",
              fieldId: "sp-op-account",
              value: form.account,
              onInput: (event) => {
                form.account = event.target.value;
              },
            }),
          ]),
          toggleSwitch(form.autoPush, (val) => {
            form.autoPush = val;
            render();
          }, "Auto-push new or edited logins"),
          el("div", { className: "actions" }, [
            button("Connect 1Password", null, "primary", { type: "submit" }),
          ]),
        ],
      ),
    );
  } else if (provider.key === "bitwarden") {
    const form = providerForms.bitwarden;
    const resolvedServer = form.serverPreset === "custom" ? form.customServer.trim() : BW_SERVERS[form.serverPreset];
    body.push(
      el(
        "form",
        {
          className: "provider-form",
          onSubmit: async (event) => {
            event.preventDefault();
            const payload =
              form.method === "apiKey"
                ? {
                    id: provider.id,
                    method: "apiKey",
                    server: resolvedServer,
                    clientId: form.clientId.trim(),
                    clientSecret: form.clientSecret,
                    masterPassword: form.masterPassword,
                    autoPush: form.autoPush,
                  }
                : {
                    id: provider.id,
                    method: "password",
                    server: resolvedServer,
                    email: form.email.trim(),
                    masterPassword: form.masterPassword,
                    twoStepMethod: form.twoStepMethod || undefined,
                    code: form.code.trim() || undefined,
                    autoPush: form.autoPush,
                  };
            const reply = await callUi("providers.connect", payload);
            if (reply && reply.ok) {
              form.masterPassword = "";
              form.code = "";
              form.clientSecret = "";
              expandedProvider = null;
              flashToast("Bitwarden connected", "success");
            }
          },
        },
        [
          el("div", { className: "segmented segmented-full" }, [
            el("button", {
              type: "button",
              className: form.method === "password" ? "segmented-btn active" : "segmented-btn",
              text: "Password",
              onClick: () => {
                form.method = "password";
                render();
              },
            }),
            el("button", {
              type: "button",
              className: form.method === "apiKey" ? "segmented-btn active" : "segmented-btn",
              text: "API Key",
              onClick: () => {
                form.method = "apiKey";
                render();
              },
            }),
          ]),
          el("div", { className: "field-group" }, [
            el("label", { className: "field-label", text: "Server" }),
            el(
              "select",
              {
                className: "select",
                fieldId: "sp-bw-server",
                value: form.serverPreset,
                onChange: (event) => {
                  form.serverPreset = event.target.value;
                  render();
                },
              },
              [
                el("option", { value: "us", text: "US (vault.bitwarden.com)" }),
                el("option", { value: "eu", text: "EU (vault.bitwarden.eu)" }),
                el("option", { value: "custom", text: "Custom server" }),
              ],
            ),
          ]),
          form.serverPreset === "custom"
            ? el("input", {
                className: "input",
                type: "url",
                placeholder: "https://vault.example.com",
                fieldId: "sp-bw-custom",
                value: form.customServer,
                onInput: (event) => {
                  form.customServer = event.target.value;
                },
              })
            : null,
          form.method === "password"
            ? el("input", {
                className: "input",
                type: "email",
                placeholder: "Bitwarden email",
                fieldId: "sp-bw-email",
                value: form.email,
                onInput: (event) => {
                  form.email = event.target.value;
                },
              })
            : el("input", {
                className: "input mono",
                type: "text",
                placeholder: "Client ID (user.…)",
                fieldId: "sp-bw-cid",
                value: form.clientId,
                onInput: (event) => {
                  form.clientId = event.target.value;
                },
              }),
          form.method === "apiKey"
            ? el("input", {
                className: "input mono",
                type: "password",
                placeholder: "Client Secret",
                fieldId: "sp-bw-csec",
                value: form.clientSecret,
                onInput: (event) => {
                  form.clientSecret = event.target.value;
                },
              })
            : null,
          el("input", {
            className: "input mono",
            type: "password",
            placeholder: "Master password",
            fieldId: "sp-bw-pass",
            value: form.masterPassword,
            onInput: (event) => {
              form.masterPassword = event.target.value;
            },
          }),
          form.method === "password"
            ? el("div", { className: "field-grid" }, [
                el(
                  "select",
                  {
                    className: "select",
                    fieldId: "sp-bw-2fa-method",
                    value: form.twoStepMethod,
                    onChange: (event) => {
                      form.twoStepMethod = event.target.value;
                    },
                  },
                  [
                    el("option", { value: "", text: "No 2FA" }),
                    el("option", { value: "0", text: "Authenticator" }),
                    el("option", { value: "1", text: "Email" }),
                    el("option", { value: "3", text: "YubiKey" }),
                  ],
                ),
                el("input", {
                  className: "input mono",
                  type: "text",
                  placeholder: "2FA code (optional)",
                  fieldId: "sp-bw-2fa-code",
                  value: form.code,
                  onInput: (event) => {
                    form.code = event.target.value;
                  },
                }),
              ])
            : null,
          toggleSwitch(form.autoPush, (val) => {
            form.autoPush = val;
            render();
          }, "Auto-push new or edited logins"),
          el("div", { className: "actions" }, [
            button("Connect Bitwarden", null, "primary", { type: "submit" }),
          ]),
        ],
      ),
    );
  } else if (provider.key === "protonpass") {
    const form = providerForms.protonpass;
    body.push(
      el(
        "form",
        {
          className: "provider-form",
          onSubmit: async (event) => {
            event.preventDefault();
            const reply = await callUi("providers.connect", {
              id: provider.id,
              method: form.method,
              token: form.method === "token" ? form.token.trim() : undefined,
              extraPassword: form.extraPassword || undefined,
              autoPush: form.autoPush,
            });
            if (reply && reply.ok) {
              form.token = "";
              form.extraPassword = "";
              expandedProvider = null;
              flashToast("Proton Pass connected", "success");
            }
          },
        },
        [
          el("div", { className: "segmented segmented-full" }, [
            el("button", {
              type: "button",
              className: form.method === "browser" ? "segmented-btn active" : "segmented-btn",
              text: "Browser Login",
              onClick: () => {
                form.method = "browser";
                render();
              },
            }),
            el("button", {
              type: "button",
              className: form.method === "token" ? "segmented-btn active" : "segmented-btn",
              text: "Access Token",
              onClick: () => {
                form.method = "token";
                render();
              },
            }),
          ]),
          form.method === "token"
            ? el("input", {
                className: "input mono",
                type: "password",
                placeholder: "Personal Access Token",
                fieldId: "sp-proton-token",
                value: form.token,
                onInput: (event) => {
                  form.token = event.target.value;
                },
              })
            : el("div", { className: "provider-hint", text: "Opens Proton Pass authentication in your browser." }),
          el("input", {
            className: "input mono",
            type: "password",
            placeholder: "Extra password (optional)",
            fieldId: "sp-proton-extra",
            value: form.extraPassword,
            onInput: (event) => {
              form.extraPassword = event.target.value;
            },
          }),
          toggleSwitch(form.autoPush, (val) => {
            form.autoPush = val;
            render();
          }, "Auto-push new or edited logins"),
          el("div", { className: "actions" }, [
            button("Connect Proton Pass", null, "primary", { type: "submit" }),
          ]),
        ],
      ),
    );
  }

  return el("div", { className: "provider-item" }, body);
}

function renderProvidersSheet() {
  const providers = normalizedProviders();
  return sheetShell(
    "providers-sheet",
    el("div", { className: "sheet-title-block" }, [
      el("div", { className: "sheet-title", text: "Import & Managers" }),
      el("div", { className: "sheet-subtitle", text: "Connect password managers or import CSV" }),
    ]),
    [el("div", { className: "provider-card" }, providers.map(renderProviderCardItem))],
    el("div", { className: "sheet-footer" }, [
      button("All Settings…", openExtensionOptions, "quiet", { icon: "sliders" }),
      button("Done", closeSheets, "primary"),
    ]),
  );
}

function computeToast() {
  const view = snapshot?.view;
  if (localError) return { key: `err:${localError}`, tone: "danger", text: localError, dismissible: true };
  if (view?.error && !(view.phase === "signedOut" && view.error === VERIFY_EMAIL)) {
    return { key: `verr:${view.error}`, tone: "danger", text: view.error, dismissible: true };
  }
  if (view && view.damaged > 0) {
    const text = `${view.damaged} item${view.damaged === 1 ? "" : "s"} failed integrity check`;
    return { key: `dmg:${view.damaged}`, tone: "danger", text, dismissible: true };
  }
  if (localToast) return { key: `local:${localToast.text}`, tone: localToast.tone, text: localToast.text, dismissible: true };
  if (view?.notice) return { key: `notice:${view.notice}`, tone: "success", text: view.notice, dismissible: true };
  if (view?.busy) return { key: `busy:${view.busy}`, tone: "busy", text: `${view.busy}…`, dismissible: false };
  if (snapshot && !snapshot.companionReady) {
    return { key: "connecting", tone: "busy", text: "Connecting to Cloud Vault…", dismissible: false };
  }
  return null;
}

function renderToast(hasDock) {
  const toast = computeToast();
  if (!toast || toast.key === dismissedBannerKey) {
    lastRenderedToastKey = null;
    return null;
  }
  const animate = toast.key !== lastRenderedToastKey;
  lastRenderedToastKey = toast.key;
  const iconNode =
    toast.tone === "danger"
      ? icon("alert", "toast-icon toast-icon-danger")
      : toast.tone === "success"
        ? icon("check", "toast-icon toast-icon-success")
        : toast.tone === "busy"
          ? icon("sync", "toast-icon toast-icon-muted spin")
          : icon("key", "toast-icon toast-icon-muted");
  return el("div", { className: hasDock ? "toast-wrap" : "toast-wrap toast-wrap-low", role: "status", "aria-live": "polite" }, [
    el("div", { className: animate ? "toast glass toast-animate" : "toast glass" }, [
      iconNode,
      el("span", { className: "toast-text", text: toast.text }),
      toast.dismissible
        ? el(
            "button",
            {
              type: "button",
              className: "toast-dismiss",
              "aria-label": "Dismiss",
              onClick: () => {
                localError = null;
                localToast = null;
                dismissedBannerKey = toast.key;
                render();
              },
            },
            [icon("close", "btn-svg")],
          )
        : null,
    ]),
  ]);
}

function renderUnlocked() {
  const forSiteSet = new Set(snapshot.forSite || []);
  const items = snapshot.items || [];
  const siteItems = !query ? items.filter((item) => forSiteSet.has(item.id)) : [];
  const otherItems = !query ? items.filter((item) => !forSiteSet.has(item.id)) : items;

  const searchBar = el("div", { className: "utility-bar" }, [
    el("div", { className: "search-box" }, [
      icon("search", "search-icon"),
      el("input", {
        className: "search-input",
        type: "search",
        placeholder: "Search logins, cards and notes",
        fieldId: "vault-search",
        value: query,
        onInput: (event) => {
          query = event.target.value;
          refreshState().catch(() => {});
        },
      }),
      query
        ? el(
            "button",
            {
              type: "button",
              className: "search-clear",
              "aria-label": "Clear search",
              onClick: () => {
                query = "";
                refreshState().catch(() => {});
              },
            },
            [icon("close", "btn-svg")],
          )
        : null,
    ]),
  ]);

  let mainContent;
  if (items.length === 0) {
    mainContent = renderEmptyVault();
  } else {
    const sections = [];
    if (siteItems.length > 0 && snapshot.activeHost) {
      sections.push(renderGroupSection(`For ${snapshot.activeHost}`, siteItems, () => true));
      if (otherItems.length > 0) {
        sections.push(renderGroupSection("All items", otherItems, (item) => forSiteSet.has(item.id)));
      }
    } else {
      sections.push(renderGroupSection(query ? "Results" : "All items", otherItems, (item) => forSiteSet.has(item.id)));
    }
    const meta = [snapshot.syncText || null, `${items.length} item${items.length === 1 ? "" : "s"}`].filter(Boolean).join(" · ");
    if (meta) sections.push(el("div", { className: "vault-footnote", text: meta }));
    mainContent = el("div", { className: "list-scroll" }, sections);
  }

  let sheetNode = null;
  if (draft) sheetNode = renderEditorSheet();
  else if (providersOpen) sheetNode = renderProvidersSheet();
  else if (selectedId) sheetNode = renderDetailSheet();
  else lastRenderedSheetKey = null;

  return [
    searchBar,
    snapshot.view.sessionExpired ? renderReauthBanner() : null,
    renderCredentialExchangeBanner("unlocked", false),
    renderCaptures(),
    mainContent,
    items.length > 0 ? el("div", { className: "scroll-edge-mask", "aria-hidden": "true" }) : null,
    renderDock(),
    renderToast(true),
    sheetNode,
  ];
}

function captureFocus() {
  const active = document.activeElement;
  if (!active || !active.dataset || !active.dataset.fieldId) return null;
  return {
    fieldId: active.dataset.fieldId,
    start: typeof active.selectionStart === "number" ? active.selectionStart : null,
    end: typeof active.selectionEnd === "number" ? active.selectionEnd : null,
  };
}

function restoreFocus(saved) {
  if (!saved) return;
  const match = root.querySelector(`[data-field-id="${CSS.escape(saved.fieldId)}"]`);
  if (!match) return;
  match.focus({ preventScroll: true });
  if (saved.start !== null && saved.end !== null && typeof match.setSelectionRange === "function") {
    try {
      match.setSelectionRange(saved.start, saved.end);
    } catch {}
  }
}

function render() {
  const savedFocus = captureFocus();
  root.replaceChildren();

  if (!snapshot) {
    lastRenderedSheetKey = null;
    if (showConnecting) {
      root.appendChild(
        el("div", { className: "empty-state" }, [
          el("div", { className: "empty-icon-tile" }, [icon("sync", "btn-svg spin")]),
          el("div", { className: "empty-title", text: "Connecting to Cloud Vault…" }),
        ]),
      );
    }
    const toast = renderToast(false);
    if (toast) root.appendChild(toast);
    return;
  }

  const phase = snapshot.view.phase;
  if (phase === "signedOut") {
    lastRenderedSheetKey = null;
    const cxBanner = renderCredentialExchangeBanner("signedOut", true);
    if (cxBanner) root.appendChild(cxBanner);
    root.appendChild(renderSignedOut());
    const toast = renderToast(false);
    if (toast) root.appendChild(toast);
  } else if (phase === "locked") {
    lastRenderedSheetKey = null;
    const cxBanner = renderCredentialExchangeBanner("locked", true);
    if (cxBanner) root.appendChild(cxBanner);
    root.appendChild(renderLocked());
    const toast = renderToast(false);
    if (toast) root.appendChild(toast);
  } else {
    for (const node of renderUnlocked()) {
      if (node) root.appendChild(node);
    }
  }

  restoreFocus(savedFocus);
}

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    if (closeSheets()) {
      event.preventDefault();
      return;
    }
    if (query) {
      query = "";
      refreshState().catch(() => {});
    }
  } else if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
    const search = root.querySelector('[data-field-id="vault-search"]');
    if (search) {
      event.preventDefault();
      search.focus();
      search.select();
    }
  }
});

function connectPort() {
  try {
    port = chrome.runtime.connect({ name: "cloud-vault-ui" });
    port.onMessage.addListener((message) => {
      if (message && message.type === "state" && message.payload && message.payload.view) {
        if (query) {
          if (message.payload.theme) applyTheme(message.payload.theme);
          refreshState().catch(() => {});
        } else {
          applySnapshot(message.payload);
        }
      }
    });
    port.onDisconnect.addListener(() => {
      port = null;
      setTimeout(connectPort, 1000);
    });
  } catch {}
}

hydrateFromCache();
connectPort();
refreshState().catch(() => {});
