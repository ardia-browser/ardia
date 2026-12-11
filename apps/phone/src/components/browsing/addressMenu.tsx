import { useCallback, useEffect, useMemo, useState, type ReactElement } from "react";
import type { GestureResponderEvent, StyleProp, ViewStyle } from "react-native";
import { haptics } from "../../state/app/haptics";
import { closeAllInCurrentSpace, leaveIncognito, pasteAndGoCurrentTab, switchToIncognitoTabs, switchToRegularTabs, switchToSpace } from "../../state/browse/store";
import { menuOpenedHaptic } from "../../state/browse/tabMenus";
import { openSettings } from "../../state/settings/nav";
import { useSelectedProfile, useSyncEnabled, useSyncView } from "../../state/sync/hooks";
import { syncOffered } from "../../state/sync/offer";
import { useCanReopen, usePrivateCount, useTabSpaces } from "../../state/tabs/hooks";
import { spaceOf } from "../../state/tabs/spaces";
import { closeTabById, moveTabToSpace, useTabs } from "../../state/tabs/store";
import type { BrowserTab } from "../../state/tabs/tabModels";
import { spaceTabs } from "../../state/tabs/tabsState";
import { spaceMenuSymbol } from "../search/StartSpaces";
import { plusMenu } from "../tabs/ChromeButtons";
import { ConfirmSheet, floatingBarLayout, type Confirmation } from "../ui";
import { confirmInSheet, MenuTrigger, nativeMenus, spaceSystemImage } from "../ui/MenuTrigger";
import { addressMenuItems, addressMenuScreenReaderActions, closeAllConfirmation, type AddressMenuActions, type AddressMenuContext, type AddressMenuSpace, type ScreenReaderAction } from "./addressMenuModel";
import { usePlusMenuSpace } from "./barTint";

export { addressMenuItems, type AddressMenuActions, type AddressMenuContext, type AddressMenuSpace };

export type LongPressMenuHandlers = {
  onLongPress?: (event?: GestureResponderEvent) => void;
  screenReaderActions: ScreenReaderAction[];
};

export function AddressMenuTrigger({
  tab,
  style,
  children,
}: {
  tab: BrowserTab;
  style?: StyleProp<ViewStyle>;
  children: (handlers: LongPressMenuHandlers) => ReactElement;
}) {
  const syncEnabled = useSyncEnabled();
  const profiles = useSyncView().profiles;
  const currentProfile = useSelectedProfile();
  const tabSpaces = useTabSpaces();
  const regularCount = useTabs((s) => spaceTabs(s).length);
  const privateCount = usePrivateCount();
  const [confirmation, setConfirmation] = useState<{ confirmation: Confirmation; space: string | null; isPrivate: boolean } | null>(null);
  const spaces = useMemo<AddressMenuSpace[]>(
    () =>
      syncEnabled
        ? profiles.map((profile) => ({
            syncId: profile.syncId,
            name: profile.name,
            icon: profile.icon,
            symbol: spaceMenuSymbol(profile),
            systemImage: spaceSystemImage(profile.name, profile.icon),
          }))
        : [],
    [syncEnabled, profiles],
  );
  const currentSpaceId = syncEnabled ? (currentProfile?.syncId ?? profiles[0]?.syncId ?? null) : null;
  const tabSpaceId = tab.isPrivate ? null : (spaceOf(tabSpaces, tab.profileSyncId) ?? currentSpaceId);
  const groupCount = tab.isPrivate ? privateCount : regularCount;
  const offersSync = syncOffered();
  const matchesConfirmation = confirmation !== null && confirmation.isPrivate === tab.isPrivate && (tab.isPrivate || confirmation.space === tabSpaces.current);
  useEffect(() => {
    if (confirmation && !matchesConfirmation) setConfirmation(null);
  }, [confirmation, matchesConfirmation]);
  const onCloseAllTabs = useCallback(() => {
    const targetSpaces = tabSpaces;
    const ask = closeAllConfirmation(groupCount, tab.isPrivate, () => {
      haptics.press();
      if (tab.isPrivate) leaveIncognito();
      else closeAllInCurrentSpace(targetSpaces);
    });
    confirmInSheet(ask, () => setConfirmation({ confirmation: ask, space: targetSpaces.current, isPrivate: tab.isPrivate }));
  }, [groupCount, tab.isPrivate, tabSpaces]);
  const onCloseTab = useCallback(() => {
    closeTabById(tab.id);
  }, [tab.id]);
  const onSwitchSpace = useCallback((spaceId: string) => {
    if (switchToSpace(spaceId)) haptics.selection();
  }, []);
  const onSwitchRegular = useCallback(() => {
    if (switchToRegularTabs()) haptics.selection();
  }, []);
  const onSwitchIncognito = useCallback(() => {
    if (switchToIncognitoTabs()) haptics.selection();
  }, []);
  const onMoveToSpace = useCallback(
    (spaceId: string, spaceName: string) => {
      moveTabToSpace(tab.id, spaceId, spaceName);
    },
    [tab.id],
  );
  const onSetupSpaces = useCallback(() => {
    openSettings({ page: "sync" });
  }, []);
  const items = useMemo(
    () =>
      addressMenuItems(
        { tab, spaces, currentSpaceId, tabSpaceId, regularCount, privateCount, offersSync },
        { onPasteAndGo: pasteAndGoCurrentTab, onSwitchSpace, onSwitchRegular, onSwitchIncognito, onMoveToSpace, onSetupSpaces, onCloseAllTabs, onCloseTab },
      ),
    [tab, spaces, currentSpaceId, tabSpaceId, regularCount, privateCount, offersSync, onSwitchSpace, onSwitchRegular, onSwitchIncognito, onMoveToSpace, onSetupSpaces, onCloseAllTabs, onCloseTab],
  );
  const actions = useMemo(
    () => addressMenuScreenReaderActions(tab.isPrivate, groupCount, { onPasteAndGo: pasteAndGoCurrentTab, onCloseAllTabs, onCloseTab }),
    [tab.isPrivate, groupCount, onCloseAllTabs, onCloseTab],
  );
  const native = nativeMenus();
  return (
    <>
      <MenuTrigger
        testID="addressBarMenu"
        items={items}
        trigger="longPress"
        fixedOrder
        frost={null}
        haptic={native ? undefined : menuOpenedHaptic}
        privately={tab.isPrivate}
        previewRadius={native ? floatingBarLayout.control / 2 : undefined}
        style={style}
      >
        {({ onLongPress }) => children({ ...(native ? {} : { onLongPress }), screenReaderActions: actions })}
      </MenuTrigger>
      {matchesConfirmation ? <ConfirmSheet confirmation={confirmation.confirmation} onClose={() => setConfirmation(null)} /> : null}
    </>
  );
}

export function BrowsingPlusMenuTrigger({
  incognito,
  previewDark,
  style,
  children,
}: {
  incognito: boolean;
  previewDark?: boolean;
  style?: StyleProp<ViewStyle>;
  children: (handlers: LongPressMenuHandlers) => ReactElement;
}) {
  const canReopen = useCanReopen();
  const items = useMemo(() => plusMenu(incognito, canReopen), [incognito, canReopen]);
  const menuSpace = usePlusMenuSpace(incognito);
  if (!nativeMenus())
    return (
      <MenuTrigger testID="browsingPlusMenu" items={items} trigger="longPress" frost={null} haptic={menuOpenedHaptic} privately={incognito} spaceTint={menuSpace} style={style}>
        {({ onLongPress }) => children({ onLongPress, screenReaderActions: [] })}
      </MenuTrigger>
    );
  return (
    <MenuTrigger testID="browsingPlusMenu" items={items} trigger="longPress" frost={null} privately={incognito} previewDark={previewDark} previewRadius={floatingBarLayout.control / 2} spaceTint={menuSpace} style={style}>
      {() => children({ screenReaderActions: [] })}
    </MenuTrigger>
  );
}
