import { StyleSheet, Text, View } from "react-native";
import Animated, { FadeIn } from "react-native-reanimated";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { actionWords, dismissWords } from "../../lib/sharedWords";
import { cancelHidingItems, finishHidingItems, hideSelectedItem, narrowHiddenSelection, undoHiddenItem, widenHiddenSelection } from "../../state/page/actions";
import { browseLayout, font, MaterialIconButton, slopToReach, space, Symbol, Tappable, useReduceMotion, useTheme, type SymbolName } from "../ui";
import { MaterialBottomBarSurface } from "../ui/MaterialBottomBar";
import { useMaterialBack } from "../ui/MaterialSurfaces";
import { useMaterialTheme } from "../ui/materialTheme";
import { materialBottomBar, materialType } from "../ui/materialTokens";
import { findBarEntrance, riseIn } from "./FindBar";

export function HideItemsBar() {
  const theme = useTheme();
  const bottomInset = useSafeAreaInsets().bottom;
  const reduced = useReduceMotion();
  return (
    <Animated.View testID="hideItemsBar" style={styles.bar}>
      <Animated.View entering={reduced ? FadeIn.duration(findBarEntrance.ms) : riseIn} style={{ paddingBottom: bottomInset, backgroundColor: theme.canvas }}>
        <View style={[styles.divider, { backgroundColor: theme.separator }]} />
        <View style={styles.row}>
          <Tappable testID="hideItemsCancel" kind="text" label={dismissWords.cancel} onPress={cancelHidingItems} style={styles.action}>
            <Text style={[font.body, { color: theme.secondaryLabel }]}>{dismissWords.cancel}</Text>
          </Tappable>
          <View style={styles.tools}>
            <PickerToolButton testID="hideItemsWider" icon="chevronUp" label="Wider Selection" onPress={widenHiddenSelection} />
            <PickerToolButton testID="hideItemsNarrower" icon="chevronDown" label="Narrower Selection" onPress={narrowHiddenSelection} />
            <PickerToolButton testID="hideItemsHide" icon="eyeSlash" label="Hide Selected Item" onPress={hideSelectedItem} />
            <PickerToolButton testID="hideItemsUndo" icon="arrowUturnBackward" label={actionWords.undo} onPress={undoHiddenItem} />
          </View>
          <Tappable testID="hideItemsDone" kind="text" label={dismissWords.done} onPress={finishHidingItems} style={styles.action}>
            <Text style={[font.body, styles.bold, { color: theme.spaceAccentInk }]}>{dismissWords.done}</Text>
          </Tappable>
        </View>
      </Animated.View>
    </Animated.View>
  );
}

export function MaterialHideItemsBar() {
  const { scheme } = useMaterialTheme();
  const insets = useSafeAreaInsets();
  const side = Math.max(insets.left, insets.right) + materialBottomBar.edge;
  useMaterialBack(true, { onCommit: cancelHidingItems });
  return (
    <MaterialBottomBarSurface
      scheme={scheme}
      container={{ testID: "materialHideItemsBar", style: [styles.materialBar, { left: side, right: side, bottom: insets.bottom + materialBottomBar.inset }] }}
    >
      <MaterialIconButton testID="hideItemsCancel" icon="xmark" iconSize={20} label={dismissWords.cancel} onPress={cancelHidingItems} />
      <View style={styles.materialTools}>
        <MaterialIconButton testID="hideItemsWider" icon="chevronUp" iconSize={20} label="Wider Selection" onPress={widenHiddenSelection} />
        <MaterialIconButton testID="hideItemsNarrower" icon="chevronDown" iconSize={20} label="Narrower Selection" onPress={narrowHiddenSelection} />
        <MaterialIconButton testID="hideItemsHide" icon="eyeSlash" iconSize={20} label="Hide Selected Item" onPress={hideSelectedItem} />
        <MaterialIconButton testID="hideItemsUndo" icon="arrowUturnBackward" iconSize={20} label={actionWords.undo} onPress={undoHiddenItem} />
      </View>
      <Tappable testID="hideItemsDone" kind="text" label={dismissWords.done} onPress={finishHidingItems} style={styles.materialDone}>
        <Text style={[materialType.labelLarge, { color: scheme.primary }]}>{dismissWords.done}</Text>
      </Tappable>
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
  tools: { flexDirection: "row", alignItems: "center", gap: space.xs },
  button: { width: browseLayout.findButton, height: browseLayout.findButton, alignItems: "center", justifyContent: "center" },
  action: { paddingHorizontal: space.xs, minHeight: browseLayout.findButton, justifyContent: "center" },
  bold: { fontWeight: "600" },
  materialBar: { position: "absolute", zIndex: 2 },
  materialTools: { flex: 1, flexDirection: "row", alignItems: "center", justifyContent: "center" },
  materialDone: { paddingHorizontal: space.s, minHeight: browseLayout.findButton, justifyContent: "center" },
});
