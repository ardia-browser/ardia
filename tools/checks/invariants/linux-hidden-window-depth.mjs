import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

test("Linux memory trims reach hidden windows on both display servers without borrowing a busy renderer (#19601)", () => {
  const trim = (file, name = "trim_memory") => {
    const body = functionBody(withoutComments(read(`third_party/gpui/gpui_linux/src/linux/${file}.rs`)), name);
    assert.ok(body, `${file} must forward memory trims`);
    return body;
  };
  assert.match(trim("platform"), /connection\.try_borrow\(\)[\s\S]*connection\.trim_memory\(\)/);
  assert.match(trim("display_connection"), /connection\.trim_memory\(\)/);
  for (const [backend, hides] of [["wayland", "report_visibility"], ["x11", "set_visibility"]]) {
    assert.match(trim(`${backend}/window`, hides), /state\.hidden_trim =\s*crate::linux::trim_after_hiding\(visibility,[\s\S]*\.trim_memory\(\)/);
    assert.match(trim(`${backend}/client`), /try_borrow\(\)[\s\S]*windows\.values\(\)[\s\S]*window\.trim_memory\(\)/);
    assert.match(trim(`${backend}/window`), /try_borrow_mut\(\)[\s\S]*state\.visibility[\s\S]*renderer\.trim_memory\(visibility\)/);
  }
});
