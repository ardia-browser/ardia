import { sweep, type Scene } from "./conductor";
import { springs } from "./spring";

const feel = { response: 0.72, damping: 0.9 };
const route = [1, 2, 1, 0];
const ends = ["pointerup", "pointercancel", "lostpointercapture"] as const;
const pull = 0.46;
const pullTime = 480;
const last = 2;
const endPull = 0.32;
const reach = 0.18;
const slop = 4;
const velocityWindow = 100;
const velocityStale = 50;
const wheelTurn = 0.3;
const wheelRest = 110;

const eased = (x: number) => (x < 0 ? x * endPull : x > last ? last + (x - last) * endPull : x);
const nearest = (x: number) => Math.min(last, Math.max(0, Math.round(x)));

export function profiles(card: HTMLElement, touched: () => void): Scene {
  const stage = card.querySelector<HTMLElement>("[data-profile-stage]")!;
  const track = card.querySelector<HTMLElement>("[data-profile-track]")!;
  const fingers = card.querySelector<HTMLElement>("[data-profile-fingers]")!;
  const layers = [...card.querySelectorAll<HTMLElement>("[data-profile-layer]")];
  let at = 0;
  let turn = 0;
  const body = springs({ x: 0 }, feel, ({ x }) => {
    track.style.transform = `translate3d(${(-x * 100).toFixed(3)}%, 0, 0)`;
    for (const layer of layers) layer.style.opacity = Math.min(1, Math.max(0, x - Number(layer.dataset.profileLayer) + 1)).toFixed(3);
  });
  const land = (to: number, speed = 0) => {
    at = to;
    card.dataset.profile = String(to);
    body.to({ x: to }, { speed: { x: speed } });
  };
  const lift = () => {
    fingers.removeAttribute("data-pressed");
    fingers.removeAttribute("data-shown");
  };
  const follow = (x: number) => {
    touched();
    at = nearest(x);
    card.dataset.profile = String(at);
    body.jump({ x: eased(x) });
  };

  stage.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || !event.isPrimary) return;
    const width = stage.clientWidth;
    let start = event.clientX;
    let from = body.at.x;
    let samples: { t: number; x: number }[] = [];
    const move = (next: PointerEvent) => {
      if (next.pointerId !== event.pointerId) return;
      if (!stage.hasAttribute("data-held")) {
        if (Math.abs(next.clientX - event.clientX) <= slop) return;
        stage.setPointerCapture(event.pointerId);
        stage.setAttribute("data-held", "");
        start = next.clientX;
        from = body.at.x;
      }
      samples = [...samples.filter(({ t }) => t >= next.timeStamp - velocityWindow), { t: next.timeStamp, x: next.clientX }];
      follow(from - (next.clientX - start) / width);
    };
    const release = (next: PointerEvent) => {
      if (next.pointerId !== event.pointerId) return;
      stage.removeEventListener("pointermove", move);
      for (const type of ends) stage.removeEventListener(type, release);
      if (!stage.hasAttribute("data-held")) return;
      stage.removeAttribute("data-held");
      const [first] = samples;
      const final = samples[samples.length - 1];
      const span = (final.t - first.t) / 1000;
      const speed = span > 0 && next.timeStamp - final.t <= velocityStale ? (first.x - final.x) / span / width : 0;
      const home = nearest(from);
      const to = nearest(body.at.x + speed * reach);
      touched();
      land(Math.min(home + 1, Math.max(home - 1, to)), speed);
    };
    stage.addEventListener("pointermove", move);
    for (const type of ends) stage.addEventListener(type, release);
  });

  let wheel: { from: number; sum: number; turned: boolean } | undefined;
  let rest = 0;
  stage.addEventListener(
    "wheel",
    (event) => {
      if (event.ctrlKey || Math.abs(event.deltaX) <= Math.abs(event.deltaY)) return;
      event.preventDefault();
      wheel ??= { from: at, sum: 0, turned: false };
      const swipe = wheel;
      clearTimeout(rest);
      rest = window.setTimeout(() => {
        if (!swipe.turned) land(swipe.from);
        wheel = undefined;
      }, wheelRest);
      touched();
      if (swipe.turned) return;
      swipe.sum += event.deltaX / stage.clientWidth;
      follow(swipe.from + swipe.sum);
      if (Math.abs(swipe.sum) < wheelTurn) return;
      swipe.turned = true;
      land(nearest(swipe.from + Math.sign(swipe.sum)));
    },
    { passive: false },
  );

  return {
    card,
    reset() {
      turn++;
      land(0);
    },
    stop() {
      turn++;
      lift();
      land(at);
    },
    async play(wait) {
      const mine = turn;
      for (const to of route) {
        const from = at;
        const way = to - from;
        const width = stage.clientWidth;
        const start = width * (0.5 + way * 0.24) - fingers.offsetWidth / 2;
        const place = (t: number) => (fingers.style.transform = `translate3d(${(start - way * pull * width * t).toFixed(2)}px, 0, 0)`);
        place(0);
        fingers.setAttribute("data-shown", "");
        await wait(260);
        fingers.setAttribute("data-pressed", "");
        await wait(200);
        await sweep(
          pullTime,
          (t) => t ** 1.7,
          (t) => {
            place(t);
            body.jump({ x: from + way * pull * t });
          },
          () => mine === turn,
        );
        await wait(0);
        land(to, (way * pull * 1.7 * 1000) / pullTime);
        lift();
        await wait(1250);
      }
    },
  };
}
