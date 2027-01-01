export const SECTIONS = ["pinned", "active", "working", "snoozed", "settled"] as const;
export type Section = (typeof SECTIONS)[number];
export type Verb = "pin" | "unpin" | "settle" | "unsettle" | "unsnooze" | "archive" | "unarchive";
export type Thread = {
  id: string;
  title: string;
  status: string;
  needs: boolean;
  needsAt: number;
  question: boolean;
  grouped: boolean;
  pinned: boolean;
  settled: boolean;
  settledAt: number;
  snoozedUntil: number;
  snoozedAt: number;
  updatedAt: number;
};

export const TITLES: Record<Section, string> = { pinned: "Pinned", active: "Active", working: "Working", snoozed: "Snoozed", settled: "Settled" };
export const SETTLED_PAGE = 25;
const SHOWN = 100;
const RUNNING = new Set(["preparing", "queued", "starting", "running", "waiting"]);

export const rows = (value: unknown): any[] => (Array.isArray(value) ? value.filter((row) => row && typeof row === "object") : []);
export const line = (value: unknown, max = 160): string =>
  typeof value === "string"
    ? value
        .slice(0, 4000)
        .replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]+/g, " ")
        .replace(/\s+/g, " ")
        .trim()
        .slice(0, max)
    : "";
export const time = (value: unknown): number => (typeof value === "string" && Date.parse(value)) || 0;

export function threadOf(raw: any): Thread | null {
  if (!raw || typeof raw.id !== "string" || !/^[\w:.-]{1,200}$/.test(raw.id) || raw.archivedAt || raw.deletedAt) return null;
  if (raw.lineage?.relationshipToParent === "subagent" || raw.delegatedFrom) return null;
  const pending = raw.pendingRuntimeRequest;
  return {
    id: raw.id,
    title: line(raw.title) || "Untitled",
    status: typeof raw.status === "string" ? raw.status : "idle",
    needs: !!pending,
    needsAt: time(pending?.createdAt),
    question: pending?.kind === "user_input",
    grouped: !!raw.group,
    pinned: !!raw.pinnedAt,
    settled: raw.settledOverride === "settled",
    settledAt: time(raw.settledAt),
    snoozedUntil: time(raw.snoozedUntil),
    snoozedAt: time(raw.snoozedAt),
    updatedAt: Math.max(time(raw.latestUserMessageAt), time(raw.latestRunCompletedAt), time(raw.createdAt)),
  };
}

export function sectionOf(thread: Thread, now: number): Section {
  const raised = thread.needs && !(thread.question && thread.needsAt <= thread.snoozedAt);
  if (thread.snoozedUntil > now && !raised) return "snoozed";
  if (thread.settled) return "settled";
  if (thread.pinned) return "pinned";
  return RUNNING.has(thread.status) && !thread.needs && !thread.grouped ? "working" : "active";
}

export function verbFor(from: Section, to: Section): Verb | null {
  if (from === to || to === "working" || to === "snoozed") return null;
  if (to === "pinned") return "pin";
  if (to === "settled") return "settle";
  if (from === "pinned") return "unpin";
  if (from === "settled") return "unsettle";
  return from === "snoozed" ? "unsnooze" : null;
}

export function shown<T extends { thread: Thread; section: Section }>(all: T[], hidden: Section[], settled = SETTLED_PAGE): T[] {
  const at = (row: T) => (row.section === "settled" ? row.thread.settledAt : row.thread.updatedAt);
  return SECTIONS.filter((section) => !hidden.includes(section)).flatMap((section) =>
    all
      .filter((row) => row.section === section)
      .sort((a, b) => at(b) - at(a))
      .slice(0, section === "settled" ? settled : SHOWN),
  );
}

export function nextWake(threads: Thread[], now: number): number | null {
  const wakes = threads.map((thread) => thread.snoozedUntil).filter((at) => at > now);
  return wakes.length ? Math.min(...wakes) : null;
}
