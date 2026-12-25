import { test } from "node:test";
import assert from "node:assert/strict";
import { Lifts, carriedArea, liftArea, placeOf } from "../src/lift.ts";
import type { Lifted, Picture } from "../src/lift.ts";

const LETTER = { w: 612, h: 792 };
const settle = () => new Promise((done) => setImmediate(done));

function shelf() {
  const waiting: Array<{ id: string; rev: number; answer: (picture: Picture | null) => void }> = [];
  const later: Array<() => void> = [];
  const dropped: string[] = [];
  const lifts = new Lifts({
    draw: (mark, rev) => new Promise((answer) => waiting.push({ id: mark.id, rev, answer })),
    defer: (run) => later.push(run),
    drop: (paths) => dropped.push(...paths),
    changed: () => {},
  });
  const deliver = async (name: string) => {
    waiting.shift()!.answer({ under: `${name}-under`, object: `${name}-object`, scale: 2, area: { x: 0, y: 0, w: 10, h: 10 } });
    await settle();
  };
  const decode = () => later.splice(0).forEach((run) => run());
  return { lifts, waiting, dropped, deliver, decode };
}

const mark = (id: string, x = 10): Lifted => ({ id, page: 0, rect: { x, y: 10, w: 20, h: 20 }, index: 0, image: false });

test("what's dragged stays put until its picture is decoded, then leaves in one frame", async () => {
  const { lifts, deliver, decode } = shelf();
  const cover = lifts.grip(mark("0:0"), 1, 2);
  assert.equal(lifts.on(0).length, 0);
  await deliver("a");
  assert.equal(lifts.on(0).length, 0, "not before it can be drawn");
  assert.equal(lifts.warm(0).length, 1, "but it is loading");
  decode();
  assert.deepEqual(lifts.on(0).map(({ picture }) => picture?.under), ["a-under"]);
  lifts.release(cover, 2);
  lifts.settled(0, 1);
  assert.equal(lifts.on(0).length, 1, "the old page is still on screen");
  assert.equal(lifts.waits(0, 2), true);
  lifts.settled(0, 2);
  assert.equal(lifts.covers.length, 0);
});

test("a hover has the picture ready, so a drag lifts on its first frame", async () => {
  const { lifts, waiting, deliver, decode } = shelf();
  lifts.learn(mark("0:0"), 1, 2);
  lifts.learn(mark("0:0"), 1, 2);
  assert.equal(waiting.length, 1, "asked for once");
  await deliver("a");
  decode();
  assert.equal(lifts.grip(mark("0:0"), 1, 2).picture?.object, "a-object");
});

test("dragging again before the page is redrawn still covers the first place", async () => {
  const { lifts, deliver, decode } = shelf();
  lifts.learn(mark("0:0"), 1, 2);
  await deliver("a");
  decode();
  const first = lifts.grip(mark("0:0"), 1, 2);
  lifts.release(first, 2);
  const again = lifts.grip(mark("0:0", 80), 2, 2);
  assert.equal(again, first);
  assert.equal(lifts.holding(0, 2), true, "the page waits, or the second place would show it twice");
  lifts.settled(0, 2);
  assert.equal(lifts.covers.length, 1);
  lifts.release(again, 3);
  lifts.settled(0, 3);
  assert.equal(lifts.covers.length, 0);
});

test("a drag that changed nothing uncovers the page, and every picture let go of is deleted once", async () => {
  const { lifts, dropped, deliver, decode } = shelf();
  const cover = lifts.grip(mark("0:0"), 1, 2);
  await deliver("a");
  decode();
  lifts.release(cover, null);
  assert.equal(lifts.covers.length, 0);
  assert.deepEqual(dropped, [], "kept for the next drag");
  for (let id = 1; id < 9; id++) {
    lifts.learn(mark(`0:${id}`), 1, 2);
    await deliver(`b${id}`);
  }
  assert.deepEqual(dropped.slice(0, 2), ["a-under", "a-object"]);
  lifts.clear();
  assert.equal(new Set(dropped).size, dropped.length);
  assert.equal(dropped.length, 18);
  lifts.learn(mark("0:0"), 1, 2);
  lifts.forget();
  await deliver("late");
  assert.deepEqual(dropped.slice(-2), ["late-under", "late-object"], "a picture nobody waits for goes too");
});

test("a lifted area is whole pixels, inside the page and never too big to draw", () => {
  const { area, scale } = liftArea({ x: 2, y: 700.3, w: 90.7, h: 91 }, LETTER, 2.84765625);
  assert.equal(scale, 2.84765625);
  assert.ok([area.x, area.y, area.w, area.h].every(Number.isInteger));
  assert.deepEqual([area.x, area.y + area.h], [0, Math.ceil(792 * scale)]);
  const whole = liftArea({ x: 0, y: 0, w: 612, h: 792 }, LETTER, 12);
  assert.ok(whole.area.w * whole.area.h < 16_100_000);
  const place = placeOf({ under: "", object: "", scale: 2, area: { x: 10, y: 20, w: 30, h: 40 } });
  assert.deepEqual(place, { x: 5, y: 10, w: 15, h: 20 });
  assert.deepEqual(carriedArea(place, { x: 7, y: 12, w: 10, h: 10 }, { x: 17, y: 12, w: 20, h: 10 }), { x: 13, y: 10, w: 30, h: 20 });
});
