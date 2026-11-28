import {
  nativeModule,
  type OfficialCandidate,
  type OfficialFetchProgress,
  type OfficialFetchResult,
  type OfficialPinned,
  type PluginExit,
  type PluginFetchResult,
  type PluginFetchSpec,
  type PluginFileReadResult,
  type PluginFilesResult,
  type PluginFilesSpec,
  type PluginFolderEntry,
  type PluginFolderCreateResult,
  type PluginFolderIdentity,
  type PluginFolderInfo,
  type PluginLine,
  type PluginProgramsResult,
  type PluginProgramsSpec,
  type PluginProgramRegistry,
  type PluginRemoveResult,
  type PluginStartResult,
  type PluginStartSpec,
  type PluginStorageReadResult,
} from "@ardia/shell";

export type {
  OfficialCandidate,
  OfficialFetchProgress,
  OfficialFetchResult,
  OfficialPinned,
  PluginExit,
  PluginFetchResult,
  PluginFetchSpec,
  PluginFileReadResult,
  PluginFilesResult,
  PluginFilesSpec,
  PluginFolderEntry,
  PluginFolderCreateResult,
  PluginFolderIdentity,
  PluginFolderInfo,
  PluginLine,
  PluginProgramsResult,
  PluginProgramsSpec,
  PluginProgramRegistry,
  PluginRemoveResult,
  PluginStartResult,
  PluginStartSpec,
  PluginStorageReadResult,
};

let bound: ReturnType<typeof nativeModule<"ArdiaPlugins">> | null = null;
const Plugins = () => (bound ??= nativeModule("ArdiaPlugins"));

export const pluginsFolder = () => Plugins().folder();
export const listPluginFolders = () => Plugins().list();
export const startPluginProcess = (spec: PluginStartSpec) => Plugins().start(spec);
export const stopPluginProcess = (name: string, run: number, graceMs: number) => Plugins().stop(name, run, graceMs);
export const replyToPlugin = (name: string, run: number, line: string) => Plugins().reply(name, run, line);
export const sendToPlugin = (name: string, run: number, line: string) => Plugins().event(name, run, line);
export const callPlugin = (name: string, run: number, line: string) => Plugins().call(name, run, line);
export const reserveNotice = (name: string, run: number): Promise<boolean> => {
  const plugins = Plugins();
  return plugins.noticeReserve ? plugins.noticeReserve(name, run).catch(() => false) : Promise.resolve(true);
};
export const releaseNotice = (name: string, run: number) => Plugins().noticeRelease?.(name, run);
export const noticeToPlugin = (name: string, run: number, line: string) => {
  const plugins = Plugins();
  if (plugins.notice) plugins.notice(name, run, line);
  else plugins.call(name, run, line);
};
export const removePluginFiles = (name: string, official: boolean, folderId: string | null) => Plugins().remove(name, official, folderId);
export const linkPluginPrograms = (spec: PluginProgramsSpec) => Plugins().linkPrograms(spec);
export const unlinkPluginPrograms = (name: string, programs: string[], remove: boolean) => Plugins().unlinkPrograms(name, programs, remove);
export const sweepPluginPrograms = (active: string[]) => Plugins().sweepPrograms(active);
export const takeAfterUpdateQuitStops = () => Plugins().takeAfterUpdateQuitStops();
export const setAfterUpdateQuitConsent = (consent: string) => Plugins().setAfterUpdateQuitConsent(consent);
export const legacyProgramsInstalled = () => Plugins().legacyProgramsInstalled();
export const programRegistry = () => Plugins().programRegistry();
export const revealPluginLog = (name: string) => Plugins().revealLog(name);
export const revealPluginsFolder = () => Plugins().revealFolder();
export const focusPluginPage = (tabId: string) => Plugins().focusPage(tabId);
export const devSnapshotPluginPage = (name: string, path: string) => Plugins().devSnapshotPage(name, path);
export async function devEvalPluginPage(target: string, body: string): Promise<unknown> {
  const answer = JSON.parse(await Plugins().devEvalPage(target, body)) as { result?: unknown; error?: string };
  if (answer.error !== undefined) throw new Error(answer.error.replace(/^Error: /, ""));
  return answer.result ?? null;
}
export const officialPluginsPinned = () => Plugins().officialPlugins();
export const fetchOfficialPlugin = (name: string) => Plugins().fetchOfficial(name);
export const cancelOfficialPluginFetch = (name: string) => Plugins().cancelOfficialFetch(name);
export const promoteOfficialPlugin = (name: string, folderId: string, approved: string) => Plugins().promoteOfficial(name, folderId, approved);
export const onOfficialFetchProgress = (listener: (e: OfficialFetchProgress) => void) => Plugins().addListener("onOfficialFetch", listener);
export const hostFetchPlugin = (spec: PluginFetchSpec) => Plugins().hostFetch(spec);
export const readPluginStorage = (name: string) => Plugins().storageRead(name);
export const writePluginStorage = (name: string, text: string) => Plugins().storageWrite(name, text);
export const readPluginFile = (name: string, folderId: string, approved: string, path: string) => Plugins().readPluginFile(name, folderId, approved, path);
export const onPluginLine = (listener: (e: PluginLine) => void) => Plugins().addListener("onLine", listener);
export const onPluginExit = (listener: (e: PluginExit) => void) => Plugins().addListener("onExit", listener);
export const filesCall = (spec: PluginFilesSpec) => Plugins().filesCall(spec);
export const filesWatch = (id: string, plugin: string, root: string | null, access: string | null = null, rootIdentity: PluginFolderIdentity | null = null) => Plugins().filesWatch(id, plugin, root, access, rootIdentity);
export const filesRevoke = (plugin: string, root: string | null): Promise<boolean> =>
  Promise.resolve(Plugins().filesRevoke(plugin, root)).then(
    (drained) => drained !== false,
    () => false,
  );
export const filesTicket = () => Plugins().filesTicket();
export const setPlatformPreview = (on: boolean) => Plugins().setPlatformPreview(on);
export const pluginFolderCreate = (parent: string, parentIdentity: PluginFolderIdentity | null, name: string, grandparentIdentity: PluginFolderIdentity | null = null) =>
  Plugins().pluginFolderCreate(parent, parentIdentity, name, grandparentIdentity);
export const filesUnwatch = (id: string) => Plugins().filesUnwatch(id);
export const pluginFolderInfo = (path: string) => Plugins().pluginFolderInfo(path);
export const onPluginChannelClosed = (listener: (e: { name: string; run: number }) => void) => Plugins().addListener("onChannelClosed", listener);
export const onPluginFilesChange = (listener: (e: { id: string; paths: string[]; gone?: boolean }) => void) => Plugins().addListener("onFilesChange", listener);
