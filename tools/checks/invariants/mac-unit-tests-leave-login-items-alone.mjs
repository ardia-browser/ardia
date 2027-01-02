import assert from "node:assert/strict";
import { test } from "node:test";
import { allFiles, app, functionBody, readCode } from "../../../scripts/lib/gpui-source.mjs";

const PROBE = `${app}/system_probe/macos.rs`;
const stopsInTests = (body) => /^\{?\s*if cfg!\(test\) \{\s*return None;\s*\}/.test(body);

test("Mac unit tests never ask for the real login item, whose one system-wide service answers every test in turn", () => {
  const users = allFiles("crates", (path) => path.endsWith(".rs")).filter((path) => /\bSMAppService\b/.test(readCode(path)));
  assert.deepEqual(users, [PROBE], "reach SMAppService only through main_app_service, which stops in unit tests");
  const code = readCode(PROBE);
  assert.equal(code.match(/\bSMAppService\b/g).length, 1, "main_app_service is the only place that names SMAppService");
  const body = functionBody(code, "main_app_service");
  assert.match(body, /\bSMAppService\b/);
  assert.ok(stopsInTests(body), "main_app_service returns None under cfg!(test) before it looks up SMAppService");
  assert.ok(stopsInTests("{\n    if cfg!(test) {\n        return None;\n    }\n    let class = 1;\n}"));
  assert.ok(!stopsInTests('{\n    let class = AnyClass::get(c"SMAppService")?;\n    if cfg!(test) {\n        return None;\n    }\n}'));
  assert.ok(!stopsInTests("{\n    if cfg!(debug_assertions) {\n        return None;\n    }\n}"));
});
