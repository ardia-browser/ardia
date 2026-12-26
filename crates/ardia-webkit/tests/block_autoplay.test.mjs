import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { createContext, Script } from "node:vm";

const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
const world = read("../assets/webkit/world.js");
const rust = read("../src/site_settings.rs");
const from = world.indexOf("  const PLAY_REQUEST_LIFESPAN_MS");
const rule = world.slice(from, world.indexOf("  const listen = (m) => {", from));
const switchOn = world.slice(world.indexOf("    blockAutoplay() {"), world.indexOf("    mute(on) {"));
const pushed = /PUSHED_ADDRESSES: &str = r#"([\s\S]*?)"#;/.exec(rust)[1];
assert.ok(rule.includes("holdUnasked") && switchOn.includes("playRequests("));
const tellPushes = new Script(pushed);
const theRule = new Script(`(() => { const isTop = true; const playing = (m) => !m.paused;\n${rule}\nreturn { on: { ${switchOn} }, holdUnasked, playRequest: () => playRequest }; })()`);

const HOME = "https://video.test/";
const at = (id) => `${HOME}watch?v=${id}`;

const page = (navigationApi) => {
  let time = 0;
  const heard = {};
  const target = () => ({
    addEventListener: (type, run) => (heard[type] ??= []).push(run),
  });
  const emit = (type, event = {}) => (heard[type] ?? []).forEach((run) => run({ type, isTrusted: true, ...event }));
  class HTMLAnchorElement {
    constructor(href) {
      this.href = href;
    }
  }
  class EventTarget {
    dispatchEvent(event) {
      emit(event.type);
    }
  }
  class History {
    pushState(_, __, url) {
      location.href = url;
    }
    replaceState(_, __, url) {
      location.href = url;
    }
  }
  const location = { href: HOME };
  const history = new History();
  const document = Object.assign(new EventTarget(), target());
  const window = { ...target(), location, document };
  if (navigationApi) window.navigation = target();
  const box = { window, location, document, history, History, EventTarget, Event: class { constructor(type) { this.type = type; } }, HTMLAnchorElement, Reflect, Proxy, addEventListener: window.addEventListener, Date: { now: () => time } };
  createContext(box);
  if (!navigationApi) tellPushes.runInContext(box);
  const { on, holdUnasked, playRequest } = theRule.runInContext(box);
  on.blockAutoplay();
  const video = (src) => {
    const m = { currentSrc: src, paused: true };
    m.pause = () => {
      if (m.paused) return;
      m.paused = true;
      holdUnasked({ type: "pause", target: m, isTrusted: true });
    };
    m.play = () => {
      if (!m.paused) return !m.paused;
      m.paused = false;
      holdUnasked({ type: "play", target: m, isTrusted: true });
      return !m.paused;
    };
    m.load = (next) => {
      m.paused = true;
      m.currentSrc = next;
      holdUnasked({ type: "emptied", target: m, isTrusted: true });
    };
    return m;
  };
  return {
    video,
    address: () => location.href,
    askFromArdia: () => playRequest().ask(),
    wait: (ms) => (time += ms),
    press: (href, type = "pointerdown", key) => emit(type, { key, composedPath: () => (href ? [{}, new HTMLAnchorElement(href)] : [{}]) }),
    push: (url) => {
      history.pushState(null, "", url);
      if (navigationApi) emit("currententrychange", { navigationType: "push" });
    },
    replace: (url) => {
      history.replaceState(null, "", url);
      if (navigationApi) emit("currententrychange", { navigationType: "replace" });
    },
    back: (url) => {
      location.href = url;
      emit(navigationApi ? "currententrychange" : "popstate", { navigationType: "traverse" });
    },
  };
};

for (const navigationApi of [true, false]) {
  const kind = navigationApi ? "with the Navigation API" : "without the Navigation API";

  test(`a video opened by a link inside the page waits, and a click on Play starts it (${kind})`, () => {
    const p = page(navigationApi);
    const m = p.video("a");
    p.press(at(1));
    p.push(at(1));
    assert.equal(m.play(), false);
    p.wait(8000);
    p.press();
    assert.equal(m.play(), true);
  });

  test(`a video that starts just before its link changes the address is stopped and stays stopped (${kind})`, () => {
    const p = page(navigationApi);
    const m = p.video("a");
    p.press(at(1));
    assert.equal(m.play(), true);
    p.wait(20);
    p.push(at(1));
    assert.equal(m.paused, true);
    assert.equal(m.play(), false);
  });

  test(`a video its link starts and pauses before the address changes doesn't resume by itself (${kind})`, () => {
    const p = page(navigationApi);
    const m = p.video("a");
    p.press(at(1));
    assert.equal(m.play(), true);
    m.pause();
    p.push(at(1));
    assert.equal(m.play(), false);
    p.press();
    assert.equal(m.play(), true);
  });

  test(`the next video waits, whether the page moves on or goes back (${kind})`, () => {
    for (const move of ["push", "back"]) {
      const p = page(navigationApi);
      const m = p.video("a");
      p.press();
      assert.equal(m.play(), true);
      p.wait(60_000);
      p[move](at(2));
      m.load("b");
      assert.equal(m.play(), false, move);
    }
  });

  test(`a play button may change the address, and what plays goes on (${kind})`, () => {
    const p = page(navigationApi);
    const m = p.video("a");
    p.press();
    p.push(at(1));
    assert.equal(m.play(), true);
    p.wait(60_000);
    p.push(at(2));
    assert.equal(m.paused, false);
    m.pause();
    assert.equal(m.play(), true, "the same video resumes, as with a media key");
  });

  test(`a video started with Play goes on when the address changes after the five seconds (${kind})`, () => {
    const p = page(navigationApi);
    const [m, other] = [p.video("a"), p.video("b")];
    p.press();
    p.wait(1000);
    assert.equal(m.play(), true);
    assert.equal(other.play(), true);
    p.wait(4500);
    p.push(at(1));
    assert.equal(m.paused, false, "the one somebody asked for");
    assert.equal(other.paused, true, "a second one started with it");
  });

  test(`one click on Play covers one change of the address, not the next video too (${kind})`, () => {
    const p = page(navigationApi);
    const m = p.video("a");
    p.press();
    p.push(at(1));
    assert.equal(m.play(), true);
    p.wait(2000);
    p.push(at(2));
    assert.equal(m.paused, false);
    m.load("b");
    assert.equal(m.play(), false);
  });

  test(`the next video in the same player isn't the one somebody chose (${kind})`, () => {
    const p = page(navigationApi);
    const m = p.video("a");
    p.press();
    p.push(at(1));
    assert.equal(m.play(), true);
    p.wait(1000);
    m.load("b");
    assert.equal(m.play(), true);
    p.push(at(2));
    assert.equal(m.paused, true);
  });

  test(`a player that gets its source after Play keeps what somebody chose (${kind})`, () => {
    const p = page(navigationApi);
    const m = p.video("");
    p.press();
    assert.equal(m.play(), true);
    m.load("a");
    assert.equal(m.play(), true);
    p.push(at(1));
    p.push(at(2));
    assert.equal(m.paused, false);
  });

  test(`a video the page pauses and resumes counts from its first start (${kind})`, () => {
    const p = page(navigationApi);
    const m = p.video("a");
    p.press();
    assert.equal(m.play(), true);
    p.wait(60_000);
    m.pause();
    assert.equal(m.play(), true);
    p.push(at(1));
    assert.equal(m.paused, false);
  });

  test(`a stream somebody started resumes after the address changed, and another stream waits (${kind})`, () => {
    const p = page(navigationApi);
    const m = p.video("");
    m.srcObject = { stream: 1 };
    p.press();
    assert.equal(m.play(), true);
    p.wait(60_000);
    p.push(at(1));
    m.pause();
    assert.equal(m.play(), true);
    m.pause();
    m.srcObject = { stream: 2 };
    assert.equal(m.play(), false);
  });

  test(`a video its link opens stops when the page replaces its address with another page's (${kind})`, () => {
    const p = page(navigationApi);
    const m = p.video("a");
    p.press(`${HOME}clip/1`);
    assert.equal(m.play(), true);
    p.wait(1000);
    p.replace(`${HOME}clip/1`);
    assert.equal(m.paused, true);
  });

  test(`a small change of the address keeps a click (${kind})`, () => {
    const p = page(navigationApi);
    p.press();
    p.wait(60_000);
    p.replace(`${HOME}?t=30`);
    p.push(`${HOME}?t=30#comments`);
    assert.equal(p.video("a").play(), true);
  });

  test(`Escape and Command shortcuts don't count, Enter on a link opens it, Ardia's own Play counts (${kind})`, () => {
    const p = page(navigationApi);
    p.press(null, "keydown", "Escape");
    assert.equal(p.video("a").play(), false);
    p.press(at(1), "keydown", "Enter");
    p.push(at(1));
    assert.equal(p.video("b").play(), false);
    p.askFromArdia();
    assert.equal(p.video("c").play(), true);
  });
}

test("every five clicks, moves, plays, pauses and waits that begin with a click follow the rule, with and without the Navigation API", () => {
  const steps = ["press", "link", "push", "replace", "replace page", "play", "pause", "next", "wait"];
  const check = (chosen, navigationApi) => {
    const p = page(navigationApi);
    const m = p.video("0");
    let address = 0, source = 0, time = 0, pressedAt = -Infinity, link = false, movedOnce = false, picked = null, asked = false, allowed = null, playing = false;
    const moved = () => {
      if (pressedAt > time - 5000 && !link && !movedOnce) return (movedOnce = true);
      asked = false;
      if (allowed && !allowed.chosen && allowed.at >= Math.max(pressedAt, time - 5000)) [allowed, playing] = [null, false];
    };
    for (const step of chosen) {
      if (step === "press" || step === "link") {
        p.press(step === "link" ? at(address + 1) : null);
        [asked, pressedAt, link, movedOnce, picked] = [true, time, step === "link", false, null];
      } else if (step === "push") {
        p.push(at(++address));
        moved();
      } else if (step === "replace page") {
        p.replace(`${HOME}clip/${++address}`);
        moved();
      } else if (step === "replace") p.replace(`${p.address()}${p.address().includes("?") ? "&" : "?"}t=1`);
      else if (step === "wait") p.wait((time += 3000) && 3000);
      else if (step === "pause") {
        m.pause();
        playing = false;
      } else if (step === "next") {
        m.load(String(++source));
        [allowed, playing] = [null, false];
      } else if (!playing) {
        m.play();
        playing = asked || !!allowed;
        if (playing && !allowed) {
          const chosen = asked && !link && time - pressedAt < 5000 && (picked ?? source) === source;
          if (chosen) picked = source;
          allowed = { at: time, chosen };
        }
      } else m.play();
      assert.equal(!m.paused, playing, `${chosen} at ${step} (${navigationApi})`);
    }
  };
  let runs = 0;
  for (let run = 0; run < 2 * steps.length ** 4; run++) {
    const chosen = Array.from({ length: 5 }, (_, i) => steps[Math.floor(run / steps.length ** (4 - i)) % steps.length]);
    if (!chosen.includes("play")) continue;
    assert.ok(chosen[0] === "press" || chosen[0] === "link");
    runs++;
    for (const navigationApi of [true, false]) check(chosen, navigationApi);
  }
  assert.equal(runs, 2 * (steps.length ** 4 - (steps.length - 1) ** 4));
});
