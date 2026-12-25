import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, test } from "node:test";
import { dumpDom, dumpEnd, QUIET_CHROME_FLAGS } from "../packages/ardiacore/tests/headless-dom.mjs";
import { CHROMIUM, CHROMIUM_MISSING } from "./lib/test-chromium.mjs";

const PAGE = readFileSync(new URL("../crates/ardia-app/src/find_replace/page.js", import.meta.url), "utf8").trim();
const TEXT = "away one away";
const HERE = "here one here";

const SCENARIOS = {
  "a text area": { html: `<textarea id="f">${TEXT}</textarea>`, field: () => document.getElementById("f") },
  "a text input": { html: `<input id="f" value="${TEXT}">`, field: () => document.getElementById("f") },
  "an editable block": { html: `<div id="f" contenteditable>${TEXT}</div>`, field: () => document.getElementById("f") },
  "a field in a frame": {
    html: `<iframe id="frame" srcdoc="<textarea id=f>${TEXT}</textarea>"></iframe>`,
    field: () => document.getElementById("frame").contentDocument.getElementById("f"),
  },
  "a field in a shadow root": {
    html: `<div id="host"><template shadowrootmode="open"><textarea id="f">${TEXT}</textarea></template></div>`,
    field: () => document.getElementById("host").shadowRoot.getElementById("f"),
  },
  "an editable block in a shadow root": {
    html: `<div id="host"><template shadowrootmode="open"><div id="f" contenteditable>${TEXT}</div></template></div>`,
    field: () => document.getElementById("host").shadowRoot.getElementById("f"),
  },
};

const OUTCOMES = {
  "All replaces every match after the search took the focus": {
    run: ({ find, call, text }) => (find(), [call("replace", "away", "here", true), text()]),
    gives: [{ field: true, count: 2 }, HERE],
  },
  "Replace changes one match at a time, searching again in between": {
    run: ({ find, call, text }) => {
      find();
      const first = [call("replace", "away", "here", false), text()];
      find(false);
      return [first, call("replace", "away", "here", false), text()];
    },
    gives: [[{ field: true, count: 1 }, "here one away"], { field: true, count: 1 }, HERE],
  },
  "a field the page removed is left alone": {
    run: ({ find, call, field, text }) => {
      find();
      const gone = field();
      gone.remove();
      return [call("replace", "away", "here", true), text(gone)];
    },
    gives: [{ field: false, count: 0 }, TEXT],
  },
};

const ALONE = {
  "clicking into another field moves the replacement there": {
    html: `<textarea id="a">${TEXT}</textarea><textarea id="b">${TEXT}</textarea>`,
    run({ call, blur }) {
      const [a, b] = ["a", "b"].map((id) => document.getElementById(id));
      a.focus();
      call("remember");
      blur();
      b.focus();
      call("remember");
      blur();
      return [call("replace", "away", "here", true), a.value, b.value];
    },
    gives: [{ field: true, count: 2 }, TEXT, HERE],
  },
  "clicking into a frame Ardia can't reach stops the replacement": {
    html: `<textarea id="a">${TEXT}</textarea><iframe id="b" sandbox srcdoc="<textarea>away</textarea>"></iframe>`,
    run({ call, blur }) {
      const [a, b] = ["a", "b"].map((id) => document.getElementById(id));
      a.focus();
      call("remember");
      blur();
      b.focus();
      const inside = call("replace", "away", "here", true);
      b.blur();
      return [inside, call("replace", "away", "here", true), a.value];
    },
    gives: [{ field: false, count: 0 }, { field: false, count: 0 }, TEXT],
  },
  "closing the bar forgets the field": {
    html: `<textarea id="a">${TEXT}</textarea>`,
    run({ call, blur }) {
      document.getElementById("a").focus();
      call("remember");
      blur();
      call("forget");
      call("remember");
      return [call("replace", "away", "here", true), document.getElementById("a").value];
    },
    gives: [{ field: false, count: 0 }, TEXT],
  },
  "clicking into a read-only field stops the replacement": {
    html: `<textarea id="a">${TEXT}</textarea><textarea id="b" readonly>${TEXT}</textarea>`,
    run({ call, blur }) {
      const [a, b] = ["a", "b"].map((id) => document.getElementById(id));
      a.focus();
      call("remember");
      blur();
      b.focus();
      return [call("replace", "away", "here", true), a.value, b.value];
    },
    gives: [{ field: false, count: 0 }, TEXT, TEXT],
  },
  "a letter that grows in lower case doesn't shift the match": {
    html: `<textarea id="a">\u0130away away</textarea>`,
    run({ call }) {
      const a = document.getElementById("a");
      a.focus();
      const one = [call("replace", "AWAY", "here", false), a.value];
      return [one, call("replace", "away", "here", true), a.value];
    },
    gives: [[{ field: true, count: 1 }, "\u0130here away"], { field: true, count: 1 }, "\u0130here here"],
  },
  "a Greek word matches in either case, whatever its last letter looks like": {
    html: `<textarea id="a">\u03bf\u03c2 \u039f\u03a3</textarea>`,
    run({ call }) {
      const a = document.getElementById("a");
      a.focus();
      const one = [call("replace", "\u039f\u03a3", "x", false), a.value];
      return [one, call("replace", "\u03bf\u03c2", "x", true), a.value];
    },
    gives: [[{ field: true, count: 1 }, "x \u039f\u03a3"], { field: true, count: 1 }, "x x"],
  },
  "a field that became read-only is left alone": {
    html: `<textarea id="a">${TEXT}</textarea>`,
    run({ call, blur }) {
      const a = document.getElementById("a");
      a.focus();
      call("remember");
      blur();
      a.readOnly = true;
      return [call("replace", "away", "here", true), a.value];
    },
    gives: [{ field: false, count: 0 }, TEXT],
  },
  "a field in a group that became disabled is left alone": {
    html: `<fieldset id="group"><textarea id="a">${TEXT}</textarea></fieldset>`,
    run({ call, blur }) {
      const a = document.getElementById("a");
      a.focus();
      call("remember");
      blur();
      document.getElementById("group").disabled = true;
      return [call("replace", "away", "here", true), a.value];
    },
    gives: [{ field: false, count: 0 }, TEXT],
  },
  "a focused form with a field named matches doesn't stop the replacement": {
    html: `<form id="form" tabindex="0"><textarea id="a">${TEXT}</textarea><input name="matches"></form>`,
    run({ call, blur }) {
      const a = document.getElementById("a");
      a.focus();
      call("remember");
      blur();
      document.getElementById("form").focus();
      return [call("replace", "away", "here", true), a.value];
    },
    gives: [{ field: true, count: 2 }, HERE],
  },
  "a field in the legend of a disabled group still works": {
    html: `<fieldset disabled><legend><input id="a" value="${TEXT}"></legend></fieldset>`,
    run({ call, blur }) {
      const a = document.getElementById("a");
      a.focus();
      call("remember");
      blur();
      return [call("replace", "away", "here", true), a.value];
    },
    gives: [{ field: true, count: 2 }, HERE],
  },
  "an email field, which has no text selection, is replaced too": {
    html: `<input id="a" type="email" value="away@away.example">`,
    run({ call, blur }) {
      const a = document.getElementById("a");
      a.focus();
      call("remember");
      blur();
      const one = [call("replace", "away", "here", false), a.value];
      return [one, call("replace", "away", "here", true), a.value];
    },
    gives: [[{ field: true, count: 1 }, "here@away.example"], { field: true, count: 1 }, "here@here.example"],
  },
  "the page hears about the change once": {
    html: `<textarea id="a">${TEXT}</textarea>`,
    run({ call, blur }) {
      const a = document.getElementById("a");
      let heard = 0;
      a.addEventListener("input", () => (heard += 1));
      a.focus();
      call("remember");
      blur();
      call("replace", "away", "here", true);
      return heard;
    },
    gives: 1,
  },
  "words Replace can't change stay as they are and are counted as left": {
    html: `<form contenteditable></form><div contenteditable></div><textarea></textarea>`,
    run({ call }) {
      const [form, block, field] = document.querySelectorAll("[contenteditable], textarea");
      const say = (html, word = "here", query = "away", { f = block, all = true, on, act = () => f.remove() } = {}) => {
        f.innerHTML = html;
        f.focus();
        call("remember");
        if (on === "focus") f.focus = act;
        else if (on) f.addEventListener(on, act, { once: true });
        const { count, left } = call("replace", query, word, all);
        document.body.append(f);
        f.style.display = "";
        delete f.focus;
        return [count, left, (f.value ?? f.textContent).replaceAll("\u00a0", "_")];
      };
      const hide = () => (block.style.display = "none");
      const append = () => block.append(" away");
      const drop = () => block.lastChild.remove();
      const rewrite = () => (block.innerHTML = "away away aw<b>ay</b>");
      return [
        say("away, aw<b>ay</b>, <i>aw</i>ay"),
        say("aw<b>ay</b>, <i>aw</i>ay", "here", "away", { all: false }),
        say("away, away, aw<b>ay</b>", "here", "away", { all: false }),
        say("<p>aw</p><p>ay</p>aw<br>ay<span hidden>aw<b>ay</b></span>"),
        say('aw<b>ay</b><input name="innerText"><input name="checkVisibility">', "here", "away", { f: form }),
        say("away, aw<b>ay</b>, away", "far away"),
        say("away, aw<b>ay</b>", "Away"),
        say("away <span hidden>away</span>", "far away"),
        say("<b style=display:contents>away</b> <svg><text>away</text></svg> aw<b>ay</b>", "far away"),
        say("away, aw<b>ay</b><select><option>away</option></select>", "far away"),
        say("away away", "far away", "away", { f: field }),
        say("a<b>aa</b>a", "x", "aa"),
        say("a<b>ab</b>b", "", "ab"),
        say("Hi!!! Yes!!!", "!", "!!"),
        say("a --- b <b>-</b>-", "-", "--"),
        say("1 km, 1 km", "1\u00a0km", "1 km"),
        say("1 km, 1&nbsp;km, 1<b> km</b>", "1 kmh", "1 km"),
        say("1&nbsp;km", "1\u00a0km", "1\u00a0km"),
        say("1 km, 1&nbsp;km", "1\u00a0kmh", "1 km"),
        say("1&nbsp;km, 1 km, 1<b> km</b>", "1 kmh", "1\u00a0km"),
        ...[true, false].map((all) => say("1&nbsp;km", "1\u00a0km", "1 km", { all })),
        say("see the <b>cat</b> and the dog", "The ", "the "),
        say("see the <b>cat</b> and th<i>e</i> dog", "The ", "the "),
        say("feed cat <b>Tom</b>", "big cat ", "cat "),
        say("<a>Tom</a> cat", " cat food", " cat"),
        say("One. Two. Three.", ".  ", ". "),
        say("<div>one</div><div>two</div>", "here", "one\ntwo"),
        say("<table><tr><td>one<td>two</table>", "here", "one\ttwo"),
        ...["here", "far away"].flatMap((word) => [
          say("away, aw<b>ay</b>", word, "away", { on: "input" }),
          say("away", word, "away", { on: "focus", act: rewrite }),
          say("away, aw<b>ay</b>", word, "away", { on: "input", act: append }),
        ]),
        say("away, aw<b>ay</b>", "here", "away", { on: "input", act: hide }),
        say("away, aw<b>ay</b>", "here", "away", { on: "input", act: drop }),
      ];
    },
    gives: [
      [1, 2, "here, away, away"],
      [0, 2, "away, away"],
      [1, undefined, "here, away, away"],
      [0, undefined, "awayawayaway"],
      [0, 1, "away"],
      [2, 1, "far away, away, far away"],
      [1, 1, "Away, away"],
      [2, undefined, "far awayfar awayaway"],
      [2, 1, "far away_far away away"],
      [2, 1, "far away, awayfar away"],
      [2, undefined, "far away far away"],
      [1, undefined, "axa"],
      [1, undefined, "ab"],
      [2, undefined, "Hi!! Yes!!"],
      [1, 1, "a -- b --"],
      [2, undefined, "1_km, 1_km"],
      [1, 2, "1 kmh, 1_km, 1 km"],
      [1, undefined, "1_km"],
      [1, 1, "1_kmh, 1_km"],
      [1, 2, "1 kmh, 1 km, 1 km"],
      ...Array(2).fill([0, 1, "1_km"]),
      [2, undefined, "see The_cat and The dog"],
      [1, 1, "see The_cat and the dog"],
      [1, undefined, "feed big cat_Tom"],
      [1, undefined, "Tom cat food"],
      [2, undefined, "One._ Two._ Three."],
      ...Array(2).fill([0, undefined, "onetwo"]),
      ...["here", "far away"].flatMap((word) => [
        [1, undefined, `${word}, away`],
        [2, 1, `${word} ${word} away`],
        [1, 1, `${word}, away away`],
      ]),
      [1, undefined, "here, away"],
      [1, undefined, "here, aw"],
    ].map(([count, left = null, text]) => [count, left, text]),
  },
  "All changes only whole words and leaves as many as the browser's search still finds": {
    html: `<div id="f" contenteditable></div>`,
    run({ call }) {
      const f = document.getElementById("f");
      let seed = 13908;
      const pick = (list) => list[((seed = (Math.imul(seed, 1103515245) + 12345) >>> 0) >>> 8) % list.length];
      const some = (make) => Array.from({ length: pick([1, 2, 3, 4]) }, make).join("");
      const piece = () => pick(["away", "aw<b>ay</b>", "<i>aw</i>ay", '<a href="#">aw</a><u>ay</u>', "aw", "ay", " one ", "x", "<br>"]);
      const wrong = [];
      for (let page = 0; page < 200; page++) {
        f.innerHTML = some(() => `<p>${some(() => (pick([0, 1]) ? piece() : `<b>${piece()}</b>`))}</p>`);
        const html = f.innerHTML;
        const texts = html.split(/<[^>]*>/);
        f.focus();
        const { count, left = 0 } = call("replace", "away", "here", true);
        const text = f.textContent.replaceAll("\u00a0", " ");
        getSelection().collapse(f, 0);
        let found = 0;
        while (window.find("away") && f.contains(getSelection().anchorNode)) found += 1;
        const whole = texts.join("|").split("away").length - 1;
        if (count !== whole || left !== found || text !== texts.map((part) => part.replaceAll("away", "here")).join("")) wrong.push([html, count, left, found, text]);
      }
      return wrong;
    },
    gives: [],
  },
};

const CASES = {
  ...Object.fromEntries(Object.entries(SCENARIOS).flatMap(([where, { html, field }]) =>
    Object.entries(OUTCOMES).map(([what, { run, gives }]) => [`${where}: ${what}`, { html, field, run, gives }]))),
  ...ALONE,
};

function helpers(page, field) {
  const call = (op, ...args) => (0, eval)(page)[op](...args);
  const blur = () => {
    for (let el = document.activeElement; el && el !== document.body; ) {
      const inner = el.shadowRoot?.activeElement ?? el.contentDocument?.activeElement;
      el.blur();
      el = inner;
    }
  };
  const find = (first = true) => {
    if (first) field().focus();
    call("remember");
    blur();
  };
  const text = (el = field()) => el.value ?? el.textContent;
  return { call, blur, find, text, field };
}

async function outcome({ html, field, run }) {
  const directory = mkdtempSync(join(tmpdir(), "ardia-find-replace-"));
  const end = dumpEnd();
  const path = join(directory, "page.html");
  writeFileSync(path, `<!doctype html><meta charset="utf-8"><body>${html}<pre id="out"></pre><script>
addEventListener("load", () => {
  let result;
  try {
    const tools = (${helpers})(${JSON.stringify(PAGE)}, ${field ?? "null"});
    result = { value: (${String(run).startsWith("run(") ? `function ${run}` : run})(tools) };
  } catch (error) { result = { error: String(error?.stack ?? error) }; }
  document.getElementById("out").textContent = btoa(String.fromCharCode(...new TextEncoder().encode(JSON.stringify(result))));
  ${end.script}
});
</script>`);
  try {
    const profile = join(directory, "profile");
    const dom = await dumpDom(CHROMIUM, ["--headless", "--disable-gpu", ...QUIET_CHROME_FLAGS, `--user-data-dir=${profile}`, "--dump-dom", `file://${path}`], { marker: end.marker, profile });
    return JSON.parse(Buffer.from(/<pre id="out">([A-Za-z0-9+/=]*)<\/pre>/.exec(dom)[1], "base64").toString("utf8"));
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

describe("Find and Replace in a page (#13634)", { skip: CHROMIUM_MISSING, concurrency: 4 }, () => {
  for (const [name, scenario] of Object.entries(CASES))
    test(name, async () => {
      const result = await outcome(scenario);
      assert.equal(result.error, undefined);
      assert.deepEqual(result.value, scenario.gives);
    });
});
