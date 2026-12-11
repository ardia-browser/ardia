import { destinationWords, incognitoWords, opensChoice } from "../../lib/sharedWords.ts";
import type { BrowserTab } from "../../state/tabs/tabModels.ts";
import type { Confirmation } from "../ui/Dialog.tsx";
import type { MenuItem } from "../ui/Menu.tsx";
import type { SymbolName } from "../ui/symbolPaths.ts";

export const CLOSE_TAB = "Close Tab";

export type AddressMenuSpace = {
  syncId: string;
  name: string;
  icon: string | null;
  symbol?: SymbolName | null;
  systemImage?: string;
};

export type AddressMenuContext = {
  tab: BrowserTab;
  spaces: readonly AddressMenuSpace[];
  currentSpaceId: string | null;
  tabSpaceId: string | null;
  regularCount: number;
  privateCount: number;
  offersSync: boolean;
};

export type AddressMenuActions = {
  onPasteAndGo: () => void;
  onSwitchSpace: (spaceId: string) => void;
  onSwitchRegular: () => void;
  onSwitchIncognito: () => void;
  onMoveToSpace: (spaceId: string, spaceName: string) => void;
  onSetupSpaces?: () => void;
  onCloseAllTabs: () => void;
  onCloseTab: () => void;
};

export type ScreenReaderAction = { name: string; label: string; run: () => void };

export function regularTabsLabel(count: number): string {
  if (count <= 0) return "Tabs";
  return count === 1 ? "1 Tab" : `${count} Tabs`;
}

export function closeAllTabsLabel(count: number, isPrivate: boolean): string {
  if (isPrivate) return incognitoWords.closeIncognitoTabs;
  return count === 2 ? "Close Both Tabs" : `Close All ${count} Tabs`;
}

export function closeAllConfirmation(count: number, isPrivate: boolean, run: () => void): Confirmation {
  const action = closeAllTabsLabel(count, isPrivate);
  return {
    title: `${action}?`,
    message: isPrivate ? incognitoWords.closingClears : "They’ll stay in your Archive.",
    action,
    run,
  };
}

function switchSpaceChildren(context: AddressMenuContext, actions: AddressMenuActions): MenuItem[] {
  const { tab, spaces, currentSpaceId, regularCount } = context;
  const groups: MenuItem[] = spaces.length
    ? spaces.map((space): MenuItem => ({
        label: space.name,
        icon: space.symbol ?? "squareStack",
        systemImage: space.systemImage ?? "square.stack",
        checked: !tab.isPrivate && space.syncId === currentSpaceId,
        onPress: () => actions.onSwitchSpace(space.syncId),
      }))
    : [
        {
          label: regularTabsLabel(regularCount),
          icon: "iphone",
          systemImage: "iphone",
          checked: !tab.isPrivate,
          onPress: actions.onSwitchRegular,
        },
      ];
  return [
    ...groups,
    {
      label: "Incognito",
      icon: "eyes",
      systemImage: "eyes",
      checked: tab.isPrivate,
      onPress: actions.onSwitchIncognito,
    },
  ];
}

function moveSpaceChildren(context: AddressMenuContext, actions: AddressMenuActions): MenuItem[] {
  const { spaces, tabSpaceId, regularCount, offersSync } = context;
  if (spaces.length) {
    return spaces.map((space): MenuItem => {
      const here = space.syncId === tabSpaceId;
      return {
        label: space.name,
        icon: space.symbol ?? "squareStack",
        systemImage: space.systemImage ?? "square.stack",
        checked: here,
        onPress: () => {
          if (!here) actions.onMoveToSpace(space.syncId, space.name);
        },
      };
    });
  }
  const current: MenuItem = {
    label: regularTabsLabel(regularCount),
    icon: "iphone",
    systemImage: "iphone",
    checked: true,
    onPress: () => undefined,
  };
  if (offersSync && actions.onSetupSpaces) {
    return [
      {
        label: opensChoice(destinationWords.spaces),
        icon: "laptop",
        systemImage: "laptopcomputer",
        onPress: actions.onSetupSpaces,
      },
      "divider",
      current,
    ];
  }
  return [current];
}

export function addressMenuItems(context: AddressMenuContext, actions: AddressMenuActions): MenuItem[] {
  const { tab, regularCount, privateCount } = context;
  const groupCount = tab.isPrivate ? privateCount : regularCount;
  const groupItems: MenuItem[] = [
    {
      label: "Switch Spaces",
      icon: "squareOnSquare",
      systemImage: "square.on.square",
      children: switchSpaceChildren(context, actions),
    },
    ...(tab.isPrivate
      ? []
      : [
          {
            label: "Move to Space",
            icon: "arrowUpForward" as const,
            systemImage: "arrow.up.forward.square",
            children: moveSpaceChildren(context, actions),
          },
        ]),
  ];
  const closeItems: MenuItem[] = [
    ...(groupCount > 1
      ? [
          {
            label: closeAllTabsLabel(groupCount, tab.isPrivate),
            icon: "xmark" as const,
            systemImage: "xmark",
            destructive: true,
            onPress: actions.onCloseAllTabs,
          },
        ]
      : []),
    {
      label: CLOSE_TAB,
      icon: "xmark",
      systemImage: "xmark",
      destructive: true,
      onPress: actions.onCloseTab,
    },
  ];
  return [
    {
      label: "Paste and Go",
      icon: "docOnDoc",
      systemImage: "doc.on.clipboard",
      onPress: actions.onPasteAndGo,
    },
    "divider",
    ...groupItems,
    "divider",
    ...closeItems,
  ];
}

export function addressMenuScreenReaderActions(
  isPrivate: boolean,
  groupCount: number,
  { onPasteAndGo, onCloseAllTabs, onCloseTab }: Pick<AddressMenuActions, "onPasteAndGo" | "onCloseAllTabs" | "onCloseTab">,
): ScreenReaderAction[] {
  return [
    { name: "pasteAndGo", label: "Paste and Go", run: onPasteAndGo },
    ...(groupCount > 1 ? [{ name: "closeAllTabs", label: closeAllTabsLabel(groupCount, isPrivate), run: onCloseAllTabs }] : []),
    { name: "closeTab", label: CLOSE_TAB, run: onCloseTab },
  ];
}
