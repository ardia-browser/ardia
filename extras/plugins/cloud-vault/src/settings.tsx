import type { ViewContext } from "ardia/ui";
import { TextInput } from "ardia/widgets";
import { isDark, changed as themeChanged } from "ardia/theme";
import { companionReady, controller, credentialExchange, integrations, startRuntime } from "./runtime.ts";
import { masked, maskedEdit, syncLabel } from "./mask.ts";
import { PanelState, submitSignIn } from "./editor.ts";
import { VERIFY_EMAIL } from "./controller.ts";
import type { Device } from "./api.ts";
import type { CredentialExchangeSnapshot, ProviderStatus } from "./providers/index.ts";

const IDLE_CHOICES = [5, 15, 30, 60];

function Divider() {
  return <div class="h-[1px] mx-[12px] bg-border" />;
}

function PushButton(props: {
  label: string;
  onClick: () => void;
  kind?: "primary" | "plain" | "destructive";
  active?: boolean;
  dark: boolean;
}) {
  const kind = props.active ? "primary" : (props.kind ?? "plain");
  const tone =
    kind === "primary"
      ? props.dark
        ? "bg-[#0a84ff] active:bg-[#0060d0] text-white"
        : "bg-[#007aff] active:bg-[#0060d0] text-white"
      : props.dark
        ? `border border-[#ffffff14] bg-[#ffffff1a] hover:bg-[#ffffff24] active:bg-[#ffffff33] ${kind === "destructive" ? "text-danger" : "text-foreground"}`
        : `border border-[#00000024] bg-white hover:bg-[#f7f7f7] active:bg-[#ebebeb] ${kind === "destructive" ? "text-danger" : "text-foreground"}`;
  return (
    <div
      class={`h-[22px] px-[10px] rounded-[4px] flex items-center justify-center text-[13px] leading-[16px] whitespace-nowrap cursor-pointer shrink-0 ${tone}`}
      onClick={() => props.onClick()}
    >
      {props.label}
    </div>
  );
}

function SettingsRow(props: {
  title: string;
  description?: string;
  dangerDescription?: boolean;
  children?: unknown;
}) {
  return (
    <div class="min-h-[34px] px-[12px] py-[6px] flex flex-row items-center gap-[12px]">
      <div class="flex-1 min-w-0 flex flex-col">
        <div class="text-[13px] leading-[16px] text-foreground truncate">{props.title}</div>
        {props.description ? (
          <div class={`mt-[2px] text-[11px] leading-[14px] ${props.dangerDescription ? "text-danger" : "text-muted"}`}>{props.description}</div>
        ) : null}
      </div>
      <div class="flex flex-row items-center gap-[8px] flex-none">{props.children}</div>
    </div>
  );
}

function FieldBox(props: {
  placeholder: string;
  value: string;
  dark: boolean;
  width?: string;
  onChange: (value: string) => void;
  onSubmit?: (value: string) => void;
}) {
  const surface = props.dark ? "bg-[#00000040] border-[#ffffff1f]" : "bg-white border-[#00000024]";
  return (
    <TextInput
      className={`h-[24px] ${props.width ?? "w-[200px]"} rounded-[4px] px-[8px] border ${surface}`}
      placeholder={props.placeholder}
      value={props.value}
      onChange={props.onChange}
      onSubmit={props.onSubmit ?? (() => {})}
    />
  );
}

function SecretBox(props: {
  placeholder: string;
  secret: string;
  dark: boolean;
  width?: string;
  onChange: (value: string) => void;
  onSubmit: () => void;
}) {
  return (
    <FieldBox
      placeholder={props.placeholder}
      value={masked(props.secret)}
      dark={props.dark}
      width={props.width}
      onChange={(shown: string) => props.onChange(maskedEdit(props.secret, shown))}
      onSubmit={() => props.onSubmit()}
    />
  );
}

function appleExchangeSummary(provider: ProviderStatus, cx: CredentialExchangeSnapshot): string {
  if (cx.lastError) return cx.lastError;
  if (provider.lastError) return provider.lastError;
  if (provider.warning) return provider.warning;
  const maxItemsLabel = cx.maxItems.toLocaleString("en-US");
  const maxMiB = Math.max(1, Math.round(cx.maxBytes / (1024 * 1024)));
  const nativeHint = `In Apple Passwords (macOS 26+), choose File → Export All Items to App → Ardia Vault (up to ${maxItemsLabel} items / ${maxMiB} MiB: logins, verification codes, cards, addresses, notes). Older macOS: import or watch a CSV from the side panel.`;
  if (cx.lastResult?.summaryText) {
    return `${cx.lastResult.summaryText} · ${nativeHint}`;
  }
  if (provider.connected) {
    const parts = [provider.account || provider.csvPath || "Connected"];
    if (provider.itemCount > 0) parts.push(`${provider.itemCount} item${provider.itemCount === 1 ? "" : "s"}`);
    if (provider.lastSyncAt) parts.push(syncLabel(provider.lastSyncAt, 0, Date.now()));
    return `${parts.join(" · ")} · ${nativeHint}`;
  }
  return nativeHint;
}

function providerSummary(provider: ProviderStatus, cx: CredentialExchangeSnapshot): string {
  if (provider.id === "apple-passwords") return appleExchangeSummary(provider, cx);
  if (provider.lastError) return provider.lastError;
  if (provider.warning) return provider.warning;
  if (provider.connected) {
    const parts = [provider.account || provider.csvPath || "Connected"];
    if (provider.itemCount > 0) parts.push(`${provider.itemCount} item${provider.itemCount === 1 ? "" : "s"}`);
    if (provider.lastSyncAt) parts.push(syncLabel(provider.lastSyncAt, 0, Date.now()));
    return parts.join(" · ");
  }
  return provider.installed ? "CLI detected on this Mac. Connect to import and keep logins in sync." : "CLI not found on this Mac.";
}

function pendingExchangeDescription(
  pending: CredentialExchangeSnapshot["pending"][number],
  phase: "signedOut" | "locked" | "unlocked",
): string {
  const source = pending.exporterName || "Apple Passwords";
  const count = pending.itemCount;
  const action =
    phase === "unlocked"
      ? "Ready to import into your vault."
      : phase === "locked"
        ? "Unlock your vault to import."
        : "Sign in to Cloud Vault to import.";
  const extras: string[] = [];
  if (pending.truncated) extras.push("export reached item cap");
  const passkeys = pending.unsupportedCounts?.passkey ?? 0;
  if (passkeys > 0) extras.push(`${passkeys} passkey${passkeys === 1 ? "" : "s"} skipped`);
  const extraText = extras.length > 0 ? ` (${extras.join(", ")})` : "";
  return `${source} sent ${count} item${count === 1 ? "" : "s"}${extraText} — ${action}`;
}

function ProviderRows(props: {
  providers: ProviderStatus[];
  cx: CredentialExchangeSnapshot;
  phase: "signedOut" | "locked" | "unlocked";
  dark: boolean;
  unlocked: boolean;
  onNotice: (text: string) => void;
}) {
  const { providers, cx, phase, dark, unlocked, onNotice } = props;
  if (providers.length === 0) return null;
  return (
    <div class="flex flex-col w-full">
      {cx.pending.map((entry) => (
        <div key={entry.id} class="flex flex-col w-full">
          <Divider />
          <SettingsRow
            title={`Pending import from ${entry.exporterName || "Apple Passwords"}`}
            description={pendingExchangeDescription(entry, phase)}
          >
            <div class="flex flex-row items-center gap-[6px]">
              {unlocked ? (
                <PushButton
                  label="Import Now"
                  kind="primary"
                  dark={dark}
                  onClick={() => {
                    credentialExchange
                      .importBatch(entry.id)
                      .then((res) => {
                        if (res?.summaryText) onNotice(res.summaryText);
                      })
                      .catch((err: unknown) => onNotice(err instanceof Error ? err.message : String(err)));
                  }}
                />
              ) : null}
              <PushButton
                label="Dismiss"
                kind="destructive"
                dark={dark}
                onClick={() => {
                  credentialExchange
                    .dismissBatch(entry.id)
                    .then(() => onNotice("Dismissed pending Apple Passwords import."))
                    .catch((err: unknown) => onNotice(err instanceof Error ? err.message : String(err)));
                }}
              />
            </div>
          </SettingsRow>
        </div>
      ))}
      {providers.map((provider) => (
        <div key={provider.id} class="flex flex-col w-full">
          <Divider />
          <SettingsRow
            title={provider.name}
            description={providerSummary(provider, cx)}
            dangerDescription={Boolean(provider.lastError || (provider.id === "apple-passwords" && cx.lastError))}
          >
            {provider.id === "apple-passwords" ? (
              <PushButton
                label="Open Passwords"
                dark={dark}
                onClick={() => {
                  integrations.openApplePasswordsApp().catch(() => {});
                }}
              />
            ) : provider.connected ? (
              <div class="flex flex-row items-center gap-[6px]">
                {unlocked ? (
                  <PushButton
                    label="Sync"
                    dark={dark}
                    onClick={() => {
                      integrations
                        .syncProvider(provider.id, { interactive: true })
                        .then((summary) => onNotice(`${provider.name}: +${summary.added} added, ${summary.updated} updated.`))
                        .catch((err: unknown) => onNotice(err instanceof Error ? err.message : String(err)));
                    }}
                  />
                ) : null}
                <PushButton
                  label="Disconnect"
                  kind="destructive"
                  dark={dark}
                  onClick={() => {
                    integrations.disconnect(provider.id).catch(() => {});
                  }}
                />
              </div>
            ) : provider.id === "1password" && provider.installed && unlocked ? (
              <PushButton
                label="Connect"
                kind="primary"
                dark={dark}
                onClick={() => {
                  integrations
                    .connect("1password", {})
                    .then(() => onNotice("Connected 1Password."))
                    .catch((err: unknown) => onNotice(err instanceof Error ? err.message : String(err)));
                }}
              />
            ) : null}
          </SettingsRow>
        </div>
      ))}
    </div>
  );
}

export default function CloudVaultSettings(_props: {}, cx: ViewContext<{}>) {
  const [, setVersion] = cx.useState<number>(0);
  const [dark, setDark] = cx.useState<boolean>(() => {
    try {
      return isDark();
    } catch {
      return true;
    }
  });
  const [devices, setDevices] = cx.useState<Device[] | null>(null);
  const [localNotice, setLocalNotice] = cx.useState<string | null>(null);
  const panel = cx.useRef<PanelState | null>(null);
  if (!panel.current) {
    const rerender = () => setVersion((version) => version + 1);
    const state = new PanelState(controller, rerender);
    panel.current = state;
    startRuntime();
    controller.subscribe(() => {
      state.observe();
      if (controller.phase !== "unlocked") setDevices(null);
      rerender();
    });
    integrations.subscribe(() => rerender());
    credentialExchange.subscribe(() => rerender());
    themeChanged.on((info: { dark: boolean }) => setDark(Boolean(info.dark)));
  }
  const state = panel.current;
  const view = controller.view();
  const phase = controller.phase;
  const providers = integrations.statuses();
  const cxState = credentialExchange.snapshot();

  const submitAuth = (create: boolean) => {
    setLocalNotice(null);
    submitSignIn(controller, { server: state.server, email: state.email }, state.takeSecret(), create).catch(() => {});
  };
  const submitUnlock = () => {
    setLocalNotice(null);
    controller.unlock(state.takeSecret()).catch(() => {});
  };
  const submitReauth = () => {
    setLocalNotice(null);
    controller.reauthenticate(state.takeSecret()).catch(() => {});
  };
  const loadDevices = () => {
    controller
      .devices()
      .then((list) => {
        if (list) setDevices(list);
      })
      .catch(() => {});
  };
  const revokeDevice = (id: string) => {
    controller
      .revokeDevice(id)
      .then(() => loadDevices())
      .catch(() => {});
  };

  const unverified = view.error === VERIFY_EMAIL;
  const statusLine = view.busy
    ? `${view.busy}…`
    : view.error
      ? view.error
      : localNotice
        ? localNotice
        : view.notice
          ? view.notice
          : !companionReady()
            ? "Waiting for the Cloud Vault companion extension…"
            : null;

  return (
    <div class="flex flex-col w-full text-foreground" onClick={() => controller.touch()}>
      {phase === "signedOut" ? (
        <div class="flex flex-col w-full">
          <SettingsRow
            title="Server"
            description="Your master password never leaves this Mac. The server only stores ciphertext."
          >
            <FieldBox placeholder="https://ardia.dev" value={state.server} dark={dark} onChange={(value) => state.setServer(value)} />
          </SettingsRow>
          <Divider />
          <SettingsRow title="Email">
            <FieldBox placeholder="you@example.com" value={state.email} dark={dark} onChange={(value) => state.setEmail(value)} />
          </SettingsRow>
          <Divider />
          <SettingsRow title="Master password">
            <SecretBox
              placeholder="Master password"
              secret={state.secret}
              dark={dark}
              onChange={(value) => state.setSecret(value)}
              onSubmit={() => submitAuth(false)}
            />
          </SettingsRow>
          <Divider />
          <SettingsRow
            title="Cloud Vault account"
            description={statusLine ?? "Sign in or create an encrypted vault, then open the Cloud Vault side panel from the extension icon."}
            dangerDescription={Boolean(view.error)}
          >
            <PushButton label="Create Vault" dark={dark} onClick={() => submitAuth(true)} />
            <PushButton label="Sign In" kind="primary" dark={dark} onClick={() => submitAuth(false)} />
            {unverified ? (
              <PushButton label="Resend Link" dark={dark} onClick={() => controller.resendVerification(state.email).catch(() => {})} />
            ) : null}
          </SettingsRow>
        </div>
      ) : (
        <div class="flex flex-col w-full">
          <SettingsRow
            title={view.email || "Signed in"}
            description={`${view.server} · ${phase === "locked" ? "Locked" : syncLabel(view.lastSyncAt, view.pending, Date.now())}`}
          >
            {phase === "unlocked" ? (
              <div class="flex flex-row items-center gap-[6px]">
                <PushButton label="Sync" dark={dark} onClick={() => controller.sync().catch(() => {})} />
                <PushButton label="Lock" dark={dark} onClick={() => controller.lock()} />
                <PushButton label="Devices" dark={dark} onClick={loadDevices} />
                <PushButton label="Sign Out" kind="destructive" dark={dark} onClick={() => controller.signOut().catch(() => {})} />
              </div>
            ) : (
              <PushButton label="Sign Out" kind="destructive" dark={dark} onClick={() => controller.signOut().catch(() => {})} />
            )}
          </SettingsRow>
          {view.sessionExpired ? (
            <div class="flex flex-col w-full">
              <Divider />
              <SettingsRow
                title="Session expired"
                description="Sign in again to resume sync. Offline edits stay on this Mac."
                dangerDescription
              >
                <SecretBox
                  placeholder="Master password"
                  secret={state.secret}
                  dark={dark}
                  width="w-[160px]"
                  onChange={(value) => state.setSecret(value)}
                  onSubmit={submitReauth}
                />
                <PushButton label="Sign In Again" kind="primary" dark={dark} onClick={submitReauth} />
              </SettingsRow>
            </div>
          ) : phase === "locked" ? (
            <div class="flex flex-col w-full">
              <Divider />
              <SettingsRow title="Unlock vault" description="Enter your master password to unlock on this Mac.">
                <SecretBox
                  placeholder="Master password"
                  secret={state.secret}
                  dark={dark}
                  width="w-[160px]"
                  onChange={(value) => state.setSecret(value)}
                  onSubmit={submitUnlock}
                />
                <PushButton label="Unlock" kind="primary" dark={dark} onClick={submitUnlock} />
              </SettingsRow>
            </div>
          ) : null}
          {devices && phase === "unlocked" ? (
            <div class="flex flex-col w-full">
              {devices.map((device) => (
                <div key={device.id} class="flex flex-col w-full">
                  <Divider />
                  <SettingsRow
                    title={device.userAgent || "Ardia browser"}
                    description={device.current ? "This device" : device.ipAddress || "Active session"}
                  >
                    {device.current ? null : (
                      <PushButton label="Revoke" kind="destructive" dark={dark} onClick={() => revokeDevice(device.id)} />
                    )}
                  </SettingsRow>
                </div>
              ))}
            </div>
          ) : null}
          {statusLine ? (
            <div class="flex flex-col w-full">
              <Divider />
              <SettingsRow title="Status" description={statusLine} dangerDescription={Boolean(view.error)} />
            </div>
          ) : null}
        </div>
      )}
      <Divider />
      <SettingsRow title="Auto-lock after inactivity" description="Wipes the vault key from memory when idle.">
        <div class="flex flex-row items-center gap-[6px]">
          {IDLE_CHOICES.map((minutes) => (
            <PushButton
              key={String(minutes)}
              label={`${minutes}m`}
              active={view.idleMinutes === minutes}
              dark={dark}
              onClick={() => controller.configure(view.server, minutes).catch(() => {})}
            />
          ))}
        </div>
      </SettingsRow>
      <ProviderRows providers={providers} cx={cxState} phase={phase} dark={dark} unlocked={phase === "unlocked"} onNotice={setLocalNotice} />
    </div>
  );
}
