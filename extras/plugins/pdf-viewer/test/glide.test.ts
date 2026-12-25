import { test } from "node:test";
import assert from "node:assert/strict";
import { SLIDE_RESPONSE, ZOOM_RESPONSE, dips, nearStart, rests, springAt, step, toward } from "../src/glide.ts";
import { StillWatch } from "../src/still.ts";
import { Trail } from "../src/trail.ts";

const settle = () => new Promise((done) => setImmediate(done));

test("a spring gets there quickly, never passes its goal, and looks the same at 60 and 120 frames", () => {
  for (const response of [ZOOM_RESPONSE, SLIDE_RESPONSE]) {
    for (const frame of [1 / 120, 1 / 60, 0.032]) {
      let spring = springAt(0, 100);
      let time = 0;
      while (!rests(spring, 0.4)) {
        const before = spring.value;
        spring = step(spring, frame, response);
        time += frame;
        assert.ok(spring.value >= before && spring.value <= 100, `${spring.value} after ${before}`);
      }
      assert.ok(time < 0.5, `${response} took ${time}`);
    }
    const once = step(springAt(0, 100), 0.1, response).value;
    let many = springAt(0, 100);
    for (let at = 0; at < 10; at++) many = step(many, 0.01, response);
    assert.ok(Math.abs(once - many.value) < 1e-9);
  }
});

test("a new goal in the middle keeps the place and the speed", () => {
  const moving = step(springAt(0, 100), 0.05, ZOOM_RESPONSE);
  const next = toward(moving, 200);
  assert.deepEqual([next.value, next.velocity], [moving.value, moving.velocity]);
  assert.ok(step(next, 0.016, ZOOM_RESPONSE).value > moving.value);
});

test("a far jump starts just short of its goal, from the side it came from", () => {
  assert.equal(nearStart(100, 500, 800), 100);
  assert.equal(nearStart(0, 90000, 800), 90000 - 360);
  assert.equal(nearStart(90000, 0, 800), 360);
});

test("a press dips and is back within 180 ms", () => {
  assert.equal(dips(0), 1);
  assert.ok(dips(50) < 0.89 && dips(50) >= 0.88);
  assert.equal(dips(180), 1);
  assert.equal(dips(-5), 1);
});

test("the trail goes back and forward like a browser's, and a search is one stop", () => {
  const trail = new Trail();
  const at = (page: number) => ({ page, down: 0, left: 0 });
  trail.left(at(1), "jump");
  trail.left(at(5), "find");
  trail.left(at(6), "find");
  trail.left(at(7), "find");
  assert.equal(trail.go(-1, at(9))?.page, 5);
  assert.equal(trail.go(-1, at(5))?.page, 1);
  assert.equal(trail.go(-1, at(1)), null);
  assert.equal(trail.go(1, at(1))?.page, 5);
  trail.left(at(5), "jump");
  assert.equal(trail.forward, null, "a new jump drops what was ahead");
  for (let page = 0; page < 80; page++) trail.left(at(page), "jump");
  let back = 0;
  while (trail.go(-1, at(0))) back++;
  assert.equal(back, 50);
});

test("reduced motion is read from the system on every platform, and not on every frame", async () => {
  for (const [platform, on, off] of [
    ["macos", "1\n", "0\n"],
    ["linux", "false\n", "true\n"],
    ["windows", "    MinAnimate    REG_SZ    0\r\n", "    MinAnimate    REG_SZ    1\r\n"],
  ] as const) {
    let said: string = on;
    let now = 0;
    let runs = 0;
    const watch = new StillWatch({ platform, now: () => now, run: async () => (runs++, said) });
    watch.look();
    await settle();
    assert.equal(watch.look(), true, platform);
    assert.equal(runs, 1);
    said = off;
    now += 20_000;
    watch.look();
    await settle();
    assert.equal(watch.look(), false, platform);
  }
});
