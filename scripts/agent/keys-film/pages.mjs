import { createServer } from "node:http";
import { solidPng } from "./screen.mjs";

export const COLOURS = { blue: [20, 90, 230], green: [0, 165, 80], orange: [245, 120, 0], red: [225, 40, 40] };
const css = (c) => `rgb(${c.join(",")})`;
const shell = (title, icon, background, body) => `<!doctype html><html><head><meta charset="utf-8"><title>${title}</title><link rel="icon" type="image/png" href="/icon/${icon}.png"><style>
html,body{margin:0;height:100%;background:${background};color:#1d2433;font:600 24px system-ui,sans-serif}
main{position:absolute;inset:14% 6% auto 6%;text-align:center}h1{font-size:34px;margin:0 0 10px}p{font-size:18px;font-weight:400;margin:0 0 14px;color:#4b566b}
a{display:block;width:340px;margin:20px auto;padding:20px 0;border-radius:12px;color:#fff;text-decoration:none}</style></head><body><main>${body}</main></body></html>`;

export async function startPages() {
  const server = createServer((request, response) => {
    const url = new URL(request.url, "http://x");
    const html = (text) => response.writeHead(200, { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" }).end(text);
    const icon = /^\/icon\/(\w+)\.png$/.exec(url.pathname);
    if (icon && COLOURS[icon[1]]) return response.writeHead(200, { "content-type": "image/png" }).end(solidPng(COLOURS[icon[1]]));
    const other = `http://localhost:${server.address().port}`;
    const links = `<a style="background:${css(COLOURS.blue)}" href="${other}/other">Link to another site</a><a style="background:${css(COLOURS.green)}" href="${other}/other" target="_blank">Link that opens a new tab</a>`;
    if (url.pathname === "/start") return html(shell("My mail", "orange", "#e6ebf2", `<h1>My mail</h1><p>127.0.0.1</p>${links}`));
    if (url.pathname === "/news") return html(shell("News", "red", "#f4ecd8", `<h1>News</h1><p>127.0.0.1</p>${links}`));
    return html(shell("Another site", "blue", "#d9f2df", "<h1>Another site</h1><p>localhost</p>"));
  });
  await new Promise((done, fail) => server.once("error", fail).listen(0, "0.0.0.0", done));
  const { port } = server.address();
  return { at: (path) => `http://127.0.0.1:${port}${path}`, close: () => (server.closeAllConnections(), server.close()) };
}
