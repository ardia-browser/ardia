import "../src/base.css";
import "../src/styles.css";
import { createElement } from "react";
import { createRoot } from "react-dom/client";
import { useBrowser } from "../../browser/src/state/browser/store";
import { WindowContext } from "../../browser/src/state/browser/hooks";
import { browserWindowControls } from "../../browser/src/components/window/BrowserWindowControls";
import { cardTopInset, pageFrameIn } from "../../browser/src/state/windows/layout";
import { ardiaHost } from "../src/host";
import { inputRegions, startShellAbove } from "../src/shellAbove";
import { followMaximizeButtonState } from "../src/maximizeButtonState";

const S = useBrowser.getState;
S().hydrate({ profiles: { default: { id: "default", name: "Personal", color: "plum", icon: null, createdAt: 0 } }, profileOrder: ["default"] });
const windowId = S().createWindow({ url: "https://band.ardia.test/" });
S().updateSettings({ addressBar: "sidebar", autoHideTabs: true });
startShellAbove(ardiaHost!);
followMaximizeButtonState(ardiaHost!, windowId);

const cardTop = () => {
  const s = S();
  return cardTopInset(s, windowId, pageFrameIn(s, windowId));
};

Object.assign(globalThis, { bandFixture: { windowId, cardTop, regions: () => inputRegions()?.status() ?? null, settings: (next: object) => S().updateSettings(next) } });

createRoot(document.getElementById("root")!).render(createElement(WindowContext.Provider, { value: windowId }, createElement(() => browserWindowControls())));
