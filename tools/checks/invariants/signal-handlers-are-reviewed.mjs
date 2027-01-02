import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read, rust } from "../../../scripts/lib/gpui-source.mjs";

const HANGUP = "crates/app/src/hangup/macos.rs";
const REVIEWED = {
  [HANGUP]: {
    lines: [
      "let mut ours: libc::sigaction = unsafe { std::mem::zeroed() };",
      "ours.sa_sigaction = left_to_the_source as *const () as libc::sighandler_t;",
      "if unsafe { libc::sigaction(libc::SIGHUP, &ours, std::ptr::null_mut()) } != 0 {",
    ],
    bodies: { left_to_the_source: "{}" },
  },
  "crates/app/src/hosted_desktop/session_end.rs": {
    lines: [
      "engines: Vec<(libc::c_int, libc::sigaction)>,",
      "let mut ours: libc::sigaction = unsafe { std::mem::zeroed() };",
      "ours.sa_sigaction = on_session_end as *const () as libc::sighandler_t;",
      "fn is_caught(action: &libc::sigaction) -> bool {",
      "![libc::SIG_DFL, libc::SIG_IGN].contains(&action.sa_sigaction)",
      ".is_ok_and(|now| now.sa_sigaction == on_session_end as *const () as usize)",
      "fn swap_handler(signal: libc::c_int, new: Option<&libc::sigaction>) -> io::Result<libc::sigaction> {",
      "let mut before: libc::sigaction = unsafe { std::mem::zeroed() };",
      "match unsafe { libc::sigaction(signal, new, &mut before) } {",
      "libc::signal(signal, libc::SIG_DFL);",
      "engines_sigterm: &libc::sigaction,",
    ],
    bodies: {
      on_session_end: "{ unsafe { let errno = libc::__errno_location(); let kept = *errno; if libc::getpid() == OWNER.load(Ordering::Relaxed) { tell(WAKE.load(Ordering::Relaxed), ASKED); } else { libc::signal(signal, libc::SIG_DFL); libc::raise(signal); } *errno = kept; } }",
      tell: "{ unsafe { libc::write(wake, (&raw const what).cast(), 1) }; }",
    },
  },
};
const TAKES_SIGNALS = /\b(?:sigaction|sa_sigaction|sighandler_t|signal_hook|bsd_signal)\b|\blibc::signal\b|\b(?:use|extern\s+crate)\b[^;]*\blibc\b[^;]*(?:\bas\b|\*|\bsignal\b)|\b(?:nix|tokio)::(?:sys::)?signal\b|\bextern\s*"C"\s*\{[^}]*\bfn\s+signal\b/;
const oneLine = (code) => code.replace(/\s+/g, " ");
const signalLines = (code) => code.split("\n").map((line) => line.trim()).filter((line) => TAKES_SIGNALS.test(line) || /\buse\s+libc\b/.test(line));

function unreviewed(path, source, reviewed = REVIEWED[path]) {
  const code = production(source);
  if (!TAKES_SIGNALS.test(code)) return [];
  if (!reviewed) return [`${path} takes signals`];
  const lines = signalLines(code);
  const changed = [...lines.filter((line) => !reviewed.lines.includes(line)), ...reviewed.lines.filter((line) => !lines.includes(line))];
  if (!changed.length && lines.length !== reviewed.lines.length) changed.push("a line was repeated");
  const bodies = Object.entries(reviewed.bodies).filter(([name, body]) => {
    const once = code.match(new RegExp(String.raw`\bfn\s+${name}\b`, "g"))?.length === 1;
    return !once || oneLine(functionBody(code, name)) !== body;
  });
  return [...changed, ...bodies.map(([name]) => name)].map((problem) => `${path}: ${problem}`);
}

test("every Rust signal handler is one somebody checked for async-signal safety (#16164)", () => {
  const install = "a.sa_sigaction = on as *const () as usize;";
  const source = (body, rest = "") => `fn start() {\n${install}\n}\nextern "C" fn on(_: i32) ${body}\n${rest}`;
  const reviewed = { lines: [install], bodies: { on: "{}" } };
  assert.deepEqual(unreviewed("a.rs", source("{}"), reviewed), []);
  assert.deepEqual(unreviewed("a.rs", source("{}"), undefined), ["a.rs takes signals"]);
  for (const hidden of ["use libc as c;", "use libc::{self as c};", "use libc::{self as c, c_int};", "use {libc as c, std::io};", "extern crate libc as c;", "pub use ::libc::{c_int, *};", "use libc::*;", "use libc::{\n    c_int,\n    signal,\n};", 'unsafe extern "C" {\n    fn signal(number: i32, handler: usize) -> usize;\n}']) assert.deepEqual(unreviewed("b.rs", hidden, undefined), ["b.rs takes signals"], hidden);
  assert.deepEqual(unreviewed("b.rs", "use libc::c_int;\nfn end(pid: c_int) { unsafe { libc::kill(pid, libc::SIGTERM) }; }", undefined), []);
  for (const body of ['{ log::warn!["hangup"] }', "{ (tell)(); }", "{ QUEUE.store(1); }"]) assert.deepEqual(unreviewed("a.rs", source(body), reviewed), ["a.rs: on"], body);
  assert.deepEqual(unreviewed("a.rs", source("{}", "mod b { fn on() {} }"), reviewed), ["a.rs: on"], "two functions of one name");
  for (const more of ["libc::signal(2, b::other as libc::sighandler_t);", "libc::sigaction { sa_sigaction: b::other as usize };", "use libc::signal as install;"]) assert.deepEqual(unreviewed("a.rs", source("{}", more), reviewed), [`a.rs: ${more}`], more);
  assert.deepEqual(unreviewed("a.rs", source("{}", "use libc::{\n    c_int,\n    signal,\n};"), reviewed), ["a.rs: use libc::{"]);
  assert.deepEqual(unreviewed("a.rs", source("{}", install), reviewed), ["a.rs: a line was repeated"]);

  const found = rust("crates").flatMap((path) => unreviewed(path, read(path)));
  assert.deepEqual(found, [], "a handler may call only async-signal-safe functions (man sigaction): wake a thread or a dispatch source and do the work there, then update REVIEWED");
  for (const path of Object.keys(REVIEWED)) assert.match(production(read(path)), TAKES_SIGNALS, `${path} no longer takes signals: remove it from REVIEWED`);
});

test("on the Mac a hangup quits Ardia through a dispatch source, and its handler waits for that source (#16164)", () => {
  const boot = production(read("crates/app/src/boot/macos.rs"));
  const tick = functionBody(boot, "tick");
  const takeover = "crate::platform::hangup::quit_on_every_hangup();";
  const afterStart = /if !started \{[^{}]*\breturn;\s*\}[\s\S]*self\.booted\.store\(true, Ordering::Release\);\s*crate::platform::hangup::quit_on_every_hangup\(\);/;
  assert.match(tick, afterStart, "Chromium installs its handler while it starts, so ours has to come after");
  const without = tick.replace(takeover, "");
  for (const early of [`${takeover} if !started {`, `if !started { ${takeover}`]) assert.doesNotMatch(without.replace("if !started {", early), afterStart, early);
  assert.doesNotMatch(tick.replace("return;\n        }\n        crate::telemetry_events", "}\n        crate::telemetry_events"), afterStart, "a guard that doesn't return");
  assert.equal(rust(app).flatMap((path) => production(read(path)).match(/(?<!fn )\bquit_on_every_hangup\b/g) ?? []).length, 1, "and nowhere else");
  const take = functionBody(production(read(HANGUP)), "take_hangups");
  const installsWhenRegistered = (code) => {
    const registered = functionBody(code.replace("let registered = RcBlock::new(move ||", "fn registered()"), "registered") ?? "";
    return /libc::sigaction\(libc::SIGHUP, &ours,/.test(registered) && code.match(/\blibc::sigaction\(/g).length === 1;
  };
  assert.ok(installsWhenRegistered(take), "a hangup between the handler and the source would be lost");
  assert.ok(!installsWhenRegistered(take.replace("let registered = RcBlock::new(move || {", "let registered = RcBlock::new(move || {});\n    let other = RcBlock::new(move || {")), "installed by another closure");
  assert.match(take, /set_registration_handler_with_block\(RcBlock::as_ptr\(&registered\)\)/);
});
