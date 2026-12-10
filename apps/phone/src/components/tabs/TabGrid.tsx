import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type MutableRefObject } from "react";
import { haptics } from "../../state/app/haptics";
import { Platform, Pressable, StyleSheet, Text, View, type ViewInstance } from "react-native";
import { Gesture, GestureDetector } from "react-native-gesture-handler";
import Animated, { cancelAnimation, runOnJS, runOnUI, scrollTo, useAnimatedReaction, useAnimatedRef, useAnimatedScrollHandler, useAnimatedStyle, useSharedValue, withSpring, withTiming } from "react-native-reanimated";
import { TabDropView, tabDragAvailable, type TabDropPoint } from "@ardia/phone-native";
import { pullPagePose, type PullTarget } from "../../lib/deckPull";
import type { DeckGeometry } from "../../lib/deckGeometry";
import { shownTone } from "../../lib/pageTone";
import { useHeldDeckPicture, useHeldPageTone } from "../../state/browse/deckHold";
import { menuOpenedHaptic } from "../../state/browse/tabMenus";
import { display } from "../../state/search/omnibox";
import type { BrowserTab } from "../../state/tabs/tabModels";
import { isUnseenReceived } from "../../lib/tabFace";
import { capsule, ChromeSurface, controlSize, FadeView, font, shadowCss, smoothCorners, stroke, PlateSymbol, TabFace, Tappable, tabsMotion, usePressStyle, useBackdropDark, useTheme } from "../ui";
import { CardIcon, CardMenu, deckHeaderTitle, ReceivedBadge, type CardDrag, type Reads } from "./DeckCard";
import { CLOSE_TAB, tabCardAccess, tabCardTitle, tabCardTitleText } from "./tabCard";
import { nativeMenus } from "../ui/MenuTrigger";
import { spring } from "../ui/motion";
import { deckHeaderBottom } from "./DeckHeader";
import { centredGridOffset, tabGridCloseCenter, tabGridCloseSlot, tabGridColumns, tabGridCorner, tabGridInsets, tabGridLayout, tabGridMotion, tabGridStartOffset } from "./tabGridLayout";
import { movedOrder, TAB_GRID_SWIPE, tabGridContentHeight, tabGridFaceCenter, tabGridIndexAt, tabGridRowsShown, tabGridSpot, tabGridSwipeCloses, tabGridSwipeFade, type TabGridMetrics, type TabGridRows } from "./tabGridPlace";
import { deckPull, PULL_STAGE, releaseLiveDeckPreview } from "../../state/browse/deckPull";
import { deckTurn } from "../../state/browse/deckTurn";

export type GridFrame = { centerX: number; centerY: number; width: number; height: number; corner: number };

export type GridPlaces = { frameOf: (id: string) => GridFrame | null };

type Props = {
  tabs: readonly BrowserTab[];
  selectedId: string | null;
  geometry: DeckGeometry;
  reduceMotion: boolean;
  shown?: boolean;
  covering?: Reads<string>;
  places?: MutableRefObject<GridPlaces | null>;
  onFocusFrame?: (id: string, frame: GridFrame) => void;
  onOpen: (id: string) => void;
  onClose: (id: string) => void;
  onMove?: (id: string, before: string | null) => void;
};

type Leaving = { tab: BrowserTab; index: number; swiped: boolean };

type Drag = { id: string; to: number };

const NO_LEAVING: Leaving[] = [];

export function TabGrid({ tabs, selectedId, geometry: g, reduceMotion, shown = true, covering, places, onFocusFrame, onOpen, onClose, onMove }: Props) {
  const insets = tabGridInsets(g.safeTop, deckHeaderBottom(), g.height, g.barCenterY, controlSize.bar, g.safeSide);
  const columns = tabGridColumns(g.width - insets.side * 2, tabGridLayout.edge);
  const corner = tabGridCorner(g.screenCorner, tabGridLayout.edge);
  const aspect = g.width / Math.max(g.height, 1);
  const viewportTop = insets.top - tabGridLayout.topFade;
  const metrics = useMemo<TabGridMetrics>(
    () => ({ columns: columns.count, columnWidth: columns.width, columnSpacing: tabGridLayout.edge, side: insets.side, topPadding: tabGridCloseSlot.topPadding, bottomInset: insets.bottom, headerHeight: tabGridCloseSlot.side, headerGap: tabGridCloseSlot.cellSpacing, faceHeight: columns.width / Math.max(aspect, 0.01), rowSpacing: tabGridCloseSlot.rowSpacing }),
    [columns.count, columns.width, insets.side, insets.bottom, aspect],
  );
  const [drag, setDrag] = useState<Drag | null>(null);
  const [leaving, setLeaving] = useState<Leaving[]>(NO_LEAVING);
  const dragFrom = drag ? tabs.findIndex((tab) => tab.id === drag.id) : -1;
  const shownTabs = useMemo(() => (drag && dragFrom >= 0 ? movedOrder(tabs, dragFrom, drag.to) : tabs), [tabs, drag, dragFrom]);
  const wanted = selectedId && tabs.some((tab) => tab.id === selectedId) ? selectedId : (tabs[tabs.length - 1]?.id ?? null);
  const [focusId, setFocusId] = useState(wanted);
  if (!shown && focusId !== wanted) setFocusId(wanted);
  const [viewport, setViewport] = useState(() => Math.max(g.height - viewportTop, 1));
  const content = tabGridContentHeight(shownTabs.length, metrics);
  const [startOffset] = useState(() => {
    const focus = tabs.findIndex((tab) => tab.id === focusId);
    return tabGridStartOffset(focus, tabs.length, columns.count, metrics.headerHeight + metrics.headerGap + metrics.faceHeight, g.height - viewportTop, insets.bottom);
  });
  const scroll = useAnimatedRef<Animated.ScrollView>();
  const offset = useSharedValue(startOffset);
  const [rows, setRows] = useState<TabGridRows>(() => tabGridRowsShown(startOffset, viewport, tabs.length, metrics));
  const rowsKey = useRef(`${rows.first}:${rows.last}`);
  const showRows = useCallback(
    (at: number) => {
      const next = tabGridRowsShown(at, viewport, shownTabs.length, metrics);
      const key = `${next.first}:${next.last}`;
      if (key === rowsKey.current) return;
      rowsKey.current = key;
      setRows(next);
    },
    [viewport, shownTabs.length, metrics],
  );
  useLayoutEffect(() => showRows(offset.value), [showRows]);
  const stride = metrics.headerHeight + metrics.headerGap + metrics.faceHeight + metrics.rowSpacing;
  useAnimatedReaction(
    () => Math.floor(offset.value / Math.max(stride / 2, 1)),
    (step, was) => {
      if (was !== null && step !== was) runOnJS(showRows)(offset.value);
    },
    [stride, showRows],
  );
  const onScroll = useAnimatedScrollHandler({
    onScroll: (event) => {
      offset.value = event.contentOffset.y;
    },
    onBeginDrag: () => {
      releaseLiveDeckPreview(deckTurn.live.value);
    },
  });
  const frameAt = useCallback(
    (index: number, at: number): GridFrame => {
      const face = tabGridFaceCenter(index, metrics);
      return { centerX: face.x, centerY: viewportTop + face.y - at, width: metrics.columnWidth, height: metrics.faceHeight, corner };
    },
    [metrics, viewportTop, corner],
  );
  const latest = useRef({ shownTabs, frameAt });
  latest.current = { shownTabs, frameAt };
  useLayoutEffect(() => {
    if (!places) return;
    places.current = {
      frameOf: (id) => {
        const index = latest.current.shownTabs.findIndex((tab) => tab.id === id);
        return index < 0 ? null : latest.current.frameAt(index, offset.value);
      },
    };
    return () => {
      places.current = null;
    };
  }, [places]);
  const centred = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (shown) return;
    const index = focusId ? tabs.findIndex((tab) => tab.id === focusId) : -1;
    if (!focusId || index < 0) return;
    const spot = tabGridSpot(index, metrics);
    const at = centredGridOffset(spot.y, metrics.headerHeight + metrics.headerGap + metrics.faceHeight, viewport, content);
    if (centred.current !== focusId || Math.abs(offset.value - at) > 0.5) {
      centred.current = focusId;
      offset.value = at;
      runOnUI((to: number) => {
        "worklet";
        scrollTo(scroll, 0, to, false);
      })(at);
      showRows(at);
    }
    onFocusFrame?.(focusId, frameAt(index, at));
  }, [shown, focusId, tabs, metrics, viewport, content]);

  const leave = useCallback((tab: BrowserTab, swiped: boolean) => {
    const index = latest.current.shownTabs.findIndex((other) => other.id === tab.id);
    if (index < 0) return;
    setLeaving((now) => (now.some((card) => card.tab.id === tab.id) ? now : [...now, { tab, index, swiped }]));
    onClose(tab.id);
  }, [onClose]);
  const gone = useCallback((id: string) => setLeaving((now) => now.filter((card) => card.tab.id !== id)), []);
  useEffect(() => {
    if (!leaving.length) return;
    const alive = new Set(tabs.map((tab) => tab.id));
    if (leaving.some((card) => alive.has(card.tab.id))) setLeaving((now) => now.filter((card) => !alive.has(card.tab.id)));
  }, [tabs]);

  const draggable = Platform.OS === "ios" && !!onMove && tabDragAvailable() && nativeMenus();
  const dragState = useRef<Drag | null>(null);
  dragState.current = drag;
  const dropAt = (point: TabDropPoint) => {
    const from = latest.current.shownTabs.length;
    return tabGridIndexAt(point.x, point.y, from, metrics);
  };
  const autoScroll = useRef<ReturnType<typeof setInterval> | null>(null);
  const stopAutoScroll = () => {
    if (autoScroll.current !== null) clearInterval(autoScroll.current);
    autoScroll.current = null;
  };
  useEffect(() => stopAutoScroll, []);
  const edgeScroll = (y: number) => {
    const inView = y - offset.value;
    const speed = inView < DRAG_EDGE ? -DRAG_EDGE_STEP : inView > viewport - DRAG_EDGE ? DRAG_EDGE_STEP : 0;
    if (speed === 0) {
      stopAutoScroll();
      return;
    }
    if (autoScroll.current !== null) return;
    autoScroll.current = setInterval(() => {
      const to = Math.min(Math.max(offset.value + speed, 0), Math.max(content - viewport, 0));
      if (to === offset.value) return;
      runOnUI((next: number) => {
        "worklet";
        scrollTo(scroll, 0, next, false);
      })(to);
    }, DRAG_EDGE_MS);
  };
  const dragHandlers = useMemo<CardDrag | undefined>(
    () =>
      draggable
        ? {
            onStart: (id) => {
              const at = latest.current.shownTabs.findIndex((tab) => tab.id === id);
              if (at >= 0) setDrag({ id, to: at });
            },
            onEnd: () => {
              stopAutoScroll();
              setDrag(null);
            },
          }
        : undefined,
    [draggable],
  );
  const dragMoved = (point: TabDropPoint) => {
    const now = dragState.current;
    if (!now || now.id !== point.id) return;
    edgeScroll(point.y);
    const to = dropAt(point);
    if (to < 0 || to === now.to) return;
    haptics.tick();
    setDrag({ id: now.id, to });
  };
  const dropped = (point: TabDropPoint) => {
    stopAutoScroll();
    const now = dragState.current;
    if (!now || now.id !== point.id) return;
    const ids = latest.current.shownTabs.map((tab) => tab.id);
    const rest = ids.filter((id) => id !== now.id);
    const at = ids.indexOf(now.id);
    haptics.tap();
    onMove?.(now.id, rest[at] ?? null);
  };
  const landing = drag ? landingFor(drag.to, metrics) : null;

  const mounted: { tab: BrowserTab; index: number; leaving: Leaving | null }[] = [];
  const firstIndex = rows.first * metrics.columns;
  const lastIndex = (rows.last + 1) * metrics.columns - 1;
  shownTabs.forEach((tab, index) => {
    if ((index >= firstIndex && index <= lastIndex) || tab.id === drag?.id) mounted.push({ tab, index, leaving: null });
  });
  for (const card of leaving) if (!shownTabs.some((tab) => tab.id === card.tab.id)) mounted.push({ tab: card.tab, index: card.index, leaving: card });

  const cells = mounted.map(({ tab, index, leaving: going }) => (
    <TabGridTile
      key={tab.id}
      tab={tab}
      selected={tab.id === selectedId}
      index={index}
      metrics={metrics}
      corner={corner}
      aspect={aspect}
      reduceMotion={reduceMotion}
      lifted={tab.id === drag?.id}
      leaving={going}
      covering={covering}
      drag={dragHandlers}
      onOpen={onOpen}
      onLeave={leave}
      onGone={gone}
    />
  ));
  return (
    <FadeView testID="tabGrid" top={{ length: tabGridLayout.topFade }} style={[styles.viewport, { top: viewportTop }]}>
      <Animated.ScrollView
        bounces alwaysBounceVertical={false} overScrollMode="auto"
        testID="tabGridScroll"
        scrollsToTop={shown}
        ref={scroll}
        contentOffset={{ x: 0, y: startOffset }}
        onLayout={(event) => {
          const height = event.nativeEvent.layout.height;
          if (height > 0 && Math.abs(height - viewport) > 0.5) setViewport(height);
        }}
        onScroll={onScroll}
        scrollEventThrottle={16}
        showsVerticalScrollIndicator={false}
        keyboardShouldPersistTaps="handled"
        contentContainerStyle={{ height: content }}
      >
        {draggable ? (
          <TabDropView testID="tabGridDrop" style={styles.drop} landing={landing} onTabDragMove={dragMoved} onTabDrop={dropped} onTabDragExit={stopAutoScroll} onTabDropEnd={stopAutoScroll}>
            {cells}
          </TabDropView>
        ) : (
          <View style={styles.drop}>{cells}</View>
        )}
      </Animated.ScrollView>
    </FadeView>
  );
}

const landingFor = (index: number, metrics: TabGridMetrics) => {
  const face = tabGridFaceCenter(index, metrics);
  return { x: face.x, y: face.y, width: metrics.columnWidth };
};

type TileProps = {
  tab: BrowserTab;
  selected: boolean;
  index: number;
  metrics: TabGridMetrics;
  corner: number;
  aspect: number;
  reduceMotion: boolean;
  lifted: boolean;
  leaving: Leaving | null;
  covering?: Reads<string>;
  drag?: CardDrag;
  onOpen: (id: string) => void;
  onLeave: (tab: BrowserTab, swiped: boolean) => void;
  onGone: (id: string) => void;
};

const TabGridTile = memo(function TabGridTile({ tab, selected, index, metrics, corner, aspect, reduceMotion, lifted, leaving, covering, drag, onOpen, onLeave, onGone }: TileProps) {
  const theme = useTheme();
  const tone = shownTone(useHeldPageTone(tab.id), tab.themeColorHex);
  const picture = useHeldDeckPicture(tab, selected);
  const host = display(tab.url).host;
  const title = tabCardTitle(tab, host);
  const id = tab.id;
  const spot = tabGridSpot(index, metrics);
  const x = useSharedValue(spot.x);
  const y = useSharedValue(spot.y);
  const swipe = useSharedValue(0);
  const fade = useSharedValue(1);
  const placed = useRef(spot);
  useLayoutEffect(() => {
    if (placed.current.x === spot.x && placed.current.y === spot.y) return;
    placed.current = spot;
    if (reduceMotion) {
      x.value = withTiming(spot.x, { duration: tabsMotion.fade });
      y.value = withTiming(spot.y, { duration: tabsMotion.fade });
    } else {
      x.value = withSpring(spot.x, tabGridMotion.reflow);
      y.value = withSpring(spot.y, tabGridMotion.reflow);
    }
  }, [spot.x, spot.y, reduceMotion]);
  const width = metrics.columnWidth;
  const leavingNow = leaving !== null;
  const fadesOut = leavingNow && !leaving.swiped;
  useEffect(() => {
    if (!leaving || leaving.swiped) return;
    fade.value = withTiming(0, { duration: tabsMotion.fade }, (finished) => {
      if (finished) runOnJS(onGone)(id);
    });
  }, [leavingNow]);
  const leaveNow = () => onLeave(tab, false);
  const swiped = () => {
    haptics.tap();
    onLeave(tab, true);
  };
  const flown = () => onGone(id);
  const pan = useMemo(
    () =>
      Gesture.Pan()
        .withTestId("tabGridSwipe")
        .enabled(!leavingNow)
        .activeOffsetX([-TAB_GRID_SWIPE.activation, TAB_GRID_SWIPE.activation])
        .failOffsetY([-TAB_GRID_SWIPE.verticalFail, TAB_GRID_SWIPE.verticalFail])
        .onStart(() => {
          cancelAnimation(swipe);
          releaseLiveDeckPreview(deckTurn.live.value);
        })
        .onUpdate((event) => {
          swipe.value = event.translationX;
        })
        .onEnd((event, success) => {
          if (success && tabGridSwipeCloses(swipe.value, event.velocityX, width)) {
            const away = Math.sign(swipe.value) * (width * 2 + Math.abs(swipe.value));
            runOnJS(swiped)();
            swipe.value = reduceMotion
              ? withTiming(away, { duration: tabsMotion.fade }, (finished) => {
                  if (finished) runOnJS(flown)();
                })
              : withSpring(away, { ...TILE_FLY, velocity: event.velocityX, overshootClamping: true }, (finished) => {
                  if (finished) runOnJS(flown)();
                });
            return;
          }
          swipe.value = withSpring(0, { ...TILE_RETURN, velocity: event.velocityX });
        })
        .onFinalize((_event, success) => {
          if (!success && swipe.value !== 0) swipe.value = withSpring(0, TILE_RETURN);
        }),
    [leavingNow, width, reduceMotion],
  );
  const tileStyle = useAnimatedStyle(() => ({
    opacity: lifted ? 0 : fade.value * tabGridSwipeFade(swipe.value, width),
    transform: [{ translateX: x.value + swipe.value }, { translateY: y.value }, { scale: fadesOut ? 0.94 + 0.06 * fade.value : 1 }],
  }), [width, fadesOut, lifted]);
  const coverStyle = useAnimatedStyle(() => {
    const growing = deckPull.stage.value === PULL_STAGE.growing && deckPull.id.value === id;
    return { opacity: growing || (covering && covering.value === id) ? 0 : 1 };
  }, [covering, id]);
  const card = useRef<ViewInstance>(null);
  const cardPress = usePressStyle("icon");
  const fill = tone.top ?? theme.canvas;
  const deckDark = useBackdropDark("deck", false);
  const open = () => onOpen(id);
  const closeAt = tabGridCloseCenter(corner, tabGridLayout.closePlate) - tabGridCloseSlot.side / 2;
  return (
    <GestureDetector gesture={pan}>
      <Animated.View
        testID="tabGridCell"
        collapsable={false}
        pointerEvents={leavingNow ? "none" : "auto"}
        importantForAccessibility={leavingNow ? "no-hide-descendants" : "auto"}
        accessibilityElementsHidden={leavingNow}
        style={[styles.cell, { width }, tileStyle]}
      >
        <View testID="tabGridHeader" style={styles.header}>
          <CardIcon tab={tab} />
          <Text testID="tabGridTitle" {...tabCardTitleText} style={[font.footnote, styles.title, { color: theme.headerText }]}>
            {deckHeaderTitle(tab, title)}
          </Text>
        </View>
        <View testID="tabGridCardArea">
        <CardMenu testID="tabGridCardMenu" tab={tab} close={leaveNow} haptic={menuOpenedHaptic} drag={drag} style={{ borderRadius: corner }}>
          {({ onLongPress, openFor }) => (
            <Pressable
              ref={card}
              testID="tabGridCard"
              {...tabCardAccess({ tab, title, host, selected, open, close: leaveNow, menu: onLongPress && !nativeMenus() ? () => (openFor ? openFor(card.current) : onLongPress()) : undefined })}
              onPress={open}
              onLongPress={onLongPress}
              style={cardPress}
            >
              <Animated.View testID="tabGridFace" style={[styles.card, { width, height: width / aspect, borderRadius: corner, backgroundColor: fill, boxShadow: shadowCss("card", theme.dark) }, coverStyle]}>
                <TabFace tab={tab} title={title} host={host} tone={tone.top} roles={theme} paintedAs={`deck:${tab.id}`} picture={picture} />
                {isUnseenReceived(tab) ? <ReceivedBadge cardCorner={corner} /> : null}
                <View
                  testID="tabGridEdge"
                  pointerEvents="none"
                  style={[styles.edge, { borderRadius: corner }, selected ? { borderWidth: tabGridLayout.selectedEdge, borderColor: theme.spaceAccentGlyph } : { borderWidth: stroke.chrome, borderColor: theme.cardEdge }]}
                />
              </Animated.View>
            </Pressable>
          )}
        </CardMenu>
        <Tappable testID="tabGridClose" kind="icon" label={CLOSE_TAB} onPress={leaveNow} style={[styles.closeSlot, { top: closeAt, right: closeAt }]}>
          <ChromeSurface testID="tabGridClosePlate" shape="circle" cornerRadius={CLOSE_CORNER} dark={deckDark} style={styles.closePlate}>
            <PlateSymbol name="xmark" size={tabGridLayout.closeGlyph} role="secondaryLabel" />
          </ChromeSurface>
        </Tappable>
        </View>
      </Animated.View>
    </GestureDetector>
  );
});

export function GridGrowingTile({ tab, geometry: g }: { tab: BrowserTab | null; geometry: DeckGeometry }) {
  const theme = useTheme();
  const id = tab?.id ?? "";
  const growingPose = () => {
    "worklet";
    const target: PullTarget | null = deckPull.target.value;
    const growing = deckPull.stage.value === PULL_STAGE.growing && deckPull.id.value === id && !deckPull.pageLive.value && !deckPull.steady.value;
    if (!target || !growing || target.id !== id) return null;
    const pose = pullPagePose(target, deckPull.shrink.value);
    return { pose, scale: Math.max(pose.scale, 0.01) };
  };
  const style = useAnimatedStyle(() => {
    const grown = growingPose();
    if (!grown) return { opacity: 0, transform: [{ translateX: 0 }, { translateY: 0 }, { scale: 1 }] };
    return { opacity: 1, transform: [{ translateX: grown.pose.x - g.width / 2 }, { translateY: grown.pose.y - g.height / 2 }, { scale: grown.scale }] };
  }, [id, g.width, g.height]);
  const corner = useAnimatedStyle(() => {
    const grown = growingPose();
    return { borderRadius: grown ? grown.pose.corner / grown.scale : 0 };
  }, [id]);
  if (!tab) return null;
  return (
    <Animated.View testID="tabGridGrowing" pointerEvents="none" style={[styles.growing, { width: g.width, height: g.height, backgroundColor: theme.canvas }, style, corner]}>
      <GrowingFace tab={tab} />
    </Animated.View>
  );
}

function GrowingFace({ tab }: { tab: BrowserTab }) {
  const theme = useTheme();
  const tone = shownTone(useHeldPageTone(tab.id), tab.themeColorHex);
  const picture = useHeldDeckPicture(tab, false);
  const host = display(tab.url).host;
  return <TabFace tab={tab} title={tabCardTitle(tab, host)} host={host} tone={tone.top} roles={theme} paintedAs={`grow:${tab.id}`} picture={picture} />;
}

const CLOSE_CORNER = capsule(tabGridLayout.closePlate);
const TILE_FLY = spring(TAB_GRID_SWIPE.flyResponse, 1);
const TILE_RETURN = tabGridMotion.reflow;
const DRAG_EDGE = 72;
const DRAG_EDGE_STEP = 14;
const DRAG_EDGE_MS = 16;

const styles = StyleSheet.create({
  viewport: { position: "absolute", left: 0, right: 0, bottom: 0 },
  drop: { flex: 1 },
  cell: { position: "absolute", left: 0, top: 0, gap: tabGridCloseSlot.cellSpacing },
  header: { flexDirection: "row", alignItems: "center", gap: tabGridLayout.headerSpacing, height: tabGridCloseSlot.side },
  title: { flex: 1, fontWeight: "500" },
  closeSlot: { position: "absolute", width: tabGridCloseSlot.side, height: tabGridCloseSlot.side, alignItems: "center", justifyContent: "center" },
  closePlate: { width: tabGridLayout.closePlate, height: tabGridLayout.closePlate, alignItems: "center", justifyContent: "center", borderRadius: CLOSE_CORNER },
  card: { ...smoothCorners, overflow: "hidden" },
  edge: { position: "absolute", left: 0, right: 0, top: 0, bottom: 0, ...smoothCorners },
  growing: { position: "absolute", left: 0, top: 0, overflow: "hidden", ...smoothCorners },
});
