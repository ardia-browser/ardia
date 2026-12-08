import { useState, type ComponentProps, type ReactNode } from "react";
import type { StyleProp, ViewStyle } from "react-native";
import { usePreferences } from "../../state/settings/store";
import { GlassGroup, glassGroupIsNative, SystemGlass, systemGlassIsNative } from "../../platform/systemGlass";
import { barUsesSystemGlass, inkOnGlass, type PlusTint } from "./barGlassRules";
import { BarGlyphTintProvider, useBarTint, useBarTintScope } from "./barTint";
import { ChromeSurface, floatingBarLayout, SurfaceInkProvider, useDesign, useTheme } from "../ui";

export const BAR_GLASS_MERGE = 12;

export const barMergeTravel = (progress: number) => {
  "worklet";
  return Math.min(Math.max(progress, 0), 1) * (floatingBarLayout.control + floatingBarLayout.gap);
};

export function useBarSystemGlass() {
  return barUsesSystemGlass(systemGlassIsNative(), useDesign(), usePreferences((p) => p.interfaceStyle));
}

export const usePlusTint = (incognito: boolean): PlusTint => useBarTint("plus", incognito);

type BarGlassProps = Omit<ComponentProps<typeof ChromeSurface>, "children" | "glassTint"> & { tint?: string | null; children?: ReactNode };

export function BarGlass({ tint, ...props }: BarGlassProps) {
  const theme = useTheme();
  const native = useBarSystemGlass();
  const [glassDark, setGlassDark] = useState<boolean | null>(null);
  const incognito = props.incognito ?? false;
  const side = useBarTint("side", incognito);
  const untinted = useBarTintScope() === "untinted";
  const glassTint = tint === undefined ? side.glass : tint;
  if (!native) return <ChromeSurface {...props} glassTint={untinted || tint === null ? null : undefined} />;
  return (
    <SystemGlass
      testID={props.testID}
      collapsable={false}
      style={props.style}
      interactive={props.interactive ?? true}
      incognito={incognito}
      tint={incognito ? undefined : (glassTint ?? undefined)}
      shown={props.shown ?? true}
      shownMs={props.shownMs ?? 0}
      onInkChange={(event) => setGlassDark(event.nativeEvent.dark)}
    >
      <SurfaceInkProvider dark={inkOnGlass(incognito, glassDark, theme.dark)}>
        <BarGlyphTintProvider color={tint === undefined ? side.glyph : null}>{props.children}</BarGlyphTintProvider>
      </SurfaceInkProvider>
    </SystemGlass>
  );
}

export function BarGlassGroup({ incognito = false, followsPageEdge = false, style, children }: { incognito?: boolean; followsPageEdge?: boolean; style?: StyleProp<ViewStyle>; children: ReactNode }) {
  const native = useBarSystemGlass() && glassGroupIsNative();
  if (!native) return <>{children}</>;
  return (
    <GlassGroup testID="barGlassGroup" collapsable={false} spacing={BAR_GLASS_MERGE} incognito={incognito} followsPageEdge={followsPageEdge} style={style}>
      {children}
    </GlassGroup>
  );
}
