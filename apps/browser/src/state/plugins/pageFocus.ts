import { focusPluginPage } from "../../platform/plugins";
import { webviews } from "../../platform/webviews";
import { useBrowser } from "../browser/store";
import { pluginPageOf } from "./pageNames";
import { pluginPlatformPreview } from "./preview";

export const showsPluginPage = (tabId: string) => pluginPlatformPreview() && !webviews.has(tabId) && pluginPageOf(useBrowser.getState().tabs[tabId]?.url) !== null;

export function focusTabPage(tabId: string): Promise<boolean> {
  const handle = webviews.get(tabId);
  if (!pluginPlatformPreview()) return handle ? handle.focus().then(() => true, () => false) : Promise.resolve(false);
  if (handle) return handle.focus().then(() => true, () => false);
  if (!showsPluginPage(tabId)) return Promise.resolve(false);
  return focusPluginPage(tabId).catch(() => false);
}
