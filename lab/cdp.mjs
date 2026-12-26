const [port, part, code] = process.argv.slice(2);
const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const page = pages.find((p) => p.url.includes(part));
if (!page) { console.log("no page", pages.map((p) => p.url).join(" ")); process.exit(1); }
const socket = new WebSocket(page.webSocketDebuggerUrl);
const go = code.startsWith("goto ") && { method: "Page.navigate", params: { url: code.slice(5) } };
socket.onopen = () => socket.send(JSON.stringify({ id: 1, ...(go || { method: "Runtime.evaluate", params: { expression: code, awaitPromise: true, returnByValue: true } }) }));
socket.onmessage = (event) => { const reply = JSON.parse(event.data); console.log(reply.result?.result?.value ?? JSON.stringify(reply)); process.exit(0); };
socket.onerror = () => { console.log("socket failed"); process.exit(1); };
