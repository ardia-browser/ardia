import assert from "node:assert/strict";
import test from "node:test";
import { JSDOM } from "jsdom";
import {
  addHiddenFilters,
  hiddenSelectorsForHost,
  hidingFilter,
  pickerCancelScript,
  pickerDoneScript,
  pickerHideSelectedScript,
  pickerNarrowerScript,
  pickerStartScript,
  pickerUndoScript,
  pickerUnhideScript,
  pickerWiderScript,
  removeHiddenFiltersForHost,
} from "./hideItems.ts";

test("hidingFilter validates host and picker CSS selector grammar and enforces length cap", () => {
  assert.equal(hidingFilter("Example.COM", "#promo-banner"), "example.com##" + "#promo-banner");
  assert.equal(hidingFilter("news.example", 'div[data-testid="ad-slot"]'), 'news.example##div[data-testid="ad-slot"]');
  assert.equal(hidingFilter("news.example", "section.sidebar > aside:nth-of-type(2)"), "news.example##section.sidebar > aside:nth-of-type(2)");
  assert.equal(hidingFilter("", "#banner"), null);
  assert.equal(hidingFilter("bad host", "#banner"), null);
  assert.equal(hidingFilter("news.example", ""), null);
  assert.equal(hidingFilter("news.example", "div { color: red }"), null);
  assert.equal(hidingFilter("news.example", "div\nbody"), null);
  assert.equal(hidingFilter("news.example", "#a".repeat(600)), null);
});

test("myFilters helpers add, count, deduplicate, and remove host hiding rules without disturbing other filters", () => {
  const base = "||tracker.example^\nother.example##.popup\n! comment line";
  const added = addHiddenFilters(base, "news.example", ["#paywall", ".sticky-bar", "#paywall", "bad { css }"]);
  assert.deepEqual(hiddenSelectorsForHost(added, "news.example"), ["#paywall", ".sticky-bar"]);
  assert.deepEqual(hiddenSelectorsForHost(added, "other.example"), [".popup"]);

  const again = addHiddenFilters(added, "news.example", [".sticky-bar", "#newsletter"]);
  assert.deepEqual(hiddenSelectorsForHost(again, "news.example"), ["#paywall", ".sticky-bar", "#newsletter"]);

  const removed = removeHiddenFiltersForHost(again, "news.example");
  assert.deepEqual(hiddenSelectorsForHost(removed.text, "news.example"), []);
  assert.deepEqual(removed.removedSelectors, ["#paywall", ".sticky-bar", "#newsletter"]);
  assert.ok(removed.text.includes("||tracker.example^"));
  assert.ok(removed.text.includes("other.example##.popup"));
  assert.ok(removed.text.includes("! comment line"));
});

test("mobile element picker script selects on tap, supports wider/narrower/hide/undo/done/cancel/unhide in DOM", () => {
  const dom = new JSDOM(
    `<!doctype html><html><body>
      <main id="content">
        <div class="ad-wrapper"><span id="ad-label">Sponsored</span></div>
        <aside id="cookie-box">Cookies</aside>
        <p id="article">Keep me</p>
      </main>
    </body></html>`,
    { url: "https://news.example/story", runScripts: "outside-only" },
  );
  const win = dom.window as unknown as Window & typeof globalThis & { eval: (code: string) => unknown };
  const doc = dom.window.document;
  if (!win.CSS) (win as unknown as Record<string, unknown>).CSS = { escape: (s: string) => s.replace(/([^\w-])/g, "\\$1") };

  const adLabel = doc.getElementById("ad-label")!;
  const adWrapper = doc.querySelector(".ad-wrapper") as HTMLElement;
  const cookieBox = doc.getElementById("cookie-box")!;
  for (const el of [adLabel, adWrapper, cookieBox]) {
    el.getBoundingClientRect = () => ({ left: 10, top: 40, width: 200, height: 50, right: 210, bottom: 90, x: 10, y: 40, toJSON: () => ({}) });
  }
  (doc as unknown as { elementFromPoint: (x: number, y: number) => Element | null }).elementFromPoint = (x, y) => {
    if (x === 20 && y === 50) return adLabel;
    if (x === 30 && y === 60) return cookieBox;
    return null;
  };

  assert.equal(win.eval(pickerStartScript()), true);

  const tapEvent = new dom.window.MouseEvent("click", { bubbles: true, cancelable: true, clientX: 20, clientY: 50 });
  adLabel.dispatchEvent(tapEvent);
  assert.equal(tapEvent.defaultPrevented, true);

  const widened = win.eval(pickerWiderScript()) as { selected: boolean; tag: string | null };
  assert.equal(widened.selected, true);
  assert.ok(widened.tag?.startsWith("div"));

  const narrowed = win.eval(pickerNarrowerScript()) as { selected: boolean; tag: string | null };
  assert.equal(narrowed.selected, true);
  assert.ok(narrowed.tag?.startsWith("span"));

  win.eval(pickerWiderScript());
  const hid1 = win.eval(pickerHideSelectedScript()) as { selector: string | null; count: number };
  assert.equal(hid1.selector, "div.ad-wrapper");
  assert.equal(hid1.count, 1);
  assert.equal(adWrapper.style.getPropertyValue("display"), "none");

  const tap2 = new dom.window.MouseEvent("click", { bubbles: true, cancelable: true, clientX: 30, clientY: 60 });
  cookieBox.dispatchEvent(tap2);
  const hid2 = win.eval(pickerHideSelectedScript()) as { selector: string | null; count: number };
  assert.equal(hid2.selector, "#cookie-box");
  assert.equal(hid2.count, 2);

  const undone = win.eval(pickerUndoScript()) as { selector: string | null; count: number };
  assert.equal(undone.selector, "#cookie-box");
  assert.equal(undone.count, 1);
  assert.equal(cookieBox.style.getPropertyValue("display"), "");

  const done = win.eval(pickerDoneScript()) as { hidden: string[] };
  assert.deepEqual([...done.hidden], ["div.ad-wrapper"]);
  assert.equal(doc.querySelector("ardia-element-picker"), null);

  win.eval(pickerUnhideScript(["div.ad-wrapper"]));
  assert.equal(adWrapper.style.getPropertyValue("display"), "");

  assert.equal(win.eval(pickerStartScript()), true);
  cookieBox.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true, cancelable: true, clientX: 30, clientY: 60 }));
  win.eval(pickerHideSelectedScript());
  assert.equal(cookieBox.style.getPropertyValue("display"), "none");
  const cancelled = win.eval(pickerCancelScript()) as { cancelled: boolean };
  assert.equal(cancelled.cancelled, true);
  assert.equal(cookieBox.style.getPropertyValue("display"), "");
});

test("picker avoids ] in attribute selectors, uses adoptedStyleSheets when supported, and clears selection on unselectable elements", () => {
  const dom = new JSDOM(
    `<!doctype html><html><body><div data-testid="bad]value"><span>Item</span></div></body></html>`,
    { url: "https://news.example/story", runScripts: "outside-only" },
  );
  const win = dom.window as unknown as Window & typeof globalThis & { eval: (code: string) => unknown };
  const doc = dom.window.document;
  if (!win.CSS) (win as unknown as Record<string, unknown>).CSS = { escape: (s: string) => s.replace(/([^\w-])/g, "\\$1") };

  class FakeSheet {
    css = "";
    replaceSync(text: string) {
      this.css = text;
    }
  }
  (win as unknown as Record<string, unknown>).CSSStyleSheet = FakeSheet;
  (doc as unknown as Record<string, unknown>).adoptedStyleSheets = [];
  const origAttachShadow = dom.window.HTMLElement.prototype.attachShadow;
  let capturedShadow: (ShadowRoot & { adoptedStyleSheets?: FakeSheet[] }) | null = null;
  dom.window.HTMLElement.prototype.attachShadow = function (init) {
    const root = origAttachShadow.call(this, init) as ShadowRoot & { adoptedStyleSheets?: FakeSheet[] };
    root.adoptedStyleSheets = [];
    capturedShadow = root;
    return root;
  };

  const target = doc.querySelector("div") as HTMLElement;
  target.getBoundingClientRect = () => ({ left: 0, top: 0, width: 100, height: 40, right: 100, bottom: 40, x: 0, y: 0, toJSON: () => ({}) });

  let deepParent: HTMLElement = doc.body;
  for (let i = 0; i < 36; i++) {
    const next = doc.createElement("div");
    const sibling = doc.createElement("div");
    deepParent.appendChild(next);
    deepParent.appendChild(sibling);
    deepParent = next;
  }
  deepParent.getBoundingClientRect = () => ({ left: 0, top: 60, width: 100, height: 40, right: 100, bottom: 100, x: 0, y: 60, toJSON: () => ({}) });

  let pickTarget: Element | null = target;
  (doc as unknown as { elementFromPoint: () => Element | null }).elementFromPoint = () => pickTarget;

  assert.equal(win.eval(pickerStartScript()), true);
  assert.ok(capturedShadow);
  assert.equal((capturedShadow as ShadowRoot & { adoptedStyleSheets?: FakeSheet[] }).adoptedStyleSheets?.length, 1);
  assert.equal((capturedShadow as ShadowRoot).querySelector("style"), null);

  target.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
  const hid = win.eval(pickerHideSelectedScript()) as { selector: string | null; count: number; failed?: boolean };
  assert.ok(hid.selector);
  assert.equal(hid.failed, false);
  assert.ok(hidingFilter("news.example", hid.selector!));

  pickTarget = deepParent;
  deepParent.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true, cancelable: true, clientX: 10, clientY: 70 }));
  const failed = win.eval(pickerHideSelectedScript()) as { selector: string | null; count: number; failed?: boolean };
  assert.equal(failed.selector, null);
  assert.equal(failed.failed, true);
  const afterFail = win.eval(pickerWiderScript()) as { selected: boolean; tag: string | null };
  assert.equal(afterFail.selected, false);
});
