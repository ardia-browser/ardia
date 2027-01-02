import assert from "node:assert/strict";
import { readdirSync } from "node:fs";
import { test } from "node:test";
import { read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const DECK_MODEL = "apps/ios/ArdiaUI/Sources/ArdiaDeck/Model/DeckModel.swift";
const DECK_VIEWS = "apps/ios/ArdiaUI/Sources/ArdiaDeck/Views";
const ANDROID_BROWSER = "apps/android/app/src/main/kotlin/com/ardia/android/browse/Browser.kt";

const body = (source, name) => {
  const start = source.search(new RegExp(`\\bfun(?:c)?\\s+${name}\\s*\\(`));
  if (start < 0) return "";
  const open = source.indexOf("{", start);
  for (let at = open, depth = 0; at < source.length; at++) {
    if (source[at] === "{") depth++;
    else if (source[at] === "}" && --depth === 0) return source.slice(open + 1, at);
  }
  return "";
};

const modelViolations = (source) => {
  const toggle = body(withoutComments(source, "DeckModel.swift"), "toggleIncognito");
  const leaves = toggle.search(/if\s+side\.isIncognito\s*,\s*app\.tabs\.tabs\.allSatisfy\(\\\.isPrivate\)\s*\{[^{}]*guard\s+app\.selectTab\(id:\s*nil\)\s+else\s*\{\s*return\s*\}[^{}]*\bapp\.isIncognito\s*=\s*false\s*return\s*\}/);
  const slides = toggle.search(/\bslideSide\s*\(/);
  return leaves >= 0 && slides > leaves ? [] : ["DeckModel.toggleIncognito must deselect and leave for Start before it changes sides when every tab is Incognito"];
};

const viewViolations = (source, name) =>
  /\b(?:slideSide|switchSide)\s*\(/.test(withoutComments(source, name)) ? [`${name} must change sides through DeckModel.toggleIncognito`] : [];

const androidViolations = (source) =>
  /\bsetIncognito\s*\([^\n]*\)\s*leaveEmptyDeck\s*\(\s*\)/.test(body(withoutComments(source, "Browser.kt"), "toggleDeckIncognito"))
    ? []
    : ["Browser.toggleDeckIncognito must call leaveEmptyDeck after it changes the mode"];

test("turning Incognito off in Tabs with no regular tabs shows Start on iPhone and Android (#20108)", () => {
  assert.deepEqual(modelViolations(read(DECK_MODEL)), []);
  assert.deepEqual(androidViolations(read(ANDROID_BROWSER)), []);
  const views = readdirSync(new URL(`../../../${DECK_VIEWS}/`, import.meta.url)).filter((name) => name.endsWith(".swift"));
  assert.ok(views.includes("DeckRoot.swift"));
  assert.deepEqual(views.flatMap((name) => viewViolations(read(`${DECK_VIEWS}/${name}`), name)), []);
});

test("the Incognito switch guard rejects a switch that can land on an empty Tabs", () => {
  const leave = "if side.isIncognito, app.tabs.tabs.allSatisfy(\\.isPrivate) {\n guard app.selectTab(id: nil) else { return }\n app.isIncognito = false\n return\n }";
  const model = (...lines) => `func toggleIncognito(reduceMotion: Bool) {\n${lines.join("\n")}\n}`;
  assert.deepEqual(modelViolations(model(leave, "slideSide(reduceMotion: reduceMotion)")), []);
  assert.equal(modelViolations(model("slideSide(reduceMotion: reduceMotion)")).length, 1);
  assert.equal(modelViolations(model("slideSide(reduceMotion: reduceMotion)", leave)).length, 1);
  assert.equal(modelViolations(model(leave.replace("app.selectTab(id: nil)", "app.leaveDeck()"), "slideSide(reduceMotion: reduceMotion)")).length, 1);
  assert.equal(modelViolations(model(`// ${leave.replaceAll("\n", " ")}`, "slideSide(reduceMotion: reduceMotion)")).length, 1);
  assert.deepEqual(viewViolations("controller.deck.toggleIncognito(reduceMotion: false)", "DeckRoot.swift"), []);
  assert.equal(viewViolations("controller.deck.slideSide(reduceMotion: false)", "DeckRoot.swift").length, 1);
  assert.equal(viewViolations("deck.switchSide()", "DeckRoot.swift").length, 1);
  assert.deepEqual(androidViolations("fun toggleDeckIncognito() {\n setIncognito(!incognito.value)\n leaveEmptyDeck()\n}"), []);
  assert.equal(androidViolations("fun toggleDeckIncognito() {\n setIncognito(!incognito.value)\n}").length, 1);
});
