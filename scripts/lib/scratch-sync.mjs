import { createHash } from "node:crypto";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const MB = 1024 * 1024;
const HOST = /^[a-z0-9][a-z0-9-]{0,62}$/;
const META = ".scratch-sync";

export const defaultRoots = (home = os.homedir()) => [
  { label: "ardia-scratch", path: path.join(home, "ardia-scratch") },
  { label: "scratch", path: path.join(home, "scratch") },
  { label: "ardia-wt", path: path.join(home, "ardia-wt") },
  { label: "t3-worktrees", path: path.join(home, ".t3/worktrees"), depth: 2 },
  { label: "tmp", path: "/private/tmp" },
  { label: "ssh", path: path.join(home, ".ssh") },
];

const capMb = (value, fallback) => {
  const n = Number(value);
  return (Number.isFinite(n) && n > 0 ? n : fallback) * MB;
};

export function settings(env = process.env, home = os.homedir()) {
  const configFile =
    env.ARDIA_SCRATCH_SYNC_CONFIG ||
    path.join(home, ".config/ardia/scratch-sync.json");
  let saved = {};
  try {
    saved = JSON.parse(fs.readFileSync(configFile, "utf8"));
  } catch {}
  const roots = env.ARDIA_SCRATCH_SYNC_ROOTS
    ? env.ARDIA_SCRATCH_SYNC_ROOTS.split(":")
        .filter(Boolean)
        .map((p) => ({ label: path.basename(p).replace(/^\./, ""), path: p }))
    : defaultRoots(home);
  const labels = roots.map((r) => r.label);
  if (
    new Set(labels).size !== labels.length ||
    labels.some((l) => !/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(l))
  ) {
    throw new Error(
      `source labels must be unique plain names: ${labels.join(", ")}`,
    );
  }
  const host = env.ARDIA_SCRATCH_HOST || saved.host || null;
  return {
    configFile,
    host: host && HOST.test(host) ? host : null,
    badHost: host && !HOST.test(host) ? host : null,
    mirror:
      env.ARDIA_SCRATCH_SYNC_MIRROR ||
      path.join(
        home,
        "Library/Mobile Documents/com~apple~CloudDocs/ardia-scratch",
      ),
    roots,
    stateDir:
      env.ARDIA_SCRATCH_SYNC_STATE ||
      path.join(home, "Library/Caches/ardia-scratch-sync"),
    refRepo:
      env.ARDIA_SCRATCH_SYNC_REFERENCE ?? path.join(home, "ardia"),
    caps: {
      file: capMb(env.ARDIA_SCRATCH_SYNC_FILE_MB, 25),
      folder: capMb(env.ARDIA_SCRATCH_SYNC_FOLDER_MB, 500),
      media: capMb(env.ARDIA_SCRATCH_SYNC_MEDIA_MB, 2),
      archive: capMb(env.ARDIA_SCRATCH_SYNC_ARCHIVE_MB, 5),
      gitBlob: capMb(env.ARDIA_SCRATCH_SYNC_GIT_MB, 100),
    },
  };
}

const SENSITIVE_DIRS = new Set(["chromium", "webkit", "mobile documents"]);
const SENSITIVE_REPO_DIRS_EXACT = new Set(["Chromium", "WebKit"]);
const SENSITIVE_NAMES = [
  /^(safe browsing |extension )?cookies(-journal|-wal|-shm)?$/i,
  /^login data( for account)?(-journal|-wal|-shm)?$/i,
  /^local state$/i,
  /^history(-journal|-wal|-shm)?$/i,
  /^web data(-journal|-wal|-shm)?$/i,
  /^secure preferences$/i,
  /^trust tokens(-journal|-wal|-shm)?$/i,
  /^network persistent state$/i,
  /^ardiacontrol\.sock(\.lock)?$/i,
  /\.(sqlite|sqlite3|db)(-wal|-shm|-journal)?$/i,
];
const PROFILE_MARKERS = [
  "ArdiaControl.sock.lock",
  "Local State",
  "Cookies",
  "Login Data",
];
const MEDIA =
  /\.(mov|mp4|m4v|webm|mkv|avi|png|jpe?g|gif|heic|tiff?|bmp|webp|raw|yuv|rgba|y4m|mp3|wav|aiff?|m4a|flac|ogg|opus|caf)$/i;
const ARCHIVE = /\.(zip|tar|tgz|tbz2?|txz|gz|bz2|xz|zst|7z|rar)$/i;

export function sensitiveReason(
  rel,
  isProfileDir = () => false,
  { tracked = false } = {},
) {
  const parts = rel.split("/").filter(Boolean);
  for (let i = 0; i < parts.length - 1; i++) {
    const hit = tracked
      ? SENSITIVE_REPO_DIRS_EXACT.has(parts[i])
      : SENSITIVE_DIRS.has(parts[i].toLowerCase());
    if (hit) return `sensitive-dir:${parts[i]}`;
  }
  const name = parts.at(-1) ?? "";
  for (const re of SENSITIVE_NAMES)
    if (re.test(name)) return `sensitive-name:${name}`;
  for (let i = parts.length - 1; i >= 0; i--) {
    if (isProfileDir(parts.slice(0, i).join("/")))
      return `profile:${parts.slice(0, i).join("/")}`;
  }
  return null;
}

export function capFor(rel, caps) {
  if (MEDIA.test(rel)) return Math.min(caps.media, caps.file);
  if (ARCHIVE.test(rel)) return Math.min(caps.archive, caps.file);
  return caps.file;
}

export function capReason(rel, size, caps) {
  const cap = capFor(rel, caps);
  if (size <= cap) return null;
  if (cap === caps.file) return `over-file-cap:${size}`;
  return MEDIA.test(rel)
    ? `over-media-cap:${size}`
    : `over-archive-cap:${size}`;
}

const gitEnv = () => {
  const env = {
    ...process.env,
    GIT_OPTIONAL_LOCKS: "0",
    GIT_NO_LAZY_FETCH: "1",
    GIT_TERMINAL_PROMPT: "0",
    GIT_CONFIG_NOSYSTEM: "1",
  };
  delete env.GIT_EXTERNAL_DIFF;
  delete env.GIT_DIR;
  delete env.GIT_WORK_TREE;
  delete env.GIT_INDEX_FILE;
  return env;
};
const SAFE_CONFIG = [
  "-c",
  "core.fsmonitor=false",
  "-c",
  "core.untrackedCache=false",
  "-c",
  "diff.autoRefreshIndex=false",
  "-c",
  "core.quotePath=false",
  "-c",
  "diff.external=",
];

function git(cwd, args, { input, buffer = false, timeout = 300000 } = {}) {
  const r = spawnSync("git", [...SAFE_CONFIG, "-C", cwd, ...args], {
    encoding: buffer ? "buffer" : "utf8",
    env: gitEnv(),
    input,
    maxBuffer: 1 << 30,
    timeout,
  });
  if (r.error) throw new Error(`git ${args[0]} in ${cwd}: ${r.error.message}`);
  return r;
}

function gitOk(cwd, args, opts) {
  const r = git(cwd, args, opts);
  if (r.status !== 0)
    throw new Error(
      `git ${args.join(" ")} in ${cwd} failed: ${String(r.stderr).trim().split("\n").at(-1)}`,
    );
  return r.stdout;
}

const listNul = (out) => String(out).split("\0").filter(Boolean);

let emptyGitDir;
function emptyGit(stateDir) {
  if (emptyGitDir && fs.existsSync(path.join(emptyGitDir, "HEAD")))
    return emptyGitDir;
  emptyGitDir = path.join(stateDir, "empty.git");
  if (!fs.existsSync(path.join(emptyGitDir, "HEAD"))) {
    fs.mkdirSync(stateDir, { recursive: true });
    execFileSync("git", ["init", "-q", "--bare", emptyGitDir], {
      env: gitEnv(),
    });
  }
  return emptyGitDir;
}

export function listPlain(dir, ignoreFile, stateDir) {
  const r = spawnSync(
    "git",
    [
      ...SAFE_CONFIG,
      "--git-dir",
      emptyGit(stateDir),
      "--work-tree",
      dir,
      "ls-files",
      "-o",
      "-z",
      `--exclude-from=${ignoreFile}`,
      "--exclude-per-directory=.gitignore",
    ],
    {
      cwd: dir,
      encoding: "utf8",
      env: gitEnv(),
      maxBuffer: 1 << 30,
      timeout: 600000,
    },
  );
  if (r.error || r.status !== 0)
    throw new Error(
      `listing ${dir} failed: ${r.error?.message ?? r.stderr.trim()}`,
    );
  return listNul(r.stdout);
}

export function ignoredNames(dir, names, ignoreFile, stateDir) {
  if (!names.length) return new Set();
  const r = spawnSync(
    "git",
    [
      ...SAFE_CONFIG,
      "--git-dir",
      emptyGit(stateDir),
      "--work-tree",
      dir,
      "-c",
      `core.excludesFile=${ignoreFile}`,
      "check-ignore",
      "--no-index",
      "-z",
      "--stdin",
    ],
    {
      cwd: dir,
      input: names.join("\0") + "\0",
      encoding: "utf8",
      env: gitEnv(),
      timeout: 60000,
    },
  );
  if (r.error || (r.status !== 0 && r.status !== 1))
    throw new Error(
      `check-ignore in ${dir} failed: ${r.error?.message ?? r.stderr.trim()}`,
    );
  return new Set(listNul(r.stdout));
}

const exists = (p) => {
  try {
    fs.lstatSync(p);
    return true;
  } catch (e) {
    if (e.code === "ENOENT" || e.code === "ENOTDIR") return false;
    return true;
  }
};

const classCache = new Map();
export function classifyDir(abs) {
  if (classCache.has(abs)) return classCache.get(abs);
  let kind = null;
  if (PROFILE_MARKERS.some((m) => exists(path.join(abs, m)))) kind = "profile";
  else if (exists(path.join(abs, "CACHEDIR.TAG"))) kind = "cache";
  else if (
    !exists(path.join(abs, ".git")) &&
    exists(path.join(abs, "HEAD")) &&
    exists(path.join(abs, "objects")) &&
    exists(path.join(abs, "refs"))
  )
    kind = "bare-repo";
  classCache.set(abs, kind);
  return kind;
}

function ancestorKind(topAbs, dirAbs) {
  const rel = path.relative(topAbs, dirAbs);
  const parts = rel ? rel.split("/") : [];
  let cur = topAbs;
  for (let i = 0; i <= parts.length; i++) {
    if (i > 0) cur = path.join(cur, parts[i - 1]);
    const kind = classifyDir(cur);
    if (kind) return { kind, at: path.relative(topAbs, cur) };
  }
  return null;
}

function checkoutState(dir) {
  if (!exists(path.join(dir, ".git"))) return "plain";
  const top = git(dir, ["rev-parse", "--show-toplevel"]);
  if (top.status !== 0) return "broken";
  if (top.stdout.replace(/\n$/, "") !== fs.realpathSync(dir)) return "plain";
  if (git(dir, ["rev-parse", "-q", "--verify", "HEAD^{commit}"]).status !== 0)
    return "unborn";
  return "checkout";
}

export const isCheckout = (dir) => checkoutState(dir) === "checkout";

const stripCredentials = (url) =>
  url && url.replace(/^([a-z][a-z0-9+.-]*:\/\/)[^@/]*@/i, "$1");

function entryOf(abs) {
  let st;
  try {
    st = fs.lstatSync(abs);
  } catch {
    return null;
  }
  if (!st.isFile()) return null;
  return { size: st.size, mtimeMs: st.mtimeMs, dev: st.dev, ino: st.ino };
}

function screenObjects(dir, refs, notRemotes, caps) {
  const names = listNul(
    gitOk(dir, [
      "log",
      "--no-renames",
      "--name-only",
      "-z",
      "--format=",
      ...refs,
      ...notRemotes,
    ]),
  );
  const bad = names
    .map((f) => sensitiveReason(f, undefined, { tracked: true }))
    .find(Boolean);
  if (bad) return `commits-touch-${bad}`;
  const objects = gitOk(dir, ["rev-list", "--objects", ...refs, ...notRemotes])
    .split("\n")
    .map((l) => l.split(" ")[0])
    .filter(Boolean);
  if (!objects.length) return null;
  const sizes = gitOk(
    dir,
    ["cat-file", "--batch-check=%(objecttype) %(objectsize)"],
    { input: objects.join("\n") + "\n" },
  );
  for (const line of sizes.split("\n")) {
    const [type, size] = line.split(" ");
    if (type === "missing") return "object-missing";
    if (type === "blob" && Number(size) > caps.file)
      return `blob-over-cap:${size}`;
  }
  return null;
}

export function checkoutSave(dir, ignoreFile, caps, skip, stage) {
  const out = { files: [], generated: [], nested: [] };
  const head = gitOk(dir, ["rev-parse", "HEAD"]).trim();
  const branch =
    git(dir, ["symbolic-ref", "-q", "--short", "HEAD"]).stdout.trim() || null;
  const remotes = gitOk(dir, ["remote"]).split("\n").filter(Boolean);
  const remoteName = remotes.includes("origin") ? "origin" : remotes[0];
  const remote = remoteName
    ? stripCredentials(gitOk(dir, ["remote", "get-url", remoteName]).trim())
    : null;
  const hasRemoteRefs =
    gitOk(dir, ["for-each-ref", "--count=1", "refs/remotes"]).trim() !== "";
  const notRemotes = hasRemoteRefs ? ["--not", "--remotes"] : [];
  const stash =
    git(dir, ["rev-parse", "-q", "--verify", "refs/stash"]).status === 0;
  const refs = ["HEAD", "--branches", ...(stash ? ["refs/stash"] : [])];
  const unpushedHead = gitOk(dir, ["rev-list", "HEAD", ...notRemotes])
    .split("\n")
    .filter(Boolean);
  const unpushedAll = gitOk(dir, ["rev-list", ...refs, ...notRemotes])
    .split("\n")
    .filter(Boolean);
  const boundary = hasRemoteRefs
    ? gitOk(dir, ["rev-list", "--boundary", "HEAD", "--not", "--remotes"])
        .split("\n")
        .find((l) => l.startsWith("-"))
    : null;
  const base =
    unpushedHead.length === 0 ? head : boundary ? boundary.slice(1) : null;
  const manifest = {
    version: 2,
    path: dir,
    remote,
    branch,
    head,
    base,
    unpushed: unpushedHead.length,
    saved: unpushedAll.length,
    stash,
    bundle: false,
    mbox: false,
    patch: false,
    complete: true,
  };
  const incomplete = (rel, reason) => {
    manifest.complete = false;
    skip("checkout", rel, reason);
  };

  if (unpushedAll.length) {
    const shallow =
      git(dir, ["rev-parse", "--is-shallow-repository"]).stdout.trim() ===
      "true";
    if (!shallow) {
      const bad = screenObjects(dir, refs, notRemotes, caps);
      if (bad) incomplete(`${META}/unpushed.bundle`, bad);
      else {
        const tmp = path.join(
          stage,
          `${createHash("sha1").update(dir).digest("hex").slice(0, 16)}.bundle`,
        );
        const r = git(
          dir,
          ["bundle", "create", "-q", tmp, ...refs, ...notRemotes],
          { timeout: 600000 },
        );
        if (r.status !== 0)
          incomplete(
            `${META}/unpushed.bundle`,
            `bundle-failed:${r.stderr.trim().split("\n").at(-1)}`,
          );
        else {
          const size = fs.statSync(tmp).size;
          if (size > caps.gitBlob)
            incomplete(`${META}/unpushed.bundle`, `over-git-cap:${size}`);
          else {
            out.generated.push({
              rel: `${META}/unpushed.bundle`,
              file: tmp,
              size,
            });
            manifest.bundle = true;
          }
        }
      }
    } else if (base && unpushedHead.length) {
      const bad = screenObjects(dir, ["HEAD"], ["--not", base], caps);
      if (bad) incomplete(`${META}/unpushed.mbox`, bad);
      else {
        const mbox = git(
          dir,
          [
            "format-patch",
            "--binary",
            "--no-renames",
            "--stdout",
            `${base}..HEAD`,
          ],
          { buffer: true, timeout: 600000 },
        );
        if (mbox.status !== 0)
          incomplete(`${META}/unpushed.mbox`, "format-patch-failed");
        else if (mbox.stdout.length > caps.gitBlob)
          incomplete(
            `${META}/unpushed.mbox`,
            `over-git-cap:${mbox.stdout.length}`,
          );
        else {
          out.generated.push({
            rel: `${META}/unpushed.mbox`,
            content: mbox.stdout,
            size: mbox.stdout.length,
          });
          manifest.mbox = true;
        }
      }
      if (stash || unpushedAll.length > unpushedHead.length)
        incomplete(`${META}/unpushed.mbox`, "shallow-clone-saves-head-only");
    } else incomplete(`${META}/unpushed.bundle`, "shallow-clone-without-base");
  }

  const isProfile = (relDir) =>
    classifyDir(path.join(dir, relDir)) === "profile";
  const diffFlags = [
    "--no-renames",
    "--no-ext-diff",
    "--no-textconv",
    "--ignore-submodules",
  ];
  const changed = listNul(
    gitOk(dir, ["diff", "HEAD", ...diffFlags, "--name-only", "-z"]),
  );
  if (changed.length) {
    const excluded = [];
    for (const f of changed) {
      const why = sensitiveReason(f, isProfile, { tracked: true });
      const e = entryOf(path.join(dir, f));
      const reason =
        why ?? (e && e.size > caps.file ? `over-file-cap:${e.size}` : null);
      if (reason) {
        excluded.push(f);
        incomplete(f, `patch-excludes:${reason}`);
      }
    }
    const pathspec = [
      "--",
      ".",
      ...excluded.map((f) => `:(exclude,literal)${f}`),
    ];
    const r = git(
      dir,
      ["diff", "HEAD", ...diffFlags, "--binary", ...pathspec],
      { buffer: true, timeout: 600000 },
    );
    if (r.status !== 0) incomplete(`${META}/uncommitted.patch`, "diff-failed");
    else if (r.stdout.length > caps.gitBlob)
      incomplete(
        `${META}/uncommitted.patch`,
        `over-git-cap:${r.stdout.length}`,
      );
    else if (r.stdout.length) {
      out.generated.push({
        rel: `${META}/uncommitted.patch`,
        content: r.stdout,
        size: r.stdout.length,
      });
      manifest.patch = true;
    }
  }

  const untracked = listNul(
    gitOk(dir, [
      "ls-files",
      "-o",
      "-z",
      "--exclude-standard",
      `--exclude-from=${ignoreFile}`,
    ]),
  );
  for (const rel of untracked) {
    if (rel.endsWith("/")) {
      if (exists(path.join(dir, rel, ".git")))
        out.nested.push(rel.slice(0, -1));
      continue;
    }
    admitFile(
      dir,
      rel,
      caps,
      (kind, r, reason) => skip(kind, r, reason),
      out.files,
    );
  }
  const content = Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`);
  out.generated.push({
    rel: `${META}/manifest.json`,
    content,
    size: content.length,
    last: true,
  });
  out.manifest = manifest;
  return out;
}

function admitFile(base, rel, caps, skip, files) {
  if (rel.split("/").includes(META) || rel.split("/").includes(".git")) {
    skip("file", rel, "reserved-name");
    return;
  }
  const dirKind = ancestorKind(base, path.join(base, path.dirname(rel)));
  if (dirKind?.kind === "cache") return;
  if (dirKind) {
    skip("file", rel, `${dirKind.kind}:${dirKind.at}`);
    return;
  }
  const why = sensitiveReason(rel);
  if (why) {
    skip("file", rel, why);
    return;
  }
  const e = entryOf(path.join(base, rel));
  if (!e) return;
  const cap = capReason(rel, e.size, caps);
  if (cap) {
    skip("file", rel, cap);
    return;
  }
  files.push({ rel, abs: path.join(base, rel), cap: capFor(rel, caps), ...e });
}

function topsOf(root, ignoreFile, stateDir, incomplete) {
  const uid = process.getuid();
  let level = [""];
  for (let d = 0; d < (root.depth ?? 1); d++) {
    const next = [];
    for (const parent of level) {
      const dir = path.join(root.path, parent);
      let names;
      try {
        names = fs.readdirSync(dir);
      } catch (e) {
        incomplete.add(parent ? `${root.label}/${parent}` : root.label);
        continue;
      }
      const stats = new Map();
      for (const n of names) {
        try {
          stats.set(n, fs.lstatSync(path.join(dir, n)));
        } catch {
          incomplete.add(`${root.label}/${parent ? `${parent}/` : ""}${n}`);
        }
      }
      const keys = [...stats].map(([n, st]) =>
        st.isDirectory() ? `${n}/` : n,
      );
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

const within = (child, parent) =>
  child === parent || child.startsWith(`${parent}/`);
const real = (p) => {
  try {
    return fs.realpathSync(p);
  } catch {
    return path.resolve(p);
  }
};

export function plan(cfg, ignoreFile, { only = [] } = {}) {
  const items = [];
  const skips = [];
  const incomplete = new Set();
  const realMirror = real(cfg.mirror);
  const realState = real(cfg.stateDir);
  fs.mkdirSync(cfg.stateDir, { recursive: true });
  const stage = fs.mkdtempSync(path.join(cfg.stateDir, "stage-"));
  const result = { items, skips, incomplete, stage, matched: 0 };
  try {
    for (const root of cfg.roots) {
      if (!fs.existsSync(root.path)) {
        incomplete.add(root.label);
        skips.push({ root: root.label, top: "", rel: "", kind: "root", reason: `root-missing:${root.path}` });
        continue;
      }
      const realRoot = real(root.path);
      if (
        within(realMirror, realRoot) ||
        within(realRoot, realMirror) ||
        within(realState, realRoot)
      ) {
        throw new Error(
          `source ${root.path} overlaps the mirror or the state dir`,
        );
      }
      for (const top of topsOf(root, ignoreFile, cfg.stateDir, incomplete)) {
        const abs = path.join(realRoot, top);
        if (only.length && !only.some((o) => within(abs, o) || within(o, abs)))
          continue;
        result.matched++;
        let st;
        try {
          st = fs.lstatSync(abs);
        } catch {
          incomplete.add(`${root.label}/${top}`);
          continue;
        }
        try {
          const item = planTop(
            cfg,
            ignoreFile,
            root,
            top,
            abs,
            st,
            skips,
            stage,
          );
          if (item) items.push(item);
        } catch (e) {
          skips.push({
            root: root.label,
            top,
            rel: "",
            kind: "folder",
            reason: `list-failed:${e.message.split("\n")[0]}`,
          });
          incomplete.add(`${root.label}/${top}`);
        }
      }
    }
  } catch (e) {
    discard(result);
    throw e;
  }
  return result;
}

export function discard(result) {
  if (result?.stage) fs.rmSync(result.stage, { recursive: true, force: true });
}

function planTop(cfg, ignoreFile, root, top, abs, st, skips, stage) {
  const item = {
    root: root.label,
    top,
    abs,
    files: [],
    generated: [],
    bytes: 0,
    skipped: null,
  };
  const skip = (prefix) => (kind, rel, reason) =>
    skips.push({
      root: root.label,
      top,
      rel: prefix ? `${prefix}/${rel}` : rel,
      kind,
      reason,
    });
  if (st.isFile()) {
    const why =
      sensitiveReason(path.basename(top)) ?? capReason(top, st.size, cfg.caps);
    if (why) {
      skips.push({ root: root.label, top, rel: "", kind: "file", reason: why });
      return null;
    }
    item.files.push({
      rel: "",
      abs,
      cap: capFor(top, cfg.caps),
      size: st.size,
      mtimeMs: st.mtimeMs,
      dev: st.dev,
      ino: st.ino,
    });
  } else if (st.isDirectory()) {
    walkDir(cfg, ignoreFile, abs, abs, "", item, skip, stage);
  } else return null;
  item.bytes = [...item.files, ...item.generated].reduce(
    (s, f) => s + f.size,
    0,
  );
  if (item.bytes > cfg.caps.folder) {
    skips.push({
      root: root.label,
      top,
      rel: "",
      kind: "folder",
      reason: `over-folder-cap:${item.bytes}`,
    });
    item.skipped = `over-folder-cap:${item.bytes}`;
    item.files = [];
    item.generated = [];
  }
  return item;
}

function walkDir(cfg, ignoreFile, topAbs, abs, prefix, item, skip, stage) {
  const guard = ancestorKind(topAbs, abs);
  if (guard) {
    if (guard.kind !== "cache")
      skip(prefix)("dir", "", `${guard.kind}:${guard.at}`);
    return;
  }
  const state = checkoutState(abs);
  if (state === "checkout") {
    const save = checkoutSave(abs, ignoreFile, cfg.caps, skip(prefix), stage);
    for (const f of save.files)
      item.files.push({ ...f, rel: join(prefix, f.rel) });
    for (const g of save.generated)
      item.generated.push({ ...g, rel: join(prefix, g.rel) });
    for (const n of save.nested)
      walkDir(
        cfg,
        ignoreFile,
        topAbs,
        path.join(abs, n),
        join(prefix, n),
        item,
        skip,
        stage,
      );
    return;
  }
  if (state === "broken") {
    skip(prefix)("dir", "", "broken-git-checkout");
    throw new Error(`broken git checkout at ${abs}`);
  }
  const listed = listPlain(abs, ignoreFile, cfg.stateDir);
  const files = [];
  for (const rel of listed) {
    if (rel.endsWith("/")) {
      const sub = path.join(abs, rel.slice(0, -1));
      if (exists(path.join(sub, ".git")))
        walkDir(
          cfg,
          ignoreFile,
          topAbs,
          sub,
          join(prefix, rel.slice(0, -1)),
          item,
          skip,
          stage,
        );
      continue;
    }
    admitFile(abs, rel, cfg.caps, skip(prefix), files);
  }
  const { keep, inRepo } = repoDedupe(cfg.refRepo, files);
  for (const f of keep) item.files.push({ ...f, rel: join(prefix, f.rel) });
  if (inRepo.length) {
    const content = Buffer.from(
      inRepo.map((f) => `${f.sha}\t${f.mode}\t${f.rel}`).join("\n") + "\n",
    );
    item.generated.push({
      rel: join(prefix, `${META}/repo-files.tsv`),
      content,
      size: content.length,
    });
  }
}

function repoDedupe(refRepo, files) {
  if (!refRepo || !files.length || !exists(path.join(refRepo, ".git")))
    return { keep: files, inRepo: [] };
  const candidates = files.filter((f) => !/[\n\t]/.test(f.abs) && !/[\n\t]/.test(f.rel));
  if (!candidates.length) return { keep: files, inRepo: [] };
  const hashed = git(refRepo, ["hash-object", "--no-filters", "--stdin-paths"], {
    input: candidates.map((f) => f.abs).join("\n") + "\n",
  });
  if (hashed.status !== 0) return { keep: files, inRepo: [] };
  const shas = hashed.stdout.trim().split("\n");
  if (shas.length !== candidates.length) return { keep: files, inRepo: [] };
  const known = git(refRepo, ["cat-file", "--batch-check=%(objectname) %(objecttype)"], {
    input: shas.join("\n") + "\n",
  });
  if (known.status !== 0) return { keep: files, inRepo: [] };
  const present = new Set(
    known.stdout
      .split("\n")
      .filter((l) => l.endsWith(" blob"))
      .map((l) => l.split(" ")[0]),
  );
  const inRepo = [];
  const skipRel = new Set();
  candidates.forEach((f, i) => {
    if (!present.has(shas[i])) return;
    let mode = 0o644;
    try {
      mode = fs.lstatSync(f.abs).mode & 0o7777;
    } catch {}
    inRepo.push({ rel: f.rel, sha: shas[i], mode: mode.toString(8) });
    skipRel.add(f.rel);
  });
  return { keep: files.filter((f) => !skipRel.has(f.rel)), inRepo };
}

function fillRepoFiles(from, to, destReal, refRepo, warnings) {
  const list = path.join(from, META, "repo-files.tsv");
  if (!fs.existsSync(list)) return;
  if (!refRepo || !exists(path.join(refRepo, ".git"))) {
    warnings.push(`${to}: ${list} names files to take from the repo, but no reference repo is at ${refRepo}`);
    return;
  }
  let missing = 0;
  for (const line of fs.readFileSync(list, "utf8").split("\n").filter(Boolean)) {
    const [sha, mode, rel] = line.split("\t");
    if (!/^[0-9a-f]{40,64}$/.test(sha) || !rel || rel.split("/").some((p) => !p || p === ".." || p === "." || p === META || p === ".git")) {
      throw new Error(`bad line in ${list}: ${line.slice(0, 80)}`);
    }
    const dst = path.join(to, rel);
    fs.mkdirSync(path.dirname(dst), { recursive: true });
    if (safeTarget(destReal, dst)) continue;
    const r = spawnSync("git", ["-C", refRepo, "cat-file", "blob", sha], { env: gitEnv(), maxBuffer: 1 << 30 });
    if (r.status !== 0) {
      missing++;
      continue;
    }
    fs.writeFileSync(dst, r.stdout, { flag: "wx" });
    fs.chmodSync(dst, Number.parseInt(mode, 8) & 0o7777 || 0o644);
  }
  if (missing) warnings.push(`${to}: ${missing} file(s) from repo-files.tsv aren't in ${refRepo}; fetch it and restore again`);
}

const join = (a, b) => (a && b ? `${a}/${b}` : a || b);
const sha = (buf) => createHash("sha256").update(buf).digest("hex");

function hostRootOf(cfg) {
  if (!cfg.host) throw new Error("no valid host name");
  fs.mkdirSync(cfg.mirror, { recursive: true });
  const mirrorReal = fs.realpathSync(cfg.mirror);
  const hostRoot = path.join(mirrorReal, cfg.host);
  const st = (() => {
    try {
      return fs.lstatSync(hostRoot);
    } catch {
      return null;
    }
  })();
  if (st && !st.isDirectory())
    throw new Error(`${hostRoot} isn't a plain directory`);
  if (!st) fs.mkdirSync(hostRoot, { mode: 0o700 });
  return hostRoot;
}

function ensureDir(hostRoot, relDir) {
  let cur = hostRoot;
  for (const part of relDir ? relDir.split("/") : []) {
    if (!part || part === "." || part === "..")
      throw new Error(`bad mirror path ${relDir}`);
    cur = path.join(cur, part);
    let st = null;
    try {
      st = fs.lstatSync(cur);
    } catch {}
    if (st && !st.isDirectory()) fs.rmSync(cur, { force: true });
    if (!st || !st.isDirectory()) fs.mkdirSync(cur, { mode: 0o700 });
    else if ((st.mode & 0o777) !== 0o700) fs.chmodSync(cur, 0o700);
  }
  return cur;
}

let tmpSeq = 0;
function publish(dir, name, writeTmp) {
  const tmp = path.join(dir, `.ss-tmp-${process.pid}-${++tmpSeq}`);
  try {
    writeTmp(tmp);
    const dest = path.join(dir, name);
    let st = null;
    try {
      st = fs.lstatSync(dest);
    } catch {}
    if (st?.isDirectory()) fs.rmSync(dest, { recursive: true, force: true });
    fs.renameSync(tmp, dest);
  } finally {
    fs.rmSync(tmp, { force: true });
  }
}

function copyChecked(f, tmp) {
  const fd = fs.openSync(
    f.abs,
    fs.constants.O_RDONLY | fs.constants.O_NOFOLLOW,
  );
  try {
    const st = fs.fstatSync(fd);
    if (!st.isFile()) throw new Error("not-a-regular-file");
    if (st.dev !== f.dev || st.ino !== f.ino)
      throw new Error("replaced-since-listing");
    if (st.size > f.cap) throw new Error(`grew-over-cap:${st.size}`);
    const out = fs.openSync(tmp, "wx", 0o600);
    try {
      const buf = Buffer.allocUnsafe(1 << 20);
      let total = 0;
      for (;;) {
        const n = fs.readSync(fd, buf, 0, buf.length, null);
        if (!n) break;
        total += n;
        if (total > f.cap) throw new Error(`grew-over-cap:${total}`);
        fs.writeSync(out, buf, 0, n);
      }
    } finally {
      fs.closeSync(out);
    }
    fs.chmodSync(tmp, st.mode & 0o7777);
    fs.utimesSync(tmp, st.atime, st.mtime);
    return st;
  } finally {
    fs.closeSync(fd);
  }
}

export function apply(cfg, result, { log = () => {} } = {}) {
  const hostRoot = hostRootOf(cfg);
  const want = new Map();
  for (const item of result.items) {
    if (item.skipped) continue;
    const base = path.posix.join(item.root, item.top);
    for (const f of item.files)
      want.set(f.rel ? `${base}/${f.rel}` : base, { ...f, kind: "file" });
    for (const g of item.generated)
      want.set(`${base}/${g.rel}`, { ...g, kind: "generated" });
  }
  const order = [...want].sort(
    ([, a], [, b]) => Number(!!a.last) - Number(!!b.last),
  );
  let copied = 0;
  let bytes = 0;
  let failed = 0;
  for (const [rel, f] of order) {
    try {
      const dir = ensureDir(
        hostRoot,
        path.posix.dirname(rel) === "." ? "" : path.posix.dirname(rel),
      );
      const name = path.posix.basename(rel);
      const dest = path.join(dir, name);
      const cur = entryOf(dest);
      if (f.kind === "file") {
        if (
          cur &&
          cur.size === f.size &&
          Math.abs(cur.mtimeMs - f.mtimeMs) < 1
        )
          continue;
        publish(dir, name, (tmp) => copyChecked(f, tmp));
      } else {
        const content = f.content ?? fs.readFileSync(f.file);
        if (
          cur &&
          cur.size === content.length &&
          sha(fs.readFileSync(dest)) === sha(content)
        )
          continue;
        publish(dir, name, (tmp) =>
          fs.writeFileSync(tmp, content, { mode: 0o600, flag: "wx" }),
        );
      }
      copied++;
      bytes += f.size || 0;
    } catch (e) {
      failed++;
      log(`copy-failed\t${rel}\t${e.code ?? e.message}`);
    }
  }
  const keep = [...result.incomplete];
  let removed = 0;
  const prune = (dir) => {
    for (const name of fs.readdirSync(dir)) {
      const abs = path.join(dir, name);
      const rel = path.relative(hostRoot, abs);
      if (keep.some((k) => within(rel, k))) continue;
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
  prune(hostRoot);
  return { copied, bytes, removed, failed, files: want.size, hostRoot };
}

export function writeStatus(hostRoot, status) {
  publish(hostRoot, "status.json", (tmp) =>
    fs.writeFileSync(tmp, `${JSON.stringify(status, null, 2)}\n`, {
      flag: "wx",
    }),
  );
}

export function summarize(result) {
  const live = result.items.filter((i) => !i.skipped);
  const total = live.reduce((s, i) => s + i.bytes, 0);
  const files = live.reduce(
    (s, i) => s + i.files.length + i.generated.length,
    0,
  );
  const top = [...live]
    .sort((a, b) => b.bytes - a.bytes)
    .slice(0, 20)
    .map((i) => ({
      path: i.abs,
      bytes: i.bytes,
      files: i.files.length + i.generated.length,
    }));
  const reasons = {};
  for (const s of result.skips) {
    const k = s.reason.split(":")[0];
    reasons[k] = (reasons[k] ?? 0) + 1;
  }
  return {
    total,
    files,
    folders: live.length,
    top,
    reasons,
    incomplete: [...result.incomplete],
  };
}

export function violations(result) {
  return result.skips.filter((s) =>
    /^(sensitive|profile|over-|blob-over-cap|commits-touch|list-failed|broken-git|patch-excludes|bare-repo|object-missing|reserved-name)/.test(
      s.reason,
    ),
  );
}

const REMOTE = /^(https:\/\/|ssh:\/\/|git@[A-Za-z0-9.-]+:|file:\/\/|\/)/;

function safeTarget(destReal, target) {
  const parent = real(path.dirname(target));
  if (!within(parent, destReal))
    throw new Error(
      `refusing to write ${target}: it resolves outside ${destReal}`,
    );
  let st = null;
  try {
    st = fs.lstatSync(target);
  } catch {}
  if (st && !st.isFile() && !st.isDirectory())
    throw new Error(`refusing to overwrite ${target}: not a regular file`);
  return st;
}

export function restore(mirrorPath, dest, { log = console.log, refRepo = path.join(os.homedir(), "ardia") } = {}) {
  const from = fs.realpathSync(mirrorPath);
  const destAbs = path.resolve(dest);
  if (within(destAbs, from) || within(from, destAbs))
    throw new Error("the destination and the mirror path overlap");
  let st = null;
  try {
    st = fs.lstatSync(destAbs);
  } catch {}
  if (
    st &&
    (st.isSymbolicLink() || !st.isDirectory() || fs.readdirSync(destAbs).length)
  )
    throw new Error(`${destAbs} exists and isn't an empty directory`);
  if (fs.statSync(from).isFile()) {
    fs.mkdirSync(path.dirname(destAbs), { recursive: true });
    fs.copyFileSync(from, destAbs);
    fs.chmodSync(destAbs, fs.statSync(from).mode & 0o7777);
    return;
  }
  const manifestFile = path.join(from, META, "manifest.json");
  const warnings = [];
  if (fs.existsSync(manifestFile)) {
    const m = JSON.parse(fs.readFileSync(manifestFile, "utf8"));
    if (typeof m.head !== "string" || !/^[0-9a-f]{40,64}$/.test(m.head))
      throw new Error(`${manifestFile} has no valid head`);
    if (m.base != null && !/^[0-9a-f]{40,64}$/.test(m.base))
      throw new Error(`${manifestFile} has an invalid base`);
    if (
      m.branch != null &&
      (typeof m.branch !== "string" || m.branch.startsWith("-"))
    )
      throw new Error(`${manifestFile} has an invalid branch`);
    const bundle = path.join(from, META, "unpushed.bundle");
    const mbox = path.join(from, META, "unpushed.mbox");
    const patch = path.join(from, META, "uncommitted.patch");
    for (const [flag, file] of [
      ["bundle", bundle],
      ["mbox", mbox],
      ["patch", patch],
    ]) {
      if (m[flag] && !fs.existsSync(file))
        throw new Error(
          `incomplete backup: the manifest lists ${path.basename(file)} but it's missing`,
        );
    }
    if (m.complete === false)
      warnings.push(
        "this backup was incomplete when taken (see skips.jsonl on the source Mac)",
      );
    const run = (args, cwd) => {
      const r = spawnSync("git", args, {
        cwd,
        encoding: "utf8",
        env: gitEnv(),
        stdio: ["ignore", "pipe", "pipe"],
      });
      if (r.status !== 0)
        throw new Error(`git ${args.join(" ")} failed: ${r.stderr.trim()}`);
      return r.stdout;
    };
    if (m.remote) {
      if (typeof m.remote !== "string" || !REMOTE.test(m.remote))
        throw new Error(`${manifestFile} has an unsupported remote`);
      run(["clone", "-q", "--no-checkout", "--", m.remote, destAbs]);
    } else if (m.bundle)
      run(["clone", "-q", "--no-checkout", "--", bundle, destAbs]);
    else throw new Error(`${manifestFile} has no remote and no bundle`);
    if (m.bundle) {
      run(
        [
          "fetch",
          "-q",
          "--update-head-ok",
          "--",
          bundle,
          "+refs/heads/*:refs/heads/*",
        ],
        destAbs,
      );
      if (m.unpushed) run(["fetch", "-q", "--", bundle, "HEAD"], destAbs);
      if (m.stash) {
        run(["fetch", "-q", "--", bundle, "refs/stash"], destAbs);
        const stashSha = run(["rev-parse", "FETCH_HEAD"], destAbs).trim();
        run(
          ["stash", "store", "-m", "restored by scratch-sync", stashSha],
          destAbs,
        );
      }
    }
    if (m.mbox) {
      run(["checkout", "-q", "--detach", m.base], destAbs);
      run(
        [
          "-c",
          "user.name=scratch-sync",
          "-c",
          "user.email=scratch-sync@localhost",
          "am",
          "-q",
          "--keep-cr",
          mbox,
        ],
        destAbs,
      );
      warnings.push(
        "unpushed commits were re-applied from an mbox, so their commit ids differ",
      );
    } else run(["checkout", "-q", "--detach", m.head], destAbs);
    if (m.branch) run(["checkout", "-q", "-B", m.branch], destAbs);
    if (m.patch)
      run(["apply", "--binary", "--whitespace=nowarn", patch], destAbs);
    log(
      `restored ${m.branch ?? m.head.slice(0, 10)} at ${m.head.slice(0, 10)} into ${destAbs}`,
    );
  } else fs.mkdirSync(destAbs, { recursive: true });
  const destReal = fs.realpathSync(destAbs);
  copyTree(from, destAbs, destReal, log, warnings, refRepo);
  fillRepoFiles(from, destAbs, destReal, refRepo, warnings);
  for (const w of warnings) log(`warning: ${w}`);
  return warnings;
}

function copyTree(from, to, destReal, log, warnings, refRepo) {
  for (const name of fs.readdirSync(from)) {
    if (name === META || name === ".git" || name.startsWith(".ss-tmp-"))
      continue;
    const src = path.join(from, name);
    const dst = path.join(to, name);
    const st = fs.lstatSync(src);
    const cur = safeTarget(destReal, dst);
    if (st.isDirectory()) {
      if (fs.existsSync(path.join(src, META, "manifest.json")) && !cur)
        warnings.push(...(restore(src, dst, { log, refRepo }) ?? []));
      else {
        if (!cur) fs.mkdirSync(dst);
        else if (!cur.isDirectory())
          throw new Error(`refusing to replace ${dst} with a directory`);
        copyTree(src, dst, destReal, log, warnings, refRepo);
        fillRepoFiles(src, dst, destReal, refRepo, warnings);
      }
    } else if (st.isFile()) {
      if (cur?.isDirectory())
        throw new Error(`refusing to replace directory ${dst} with a file`);
      fs.copyFileSync(src, dst);
      fs.chmodSync(dst, st.mode & 0o7777);
      fs.utimesSync(dst, st.atime, st.mtime);
    }
  }
}

export function acquireLock(stateDir) {
  fs.mkdirSync(stateDir, { recursive: true });
  const lock = path.join(stateDir, "run.lock");
  const me = `${process.pid}`;
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      const fd = fs.openSync(lock, "wx", 0o600);
      fs.writeSync(fd, me);
      fs.closeSync(fd);
      return () => {
        try {
          if (fs.readFileSync(lock, "utf8") === me) fs.rmSync(lock);
        } catch {}
      };
    } catch (e) {
      if (e.code !== "EEXIST") throw e;
      const pid = Number(fs.readFileSync(lock, "utf8"));
      let alive = false;
      try {
        process.kill(pid, 0);
        alive = pid > 0;
      } catch (err) {
        alive = err.code === "EPERM";
      }
      if (alive) return null;
      fs.rmSync(lock, { force: true });
    }
  }
  return null;
}
