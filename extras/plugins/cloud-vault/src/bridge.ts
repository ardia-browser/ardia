import type { Controller, CopyField } from "./controller.ts";
import { draftOf, loginFromDraft, submitSignIn } from "./editor.ts";
import type { Draft } from "./editor.ts";
import type { Login } from "./items.ts";
import { hostLabel, syncLabel } from "./mask.ts";
import type {
  ConnectInput,
  CredentialExchangeCoordinator,
  CredentialExchangeSnapshot,
  IntegrationManager,
  ProviderId,
  ProviderStatus,
} from "./providers/index.ts";
import { CREDENTIAL_EXCHANGE_MAX_BYTES, CREDENTIAL_EXCHANGE_MAX_ITEMS, PROVIDER_IDS } from "./providers/index.ts";
import type { CryptoQueue } from "./rpc.ts";

export type ThemeSnapshot = {
  dark: boolean;
  tokens: Record<string, string>;
  revision: number;
};

export type BridgeMessage = {
  client: number;
  topic: string;
  payload: unknown;
  source: "background" | "content" | "main";
  requestId: number | null;
};

export type BridgeOut = {
  reply(client: number, requestId: number, payload: unknown): void;
  notify(title: string, body: string): void;
  offerFill?(itemId: string): void;
  openSettings?(): Promise<boolean> | boolean;
  activeUrl?(): string | null;
  theme?(): ThemeSnapshot;
  providers?: IntegrationManager;
  credentialExchange?: Pick<CredentialExchangeCoordinator, "snapshot" | "importBatch" | "dismissBatch">;
};

const MAX_PANEL_ROWS = 200;
const COPY_FIELDS = new Set<CopyField>(["username", "password", "totp", "number", "code"]);
const PROVIDER_SET = new Set<string>(PROVIDER_IDS);
const PROVIDER_ALIASES: Record<string, ProviderId> = {
  "1password": "1password",
  onepassword: "1password",
  op: "1password",
  bitwarden: "bitwarden",
  bw: "bitwarden",
  protonpass: "protonpass",
  "proton-pass": "protonpass",
  "pass-cli": "protonpass",
  "apple-passwords": "apple-passwords",
  applepasswords: "apple-passwords",
  apple: "apple-passwords",
};

function fields(payload: unknown): Record<string, unknown> {
  return payload && typeof payload === "object" && !Array.isArray(payload) ? (payload as Record<string, unknown>) : {};
}

function text(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function optText(value: unknown): string | undefined {
  return typeof value === "string" && value.length > 0 ? value : undefined;
}

function optBool(value: unknown): boolean | undefined {
  return typeof value === "boolean" ? value : undefined;
}

function resolveProviderId(raw: unknown): ProviderId | null {
  const key = text(raw).trim().toLowerCase();
  if (PROVIDER_SET.has(key)) return key as ProviderId;
  return PROVIDER_ALIASES[key] ?? null;
}

function connectInputOf(payload: Record<string, unknown>): ConnectInput {
  const methodRaw = optText(payload.method);
  const method =
    methodRaw === "password" || methodRaw === "apiKey" || methodRaw === "unlock" || methodRaw === "token" || methodRaw === "browser"
      ? methodRaw
      : undefined;
  const twoStepRaw = payload.twoStepMethod !== undefined ? String(payload.twoStepMethod) : undefined;
  const twoStepMethod = twoStepRaw === "0" || twoStepRaw === "1" || twoStepRaw === "3" ? twoStepRaw : undefined;
  return {
    account: optText(payload.account),
    method,
    server: optText(payload.server),
    email: optText(payload.email),
    masterPassword: optText(payload.masterPassword) ?? optText(payload.password),
    twoStepMethod,
    code: optText(payload.code),
    clientId: optText(payload.clientId),
    clientSecret: optText(payload.clientSecret),
    token: optText(payload.token),
    extraPassword: optText(payload.extraPassword),
    csvPath: optText(payload.csvPath),
    csvText: optText(payload.csvText) ?? optText(payload.csv),
    deleteAfterImport: optBool(payload.deleteAfterImport),
    syncEnabled: optBool(payload.syncEnabled),
    autoPush: optBool(payload.autoPush),
  };
}

function hasConnectCredentials(input: ConnectInput): boolean {
  return Boolean(
    input.method ||
      input.email ||
      input.masterPassword ||
      input.code ||
      input.clientId ||
      input.clientSecret ||
      input.token ||
      input.extraPassword ||
      input.csvPath ||
      input.csvText,
  );
}

const DEFAULT_CREDENTIAL_EXCHANGE: CredentialExchangeSnapshot = {
  supported: false,
  platform: "",
  maxItems: CREDENTIAL_EXCHANGE_MAX_ITEMS,
  maxBytes: CREDENTIAL_EXCHANGE_MAX_BYTES,
  pending: [],
  lastResult: null,
  lastError: null,
};

export function panelSnapshot(
  controller: Controller,
  queue: CryptoQueue,
  activeUrl: string | null,
  query = "",
  theme?: ThemeSnapshot,
  providers?: ProviderStatus[],
  credentialExchange?: CredentialExchangeSnapshot,
) {
  const view = controller.view();
  return {
    ok: true,
    view,
    theme: theme ?? null,
    syncText: syncLabel(view.lastSyncAt, view.pending, controller.deps.now()),
    companionReady: queue.ready,
    activeUrl,
    activeHost: hostLabel(activeUrl),
    forSite: activeUrl ? controller.broker.matches(activeUrl).map(({ item }) => item.id) : [],
    items: controller.list(query).slice(0, MAX_PANEL_ROWS),
    providers: providers ?? [],
    credentialExchange: credentialExchange ?? DEFAULT_CREDENTIAL_EXCHANGE,
  };
}

export async function handleMessage(event: BridgeMessage, controller: Controller, queue: CryptoQueue, out: BridgeOut): Promise<void> {
  if (event.source !== "background") {
    if (event.requestId !== null) out.reply(event.client, event.requestId, { ok: false, reason: "Cloud Vault only answers its companion" });
    return;
  }
  const payload = fields(event.payload);
  const answer = (value: unknown) => {
    if (event.requestId !== null) out.reply(event.client, event.requestId, value);
  };
  const currentUrl = () => out.activeUrl?.() ?? controller.deps.activeUrl();
  const snapshot = (query = "") =>
    panelSnapshot(controller, queue, currentUrl(), query, out.theme?.(), out.providers?.statuses(), out.credentialExchange?.snapshot());
  switch (event.topic) {
    case "crypto.wait":
      if (event.requestId !== null) queue.wait(event.client, event.requestId);
      return;
    case "crypto.result":
      queue.result(event.client, event.payload);
      return;
    case "tick":
      queue.expire();
      await controller.tick();
      if (out.providers) await out.providers.tick().catch(() => {});
      return;
    case "autofill.query":
      answer(controller.broker.query(payload.sender));
      return;
    case "autofill.fill": {
      const filled = await controller.broker.fill(payload.sender, payload.itemId);
      controller.touch();
      answer(filled);
      return;
    }
    case "autofill.capture": {
      const captured = controller.broker.capture(payload.sender, payload.username, payload.password);
      answer(captured.ok ? { ok: true, saved: captured.saved } : captured);
      if (captured.ok && captured.saved !== "known") {
        const site = controller.broker.captures[0]?.origin.replace(/^https?:\/\//, "") ?? "this site";
        out.notify(captured.saved === "update" ? "Update saved login?" : "Save login?", `Open Cloud Vault to save the login for ${site}.`);
        controller.changed();
      }
      return;
    }
    case "ui.state":
      controller.touch();
      answer(snapshot(text(payload.query)));
      return;
    case "ui.item": {
      controller.touch();
      const item = controller.item(text(payload.id));
      if (!item) {
        answer({ ok: false, reason: "That item isn't available." });
        return;
      }
      const login = item.kind === "login" ? (item.data as Login) : null;
      answer({
        ok: true,
        item: {
          id: item.id,
          kind: item.kind,
          title: item.data.title,
          urls: login?.urls ?? [],
          username: login?.username ?? "",
          hasTotp: Boolean(login?.totp),
          draft: draftOf(item),
        },
      });
      return;
    }
    case "ui.configure": {
      const server = text(payload.server) || controller.view().server;
      const idleMinutes = typeof payload.idleMinutes === "number" ? payload.idleMinutes : controller.view().idleMinutes;
      const saved = await controller.configure(server, idleMinutes);
      answer({ ...snapshot(), saved });
      return;
    }
    case "ui.signIn":
      await submitSignIn(controller, { server: text(payload.server) || controller.view().server, email: text(payload.email) }, text(payload.password), false);
      answer(snapshot());
      return;
    case "ui.signUp":
      await submitSignIn(controller, { server: text(payload.server) || controller.view().server, email: text(payload.email) }, text(payload.password), true);
      answer(snapshot());
      return;
    case "ui.resendVerification":
      await controller.resendVerification(text(payload.email) || controller.view().email);
      answer(snapshot());
      return;
    case "ui.unlock":
      await controller.unlock(text(payload.password));
      answer(snapshot());
      return;
    case "ui.reauthenticate":
      await controller.reauthenticate(text(payload.password));
      answer(snapshot());
      return;
    case "ui.lock":
      controller.lock();
      answer(snapshot());
      return;
    case "ui.signOut":
      await controller.signOut();
      answer(snapshot());
      return;
    case "ui.sync":
      await controller.sync();
      answer(snapshot());
      return;
    case "ui.fill": {
      const itemId = text(payload.itemId);
      if (itemId && out.offerFill) out.offerFill(itemId);
      answer(snapshot());
      return;
    }
    case "ui.copy": {
      const field = text(payload.field) as CopyField;
      if (!COPY_FIELDS.has(field)) {
        answer({ ok: false, reason: "Unknown field to copy." });
        return;
      }
      const copied = await controller.copy(text(payload.itemId), field);
      answer({ ...snapshot(), copied });
      return;
    }
    case "ui.save": {
      const id = text(payload.id) || undefined;
      const draft: Draft = {
        id,
        title: text(payload.title),
        url: text(payload.url),
        username: text(payload.username),
        password: text(payload.password),
        totp: text(payload.totp),
      };
      const existing = id ? controller.item(id) : null;
      const login = existing?.kind === "login" ? (existing.data as Login) : null;
      const saved = await controller.save("login", loginFromDraft(draft, login), id);
      answer({ ...snapshot(), savedId: saved?.id ?? null });
      return;
    }
    case "ui.remove":
      await controller.remove(text(payload.itemId));
      answer(snapshot());
      return;
    case "ui.generate": {
      controller.touch();
      const password = await controller.generate();
      answer({ ok: true, password });
      return;
    }
    case "ui.saveCapture":
      await controller.saveCapture(text(payload.origin), text(payload.username));
      answer(snapshot());
      return;
    case "ui.dismissCapture":
      controller.dismissCapture(text(payload.origin), text(payload.username));
      answer(snapshot());
      return;
    case "ui.devices": {
      const devices = await controller.devices();
      answer({ ...snapshot(), devices: devices ?? [] });
      return;
    }
    case "ui.revokeDevice": {
      await controller.revokeDevice(text(payload.id));
      const devices = await controller.devices();
      answer({ ...snapshot(), devices: devices ?? [] });
      return;
    }
    case "ui.providers.list": {
      if (!out.providers) {
        answer(snapshot());
        return;
      }
      await out.providers.detect().catch(() => {});
      answer(snapshot());
      return;
    }
    case "ui.providers.connect": {
      if (!out.providers) {
        answer({ ok: false, reason: "Password manager integrations aren't available." });
        return;
      }
      const id = resolveProviderId(payload.id);
      if (!id) {
        answer({ ok: false, reason: "Unknown password manager." });
        return;
      }
      const input = connectInputOf(payload);
      try {
        const current = out.providers.status(id);
        let status: ProviderStatus;
        if (current.connected && !hasConnectCredentials(input) && (input.autoPush !== undefined || input.syncEnabled !== undefined)) {
          status = await out.providers.configure(id, {
            autoPush: input.autoPush,
            syncEnabled: input.syncEnabled,
          });
        } else {
          status = await out.providers.connect(id, input);
        }
        answer({ ...snapshot(), provider: status });
      } catch (error) {
        answer({ ok: false, reason: error instanceof Error ? error.message : String(error) });
      }
      return;
    }
    case "ui.providers.disconnect": {
      if (!out.providers) {
        answer({ ok: false, reason: "Password manager integrations aren't available." });
        return;
      }
      const id = resolveProviderId(payload.id);
      if (!id) {
        answer({ ok: false, reason: "Unknown password manager." });
        return;
      }
      try {
        await out.providers.disconnect(id);
        answer(snapshot());
      } catch (error) {
        answer({ ok: false, reason: error instanceof Error ? error.message : String(error) });
      }
      return;
    }
    case "ui.providers.sync": {
      if (!out.providers) {
        answer({ ok: false, reason: "Password manager integrations aren't available." });
        return;
      }
      const interactive = optBool(payload.interactive) ?? true;
      const force = optBool(payload.force) ?? false;
      const id = payload.id !== undefined ? resolveProviderId(payload.id) : null;
      if (payload.id !== undefined && !id) {
        answer({ ok: false, reason: "Unknown password manager." });
        return;
      }
      try {
        const summary = id
          ? await out.providers.syncProvider(id, { interactive, force })
          : await out.providers.syncAll({ interactive, force });
        answer({ ...snapshot(), summary });
      } catch (error) {
        answer({ ok: false, reason: error instanceof Error ? error.message : String(error) });
      }
      return;
    }
    case "ui.providers.importCsv": {
      if (!out.providers) {
        answer({ ok: false, reason: "Password manager integrations aren't available." });
        return;
      }
      const csvText = text(payload.csvText) || text(payload.csv);
      if (!csvText.trim()) {
        answer({ ok: false, reason: "Choose a CSV file to import." });
        return;
      }
      try {
        const summary = await out.providers.importAppleCsv(csvText, {
          csvPath: optText(payload.csvPath) ?? optText(payload.sourcePath),
          deleteAfterImport: optBool(payload.deleteAfterImport),
        });
        answer({ ...snapshot(), summary });
      } catch (error) {
        answer({ ok: false, reason: error instanceof Error ? error.message : String(error) });
      }
      return;
    }
    case "ui.providers.exportCsv": {
      if (!out.providers) {
        answer({ ok: false, reason: "Password manager integrations aren't available." });
        return;
      }
      try {
        const csv = out.providers.exportAppleCsv();
        answer({ ok: true, csv, filename: "apple-passwords-export.csv" });
      } catch (error) {
        answer({ ok: false, reason: error instanceof Error ? error.message : String(error) });
      }
      return;
    }
    case "ui.providers.openApplePasswords": {
      if (!out.providers) {
        answer({ ok: false, reason: "Password manager integrations aren't available." });
        return;
      }
      try {
        const opened = await out.providers.openApplePasswordsApp();
        answer({ ok: opened, reason: opened ? undefined : "Couldn't open Apple Passwords." });
      } catch (error) {
        answer({ ok: false, reason: error instanceof Error ? error.message : String(error) });
      }
      return;
    }
    case "ui.openSettings": {
      let openedInApp = false;
      if (out.openSettings) {
        try {
          openedInApp = Boolean(await out.openSettings());
        } catch {
          openedInApp = false;
        }
      }
      answer({ ok: true, openedInApp });
      return;
    }
    case "ui.importCredentialExchange": {
      if (!out.credentialExchange) {
        answer({ ok: false, reason: "Apple Passwords Credential Exchange isn't available." });
        return;
      }
      try {
        const result = await out.credentialExchange.importBatch(optText(payload.id));
        answer({ ...snapshot(), result });
      } catch (error) {
        answer({ ok: false, reason: error instanceof Error ? error.message : String(error) });
      }
      return;
    }
    case "ui.dismissCredentialExchange": {
      if (!out.credentialExchange) {
        answer({ ok: false, reason: "Apple Passwords Credential Exchange isn't available." });
        return;
      }
      try {
        const dismissed = await out.credentialExchange.dismissBatch(optText(payload.id));
        answer({ ...snapshot(), dismissed });
      } catch (error) {
        answer({ ok: false, reason: error instanceof Error ? error.message : String(error) });
      }
      return;
    }
    default:
      answer({ ok: false, reason: "Cloud Vault doesn't know that request" });
  }
}
