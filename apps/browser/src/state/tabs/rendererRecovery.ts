import type { CrashInfo } from "../../platform/tabs";

export function recoverTerminatedRenderer(
  crash: CrashInfo,
  handle: { reload(): Promise<void> } | undefined,
  previousAttempt: number | null,
  now: number,
): number | null {
  if (!handle || crash.reason !== "killed" || crash.code !== 15) return previousAttempt;
  if (previousAttempt !== null && now - previousAttempt < 60_000) return previousAttempt;
  void handle.reload().catch(() => {});
  return now;
}
