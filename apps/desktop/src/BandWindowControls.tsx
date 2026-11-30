import { useCallback, useEffect, useRef, useState, type FocusEvent } from "react";
import { StyleSheet, View } from "react-native";
import { useTabsShown } from "../../browser/src/state/browser/hooks";
import { useTabLayout } from "../../browser/src/state/windows/layout";
import { useWindowChrome } from "../../browser/src/state/windows/windowButtons";
import { useFullscreenTab } from "../../browser/src/state/tabs/pageState";
import { noteWindowButtonBandPeek } from "../../browser/src/state/telemetry/usage";
import { captionRoom, WINDOW_CHROME, WINDOW_CONTROLS, windowButtonsFor } from "../../browser/src/lib/windowChrome";
import { TintInk } from "../../browser/src/components/ui/TintInk";
import { useTheme, WindowDragRegion } from "../../browser/src/components/ui";
import type { BandWindowControlsProps } from "../../browser/src/components/window/BandWindowControls";
import { WindowControls } from "./WindowControls";
import { PageOverlayRegion } from "./PageOverlayRegion";
import { useMaximizeButtonState } from "./maximizeButtonState";
import { BAND_PEEK } from "./windowControlsRules";

type BandHold = { pointer: boolean; focus: boolean; caption: boolean };

export function BandWindowControls({ windowId, centerY, size, leading, inset, onMenu }: BandWindowControlsProps) {
  const theme = useTheme();
  const chrome = useWindowChrome();
  const pageFullscreen = !!useFullscreenTab(windowId);
  const tabsShown = useTabsShown(windowId);
  const topTabsHidden = useTabLayout() === "top" && !tabsShown;
  const maximize = useMaximizeButtonState(windowId);
  const caption = maximize.hovered || maximize.pressed;
  const [revealed, setRevealed] = useState(false);
  const held = useRef<BandHold>({ pointer: false, focus: false, caption: false });
  const hideTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const hold = useCallback((part: keyof BandHold, on: boolean) => {
    held.current[part] = on;
    clearTimeout(hideTimer.current);
    const { pointer, focus, caption } = held.current;
    if (pointer || focus || caption) return setRevealed(true);
    hideTimer.current = setTimeout(() => setRevealed(false), BAND_PEEK.unpeekMs);
  }, []);
  useEffect(() => () => clearTimeout(hideTimer.current), []);
  useEffect(() => {
    if (held.current.caption !== caption) hold("caption", caption);
  }, [caption, hold]);
  useEffect(() => {
    if (!pageFullscreen) return;
    clearTimeout(hideTimer.current);
    held.current = { pointer: false, focus: false, caption: false };
    setRevealed(false);
  }, [pageFullscreen]);
  useEffect(() => {
    if (revealed) noteWindowButtonBandPeek();
  }, [revealed]);
  const enter = useCallback(() => hold("pointer", true), [hold]);
  const leave = useCallback(() => hold("pointer", false), [hold]);
  const focus = useCallback(() => hold("focus", true), [hold]);
  const blur = useCallback(
    (event: FocusEvent<HTMLDivElement>) => {
      if (!event.currentTarget.contains(event.relatedTarget as Node | null)) hold("focus", false);
    },
    [hold],
  );
  if (pageFullscreen) return null;
  const span = topTabsHidden ? { right: 0, width: captionRoom(0, 0, chrome) } : { left: 0, right: 0 };
  const leadingButtons = !tabsShown && !topTabsHidden ? windowButtonsFor(chrome.leadingButtons, { menu: false }) : [];
  return (
    <div style={{ display: "contents" }} onFocus={focus} onBlur={blur}>
      <PageOverlayRegion testID="ardia-band-peek-trigger" capturing={!revealed}>
        <View
          accessibilityRole="button"
          accessibilityLabel="Show window controls"
          tabIndex={0}
          onMouseEnter={enter}
          onMouseLeave={leave}
          style={{ position: "absolute", ...span, top: 0, height: BAND_PEEK.triggerHeight }}
        />
      </PageOverlayRegion>
      <PageOverlayRegion testID="ardia-band-peek" capturing={revealed}>
        {revealed ? (
          <View onMouseEnter={enter} onMouseLeave={leave} style={{ position: "absolute", ...span, top: 0, height: WINDOW_CHROME.titleBarHeight, backgroundColor: theme.windowTint[0] }}>
            <WindowDragRegion style={StyleSheet.absoluteFill} />
            <TintInk>
              {leadingButtons.length ? <WindowControls windowId={windowId} onMenu={onMenu} centerY={centerY} size={size} leading inset={WINDOW_CONTROLS.edge} buttons={leadingButtons} /> : null}
              <WindowControls windowId={windowId} onMenu={onMenu} centerY={centerY} size={size} leading={leading} inset={inset} />
            </TintInk>
          </View>
        ) : null}
      </PageOverlayRegion>
    </div>
  );
}
