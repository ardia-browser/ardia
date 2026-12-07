import { Platform } from "react-native";
import { editTextFor } from "../search/omnibox";
import { handOffSearchFrom, presentSearch } from "../search/store";
import { currentTabs } from "../tabs/store";
import { selectedTab } from "../tabs/tabsState";
import { closePageMenu, editPageQuery } from "./actions";
import { handsOffFromMenu, MENU_ADDRESS_NATIVE_ID } from "./menuHandOff";
import { pageUi, usePageUi } from "./store";

export function editMenuAddress() {
  const tab = selectedTab(currentTabs());
  if (!tab || !handsOffFromMenu(Platform.OS, pageUi().menuOpen)) return editPageQuery();
  usePageUi.setState({ menuHandsOver: true });
  presentSearch("page", editTextFor(tab.url), null, { currentUrl: tab.url, currentTabId: tab.id }, "rises");
  handOffSearchFrom(MENU_ADDRESS_NATIVE_ID);
  closePageMenu();
}
