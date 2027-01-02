import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

const SOURCE = readFileSync(new URL("../crates/app/src/first_paint.rs", import.meta.url), "utf8");
const [, SCRIPT] = SOURCE.match(/const PAGE_PAINTED_SCRIPT: &str = r#"(.*)"#;/);

function ask({ contentType = "text/html", readyState = "complete", painted = false, url = "https://linked.test/" } = {}) {
  const posted = [];
  const frames = [];
  const location = new URL(url);
  vm.runInNewContext(`(function () { ${SCRIPT} })()`, {
    document: { contentType, readyState },
    location: { href: location.href, protocol: location.protocol },
    performance: { getEntriesByName: (name) => (painted && name === "first-contentful-paint" ? [{}] : []) },
    requestAnimationFrame: (run) => frames.push(run),
    post: (kind, value) => posted.push(value),
  });
  return { posted, frame: () => frames.splice(0).forEach((run) => run()) };
}

test("a page that has painted content says so at once, loaded or not", () => {
  assert.deepEqual(ask({ painted: true }).posted, ["true"]);
  assert.deepEqual(ask({ painted: true, readyState: "loading" }).posted, ["true"]);
});

test("a web page that finished loading with no content has not painted", () => {
  for (const page of [{}, { contentType: "application/xhtml+xml" }, { url: "about:blank" }, { url: "data:text/html," }, { url: "file:///page.html" }]) {
    assert.deepEqual(ask(page).posted, ["false"], `${JSON.stringify(page)} can still add its content, so the opener stays up`);
  }
});

test("a loaded document that never reports a contentful paint answers after two frames", () => {
  const { posted, frame } = ask({ contentType: "application/pdf" });
  assert.deepEqual(posted, []);
  frame();
  assert.deepEqual(posted, [], "the first frame's callback runs before that frame is on screen");
  frame();
  assert.deepEqual(posted, ["true"]);
  assert.deepEqual(ask({ contentType: "application/pdf", readyState: "loading" }).posted, ["false"]);
});
