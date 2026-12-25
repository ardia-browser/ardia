import type { Registry } from "../../src/store.ts";

export const asked: string[] = [];
export const held: { registry: Registry | null } = { registry: null };

const picked = <T,>(name: string, value: T) => async () => {
  asked.push(name);
  return value;
};

export const registry = () => held.registry;
export const watcher = () => ({ toggleOriginal: picked("original", undefined) });
export const isMac = () => true;
export const followGlass = () => {};
export const wheelImage = () => "/wheel.png";
export const pastedText = async () => "";
export const openFile = picked("openFile", undefined);
export const openPicked = picked("openPicked", 0);
export const openBlank = picked("openBlank", undefined);
export const pickImages = picked("pickImages", [] as string[]);
export const pickPdfs = picked("pickPdfs", [] as string[]);
export const pickSinglePdf = picked("pickSinglePdf", null);
export const chooseSaveFile = picked("chooseSaveFile", null);
export const chooseOutputDir = picked("chooseOutputDir", null);
export const claimKeys = () => {};
