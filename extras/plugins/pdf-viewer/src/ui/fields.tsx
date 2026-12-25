import { TextInput } from "ardia/widgets";
import { maskEdit, masked } from "../keys.ts";
import { middleTruncate } from "../look.ts";
import { Button } from "./buttons.tsx";
import { AREA, CORNER, FIELD, TEXT } from "./tokens.ts";

export function hostReports(widget: unknown, event: string): boolean {
  const events = (widget as { events?: unknown } | null)?.events;
  return Array.isArray(events) && events.includes(event);
}

export function hostWraps(): boolean {
  return hostReports(TextInput, "cancel");
}

const FACE = {
  form: FIELD,
  small: `h-7 px-2.5 ${CORNER.control} bg-background/50 border text-[12px]`,
  bar: `h-7 px-2.5 ${CORNER.capsule} bg-background/50 border text-[12px]`,
  bare: "h-7 px-1.5 border-0 text-[13px]",
};

type FieldProps = {
  value: string;
  placeholder: string;
  face?: keyof typeof FACE;
  invalid?: boolean;
  focus?: boolean;
  focusNonce?: number;
  secure?: boolean;
  onChange: (value: string) => void;
  onSubmit?: (value: string) => void;
  onCancel?: () => void;
};

function edge(props: FieldProps): string {
  return props.face === "bare" ? "" : props.invalid ? "border-danger" : props.face === "bar" ? "border-accent" : "border-border";
}

export function Field(props: FieldProps) {
  return (
    <TextInput
      class={`w-full ${FACE[props.face ?? "form"]} ${edge(props)}`}
      value={props.value}
      placeholder={props.placeholder}
      secure={props.secure === true}
      autoFocus={props.focus === true}
      focusNonce={props.focusNonce}
      onChange={(value: string) => props.onChange(value)}
      onSubmit={(value: string) => props.onSubmit?.(value)}
      onCancel={props.onCancel}
    />
  );
}

export function TextArea(props: FieldProps & { rows?: number; maxRows?: number }) {
  if (!hostWraps()) return <Field {...props} />;
  return (
    <TextInput
      class={`w-full ${AREA} ${edge(props)}`}
      multiline
      rows={props.rows ?? 3}
      maxRows={props.maxRows ?? 10}
      value={props.value}
      placeholder={props.placeholder}
      autoFocus={props.focus === true}
      focusNonce={props.focusNonce}
      onChange={(value: string) => props.onChange(value)}
      onSubmit={(value: string) => props.onSubmit?.(value)}
      onCancel={props.onCancel}
    />
  );
}

export function SecretField(props: FieldProps) {
  if (hostWraps()) return <Field {...props} secure />;
  return <Field value={masked(props.value)} placeholder={props.placeholder} invalid={props.invalid} onChange={(shown) => props.onChange(maskEdit(props.value, shown))} onSubmit={() => props.onSubmit?.(props.value)} />;
}

export function PathPicker(props: { id: string; path: string; empty: string; room?: number; action?: string; onPick: () => void }) {
  return (
    <div class="flex flex-row items-center gap-2 flex-1 min-w-0">
      <div class={`flex-1 min-w-0 truncate text-right ${props.path ? TEXT.value : TEXT.quiet}`}>{props.path ? middleTruncate(props.path, props.room ?? 34) : props.empty}</div>
      <Button id={`${props.id}-pick`} label={props.action ?? "Choose…"} small onClick={props.onPick} />
    </div>
  );
}
