import type { BrowsingDataType } from "../../profiles";
import type { Profile } from "../wire";

export type ProfilesCalls = {
  "profiles.loaded": [{}, { profiles: string[] }];
  "profiles.release": [Profile, null];
  "profiles.unloadIdle": [Profile, { status: "released" | "pending" | "busy"; tabs: string[]; heldBy?: string }];
  "profiles.deleteData": [Profile, { remaining: string[] }];
  "profiles.clearBrowsingData": [Profile & { types: BrowsingDataType[]; since: number | null }, null];
  "profiles.clearContainerStorage": [Profile & { containerId: string; types: BrowsingDataType[]; since: number | null }, { ok: boolean }];
  "profiles.deleteContainerStorage": [Profile & { containerId: string }, { ok: boolean }];
};

export type ProfilesEvents = {
  "profiles.loaded": { profile: string };
};
