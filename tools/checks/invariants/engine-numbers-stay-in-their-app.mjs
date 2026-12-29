import assert from "node:assert/strict";
import { test } from "node:test";
import { maskLiterals, production, read, rust } from "../../../scripts/lib/gpui-source.mjs";

const OWNER = "AppCoordinator";
const KEYED = /\b(?:Hash|BTree)(?:Map|Set)<\s*(?:\w+::)*Engine(?:Tab|Window)Id\b/;
const STRUCT = /\bstruct\s+(\w+)[^;{]*\{([^}]*)\}/g;
const SHARED = /\bstatic\s+(\w+)\s*:\s*([^=;]*\b(?:Mutex|RwLock)<[^=;]*)=/g;

const keepers = (source) => [...source.matchAll(STRUCT)].filter(([, name, fields]) => name !== OWNER && KEYED.test(fields)).map(([, name]) => name);
const shared = (source, names) => [...source.matchAll(SHARED)]
  .filter(([, , type]) => KEYED.test(type) || names.some((name) => new RegExp(`\\b${name}\\b`).test(type)))
  .map(([, name]) => name);

test("what an app keeps by its engine's page or window number is its own, never the whole process's (#19352)", () => {
  const holds = "struct Holds {\n    frames: HashMap<EngineTabId, u8>,\n}\n";
  assert.deepEqual(keepers(holds), ["Holds"]);
  assert.deepEqual(shared("static HOLDS: LazyLock<Mutex<Holds>> = NEW;", ["Holds"]), ["HOLDS"]);
  assert.deepEqual(shared("static SEEN: parking_lot::RwLock<HashSet<EngineWindowId>> = NEW;", []), ["SEEN"]);
  assert.deepEqual(shared("static PARKED: RefCell<HashMap<EngineTabId, u8>> = NEW;", []), [], "a thread's own copy is fine");
  assert.deepEqual(keepers(`struct ${OWNER} {\n    holds: HashMap<EngineTabId, u8>,\n}`), [], "the app is where they belong");
  assert.deepEqual(keepers("struct Job {\n    tab: EngineTabId,\n}"), [], "one number that travels with its job is fine");
  assert.deepEqual(shared("static NAMES: Mutex<HashSet<String>> = NEW;", ["Holds"]), []);
  const files = rust("crates/app/src").map((path) => [path, maskLiterals(production(read(path)))]);
  const names = files.flatMap(([, source]) => keepers(source));
  assert.ok(names.includes("PointerHolds"), "the structs that keep these numbers are found");
  const found = files.flatMap(([path, source]) => shared(source, names).map((name) => `${path}: ${name}`));
  assert.deepEqual(found, [], "every engine counts from 1, so two apps in one process, as in tests, change each other's: keep it on AppCoordinator");
});
