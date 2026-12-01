import { useBrowser } from "../browser/store";
import { useShallow } from "zustand/react/shallow";
import { canDeleteContainer } from "./containers";
import type { WebsiteContainer } from "../browser/types";

export function websiteContainersForMenu() {
  const s = useBrowser.getState();
  return Object.values(s.containers).map((container) => ({ container, canDelete: canDeleteContainer(s, container.id) }));
}

export function websiteContainer(id: string) {
  return useBrowser.getState().containers[id];
}

export function useWebsiteContainers() {
  const values = useBrowser(useShallow((s) =>
    Object.values(s.containers).flatMap((container) => [container, canDeleteContainer(s, container.id)]),
  ));
  return Array.from({ length: values.length / 2 }, (_, index) => ({
    container: values[index * 2] as WebsiteContainer,
    canDelete: values[index * 2 + 1] as boolean,
  }));
}
