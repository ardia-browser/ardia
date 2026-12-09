import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import v8 from "node:v8";
import vm from "node:vm";
import { JSDOM } from "jsdom";

const source = readFileSync(new URL("../../../packages/phone/ios/ArdiaKit/Sources/ArdiaShared/Scripts/PageMedia/ardia-video-button.js", import.meta.url), "utf8").replace("__ARDIA_NATIVE_FLOAT__", "true");
v8.setFlagsFromString("--expose-gc");
const collect = vm.runInNewContext("gc");

function page() {
  const dom = new JSDOM("<html><body></body></html>", { runScripts: "outside-only" });
  const { window } = dom;
  const timers = new Map();
  let timerId = 0;
  let root;
  const attach = window.Element.prototype.attachShadow;
  window.Element.prototype.attachShadow = function (options) {
    root = attach.call(this, options);
    return root;
  };
  window.setTimeout = (run) => { timers.set(++timerId, run); return timerId; };
  window.clearTimeout = (id) => timers.delete(id);
  window.requestAnimationFrame = (run) => window.setTimeout(run);
  vm.runInContext(source, dom.getInternalVMContext());
  const video = () => {
    const one = window.document.createElement("video");
    Object.defineProperties(one, { videoWidth: { value: 640 }, readyState: { value: 4 }, paused: { value: false } });
    one.getBoundingClientRect = () => ({ left: 20, right: 660, top: 20, bottom: 380, width: 640, height: 360 });
    window.document.body.appendChild(one);
    one.dispatchEvent(new window.Event("playing", { bubbles: true }));
    return one;
  };
  return { window, video, close: () => dom.window.close(), root: () => root, host: () => window.document.querySelector("ardia-video-button"), expire: () => { for (const [id, run] of timers) { timers.delete(id); run(); } } };
}

test("the video button releases its removed target on disconnect and every hide path", async () => {
  for (const reason of ["disconnect", "timeout", "pagehide", "fullscreen"]) {
    const one = page();
    let video = one.video();
    assert.equal(one.host().style.opacity, "1");
    const ref = new WeakRef(video);
    if (reason === "timeout") one.expire();
    if (reason === "pagehide") one.window.dispatchEvent(new one.window.Event("pagehide"));
    if (reason === "fullscreen") one.window.dispatchEvent(new one.window.Event("webkitbeginfullscreen"));
    video.remove();
    video = null;
    await new Promise(setImmediate);
    assert.equal(one.host().style.opacity, "0", reason);
    let alive = true;
    for (let turn = 0; turn < 8 && alive; turn += 1) {
      await new Promise(setImmediate);
      collect({ type: "major", execution: "sync" });
      alive = !!ref.deref();
    }
    assert.equal(alive, false, reason);
    one.close();
  }
});

test("opening the assistant captures the video before hiding and releases it after fullscreen", () => {
  const one = page();
  const video = one.video();
  let asked = 0;
  video.webkitEnterFullscreen = () => { asked += 1; };
  one.root().querySelector("button").click();
  assert.equal(asked, 1);
  assert.equal(video[one.window.Symbol.for("ardia.videoPlayer")], true);
  assert.equal(one.host().style.opacity, "0");
  one.root().querySelector("button").click();
  assert.equal(asked, 1);
  one.close();
});
