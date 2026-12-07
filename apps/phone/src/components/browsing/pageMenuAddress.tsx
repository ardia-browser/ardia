import { useMemo, useRef, useState, type ReactNode } from "react";
import { Pressable, ScrollView, StyleSheet, Text, useWindowDimensions, View, type PressableAndroidRippleConfig, type PressableStateCallbackType, type StyleProp, type TextStyle, type ViewStyle } from "react-native";
import { Gesture, GestureDetector } from "react-native-gesture-handler";
import { useMenuTitle } from "../../state/page/hooks";
import { menuAddressRuns, type MenuAddress, type MenuSearch } from "../../state/page/shownAddress";
import { AddressRunsText } from "./AddressRunsText";
import { useTab } from "../../state/tabs/hooks";
import { Favicon, font, Symbol, usePressStyle, type PressKind } from "../ui";
import { NotSecureLock } from "./NotSecureLock";

const WEB_ADDRESS = /^https?:\/\//i;

export const menuAddress = (url: string | null | undefined, title: string): string => (url && WEB_ADDRESS.test(url) ? url : title);

type AddressInk = { label: string; faded: string; notSecure: string };

export function ScrollingAddress({ testID, shown, label, hint, onPress, ink, textStyle, style, nativeID }: { testID: string; shown: MenuAddress; label: string; hint: string; onPress: () => void; ink: AddressInk; nativeID?: string; textStyle: StyleProp<TextStyle>; style?: StyleProp<ViewStyle> }) {
  const [overflows, setOverflows] = useState(false);
  const measured = useRef({ content: 0, viewport: 0 });
  const measureOverflow = () => setOverflows(measured.current.content > measured.current.viewport + 1);
  const scrollsAddress = useMemo(() => Gesture.Native().disallowInterruption(true).shouldCancelWhenOutside(false).enabled(overflows), [overflows]);
  const pressStyle = usePressStyle("text", { style: styles.addressPress });
  const searchPressStyle = usePressStyle("text", { style: styles.searchPress });
  if (shown.searched) {
    return (
      <View nativeID={nativeID} collapsable={false} style={[styles.addressFrame, style]}>
        <Pressable testID={testID} accessibilityRole="button" accessibilityLabel={`${shown.searched.terms}, ${shown.searched.site}`} accessibilityHint={hint} onPress={onPress} style={searchPressStyle}>
          <SearchedAddress testID={testID} searched={shown.searched} ink={ink} textStyle={textStyle} />
        </Pressable>
      </View>
    );
  }
  return (
    <View nativeID={nativeID} collapsable={false} style={[styles.addressFrame, style]}>
      <GestureDetector gesture={scrollsAddress}>
        <ScrollView
          horizontal
          scrollEnabled={overflows}
          bounces={false}
          overScrollMode="never"
          showsHorizontalScrollIndicator={false}
          keyboardShouldPersistTaps="handled"
          contentContainerStyle={styles.addressContent}
          onLayout={(event) => {
            measured.current.viewport = event.nativeEvent.layout.width;
            measureOverflow();
          }}
          onContentSizeChange={(width) => {
            measured.current.content = width;
            measureOverflow();
          }}
        >
          <Pressable testID={testID} accessibilityRole="button" accessibilityLabel={label} accessibilityHint={hint} onPress={onPress} style={pressStyle}>
            {shown.secure ? <Symbol name="lockFill" size={ADDRESS_LOCK} color={ink.faded} /> : <NotSecureLock testID={`${testID}NotSecure`} size={ADDRESS_LOCK} color={ink.notSecure} />}
            <AddressRunsText runs={shown.runs} ink={ink.label} faded={ink.faded} style={textStyle} testID={`${testID}Text`} />
          </Pressable>
        </ScrollView>
      </GestureDetector>
    </View>
  );
}

const ADDRESS_LOCK = 13;
const SEARCH_SITE_ICON = 12;

function SearchedAddress({ testID, searched, ink, textStyle }: { testID: string; searched: MenuSearch; ink: AddressInk; textStyle: StyleProp<TextStyle> }) {
  return (
    <>
      <Text testID={`${testID}Terms`} numberOfLines={1} style={[textStyle, styles.searchTerms, { color: ink.label }]}>
        {searched.terms}
      </Text>
      <View style={styles.searchSite}>
        {searched.pageUrl ? <Favicon iconUrl={null} pageUrl={searched.pageUrl} size={SEARCH_SITE_ICON} /> : null}
        <Text testID={`${testID}Site`} numberOfLines={1} style={[font.caption, { color: ink.faded }]}>
          {searched.site}
        </Text>
      </View>
    </>
  );
}

export function useMenuAddressRuns(tabId: string): MenuAddress | null {
  const tab = useTab(tabId);
  const url = tab?.url;
  const isPrivate = tab?.isPrivate ?? false;
  return useMemo(() => menuAddressRuns(url, isPrivate), [url, isPrivate]);
}

export function useMenuAddress(tabId: string): string {
  const title = useMenuTitle(tabId);
  const url = useTab(tabId)?.url;
  return menuAddress(url, title);
}

type FrameStyle = StyleProp<ViewStyle> | ((state: PressableStateCallbackType) => StyleProp<ViewStyle>);

type AddressButtonProps = {
  testID: string;
  label: string;
  hint: string;
  onPress: () => void;
  lineHeight: number;
  lines: number;
  style?: FrameStyle;
  pressKind?: PressKind;
  ripple?: PressableAndroidRippleConfig;
  leading?: ReactNode;
  children: ReactNode;
};

export function AddressButton({ testID, label, hint, onPress, lineHeight, lines, style, pressKind, ripple, leading, children }: AddressButtonProps) {
  const { fontScale } = useWindowDimensions();
  const maxHeight = Math.ceil(lineHeight * Math.max(1, fontScale) * lines);
  const [overflows, setOverflows] = useState(false);
  const measured = useRef({ content: 0, viewport: 0 });
  const measureOverflow = () => setOverflows(measured.current.content > (measured.current.viewport || maxHeight) + 1);
  const scrollsAddress = useMemo(() => Gesture.Native().disallowInterruption(true).shouldCancelWhenOutside(false).enabled(overflows), [overflows]);
  const framePressStyle = usePressStyle(pressKind ?? "text", { style });
  const textPressStyle = usePressStyle(pressKind ?? "text", { style: styles.textPress });
  const scroll = (
    <GestureDetector gesture={scrollsAddress}>
      <ScrollView
        style={[styles.scroll, { maxHeight }]}
        contentContainerStyle={styles.content}
        scrollEnabled={overflows}
        nestedScrollEnabled
        keyboardShouldPersistTaps="handled"
        bounces={false}
        overScrollMode="never"
        showsVerticalScrollIndicator={overflows}
        onLayout={(event) => {
          measured.current.viewport = event.nativeEvent.layout.height;
          measureOverflow();
        }}
        onContentSizeChange={(_, height) => {
          measured.current.content = height;
          measureOverflow();
        }}
      >
        <Pressable testID={`${testID}Text`} accessible={false} importantForAccessibility="no" android_ripple={ripple} onPress={onPress} style={pressKind ? textPressStyle : styles.textPress}>
          {children}
        </Pressable>
      </ScrollView>
    </GestureDetector>
  );
  return (
    <Pressable testID={testID} accessibilityRole="button" accessibilityLabel={label} accessibilityHint={hint} android_ripple={ripple} onPress={onPress} style={pressKind ? framePressStyle : style}>
      {leading ? (
        <>
          {leading}
          <View style={styles.fill}>{scroll}</View>
        </>
      ) : (
        scroll
      )}
    </Pressable>
  );
}

const styles = StyleSheet.create({
  addressFrame: { flex: 1, justifyContent: "center", alignSelf: "stretch" },
  addressContent: { flexGrow: 1, justifyContent: "center", alignItems: "center" },
  addressPress: { flexDirection: "row", alignItems: "center", gap: 4, paddingVertical: 6 },
  searchPress: { alignItems: "center", gap: 2, paddingVertical: 4 },
  searchTerms: { textAlign: "center", fontWeight: "600" },
  searchSite: { flexDirection: "row", alignItems: "center", gap: 4 },
  scroll: { flexGrow: 0 },
  content: { flexGrow: 1 },
  textPress: { flexGrow: 1, justifyContent: "center" },
  fill: { flex: 1, minWidth: 0 },
});
