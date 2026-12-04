export interface CommunityConfig {
  guildId?: string;
  bugsForum: string;
  ideasForum: string;
  questionsForum: string;
  needsInfoTag: string;
  possibleDuplicateTag: string;
  duplicateTag: string;
  trackedTag: string;
  platformTags: string[];
  askPlatform: boolean;
  githubToken?: string;
  fixedTag: string;
  confirmedTag: string;
  maintenanceMinutes: number;
  staleDays: number;
  aiDedupe: boolean;
}

function positive(raw: string | undefined, fallback: number): number {
  const parsed = Number.parseFloat(raw ?? "");
  return Number.isFinite(parsed) && parsed >= 0 ? parsed : fallback;
}

export function loadCommunityConfig(env: NodeJS.ProcessEnv = process.env): CommunityConfig {
  return {
    guildId: env.COMMUNITY_GUILD_ID?.trim() || undefined,
    bugsForum: env.COMMUNITY_BUGS_FORUM?.trim() || "bugs",
    ideasForum: env.COMMUNITY_IDEAS_FORUM?.trim() || "features",
    questionsForum: env.COMMUNITY_QUESTIONS_FORUM?.trim() || "questions",
    needsInfoTag: "Needs info",
    possibleDuplicateTag: "Possible duplicate",
    duplicateTag: "Duplicate",
    trackedTag: "Tracked on GitHub",
    platformTags: ["macOS", "Windows", "Linux", "iOS", "Android", "All platforms"],
    askPlatform: env.COMMUNITY_ASK_PLATFORM?.trim().toLowerCase() !== "false",
    githubToken: env.COMMUNITY_GITHUB_TOKEN?.trim() || undefined,
    fixedTag: "Fixed",
    confirmedTag: "Confirmed",
    maintenanceMinutes: positive(env.COMMUNITY_MAINTENANCE_MINUTES, 15),
    staleDays: positive(env.COMMUNITY_STALE_DAYS, 7),
    aiDedupe: env.COMMUNITY_AI_DEDUPE?.trim().toLowerCase() !== "false",
  };
}

export const LINKS = {
  site: "https://ardia.dev/",
  testflight: "https://testflight.apple.com/join/yXHasDmr",
  android: "https://github.com/ardia-browser/ardia/releases",
  nightly: "https://ardia.dev/nightly",
  releaseNotes: "https://ardia.dev/release-notes/",
  github: "https://github.com/ardia-browser/ardia",
  donate: "https://ardia.dev/donate/",
  icon: "https://ardia.dev/apple-touch-icon.png",
};

export const COLORS = {
  forest: 0x1e5141,
  sun: 0xfbb927,
  stamp: 0xb4532a,
  sage: 0x688543,
};
