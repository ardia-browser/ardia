import { switchOverride } from "../../platform/launchConfig";
import { readDocument, writeDocument } from "../../platform/documents";

export const PREVIEW_DOC = "plugin-platform-preview.json";

export const PREVIEW_UNAVAILABLE =
  "isn't available in this version of Ardia: it is part of the plugin platform preview, which is off. Turn it on in Settings › Plugins › Developer, or launch with ARDIA_SWITCHES=pluginPlatformPreview=on.";

let decided: boolean | null = null;

function storedOn(): boolean {
  try {
    const text = readDocument(PREVIEW_DOC);
    return !!text && (JSON.parse(text) as { on?: unknown } | null)?.on === true;
  } catch {
    return false;
  }
}

export function pluginPlatformPreview(): boolean {
  if (decided === null) decided = switchOverride("pluginPlatformPreview") ?? storedOn();
  return decided;
}

export const pluginPlatformPreviewChosen = (): boolean => storedOn();

export function choosePluginPlatformPreview(on: boolean): boolean {
  try {
    writeDocument(PREVIEW_DOC, JSON.stringify({ on }));
    return true;
  } catch {
    return false;
  }
}

export const setPluginPlatformPreviewForTests = (on: boolean | null) => void (decided = on);
