export type SubmitLands = { kind: "editedTab"; tabId: string } | { kind: "newTab" };

export type EditedTab = { isPrivate: boolean; loads: boolean };

export type SubmitFrom = { editing: string | null; selectedId: string | null; incognito: boolean; fromField: boolean };

export function submitLands({ editing, selectedId, incognito, fromField }: SubmitFrom, editedTab: (tabId: string) => EditedTab | null): SubmitLands {
  if (!fromField || editing === null || editing !== selectedId) return { kind: "newTab" };
  const tab = editedTab(editing);
  return tab && tab.loads && tab.isPrivate === incognito ? { kind: "editedTab", tabId: editing } : { kind: "newTab" };
}
