import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { Platform, StyleSheet, View, type ScrollViewInstance } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { BottomSheet, Button, ConfirmationDialog, Group, Host, NavigationDestination, NavigationStack, RNHostView, Text, VStack } from "@expo/ui/swift-ui";
import { ignoreSafeArea, presentationDetents, presentationDragIndicator, type PresentationDetent } from "@expo/ui/swift-ui/modifiers";
import { askTranslation, closeMenuSubpageFromNative, confirmTranslation, isCurrentShowing, pageMenuHostGone, pageMenuPresentation, releaseTranslationAsk, type MenuPresentation } from "../../state/page/actions";
import { usePageUi } from "../../state/page/store";
import { useMenuModel, useMenuOpen, useMenuOpening, useMenuPage, usePageQuiet, useTranslationAsk } from "../../state/page/hooks";
import { markMenuPhase } from "../../state/page/menuTiming";
import { concentricRadius, menuLayout, modifierList, navigationBarHidden, settingsUIAvailable, tabsLayout } from "../ui";
import { screenCornerRadius } from "../../state/app/displayCorner";
import { pageMenuCards } from "./pageMenuTokens";
import type { Design } from "../../lib/design";
import { PageMenuWords, usePageMenuInk } from "./PageMenuWords";
import { SystemSitePage } from "./SystemSitePage";

const contentLaidOut = () => markMenuPhase("laidOut");
const presentationIgnored = () => undefined;
const UNMEASURED_DETENTS: PresentationDetent[] = ["medium", "large"];

let lastMenuHeight: number | null = null;

export const menuDetents = (height: number | null, bottomInset = 0): PresentationDetent[] => (height ? [{ height: Math.max(1, height - Math.max(0, Math.round(bottomInset))) }] : UNMEASURED_DETENTS);

export const usesSystemPageMenu = (design: Design) => design === "redesigned" && Platform.OS === "ios" && settingsUIAvailable();

export function SystemPageMenuHost({ tabId }: { tabId: string }) {
  const open = useMenuOpen();
  const [armed, setArmed] = useState(open);
  const quiet = usePageQuiet(tabId, armed);
  if (!armed && (open || quiet)) setArmed(true);
  const shownToken = useRef<number | null>(null);
  useEffect(() => () => pageMenuHostGone(shownToken.current), []);
  if (!armed && !open) return null;
  return <SystemPageMenu tabId={tabId} open={open} shownToken={shownToken} onPresentation={pageMenuPresentation} />;
}

type SystemPageMenuProps = { tabId: string; open: boolean; shownToken?: RefObject<number | null>; onPresentation: (presentation: MenuPresentation) => void };

export function SystemPageMenu({ tabId, open, shownToken, onPresentation }: SystemPageMenuProps) {
  const scroll = useRef<ScrollViewInstance | null>(null);
  const token = useMenuOpening();
  useLayoutEffect(() => {
    if (open) markMenuPhase("rendered");
  }, [open]);
  const presentation = (event: MenuPresentation) => {
    if (event.phase === "appear" && shownToken && event.token > 0) shownToken.current = event.token;
    if (event.phase === "dismiss" && isCurrentShowing(event.token) && !usePageUi.getState().menuOpen) scroll.current?.scrollTo({ y: 0, animated: false });
    onPresentation(event);
  };
  return (
    <Host testID="systemPageMenuSheet" style={styles.anchor} pointerEvents="none">
      <BottomSheet isPresented={open} keepsContentMounted presentationToken={token} onIsPresentedChange={presentationIgnored} onPresentation={presentation}>
        <SystemPageMenuContent tabId={tabId} scroll={scroll} token={token} />
      </BottomSheet>
    </Host>
  );
}

function SystemPageMenuContent({ tabId, scroll, token }: { tabId: string; token: number; scroll: RefObject<ScrollViewInstance | null> }) {
  const siteOpen = useMenuPage() === "siteSettings";
  const [menuHeight, setMenuHeight] = useState(lastMenuHeight);
  const bottomInset = useSafeAreaInsets().bottom;
  const measured = (height: number) => {
    if (height <= 0) return;
    const fitted = Math.ceil(height);
    lastMenuHeight = fitted;
    setMenuHeight((now) => (now === fitted ? now : fitted));
  };
  const detents = siteOpen ? SITE_PAGE_DETENTS : menuDetents(menuHeight, bottomInset);
  return (
    <Group modifiers={[presentationDetents(detents, { selection: detents[0] }), presentationDragIndicator("hidden")]}>
      <PageMenuSheetWords tabId={tabId} scroll={scroll} token={token} siteOpen={siteOpen} onContentHeight={measured} />
    </Group>
  );
}

const SCREEN_BOTTOM_RADIUS = Math.max(menuLayout.sheetRadius, screenCornerRadius(tabsLayout.displayCornerRadius));
const FLOATING_SHEET_INSET = 8;
const SITE_PAGE_DETENTS: PresentationDetent[] = ["large"];
const SITE_PAGE = "siteSettings";
const SITE_PATH = [SITE_PAGE];
const MENU_PATH: string[] = [];
export const SYSTEM_MENU_EDGES = { top: concentricRadius(menuLayout.sheetRadius, pageMenuCards.padding), bottom: concentricRadius(concentricRadius(SCREEN_BOTTOM_RADIUS, FLOATING_SHEET_INSET), pageMenuCards.padding) } as const;

function useSitePageKept(siteOpen: boolean, siteOffered: boolean, token: number) {
  const [keptFor, setKeptFor] = useState<number | null>(null);
  if (siteOpen && keptFor !== token) setKeptFor(token);
  useEffect(() => {
    if (siteOffered) setKeptFor(token);
  }, [siteOffered, token]);
  return siteOpen || keptFor === token;
}

function PageMenuSheetWords({ tabId, scroll, token, siteOpen, onContentHeight }: { tabId: string; token: number; scroll: RefObject<ScrollViewInstance | null>; siteOpen: boolean; onContentHeight: (height: number) => void }) {
  const ink = usePageMenuInk();
  const model = useMenuModel(tabId);
  const menuOpen = usePageUi((ui) => ui.menuOpen);
  const siteKept = useSitePageKept(siteOpen, model.isWebPage && menuOpen, token);
  const ask = useTranslationAsk();
  return (
    <ConfirmationDialog title="Translate with Google?" isPresented={ask !== null} onIsPresentedChange={(presented) => (presented ? undefined : releaseTranslationAsk(ask))} titleVisibility="visible">
      <ConfirmationDialog.Trigger>
        <NavigationStack key={token} path={siteOpen ? SITE_PATH : MENU_PATH} onPathChange={(path) => (path.includes(SITE_PAGE) ? undefined : closeMenuSubpageFromNative(token))}>
          <VStack spacing={0} modifiers={modifierList(ignoreSafeArea({ edges: "bottom" }), navigationBarHidden(true))}>
            <RNHostView>
              <View testID="systemPageMenuFill" style={[styles.fill, { backgroundColor: ink.solid }]} onLayout={contentLaidOut}>
                <PageMenuWords tabId={tabId} model={model} onTranslate={askTranslation} nativeControls scrollRef={scroll} onContentHeight={onContentHeight} edges={SYSTEM_MENU_EDGES} />
              </View>
            </RNHostView>
          </VStack>
          {siteKept ? (
            <NavigationDestination value={SITE_PAGE}>
              <SystemSitePage token={token} />
            </NavigationDestination>
          ) : null}
        </NavigationStack>
      </ConfirmationDialog.Trigger>
      <ConfirmationDialog.Actions>
        <Button label="Translate" onPress={() => confirmTranslation(ask)} />
      </ConfirmationDialog.Actions>
      <ConfirmationDialog.Message>
        <Text>Google will see this page’s address.</Text>
      </ConfirmationDialog.Message>
    </ConfirmationDialog>
  );
}

const styles = StyleSheet.create({
  anchor: { position: "absolute", width: 0, height: 0 },
  fill: { flex: 1 },
});
