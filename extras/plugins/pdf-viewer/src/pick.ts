import { DRAW_TOOLS } from "./draw.ts";
import { pickImages } from "./host.ts";
import type { DocumentStore } from "./store.ts";
import type { Tool } from "./types.ts";
import type { SetUi } from "./view-state.ts";

export function pickTool(doc: DocumentStore, setUi: SetUi, tool: Tool, toggles = false): void {
  setUi({ menu: false, toolsHub: false, styling: false });
  if (doc.mode === "read" && (tool === "signature" || tool === "image")) void doc.setMode("page");
  if (tool === "signature") {
    doc.openSignatureTool();
    return;
  }
  if (tool === "image") {
    void pickImages(false).then(([path]) => {
      if (path) doc.startImage(path);
    });
    return;
  }
  if (doc.tool === tool && !toggles && DRAW_TOOLS.includes(tool)) return;
  doc.setTool(tool);
}
