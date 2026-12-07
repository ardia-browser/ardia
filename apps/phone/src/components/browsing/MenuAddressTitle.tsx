import type { ReactNode } from "react";
import type { StyleProp, ViewStyle } from "react-native";
import { editPageQuery } from "../../state/page/actions";
import { useTitleFeedback } from "../../state/page/hooks";
import { font, useSurfaceInk, useTheme } from "../ui";
import { ScrollingAddress, useMenuAddress, useMenuAddressRuns } from "./pageMenuAddress";

export function MenuAddressTitle({ tabId, style, children }: { tabId: string; style: StyleProp<ViewStyle>; children: ReactNode }) {
  const theme = useTheme();
  const notSecure = useSurfaceInk().chrome.notSecure;
  const feedback = useTitleFeedback();
  const runs = useMenuAddressRuns(tabId);
  const address = useMenuAddress(tabId);
  if (!runs || feedback) return children;
  return <ScrollingAddress testID="pageMenuTitle" shown={runs} label={address} hint="Edits the address" onPress={editPageQuery} ink={{ label: theme.label, faded: theme.secondaryLabel, notSecure }} textStyle={font.subheadline} style={style} />;
}
