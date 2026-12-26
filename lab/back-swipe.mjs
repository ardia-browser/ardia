const [port, verb, part, ...more] = process.argv.slice(2);
const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const page = pages.filter((p) => p.type === "page" && new URL(p.url).pathname === part)[0];
if (!page) { console.log("no page", part, pages.map((p) => p.url).join(" ")); process.exit(1); }
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((ok, no) => ((ws.onopen = ok), (ws.onerror = no)));
let n = 0;
const waits = new Map();
ws.onmessage = ({ data }) => { const m = JSON.parse(data); if (m.id) waits.get(m.id)?.(m); };
ws.onclose = () => process.exit(0);
const send = (method, params = {}) => new Promise((ok) => { waits.set(++n, ok); ws.send(JSON.stringify({ id: n, method, params })); setTimeout(() => ok({ late: method }), 3000); });
const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
if (verb === "click") for (const type of ["mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x: Number(more[0]), y: Number(more[1]), button: "left", clickCount: 1 });
if (verb === "go") await send("Runtime.evaluate", { expression: `location.href=${JSON.stringify(more[0])}`, userGesture: true });
if (verb === "swipe") {
  const back = more[0] === "back";
  const { result } = await send("Runtime.evaluate", { expression: "innerWidth", returnByValue: true });
  const width = result?.result?.value ?? 700;
  const kind = more[1] || "touch", from = back ? 20 : width - 20, step = back ? 1 : -1;
  if (kind === "touch") console.log("STEP swipe", JSON.stringify(await send("Input.synthesizeScrollGesture", { x: from, y: 300, xDistance: step * (width - 60), yDistance: 0, preventFling: true, speed: 900, gestureSourceType: "touch" })), "page", width);
  if (kind === "wheel") for (let i = 0; i < 40; i++) { ws.send(JSON.stringify({ id: ++n, method: "Input.dispatchMouseEvent", params: { type: "mouseWheel", x: 300, y: 300, deltaX: -step * 30, deltaY: 0 } })); await wait(16); }
  if (kind === "events") {
    const touch = (type, x) => send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [{ x, y: 300 }] });
    await touch("touchStart", from);
    for (let x = 8; x < width - 80; x += 14) { await touch("touchMove", from + step * x); await wait(8); }
    await touch("touchEnd");
  }
  await wait(1500);
}
if (verb === "short") {
  const touch = (type, x) => send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [{ x, y: 300 }] });
  await touch("touchStart", 20);
  for (let x = 28; x < 110; x += 6) { await touch("touchMove", x); await wait(12); }
  await wait(300);
  await touch("touchEnd");
  await wait(900);
}
process.exit(0);
