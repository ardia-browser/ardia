import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const project = realpathSync(mkdtempSync(join(tmpdir(), "lint-patterns-")));
test.after(() => rmSync(project, { recursive: true, force: true }));

cpSync(join(repo, "sgconfig.yml"), join(project, "sgconfig.yml"));
for (const dir of ["rules", "utils"]) {
  cpSync(join(repo, "tools", "lint-rules", dir), join(project, "tools", "lint-rules", dir), { recursive: true });
}

const source = join(project, "crates", "fixture", "src");
mkdirSync(source, { recursive: true });

function scan(name, text) {
  writeFileSync(join(source, name), text);
  const run = spawnSync("ast-grep", ["scan", "--json=stream", "--filter", "no-pointer-address-map-key", "crates"], {
    cwd: project,
    encoding: "utf8",
  });
  assert.ok(run.status === 0 || run.status === 1, `ast-grep scan failed: ${run.error ?? run.stderr}`);
  return run.stdout
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line))
    .filter((finding) => finding.file.endsWith(name))
    .map((finding) => finding.range.start.line + 1);
}

function lineOf(text, needle) {
  const at = text.split("\n").findIndex((line) => line.includes(needle));
  assert.notEqual(at, -1, needle);
  return at + 1;
}

const insideDefineClass = `define_class!(
    #[unsafe(super(WKWebView, NSView, NSResponder, NSObject))]
    pub(super) struct Probe;

    impl Probe {
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            let hit: *mut NSView = unsafe { msg_send![super(self), hitTest: point] };
            let fresh = COUNTED.with(|seen| seen.borrow_mut().insert(hit as usize));
            hit
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let key = self as *const Self as usize;
            PENDING.with(|pending| {
                pending.borrow_mut().insert(key);
            });
        }
    }
);
`;

test("a raw address used as a map key inside define_class! is reported where it is written", () => {
  assert.deepEqual(scan("probe.rs", insideDefineClass), [
    lineOf(insideDefineClass, "insert(hit as usize)"),
    lineOf(insideDefineClass, "let key = self as *const Self as usize"),
  ]);
});

test("the same code outside define_class! is reported too", () => {
  const outside = `fn hit_test() {
    let hit: *mut NSView = probe();
    COUNTED.with(|seen| seen.borrow_mut().insert(hit as usize));
}
`;
  assert.deepEqual(scan("outside.rs", outside), [lineOf(outside, "insert(hit as usize)")]);
});

test("a define_class! body that keys by an id the object owns is not reported", () => {
  const owned = `define_class!(
    pub(super) struct Probe;

    impl Probe {
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let id = self.ivars().id.get();
            PENDING.with(|pending| {
                pending.borrow_mut().insert(id);
            });
        }
    }
);
`;
  assert.deepEqual(scan("owned.rs", owned), []);
});
