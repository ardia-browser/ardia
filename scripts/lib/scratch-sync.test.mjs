import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import * as lib from "./scratch-sync.mjs";

const ignoreFile = new URL("../agent/scratch-sync.ignore", import.meta.url).pathname;
const cli = new URL("../agent/scratch-sync", import.meta.url).pathname;
const scratch = () => fs.realpathSync(fs.mkdtempSync(join(tmpdir(), "scratch-sync-test-")));
const write = (root, rel, text) => {
  fs.mkdirSync(join(root, rel, ".."), { recursive: true });
  fs.writeFileSync(join(root, rel), text);
};
const git = (cwd, ...args) => execFileSync("git", ["-C", cwd, "-c", "user.email=t@t", "-c", "user.name=t", ...args], { encoding: "utf8" }).trim();

function setup() {
  const base = scratch();
  const src = join(base, "src");
  const mirror = join(base, "mirror");
  fs.mkdirSync(src);
  const env = {
    ...process.env,
    ARDIA_SCRATCH_HOST: "testhost",
    ARDIA_SCRATCH_SYNC_ROOTS: src,
    ARDIA_SCRATCH_SYNC_MIRROR: mirror,
    ARDIA_SCRATCH_SYNC_STATE: join(base, "state"),
    ARDIA_SCRATCH_SYNC_CONFIG: join(base, "config.json"),
    ARDIA_SCRATCH_SYNC_REFERENCE: "",
  };
  const cfg = lib.settings(env);
  return { base, src, mirror, env, cfg, host: join(mirror, "testhost", "src") };
}

function upstream(base) {
  const origin = join(base, "origin.git");
  const seed = join(base, "seed");
  execFileSync("git", ["init", "-q", "--bare", "-b", "main", origin]);
  execFileSync("git", ["init", "-q", "-b", "main", seed]);
  write(seed, "app.txt", "v1\n");
  write(seed, "logo.bin", Buffer.from([0, 1, 2, 3]));
  write(seed, ".gitignore", "ignored.txt\n");
  git(seed, "add", "-A");
  git(seed, "commit", "-qm", "base");
  git(seed, "remote", "add", "origin", origin);
  git(seed, "push", "-q", "origin", "main");
  return origin;
}

test("profile data is refused even without an ignore rule; keys, .env, tokens, keychains and .ssh are not", () => {
  assert.match(lib.sensitiveReason("p/Default/Cookies"), /sensitive-name/);
  assert.match(lib.sensitiveReason("Login Data"), /sensitive-name/);
  assert.match(lib.sensitiveReason("x/Chromium/Default/Preferences"), /sensitive-dir/);
  assert.equal(lib.sensitiveReason("home/.ssh/config"), null);
  assert.equal(lib.sensitiveReason("kc/login.keychain-db"), null);
  for (const ok of ["deploy/.env.production", "keys/signing.p12", "certs/server.pem", "state/github-token.json", "creds/credentials.json", "k/id_ed25519"]) {
    assert.equal(lib.sensitiveReason(ok), null, ok);
  }
  assert.match(lib.sensitiveReason("prof/Default/Preferences", (d) => d === "prof"), /profile:prof/);
  assert.equal(lib.sensitiveReason("notes/plan.md"), null);
  assert.equal(lib.sensitiveReason("src/tokenizer.rs"), null);
});

test("caps refuse big files, big media and big archives", () => {
  const caps = lib.settings({}).caps;
  assert.match(lib.capReason("a.bin", 30 * 1024 ** 2, caps), /over-file-cap/);
  assert.match(lib.capReason("frame.png", 3 * 1024 ** 2, caps), /over-media-cap/);
  assert.match(lib.capReason("logs.tar.gz", 6 * 1024 ** 2, caps), /over-archive-cap/);
  assert.equal(lib.capReason("notes.md", 1024, caps), null);
});

test("a plain scratch folder mirrors its files minus ignored, sensitive and profile data", () => {
  const { src, cfg, host } = setup();
  write(src, "work/notes.md", "keep");
  write(src, "work/node_modules/x/index.js", "drop");
  write(src, "work/target/debug/app", "drop");
  write(src, "work/.env", "SECRET=1");
  fs.chmodSync(join(src, "work/.env"), 0o600);
  write(src, "work/run/frame.png", "small");
  write(src, "work/profile/ArdiaControl.sock.lock", "");
  write(src, "work/profile/Default/Preferences", "{}");
  write(src, "claude-501/transcript.jsonl", "drop");
  const result = lib.plan(cfg, ignoreFile);
  lib.apply(cfg, result);
  assert.equal(fs.readFileSync(join(host, "work/notes.md"), "utf8"), "keep");
  assert.ok(fs.existsSync(join(host, "work/run/frame.png")));
  assert.equal(fs.readFileSync(join(host, "work/.env"), "utf8"), "SECRET=1");
  assert.equal(fs.statSync(join(host, "work/.env")).mode & 0o777, 0o600);
  for (const gone of ["work/node_modules", "work/target", "work/profile", "claude-501"]) assert.ok(!fs.existsSync(join(host, gone)), gone);
  assert.ok(result.skips.some((s) => s.reason.startsWith("profile")));
});

test("a folder over the folder cap is skipped whole and its old mirror removed", () => {
  const { src, cfg, host } = setup();
  write(src, "big/a.txt", "x".repeat(2048));
  write(src, "big/b.txt", "x".repeat(2048));
  write(src, "small/c.txt", "ok");
  lib.apply(cfg, lib.plan(cfg, ignoreFile));
  assert.ok(fs.existsSync(join(host, "big/a.txt")));
  const tight = { ...cfg, caps: { ...cfg.caps, folder: 3000 } };
  const result = lib.plan(tight, ignoreFile);
  lib.apply(tight, result);
  assert.ok(!fs.existsSync(join(host, "big")));
  assert.ok(fs.existsSync(join(host, "small/c.txt")));
  assert.ok(lib.violations(result).some((s) => s.top === "big" && s.reason.startsWith("over-folder-cap")));
});

test("a checkout mirrors only its manifest, unpushed commits, uncommitted patch and untracked files, and restores", () => {
  const { base, src, cfg, host } = setup();
  const origin = upstream(base);
  const co = join(src, "wt");
  execFileSync("git", ["clone", "-q", origin, co]);
  git(co, "checkout", "-qb", "feature");
  write(co, "app.txt", "v2\n");
  git(co, "commit", "-qam", "unpushed");
  write(co, "app.txt", "v3 dirty\n");
  write(co, "logo.bin", Buffer.from([9, 9, 9]));
  write(co, "notes/todo.md", "untracked");
  write(co, "ignored.txt", "repo-ignored");
  write(co, "node_modules/x.js", "bulk");
  write(co, ".env.local", "TOKEN=1");
  lib.apply(cfg, lib.plan(cfg, ignoreFile));
  const mirrored = join(host, "wt");
  assert.ok(!fs.existsSync(join(mirrored, "app.txt")), "tracked files stay on the remote");
  assert.ok(fs.existsSync(join(mirrored, ".scratch-sync/unpushed.bundle")));
  assert.ok(fs.existsSync(join(mirrored, ".scratch-sync/uncommitted.patch")));
  assert.equal(fs.readFileSync(join(mirrored, "notes/todo.md"), "utf8"), "untracked");
  for (const gone of ["ignored.txt", "node_modules"]) assert.ok(!fs.existsSync(join(mirrored, gone)), gone);
  assert.equal(fs.readFileSync(join(mirrored, ".env.local"), "utf8"), "TOKEN=1");
  assert.equal(fs.statSync(join(mirrored, ".scratch-sync/uncommitted.patch")).mode & 0o777, 0o600);
  const manifest = JSON.parse(fs.readFileSync(join(mirrored, ".scratch-sync/manifest.json"), "utf8"));
  assert.equal(manifest.branch, "feature");
  assert.equal(manifest.unpushed, 1);
  assert.equal(manifest.base, git(co, "rev-parse", "origin/main"));

  const restored = join(base, "restored");
  lib.restore(mirrored, restored, { log: () => {} });
  assert.equal(git(restored, "rev-parse", "HEAD"), git(co, "rev-parse", "HEAD"));
  assert.equal(git(restored, "branch", "--show-current"), "feature");
  assert.equal(fs.readFileSync(join(restored, "app.txt"), "utf8"), "v3 dirty\n");
  assert.deepEqual([...fs.readFileSync(join(restored, "logo.bin"))], [9, 9, 9]);
  assert.equal(fs.readFileSync(join(restored, "notes/todo.md"), "utf8"), "untracked");
});

test("unpushed commits that touch profile data are not bundled", () => {
  const { base, src, cfg, host } = setup();
  const origin = upstream(base);
  const co = join(src, "leaky");
  execFileSync("git", ["clone", "-q", origin, co]);
  write(co, "profile/Default/Cookies", "session");
  git(co, "add", "-f", "profile/Default/Cookies");
  git(co, "commit", "-qm", "oops");
  const result = lib.plan(cfg, ignoreFile);
  lib.apply(cfg, result);
  assert.ok(!fs.existsSync(join(host, "leaky/.scratch-sync/unpushed.bundle")));
  assert.ok(lib.violations(result).some((s) => s.reason.startsWith("commits-touch")));
});

test("the mirror never deletes outside this host's folder", () => {
  const { src, mirror, cfg } = setup();
  write(mirror, "otherhost/src/keep.txt", "theirs");
  write(src, "a/x.txt", "1");
  lib.apply(cfg, lib.plan(cfg, ignoreFile));
  assert.equal(fs.readFileSync(join(mirror, "otherhost/src/keep.txt"), "utf8"), "theirs");
});

test("check exits 1 for something the ignore file doesn't cover and 0 once it's clean", () => {
  const { src, env } = setup();
  write(src, "w/notes.md", "fine");
  const ok = spawnSync(process.execPath, [cli, "check"], { env, encoding: "utf8" });
  assert.equal(ok.status, 0, ok.stderr);
  write(src, "w/appdata/ArdiaControl.sock.lock", "");
  write(src, "w/appdata/Preferences", "{}");
  write(src, "w/huge.bin", Buffer.alloc(26 * 1024 * 1024));
  const bad = spawnSync(process.execPath, [cli, "check"], { env, encoding: "utf8" });
  assert.equal(bad.status, 1);
  assert.match(bad.stderr, /appdata\/Preferences  profile:appdata/);
  assert.match(bad.stderr, /huge\.bin  over-file-cap/);
});

test("run without a host name stops before touching anything", () => {
  const { env, mirror } = setup();
  const r = spawnSync(process.execPath, [cli, "run"], { env: { ...env, ARDIA_SCRATCH_HOST: "" }, encoding: "utf8" });
  assert.equal(r.status, 64);
  assert.ok(!fs.existsSync(mirror));
});

test("repo source under engine/chromium and committed keystores don't block a bundle", () => {
  assert.equal(lib.sensitiveReason("vendor/chromium/module.cc", undefined, { tracked: true }), null);
  assert.equal(lib.sensitiveReason("mobile/app/debug.keystore", undefined, { tracked: true }), null);
  assert.match(lib.sensitiveReason("p/Default/Login Data", undefined, { tracked: true }), /sensitive-name/);
  assert.match(lib.sensitiveReason("vendor/chromium/module.cc"), /sensitive-dir/);
  assert.match(lib.sensitiveReason("fixture/Chromium/Default/Preferences", undefined, { tracked: true }), /sensitive-dir:Chromium/);
  assert.match(lib.sensitiveReason("fixture/WebKit/WebsiteData/state", undefined, { tracked: true }), /sensitive-dir:WebKit/);
});

test("a shallow clone's unpushed commits are saved as an mbox and restored with git am", () => {
  const { base, src, cfg, host } = setup();
  const origin = upstream(base);
  const seed = join(base, "seed");
  write(seed, "app.txt", "v1b\n");
  git(seed, "commit", "-qam", "second");
  git(seed, "push", "-q", "origin", "main");
  const co = join(src, "shallow");
  execFileSync("git", ["clone", "-q", "--depth", "1", `file://${origin}`, co]);
  write(co, "app.txt", "local\n");
  git(co, "commit", "-qam", "local work");
  lib.apply(cfg, lib.plan(cfg, ignoreFile));
  const m = JSON.parse(fs.readFileSync(join(host, "shallow/.scratch-sync/manifest.json"), "utf8"));
  assert.ok(m.bundle || m.mbox, JSON.stringify(m));
  const restored = join(base, "restored-shallow");
  lib.restore(join(host, "shallow"), restored, { log: () => {} });
  assert.equal(fs.readFileSync(join(restored, "app.txt"), "utf8"), "local\n");
  assert.equal(git(restored, "log", "-1", "--format=%s"), "local work");
});

test("a build cache marked with CACHEDIR.TAG is skipped under any name", () => {
  const { src, cfg, host } = setup();
  write(src, "codex-target/CACHEDIR.TAG", "Signature: 8a477f597d28d172789f06886806bc55");
  write(src, "codex-target/debug/app", "binary");
  write(src, "work/notes.md", "keep");
  write(src, "work/tgt-linux/CACHEDIR.TAG", "Signature: 8a477f597d28d172789f06886806bc55");
  write(src, "work/tgt-linux/debug/deps/x", "bulk");
  lib.apply(cfg, lib.plan(cfg, ignoreFile));
  assert.ok(fs.existsSync(join(host, "work/notes.md")));
  assert.ok(!fs.existsSync(join(host, "work/tgt-linux")));
  assert.ok(!fs.existsSync(join(host, "codex-target")));
});

test("a host name that isn't a plain label is refused", () => {
  const { env, mirror } = setup();
  const r = spawnSync(process.execPath, [cli, "run"], { env: { ...env, ARDIA_SCRATCH_HOST: "../evil" }, encoding: "utf8" });
  assert.equal(r.status, 64);
  assert.match(r.stderr, /invalid host name/);
  assert.ok(!fs.existsSync(join(mirror, "..", "evil")));
});

test("a symlinked host folder in the mirror is refused, not written through", () => {
  const { base, src, mirror, cfg } = setup();
  const elsewhere = join(base, "elsewhere");
  fs.mkdirSync(elsewhere);
  fs.mkdirSync(mirror, { recursive: true });
  fs.symlinkSync(elsewhere, join(mirror, "testhost"));
  write(src, "a/x.txt", "1");
  const result = lib.plan(cfg, ignoreFile);
  assert.throws(() => lib.apply(cfg, result), /isn't a plain directory/);
  lib.discard(result);
  assert.deepEqual(fs.readdirSync(elsewhere), []);
});

test("a file swapped for a symlink after listing is not copied", () => {
  const { base, src, cfg, host } = setup();
  write(base, "private/secret.txt", "do not upload");
  write(src, "a/notes.txt", "fine");
  const result = lib.plan(cfg, ignoreFile);
  fs.rmSync(join(src, "a/notes.txt"));
  fs.symlinkSync(join(base, "private/secret.txt"), join(src, "a/notes.txt"));
  const done = lib.apply(cfg, result);
  lib.discard(result);
  assert.equal(done.failed, 1);
  assert.ok(!fs.existsSync(join(host, "a/notes.txt")));
});

test("profile data added and removed again inside unpushed commits keeps the bundle out", () => {
  const { base, src, cfg, host } = setup();
  const origin = upstream(base);
  const co = join(src, "hist");
  execFileSync("git", ["clone", "-q", origin, co]);
  write(co, "prof/Login Data", "logins");
  git(co, "add", "-f", "prof/Login Data");
  git(co, "commit", "-qm", "add");
  git(co, "rm", "-q", "prof/Login Data");
  git(co, "commit", "-qm", "remove");
  const result = lib.plan(cfg, ignoreFile);
  lib.apply(cfg, result);
  lib.discard(result);
  assert.ok(!fs.existsSync(join(host, "hist/.scratch-sync/unpushed.bundle")));
  const m = JSON.parse(fs.readFileSync(join(host, "hist/.scratch-sync/manifest.json"), "utf8"));
  assert.equal(m.complete, false);
});

test("a checkout that can't be read keeps its previous mirror", () => {
  const { base, src, cfg, host } = setup();
  const origin = upstream(base);
  const co = join(src, "wt");
  execFileSync("git", ["clone", "-q", origin, co]);
  write(co, "notes.md", "untracked");
  lib.discard(lib.plan(cfg, ignoreFile));
  const first = lib.plan(cfg, ignoreFile);
  lib.apply(cfg, first);
  lib.discard(first);
  assert.ok(fs.existsSync(join(host, "wt/notes.md")));
  fs.renameSync(join(co, ".git"), join(base, "moved.git"));
  fs.writeFileSync(join(co, ".git"), `gitdir: ${join(base, "gone")}\n`);
  const second = lib.plan(cfg, ignoreFile);
  lib.apply(cfg, second);
  lib.discard(second);
  assert.ok(fs.existsSync(join(host, "wt/notes.md")));
  assert.ok(second.incomplete.has("src/wt"));
});

test("a stash survives the round trip with its reflog entry", () => {
  const { base, src, cfg, host } = setup();
  const origin = upstream(base);
  const co = join(src, "st");
  execFileSync("git", ["clone", "-q", origin, co]);
  write(co, "app.txt", "stashed change\n");
  git(co, "stash", "push", "-q", "-m", "wip");
  const result = lib.plan(cfg, ignoreFile);
  lib.apply(cfg, result);
  lib.discard(result);
  const restored = join(base, "st-restored");
  lib.restore(join(host, "st"), restored, { log: () => {} });
  assert.match(git(restored, "stash", "list"), /stash@\{0\}/);
  git(restored, "stash", "pop", "-q");
  assert.equal(fs.readFileSync(join(restored, "app.txt"), "utf8"), "stashed change\n");
});

test("a bare repository in scratch is not copied as plain files", () => {
  const { base, src, cfg, host } = setup();
  upstream(base);
  execFileSync("git", ["clone", "-q", "--bare", join(base, "origin.git"), join(src, "mirror-repo")]);
  write(src, "other/keep.txt", "1");
  const result = lib.plan(cfg, ignoreFile);
  lib.apply(cfg, result);
  lib.discard(result);
  assert.ok(!fs.existsSync(join(host, "mirror-repo")));
  assert.ok(fs.existsSync(join(host, "other/keep.txt")));
});

test("only one run holds the lock at a time", () => {
  const { base } = setup();
  const state = join(base, "lockstate");
  const release = lib.acquireLock(state);
  assert.ok(release);
  assert.equal(lib.acquireLock(state), null);
  release();
  const again = lib.acquireLock(state);
  assert.ok(again);
  again();
});

test("a plain copy of the repo uploads only what the repo doesn't have, and restore refills the rest", () => {
  const { base, src, env, host } = setup();
  upstream(base);
  const ref = join(base, "seed");
  const cfg = lib.settings({ ...env, ARDIA_SCRATCH_SYNC_REFERENCE: ref });
  write(src, "copy/app.txt", "v1\n");
  fs.chmodSync(join(src, "copy/app.txt"), 0o755);
  write(src, "copy/new-notes.md", "only here");
  const result = lib.plan(cfg, ignoreFile);
  lib.apply(cfg, result);
  lib.discard(result);
  assert.ok(!fs.existsSync(join(host, "copy/app.txt")));
  assert.ok(fs.existsSync(join(host, "copy/new-notes.md")));
  assert.match(fs.readFileSync(join(host, "copy/.scratch-sync/repo-files.tsv"), "utf8"), /\t755\tapp\.txt\n/);
  const restored = join(base, "copy-restored");
  lib.restore(join(host, "copy"), restored, { log: () => {}, refRepo: ref });
  assert.equal(fs.readFileSync(join(restored, "app.txt"), "utf8"), "v1\n");
  assert.equal(fs.statSync(join(restored, "app.txt")).mode & 0o777, 0o755);
  assert.equal(fs.readFileSync(join(restored, "new-notes.md"), "utf8"), "only here");
});

test("~/.ssh mirrors as ssh/ with its modes kept and its sockets skipped", async () => {
  const { base, src, env } = setup();
  const ssh = join(base, ".ssh");
  fs.mkdirSync(join(ssh, "sockets"), { recursive: true, mode: 0o700 });
  write(ssh, "id_ed25519", "PRIVATE");
  fs.chmodSync(join(ssh, "id_ed25519"), 0o600);
  write(ssh, "config", "Host *\n");
  write(ssh, "keys/work.keychain-db", "kc");
  const net = await import("node:net");
  const sock = join(ssh, "sockets", "cm-host");
  const server = net.createServer().listen(sock);
  await new Promise((r) => server.once("listening", r));
  try {
    const cfg = lib.settings({ ...env, ARDIA_SCRATCH_SYNC_ROOTS: `${src}:${ssh}` });
    const result = lib.plan(cfg, ignoreFile);
    lib.apply(cfg, result);
    lib.discard(result);
    const mirrored = join(cfg.mirror, "testhost", "ssh");
    assert.equal(fs.readFileSync(join(mirrored, "id_ed25519"), "utf8"), "PRIVATE");
    assert.equal(fs.statSync(join(mirrored, "id_ed25519")).mode & 0o777, 0o600);
    assert.equal(fs.statSync(mirrored).mode & 0o777, 0o700);
    assert.ok(fs.existsSync(join(mirrored, "config")));
    assert.ok(fs.existsSync(join(mirrored, "keys/work.keychain-db")));
    assert.ok(!fs.existsSync(join(mirrored, "sockets/cm-host")));
  } finally {
    server.close();
  }
});

test("a tracked profile-style Chromium/ dir stays out of the patch and the bundle; engine source under chromium/ doesn't", () => {
  const { base, src, cfg, host } = setup();
  const origin = upstream(base);
  const seed = join(base, "seed");
  write(seed, "prof/Chromium/Default/Preferences", "{}");
  write(seed, "engine/chromium/module.cc", "int a;");
  git(seed, "add", "-A");
  git(seed, "commit", "-qm", "fixtures");
  git(seed, "push", "-q", "origin", "main");
  const co = join(src, "co");
  execFileSync("git", ["clone", "-q", origin, co]);
  write(co, "prof/Chromium/Default/Preferences", '{"account":"x"}');
  write(co, "engine/chromium/module.cc", "int b;");
  const result = lib.plan(cfg, ignoreFile);
  lib.apply(cfg, result);
  lib.discard(result);
  const patch = fs.readFileSync(join(host, "co/.scratch-sync/uncommitted.patch"), "utf8");
  assert.match(patch, /engine\/chromium\/module\.cc/);
  assert.doesNotMatch(patch, /Chromium\/Default\/Preferences/);
  assert.ok(result.skips.some((s) => /patch-excludes:sensitive-dir:Chromium/.test(s.reason)));

  const co2 = join(src, "co2");
  execFileSync("git", ["clone", "-q", origin, co2]);
  write(co2, "keep/WebKit/WebsiteData/state", "s");
  git(co2, "add", "-A");
  git(co2, "commit", "-qm", "webkit data");
  const second = lib.plan(cfg, ignoreFile);
  lib.apply(cfg, second);
  lib.discard(second);
  assert.ok(!fs.existsSync(join(host, "co2/.scratch-sync/unpushed.bundle")));
  assert.equal(JSON.parse(fs.readFileSync(join(host, "co2/.scratch-sync/manifest.json"), "utf8")).complete, false);
  assert.ok(second.skips.some((s) => /commits-touch-sensitive-dir:WebKit/.test(s.reason)));
});

test("an unchanged file with a sub-millisecond mtime isn't copied again", () => {
  const { src, cfg } = setup();
  write(src, "a/x.txt", "hi");
  fs.utimesSync(join(src, "a/x.txt"), 1795742542.0757458, 1795742542.0757458);
  const first = lib.plan(cfg, ignoreFile);
  assert.equal(lib.apply(cfg, first).copied, 1);
  lib.discard(first);
  const second = lib.plan(cfg, ignoreFile);
  assert.equal(lib.apply(cfg, second).copied, 0);
  lib.discard(second);
});

test("a source root that's missing keeps its previous mirror", () => {
  const { base, src, cfg, host } = setup();
  write(src, "a/notes.md", "keep me");
  const first = lib.plan(cfg, ignoreFile);
  lib.apply(cfg, first);
  lib.discard(first);
  assert.ok(fs.existsSync(join(host, "a/notes.md")));
  fs.renameSync(src, join(base, "src-away"));
  const second = lib.plan(cfg, ignoreFile);
  lib.apply(cfg, second);
  lib.discard(second);
  assert.ok(fs.existsSync(join(host, "a/notes.md")));
  assert.ok(second.skips.some((s) => s.reason.startsWith("root-missing")));
});
