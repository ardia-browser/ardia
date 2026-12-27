import assert from "node:assert/strict";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { block, read } from "../../../scripts/lib/gpui-source.mjs";

const faviconLinks = "engine/desktop/src/ardia/desktop/renderer/favicon_links.js";

test("only the last removed extension icon reports a clear without enabling web page features", () => {
  const origin = "chrome-extension://abcdefghijklmnopabcdefghijklmnop";
  const icon = (href) => ({
    nodeName: "LINK", rel: "icon", href, getAttribute(name) { return this[name]; },
  });
  const links = [icon(origin + "/first.png"), icon(origin + "/second.png")];
  const posts = [];
  let changed;
  const window = {
    setTimeout(fn) { fn(); },
    MutationObserver: class {
      constructor(callback) { changed = callback; }
      observe() {}
    },
  };
  window.top = window;
  const context = {
    window, location: { protocol: "chrome-extension:", origin },
    document: { head: { querySelectorAll: () => links }, readyState: "complete" },
  };
  const adapter = block(read("crates/engine/src/page_script.rs"), /r#"(\(url => post[\s\S]*?; return )"#/, "mac");
  const install = runInNewContext("(function(post) {" + read(faviconLinks) + adapter + read("crates/engine/src/page_script.js") + "(post); })", context);
  install((kind, json) => posts.push([kind, json]));
  assert.equal(typeof changed, "function");
  const clear = ["faviconLinks", '{"url":""}'];
  const remove = () => changed([{ type: "childList", removedNodes: [links.pop()], addedNodes: [] }]);
  remove();
  assert.deepEqual(posts, []);
  remove();
  const replacement = icon(origin + "/third.png");
  links.push(replacement);
  changed([{ type: "childList", removedNodes: [], addedNodes: [replacement] }]);
  assert.deepEqual(posts, [clear]);
  replacement.href = origin + "/fourth.png";
  changed([{ type: "attributes", attributeName: "href", target: replacement }]);
  assert.deepEqual(posts, [clear]);
  replacement.href = "";
  changed([{ type: "attributes", attributeName: "href", target: replacement }]);
  assert.deepEqual(posts, [clear, clear]);
});

test("extension icon observers stay out of subframes and unrelated internal documents", () => {
  for (const protocol of ["chrome-extension:", "chrome:", "about:", "ardia:"]) {
    const window = { top: {} };
    if (protocol !== "chrome-extension:") window.top = window;
    const install = runInNewContext(read(faviconLinks), { window, location: { protocol } });
    install(() => assert.fail("unexpected icon report"));
  }
});

test("desktop renderers install the extension watcher and accept its empty icon message", () => {
  const mac = read("engine/core/src/ardia/core/renderer/ac_content_renderer_client.cc");
  const linux = "engine/linux/src/ardia/linux/";
  const win = "engine/windows/src/ardia/win/";
  for (const renderer of [mac, read(linux + "renderer/ac_linux_page_agent.cc"), read(win + "renderer/win_page_agent.cc")]) {
    const start = block(renderer, /void RunAtDocumentStart\(\) \{([\s\S]*?)\n  \}/, "document start");
    assert.match(start, /IsOutermostMainFrame\(\)[\s\S]*?"chrome-extension"[\s\S]*?Install/);
  }
  const clear = 'R"({"url":""})"';
  assert.ok(mac.includes('kind != "faviconLinks" || json != ' + clear));
  assert.ok(read(linux + "ac_linux_page_channel.cc").includes("json == " + clear));
  const message = block(read(win + "page_links_internal.h"), /kExtensionIconClear\[\] = R"\((.*?)\)";/, "clear message");
  assert.deepEqual(JSON.parse(message), { kind: "faviconLinks", data: { url: "" } });
  assert.match(read(win + "page_links.cc"), /IsInPrimaryMainFrame\(\)[\s\S]*?payload == kExtensionIconClear/);
});
