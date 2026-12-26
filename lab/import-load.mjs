import http from "node:http";
import { spawn, execSync } from "node:child_process";
import { mkdtempSync } from "node:fs";
let from = Date.now();
const log = [];
const page = `<!doctype html><title>t</title><body><script>
const note=(w)=>fetch("/note?"+encodeURIComponent(w+" bg="+getComputedStyle(document.body).backgroundColor));
const add=(name,css,where)=>{const s=document.createElement("style");s.textContent=css;s.addEventListener("load",()=>note(name+" load"));s.addEventListener("error",()=>note(name+" error"));where.append(s);return s};
(async()=>{const wait=(ms)=>new Promise(r=>setTimeout(r,ms));
const a=add("head import",'@import "/slow.css?1";',document.head);note("head import added");await wait(1600);
a.textContent='@import "/slow.css?2";';note("text replaced");await wait(1600);a.remove();
add("plain","body{color:red}",document.head);note("plain added");await wait(500);
add("after body",'@import "/slow.css?3";',document.documentElement);note("after body added");await wait(1600);
add("missing",'@import "/gone.css";',document.head);await wait(800);fetch("/done")})()</script>`;
const server = http.createServer((q, s) => {
  if (q.url.startsWith("/note")) log.push(`${Date.now() - from} ms ${decodeURIComponent(q.url.slice(6))}`);
  if (q.url.startsWith("/slow.css")) return void setTimeout(() => { s.setHeader("content-type", "text/css"); s.end(`body{background:rgb(${q.url.at(-1)},2,3)}`); }, 900);
  if (q.url === "/gone.css") { s.statusCode = 404; return void s.end(); }
  s.setHeader("content-type", "text/html"); s.end(q.url === "/" ? page : "");
  if (q.url === "/done") { console.log(log.map((l) => "RESULT " + l).join("\n")); chrome.kill(); process.exit(0); }
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const bin = ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"].find((b) => { try { return execSync(`command -v ${b}`).length; } catch { return false; } });
console.log("STEP browser", bin, bin ? execSync(`${bin} --version`).toString().trim() : "");
if (!bin) process.exit(1);
from = Date.now();
const chrome = spawn(bin, ["--headless=new", "--no-sandbox", "--disable-gpu", "--no-first-run", `--user-data-dir=${mkdtempSync("/tmp/c")}`, `http://127.0.0.1:${server.address().port}/`], { stdio: "ignore" });
setTimeout(() => { console.log("STEP timeout", log); process.exit(1); }, 30000);
