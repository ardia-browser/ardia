import assert from "node:assert/strict";
import { spawnSync, spawn } from "node:child_process";
import { writeFileSync, readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { testFolder } from "../lib/test-folder.mjs";

const script = join(dirname(fileURLToPath(import.meta.url)), "shipped-engine.py");
const dir = testFolder("shipped-engine-");
const plist = (version) =>
  `<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>${version}</string></dict></plist>`;
const FRAMEWORK = "Ardia.app/Contents/Frameworks/Chromium Framework.framework/Versions/C/Resources/Info.plist";

function zip(name, files) {
  const out = join(dir, name);
  const made = python(`
import json, sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED) as z:
    for path, body in json.load(open(sys.argv[2])).items():
        z.writestr(path, body)
`, out, file(`${name}.json`, JSON.stringify(files)));
  assert.equal(made.status, 0, made.stderr);
  return out;
}

const VERSION = "158.0.8127.88";
const good = (name, files = {}) => zip(name, { [FRAMEWORK]: plist(VERSION), ...files });
const file = (name, content) => {
  const path = join(dir, name);
  writeFileSync(path, content);
  return path;
};

function forged(name, write, files) {
  const bytes = readFileSync(good(`unforged-${name}`, files));
  write(bytes, bytes.lastIndexOf(Buffer.from("PK\x05\x06", "latin1")));
  return file(name, bytes);
}

const python = (source, ...args) => spawnSync("python3", ["-I", "-c", source, ...args], { encoding: "utf8" });
const run = (...args) => spawnSync("python3", ["-I", script, ...args], { encoding: "utf8" });
const refused = (result, pattern) => {
  assert.equal(result.status, 2, `${result.stdout}${result.stderr}`);
  assert.match(result.stderr, pattern);
  assert.doesNotMatch(result.stderr, /Traceback/);
};

const printed = (result, value) => {
  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.stdout.trim(), value);
};

async function served(name, handler) {
  const server = spawn("python3", ["-I", "-u", "-c", `
import http.server, re, sys
body = open(sys.argv[1], "rb").read()
class Handler(http.server.BaseHTTPRequestHandler):
${handler}
    def log_message(self, *a):
        pass
s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
print(s.server_port, flush=True)
s.serve_forever()
`, good(name)]);
  try {
    const port = await new Promise((resolve, reject) => {
      let stderr = "";
      server.stderr.on("data", (d) => (stderr += d));
      server.stdout.once("data", (d) => resolve(String(d).trim()));
      server.once("close", (code) => reject(new Error(`the test server exited (${code}) before it listened: ${stderr}`)));
    });
    return run("--zip", `http://127.0.0.1:${port}/${name}`);
  } finally {
    server.kill();
  }
}

for (const [title, app] of [
  ["a release zip gives the Chromium version its framework shipped", "Ardia.app"],
  ["a zip that holds Netnyahoo.app, as 0.2.49 and earlier do, is read the same way", "Netnyahoo.app"],
]) {
  test(title, () => {
    printed(run("--zip", zip(`good-${app}.zip`, { [`${app}/Contents/Info.plist`]: "x", [FRAMEWORK.replace("Ardia.app", app)]: plist(VERSION) })), VERSION);
  });
}

test("--app-kind reads which Mac app a release zip holds from its Info.plist alone", () => {
  const info = (extra) => `<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.ardia.browser</string>${extra}</dict></plist>`;
  printed(run("--app-kind", good("kind-gpui.zip", { "Ardia.app/Contents/Info.plist": info("<key>ArdiaMacApp</key><string>gpui</string>") })), "gpui");
  printed(run("--app-kind", zip("kind-rn.zip", { "Netnyahoo.app/Contents/Info.plist": info(""), "Netnyahoo.app/Contents/Resources/main.jsbundle": "x" })), "react-native");
  refused(run("--app-kind", zip("kind-none.zip", { "a.txt": "a" })), /holds 0 apps' Info\.plist, not one/);
  refused(run("--app-kind", zip("kind-two.zip", { "A.app/Contents/Info.plist": info(""), "B.app/Contents/Info.plist": info("") })), /holds 2 apps' Info\.plist/);
  refused(run("--app-kind", zip("kind-bad.zip", { "Ardia.app/Contents/Info.plist": "not a plist" })), /doesn't parse/);
});

test("a version that isn't a Chromium version is refused", () => {
  refused(run("--zip", zip("odd.zip", { [FRAMEWORK]: plist("158.0") })), /not a Chromium version/);
  refused(run("--zip", zip("text.zip", { [FRAMEWORK]: plist("158.0.8127.88; rm -rf /") })), /not a Chromium version/);
});

test("a zip without the framework, a cut-short zip and a non-zip are refused with a message", () => {
  refused(run("--zip", zip("none.zip", { "a.txt": "a" })), /holds no Chromium Framework/);
  const whole = readFileSync(good("whole.zip"));
  refused(run("--zip", file("cut-short.zip", whole.subarray(0, whole.length - 30))), /end of central directory|cut short|comment length|doesn't fit|runs past/);
  refused(run("--zip", file("junk.zip", Buffer.alloc(4096, 7))), /not a zip/);
});

test("a ZIP64 end record is refused", () => {
  refused(run("--zip", forged("forged64.zip", (bytes, at) => bytes.writeUInt32LE(0xffffffff, at + 16))), /ZIP64/);
});

test("a plist entry that inflates past the cap is refused", () => {
  refused(run("--zip", zip("big.zip", { [FRAMEWORK]: plist(VERSION) + " ".repeat(2 * 1024 * 1024) })), /cap|another size/);
});

test("a server that ignores Range is refused, not read whole", async () => {
  refused(await served("served.zip", `
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)`), /not 206/);
});

const feed = (name, items, prefix = "sparkle") => file(name, `<rss xmlns:${prefix}="http://www.andymatuschak.org/xml-namespaces/sparkle"><channel>${items}</channel></rss>`);
const newest = (path) => python(`
import importlib.util, sys
spec = importlib.util.spec_from_file_location("shipped", sys.argv[1])
shipped = importlib.util.module_from_spec(spec)
spec.loader.exec_module(shipped)
print(shipped.newest_release(sys.argv[2], ""))
`, script, path);

test("an appcast whose only release is excluded has no answer, and a missing feed or a page that isn't one is a message", () => {
  const only = feed("feed.xml", `<item><sparkle:version>140</sparkle:version><sparkle:shortVersionString>0.2.49-nightly.1</sparkle:shortVersionString><enclosure url="https://example.invalid/a.zip"/></item>`);
  assert.equal(run(only, "--exclude", "0.2.49-nightly.1").status, 1);
  refused(run(join(dir, "missing.xml")), /couldn't read it/);
  refused(run(file("html.xml", "<html><body>sign in</body></html>")), /not <rss>/);
});

test("the newest item's own zip is chosen even when it lists its deltas first", () => {
  printed(newest(feed("deltas-first.xml", `<item><sparkle:version>141</sparkle:version><sparkle:shortVersionString>0.2.49</sparkle:shortVersionString>
<sparkle:deltas><enclosure url="https://example.invalid/Ardia141-140.delta" sparkle:deltaFrom="140"/></sparkle:deltas>
<enclosure url="https://example.invalid/Ardia-0.2.49.zip" length="1"/></item>`)), "(141, '0.2.49', 'https://example.invalid/Ardia-0.2.49.zip')");
});

test("the feed is read by Sparkle's namespace, whatever prefix it is bound to", () => {
  printed(newest(feed("prefixed.xml", `
<item><sp:version>140</sp:version><sp:shortVersionString>0.2.48</sp:shortVersionString><enclosure url="https://example.invalid/old.zip"/></item>
<item><sp:version>141</sp:version><sp:shortVersionString>0.2.49</sp:shortVersionString><enclosure url="https://example.invalid/new.zip"/></item>
`, "sp")), "(141, '0.2.49', 'https://example.invalid/new.zip')");
});

for (const [what, body] of [
  ["that isn't well-formed XML", `<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>158`],
  ["with a date that doesn't parse", `<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Built</key><date>not a date</date><key>CFBundleShortVersionString</key><string>${VERSION}</string></dict></plist>`],
  ["with a number that doesn't parse", `<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>N</key><integer>twelve</integer></dict></plist>`],
]) {
  test(`a framework plist ${what} is refused with a message, not a traceback`, () => {
    refused(run("--zip", zip("bad-plist.zip", { [FRAMEWORK]: body })), /doesn't parse/);
  });
}

test("an entry count in the end record that the directory doesn't hold is refused before the plist is read", () => {
  const path = forged("count-forged.zip", (bytes, at) => {
    bytes.writeUInt16LE(3, at + 8);
    bytes.writeUInt16LE(3, at + 10);
  }, { "Ardia.app/Contents/Info.plist": "x" });
  refused(run("--zip", path), /holds 2 entries, its end record says 3/);
});

test("a range answer cut short mid-chunk is refused with a message", async () => {
  refused(await served("chunked.zip", `
    protocol_version = "HTTP/1.1"
    def do_GET(self):
        start, end = map(int, re.match(r"bytes=(\\d+)-(\\d+)", self.headers["Range"]).groups())
        part = body[start:end + 1]
        self.send_response(206)
        self.send_header("Content-Range", f"bytes {start}-{end}/{len(body)}")
        self.send_header("Transfer-Encoding", "chunked")
        self.send_header("Connection", "close")
        self.end_headers()
        if start == 0 and end == 0:
            self.wfile.write(b"%x\\r\\n" % len(part) + part + b"\\r\\n0\\r\\n\\r\\n")
        else:
            self.wfile.write(b"%x\\r\\n" % (len(part) + 100) + part)
        self.wfile.flush()
        self.close_connection = True`), /cut its answer short/);
});
