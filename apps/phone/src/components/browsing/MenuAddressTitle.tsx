import type { ReactNode } from "react";
import type { StyleProp, ViewStyle } from "react-native";
import { editPageQuery } from "../../state/page/actions";
import { useTitleFeedback } from "../../state/page/hooks";
import { MENU_ADDRESS_NATIVE_ID } from "../../state/page/menuHandOff";
import { editMenuAddress } from "../../state/page/menuAddressEdit";
import { font, useSurfaceInk, useTheme } from "../ui";
import { ScrollingAddress, useMenuAddress, useMenuAddressRuns } from "./pageMenuAddress";

export function MenuAddressTitle({ tabId, handsOff = false, style, children }: { tabId: string; handsOff?: boolean; style: StyleProp<ViewStyle>; children: ReactNode }) {
  const theme = useTheme();
  const notSecure = useSurfaceInk().chrome.notSecure;
  const feedback = useTitleFeedback();
  const runs = useMenuAddressRuns(tabId);
  const address = useMenuAddress(tabId);
  if (!runs || feedback) return children;
  return <ScrollingAddress testID="pageMenuTitle" shown={runs} label={address} hint="Edits the address" onPress={handsOff ? editMenuAddress : editPageQuery} nativeID={handsOff ? MENU_ADDRESS_NATIVE_ID : undefined} ink={{ label: theme.label, faded: theme.secondaryLabel, notSecure }} textStyle={font.subheadline} style={style} />;
}
