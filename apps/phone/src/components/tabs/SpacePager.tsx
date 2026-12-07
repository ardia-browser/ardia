import { useEffect, useMemo, useRef, type ComponentType, type ReactNode } from "react";
import { StyleSheet, View } from "react-native";
import { Gesture } from "react-native-gesture-handler";
import Animated, { cancelAnimation, runOnUI, useAnimatedStyle, useSharedValue, withDelay, withSpring, withTiming, type SharedValue } from "react-native-reanimated";
import { scheduleOnRN } from "react-native-worklets";
import { haptics } from "../../state/app/haptics";
import { labTrace } from "../../platform/lab";
import { useLookOf } from "../../state/sync/hooks";
import { selectProfile } from "../../state/sync/actions";
import type { SyncedProfile } from "../../state/sync/store";
import { countUsage } from "../../state/telemetry/telemetry";
import { useTabs } from "../../state/tabs/store";
import { recencyOrder, type BrowserTab } from "../../state/tabs/tabModels";
import { tabsInSpace } from "../../state/tabs/spaces";
import { initialDeckScroll, type DeckGeometry } from "../../lib/deckGeometry";
import { SPACE_PAGING, spaceAimedAt, spaceNeighbourShown, spacePageOffset, spacePageTarget, spaceShiftAfterEntering } from "../../lib/spacePaging";
import { DEFAULT_PROFILE_COLOR, PROFILE_PRESETS, ProfileLookContext, spaceColor } from "../ui";
import type { DeckMotion } from "./DeckCard";

const SETTLE = { duration: 350, dampingRatio: 1 } as const;
const LEAVE = { duration: 260, dampingRatio: 1, overshootClamping: true } as const;
const DOTS_IN = { duration: 120 } as const;
const DOTS_OUT = { duration: 220 } as const;
const STRANDED_MS = 900;
const PEEK_CARDS = 4;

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
      labTrace(`PAGELAB space swipe stranded: ${id} was picked but the deck still shows ${current ?? "none"} after ${STRANDED_MS} ms`);
      shift.value = withSpring(0, SETTLE);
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
          if (!reduceMotion) shift.value = withSpring(target > index ? -width : width, { ...LEAVE, velocity: event.velocityX });
          scheduleOnRN(land, target);
        }),
    [enabled, count, index, width, reduceMotion, ids],
  );

  const entered = (from: string | null, to: string | null) => {
    const was = ids.indexOf(from ?? "");
    const now = ids.indexOf(to ?? "");
    if (stranded.current) clearTimeout(stranded.current);
    stranded.current = null;
    if (was < 0 || now < 0 || was === now || reduceMotion) {
      runOnUI(() => {
        "worklet";
        cancelAnimation(shift);
        shift.value = 0;
      })();
      return false;
    }
    runOnUI((pageWidth: number, a: number, b: number) => {
      "worklet";
      cancelAnimation(shift);
      cancelAnimation(dots);
      shift.value = spaceShiftAfterEntering(shift.value, pageWidth, a, b);
      shift.value = withSpring(0, SETTLE);
      dots.value = withTiming(1, DOTS_IN);
      dots.value = withDelay(SPACE_PAGING.dotsHoldMs, withTiming(0, DOTS_OUT));
    })(width, was, now);
    return true;
  };

  return { shift, dots, gesture, entered };
}

export function spaceNeighbours(spaces: readonly SyncedProfile[], current: string | null): { before: SyncedProfile | null; after: SyncedProfile | null } {
  const at = Math.max(spaces.findIndex((space) => space.syncId === current), 0);
  return { before: spaces[at - 1] ?? null, after: spaces[at + 1] ?? null };
}

function useSpaceTabs(space: SyncedProfile | null): BrowserTab[] {
  const open = useTabs((s) => s.open);
  const spaces = useTabs((s) => s.spaces);
  return useMemo(() => (space ? recencyOrder([...tabsInSpace(open, { ...spaces, current: space.syncId })], null) : []), [open, spaces, space]);
}

type PeekProps = { space: SyncedProfile | null; side: -1 | 1; shift: SharedValue<number>; geometry: DeckGeometry; motion: DeckMotion; Card: ComponentType<PeekCardProps>; empty: ReactNode };

export type PeekCardProps = { tab: BrowserTab; index: number; geometry: DeckGeometry; motion: DeckMotion; onOpen: (index: number) => void; onClose: (index: number) => void; onCloseNow: (index: number) => void };

const ignore = () => undefined;

export function SpacePeek({ space, side, shift, geometry: g, motion, Card, empty }: PeekProps) {
  const tabs = useSpaceTabs(space);
  const ids = useMemo(() => tabs.map((tab) => tab.id), [tabs]);
  const orderIds = useSharedValue<readonly string[]>(ids);
  const scroll = useSharedValue(initialDeckScroll(ids.length));
  const shiftBy = useSharedValue(0);
  const fromSlots = useSharedValue({});
  const gap = useSharedValue(1);
  const dragIndex = useSharedValue(-1);
  const dragLift = useSharedValue(0);
  const leaving = useSharedValue({});
  const flyClock = useSharedValue(0);
  useEffect(() => {
    orderIds.value = ids;
    scroll.value = initialDeckScroll(ids.length);
  }, [ids, orderIds, scroll]);
  const peekMotion = useMemo<DeckMotion>(
    () => ({ ...motion, orderIds, scroll, shiftBy, fromSlots, gap, dragIndex, dragLift, leaving, flyClock }),
    [motion, orderIds, scroll, shiftBy, fromSlots, gap, dragIndex, dragLift, leaving, flyClock],
  );
  const style = useAnimatedStyle(() => {
    const seen = spaceNeighbourShown(shift.value, g.width, side);
    return { opacity: seen > 0 ? 1 : 0, transform: [{ translateX: shift.value + side * g.width }] };
  }, [side, g.width]);
  if (!space) return null;
  const first = Math.max(tabs.length - PEEK_CARDS, 0);
  return (
    <Animated.View testID={side < 0 ? "deckSpacePeekBefore" : "deckSpacePeekAfter"} pointerEvents="none" accessibilityElementsHidden importantForAccessibility="no-hide-descendants" style={[StyleSheet.absoluteFill, style]}>
      {tabs.length ? tabs.slice(first).map((tab, offset) => <Card key={tab.id} tab={tab} index={first + offset} geometry={g} motion={peekMotion} onOpen={ignore} onClose={ignore} onCloseNow={ignore} />) : empty}
    </Animated.View>
  );
}

export function SpaceBackdropBlend({ space, side, shift, width, children }: { space: SyncedProfile | null; side: -1 | 1; shift: SharedValue<number>; width: number; children: ReactNode }) {
  const look = useLookOf(space, PROFILE_PRESETS, DEFAULT_PROFILE_COLOR);
  const style = useAnimatedStyle(() => ({ opacity: spaceNeighbourShown(shift.value, width, side) }), [side, width]);
  if (!space) return null;
  return (
    <Animated.View testID={side < 0 ? "deckSpaceBackdropBefore" : "deckSpaceBackdropAfter"} pointerEvents="none" style={[StyleSheet.absoluteFill, style]}>
      <ProfileLookContext.Provider value={look}>{children}</ProfileLookContext.Provider>
    </Animated.View>
  );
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
