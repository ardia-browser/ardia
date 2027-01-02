import assert from "node:assert/strict";
import { test } from "node:test";
import { app, production, read, rust, rustFns } from "../../../scripts/lib/gpui-source.mjs";

const SOCKET = `${app}/ipc/unix`;
const REASON = /\brefusal_line\(|\.line\(\)/;
const TOLD = /\bturned_away::tell\(\s*&?\w+,\s*&(?:[\w:]*refusal_line\([\w:]+\)|\w+\.line\(\)),?\s*\);/g;

const problems = (code) =>
  rustFns(production(code)).flatMap(({ name, body }) => {
    const told = body.match(TOLD) ?? [];
    return [
      ...(REASON.test(body.replace(TOLD, "")) ? [`${name} writes a refusal without turned_away::tell`] : []),
      ...(told.length > 0 && !/\bturned_away::wait_until_left\(/.test(body) ? [`${name} closes before the program could read why`] : []),
    ];
  });

test("a program the control socket refuses can read why on macOS and Linux (#13777)", () => {
  const files = rust(SOCKET);
  const tellers = files.flatMap((path) => rustFns(production(read(path))).filter(({ body }) => body.match(TOLD)).map(({ name }) => name));
  assert.deepEqual(tellers.sort(), ["admit_peer", "turn_away"]);
  assert.deepEqual(files.flatMap((path) => problems(read(path)).map((problem) => `${path}: ${problem}`)), []);
  const tell = rustFns(production(read(`${SOCKET}/turned_away.rs`))).find(({ name }) => name === "tell");
  assert.match(tell.body, /\.shutdown\(Shutdown::Write\)/, "only Ardia's sending side closes");
});

test("the refusal check sees a reason that is written and closed at once", () => {
  const good = "fn admit() {\n    turned_away::tell(&stream, &refused.line());\n    turned_away::wait_until_left(&stream, LIMIT);\n}\n";
  assert.deepEqual(problems(good), []);
  assert.equal(problems(good.replace(/ {4}turned_away::wait.*\n/, "")).length, 1);
  assert.equal(problems('fn admit() {\n    let _ = writeln!(stream, "{}", refused.line());\n}\n').length, 1);
  assert.equal(problems('fn admit() {\n    let _ = writeln!(stream, "{}", refusal_line(Outcome::Full));\n}\n').length, 1);
});
