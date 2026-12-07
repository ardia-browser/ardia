import { useEffect, useMemo, useRef } from "react";
import { StyleSheet, View } from "react-native";
import { Gesture } from "react-native-gesture-handler";
import Animated, { cancelAnimation, useAnimatedStyle, useSharedValue, withDelay, withSpring, withTiming, type SharedValue } from "react-native-reanimated";
import { scheduleOnRN } from "react-native-worklets";
import { haptics } from "../../state/app/haptics";
import { selectProfile } from "../../state/sync/actions";
import type { SyncedProfile } from "../../state/sync/store";
import { countUsage } from "../../state/telemetry/telemetry";
import { SPACE_PAGING, spaceAimedAt, spacePageOffset, spacePageTarget } from "../../lib/spacePaging";
import { spaceColor } from "../ui";

const SETTLE = { duration: 350, dampingRatio: 1 } as const;
const LEAVE = { duration: 260, dampingRatio: 1, overshootClamping: true } as const;
const DOTS_IN = { duration: 120 } as const;
const DOTS_OUT = { duration: 220 } as const;
const STRANDED_MS = 900;

export type SpacePager = { shift: SharedValue<number>; dots: SharedValue<number>; gesture: ReturnType<typeof Gesture.Pan>; entered: (from: string | null, to: string | null) => boolean };

export function useSpacePager(spaces: readonly SyncedProfile[], current: string | null, width: number, enabled: boolean, reduceMotion: boolean): SpacePager {
  const shift = useSharedValue(0);
  const dots = useSharedValue(0);
  const aimed = useSharedValue(-1);
  const ids = useMemo(() => spaces.map((space) => space.syncId), [spaces]);
  const index = Math.max(ids.indexOf(current ?? ""), 0);
  const count = ids.length;
  const stranded = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => () => {
    if (stranded.current) clearTimeout(stranded.current);
  }, []);

  const land = (target: number) => {
    const id = ids[target];
    if (!id) return;
    countUsage("spaces_picked");
    selectProfile(id);
    if (stranded.current) clearTimeout(stranded.current);
    stranded.current = setTimeout(() => {
      stranded.current = null;
      if (Math.abs(shift.value) > 1) shift.value = withSpring(0, SETTLE);
    }, STRANDED_MS);
  };
  const tick = () => haptics.tick();

  const gesture = useMemo(
    () =>
      Gesture.Pan()
        .enabled(enabled && count > 1)
        .maxPointers(1)
        .activeOffsetX([-SPACE_PAGING.activation, SPACE_PAGING.activation])
        .failOffsetY([-SPACE_PAGING.verticalFail, SPACE_PAGING.verticalFail])
        .onStart(() => {
          cancelAnimation(shift);
          cancelAnimation(dots);
          aimed.value = index;
          dots.value = withTiming(1, DOTS_IN);
        })
        .onUpdate((event) => {
          if (!reduceMotion) shift.value = spacePageOffset(event.translationX, index, count, width);
          const aim = spaceAimedAt(event.translationX, index, count, width);
          if (aim !== aimed.value) {
            aimed.value = aim;
            scheduleOnRN(tick);
          }
        })
        .onEnd((event) => {
          const target = spacePageTarget(event.translationX, event.velocityX, index, count, width);
          dots.value = withDelay(SPACE_PAGING.dotsHoldMs, withTiming(0, DOTS_OUT));
          if (target !== aimed.value) scheduleOnRN(tick);
          if (target === index) {
            shift.value = withSpring(0, { ...SETTLE, velocity: event.velocityX });
            return;
          }
          if (reduceMotion) {
            scheduleOnRN(land, target);
            return;
          }
          shift.value = withSpring(target > index ? -width : width, { ...LEAVE, velocity: event.velocityX }, (finished) => {
            if (finished) scheduleOnRN(land, target);
          });
        }),
    [enabled, count, index, width, reduceMotion, ids],
  );

  const entered = (from: string | null, to: string | null) => {
    const was = ids.indexOf(from ?? "");
    const now = ids.indexOf(to ?? "");
    if (stranded.current) clearTimeout(stranded.current);
    stranded.current = null;
    if (was < 0 || now < 0 || was === now) {
      shift.value = 0;
      return false;
    }
    cancelAnimation(dots);
    dots.value = withTiming(1, DOTS_IN);
    dots.value = withDelay(SPACE_PAGING.dotsHoldMs, withTiming(0, DOTS_OUT));
    if (reduceMotion) {
      shift.value = 0;
      return false;
    }
    shift.value = now > was ? width : -width;
    shift.value = withSpring(0, SETTLE);
    return true;
  };

  return { shift, dots, gesture, entered };
}

export function SpaceDots({ spaces, current, dark, dots, top }: { spaces: readonly SyncedProfile[]; current: string | null; dark: boolean; dots: SharedValue<number>; top: number }) {
  const style = useAnimatedStyle(() => ({ opacity: dots.value }));
  if (spaces.length < 2) return null;
  const index = Math.max(spaces.findIndex((space) => space.syncId === current), 0);
  return (
    <Animated.View testID="deckSpaceDots" pointerEvents="none" accessibilityElementsHidden importantForAccessibility="no-hide-descendants" style={[styles.row, { top }, style]}>
      {spaces.map((space, dot) => {
        const tint = spaceColor(space.color);
        const ink = tint ? (dark ? tint.dark : tint.light) : dark ? "#FFFFFF" : "#000000";
        return <View key={space.syncId} style={[styles.dot, { backgroundColor: ink, opacity: dot === index ? 1 : 0.35 }, dot === index ? styles.current : null]} />;
      })}
    </Animated.View>
  );
}

const styles = StyleSheet.create({
  row: { position: "absolute", left: 0, right: 0, flexDirection: "row", justifyContent: "center", alignItems: "center", gap: 8, height: 12 },
  dot: { width: 7, height: 7, borderRadius: 3.5 },
  current: { width: 8, height: 8, borderRadius: 4 },
});
