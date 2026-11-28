import { nativeModule, type ChooseOptions, type ConfirmOptions, type PickedFileIdentity, type PickedFolderIdentity, type PromptOptions } from "@ardia/shell";

export type { ChooseOptions };

const Dialogs = nativeModule("ArdiaDialogs");

export const confirm = (options: ConfirmOptions) => Dialogs.confirm(options);
export const canDismissShownOnlyDialogs = () => Dialogs.dismissesShownOnly === true;
export const dismissShownOnlyDialogs = async (key?: string) => {
  await Dialogs.dismissShownOnly?.(key ?? null);
};
export const choose = async (options: ChooseOptions) => (Dialogs.choose ? Dialogs.choose(options) : { choice: -1, unshown: true });
export const prompt = (options: PromptOptions) => Dialogs.prompt(options);
export const pickFiles = () => Dialogs.pickFiles();
export const pickFilesIdentified = (): Promise<PickedFileIdentity[]> | null => Dialogs.pickFilesIdentified?.() ?? null;
export const pickFolder = (current: string | null, prompt: string | null = null) => Dialogs.pickFolder(current, prompt);
export async function pickFolderIdentified(current: string | null, prompt: string | null = null): Promise<{ path: string; identity: { device: number; inode: number } | null; identified: boolean } | null> {
  if (!Dialogs.pickFolderIdentified) {
    const path = await Dialogs.pickFolder(current, prompt);
    return path ? { path, identity: null, identified: false } : null;
  }
  const picked: PickedFolderIdentity | null = await Dialogs.pickFolderIdentified(current, prompt);
  if (!picked || typeof picked.path !== "string") return null;
  const whole = (v: unknown): v is number => typeof v === "number" && Number.isSafeInteger(v) && v >= 0;
  return { path: picked.path, identity: whole(picked.device) && whole(picked.inode) ? { device: picked.device, inode: picked.inode } : null, identified: true };
}
