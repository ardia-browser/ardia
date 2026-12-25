import { COMMANDS, chordLabel, commandFor, hasCustomKeys, keysFor } from "../shortcuts.ts";
import type { Command } from "../shortcuts.ts";
import type { Registry } from "../store.ts";
import type { SetUi, Ui } from "../view-state.ts";
import { Button, Group, IconButton, KeyCap, Press, Sheet, TEXT } from "../ui/index.ts";
import type { Room } from "../ui/index.ts";

const GROUPS: Array<{ id: Command["group"]; title: string }> = [
  { id: "tools", title: "Tools" },
  { id: "edit", title: "Edit" },
  { id: "view", title: "View" },
];

function Keys(props: { registry: Registry; command: Command; ui: Ui; setUi: SetUi; mac: boolean }) {
  const { registry, command, ui, setUi, mac } = props;
  const recording = ui.recording === command.id;
  const conflict = recording ? ui.conflict : null;
  const holder = conflict ? commandFor(conflict, registry.bindings) : null;
  const keys = keysFor(command, registry.bindings);
  const start = () => setUi({ recording: recording ? null : command.id, conflict: null });
  return (
    <div class="flex flex-col">
      <div class="flex flex-row items-center gap-2 h-9 pl-3 pr-2">
        <div class={`flex-1 min-w-0 truncate ${TEXT.body}`}>{command.label}</div>
        {hasCustomKeys(command, registry.bindings) && !recording ? <IconButton id={`keys-reset-${command.id}`} icon="arrow.counterclockwise" size="s" onClick={() => registry.restoreKeys(command.id)} /> : null}
        <Press id={`keys-${command.id}`} class={`flex flex-row items-center gap-1 h-7 px-1 rounded-lg border ${recording ? "border-accent" : "border-transparent"}`} wash={recording ? "on" : "rest"} onPress={start}>
          {recording ? <div class="px-1.5 text-[11px] font-medium text-accent whitespace-nowrap">{conflict ? chordLabel(conflict, mac) : "Press keys…"}</div> : null}
          {!recording && !keys.length ? <div class={`px-1.5 ${TEXT.caption}`}>None</div> : null}
          {recording ? null : keys.map((key) => <KeyCap text={chordLabel(key, mac)} />)}
        </Press>
      </div>
      {conflict && holder ? (
        <div class="flex flex-row items-center gap-2 h-9 pl-3 pr-2 bg-danger/8">
          <div class="flex-1 min-w-0 truncate text-[12px] text-danger">{`${chordLabel(conflict, mac)} is used by ${holder.label}`}</div>
          <Button id="keys-cancel" label="Cancel" kind="quiet" small onClick={() => setUi({ recording: null, conflict: null })} />
          <Button
            id="keys-replace"
            label="Replace"
            small
            onClick={() => {
              registry.bindKey(command.id, conflict);
              setUi({ recording: null, conflict: null });
            }}
          />
        </div>
      ) : null}
    </div>
  );
}

export function ShortcutsSheet(props: { registry: Registry; ui: Ui; setUi: SetUi; mac: boolean; room: Room; onClose: () => void }) {
  const { registry, ui } = props;
  const custom = Object.keys(registry.bindings).length > 0;
  return (
    <Sheet
      id="shortcuts"
      title="Keyboard Shortcuts"
      width={460}
      height={600}
      room={props.room}
      cancel={null}
      extra={
        <Button
          id="keys-defaults"
          label="Reset to Defaults"
          kind="link"
          small
          disabled={!custom}
          onClick={() => {
            registry.restoreKeys(null);
            props.setUi({ recording: null, conflict: null });
          }}
        />
      }
      primary={{ label: "Done", onPress: props.onClose }}
      onClose={props.onClose}
    >
      <div class={`leading-normal ${TEXT.quiet}`}>{ui.recording ? "Press the new shortcut. Delete leaves it without one, and Esc cancels." : "Click a shortcut to change it."}</div>
      {GROUPS.map((group) => (
        <Group title={group.title} rows={COMMANDS.filter((command) => command.group === group.id).map((command) => <Keys registry={registry} command={command} ui={ui} setUi={props.setUi} mac={props.mac} />)} />
      ))}
    </Sheet>
  );
}
