const root = document.getElementById("root");
const SVG_NS = "http://www.w3.org/2000/svg";
const PANEL_CACHE_KEY = "ardia.cloudVault.panelCache.v1";
const CONNECT_DEFER_MS = 220;
const VERIFY_EMAIL =
  "verify your email address with the link in your inbox, then sign in again to finish setting up your vault";
const IDLE_CHOICES = [5, 15, 30, 60];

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
let serverValue = "";
let emailValue = "";
let passwordValue = "";
let showPassword = false;
let serverEdited = false;
let emailEdited = false;
let devices = null;
let expandedProvider = null;
let localError = null;
let localToast = null;
let localToastTimer = null;
let dismissedToastKey = null;
let lastThemeRevision = null;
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
  if (name === "sync") {
    add("path", { d: "M13.5 8a5.5 5.5 0 0 1-9.6 3.6" });
    add("path", { d: "M2.5 8a5.5 5.5 0 0 1 9.6-3.6" });
    add("polyline", { points: "12.5 2.5 12.5 5.2 9.8 5.2" });
    add("polyline", { points: "3.5 13.5 3.5 10.8 6.2 10.8" });
  } else if (name === "lock") {
    add("rect", { x: 3.25, y: 7.25, width: 9.5, height: 6.5, rx: 1.8 });
    add("path", { d: "M5.5 7.25V5.25a2.5 2.5 0 0 1 5 0v2" });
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
  } else if (name === "upload") {
    add("path", { d: "M8 10.5V3M5 5.8L8 2.8l3 3M2.8 11.2v1.3A1.2 1.2 0 0 0 4 13.7h8a1.2 1.2 0 0 0 1.2-1.2v-1.3" });
  } else if (name === "download") {
    add("path", { d: "M8 2.8v7.7M5 7.7L8 10.7l3-3M2.8 11.2v1.3A1.2 1.2 0 0 0 4 13.7h8a1.2 1.2 0 0 0 1.2-1.2v-1.3" });
  } else if (name === "external") {
    add("path", { d: "M9.2 2.8h4v4M13.2 2.8L7.4 8.6M11.5 9.2v2.8a1.2 1.2 0 0 1-1.2 1.2H4a1.2 1.2 0 0 1-1.2-1.2V5.7A1.2 1.2 0 0 1 4 4.5h2.8" });
  } else if (name === "key") {
    add("circle", { cx: 5.5, cy: 8.5, r: 2.8 });
    add("path", { d: "M8.2 7.5L13.5 2.5M11.3 4.6l1.7 1.7M9.7 6.1l1.4 1.4" });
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
  dismissedToastKey = null;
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
    };
  });
}

function hydrateCachedTheme() {
  try {
    const raw = localStorage.getItem(PANEL_CACHE_KEY);
    if (!raw) return;
    const parsed = JSON.parse(raw);
    if (parsed && typeof parsed === "object" && parsed.theme) {
      applyTheme(parsed.theme);
    }
  } catch {}
}

function wipePanelCacheKeepTheme(themeOverride) {
  try {
    const raw = localStorage.getItem(PANEL_CACHE_KEY);
    const parsed = raw ? JSON.parse(raw) : null;
    const source = themeOverride || snapshot?.theme || parsed?.theme;
    if (source && typeof source === "object") {
      const tokens = {};
      if (source.tokens && typeof source.tokens === "object") {
        for (const tokenKey of Object.keys(TOKEN_VARS)) {
          const val = source.tokens[tokenKey];
          if (typeof val === "string" && val.trim()) tokens[tokenKey] = val.trim();
        }
      }
      localStorage.setItem(
        PANEL_CACHE_KEY,
        JSON.stringify({
          version: 1,
          theme: { dark: Boolean(source.dark), tokens, revision: typeof source.revision === "number" ? source.revision : 0 },
        }),
      );
    } else {
      localStorage.removeItem(PANEL_CACHE_KEY);
    }
  } catch {}
}

function applySnapshot(next) {
  if (connectingTimer) {
    clearTimeout(connectingTimer);
    connectingTimer = null;
  }
  showConnecting = false;
  snapshot = next;
  if (next.theme) applyTheme(next.theme);
  if (next.providers) providersCache = next.providers;
  if (!serverEdited) serverValue = next.view.server || "";
  if (!emailEdited) emailValue = next.view.email || "";
  if (next.view.phase !== "unlocked") {
    devices = null;
    wipePanelCacheKeepTheme(next.theme);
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
      if (Array.isArray(reply.devices)) devices = reply.devices;
      applySnapshot(reply);
    } else if (reply && reply.ok === false && reply.reason) {
      localError = reply.reason;
      dismissedToastKey = null;
      render();
    }
    return reply;
  } catch {
    localError = "Cloud Vault isn't available right now.";
    dismissedToastKey = null;
    render();
    return null;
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
      await callUi("state");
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

function renderSignInSection() {
  const submit = async (create) => {
    const password = passwordValue;
    passwordValue = "";
    await callUi(create ? "signUp" : "signIn", { server: serverValue, email: emailValue, password });
  };
  const unverified = snapshot?.view?.error === VERIFY_EMAIL;
  return el("div", { className: "section-block" }, [
    el("div", { className: "section-header" }, [el("div", { className: "section-label", text: "Account" })]),
    el(
      "form",
      {
        className: "group-card options-form",
        onSubmit: (event) => {
          event.preventDefault();
          submit(false);
        },
      },
      [
        el("div", { className: "setting-meta" }, [
          el("div", { className: "setting-title", text: "Sign in or create your vault" }),
          el("div", {
            className: "setting-desc",
            text: "Your master password never leaves this Mac. The sync server only stores ciphertext.",
          }),
        ]),
        el("div", { className: "field-group" }, [
          el("label", { className: "field-label", text: "Sync Server" }),
          el("input", {
            className: "input",
            type: "url",
            placeholder: "https://ardia.dev",
            fieldId: "opt-server",
            value: serverValue,
            onInput: (event) => {
              serverValue = event.target.value;
              serverEdited = true;
            },
          }),
        ]),
        el("div", { className: "field-group" }, [
          el("label", { className: "field-label", text: "Email" }),
          el("input", {
            className: "input",
            type: "email",
            placeholder: "you@example.com",
            fieldId: "opt-email",
            value: emailValue,
            onInput: (event) => {
              emailValue = event.target.value;
              emailEdited = true;
            },
          }),
        ]),
        el("div", { className: "field-group" }, [
          el("label", { className: "field-label", text: "Master Password" }),
          el("div", { className: "input-row" }, [
            el("input", {
              className: "input mono",
              type: showPassword ? "text" : "password",
              placeholder: "Master password",
              autocomplete: "current-password",
              fieldId: "opt-password",
              value: passwordValue,
              onInput: (event) => {
                passwordValue = event.target.value;
              },
            }),
            el(
              "button",
              {
                type: "button",
                className: "icon-btn",
                title: showPassword ? "Hide password" : "Show password",
                "aria-label": showPassword ? "Hide password" : "Show password",
                onClick: () => {
                  showPassword = !showPassword;
                  render();
                },
              },
              [icon(showPassword ? "eyeOff" : "eye")],
            ),
          ]),
        ]),
        el("div", { className: "actions" }, [
          button("Sign In", null, "primary", { type: "submit" }),
          button("Create Vault", () => submit(true)),
          unverified
            ? button("Resend Verification Email", () => callUi("resendVerification", { email: emailValue }))
            : null,
        ]),
      ],
    ),
  ]);
}

function renderAccountSection() {
  const view = snapshot.view;
  const locked = view.phase === "locked";
  const unlock = async (event) => {
    event.preventDefault();
    const password = passwordValue;
    passwordValue = "";
    await callUi(view.sessionExpired ? "reauthenticate" : "unlock", { password });
  };

  const rows = [
    el("div", { className: "setting-row" }, [
      el("div", { className: "setting-meta" }, [
        el("div", { className: "setting-title", text: view.email || "Signed in" }),
        el("div", {
          className: "setting-desc",
          text: `${view.server} · ${locked ? "Locked" : snapshot.syncText || "Unlocked"}`,
        }),
      ]),
      el("span", {
        className: locked ? "status-pill status-pill-warning" : "status-pill status-pill-connected",
        text: locked ? "Locked" : "Unlocked",
      }),
    ]),
  ];

  if (locked || view.sessionExpired) {
    rows.push(
      el("form", { className: "options-form", onSubmit: unlock }, [
        view.sessionExpired
          ? el("div", { className: "banner-copy banner-copy-danger", text: "Session expired — enter your master password to resume sync." })
          : null,
        el("div", { className: "input-row" }, [
          el("input", {
            className: "input mono",
            type: "password",
            placeholder: "Master password",
            autocomplete: "current-password",
            fieldId: "opt-unlock-pass",
            value: passwordValue,
            onInput: (event) => {
              passwordValue = event.target.value;
            },
          }),
          button(view.sessionExpired ? "Sign In Again" : "Unlock", null, "primary", { type: "submit" }),
          button("Sign Out", () => callUi("signOut"), "danger"),
        ]),
      ]),
    );
  } else {
    rows.push(
      el("div", { className: "setting-row" }, [
        el("div", { className: "actions" }, [
          button(
            "Sync Now",
            async () => {
              const reply = await callUi("sync");
              if (reply && reply.ok && !reply.view?.error) flashToast("Vault synced", "success");
            },
            "",
            { icon: "sync" },
          ),
          button("Lock", () => callUi("lock"), "", { icon: "lock" }),
          button("Devices", () => callUi("devices")),
        ]),
        button("Sign Out", () => callUi("signOut"), "danger"),
      ]),
    );
  }

  if (devices && !locked) {
    if (devices.length === 0) {
      rows.push(
        el("div", { className: "setting-row" }, [
          el("div", { className: "setting-desc", text: "No active sessions found." }),
        ]),
      );
    } else {
      for (const device of devices) {
        rows.push(
          el("div", { className: "device-item" }, [
            el("div", { className: "row-main" }, [
              el("div", { className: "row-title", text: device.userAgent || "Ardia browser" }),
              el("div", { className: "row-sub", text: device.current ? "This device" : device.ipAddress || "Active session" }),
            ]),
            device.current
              ? el("span", { className: "status-pill status-pill-connected", text: "Current" })
              : button("Revoke", () => callUi("revokeDevice", { id: device.id }), "danger"),
          ]),
        );
      }
    }
  }

  return el("div", { className: "section-block" }, [
    el("div", { className: "section-header" }, [el("div", { className: "section-label", text: "Account" })]),
    el("div", { className: "group-card" }, rows),
  ]);
}

function renderAutoLockSection() {
  const view = snapshot.view;
  return el("div", { className: "section-block" }, [
    el("div", { className: "section-header" }, [el("div", { className: "section-label", text: "Security" })]),
    el("div", { className: "group-card" }, [
      el("div", { className: "setting-row" }, [
        el("div", { className: "setting-meta" }, [
          el("div", { className: "setting-title", text: "Auto-lock vault" }),
          el("div", { className: "setting-desc", text: "Wipe the decryption key from memory after inactivity." }),
        ]),
        el(
          "div",
          { className: "segmented tabular", role: "radiogroup", "aria-label": "Auto-lock timeout" },
          IDLE_CHOICES.map((minutes) =>
            el("button", {
              type: "button",
              role: "radio",
              "aria-checked": view.idleMinutes === minutes ? "true" : "false",
              className: view.idleMinutes === minutes ? "segmented-btn active" : "segmented-btn",
              text: `${minutes}m`,
              onClick: async () => {
                const reply = await callUi("configure", { server: view.server, idleMinutes: minutes });
                if (reply && reply.ok) flashToast(`Auto-lock set to ${minutes} min`, "success");
              },
            }),
          ),
        ),
      ]),
    ]),
  ]);
}

function renderProviderItem(provider) {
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
  else if (!provider.connected) detailParts.push("Import logins and keep changes synced locally");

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
    const phase = snapshot?.view?.phase || "signedOut";
    const maxItemsLabel = (cx?.maxItems || 2000).toLocaleString("en-US");
    const maxMiB = Math.max(1, Math.round((cx?.maxBytes || 4 * 1024 * 1024) / (1024 * 1024)));
    const pendingList = Array.isArray(cx?.pending) ? cx.pending : [];
    body.push(
      el("div", { className: "exchange-callout" }, [
        el("div", { className: "exchange-callout-title", text: "File → Export All Items to App → Ardia Vault" }),
        el("div", {
          className: "exchange-callout-body",
          text: `macOS 26+: natively imports up to ${maxItemsLabel} items (${maxMiB} MiB) including logins, verification codes, cards, addresses, and notes. On older macOS versions, use CSV import or watch below.`,
        }),
      ]),
      pendingList.length > 0
        ? el(
            "div",
            { className: "inline-banner inline-banner-accent inline-banner-flush" },
            pendingList.map((entry) => {
              const source = entry.exporterName || "Apple Passwords";
              const count = typeof entry.itemCount === "number" ? entry.itemCount : 0;
              const hints = [];
              if (phase === "locked") hints.push("Unlock your vault above to import");
              else if (phase === "signedOut") hints.push("Sign in above to import");
              else hints.push("Ready to import into your vault");
              const passkeys = entry.unsupportedCounts?.passkey || 0;
              if (passkeys > 0) hints.push(`${passkeys} passkey${passkeys === 1 ? "" : "s"} unsupported`);
              if (entry.truncated) hints.push("export reached 2,000 item limit");
              return el("div", { className: "exchange-banner-item" }, [
                el("div", { className: "exchange-banner-meta" }, [
                  el("div", { className: "exchange-banner-title", text: `${source} sent ${count} item${count === 1 ? "" : "s"}` }),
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
                      )
                    : null,
                  button(
                    "Dismiss",
                    async () => {
                      const reply = await callUi("dismissCredentialExchange", { id: entry.id });
                      if (reply && reply.ok) flashToast("Import dismissed", "muted");
                    },
                    "quiet",
                  ),
                ]),
              ]);
            }),
          )
        : null,
      fileInput,
      el("div", { className: "actions" }, [
        button("Import CSV", () => fileInput.click(), "primary", { icon: "upload" }),
        button("Export CSV", exportCsvFile, "", { icon: "download" }),
        button("Open Passwords App", () => callUi("providers.openApplePasswords"), "", { icon: "external" }),
        button(state.watchOpen || provider.connected ? "Hide Watch Path" : "Watch CSV Path…", () => {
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
              fieldId: "opt-apple-csv",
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
              fieldId: "opt-op-account",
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
          el("div", { className: "field-grid" }, [
            el("div", { className: "field-group" }, [
              el("label", { className: "field-label", text: "Server" }),
              el(
                "select",
                {
                  className: "select",
                  fieldId: "opt-bw-server",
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
              ? el("div", { className: "field-group" }, [
                  el("label", { className: "field-label", text: "Custom URL" }),
                  el("input", {
                    className: "input",
                    type: "url",
                    placeholder: "https://vault.example.com",
                    fieldId: "opt-bw-custom",
                    value: form.customServer,
                    onInput: (event) => {
                      form.customServer = event.target.value;
                    },
                  }),
                ])
              : el("div"),
          ]),
          form.method === "password"
            ? el("input", {
                className: "input",
                type: "email",
                placeholder: "Bitwarden email",
                fieldId: "opt-bw-email",
                value: form.email,
                onInput: (event) => {
                  form.email = event.target.value;
                },
              })
            : el("div", { className: "field-grid" }, [
                el("input", {
                  className: "input mono",
                  type: "text",
                  placeholder: "Client ID",
                  fieldId: "opt-bw-cid",
                  value: form.clientId,
                  onInput: (event) => {
                    form.clientId = event.target.value;
                  },
                }),
                el("input", {
                  className: "input mono",
                  type: "password",
                  placeholder: "Client Secret",
                  fieldId: "opt-bw-csec",
                  value: form.clientSecret,
                  onInput: (event) => {
                    form.clientSecret = event.target.value;
                  },
                }),
              ]),
          el("input", {
            className: "input mono",
            type: "password",
            placeholder: "Master password",
            fieldId: "opt-bw-pass",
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
                    fieldId: "opt-bw-2fa-method",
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
                  fieldId: "opt-bw-2fa-code",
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
                fieldId: "opt-proton-token",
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
            fieldId: "opt-proton-extra",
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

function renderProvidersSection() {
  const providers = normalizedProviders();
  return el("div", { className: "section-block" }, [
    el("div", { className: "section-header" }, [
      el("div", { className: "section-label", text: "Import & Connected Managers" }),
      button("Refresh", () => callUi("providers.list"), "quiet", { icon: "sync" }),
    ]),
    el("div", { className: "provider-card" }, providers.map(renderProviderItem)),
  ]);
}

function computeToast() {
  const view = snapshot?.view;
  if (localError) return { key: `err:${localError}`, tone: "danger", text: localError, dismissible: true };
  if (view?.error) return { key: `verr:${view.error}`, tone: "danger", text: view.error, dismissible: true };
  if (localToast) return { key: `local:${localToast.text}`, tone: localToast.tone, text: localToast.text, dismissible: true };
  if (view?.notice) return { key: `notice:${view.notice}`, tone: "success", text: view.notice, dismissible: true };
  if (view?.busy) return { key: `busy:${view.busy}`, tone: "busy", text: `${view.busy}…`, dismissible: false };
  if (snapshot && !snapshot.companionReady) {
    return { key: "connecting", tone: "busy", text: "Connecting to Cloud Vault…", dismissible: false };
  }
  return null;
}

function renderToast() {
  const toast = computeToast();
  if (!toast || toast.key === dismissedToastKey) {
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
  return el("div", { className: "toast-wrap toast-wrap-low", role: "status", "aria-live": "polite" }, [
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
                dismissedToastKey = toast.key;
                render();
              },
            },
            [icon("close", "btn-svg")],
          )
        : null,
    ]),
  ]);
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
  root.appendChild(
    el("div", { className: "options-header" }, [
      el("img", { className: "options-icon", src: "icons/icon-128.png", alt: "Cloud Vault" }),
      el("div", { className: "options-header-text" }, [
        el("div", { className: "page-title", text: "Cloud Vault Settings" }),
        el("div", { className: "page-subtitle", text: "Account, security, and password manager integrations." }),
      ]),
    ]),
  );

  if (!snapshot) {
    if (showConnecting) {
      root.appendChild(
        el("div", { className: "group-card options-form" }, [
          el("div", { className: "setting-desc", text: "Connecting to Cloud Vault…" }),
        ]),
      );
    }
    const toast = renderToast();
    if (toast) root.appendChild(toast);
    return;
  }

  root.appendChild(snapshot.view.phase === "signedOut" ? renderSignInSection() : renderAccountSection());
  root.appendChild(renderAutoLockSection());
  root.appendChild(renderProvidersSection());

  const toast = renderToast();
  if (toast) root.appendChild(toast);
  restoreFocus(savedFocus);
}

hydrateCachedTheme();
connectingTimer = setTimeout(() => {
  connectingTimer = null;
  if (!snapshot) {
    showConnecting = true;
    render();
  }
}, CONNECT_DEFER_MS);

try {
  const port = chrome.runtime.connect({ name: "cloud-vault-ui" });
  port.onMessage.addListener((message) => {
    if (message && message.type === "state" && message.payload && message.payload.view) {
      applySnapshot(message.payload);
    }
  });
} catch {}

Promise.all([callUi("state"), callUi("providers.list")]).catch(() => {});
