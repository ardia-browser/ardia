import assert from "node:assert/strict";
import test from "node:test";
import { JSDOM } from "jsdom";
import {
  addHiddenFilters,
  countHiddenItems,
  hiddenSelectorsForHost,
  hideItemsBarStacked,
  hidingFilter,
  inPickerGrammar,
  MAX_HIDING_FILTER,
  maxSelectorLengthForHost,
  normalizeHidingHost,
  PICKER_SECTION_END,
  PICKER_SECTION_START,
  pickerCancelScript,
  pickerDoneScript,
  pickerHideSelectedScript,
  pickerNarrowerScript,
  pickerStartScript,
  pickerUndoScript,
  pickerUnhideScript,
  pickerWiderScript,
  removeHiddenFiltersForHost,
  stripFragment,
  urlHostname,
} from "./hideItems.ts";

test("normalizeHidingHost and urlHostname match native filter domain rules and strip ports", () => {
  assert.equal(normalizeHidingHost("Example.COM."), "example.com");
  assert.equal(normalizeHidingHost("sub.example.co.uk"), "sub.example.co.uk");
  assert.equal(normalizeHidingHost("localhost"), null);
  assert.equal(normalizeHidingHost("example.com:8443"), null);
  assert.equal(normalizeHidingHost("bad..example.com"), null);
  assert.equal(normalizeHidingHost(".example.com"), null);
  assert.equal(normalizeHidingHost("-bad.example.com"), null);
  assert.equal(normalizeHidingHost(""), null);

  assert.equal(urlHostname("https://Example.COM:8443/article?x=1"), "example.com");
  assert.equal(urlHostname("http://sub.example.org/path"), "sub.example.org");
  assert.equal(urlHostname("http://localhost:3000/"), null);
  assert.equal(urlHostname("about:blank"), null);
  assert.equal(urlHostname("not a url"), null);
});

test("inPickerGrammar and hidingFilter accept safe selectors and reject native-incompatible syntax", () => {
  assert.equal(inPickerGrammar("#banner"), true);
  assert.equal(inPickerGrammar('div[data-testid="promo-card"]'), true);
  assert.equal(inPickerGrammar("main > section.feed > article:nth-of-type(2)"), true);
  assert.equal(inPickerGrammar("div.a\\:b"), false);
  assert.equal(inPickerGrammar("div { display: none }"), false);
  assert.equal(inPickerGrammar('div[data-testid="a#@#b"]'), false);
  assert.equal(inPickerGrammar('div[data-testid="a#?#b"]'), false);
  assert.equal(inPickerGrammar('div[data-testid="a##+js(b)"]'), false);
  assert.equal(inPickerGrammar("div\nspan"), false);
  assert.equal(inPickerGrammar(",div"), false);

  assert.equal(hidingFilter("Example.COM", "#promo"), "example.com##" + "#promo");
  assert.equal(hidingFilter("example.com", "a".repeat(MAX_HIDING_FILTER)), null);
  assert.equal(hidingFilter("example.com", 'div[data-testid="a#@#b"]'), null);
});

test("addHiddenFilters distinguishes added, existing, and rejected selectors without claiming hand-written rules", () => {
  const existing = "! My rules\nother.org##.ad\nexample.com##.banner";
  const first = addHiddenFilters(existing, "example.com", [".banner", ".popup", ".popup", "bad\\escape"]);
  assert.equal(first.added, 1);
  assert.equal(first.existing, 1);
  assert.deepEqual(first.rejected, ["bad\\escape"]);
  assert.equal(
    first.text,
    ["! My rules", "other.org##.ad", "example.com##.banner", PICKER_SECTION_START, "example.com##.popup", PICKER_SECTION_END].join("\n"),
  );
  assert.deepEqual(hiddenSelectorsForHost(first.text, "example.com"), [".popup"]);

  const dupOnly = addHiddenFilters(first.text, "example.com", [".banner"]);
  assert.equal(dupOnly.added, 0);
  assert.equal(dupOnly.existing, 1);
  assert.deepEqual(dupOnly.rejected, []);
  assert.equal(dupOnly.text, first.text);

  const rejectedOnly = addHiddenFilters(first.text, "example.com", ["a".repeat(MAX_HIDING_FILTER)]);
  assert.equal(rejectedOnly.added, 0);
  assert.equal(rejectedOnly.existing, 0);
  assert.equal(rejectedOnly.rejected.length, 1);
  assert.equal(rejectedOnly.text, first.text);
});

test("hiddenSelectorsForHost and removeHiddenFiltersForHost count and remove only picker-owned rules for the host", () => {
  const filters = [
    "! Comment",
    "||tracker.example^",
    "example.com#@#.keep",
    "example.com##.hand-written",
    PICKER_SECTION_START,
    "example.com##.banner",
    "example.com##aside.promo",
    "other.com##.banner",
    PICKER_SECTION_END,
  ].join("\n");

  assert.deepEqual(hiddenSelectorsForHost(filters, "Example.com"), [".banner", "aside.promo"]);
  assert.deepEqual(hiddenSelectorsForHost(filters, "other.com"), [".banner"]);

  const removed = removeHiddenFiltersForHost(filters, "example.com");
  assert.deepEqual(removed.removedSelectors, [".banner", "aside.promo"]);
  assert.equal(
    removed.text,
    ["! Comment", "||tracker.example^", "example.com#@#.keep", "example.com##.hand-written", PICKER_SECTION_START, "other.com##.banner", PICKER_SECTION_END].join("\n"),
  );
  assert.deepEqual(hiddenSelectorsForHost(removed.text, "example.com"), []);

  const removedLast = removeHiddenFiltersForHost(removed.text, "other.com");
  assert.deepEqual(removedLast.removedSelectors, [".banner"]);
  assert.equal(removedLast.text, ["! Comment", "||tracker.example^", "example.com#@#.keep", "example.com##.hand-written"].join("\n"));

  const malformed = `${PICKER_SECTION_START}\nexample.com##.hand-written`;
  assert.deepEqual(hiddenSelectorsForHost(malformed, "example.com"), []);
  assert.deepEqual(removeHiddenFiltersForHost(malformed, "example.com"), { text: malformed, removedSelectors: [] });
});

test("hideItemsBarStacked stacks on 320pt narrow screens and enlarged text so controls never overlap", () => {
  assert.equal(hideItemsBarStacked(320, 1, true), true);
  assert.equal(hideItemsBarStacked(320, 1, false), true);
  assert.equal(hideItemsBarStacked(375, 1, true), true);
  assert.equal(hideItemsBarStacked(375, 1, false), false);
  assert.equal(hideItemsBarStacked(393, 1, true), false);
  assert.equal(hideItemsBarStacked(393, 1.2, true), true);
  assert.equal(hideItemsBarStacked(393, 1.35, false), true);
});

function createDom(html: string) {
  const dom = new JSDOM(`<!doctype html><html><body>${html}</body></html>`, { runScripts: "dangerously" });
  const win = dom.window;
  const run = <T,>(script: string): T => win.eval(script) as T;
  return { dom, win, run };
}

test("picker selects, widens, narrows, hides, undoes, and finishes in a real DOM", () => {
  const { win, run } = createDom(`
    <main id="content">
      <section class="promo-box">
        <div class="banner" data-testid="hero-ad"><span class="cta">Buy</span></div>
      </section>
    </main>
  `);
  const cta = win.document.querySelector(".cta") as HTMLElement;
  const banner = win.document.querySelector(".banner") as HTMLElement;
  win.document.elementFromPoint = () => cta;

  assert.equal(run<boolean>(pickerStartScript(112, maxSelectorLengthForHost("example.com"))), true);
  cta.dispatchEvent(new win.MouseEvent("click", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));

  const wider = run<{ selected: boolean; tag: string | null }>(pickerWiderScript());
  assert.equal(wider.selected, true);
  assert.equal(wider.tag, "div.banner");

  const narrower = run<{ selected: boolean; tag: string | null }>(pickerNarrowerScript());
  assert.equal(narrower.selected, true);
  assert.equal(narrower.tag, "span.cta");

  run(pickerWiderScript());
  const hid = run<{ selector: string | null; count: number; failed?: boolean }>(pickerHideSelectedScript());
  assert.equal(hid.failed, false);
  assert.equal(hid.count, 1);
  assert.equal(hid.selector, 'div[data-testid="hero-ad"]');
  assert.equal(banner.style.getPropertyValue("display"), "none");
  assert.ok(hidingFilter("example.com", hid.selector!));

  const undone = run<{ selector: string | null; count: number }>(pickerUndoScript());
  assert.equal(undone.selector, hid.selector);
  assert.equal(undone.count, 0);
  assert.equal(banner.style.getPropertyValue("display"), "");

  cta.dispatchEvent(new win.MouseEvent("click", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
  run(pickerWiderScript());
  run(pickerHideSelectedScript());
  const done = run<{ hidden: string[] }>(pickerDoneScript());
  assert.deepEqual(Array.from(done.hidden), ['div[data-testid="hero-ad"]']);
  assert.equal(win.document.querySelector("ardia-element-picker"), null);
});

test("picker undo and cancel restore the exact node and original inline display even after sibling DOM changes", () => {
  const { win, run } = createDom(`
    <section id="feed">
      <div>First</div>
      <div style="display: flex !important">Second</div>
    </section>
  `);
  const feed = win.document.getElementById("feed")!;
  const first = feed.children[0] as HTMLElement;
  const second = feed.children[1] as HTMLElement;
  win.document.elementFromPoint = () => second;

  run(pickerStartScript());
  second.dispatchEvent(new win.MouseEvent("click", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
  const hid = run<{ selector: string | null; count: number }>(pickerHideSelectedScript());
  assert.equal(hid.count, 1);
  assert.equal(second.style.getPropertyValue("display"), "none");

  first.remove();

  run(pickerUndoScript());
  assert.equal(second.style.getPropertyValue("display"), "flex");
  assert.equal(second.style.getPropertyPriority("display"), "important");

  win.document.elementFromPoint = () => second;
  second.dispatchEvent(new win.MouseEvent("click", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
  run(pickerHideSelectedScript());
  assert.equal(second.style.getPropertyValue("display"), "none");

  run(pickerCancelScript());
  assert.equal(second.style.getPropertyValue("display"), "flex");
  assert.equal(second.style.getPropertyPriority("display"), "important");
});

test("picker skips unsupported attribute markers and enforces maxSelectorLength before hiding", () => {
  const { win, run } = createDom(`
    <main id="wrap">
      <div data-testid="a#@#b" class="promo">Ad</div>
    </main>
  `);
  const ad = win.document.querySelector(".promo") as HTMLElement;
  win.document.elementFromPoint = () => ad;

  run(pickerStartScript(112, maxSelectorLengthForHost("example.com")));
  ad.dispatchEvent(new win.MouseEvent("click", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
  const hid = run<{ selector: string | null; count: number; failed?: boolean }>(pickerHideSelectedScript());
  assert.equal(hid.failed, false);
  assert.ok(hid.selector);
  assert.equal(hid.selector!.includes("#@#"), false);
  const filter = hidingFilter("example.com", hid.selector!);
  assert.ok(filter);
  const stored = addHiddenFilters("", "example.com", [hid.selector!]).text;
  assert.deepEqual(hiddenSelectorsForHost(stored, "example.com"), [hid.selector!]);
  run(pickerUnhideScript([hid.selector!]));
  assert.equal(ad.style.getPropertyValue("display"), "");

  run(pickerStartScript(112, 3));
  ad.dispatchEvent(new win.MouseEvent("click", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
  const tooLong = run<{ selector: string | null; count: number; failed?: boolean }>(pickerHideSelectedScript());
  assert.equal(tooLong.failed, true);
  assert.equal(tooLong.selector, null);
  assert.equal(ad.style.getPropertyValue("display"), "");
});

test("addHiddenFilters preserves trailing U+00A0 in existing filter rules", () => {
  const existing = "example.com##.cls\u00a0";
  const result = addHiddenFilters(existing, "example.com", [".banner"]);
  assert.equal(result.added, 1);
  assert.equal(result.text, `example.com##.cls\u00a0\n${PICKER_SECTION_START}\nexample.com##.banner\n${PICKER_SECTION_END}`);
  assert.equal(stripFragment("https://example.com/page#top"), "https://example.com/page");
});

test("live hiding targets only the selected node and unhide preserves page-owned display:none", () => {
  const { win, run } = createDom(`
    <section id="list">
      <div>One</div>
      <div>Two</div>
      <div>Three</div>
      <div class="site-hidden" style="display: none">HiddenBySite</div>
    </section>
  `);
  const list = win.document.getElementById("list")!;
  const one = list.children[0] as HTMLElement;
  const two = list.children[1] as HTMLElement;
  const three = list.children[2] as HTMLElement;
  const siteHidden = list.children[3] as HTMLElement;
  win.document.elementFromPoint = () => two;

  run(pickerStartScript());
  two.dispatchEvent(new win.MouseEvent("click", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
  const hid = run<{ selector: string | null; count: number }>(pickerHideSelectedScript());
  assert.equal(hid.count, 1);
  assert.equal(two.style.getPropertyValue("display"), "none");
  assert.equal(win.document.querySelector("style[data-ardia-hidden-items]"), null);

  one.remove();
  assert.equal(three.style.getPropertyValue("display"), "");

  run(pickerDoneScript());
  run(pickerUnhideScript([".site-hidden", hid.selector!]));
  assert.equal(two.style.getPropertyValue("display"), "");
  assert.equal(siteHidden.style.getPropertyValue("display"), "none");
});

test("narrower skips detached selection history and falls back to a live child", () => {
  const { win, run } = createDom(`
    <section id="wrap">
      <div class="parent">
        <span class="first">First</span>
        <span class="second">Second</span>
      </div>
    </section>
  `);
  const first = win.document.querySelector(".first") as HTMLElement;
  const second = win.document.querySelector(".second") as HTMLElement;
  second.getBoundingClientRect = () => ({ left: 0, top: 0, right: 50, bottom: 20, width: 50, height: 20, x: 0, y: 0, toJSON: () => ({}) });
  win.document.elementFromPoint = () => first;

  run(pickerStartScript());
  first.dispatchEvent(new win.MouseEvent("click", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
  const widened = run<{ selected: boolean; tag: string | null }>(pickerWiderScript());
  assert.equal(widened.tag, "div.parent");

  first.remove();
  const narrowed = run<{ selected: boolean; tag: string | null }>(pickerNarrowerScript());
  assert.equal(narrowed.selected, true);
  assert.equal(narrowed.tag, "span.second");
});

test("countHiddenItems deduplicates overlapping persisted and session selectors", () => {
  assert.equal(countHiddenItems(["#banner", ".promo"], ["#banner", ".popup"]), 3);
  assert.equal(countHiddenItems(["#banner"], ["#banner"]), 1);
  assert.equal(countHiddenItems([], [".popup"]), 1);
});
