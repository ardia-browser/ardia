import { useBrowser } from "../browser/store";
import { recordWatch, useKeyed } from "../browser/keyedWatch";
import type { BrowserState } from "../browser/store";

const watchContainers = recordWatch<BrowserState, BrowserState["containers"]>(() => useBrowser, (s) => s.containers);

export function useWebsiteContainer(id: string | undefined) {
  return useKeyed(watchContainers, id, () => (id ? useBrowser.getState().containers[id] : undefined));
}

export function useWebsiteContainerCount() {
  return useBrowser((s) => Object.keys(s.containers).length);
}
