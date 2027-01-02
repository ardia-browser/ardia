import type { Child, ViewContext } from "ardia/ui";
import { Icon, LiquidGlass, ScrollView, TextInput } from "ardia/widgets";
import { appStore } from "./host.ts";
import type { Machine } from "./machines.ts";
import type { Linked } from "./store.ts";
import { SECTIONS, TITLES } from "./threads.ts";

const ICONS = { local: "desktopcomputer", tailnet: "network", network: "wifi" };
const PLACES = { local: "This computer", tailnet: "Tailscale", network: "Local network" };
const STATES = { connecting: "Connecting…", online: "Connected", offline: "Offline", expired: "Not connected" };
const ACTION = "flex flex-row items-center justify-center h-7 px-3 rounded-full text-xs font-medium cursor-pointer shrink-0";
const PRIMARY = `${ACTION} bg-accent text-accent-foreground`;
const QUIET = `${ACTION} text-foreground bg-surface-hover`;

function Card(glass: boolean, title: string, note: string, children: Child) {
  return (
    <div key={title} class="flex flex-col gap-2">
      <div class="px-1 text-xs font-semibold text-muted">{title}</div>
      <div class="relative flex flex-col rounded-xl border border-border">
        {glass ? <LiquidGlass key="glass" radius={12} class="absolute top-0 left-0 size-full" /> : <div key="solid" class="absolute top-0 left-0 size-full rounded-xl bg-surface" />}
        <div class="relative flex flex-col px-3 py-1">{children}</div>
      </div>
      {note ? <div class="px-1 text-xs text-muted">{note}</div> : null}
    </div>
  );
}

function Toggle(id: string, on: boolean, set: (on: boolean) => void) {
  return (
    <div key={`toggle:${id}`} class={`flex flex-row items-center w-9 h-5 p-[2px] rounded-full cursor-pointer shrink-0 ${on ? "bg-accent justify-end" : "bg-selected justify-start"}`} onClick={() => set(!on)}>
      <div class="size-4 rounded-full bg-white shadow-sm" />
    </div>
  );
}

function Row(id: string, title: string, detail: string, end: Child, start: Child = null) {
  return (
    <div key={id} class="flex flex-row items-center gap-3 py-2">
      {start}
      <div class="flex flex-col flex-1 min-w-0">
        <div class="text-sm text-foreground truncate">{title}</div>
        {detail ? <div class="text-xs text-muted">{detail}</div> : null}
      </div>
      {end}
    </div>
  );
}

export default function Panel(_props: {}, cx: ViewContext<{}>) {
  const store = appStore();
  const [pairing, setPairing] = cx.useState<string | null>(null);
  const [code, setCode] = cx.useState("");
  const watching = cx.useRef(false);
  if (!watching.current) {
    watching.current = true;
    store.watch(() => cx.notify());
  }
  const connect = async (machine: Machine, typed: string) => {
    const outcome = await store.connect(machine, typed);
    setPairing(outcome === "code" ? machine.id : null);
    setCode("");
  };
  const button = (machine: Machine) => (
    <div key="connect" class={store.busy.has(machine.id) ? QUIET : PRIMARY} onClick={() => void connect(machine, "")}>{store.busy.has(machine.id) ? "Connecting…" : "Connect"}</div>
  );

  const linked = (machine: Linked) => (
    <div key={machine.id} class="flex flex-col">
      {Row(
        machine.id,
        machine.label,
        store.note(machine) || (machine.state === "online" ? `${PLACES[machine.kind]} · ${machine.threads.length} threads` : STATES[machine.state]),
        <div class="flex flex-row items-center gap-2 shrink-0">
          {machine.state === "expired" ? button(machine) : Toggle(machine.id, machine.sync, (on) => store.setSync(machine.id, on))}
          <div key="remove" class="flex items-center justify-center size-6 rounded-full cursor-pointer hover:bg-surface-hover" onClick={() => void store.remove(machine.id)}>
            <Icon name="minus.circle" size={14} />
          </div>
        </div>,
        <Icon name={ICONS[machine.kind]} size={18} />,
      )}
      {pairing === machine.id ? entry(machine) : null}
    </div>
  );
  const entry = (machine: Machine) => (
    <div key={`code:${machine.id}`} class="flex flex-row items-center gap-2 pb-2">
      <TextInput value={code} placeholder="Code from t3 pair" onChange={setCode} onSubmit={(typed) => void connect(machine, typed)} class="flex-1 h-7 px-2 rounded-md border border-border text-sm" />
      <div key="go" class={PRIMARY} onClick={() => void connect(machine, code)}>Pair</div>
    </div>
  );
  const found = (machine: Machine) => (
    <div key={`found:${machine.id}`} class="flex flex-col">
      {Row(
        machine.id,
        machine.label,
        store.note(machine) || PLACES[machine.kind],
        button(machine),
        <Icon name={ICONS[machine.kind]} size={18} />,
      )}
      {pairing === machine.id ? entry(machine) : null}
    </div>
  );

  const choices = store.choices();
  return (
    <ScrollView class="size-full">
      <div class="flex flex-col gap-5 p-4 text-foreground">
        <div key="top" class="flex flex-row items-center justify-between">
          <div class="px-1 text-sm font-semibold">Settings</div>
          <div key="close" class="flex items-center justify-center size-6 rounded-full cursor-pointer hover:bg-surface-hover" onClick={() => store.closePanel()}>
            <Icon name="xmark" size={12} />
          </div>
        </div>
        {store.machines.length ? Card(store.glass, "Machines", "", store.machines.map(linked)) : null}
        {Card(
          store.glass,
          store.machines.length ? "Add a machine" : "Connect T3 Code",
          "On another machine, run t3 pair to get a code. T3 Connect machines open at app.t3.codes.",
          <div class="flex flex-col">
            {choices.map(found)}
            {Row("search", store.searching ? "Looking for machines…" : choices.length ? "Don't see it?" : "No other machines found", "", <div key="look" class={QUIET} onClick={() => void store.search()}>Look again</div>)}
          </div>,
        )}
        {Card(
          store.glass,
          "Sidebar",
          store.sidebarProblem || "Drag a thread to Pinned, Active or Settled to change it in T3 Code. Working threads return to Working.",
          <div class="flex flex-col">
            {Row("on", "Show threads in the sidebar", "", Toggle("on", store.on, (on) => store.setOn(on)))}
            {SECTIONS.map((section) => Row(section, TITLES[section], "", Toggle(section, !store.hidden.includes(section), (show) => store.setShown(section, show))))}
            {Row("archive", "Removing a thread archives it", "The first ✕ closes its page, the second removes it.", Toggle("archive", store.closeArchives, (on) => store.setCloseArchives(on)))}
          </div>,
        )}
        {store.spaces.length > 1
          ? Card(
              store.glass,
              "Space",
              "",
              store.spaces.map((space) => (
                <div key={space.id} class="cursor-pointer" onClick={() => store.setSpace(space.id)}>
                  {Row(space.id, space.name, "", store.space === space.id ? <Icon name="checkmark" size={14} /> : null)}
                </div>
              )),
            )
          : null}
        <div class="flex flex-row gap-2">
          <div key="new" class={PRIMARY} onClick={() => void store.newThread()}>New thread</div>
          <div key="sync" class={QUIET} onClick={() => store.syncNow()}>Sync now</div>
        </div>
      </div>
    </ScrollView>
  );
}
