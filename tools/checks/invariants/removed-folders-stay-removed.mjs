import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { statSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";

const tracked = execFileSync("git", ["ls-files", "-z"], { cwd: root, encoding: "utf8", maxBuffer: 1 << 28 }).split("\0").filter(Boolean);
const present = new Set(tracked.flatMap((file) => file.split("/").map((_, at, parts) => parts.slice(0, at + 1).join("/"))));
const REMOVED = /(?:\$\{?(?:root|repo|repo_root)\}?\/|\b(?:root|repo|repo_root)(?:\(\))?(?:\s*\/|,)\s*f?["'`]|\broot\.join\((?:format!\()?"|["'`]\/)((?:apps\/(?:browser|iphone|phone)|packages|extras|scripts\/(?:windows\/)?engine)\/[\w./-]*)/gi;

test("the icon tools name only folders and files that exist", () => {
  const tools = tracked.filter((file) => /^tools\/brand\/ardia\/\w+\.py$/.test(file) || file === "crates/theme/examples/phone_tinted_app_icons.rs");
  assert.equal(tools.length, 4);
  const named = tools.flatMap((file) => [...read(file).matchAll(/"((?:apps|crates|engine|extras|integrations|mobile|packages|scripts|spec|tools)\/[\w.\/-]+)"/g)].map(([, path]) => [file, path]));
  assert.ok(named.length > 20, String(named.length));
  assert.deepEqual(named.filter(([, path]) => !present.has(path)), []);
});

test("no script reads or writes a folder the restructure removed", () => {
  const scripts = tracked.filter((file) => /^(?:scripts|tools|packaging|mobile|engine\/(?:scripts|windows)|apps\/[^/]+\/scripts|crates\/[^/]+\/examples)\//.test(file)
    && /(?:\.(?:sh|py|rs|[cm]?js|ts|ps1)|\/[^./]+)$/.test(file) && !/(?:^|[/_.-])tests?[/_.-]/.test(file) && statSync(join(root, file)).isFile());
  assert.ok(scripts.length > 300, String(scripts.length));
  const found = scripts.flatMap((file) => [...read(file).matchAll(REMOVED)].map(([, path]) => `${file}: ${path}`));
  assert.deepEqual(found, ["engine/scripts/fetch-engine.sh: apps/browser/build-ardiacore/prebuilt"]);
});
