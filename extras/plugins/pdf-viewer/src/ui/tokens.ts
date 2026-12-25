export const TEXT = {
  display: "text-[22px] font-semibold text-foreground",
  title: "text-[15px] font-semibold text-foreground",
  body: "text-[13px] text-foreground",
  strong: "text-[13px] font-medium text-foreground",
  label: "text-[12px] font-medium text-foreground whitespace-nowrap",
  value: "text-[12px] text-foreground",
  quiet: "text-[12px] text-muted",
  caption: "text-[11px] text-muted",
  heading: "text-[11px] font-semibold text-muted",
  tiny: "text-[10px] leading-[12px] text-muted",
};

export const WASH = {
  rest: "cursor-pointer hover:bg-foreground/8 active:bg-foreground/12",
  on: "cursor-pointer bg-accent/16 hover:bg-accent/22 active:bg-accent/26",
  lit: "cursor-pointer hover:bg-accent/8 active:bg-accent/12",
  off: "cursor-default opacity-35",
  none: "cursor-pointer",
};

export const CONTAIN = "overscroll-contain";

export const CORNER = { mark: "rounded", row: "rounded-md", control: "rounded-lg", card: "rounded-xl", sheet: "rounded-2xl", capsule: "rounded-full" };

export const SURFACE = {
  bar: { tint: 0.84, under: 0.4, radius: 20, shadow: "shadow-lg" },
  pill: { tint: 0.84, under: 0.5, radius: 18, shadow: "shadow-lg" },
  toast: { tint: 0.84, under: 0.65, radius: 20, shadow: "shadow-lg" },
  popover: { tint: 0.8, under: 0.65, radius: 12, shadow: "shadow-xl" },
  panel: { tint: 0.8, under: 0.7, radius: 16, shadow: "shadow-xl" },
  sidebar: { tint: 0.86, under: 0.85, radius: 16, shadow: "shadow-xl" },
  sheet: { tint: 0.88, under: 0.86, radius: 16, shadow: "shadow-2xl" },
};
export type SurfaceRole = keyof typeof SURFACE;

export const BAR = { height: 40, button: 30, glyph: 15, gap: 2, pad: 5, rule: 13, top: 12, drop: 46 };
export const CARD = `${CORNER.card} bg-subtle border border-border`;
export const FIELD = `h-8 px-2.5 ${CORNER.control} bg-background/50 border text-[13px]`;
export const AREA = `px-2 ${CORNER.control} bg-background/50 border text-[13px]`;

export const MOTION = {
  morph: { easing: "ease-out", durationMs: 200 },
  unfold: { easing: "ease-out", durationMs: 240 },
  enter: { easing: "ease-out", durationMs: 140 },
  leave: { easing: "ease-out", durationMs: 100 },
  swap: { easing: "ease-out", durationMs: 70 },
  slide: { easing: "spring", stiffness: 520, damping: 46 },
  panel: { easing: "spring", stiffness: 420, damping: 41 },
  still: { easing: "ease-out", durationMs: 1 },
} as const;
