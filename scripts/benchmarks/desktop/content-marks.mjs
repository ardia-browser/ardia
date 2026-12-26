import { copyFileSync, existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { sleep } from "../../lib/instance.mjs";

export function contentMarks(marks, since, window) {
  const content = marks.find((m) => m.content >= since && (window === undefined || m.window === window));
  return { content, committed: content && marks.find((m) => m.committed >= content.content && m.window === content.window) };
}

export async function waitForContentMarks(read, since, window, timeoutMs = 5000) {
  let found = contentMarks(read(), since, window);
  for (const end = Date.now() + timeoutMs; !found.committed && Date.now() < end; ) {
    await sleep(20);
    found = contentMarks(read(), since, window);
  }
  return found;
}

export async function keepMissingMark({ dir, marks, appLog, windows, picture }) {
  try {
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(dir, { recursive: true });
    const kept = [];
    for (const [name, from] of [["marks.jsonl", marks], ["app.log", appLog]]) {
      if (!existsSync(from)) continue;
      copyFileSync(from, join(dir, name));
      kept.push(name);
    }
    const state = await windows().catch((error) => ({ error: error.message }));
    writeFileSync(join(dir, "windows.json"), JSON.stringify(state, null, 2));
    kept.push("windows.json");
    if (picture(join(dir, "window.png"))) kept.push("window.png");
    const frames = (state?.windows ?? []).map((w) => w.frame_count).filter(Number.isFinite);
    const drawn = frames.length ? `frames its windows drew: ${frames.join(", ")}` : "its window state couldn't be read";
    return `${drawn}; ${kept.join(", ")} in ${dir}`;
  } catch (error) {
    return `nothing could be kept: ${error.message}`;
  }
}
