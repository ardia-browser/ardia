import assert from "node:assert/strict";
import { appendFileSync, chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { POSITION, answerOf, judge, parseArgs, runCheck } from "./location-check.mjs";

const HEARD = [["GetClient", null], ["DesktopId", "ardia"], ["RequestedAccuracyLevel", 4], ["Start", null], ["RequestedAccuracyLevel", 8]].map(([call, value]) => ({ call, value }));

function fakeApp({ installsProvider, ignoresBlock }) {
  return `#!/usr/bin/env node
import { appendFileSync } from "node:fs";
import net from "node:net";
import { join } from "node:path";

const rules = {};
const tabs = [];
const answer = ({ method, params }) => {
  if (method === "hello") return { app: "Ardia", version: "0.2.53", protocol: 4 };
  if (method === "status") return { started: true, windows: 1 };
  if (method === "sites.set") return (rules[params.origin] = params.value) && {};
  if (method === "list_tabs") return tabs;
  if (method === "quit") return { quitting: true };
  const allowed = ${ignoresBlock} || rules[new URL(params.url).origin] === "allow";
  const found = allowed && ${installsProvider};
  if (found) appendFileSync(process.env.DBUS_SYSTEM_BUS_ADDRESS, ${JSON.stringify(HEARD.map((call) => JSON.stringify(call)).join("\n") + "\n")});
  const result = found ? ${JSON.stringify(POSITION)} : allowed ? "error 2" : "error 1";
  tabs.push({ id: "tab-" + tabs.length, title: "location: " + result + " then " + result });
  return { tab: tabs.at(-1).id };
};
const server = net.createServer((socket) => {
  let rest = "";
  socket.setEncoding("utf8").on("data", (chunk) => {
    const lines = (rest + chunk).split("\\n");
    rest = lines.pop();
    for (const request of lines.map((line) => JSON.parse(line))) {
      socket.write(JSON.stringify({ id: request.id, result: answer(request) }) + "\\n");
      if (request.method === "quit") socket.end(() => server.close(() => process.exit(0)));
    }
  });
});
server.listen(join(process.env.ARDIA_DATA_DIR, "ArdiaControl.sock"));
`;
}

function check(t, behaviour, flags = []) {
  const dir = mkdtempSync(join(tmpdir(), "location-check-test-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const runtime = join(dir, "app/lib/ardia");
  mkdirSync(runtime, { recursive: true });
  writeFileSync(join(runtime, "libardia_app.so"), "so");
  writeFileSync(join(runtime, "chrome"), fakeApp({ installsProvider: true, ignoresBlock: false, ...behaviour }));
  chmodSync(join(runtime, "chrome"), 0o755);
  const heard = join(dir, "heard");
  appendFileSync(heard, "");
  let stopped = false;
  const geoclue = async () => ({
    address: heard,
    get calls() {
      return readFileSync(heard, "utf8").split("\n").filter(Boolean).map((line) => JSON.parse(line));
    },
    stop: () => (stopped = true),
  });
  const out = join(dir, "out");
  const run = runCheck(parseArgs(["--app", join(dir, "app"), "--out", out, "--no-xvfb", ...flags]), { geoclue });
  return { run, report: () => readFileSync(join(out, "location-check.md"), "utf8"), stopped: () => stopped, out };
}

test("the arguments name one package and a report folder", () => {
  const parsed = parseArgs(["--package", "/tmp/a.tar.xz", "--out", "/tmp/out", "--allow-old-engine"]);
  assert.deepEqual([parsed.pkg, parsed.out, parsed.allowOldEngine, parsed.noXvfb], ["/tmp/a.tar.xz", "/tmp/out", true, false]);
  assert.throws(() => parseArgs(["--out", "/tmp/out"]), /exactly one of --app and --package/);
  assert.throws(() => parseArgs(["--app", "/tmp/a"]), /--out is required/);
  assert.throws(() => parseArgs(["--app", "--out"]), /--app needs a value/);
  assert.throws(() => parseArgs(["--app", "/tmp/a", "--nope"]), /unknown argument --nope/);
});

test("a page's title holds both answers once both requests ended", () => {
  assert.equal(answerOf("location: waiting"), null);
  assert.equal(answerOf(undefined), null);
  assert.deepEqual(answerOf(`location: ${POSITION} then error 3`), [POSITION, "error 3"]);
});

test("each way GeoClue can be asked wrongly is a problem of its own", () => {
  const right = { allowed: [POSITION, POSITION], blocked: ["error 1", "error 1"], calls: HEARD };
  assert.deepEqual(judge(right), { refused: [], problems: [] });
  assert.match(judge({ ...right, blocked: [POSITION, POSITION] }).refused[0], /not a refusal/);
  assert.match(judge({ ...right, calls: [...HEARD, HEARD[0]] }).problems[0], /2 times, not once/);
  assert.match(judge({ ...right, calls: HEARD.filter(({ call }) => call !== "DesktopId") }).problems[0], /desktop id/);
  assert.match(judge({ ...right, calls: HEARD.slice(0, 4) }).problems[0], /accuracy levels/);
});

test("an app that asks GeoClue passes and leaves its report", async (t) => {
  const { run, report, stopped, out } = check(t);
  await run;
  assert.match(report(), /PASS {2}a blocked site was refused.*\nPASS {2}an allowed site got 48\.8584,2\.2945 from GeoClue/);
  assert.equal(JSON.parse(readFileSync(join(out, "results.json"), "utf8")).calls.length, HEARD.length);
  assert.ok(stopped() && existsSync(join(out, "location.stdout.log")));
});

test("an app that never installs the provider fails, or is a known gap with an older engine (#12417)", async (t) => {
  const strict = check(t, { installsProvider: false });
  await assert.rejects(strict.run, /the allowed page got error 2 then error 2, .*asked for a client 0 times/);
  assert.match(strict.report(), /^FAIL/m);
  const old = check(t, { installsProvider: false }, ["--allow-old-engine"]);
  await old.run;
  assert.match(old.report(), /^GAP .*built before #12417/m);
});

test("a blocked site that gets a position fails with any engine", async (t) => {
  await assert.rejects(check(t, { ignoresBlock: true }, ["--allow-old-engine"]).run, /not a refusal; GeoClue heard of the blocked page's request/);
});
