import { FramePacer } from "./pacing";

function flake(width: number, height: number) {
  const depth = Math.random() ** 1.6;
  return {
    x: Math.random() * width,
    y: Math.random() * height,
    vx: 0,
    vy: 0,
    phase: Math.random() * Math.PI * 2,
    depth,
    radius: 0.8 + depth * 2.8,
    life: Infinity,
  };
}

export function snowfall(hero: HTMLElement, canvas: HTMLCanvasElement) {
  const context = canvas.getContext("2d");
  if (!context) return;
  return animate(hero, canvas, context);
}

function animate(hero: HTMLElement, canvas: HTMLCanvasElement, context: CanvasRenderingContext2D) {
  const field: ReturnType<typeof flake>[] = [];
  const powder: typeof field = [];
  let width = 0;
  let height = 0;
  let intensity = 0;
  const pacer = new FramePacer();
  let frame = 0;
  let activeUntil = 0;
  let focused = document.hasFocus();
  let previous = 0;
  let visible = false;
  let last: { x: number; y: number; time: number } | undefined;

  function populate() {
    const count = intensity && width && height ? Math.round(Math.min(120, Math.max(22, width * height / 14500)) * intensity) : 0;
    if (field.length > count) field.length = count;
    while (field.length < count) field.push(flake(width, height));
  }

  function draw(now: number) {
    const interval = now < activeUntil ? 1000 / 60 : 1000 / 30;
    if (focused) frame = requestAnimationFrame(draw);
    if (focused && !pacer.due(now, interval)) return;
    pacer.rendered(now, interval);
    const dt = Math.min(0.05, (now - previous) / 1000);
    previous = now;
    const time = now / 1000;
    const damping = Math.exp(-3.2 * dt);
    const wind = 12 + Math.sin(time * 0.62) * (10 + intensity * 2);
    context.clearRect(0, 0, width, height);
    context.fillStyle = "#fffdf8";
    for (const group of [field, powder]) {
      for (let i = group.length - 1; i >= 0; i--) {
        const f = group[i];
        f.life -= dt;
        if (f.life <= 0) {
          group.splice(i, 1);
          continue;
        }
        f.vx *= damping;
        f.vy *= damping;
        const sway = Math.sin(f.phase + time * (0.8 + f.depth)) * 17;
        f.x += dt * (f.vx + (wind + sway) * (0.36 + f.depth));
        f.y += dt * (f.vy + (24 + 61 * f.depth) * (0.75 + intensity * 0.06));
        if (f.y > height + 5) {
          f.y = -5;
          f.x = Math.random() * width;
        }
        if (f.x > width + 5) f.x -= width + 10;
        if (f.x < -5) f.x += width + 10;
        context.globalAlpha = (0.56 + f.depth * 0.32 + 0.11 * Math.cos(time * 2 + f.phase)) * Math.min(1, f.life * 3);
        context.beginPath();
        context.arc(f.x, f.y, f.radius, 0, Math.PI * 2);
        context.fill();
      }
    }
  }

  function schedule() {
    cancelAnimationFrame(frame);
    focused = document.hasFocus();
    if (visible && intensity && !document.hidden) frame = requestAnimationFrame(draw);
  }

  function stir(event: PointerEvent) {
    if (!intensity || !event.isPrimary || (event.target as Element).closest("header, .downloads, button, a, input, select, textarea, label, summary, [data-send-panel]")) return;
    const rect = canvas.getBoundingClientRect();
    activeUntil = performance.now() + 1200;
    const x = event.clientX - rect.left;
    const y = event.clientY - rect.top;
    const tap = event.type === "pointerdown";
    const from = !tap && last && event.timeStamp - last.time < 100 ? last : { x, y };
    const dx = x - from.x;
    const dy = y - from.y;
    const distance = Math.hypot(dx, dy);
    const radius = tap ? 155 : 105;
    last = { x, y, time: event.timeStamp };
    for (const group of [field, powder]) {
      for (const f of group) {
        const px = f.x - x;
        const py = f.y - y;
        const r = Math.hypot(px, py);
        if (r >= radius) continue;
        const force = (1 - r / radius) ** 2;
        const push = (tap ? 720 : Math.min(150, distance * 6)) / Math.max(r, 1);
        const carry = Math.min(9, 320 / Math.max(distance, 1));
        f.vx += (px * push + dx * carry - f.vx * 0.45) * force;
        f.vy += (py * push + dy * carry - f.vy * 0.45) * force;
      }
    }
    const count = tap ? 45 : Math.min(5, Math.floor(distance / 5));
    for (let i = 0; i < count && powder.length < 200; i++) {
      const f = flake(width, height);
      const speed = (tap ? 680 : 260) * Math.sqrt(Math.random());
      f.x = x;
      f.y = y;
      f.vx = Math.cos(f.phase) * speed;
      f.vy = Math.sin(f.phase) * speed - 130;
      f.life = 0.45 + Math.random() * 0.85;
      powder.push(f);
    }
  }

  function resize(rect: DOMRectReadOnly) {
    const scale = Math.min(2, devicePixelRatio, Math.sqrt(4000000 / Math.max(1, rect.width * rect.height)));
    for (const f of field) {
      f.x *= rect.width / Math.max(width, 1);
      f.y *= rect.height / Math.max(height, 1);
    }
    width = rect.width;
    height = rect.height;
    canvas.width = intensity ? Math.round(width * scale) : 0;
    canvas.height = intensity ? Math.round(height * scale) : 0;
    context.setTransform(scale, 0, 0, scale, 0, 0);
    populate();
    schedule();
  }
  new ResizeObserver(([entry]) => resize(entry.contentRect)).observe(canvas);
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    schedule();
  }).observe(hero);
  document.addEventListener("visibilitychange", schedule);
  window.addEventListener("focus", schedule);
  window.addEventListener("blur", schedule);
  hero.addEventListener("pointermove", stir, { passive: true });
  hero.addEventListener("pointerdown", stir, { passive: true });
  hero.addEventListener("pointerleave", () => {
    last = undefined;
  });

  return {
    setIntensity(next: number) {
      if (intensity === next) return;
      intensity = next;
      if (!next) {
        powder.length = 0;
        last = undefined;
      }
      if (!next || !canvas.width) {
        resize(canvas.getBoundingClientRect());
      } else {
        populate();
        schedule();
      }
    },
  };
}
