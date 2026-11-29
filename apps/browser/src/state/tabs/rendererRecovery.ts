import type { CrashInfo } from "../../platform/tabs";

// Reload uses the current history entry and Chromium's normal repost confirmation.
export function recoverTerminatedRenderer(
  crash: CrashInfo,
  handle: { reload(): Promise<void> } | undefined,
  previousAttempt: number | null,
  now: number,
): number | null {
  if (!handle || crash.reason !== "killed" || crash.code !== 15) return previousAttempt;
  if (previousAttempt !== null && now - previousAttempt < 60_000) return previousAttempt;
  // Keep the manual reload action available if native recovery fails.
  void handle.reload().catch(() => {});
  return now;
}
