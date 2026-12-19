import test from "node:test";
import assert from "node:assert/strict";
import { chooseTextFragment, withTextFragment } from "./textFragment.ts";

function normalize(s: string): string {
  return s.replace(/\s+/g, " ").trim().toLowerCase();
}

function resolveFragment(
  pageText: string,
  fragment: { prefix?: string; start: string; end?: string; suffix?: string },
): string | null {
  const page = normalize(pageText);
  const start = normalize(fragment.start);
  const prefix = fragment.prefix ? normalize(fragment.prefix) : "";
  const end = fragment.end ? normalize(fragment.end) : "";
  const suffix = fragment.suffix ? normalize(fragment.suffix) : "";
  const head = prefix ? `${prefix} ${start}` : start;
  const headAt = page.indexOf(head);
  if (headAt === -1) return null;
  const matchStart = headAt + (prefix ? prefix.length + 1 : 0);
  const afterStart = matchStart + start.length;
  if (!end) {
    if (suffix && !page.slice(afterStart).startsWith(` ${suffix}`)) return null;
    return page.slice(matchStart, afterStart);
  }
  const tail = suffix ? `${end} ${suffix}` : end;
  const tailRel = page.slice(afterStart).indexOf(tail);
  if (tailRel === -1) return null;
  const matchEnd = afterStart + tailRel + end.length;
  return page.slice(matchStart, matchEnd);
}

const WIKI_ARTICLE = [
  "Contents",
  "History",
  "Function",
  "Security",
  "History",
  "Tim Berners-Lee invented the World Wide Web in 1989 while working at CERN.",
  "Function",
  "The terms Internet and World Wide Web are often used without much distinction. However, the two terms do not mean the same thing. The Internet is a global system of interconnected computer networks. In contrast, the World Wide Web is a global collection of documents and other resources.",
].join("\n");

test("case A: range end grows past an earlier repeat inside the selected passage", () => {
  const selected =
    "The terms Internet and World Wide Web are often used without much distinction. However, the two terms do not mean the same thing. The Internet is a global system of interconnected computer networks. In contrast, the World Wide Web";
  const fragment = chooseTextFragment({
    selected,
    before: "",
    after: " is a global collection of documents and other resources.",
    pageText: WIKI_ARTICLE,
  });
  assert.ok(fragment);
  assert.equal(resolveFragment(WIKI_ARTICLE, fragment), normalize(selected));
});

test("case B: multi-block selection starting at a repeated one-word heading resolves to the section, not the table of contents", () => {
  const selected =
    "Function\nThe terms Internet and World Wide Web are often used without much distinction. However, the two terms do not mean the same thing.";
  const fragment = chooseTextFragment({
    selected,
    before: "",
    after: " The Internet is a global system of interconnected computer networks.",
    pageText: WIKI_ARTICLE,
  });
  assert.ok(fragment);
  assert.equal(resolveFragment(WIKI_ARTICLE, fragment), normalize(selected));
  const url = withTextFragment("https://en.wikipedia.org/wiki/World_Wide_Web", fragment);
  assert.ok(url.includes("#:~:text="));
});

test("multi-block selection with a short final block still takes enough start words to be unique", () => {
  const pageText = [
    "The first paragraph introduces the topic.",
    "The quick brown fox jumped over the lazy dog yesterday morning.",
    "Done.",
  ].join("\n");
  const selected = "The quick brown fox jumped over the lazy dog yesterday morning.\nDone.";
  const fragment = chooseTextFragment({
    selected,
    before: "",
    after: "",
    pageText,
  });
  assert.ok(fragment);
  assert.equal(resolveFragment(pageText, fragment), normalize(selected));
});

test("multi-block selection with a repeated final block uses suffix context to stop at the actual end", () => {
  const pageText = [
    "Opening paragraph with enough words to start cleanly here.",
    "See above.",
    "Middle notes before the actual end.",
    "See above.",
    "Closing remarks after the selection.",
  ].join("\n");
  const selected = [
    "Opening paragraph with enough words to start cleanly here.",
    "See above.",
    "Middle notes before the actual end.",
    "See above.",
  ].join("\n");
  const fragment = chooseTextFragment({
    selected,
    before: "",
    after: "",
    pageText,
  });
  assert.ok(fragment);
  assert.equal(resolveFragment(pageText, fragment), normalize(selected));
});
