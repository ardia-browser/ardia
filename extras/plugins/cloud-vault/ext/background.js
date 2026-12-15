import { createEngine } from "./engine.js";
import { UI_ACTIONS, isUiSender, relay } from "./relay.js";

const bridge = globalThis.ardiaPluginBridge;
const run = createEngine(globalThis.crypto);
const TICK_MS = 15_000;
const TICK_ALARM = "cloud-vault.tick";
const RETRY_MS = 1_000;
const UI_PORT_NAME = "cloud-vault-ui";

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const uiPorts = new Set();

function uiPrefixes() {
  return [chrome.runtime.getURL("sidepanel.html"), chrome.runtime.getURL("options.html")];
}

function configureSidePanel() {
  if (chrome.sidePanel && typeof chrome.sidePanel.setPanelBehavior === "function") {
    chrome.sidePanel.setPanelBehavior({ openPanelOnActionClick: true }).catch(() => {});
  }
}

async function cryptoLoop() {
  for (;;) {
    let job;
    try {
      job = await bridge.request("crypto.wait", {});
    } catch {
      await pause(RETRY_MS);
      continue;
    }
    if (!job || typeof job.id !== "number" || typeof job.op !== "string") continue;
    try {
      bridge.send("crypto.result", { id: job.id, ok: true, result: await run(job.op, job.args) });
    } catch (error) {
      bridge.send("crypto.result", { id: job.id, ok: false, error: String((error && error.message) || error) });
    }
  }
}

async function focused(tab) {
  if (!tab || !tab.active) return false;
  try {
    const window = await chrome.windows.get(tab.windowId);
    return Boolean(window.focused);
  } catch {
    return false;
  }
}

const handle = relay({
  request: (topic, payload) => bridge.request(topic, payload),
  focused,
});

chrome.runtime.onConnect.addListener((port) => {
  if (port.name !== UI_PORT_NAME || !isUiSender(port.sender, chrome.runtime.id, uiPrefixes())) {
    try {
      port.disconnect();
    } catch {}
    return;
  }
  uiPorts.add(port);
  port.onDisconnect.addListener(() => uiPorts.delete(port));
});

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (sender.id !== chrome.runtime.id) return false;
  if (message && message.channel === "ui") {
    if (!isUiSender(sender, chrome.runtime.id, uiPrefixes())) {
      sendResponse({ ok: false, reason: "Cloud Vault UI requests must come from the extension." });
      return false;
    }
    const action = typeof message.action === "string" ? message.action : "";
    if (!UI_ACTIONS.has(action)) {
      sendResponse({ ok: false, reason: "Unknown Cloud Vault action." });
      return false;
    }
    const params = message.params && typeof message.params === "object" && !Array.isArray(message.params) ? message.params : {};
    bridge
      .request(`ui.${action}`, params)
      .then(sendResponse, () => sendResponse({ ok: false, reason: "Cloud Vault isn't available right now." }));
    return true;
  }
  if (!sender.tab) return false;
  handle(message, sender).then(sendResponse, () => sendResponse({ ok: false, reason: "Cloud Vault isn't available right now" }));
  return true;
});

bridge.on("panel.state", (payload) => {
  for (const port of [...uiPorts]) {
    try {
      port.postMessage({ type: "state", payload });
    } catch {
      uiPorts.delete(port);
    }
  }
});

async function activeTab() {
  const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
  return tab && typeof tab.id === "number" && tab.url ? tab : null;
}

bridge.on("autofill.offer", async (payload) => {
  const itemId = payload && typeof payload.itemId === "string" ? payload.itemId : "";
  const tab = await activeTab();
  if (!itemId || !tab) return;
  const expectOrigin = new URL(tab.url).origin;
  const page = await chrome.tabs.sendMessage(tab.id, { type: "identify" }, { frameId: 0 }).catch(() => null);
  if (!page || page.origin !== expectOrigin || !Number.isSafeInteger(page.request)) return;
  const sender = { url: tab.url, frameId: 0, tabActive: await focused(tab) };
  const answer = await bridge.request("autofill.fill", { sender, itemId }).catch(() => null);
  if (!answer || answer.ok !== true) return;
  const still = await activeTab();
  if (!still || still.id !== tab.id || new URL(still.url).origin !== expectOrigin || !(await focused(still))) return;
  chrome.tabs
    .sendMessage(tab.id, { type: "fill", request: page.request, expectOrigin, username: answer.username, password: answer.password, totp: answer.totp }, { frameId: 0 })
    .catch(() => {});
});

const tick = () => {
  try {
    bridge.send("tick", {});
  } catch {}
};

configureSidePanel();
if (chrome.runtime && chrome.runtime.onInstalled) {
  chrome.runtime.onInstalled.addListener(() => configureSidePanel());
}
setInterval(tick, TICK_MS);
chrome.alarms.create(TICK_ALARM, { periodInMinutes: 1 });
chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === TICK_ALARM) tick();
});
cryptoLoop();
