import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, matches, production, read } from "../../../scripts/lib/gpui-source.mjs";

const SYSTEM = "crates/app/src/native_messaging/system.rs";
const STAMP = "crates/app/src/native_messaging/stamp.rs";

function unwatched(system, stamp) {
  const [fields] = matches(production(system), /\bpub struct Places \{([^}]*)\}/g);
  const dirs = matches(fields ?? "", /\bpub (\w+): PathBuf\b/g);
  const users = {
    discover_hosts: functionBody(production(system), "discover_hosts"),
    capture_source_fingerprint: functionBody(production(stamp), "capture_source_fingerprint"),
    places_digest: functionBody(production(stamp), "places_digest"),
  };
  return {
    dirs,
    missing: dirs.flatMap((dir) =>
      Object.entries(users)
        .filter(([, body]) => !new RegExp(`\\bplaces\\.${dir}\\b`).test(body ?? ""))
        .map(([name]) => `${name} ignores places.${dir}`)),
  };
}

test("every folder native messaging manifests come from is read and watched between launches (#14453)", () => {
  const { dirs, missing } = unwatched(read(SYSTEM), read(STAMP));
  assert.deepEqual(dirs, ["cryptex_dir", "system_dir"]);
  assert.deepEqual(missing, []);
});

test("Apple's host is looked up where macOS ships it before the folder another browser sets up (#14453)", () => {
  const code = production(read(SYSTEM));
  assert.match(code, /MACOS_CRYPTEX_DIR: &str =\s*"\/System\/Cryptexes\/App\/Library\/Google\/Chrome\/NativeMessagingHosts";/);
  assert.match(code, /cryptex_dir: PathBuf::from\(MACOS_CRYPTEX_DIR\)/);
  const [, shipped] = functionBody(code, "discover_hosts").split("for name in &places.system_registered");
  assert.ok(shipped, "discover_hosts no longer walks places.system_registered");
  const order = matches(shipped, /&places\.(\w+_dir)\b/g);
  assert.deepEqual(order, ["cryptex_dir", "system_dir"]);
});

test("a manifest folder the launch check misses is reported", () => {
  const system = "pub struct Places {\n    pub a_dir: PathBuf,\n    pub b_dir: PathBuf,\n}\nfn discover_hosts(places: &Places) {\n    (&places.a_dir, &places.b_dir);\n}\n";
  const stamp = "fn capture_source_fingerprint(places: &Places) {\n    &places.a_dir;\n}\nfn places_digest(places: &Places) {\n    (&places.a_dir, &places.b_dir);\n}\n";
  assert.deepEqual(unwatched(system, stamp).missing, ["capture_source_fingerprint ignores places.b_dir"]);
});
