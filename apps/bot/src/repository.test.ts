import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { RepositoryCache } from "./repository.js";

test("read_source distinguishes a missing file on main from an unavailable cache", async (t) => {
  const repo = mkdtempSync(join(tmpdir(), "ardia-source-"));
  t.after(() => rmSync(repo, { recursive: true, force: true }));
  const git = (...args: string[]) => execFileSync("git", args, {
    cwd: repo,
    env: { PATH: process.env.PATH, GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_NOSYSTEM: "1" },
  });
  git("init", "--quiet", "--initial-branch=main", "--template=");
  mkdirSync(join(repo, "src"));
  writeFileSync(join(repo, "src/example.ts"), "export const example = 1;\n");
  git("add", "src");
  git("-c", "user.name=Test", "-c", "user.email=test@example.org", "commit", "-qm", "Seed main");

  const readFrom = (remote: string) => {
    const cache = new RepositoryCache(remote);
    t.after(() => cache.close());
    const read = cache.tools().read_source!.execute!;
    return (path: string) => read({ path, start: 1 }, { toolCallId: "test", messages: [] });
  };
  const read = readFrom(repo);
  assert.equal((await read("src/example.ts")).text, "export const example = 1;");
  assert.deepEqual(await read("src"), { error: "Choose a tracked file." });
  assert.deepEqual(await read("no/such/file.ts"), { error: "Ardia's main has no file at no/such/file.ts." });
  t.mock.method(console, "error", () => {});
  assert.deepEqual(await readFrom(join(repo, "unavailable"))("no/such/file.ts"), {
    error: "Lookup unavailable. Use another source or try again later.",
  });
});
