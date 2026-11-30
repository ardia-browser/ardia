import { createHash } from "node:crypto";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const MB = 1024 * 1024;

export const defaultRoots = (home = os.homedir()) => [
  { label: "ardia-scratch", path: path.join(home, "ardia-scratch") },
  { label: "scratch", path: path.join(home, "scratch") },
  { label: "ardia-wt", path: path.join(home, "ardia-wt") },
  { label: "t3-worktrees", path: path.join(home, ".t3/worktrees"), depth: 2 },
  { label: "tmp", path: "/private/tmp" },
];

export function settings(env = process.env, home = os.homedir()) {
  const configFile = env.ARDIA_SCRATCH_SYNC_CONFIG || path.join(home, ".config/ardia/scratch-sync.json");
  let saved = {};
  try {
    saved = JSON.parse(fs.readFileSync(configFile, "utf8"));
  } catch {}
  const roots = env.ARDIA_SCRATCH_SYNC_ROOTS
    ? env.ARDIA_SCRATCH_SYNC_ROOTS.split(":").filter(Boolean).map((p) => ({ label: path.basename(p).replace(/^\./, ""), path: p }))
    : defaultRoots(home);
  return {
    configFile,
    host: env.ARDIA_SCRATCH_HOST || saved.host || null,
    mirror: env.ARDIA_SCRATCH_SYNC_MIRROR || path.join(home, "Library/Mobile Documents/com~apple~CloudDocs/ardia-scratch"),
    roots,
    stateDir: env.ARDIA_SCRATCH_SYNC_STATE || path.join(home, "Library/Caches/ardia-scratch-sync"),
    caps: {
      file: Number(env.ARDIA_SCRATCH_SYNC_FILE_MB || 25) * MB,
      folder: Number(env.ARDIA_SCRATCH_SYNC_FOLDER_MB || 500) * MB,
      media: Number(env.ARDIA_SCRATCH_SYNC_MEDIA_MB || 2) * MB,
      archive: Number(env.ARDIA_SCRATCH_SYNC_ARCHIVE_MB || 5) * MB,
      gitBlob: Number(env.ARDIA_SCRATCH_SYNC_GIT_MB || 100) * MB,
    },
  };
}

const SENSITIVE_DIRS = new Set(["chromium", "webkit", ".ssh", "keychains", "mobile documents"]);
const SENSITIVE_REPO_DIRS = new Set([".ssh", "keychains"]);
const SENSITIVE_NAMES = [
  /^cookies(-journal)?$/i,
  /^(safe browsing |extension )?cookies(-journal)?$/i,
  /^login data( for account)?(-journal)?$/i,
  /^local state$/i,
  /^history(-journal)?$/i,
  /^web data(-journal)?$/i,
  /^secure preferences$/i,
  /^trust tokens(-journal)?$/i,
  /^network persistent state$/i,
  /\.(sqlite|sqlite3|db)(-wal|-shm|-journal)?$/i,
  /\.keychain(-db)?$/i,
];
const PROFILE_MARKERS = ["ArdiaControl.sock.lock", "Local State", "Cookies", "Login Data"];
const MEDIA = /\.(mov|mp4|m4v|webm|mkv|avi|png|jpe?g|gif|heic|tiff?|bmp|webp|raw|yuv|rgba|y4m)$/i;
const ARCHIVE = /\.(zip|tar|tgz|tbz2?|txz|gz|bz2|xz|zst|7z|rar)$/i;

export function sensitiveReason(rel, isProfileDir = () => false, { tracked = false } = {}) {
  const parts = rel.split("/").filter(Boolean);
  const dirs = tracked ? SENSITIVE_REPO_DIRS : SENSITIVE_DIRS;
  for (let i = 0; i < parts.length - 1; i++) {
    if (dirs.has(parts[i].toLowerCase())) return `sensitive-dir:${parts[i]}`;
  }
  const name = parts.at(-1) ?? "";
  for (const re of SENSITIVE_NAMES) if (re.test(name)) return `sensitive-name:${name}`;
  for (let i = parts.length - 1; i >= 0; i--) {
    if (isProfileDir(parts.slice(0, i).join("/"))) return `profile:${parts.slice(0, i).join("/")}`;
  }
  return null;
}

export function capReason(rel, size, caps) {
  if (size > caps.file) return `over-file-cap:${size}`;
  if (MEDIA.test(rel) && size > caps.media) return `over-media-cap:${size}`;
  if (ARCHIVE.test(rel) && size > caps.archive) return `over-archive-cap:${size}`;
  return null;
}

let emptyGitDir;
function emptyGit(stateDir) {
  if (emptyGitDir && fs.existsSync(emptyGitDir)) return emptyGitDir;
  emptyGitDir = path.join(stateDir, "empty.git");
  if (!fs.existsSync(path.join(emptyGitDir, "HEAD"))) {
    fs.mkdirSync(stateDir, { recursive: true });
    execFileSync("git", ["init", "-q", "--bare", emptyGitDir]);
  }
  return emptyGitDir;
}

function git(cwd, args, opts = {}) {
  const r = spawnSync("git", ["-C", cwd, ...args], { encoding: opts.encoding ?? "utf8", maxBuffer: 1 << 30, timeout: opts.timeout ?? 120000 });
  if (r.error) throw new Error(`git ${args[0]} in ${cwd}: ${r.error.message}`);
  return r;
}

function listNul(out) {
  return out.split("\0").filter(Boolean);
}

export function listPlain(dir, ignoreFile, stateDir) {
  const r = spawnSync("git", ["--git-dir", emptyGit(stateDir), "--work-tree", dir, "ls-files", "-o", "-z", `--exclude-from=${ignoreFile}`, "--exclude-per-directory=.gitignore"], {
    cwd: dir,
    encoding: "utf8",
    maxBuffer: 1 << 30,
    timeout: 600000,
  });
  if (r.error || r.status !== 0) throw new Error(`listing ${dir} failed: ${r.error?.message ?? r.stderr.trim()}`);
  return listNul(r.stdout);
}

export function isCheckout(dir) {
  if (!fs.existsSync(path.join(dir, ".git"))) return false;
  const r = git(dir, ["rev-parse", "-q", "--verify", "HEAD^{commit}"]);
  return r.status === 0 && git(dir, ["rev-parse", "--show-toplevel"]).stdout.trim() === fs.realpathSync(dir);
}

function profileDetector(base) {
  const cache = new Map();
  return (relDir) => {
    if (cache.has(relDir)) return cache.get(relDir);
    const abs = path.join(base, relDir);
    const hit = PROFILE_MARKERS.some((m) => fs.existsSync(path.join(abs, m)));
    cache.set(relDir, hit);
    return hit;
  };
}

export function cacheDirsOf(rels) {
  const dirs = rels.filter((r) => r === "CACHEDIR.TAG" || r.endsWith("/CACHEDIR.TAG")).map((r) => r.slice(0, -"CACHEDIR.TAG".length));
  return (rel) => dirs.some((d) => rel.startsWith(d));
}

function fileEntry(abs) {
  let st;
  try {
    st = fs.lstatSync(abs);
  } catch {
    return null;
  }
  if (!st.isFile()) return null;
  return { size: st.size, mtimeMs: st.mtimeMs };
}

export function checkoutSave(dir, ignoreFile, caps, skip) {
  const out = { files: [], generated: [], nested: [] };
  const head = git(dir, ["rev-parse", "HEAD"]).stdout.trim();
  const branch = git(dir, ["symbolic-ref", "-q", "--short", "HEAD"]).stdout.trim() || null;
  const remotes = git(dir, ["remote"]).stdout.split("\n").filter(Boolean);
  const remoteName = remotes.includes("origin") ? "origin" : remotes[0];
  const remote = remoteName ? git(dir, ["remote", "get-url", remoteName]).stdout.trim() : null;
  const hasRemoteRefs = git(dir, ["for-each-ref", "--count=1", "refs/remotes"]).stdout.trim() !== "";
  const notRemotes = hasRemoteRefs ? ["--not", "--remotes"] : [];
  const unpushed = git(dir, ["rev-list", "HEAD", ...notRemotes]).stdout.split("\n").filter(Boolean);
  const boundary = hasRemoteRefs ? git(dir, ["rev-list", "--boundary", "HEAD", "--not", "--remotes"]).stdout.split("\n").find((l) => l.startsWith("-")) : null;
  const base = unpushed.length === 0 ? head : boundary ? boundary.slice(1) : null;
  const stash = git(dir, ["rev-parse", "-q", "--verify", "refs/stash"]).status === 0;
  const manifest = { version: 1, path: dir, remote, branch, head, base, unpushed: unpushed.length, stash, bundle: false, patch: false };

  if (unpushed.length || stash) {
    const changed = base
      ? git(dir, ["diff", "--name-only", base, "HEAD"]).stdout
      : git(dir, ["ls-tree", "-r", "--name-only", "HEAD"]).stdout;
    const bad = changed.split("\n").filter(Boolean).map((f) => sensitiveReason(f, undefined, { tracked: true })).find(Boolean);
    if (bad) skip("checkout-bundle", ".scratch-sync/unpushed.bundle", `commits-touch-${bad}`);
    else {
      const tmp = path.join(os.tmpdir(), `scratch-sync-${process.pid}-${createHash("sha1").update(dir).digest("hex").slice(0, 10)}.bundle`);
      const refs = [...(unpushed.length ? ["HEAD"] : []), ...(stash ? ["refs/stash"] : [])];
      const r = git(dir, ["bundle", "create", "-q", tmp, ...refs, ...notRemotes], { timeout: 600000 });
      const shallow = git(dir, ["rev-parse", "--is-shallow-repository"]).stdout.trim() === "true";
      if (r.status !== 0 && shallow && base && unpushed.length) {
        fs.rmSync(tmp, { force: true });
        const mbox = spawnSync("git", ["-C", dir, "format-patch", "--binary", "--stdout", `${base}..HEAD`], { maxBuffer: 1 << 30, timeout: 600000 });
        if (mbox.error || mbox.status !== 0) skip("checkout-bundle", ".scratch-sync/unpushed.mbox", "format-patch-failed");
        else if (mbox.stdout.length > caps.gitBlob) skip("checkout-bundle", ".scratch-sync/unpushed.mbox", `over-git-cap:${mbox.stdout.length}`);
        else {
          out.generated.push({ rel: ".scratch-sync/unpushed.mbox", content: mbox.stdout, size: mbox.stdout.length });
          manifest.mbox = true;
        }
      } else if (r.status !== 0) skip("checkout-bundle", ".scratch-sync/unpushed.bundle", `bundle-failed:${r.stderr.trim().split("\n").at(-1)}`);
      else {
        const size = fs.statSync(tmp).size;
        if (size > caps.gitBlob) {
          skip("checkout-bundle", ".scratch-sync/unpushed.bundle", `over-git-cap:${size}`);
          fs.rmSync(tmp, { force: true });
        } else {
          out.generated.push({ rel: ".scratch-sync/unpushed.bundle", file: tmp, size });
          manifest.bundle = true;
        }
      }
    }
  }

  const dirty = git(dir, ["diff", "HEAD", "--name-only", "-z"]).stdout;
  const changedFiles = listNul(dirty);
  if (changedFiles.length) {
    const why = (f) => sensitiveReason(f, undefined, { tracked: true });
    const excluded = changedFiles.filter(why);
    for (const f of excluded) skip("checkout-patch", f, `sensitive:${why(f)}`);
    const pathspec = excluded.length ? ["--", ".", ...excluded.map((f) => `:(exclude,literal)${f}`)] : [];
    const r = spawnSync("git", ["-C", dir, "diff", "HEAD", "--binary", ...pathspec], { maxBuffer: 1 << 30, timeout: 600000 });
    if (r.error || r.status !== 0) skip("checkout-patch", ".scratch-sync/uncommitted.patch", `diff-failed`);
    else if (r.stdout.length > caps.gitBlob) skip("checkout-patch", ".scratch-sync/uncommitted.patch", `over-git-cap:${r.stdout.length}`);
    else if (r.stdout.length) {
      out.generated.push({ rel: ".scratch-sync/uncommitted.patch", content: r.stdout, size: r.stdout.length });
      manifest.patch = true;
    }
  }

  const untracked = listNul(git(dir, ["ls-files", "-o", "-z", "--exclude-standard", `--exclude-from=${ignoreFile}`]).stdout);
  const isProfile = profileDetector(dir);
  const inCache = cacheDirsOf(untracked);
  for (const rel of untracked) {
    if (inCache(rel)) continue;
    if (rel.endsWith("/")) {
      const sub = path.join(dir, rel.slice(0, -1));
      if (fs.existsSync(path.join(sub, ".git"))) out.nested.push(rel.slice(0, -1));
      continue;
    }
    const why = sensitiveReason(rel, isProfile);
    if (why) {
      skip("checkout-file", rel, why);
      continue;
    }
    const e = fileEntry(path.join(dir, rel));
    if (!e) continue;
    const cap = capReason(rel, e.size, caps);
    if (cap) {
      skip("checkout-file", rel, cap);
      continue;
    }
    out.files.push({ rel, abs: path.join(dir, rel), ...e });
  }
  out.generated.push({ rel: ".scratch-sync/manifest.json", content: Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`), size: 0 });
  out.manifest = manifest;
  return out;
}

export function ignoredNames(dir, names, ignoreFile, stateDir) {
  if (!names.length) return new Set();
  const r = spawnSync("git", ["--git-dir", emptyGit(stateDir), "--work-tree", dir, "-c", `core.excludesFile=${ignoreFile}`, "check-ignore", "--no-index", "-z", "--stdin"], {
    cwd: dir,
    input: names.join("\0") + "\0",
    encoding: "utf8",
    timeout: 60000,
  });
  if (r.error || (r.status !== 0 && r.status !== 1)) throw new Error(`check-ignore in ${dir} failed: ${r.error?.message ?? r.stderr.trim()}`);
  return new Set(listNul(r.stdout));
}

function topsOf(root, ignoreFile, stateDir) {
  const uid = process.getuid();
  let level = [""];
  for (let d = 0; d < (root.depth ?? 1); d++) {
    const next = [];
    for (const parent of level) {
      const dir = path.join(root.path, parent);
      let names;
      try {
        names = fs.readdirSync(dir);
      } catch {
        continue;
      }
      const stats = new Map();
      for (const n of names) {
        try {
          stats.set(n, fs.lstatSync(path.join(dir, n)));
        } catch {}
      }
      const keys = [...stats].map(([n, st]) => (st.isDirectory() ? `${n}/` : n));
      const ignored = ignoredNames(dir, keys, ignoreFile, stateDir);
      for (const [n, st] of stats) {
        if (st.isSymbolicLink() || st.uid !== uid) continue;
        if (ignored.has(n) || ignored.has(`${n}/`)) continue;
        if (d < (root.depth ?? 1) - 1 && !st.isDirectory()) continue;
        next.push(parent ? `${parent}/${n}` : n);
      }
    }
    level = next;
  }
  return level;
}

export function plan(cfg, ignoreFile, { only = [] } = {}) {
  const items = [];
  const skips = [];
  for (const root of cfg.roots) {
    if (!fs.existsSync(root.path)) continue;
    for (const top of topsOf(root, ignoreFile, cfg.stateDir)) {
      const abs = path.join(root.path, top);
      if (only.length && !only.some((o) => abs === o || abs.startsWith(`${o}/`) || o.startsWith(`${abs}/`))) continue;
      let st;
      try {
        st = fs.lstatSync(abs);
      } catch {
        continue;
      }
      try {
        items.push(planTop(cfg, ignoreFile, root, top, abs, st, skips));
      } catch (e) {
        skips.push({ root: root.label, top, rel: "", kind: "folder", reason: `list-failed:${e.message.split("\n")[0]}` });
        items.push({ root: root.label, top, abs, files: [], generated: [], bytes: 0, skipped: "list-failed", preserve: true });
      }
    }
  }
  return { items: items.filter(Boolean), skips };
}

export function discard(result) {
  for (const item of result.items) for (const g of item.generated) if (g.file) fs.rmSync(g.file, { force: true });
}

function planTop(cfg, ignoreFile, root, top, abs, st, skips) {
  const item = { root: root.label, top, abs, files: [], generated: [], bytes: 0, skipped: null };
  const skip = (prefix) => (kind, rel, reason) => skips.push({ root: root.label, top, rel: prefix ? `${prefix}/${rel}` : rel, kind, reason });
  if (st.isFile()) {
    const why = sensitiveReason(top) ?? capReason(top, st.size, cfg.caps);
    if (why) {
      skip("")("file", top, why);
      return null;
    }
    item.files.push({ rel: "", abs, size: st.size, mtimeMs: st.mtimeMs });
  } else if (st.isDirectory()) {
    walkDir(cfg, ignoreFile, abs, "", item, skip);
  } else return null;
  item.bytes = [...item.files, ...item.generated].reduce((s, f) => s + f.size, 0);
  if (item.bytes > cfg.caps.folder) {
    skips.push({ root: root.label, top, rel: "", kind: "folder", reason: `over-folder-cap:${item.bytes}` });
    for (const g of item.generated) if (g.file) fs.rmSync(g.file, { force: true });
    item.skipped = `over-folder-cap:${item.bytes}`;
    item.files = [];
    item.generated = [];
  }
  return item;
}

function walkDir(cfg, ignoreFile, abs, prefix, item, skip) {
  if (isCheckout(abs)) {
    const save = checkoutSave(abs, ignoreFile, cfg.caps, skip(prefix));
    for (const f of save.files) item.files.push({ ...f, rel: join(prefix, f.rel) });
    for (const g of save.generated) item.generated.push({ ...g, rel: join(prefix, g.rel) });
    for (const n of save.nested) walkDir(cfg, ignoreFile, path.join(abs, n), join(prefix, n), item, skip);
    return;
  }
  const isProfile = profileDetector(abs);
  const listed = listPlain(abs, ignoreFile, cfg.stateDir);
  const inCache = cacheDirsOf(listed);
  for (const rel of listed) {
    if (inCache(rel)) continue;
    if (rel.endsWith("/")) {
      const sub = path.join(abs, rel.slice(0, -1));
      if (fs.existsSync(path.join(sub, ".git"))) walkDir(cfg, ignoreFile, sub, join(prefix, rel.slice(0, -1)), item, skip);
      continue;
    }
    const why = sensitiveReason(rel, isProfile);
    if (why) {
      skip(prefix)("file", rel, why);
      continue;
    }
    const e = fileEntry(path.join(abs, rel));
    if (!e) continue;
    const cap = capReason(rel, e.size, cfg.caps);
    if (cap) {
      skip(prefix)("file", rel, cap);
      continue;
    }
    item.files.push({ rel: join(prefix, rel), abs: path.join(abs, rel), ...e });
  }
}

const join = (a, b) => (a && b ? `${a}/${b}` : a || b);

const sha = (buf) => createHash("sha256").update(buf).digest("hex");

export function apply(cfg, result, { log = () => {} } = {}) {
  const hostRoot = path.join(cfg.mirror, cfg.host);
  const want = new Map();
  const keepExisting = (dir) => {
    let names;
    try {
      names = fs.readdirSync(dir);
    } catch {
      return;
    }
    for (const name of names) {
      const abs = path.join(dir, name);
      const st = fs.lstatSync(abs);
      if (st.isDirectory()) keepExisting(abs);
      else want.set(path.relative(hostRoot, abs), { keep: true });
    }
  };
  for (const item of result.items) {
    if (item.preserve) keepExisting(path.join(hostRoot, item.root, item.top));
    if (item.skipped) continue;
    const base = path.join(item.root, item.top);
    for (const f of item.files) want.set(path.join(base, f.rel), { src: f.abs, size: f.size, mtimeMs: f.mtimeMs });
    for (const g of item.generated) want.set(path.join(base, g.rel), g);
  }
  let copied = 0;
  let bytes = 0;
  for (const [rel, f] of want) {
    const dest = path.join(hostRoot, rel);
    if (!dest.startsWith(`${hostRoot}/`)) throw new Error(`refusing to write outside ${hostRoot}: ${dest}`);
    if (f.keep) continue;
    const cur = fileEntry(dest);
    if (f.src) {
      if (cur && cur.size === f.size && Math.trunc(cur.mtimeMs) === Math.trunc(f.mtimeMs)) continue;
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      try {
        fs.copyFileSync(f.src, dest, fs.constants.COPYFILE_FICLONE);
        fs.chmodSync(dest, fs.statSync(f.src).mode & 0o7777);
      } catch (e) {
        log(`copy-failed\t${f.src}\t${e.code ?? e.message}`);
        continue;
      }
      fs.utimesSync(dest, new Date(), new Date(f.mtimeMs));
    } else {
      const content = f.content ?? fs.readFileSync(f.file);
      if (cur && cur.size === content.length && sha(fs.readFileSync(dest)) === sha(content)) {
        if (f.file) fs.rmSync(f.file, { force: true });
        continue;
      }
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      fs.writeFileSync(dest, content, { mode: 0o600 });
      fs.chmodSync(dest, 0o600);
      if (f.file) fs.rmSync(f.file, { force: true });
    }
    copied++;
    bytes += f.size || 0;
  }
  let removed = 0;
  const prune = (dir) => {
    let names;
    try {
      names = fs.readdirSync(dir);
    } catch {
      return;
    }
    for (const name of names) {
      const abs = path.join(dir, name);
      const rel = path.relative(hostRoot, abs);
      const st = fs.lstatSync(abs);
      if (st.isDirectory()) {
        prune(abs);
        if (fs.readdirSync(abs).length === 0) fs.rmdirSync(abs);
      } else if (!want.has(rel) && rel !== "status.json") {
        fs.rmSync(abs, { force: true });
        removed++;
      }
    }
  };
  if (fs.existsSync(hostRoot)) prune(hostRoot);
  return { copied, bytes, removed, files: want.size };
}

export function summarize(result) {
  const live = result.items.filter((i) => !i.skipped);
  const total = live.reduce((s, i) => s + i.bytes, 0);
  const files = live.reduce((s, i) => s + i.files.length + i.generated.length, 0);
  const top = [...live].sort((a, b) => b.bytes - a.bytes).slice(0, 20).map((i) => ({ path: i.abs, bytes: i.bytes, files: i.files.length + i.generated.length }));
  const reasons = {};
  for (const s of result.skips) {
    const k = s.reason.split(":")[0];
    reasons[k] = (reasons[k] ?? 0) + 1;
  }
  return { total, files, folders: live.length, top, reasons };
}

export function violations(result) {
  return result.skips.filter((s) => /^(sensitive|profile|over-file-cap|over-media-cap|over-archive-cap|over-folder-cap|over-git-cap|commits-touch)/.test(s.reason));
}

export function restore(mirrorDir, dest, { log = console.log } = {}) {
  const manifestFile = path.join(mirrorDir, ".scratch-sync/manifest.json");
  if (fs.existsSync(dest) && fs.readdirSync(dest).length) throw new Error(`${dest} exists and isn't empty`);
  if (fs.existsSync(manifestFile)) {
    const m = JSON.parse(fs.readFileSync(manifestFile, "utf8"));
    const bundle = path.join(mirrorDir, ".scratch-sync/unpushed.bundle");
    const run = (args, cwd) => {
      const r = spawnSync("git", args, { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
      if (r.status !== 0) throw new Error(`git ${args.join(" ")} failed: ${r.stderr.trim()}`);
      return r.stdout;
    };
    if (m.remote) run(["clone", "-q", "--no-checkout", m.remote, dest]);
    else if (m.bundle) run(["clone", "-q", "--no-checkout", bundle, dest]);
    else throw new Error(`${manifestFile} has no remote and no bundle`);
    if (m.bundle) run(["fetch", "-q", bundle, ...(m.unpushed ? ["HEAD"] : [])], dest);
    if (m.bundle && m.stash) run(["fetch", "-q", bundle, "refs/stash:refs/stash"], dest);
    if (m.mbox) {
      run(["checkout", "-q", "--detach", m.base], dest);
      run(["-c", "user.name=scratch-sync", "-c", "user.email=scratch-sync@localhost", "am", "-q", "--keep-cr", path.join(mirrorDir, ".scratch-sync/unpushed.mbox")], dest);
    } else run(["checkout", "-q", "--detach", m.head], dest);
    if (m.branch) run(["checkout", "-q", "-B", m.branch], dest);
    if (m.patch) run(["apply", "--binary", "--whitespace=nowarn", path.join(mirrorDir, ".scratch-sync/uncommitted.patch")], dest);
    log(`restored ${m.branch ?? m.head.slice(0, 10)} at ${m.head.slice(0, 10)} into ${dest}`);
  } else fs.mkdirSync(dest, { recursive: true });
  copyTree(mirrorDir, dest, log);
}

function copyTree(from, to, log) {
  for (const name of fs.readdirSync(from)) {
    if (name === ".scratch-sync") continue;
    const src = path.join(from, name);
    const dst = path.join(to, name);
    const st = fs.lstatSync(src);
    if (st.isDirectory()) {
      if (fs.existsSync(path.join(src, ".scratch-sync/manifest.json")) && !fs.existsSync(dst)) restore(src, dst, { log });
      else {
        fs.mkdirSync(dst, { recursive: true });
        copyTree(src, dst, log);
      }
    } else if (st.isFile()) {
      fs.mkdirSync(path.dirname(dst), { recursive: true });
      fs.copyFileSync(src, dst);
      fs.chmodSync(dst, st.mode & 0o7777);
      fs.utimesSync(dst, st.atime, st.mtime);
    }
  }
}

export function acquireLock(stateDir) {
  fs.mkdirSync(stateDir, { recursive: true });
  const lock = path.join(stateDir, "run.lock");
  try {
    const pid = Number(fs.readFileSync(lock, "utf8"));
    if (pid && pid !== process.pid) {
      try {
        process.kill(pid, 0);
        return null;
      } catch {}
    }
  } catch {}
  fs.writeFileSync(lock, String(process.pid));
  return () => fs.rmSync(lock, { force: true });
}
