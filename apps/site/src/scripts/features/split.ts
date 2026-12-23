import { hand, smooth, sweep, type Scene } from "./conductor";
import { calm, springs } from "./spring";

type Layout = "one" | "two" | "three";
type Wait = (ms: number) => Promise<void>;

const feel = { response: 0.5, damping: 0.92 };
const smallest = 0.24;
const start = { x: 0.5, y: 0.5 };

export function split(card: HTMLElement, touched: () => void): Scene {
  const stage = card.querySelector<HTMLElement>("[data-split-stage]")!;
  const area = card.querySelector<HTMLElement>("[data-split-panes]")!;
  const panes = [...card.querySelectorAll<HTMLElement>("[data-split-pane]")];
  const tabs = [...card.querySelectorAll<HTMLElement>("[data-split-tab]")];
  const zone = card.querySelector<HTMLElement>("[data-split-zone]")!;
  const ghost = card.querySelector<HTMLElement>("[data-split-ghost]")!;
  const names = [...ghost.children] as HTMLElement[];
  const grips = { x: card.querySelector<HTMLElement>('[data-split-grip="x"]')!, y: card.querySelector<HTMLElement>('[data-split-grip="y"]')! };
  const cursor = hand(card.querySelector<HTMLElement>("[data-hand]")!);
  let layout: Layout = "three";
  let share = { ...start };
  let turn = 0;

  const goals = () => ({
    x: layout === "one" ? 1 : share.x,
    y: layout === "three" ? share.y : 1,
  });
  const percent = (value: number) => `${(value * 100).toFixed(3)}%`;
  const grid = springs(goals(), feel, ({ x, y }) => {
    const [first, second, third] = panes;
    first.style.width = percent(x);
    for (const pane of [second, third]) {
      pane.style.left = percent(x);
      pane.style.width = percent(Math.max(1 - x, 1 - share.x));
    }
    second.style.height = percent(y);
    third.style.top = percent(y);
    third.style.height = percent(Math.max(1 - y, 1 - share.y));
    grips.x.style.cssText = `left: ${percent(x)}; top: 0; height: 100%`;
    grips.y.style.cssText = `left: ${percent(x)}; right: 0; top: ${percent(y)}`;
  });
  const arrange = (next: Layout, moving = true) => {
    layout = next;
    card.dataset.layout = next;
    if (moving) grid.to(goals());
    else grid.jump(goals());
  };

  for (const axis of ["x", "y"] as const) {
    const grip = grips[axis];
    grip.addEventListener("pointerdown", (event) => {
      if (event.button !== 0) return;
      event.preventDefault();
      touched();
      const box = area.getBoundingClientRect();
      const length = axis === "x" ? box.width : box.height;
      const from = axis === "x" ? event.clientX : event.clientY;
      const before = share[axis];
      grip.setPointerCapture(event.pointerId);
      grip.setAttribute("data-held", "");
      const move = (next: PointerEvent) => {
        if (next.pointerId !== event.pointerId) return;
        touched();
        const now = before + ((axis === "x" ? next.clientX : next.clientY) - from) / length;
        share = { ...share, [axis]: Math.min(1 - smallest, Math.max(smallest, now)) };
        grid.jump(goals());
      };
      grip.addEventListener("pointermove", move);
      grip.addEventListener(
        "lostpointercapture",
        () => {
          grip.removeEventListener("pointermove", move);
          grip.removeAttribute("data-held");
        },
        { once: true },
      );
    });
  }

  const spot = (node: Element, across = 0.5, down = 0.5) => {
    const from = stage.getBoundingClientRect();
    const box = node.getBoundingClientRect();
    return { x: box.left - from.left + box.width * across, y: box.top - from.top + box.height * down };
  };

  const rest = () => {
    const { x, y } = spot(area, 0.56, 0.62);
    return [x, y] as const;
  };

  const drop = async (index: number, target: { left: number; top: number; width: number; height: number }, next: Layout, wait: Wait) => {
    const mine = turn;
    const tab = spot(tabs[index], 0.42, 0.6);
    cursor.show(...rest());
    await wait(260);
    cursor.glide(tab.x, tab.y);
    await wait(1000);
    cursor.press();
    await wait(140);
    names.forEach((name, at) => (name.hidden = at !== index));
    const carry = (x: number, y: number) => {
      cursor.place(x, y);
      ghost.style.transform = `translate3d(${(x - 72).toFixed(2)}px, ${(y - 11).toFixed(2)}px, 0)`;
    };
    carry(tab.x, tab.y);
    ghost.setAttribute("data-shown", "");
    tabs[index].setAttribute("data-lifted", "");
    zone.style.cssText = `left: calc(${percent(target.left)} + var(--half)); top: calc(${percent(target.top)} + var(--half)); width: calc(${percent(target.width)} - 2 * var(--half)); height: calc(${percent(target.height)} - 2 * var(--half))`;
    const end = spot(area, target.left + target.width * 0.52, target.top + target.height * 0.46);
    await sweep(
      1150,
      smooth,
      (t) => {
        carry(tab.x + (end.x - tab.x) * t, tab.y + (end.y - tab.y) * t + Math.sin(t * Math.PI) * -10);
        if (t > 0.42) zone.setAttribute("data-shown", "");
      },
      () => mine === turn,
    );
    await wait(420);
    cursor.release();
    ghost.removeAttribute("data-shown");
    zone.removeAttribute("data-shown");
    tabs[index].removeAttribute("data-lifted");
    arrange(next);
    await wait(480);
  };

  arrange(calm() ? "three" : "one", false);

  return {
    card,
    reset() {
      turn++;
      share = { ...start };
      arrange("one");
    },
    stop() {
      turn++;
      cursor.hide();
      ghost.removeAttribute("data-shown");
      zone.removeAttribute("data-shown");
      for (const node of [...tabs, grips.x]) {
        node.removeAttribute("data-lifted");
        node.removeAttribute("data-held");
      }
    },
    async play(wait) {
      await wait(500);
      await drop(1, { left: 0.5, top: 0, width: 0.5, height: 1 }, "two", wait);
      cursor.glide(...rest());
      await wait(1900);
      await drop(2, { left: share.x, top: share.y, width: 1 - share.x, height: 1 - share.y }, "three", wait);
      cursor.hide();
      await wait(2600);
    },
  };
}
