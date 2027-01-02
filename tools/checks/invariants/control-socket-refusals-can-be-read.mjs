import assert from "node:assert/strict";
import { test } from "node:test";
import { app, production, read, rust, rustFns } from "../../../scripts/lib/gpui-source.mjs";

const SOCKET = `${app}/ipc/unix`;
const REASON = /\brefusal_line\(|\.line\(\)/;
const TOLD = /\bturned_away::tell\(\s*\w+,\s*&(?:[\w:]*refusal_line\([\w:]+\)|\w+\.line\(\)),?\s*\)/g;
const DROPPED = /[;{}]\s*(?:let _\w* = )?turned_away::tell\(/;

const problems = (code) =>
  rustFns(production(code)).flatMap(({ name, body }) => [
    ...(REASON.test(body.replace(TOLD, "")) ? [`${name} writes a refusal without turned_away::tell`] : []),
    ...(DROPPED.test(body) ? [`${name} closes before the program could read why`] : []),
  ]);

test("a program the control socket refuses can read why on macOS and Linux (#13777)", () => {
  const files = rust(SOCKET);
  const waiting = files.flatMap((path) => rustFns(production(read(path))).filter(({ body }) => /\.see_out\(/.test(body)).map(({ name }) => name));
  assert.deepEqual(waiting.sort(), ["admit", "turn_away"], "both kinds of refusal wait for the program to leave");
  assert.deepEqual(files.flatMap((path) => problems(read(path)).map((problem) => `${path}: ${problem}`)), []);
  const tell = rustFns(production(read(`${SOCKET}/turned_away.rs`))).find(({ name }) => name === "tell");
  assert.match(tell.body, /\.shutdown\(Shutdown::Write\)/, "only Ardia's sending side closes");
});

test("the refusal check sees a reason that is written and closed at once", () => {
  const good = "fn admit() {\n    let told = turned_away::tell(stream, &refused.line());\n    told.see_out(place, stop, streams);\n}\n";
  assert.deepEqual(problems(good), []);
  assert.equal(problems(good.replace("let told = ", "")).length, 1);
  assert.equal(problems(good.replace("let told", "let _")).length, 1);
  assert.equal(problems('fn admit() {\n    let _ = writeln!(stream, "{}", refused.line());\n}\n').length, 1);
  assert.equal(problems('fn admit() {\n    let _ = writeln!(stream, "{}", refusal_line(Outcome::Full));\n}\n').length, 1);
});
