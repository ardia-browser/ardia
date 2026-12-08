import { useEffect, useState, type ComponentProps, type ReactNode } from "react";
import { StyleSheet } from "react-native";
import Animated, { Easing, runOnJS, useAnimatedStyle, useReducedMotion, useSharedValue, withTiming } from "react-native-reanimated";
import { usePreferences } from "../../state/settings/store";
import { SystemGlass, systemGlassIsNative } from "../../platform/systemGlass";
import { inkOnGlass } from "./barGlassRules";
import { BarGlyphTintProvider, useBarTint, useBarTintScope } from "./barTint";
import { carriedFadeMs, carriedTravel, chromeUsesSystemGlass, systemGlassRadius } from "./chromeGlassRules";
import { ChromeSurface, SurfaceInkProvider, useDesign, useTheme } from "../ui";
import type { ChromeStyle } from "../../lib/appearance";

export function useChromeSystemGlass(previewed?: ChromeStyle) {
  return chromeUsesSystemGlass(systemGlassIsNative(), useDesign(), usePreferences((p) => p.interfaceStyle), previewed);
}

type ShownEnd = (event: { nativeEvent: { shown: boolean } }) => void;

export type ChromeGlassProps = Omit<ComponentProps<typeof ChromeSurface>, "glassTint"> & { tint?: string | null; nativeID?: string };

export function ChromeGlass({ tint, nativeID, ...props }: ChromeGlassProps) {
  const theme = useTheme();
  const native = useChromeSystemGlass(props.surface);
  const [glassDark, setGlassDark] = useState<boolean | null>(null);
  const incognito = props.incognito ?? false;
  const side = useBarTint("side", incognito);
  const barTint = useBarTintScope() === "bar";
  if (!native) return <ChromeSurface {...props} glassTint={tint === null ? null : undefined} />;
  const glassTint = barTint && tint === undefined ? side.glass : tint;
  const carries = props.carriesContent === true && props.shown !== undefined;
  const ink = (
    <SurfaceInkProvider dark={inkOnGlass(incognito, glassDark, theme.dark)}>
      <BarGlyphTintProvider color={barTint ? side.glyph : null}>{props.children}</BarGlyphTintProvider>
    </SurfaceInkProvider>
  );
  const glass = (
    <SystemGlass
      testID={props.testID}
      nativeID={nativeID}
      collapsable={false}
      style={props.style}
      interactive={props.interactive ?? true}
      incognito={incognito}
      tint={incognito ? undefined : (glassTint ?? undefined)}
      radius={systemGlassRadius(props.shape, props.cornerRadius)}
      shown={props.shown ?? true}
      shownMs={props.shownMs ?? 0}
      onInkChange={(event) => setGlassDark(event.nativeEvent.dark)}
    >
      {carries ? (
        <CarriedContent shown={props.shown ?? true} shownMs={props.shownMs} fadesWithReduceMotion={props.fadesWithReduceMotion ?? false} onShownEnd={props.onShownEnd}>
          {ink}
        </CarriedContent>
      ) : (
        ink
      )}
    </SystemGlass>
  );
  if (!carries || !props.shownTravel) return glass;
  return (
    <Travels shown={props.shown ?? true} shownMs={props.shownMs} travel={props.shownTravel}>
      {glass}
    </Travels>
  );
}

function useShownProgress(shown: boolean, shownMs: number | undefined, fadesWithReduceMotion: boolean, onShownEnd?: ShownEnd) {
  const progress = useSharedValue(shown ? 1 : 0);
  const reduced = useReducedMotion();
  useEffect(() => {
    const ended = (finished?: boolean) => {
      "worklet";
      if (finished && onShownEnd) runOnJS(onShownEnd)({ nativeEvent: { shown } });
    };
    progress.value = withTiming(shown ? 1 : 0, { duration: carriedFadeMs(shownMs, reduced, fadesWithReduceMotion), easing: shown ? Easing.out(Easing.quad) : Easing.in(Easing.quad) }, ended);
  }, [shown]);
  return progress;
}

function CarriedContent({ shown, shownMs, fadesWithReduceMotion, onShownEnd, children }: { shown: boolean; shownMs?: number; fadesWithReduceMotion: boolean; onShownEnd?: ShownEnd; children: ReactNode }) {
  const progress = useShownProgress(shown, shownMs, fadesWithReduceMotion, onShownEnd);
  const faded = useAnimatedStyle(() => ({ opacity: progress.value }));
  return (
    <Animated.View collapsable={false} pointerEvents={shown ? "box-none" : "none"} accessibilityElementsHidden={!shown} importantForAccessibility={shown ? "auto" : "no-hide-descendants"} style={[styles.carried, faded]}>
      {children}
    </Animated.View>
  );
}

function Travels({ shown, shownMs, travel, children }: { shown: boolean; shownMs?: number; travel: number; children: ReactNode }) {
  const reduced = useReducedMotion();
  const progress = useShownProgress(shown, shownMs, false);
  const moved = useAnimatedStyle(() => ({ transform: [{ translateY: reduced ? 0 : carriedTravel(progress.value, travel) }] }), [reduced, travel]);
  return (
    <Animated.View collapsable={false} pointerEvents="box-none" style={[styles.carried, moved]}>
      {children}
    </Animated.View>
  );
}

const styles = StyleSheet.create({
  carried: { flex: 1, alignSelf: "stretch" },
});
