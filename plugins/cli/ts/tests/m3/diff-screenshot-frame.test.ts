import { afterEach, expect, test } from "bun:test";
import fs from "node:fs";
import path from "node:path";
import { diffScreenshot } from "../../src/browse/media/commands.ts";
import { encodePng, Image } from "../../src/browse/media/png.ts";
import { cleanup, rig } from "./capture-helpers.ts";
import { frameTree, MAIN } from "./core-helpers.ts";

afterEach(cleanup);

function childFrameRig(scrollX = 0, scrollY = 0) {
  const png = Buffer.from(encodePng(new Image(1, 1, new Uint8Array(4))));
  const tree = frameTree() as { frameTree: { childFrames: unknown[] } };
  tree.frameTree.childFrames = [{ frame: { id: "CHILD", parentId: MAIN, loaderId: "LOADER-2", url: "http://127.0.0.1/inner.html", securityOrigin: "http://127.0.0.1", name: "inner" } }];
  const env = rig((method, params) => {
    if (method === "Page.getFrameTree") return tree;
    if (method === "Page.captureScreenshot") return { data: png.toString("base64") };
    if (method === "DOM.getFrameOwner") return { backendNodeId: 11 };
    if (method === "DOM.getContentQuads") return { quads: [[100, 50, 500, 50, 500, 350, 100, 350]] };
    if (method === "DOM.describeNode") return { node: { backendNodeId: 12 } };
    if (method !== "Runtime.callFunctionOn") return undefined;
    const code = String(params["functionDeclaration"]);
    if (code.includes("ardiaBrowse.query(")) return { result: { type: "object", subtype: "node", objectId: "ELEMENT" } };
    if (code.includes("ardiaBrowse.rect(")) return { result: { type: "object", value: { x: 10, y: 20, width: 30, height: 40 } } };
    return { result: { type: "object", value: { scrollX, scrollY, width: 1000, height: 700 } } };
  });
  return { ...env, png };
}

test("diff screenshot --selector captures the element inside the chosen iframe", async () => {
  const { browser, ctx, state, png } = childFrameRig(0, 0);
  state.frames.set((await state.page()).targetId, "CHILD");
  fs.writeFileSync(path.join(ctx.cwd, "before.png"), png);
  await diffScreenshot(ctx, ["--baseline", "before.png", "--selector", "#total", "--output", "out.png"]);
  const scrollIndex = browser.sent.findIndex((entry) => entry.method === "DOM.scrollIntoViewIfNeeded");
  const rectIndex = browser.sent.findIndex((entry) => entry.method === "Runtime.callFunctionOn" && String(entry.params["functionDeclaration"]).includes("ardiaBrowse.rect("));
  const ownerIndex = browser.sent.findIndex((entry) => entry.method === "DOM.getFrameOwner" && entry.params["frameId"] === "CHILD");
  const shotIndex = browser.sent.findIndex((entry) => entry.method === "Page.captureScreenshot");
  expect(scrollIndex).toBeGreaterThanOrEqual(0);
  expect(browser.sent[scrollIndex]?.params).toEqual({ backendNodeId: 12 });
  expect(scrollIndex).toBeLessThan(rectIndex);
  expect(scrollIndex).toBeLessThan(ownerIndex);
  expect(scrollIndex).toBeLessThan(shotIndex);
  expect(browser.sent[shotIndex]?.params["clip"]).toEqual({ x: 110, y: 70, width: 30, height: 40, scale: 1 });
});

test("diff screenshot --selector scrolls element into view on the iframe session before measuring", async () => {
  const png = Buffer.from(encodePng(new Image(1, 1, new Uint8Array(4))));
  const tree = frameTree() as { frameTree: { childFrames: unknown[] } };
  tree.frameTree.childFrames = [{ frame: { id: "CHILD", parentId: MAIN, loaderId: "LOADER-2", url: "http://127.0.0.1/inner.html", securityOrigin: "http://127.0.0.1", name: "inner" } }];
  let scrolled = false;
  const { browser, ctx, state } = rig((method, params, session) => {
    if (method === "Page.getFrameTree") {
      return session === "CHILD-SESSION" ? frameTree("CHILD", "LOADER-2", "http://127.0.0.1/inner.html") : tree;
    }
    if (method === "Page.captureScreenshot") return { data: png.toString("base64") };
    if (method === "DOM.getFrameOwner") return { backendNodeId: 11 };
    if (method === "DOM.getContentQuads") return { quads: [[100, 50, 500, 50, 500, 350, 100, 350]] };
    if (method === "DOM.describeNode") return { node: { backendNodeId: 12 } };
    if (method === "DOM.scrollIntoViewIfNeeded") {
      if (params["backendNodeId"] === 12 && session === "CHILD-SESSION") scrolled = true;
      return {};
    }
    if (method !== "Runtime.callFunctionOn") return undefined;
    const code = String(params["functionDeclaration"]);
    if (code.includes("ardiaBrowse.query(")) return { result: { type: "object", subtype: "node", objectId: "ELEMENT" } };
    if (code.includes("ardiaBrowse.rect(")) {
      return { result: { type: "object", value: { x: 10, y: scrolled ? 20 : 800, width: 30, height: 40 } } };
    }
    return { result: { type: "object", value: { scrollX: 0, scrollY: 0, width: 1000, height: 700 } } };
  });
  const page = await state.page();
  page.oopifs.set("CHILD-SESSION", { root: "CHILD", parentSession: page.session as string });
  page.frameSessions.set("CHILD", "CHILD-SESSION");
  state.frames.set(page.targetId, "CHILD");
  fs.writeFileSync(path.join(ctx.cwd, "before.png"), png);
  await diffScreenshot(ctx, ["--baseline", "before.png", "--selector", "#total", "--output", "out.png"]);
  const scrollIndex = browser.sent.findIndex((entry) => entry.method === "DOM.scrollIntoViewIfNeeded");
  const rectIndex = browser.sent.findIndex((entry) => entry.method === "Runtime.callFunctionOn" && String(entry.params["functionDeclaration"]).includes("ardiaBrowse.rect("));
  const ownerIndex = browser.sent.findIndex((entry) => entry.method === "DOM.getFrameOwner" && entry.params["frameId"] === "CHILD");
  const shotIndex = browser.sent.findIndex((entry) => entry.method === "Page.captureScreenshot");
  expect(scrollIndex).toBeGreaterThanOrEqual(0);
  expect(browser.sent[scrollIndex]?.params).toEqual({ backendNodeId: 12 });
  expect(browser.sent[scrollIndex]?.session).toBe("CHILD-SESSION");
  expect(scrollIndex).toBeLessThan(rectIndex);
  expect(scrollIndex).toBeLessThan(ownerIndex);
  expect(scrollIndex).toBeLessThan(shotIndex);
  expect(browser.sent[shotIndex]?.params["clip"]).toEqual({ x: 110, y: 70, width: 30, height: 40, scale: 1 });
});

test("diff screenshot --selector combines iframe offset with main viewport scroll", async () => {
  const { browser, ctx, state, png } = childFrameRig(15, 25);
  state.frames.set((await state.page()).targetId, "CHILD");
  fs.writeFileSync(path.join(ctx.cwd, "before.png"), png);
  await diffScreenshot(ctx, ["--baseline", "before.png", "--selector", "#total", "--output", "out.png"]);
  const shot = browser.sent.find((entry) => entry.method === "Page.captureScreenshot");
  expect(shot?.params["clip"]).toEqual({ x: 125, y: 95, width: 30, height: 40, scale: 1 });
});

test("diff screenshot --selector keeps main-frame coordinates without querying frame owner", async () => {
  const png = Buffer.from(encodePng(new Image(1, 1, new Uint8Array(4))));
  const { browser, ctx } = rig((method, params) => {
    if (method === "Page.captureScreenshot") return { data: png.toString("base64") };
    if (method !== "Runtime.callFunctionOn") return undefined;
    const code = String(params["functionDeclaration"]);
    if (code.includes("ardiaBrowse.query(")) return { result: { type: "object", subtype: "node", objectId: "ELEMENT" } };
    if (code.includes("ardiaBrowse.rect(")) return { result: { type: "object", value: { x: 10, y: 20, width: 30, height: 40 } } };
    return { result: { type: "object", value: { scrollX: 5, scrollY: 15, width: 1000, height: 700 } } };
  });
  fs.writeFileSync(path.join(ctx.cwd, "before.png"), png);
  await diffScreenshot(ctx, ["--baseline", "before.png", "--selector", "#total", "--output", "out.png"]);
  const shot = browser.sent.find((entry) => entry.method === "Page.captureScreenshot");
  expect(shot?.params["clip"]).toEqual({ x: 15, y: 35, width: 30, height: 40, scale: 1 });
  expect(browser.sent.some((entry) => entry.method === "DOM.getFrameOwner")).toBe(false);
});
