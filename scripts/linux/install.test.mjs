import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";

const INSTALLER = join(dirname(fileURLToPath(import.meta.url)), "install.sh");
const LINUX_ONLY = { skip: process.platform !== "linux" && "install.sh needs GNU cp and realpath" };
const scratch = mkdtempSync(join(tmpdir(), "ardia-install-test-"));
after(() => rmSync(scratch, { recursive: true, force: true }));

function put(path, text, mode = 0o644) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text);
  chmodSync(path, mode);
}

function extractedPackage(name) {
  const root = join(scratch, name, "ardia");
  put(join(root, "lib/ardia/chrome"), "chrome", 0o755);
  put(join(root, "lib/ardia/ardia-launch"), "#!/bin/sh\n", 0o755);
  put(join(root, "lib/ardia/ardia-ui/index.html"), "<html></html>");
  put(join(root, "bin/ardia"), "#!/bin/sh\n", 0o755);
  put(join(root, "share/applications/ardia.desktop"), "[Desktop Entry]\nName=Ardia\nExec=ardia %U\n");
  put(join(root, "share/applications/ardia-little.desktop"), "[Desktop Entry]\nName=Little Ardia\nNoDisplay=true\nExec=ardia --little %U\n");
  put(join(root, "share/icons/hicolor/256x256/apps/ardia.png"), "png");
  put(join(root, "share/polkit-1/actions/dev.ardia.linux.policy"), "<policyconfig/>");
  put(join(root, "share/apparmor.d/ardia"), "profile ardia /usr/lib/ardia/chrome flags=(unconfined) {\n}\n");
  copyFileSync(INSTALLER, join(root, "install.sh"));
  chmodSync(join(root, "install.sh"), 0o755);
  return root;
}

function run(script, args) {
  return spawnSync("bash", [script, ...args], { encoding: "utf8", env: { PATH: process.env.PATH, LANG: "C" } });
}

const INSTALLED = ["usr/bin/ardia", "usr/lib/ardia/chrome", "usr/share/applications/ardia.desktop", "usr/share/applications/ardia-little.desktop", "usr/share/icons/hicolor/256x256/apps/ardia.png", "usr/share/polkit-1/actions/dev.ardia.linux.policy"];

test("--uninstall removes everything a staged install put down and keeps unrelated files", LINUX_ONLY, () => {
  const root = extractedPackage("roundtrip");
  const stage = join(scratch, "roundtrip-stage");
  const installed = run(join(root, "install.sh"), ["--destdir", stage]);
  assert.equal(installed.status, 0, installed.stderr);
  for (const path of INSTALLED) assert.ok(existsSync(join(stage, path)), path);
  put(join(stage, "usr/bin/other"), "keep");
  put(join(stage, "usr/share/applications/other.desktop"), "keep");
  put(join(stage, "usr/share/applications/ardia-notes.desktop"), "[Desktop Entry]\nExec=/opt/notes/bin/ardia-notes %U\n");
  const removed = run(join(root, "install.sh"), ["--uninstall", "--destdir", stage]);
  assert.equal(removed.status, 0, removed.stderr);
  for (const path of [...INSTALLED, "usr/lib/ardia"]) assert.ok(!existsSync(join(stage, path)), path);
  assert.equal(readFileSync(join(stage, "usr/bin/other"), "utf8"), "keep");
  assert.equal(readFileSync(join(stage, "usr/share/applications/other.desktop"), "utf8"), "keep");
  assert.ok(existsSync(join(stage, "usr/share/applications/ardia-notes.desktop")), "an ardia-named entry that runs something else stays");
  assert.match(removed.stdout, /Ardia is uninstalled/);
});

test("--uninstall with a custom prefix leaves another prefix's launcher, desktop entry and the shared policy alone", LINUX_ONLY, () => {
  const root = extractedPackage("prefix");
  const stage = join(scratch, "prefix-stage");
  assert.equal(run(join(root, "install.sh"), ["--destdir", stage]).status, 0);
  assert.equal(run(join(root, "install.sh"), ["--prefix", "/opt/ardia", "--destdir", stage]).status, 0);
  const removed = run(join(root, "install.sh"), ["--uninstall", "--prefix", "/opt/ardia", "--destdir", stage]);
  assert.equal(removed.status, 0, removed.stderr);
  assert.ok(!existsSync(join(stage, "opt/ardia/lib/ardia")));
  assert.ok(!existsSync(join(stage, "opt/ardia/bin/ardia")));
  for (const path of INSTALLED) assert.ok(existsSync(join(stage, path)), path);
});

test("--uninstall leaves a launcher or desktop entry that isn't Ardia's", LINUX_ONLY, () => {
  const root = extractedPackage("foreign");
  const stage = join(scratch, "foreign-stage");
  assert.equal(run(join(root, "install.sh"), ["--destdir", stage]).status, 0);
  put(join(stage, "usr/bin/ardia"), "#!/bin/sh\nexec something-else\n", 0o755);
  put(join(stage, "usr/share/applications/ardia.desktop"), "[Desktop Entry]\nExec=/somewhere/else %U\n");
  assert.equal(run(join(root, "install.sh"), ["--uninstall", "--destdir", stage]).status, 0);
  assert.ok(existsSync(join(stage, "usr/bin/ardia")));
  assert.ok(existsSync(join(stage, "usr/share/applications/ardia.desktop")));
  assert.ok(existsSync(join(stage, "usr/share/icons/hicolor/256x256/apps/ardia.png")));
  assert.ok(!existsSync(join(stage, "usr/lib/ardia")));
});

test("--uninstall refuses a prefix with no Ardia in it and touches nothing", LINUX_ONLY, () => {
  const root = extractedPackage("empty");
  const stage = join(scratch, "empty-stage");
  put(join(stage, "usr/lib/ardia/keep"), "keep");
  const removed = run(join(root, "install.sh"), ["--uninstall", "--destdir", stage]);
  assert.equal(removed.status, 1);
  assert.match(removed.stderr, /no Ardia installed under \/usr/);
  assert.ok(existsSync(join(stage, "usr/lib/ardia/keep")));
});

test("--uninstall without --destdir needs root", { skip: process.getuid?.() === 0 }, () => {
  const removed = run(INSTALLER, ["--uninstall", "--prefix", join(scratch, "nowhere")]);
  assert.equal(removed.status, 1);
  assert.match(removed.stderr, /needs root/);
});

test("a staged install carries no uninstaller copy, so distribution packages don't ship one", LINUX_ONLY, () => {
  const root = extractedPackage("nocopy");
  const stage = join(scratch, "nocopy-stage");
  assert.equal(run(join(root, "install.sh"), ["--destdir", stage]).status, 0);
  assert.ok(!existsSync(join(stage, "usr/lib/ardia/install.sh")));
});

test("--uninstall keeps the shared polkit policy while another tarball install still uses it, and removes it with the last one", LINUX_ONLY, () => {
  const root = extractedPackage("two");
  const stage = join(scratch, "two-stage");
  for (const prefix of ["/opt/one", "/opt/two"]) assert.equal(run(join(root, "install.sh"), ["--prefix", prefix, "--destdir", stage]).status, 0);
  put(join(stage, "var/lib/ardia/installs"), "/opt/one\n/opt/two\n");
  const policy = join(stage, "usr/share/polkit-1/actions/dev.ardia.linux.policy");
  const first = run(join(root, "install.sh"), ["--uninstall", "--prefix", "/opt/one", "--destdir", stage]);
  assert.equal(first.status, 0, first.stderr);
  assert.ok(!existsSync(join(stage, "opt/one/lib/ardia")));
  assert.ok(existsSync(policy), "the policy stays for /opt/two");
  assert.equal(readFileSync(join(stage, "var/lib/ardia/installs"), "utf8"), "/opt/two\n");
  const last = run(join(root, "install.sh"), ["--uninstall", "--prefix", "/opt/two", "--destdir", stage]);
  assert.equal(last.status, 0, last.stderr);
  assert.ok(!existsSync(policy), "the last install takes the policy with it");
  assert.ok(!existsSync(join(stage, "var/lib/ardia/installs")));
});

test("a prefix with . parts or doubled slashes installs and uninstalls as its canonical form", LINUX_ONLY, () => {
  const root = extractedPackage("canonical");
  const stage = join(scratch, "canonical-stage");
  assert.equal(run(join(root, "install.sh"), ["--prefix", "//opt/./ardia/", "--destdir", stage]).status, 0);
  assert.equal(readFileSync(join(stage, "opt/ardia/bin/ardia"), "utf8"), '#!/usr/bin/env sh\nexec "/opt/ardia/lib/ardia/ardia-launch" "$@"\n');
  assert.match(readFileSync(join(stage, "opt/ardia/share/applications/ardia.desktop"), "utf8"), /^Exec=\/opt\/ardia\/bin\/ardia /m);
  const removed = run(join(root, "install.sh"), ["--uninstall", "--prefix", "/opt/ardia", "--destdir", stage]);
  assert.equal(removed.status, 0, removed.stderr);
  for (const path of ["opt/ardia/bin/ardia", "opt/ardia/share/applications/ardia.desktop", "opt/ardia/lib/ardia"]) assert.ok(!existsSync(join(stage, path)), path);
});

test("--uninstall leaves a launcher that execs another prefix whose path ends in this one", LINUX_ONLY, () => {
  const root = extractedPackage("suffix");
  const stage = join(scratch, "suffix-stage");
  assert.equal(run(join(root, "install.sh"), ["--destdir", stage]).status, 0);
  put(join(stage, "usr/bin/ardia"), '#!/usr/bin/env sh\nexec "/opt/usr/lib/ardia/ardia-launch" "$@"\n', 0o755);
  assert.equal(run(join(root, "install.sh"), ["--uninstall", "--destdir", stage]).status, 0);
  assert.ok(existsSync(join(stage, "usr/bin/ardia")));
});

test("--uninstall refuses a staging folder that is / or reached through a symlink, and a prefix of /", LINUX_ONLY, () => {
  const root = extractedPackage("guards");
  const stage = join(scratch, "guards-stage");
  assert.equal(run(join(root, "install.sh"), ["--destdir", stage]).status, 0);
  const linked = join(scratch, "guards-link");
  symlinkSync(stage, linked);
  for (const args of [["--destdir", "/"], ["--destdir", linked], ["--destdir", stage, "--prefix", "/"]]) {
    const refused = run(join(root, "install.sh"), ["--uninstall", ...args]);
    assert.equal(refused.status, 2, `${args.join(" ")}: ${refused.stderr}`);
  }
  for (const path of INSTALLED) assert.ok(existsSync(join(stage, path)), path);
});

test("--uninstall removes only its own leftover trees and entries that start with this prefix's launcher", LINUX_ONLY, () => {
  const root = extractedPackage("scope");
  const stage = join(scratch, "scope-stage");
  assert.equal(run(join(root, "install.sh"), ["--destdir", stage]).status, 0);
  put(join(stage, "usr/lib/ardia.old-backup/keep"), "keep");
  put(join(stage, "usr/lib/ardia.old-2147483000/stale"), "stale");
  put(join(stage, "usr/share/applications/ardia-notes.desktop"), "[Desktop Entry]\n# Exec=/usr/bin/ardia %U\nExec=/opt/notes/bin/notes %U\n");
  assert.equal(run(join(root, "install.sh"), ["--uninstall", "--destdir", stage]).status, 0);
  assert.ok(existsSync(join(stage, "usr/lib/ardia.old-backup/keep")), "a folder the installer never names stays");
  assert.ok(existsSync(join(stage, "usr/lib/ardia.old-2147483000/stale")), "a leftover is reported, never deleted");
  assert.ok(existsSync(join(stage, "usr/share/applications/ardia-notes.desktop")), "a commented Exec line isn't ours");
});

test("--uninstall keeps the icon when the main desktop entry wasn't its own", LINUX_ONLY, () => {
  const root = extractedPackage("icon");
  const stage = join(scratch, "icon-stage");
  assert.equal(run(join(root, "install.sh"), ["--destdir", stage]).status, 0);
  rmSync(join(stage, "usr/share/applications/ardia.desktop"));
  assert.equal(run(join(root, "install.sh"), ["--uninstall", "--destdir", stage]).status, 0);
  assert.ok(existsSync(join(stage, "usr/share/icons/hicolor/256x256/apps/ardia.png")));
  assert.ok(!existsSync(join(stage, "usr/share/applications/ardia-little.desktop")));
});

test("--uninstall refuses a staging tree whose lib folder is a symlink out of it, and touches nothing outside", LINUX_ONLY, () => {
  const root = extractedPackage("escape");
  const stage = join(scratch, "escape-stage");
  assert.equal(run(join(root, "install.sh"), ["--destdir", stage]).status, 0);
  const outside = join(scratch, "escape-outside-lib");
  renameSync(join(stage, "usr/lib"), outside);
  symlinkSync(outside, join(stage, "usr/lib"));
  const refused = run(join(root, "install.sh"), ["--uninstall", "--destdir", stage]);
  assert.equal(refused.status, 2, refused.stderr);
  assert.match(refused.stderr, /leads out of the staging folder/);
  assert.ok(existsSync(join(outside, "ardia/chrome")), "the runtime outside the stage stays");
  assert.ok(existsSync(join(stage, "usr/bin/ardia")), "nothing in the stage is removed either");
});

test("--uninstall keeps a backup whose name only ends in digits and an entry whose action opens Ardia", LINUX_ONLY, () => {
  const root = extractedPackage("names");
  const stage = join(scratch, "names-stage");
  assert.equal(run(join(root, "install.sh"), ["--destdir", stage]).status, 0);
  put(join(stage, "usr/lib/ardia.old-backup-2147483000/keep"), "keep");
  put(
    join(stage, "usr/share/applications/ardia-reader.desktop"),
    "[Desktop Entry]\nExec=/opt/reader/bin/reader %U\nActions=open;\n\n[Desktop Action open]\nName=Open in Ardia\nExec=/usr/bin/ardia %U\n",
  );
  assert.equal(run(join(root, "install.sh"), ["--uninstall", "--destdir", stage]).status, 0);
  assert.ok(existsSync(join(stage, "usr/lib/ardia.old-backup-2147483000/keep")));
  assert.ok(existsSync(join(stage, "usr/share/applications/ardia-reader.desktop")));
});

test("--uninstall keeps the shared policy for a second staged install without a registry, and an icon it never wrote", LINUX_ONLY, () => {
  const root = extractedPackage("survivor");
  rmSync(join(root, "share/icons/hicolor/256x256/apps/ardia.png"));
  const stage = join(scratch, "survivor-stage");
  for (const prefix of ["/opt/kept", "/opt/gone"]) assert.equal(run(join(root, "install.sh"), ["--prefix", prefix, "--destdir", stage]).status, 0);
  put(join(stage, "opt/gone/share/icons/hicolor/256x256/apps/ardia.png"), "someone else's");
  const removed = run(join(root, "install.sh"), ["--uninstall", "--prefix", "/opt/gone", "--destdir", stage]);
  assert.equal(removed.status, 0, removed.stderr);
  assert.ok(existsSync(join(stage, "usr/share/polkit-1/actions/dev.ardia.linux.policy")), "the policy stays for /opt/kept");
  assert.equal(readFileSync(join(stage, "opt/gone/share/icons/hicolor/256x256/apps/ardia.png"), "utf8"), "someone else's");
  assert.match(removed.stdout, /ardia-gpui stay/);
});
test("--uninstall removes only the desktop entries the install wrote, so a custom Ardia shortcut stays", LINUX_ONLY, () => {
  const root = extractedPackage("shortcut");
  const stage = join(scratch, "shortcut-stage");
  assert.equal(run(join(root, "install.sh"), ["--destdir", stage]).status, 0);
  assert.equal(
    readFileSync(join(stage, "usr/lib/ardia/installed-files"), "utf8"),
    "share/applications/ardia-little.desktop\nshare/applications/ardia.desktop\nshare/icons/hicolor/256x256/apps/ardia.png\n",
  );
  put(join(stage, "usr/share/applications/ardia-work.desktop"), "[Desktop Entry]\nName=Work\nExec=/usr/bin/ardia --profile work %U\n");
  assert.equal(run(join(root, "install.sh"), ["--uninstall", "--destdir", stage]).status, 0);
  assert.ok(existsSync(join(stage, "usr/share/applications/ardia-work.desktop")));
  assert.ok(!existsSync(join(stage, "usr/share/applications/ardia-little.desktop")));
});

test("--uninstall refuses a staged registry that is a link, and leaves its target alone", LINUX_ONLY, () => {
  const root = extractedPackage("registry");
  const stage = join(scratch, "registry-stage");
  assert.equal(run(join(root, "install.sh"), ["--destdir", stage]).status, 0);
  const outside = join(scratch, "registry-outside");
  put(outside, "/opt/elsewhere\n/usr\n");
  put(join(stage, "var/lib/ardia/.keep"), "");
  symlinkSync(outside, join(stage, "var/lib/ardia/installs"));
  const refused = run(join(root, "install.sh"), ["--uninstall", "--destdir", stage]);
  assert.equal(refused.status, 2, refused.stderr);
  assert.equal(readFileSync(outside, "utf8"), "/opt/elsewhere\n/usr\n");
});
