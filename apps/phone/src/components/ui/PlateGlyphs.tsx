import type { ComponentProps } from "react";
import { Text } from "react-native";
import { BarPlusGlyph } from "./BarGlyphs";
import { useBarGlyphTint, useSurfaceInk } from "./surfaceInk";
import { Symbol } from "./Symbol";
import { SystemGlyph } from "./SystemGlyph";

export type PlateRole = "label" | "secondaryLabel" | "tertiaryLabel" | "headerText" | "foregroundPrimary" | "foregroundSecondary" | "toastLabel" | "toastDetail" | "rowIcon" | "foregroundTertiary";

export function PlateSymbol({ role = "label", ...props }: Omit<ComponentProps<typeof Symbol>, "color"> & { role?: PlateRole }) {
  const tint = useBarGlyphTint();
  const roles = useSurfaceInk().roles;
  return <Symbol {...props} color={tint ?? roles[role]} />;
}

export function PlateSystemGlyph({ role = "label", ...props }: Omit<ComponentProps<typeof SystemGlyph>, "color"> & { role?: PlateRole }) {
  const tint = useBarGlyphTint();
  const roles = useSurfaceInk().roles;
  return <SystemGlyph {...props} color={tint ?? roles[role]} />;
}

export function BarInkSymbol(props: Omit<ComponentProps<typeof Symbol>, "color">) {
  const tint = useBarGlyphTint();
  const chrome = useSurfaceInk().chrome;
  return <Symbol {...props} color={tint ?? chrome.foreground} />;
}

export function PlatePlusGlyph() {
  const tint = useBarGlyphTint();
  const roles = useSurfaceInk().roles;
  return <BarPlusGlyph color={tint ?? roles.label} />;
}

export function PlateText({ inkRole = "label", style, ...props }: ComponentProps<typeof Text> & { inkRole?: PlateRole }) {
  return <Text {...props} style={[style, { color: useSurfaceInk().roles[inkRole] }]} />;
}
