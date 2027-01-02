import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";

const CLIMBS = [/\b(\w+) = \1\.parent\b/g, /\.push\([^;\n]*\.parent\b/g];
const WINDOWS = /\.top\b|\bframeElement\b|\bdefaultView\b/;
const climbs = (source) =>
  CLIMBS.flatMap((climb) => [...source.matchAll(climb)])
    .filter(({ index }) => WINDOWS.test(source.slice(Math.max(0, index - 600), index + 600)))
    .map(({ index }) => source.slice(0, index).split("\n").length);

const ISOLATED = {
  "apps/ios/ArdiaUI/Sources/ArdiaWeb/Scripts/PageScripts.swift": ["apps/ios/ArdiaUI/Sources/ArdiaWeb/Host/WebPictureInPicture.swift", /let world = WKContentWorld\.world\(name: PageScripts\.mediaWorldName\)\s*view\.callAsyncJavaScript\(PageScripts\.videoViewport, [^\n]*in: world\)/],
  "crates/webkit/assets/webkit/autofill.js": ["crates/webkit/src/services/macos.rs", /add\(controller, AUTOFILL_SCRIPT, \w+, \w+, &ardia, mtm\)/],
  "crates/webkit/assets/webkit/world.js": ["crates/webkit/src/services/macos.rs", /add\(controller, &WORLD_SCRIPT, \w+, \w+, &ardia, mtm\)/],
  "plugins/cli/ts/src/browse/act/choices.ts": ["plugins/cli/ts/src/browse/state/page.ts", /"Page\.createIsolatedWorld", \{ frameId: frame, worldName: WORLD_NAME \}/],
  "plugins/cli/ts/src/browse/act/pointer.ts": ["plugins/cli/ts/src/browse/state/page.ts", /"Page\.createIsolatedWorld", \{ frameId: frame, worldName: WORLD_NAME \}/],
};

test("only scripts in an isolated world climb windows through parent, which a page can point back at the same frame (#19680)", () => {
  for (const bad of ["while (w !== w.top) w = w.parent;", "while (chain[chain.length - 1] !== window.top && chain[chain.length - 1].parent.document) chain.push(chain[chain.length - 1].parent);"])
    assert.deepEqual(climbs(bad), [1], bad);
  for (const good of ["if (opened === window.top || opened === window.parent) return false;", "for (let node = leaf; node; node = node.parent) visit(node);", "for (let w = window; w !== window.top; chain.push(w)) w = apply(frameElementGet, w, []).ownerDocument.defaultView;"])
    assert.deepEqual(climbs(good), [], good);
  const files = execFileSync("git", ["ls-files", "-z", "--", "apps/ios/*.swift", "crates/*.js", "engine/*.js", "mobile/shared/*.js", "mobile/shared/*.swift", "plugins/*.js", ":!*/vendor/*", "plugins/cli/ts/src/*.ts"], { cwd: root, encoding: "utf8", maxBuffer: 1 << 26 }).split("\0").filter(Boolean);
  for (const script of ["crates/engine/src/page_script.js", "engine/ios/page_script.js"]) assert.ok(files.includes(script), script);
  const found = files.filter((path) => climbs(read(path)).length);
  assert.deepEqual(found, Object.keys(ISOLATED).sort(), "climb through the native frameElement getter and stop at a window already seen, or list the isolated world the script runs in");
  for (const [script, [host, injection]] of Object.entries(ISOLATED)) assert.match(read(host), injection, `${script} no longer runs in an isolated world`);
});
