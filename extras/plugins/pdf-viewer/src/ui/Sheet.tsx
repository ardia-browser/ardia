import { Icon, ScrollView } from "ardia/widgets";
import { px } from "../look.ts";
import { claimPress, pressIsClaimed } from "../press.ts";
import { Button, IconButton } from "./buttons.tsx";
import { Glide, Presence } from "./motion.tsx";
import { Press } from "./Press.tsx";
import { CheckMark, Rule } from "./rows.tsx";
import { Card, Surface } from "./Surface.tsx";
import { CONTAIN, CORNER, MOTION, TEXT } from "./tokens.ts";

export type Room = { width: number; height: number };
export type Feedback = { tone: "busy" | "error" | "success" | "info"; title: string; detail?: string };
export type SheetAction = { label: string; disabled?: boolean; onPress: () => void };

const EDGE = 16;
const FEEDBACK_TONE = {
  busy: { icon: "hourglass", ink: "muted", plate: "bg-subtle border-border" },
  info: { icon: "info.circle", ink: "muted", plate: "bg-subtle border-border" },
  error: { icon: "exclamationmark.triangle", ink: "danger", plate: "bg-danger/10 border-danger/25" },
  success: { icon: "checkmark.circle.fill", ink: "success", plate: "bg-success/10 border-success/25" },
};

export function innerWidth(width: number, room: Room): number {
  return (room.width > 0 ? Math.min(width, room.width - 2 * EDGE) : width) - 42;
}

export function SheetStage(props: { open: boolean; onPress: () => void; onDismiss: () => void; children?: unknown }) {
  const { open } = props;
  return (
    <div key="sheet-stage" class="absolute inset-0">
      <Presence id="sheet-scrim" open={open} class="absolute inset-0">
        <div class="size-full bg-black/28" />
      </Presence>
      <Presence id="sheet-host" open={open} kind="panel" at={{ y: 0 }} away={{ y: 12 }} class="absolute left-0 right-0 h-full">
        <div
          class={`flex flex-col size-full ${CONTAIN}`}
          onMouseDown={() => {
            props.onPress();
            if (!pressIsClaimed()) props.onDismiss();
          }}
        >
          {props.children}
        </div>
      </Presence>
    </div>
  );
}

export function Sheet(props: {
  id: string;
  title: string;
  subtitle?: string;
  width: number;
  height: number;
  tallest?: number;
  room: Room;
  tabs?: unknown;
  fill?: boolean;
  feedback?: Feedback | null;
  primary: SheetAction;
  cancel?: string | null;
  extra?: unknown;
  onClose: () => void;
  children?: unknown;
}) {
  const { room, feedback } = props;
  const measured = room.width > 0 && room.height > 0;
  const width = measured ? Math.min(props.width, room.width - 2 * EDGE) : props.width;
  const limit = measured ? Math.max(200, room.height - 2 * EDGE) : Number.MAX_SAFE_INTEGER;
  const feedbackHeight = feedback ? (feedback.detail ? 60 : 44) : 0;
  const height = Math.min(limit, props.height + feedbackHeight);
  const tallest = Math.min(limit, Math.max(props.tallest ?? 0, height));
  const top = Math.max(EDGE, Math.round((room.height - tallest) * 0.42));
  return (
    <div class={`flex flex-col items-center size-full ${measured ? `pt-[${px(top)}]` : "justify-center"}`}>
      <Glide id={props.id} to={{ height }} motion={MOTION.panel} class={`shrink-0 w-[${px(width)}]`}>
        <div class="size-full" onMouseDown={() => claimPress()}>
          <Surface role="sheet" class="flex flex-col size-full">
            <div class="flex flex-row items-center justify-between gap-3 h-12 pl-5 pr-3 shrink-0">
              <div class="flex flex-row items-baseline gap-2 flex-1 min-w-0">
                <div class={`shrink-0 whitespace-nowrap ${TEXT.title}`}>{props.title}</div>
                {props.subtitle ? <div class={`flex-1 min-w-0 truncate ${TEXT.quiet}`}>{props.subtitle}</div> : null}
              </div>
              <IconButton id={`${props.id}-close`} icon="xmark" glyph={11} onClick={props.onClose} />
            </div>
            {props.tabs ? <div class="flex flex-row px-5 pb-3 shrink-0">{props.tabs}</div> : null}
            {props.fill ? (
              <div class="flex flex-col flex-1 min-h-0 px-5 pb-4 gap-3">{props.children}</div>
            ) : (
              <ScrollView key={`${props.id}-body`} direction="vertical" class="flex-1 min-h-0">
                <div class="flex flex-col gap-3 px-5 pb-4">{props.children}</div>
              </ScrollView>
            )}
            {feedback ? <FeedbackStrip feedback={feedback} /> : null}
            <Rule />
            <div class="flex flex-row items-center justify-between gap-3 h-14 px-5 shrink-0">
              <div class="flex flex-row items-center flex-1 min-w-0">{props.extra ?? null}</div>
              <div class="flex flex-row items-center gap-2 shrink-0">
                {props.cancel === null ? null : <Button id={`${props.id}-cancel`} label={props.cancel ?? "Cancel"} onClick={props.onClose} />}
                <Button id={`${props.id}-primary`} label={props.primary.label} kind="primary" disabled={props.primary.disabled} onClick={props.primary.onPress} />
              </div>
            </div>
          </Surface>
        </div>
      </Glide>
    </div>
  );
}

function FeedbackStrip(props: { feedback: Feedback }) {
  const { feedback } = props;
  const tone = FEEDBACK_TONE[feedback.tone];
  return (
    <div class="px-5 pb-3 shrink-0">
      <div class={`flex flex-row items-center gap-2.5 px-3 border ${CORNER.control} ${feedback.detail ? "h-12" : "h-8"} ${tone.plate}`}>
        <Icon name={tone.icon} size={13} color={tone.ink} />
        <div class="flex flex-col flex-1 min-w-0">
          <div class={`truncate ${TEXT.label}`}>{feedback.title}</div>
          {feedback.detail ? <div class={`truncate ${TEXT.caption}`}>{feedback.detail}</div> : null}
        </div>
      </div>
    </div>
  );
}

export function Lead(props: { text: string }) {
  return <div class={`leading-normal ${TEXT.quiet}`}>{props.text}</div>;
}

export function Group(props: { title?: string; aside?: string; rows: unknown[] }) {
  const rows = props.rows.filter((row) => row !== null && row !== undefined && row !== false);
  return (
    <div class="flex flex-col gap-1.5">
      {props.title || props.aside ? (
        <div class="flex flex-row items-center justify-between gap-2 px-1">
          <div class={TEXT.heading}>{props.title ?? ""}</div>
          {props.aside ? <div class={TEXT.caption}>{props.aside}</div> : null}
        </div>
      ) : null}
      <Card>
        {rows.map((row, index) => (
          <div key={`row-${index}`} class="flex flex-col">
            {index > 0 ? <Rule class="ml-3" /> : null}
            {row}
          </div>
        ))}
      </Card>
    </div>
  );
}

export function FormRow(props: { label: string; hint?: string; children?: unknown }) {
  return (
    <div class="flex flex-row items-center justify-between gap-3 min-h-[42px] pl-3 pr-[7px] py-[6px]">
      <div class="flex flex-col shrink-0">
        <div class={`whitespace-nowrap ${TEXT.body}`}>{props.label}</div>
        {props.hint ? <div class={TEXT.caption}>{props.hint}</div> : null}
      </div>
      <div class="flex flex-row items-center justify-end gap-2 flex-1 min-w-0">{props.children}</div>
    </div>
  );
}

export function CheckRow(props: { id: string; label: string; hint?: string; checked: boolean; onToggle: () => void }) {
  return (
    <Press id={props.id} class="flex flex-row items-center gap-2.5 min-h-[42px] px-3 py-[6px]" wash="none" onPress={() => props.onToggle()}>
      <CheckMark checked={props.checked} />
      <div class="flex flex-col flex-1 min-w-0">
        <div class={TEXT.body}>{props.label}</div>
        {props.hint ? <div class={TEXT.caption}>{props.hint}</div> : null}
      </div>
    </Press>
  );
}

export function RadioRow(props: { id: string; label: string; hint: string; aside?: unknown; checked: boolean; onSelect: () => void }) {
  return (
    <Press id={props.id} class="flex flex-row items-center gap-2.5 px-3 py-2.5" wash="none" onPress={() => props.onSelect()}>
      <CheckMark checked={props.checked} round />
      <div class="flex flex-col flex-1 min-w-0 gap-0.5">
        <div class={TEXT.strong}>{props.label}</div>
        <div class={TEXT.caption}>{props.hint}</div>
      </div>
      {props.aside ?? null}
    </Press>
  );
}

export function FileRow(props: { id: string; index: number; name: string; detail?: string; icon: string; first: boolean; last: boolean; onMove: (delta: -1 | 1) => void; onRemove: () => void }) {
  return (
    <div key={props.id} class={`flex flex-row items-center gap-2.5 h-10 pl-2.5 pr-1.5 hover:bg-foreground/5 ${CORNER.control}`}>
      <div class={`w-4 text-right ${TEXT.caption}`}>{`${props.index + 1}`}</div>
      <Icon name={props.icon} size={14} color="muted" />
      <div class="flex flex-col flex-1 min-w-0">
        <div class={`truncate ${TEXT.label}`}>{props.name}</div>
        {props.detail ? <div class={`truncate ${TEXT.caption}`}>{props.detail}</div> : null}
      </div>
      <div class="flex flex-row items-center shrink-0">
        <IconButton id={`${props.id}-up`} icon="chevron.up" size="s" disabled={props.first} onClick={() => props.onMove(-1)} />
        <IconButton id={`${props.id}-down`} icon="chevron.down" size="s" disabled={props.last} onClick={() => props.onMove(1)} />
        <IconButton id={`${props.id}-remove`} icon="xmark" size="s" onClick={() => props.onRemove()} />
      </div>
    </div>
  );
}
