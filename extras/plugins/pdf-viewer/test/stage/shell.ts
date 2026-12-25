type Props = Record<string, unknown>;
export type Node = { type: string; props: Props; key: string | null };
type Component = (props: Props, cx: unknown) => unknown;

let hooks: unknown[] = [];
let index = 0;

export const cx = {
  viewId: 1,
  props: {},
  notify() {},
  useState(initial: unknown) {
    const slot = index++;
    if (slot >= hooks.length) hooks.push(typeof initial === "function" ? initial() : initial);
    return [hooks[slot], (next: unknown) => void (hooks[slot] = typeof next === "function" ? next(hooks[slot]) : next)];
  },
  useRef(initial: unknown) {
    const slot = index++;
    if (slot >= hooks.length) hooks.push({ current: initial });
    return hooks[slot];
  },
};

export function begin(): void {
  index = 0;
}

export function reset(): void {
  hooks = [];
  index = 0;
}

export function isNode(value: unknown): value is Node {
  return typeof value === "object" && value !== null && "type" in value && "props" in value;
}

export const Fragment = (props: Props) => props.children;

export function jsx(type: string | Component, props: Props, key?: unknown): unknown {
  if (typeof type === "string") return { type, props, key: key === undefined ? null : String(key) };
  const made = type(props, cx);
  return key !== undefined && isNode(made) ? { ...made, key: String(key) } : made;
}

function widget(type: string, exposed: object = {}): Component {
  return Object.assign((props: Props) => ({ type, props, key: null }), exposed);
}

export const Animated = widget("Animated");
export const Canvas = widget("Canvas");
export const Icon = widget("Icon");
export const LiquidGlass = widget("LiquidGlass");
export const ScrollView = widget("ScrollView");
export const SelectableText = process.env.STAGE_SELECTS ? widget("SelectableText") : undefined;
export const TextInput = widget("TextInput");
