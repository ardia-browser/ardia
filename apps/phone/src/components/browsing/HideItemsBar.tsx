import { StyleSheet, Text, useWindowDimensions, View } from "react-native";
import Animated, { FadeIn, ReduceMotion } from "react-native-reanimated";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { actionWords, dismissWords } from "../../lib/sharedWords";
import { cancelHidingItems, finishHidingItems, hideSelectedItem, narrowHiddenSelection, undoHiddenItem, widenHiddenSelection } from "../../state/page/actions";
import { hideItemsBarStacked } from "../../state/page/hideItems";
import { browseLayout, font, MaterialIconButton, slopToReach, space, Symbol, Tappable, useReduceMotion, useTheme, type SymbolName } from "../ui";
import { MaterialBottomBarSurface } from "../ui/MaterialBottomBar";
import { useMaterialBack } from "../ui/MaterialSurfaces";
import { useMaterialTheme } from "../ui/materialTheme";
import { materialBottomBar, materialShape, materialSize, materialType } from "../ui/materialTokens";
import { findBarEntrance, riseIn } from "./FindBar";

export function HideItemsBar({ onHeight }: { onHeight?: (height: number) => void } = {}) {
  const theme = useTheme();
  const bottomInset = useSafeAreaInsets().bottom;
  const { width, fontScale } = useWindowDimensions();
  const reduced = useReduceMotion();
  const stacked = hideItemsBarStacked(width, fontScale, false);
  const tools = (
    <View style={stacked ? styles.toolsStacked : styles.tools}>
      <PickerToolButton testID="hideItemsWider" icon="chevronUp" label="Wider Selection" onPress={widenHiddenSelection} />
      <PickerToolButton testID="hideItemsNarrower" icon="chevronDown" label="Narrower Selection" onPress={narrowHiddenSelection} />
      <PickerToolButton testID="hideItemsHide" icon="eyeSlash" label="Hide Selected Item" onPress={hideSelectedItem} />
      <PickerToolButton testID="hideItemsUndo" icon="arrowUturnBackward" label={actionWords.undo} onPress={undoHiddenItem} />
    </View>
  );
  const cancel = (
    <Tappable testID="hideItemsCancel" kind="text" label={dismissWords.cancel} onPress={cancelHidingItems} style={styles.action}>
      <Text style={[font.body, { color: theme.secondaryLabel }]}>{dismissWords.cancel}</Text>
    </Tappable>
  );
  const done = (
    <Tappable testID="hideItemsDone" kind="text" label={dismissWords.done} onPress={finishHidingItems} style={styles.action}>
      <Text style={[font.body, styles.bold, { color: theme.spaceAccentInk }]}>{dismissWords.done}</Text>
    </Tappable>
  );
  return (
    <Animated.View testID="hideItemsBar" style={styles.bar} onLayout={onHeight ? (event) => onHeight(event.nativeEvent.layout.height) : undefined}>
      <Animated.View entering={reduced ? FadeIn.duration(findBarEntrance.ms).reduceMotion(ReduceMotion.Never) : riseIn} style={{ paddingBottom: bottomInset, backgroundColor: theme.canvas }}>
        <View style={[styles.divider, { backgroundColor: theme.separator }]} />
        {stacked ? (
          <View style={styles.stacked}>
            {tools}
            <View style={styles.actionsRow}>
              {cancel}
              {done}
            </View>
          </View>
        ) : (
          <View style={styles.row}>
            {cancel}
            {tools}
            {done}
          </View>
        )}
      </Animated.View>
    </Animated.View>
  );
}

export function MaterialHideItemsBar({ isPrivate = false, onHeight }: { isPrivate?: boolean; onHeight?: (height: number) => void } = {}) {
  const { scheme } = useMaterialTheme(isPrivate);
  const insets = useSafeAreaInsets();
  const { width, fontScale } = useWindowDimensions();
  const side = Math.max(insets.left, insets.right) + materialBottomBar.edge;
  const bottomOffset = insets.bottom + materialBottomBar.inset;
  const stacked = hideItemsBarStacked(width, fontScale, true);
  useMaterialBack(true, { onCommit: cancelHidingItems });
  const tools = (
    <View style={stacked ? styles.materialToolsStacked : styles.materialTools}>
      <MaterialIconButton testID="hideItemsWider" icon="chevronUp" iconSize={20} label="Wider Selection" onPress={widenHiddenSelection} />
      <MaterialIconButton testID="hideItemsNarrower" icon="chevronDown" iconSize={20} label="Narrower Selection" onPress={narrowHiddenSelection} />
      <MaterialIconButton testID="hideItemsHide" icon="eyeSlash" iconSize={20} label="Hide Selected Item" onPress={hideSelectedItem} />
      <MaterialIconButton testID="hideItemsUndo" icon="arrowUturnBackward" iconSize={20} label={actionWords.undo} onPress={undoHiddenItem} />
    </View>
  );
  const cancel = <MaterialIconButton testID="hideItemsCancel" icon="xmark" iconSize={20} label={dismissWords.cancel} onPress={cancelHidingItems} />;
  const done = (
    <Tappable testID="hideItemsDone" kind="text" label={dismissWords.done} onPress={finishHidingItems} style={styles.materialDone}>
      <Text style={[materialType.labelLarge, { color: scheme.primary }]}>{dismissWords.done}</Text>
    </Tappable>
  );
  return (
    <MaterialBottomBarSurface
      scheme={scheme}
      container={{
        testID: "materialHideItemsBar",
        style: [styles.materialBar, stacked ? styles.materialStacked : null, { left: side, right: side, bottom: bottomOffset }],
        onLayout: onHeight ? (event) => onHeight(event.nativeEvent.layout.height + bottomOffset) : undefined,
      }}
    >
      {stacked ? (
        <>
          {tools}
          <View style={styles.materialActionsRow}>
            {cancel}
            {done}
          </View>
        </>
      ) : (
        <>
          {cancel}
          {tools}
          {done}
        </>
      )}
    </MaterialBottomBarSurface>
  );
}

function PickerToolButton({ testID, icon, label, onPress }: { testID: string; icon: SymbolName; label: string; onPress: () => void }) {
  const theme = useTheme();
  return (
    <Tappable testID={testID} kind="icon" label={label} hitSlop={slopToReach(browseLayout.findButton)} onPress={onPress} style={styles.button}>
      <Symbol name={icon} size={browseLayout.findGlyph} color={theme.label} />
    </Tappable>
  );
}

const styles = StyleSheet.create({
  bar: { position: "absolute", left: 0, right: 0, bottom: 0 },
  divider: { height: StyleSheet.hairlineWidth },
  row: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", paddingHorizontal: space.m, paddingVertical: space.s, gap: space.xs },
  stacked: { paddingHorizontal: space.m, paddingVertical: space.xs, gap: space.xs },
  tools: { flexDirection: "row", alignItems: "center", gap: space.xs },
  toolsStacked: { flexDirection: "row", alignItems: "center", justifyContent: "space-evenly" },
  actionsRow: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", flexWrap: "wrap", gap: space.xs },
  button: { width: browseLayout.findButton, height: browseLayout.findButton, alignItems: "center", justifyContent: "center" },
  action: { paddingHorizontal: space.xs, minHeight: browseLayout.findButton, justifyContent: "center" },
  bold: { fontWeight: "600" },
  materialBar: { position: "absolute", zIndex: 2 },
  materialStacked: { height: undefined, minHeight: materialBottomBar.height, flexDirection: "column", alignItems: "stretch", paddingVertical: space.xs, borderRadius: materialShape.extraLarge },
  materialTools: { flex: 1, flexDirection: "row", alignItems: "center", justifyContent: "center" },
  materialToolsStacked: { flexDirection: "row", alignItems: "center", justifyContent: "space-evenly" },
  materialActionsRow: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", flexWrap: "wrap", gap: space.xs },
  materialDone: { paddingHorizontal: space.s, minHeight: materialSize.touchTarget, justifyContent: "center" },
});
