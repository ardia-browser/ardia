import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

function siteAccessRowProblems(source) {
  const code = production(source);
  const problems = [];
  const rowBody = functionBody(code, "row");
  if (!rowBody) {
    problems.push("missing fn row");
  } else {
    const entry = /"siteAccess"\s*:\s*([^,\n}]+)/.exec(rowBody);
    if (!entry) {
      problems.push('row() must expose "siteAccess"');
    } else if (/^(?:Value::Null|null|json!\(\s*null\s*\))$/.test(entry[1].trim())) {
      problems.push('row() must not hardcode "siteAccess" to null');
    }
  }
  const listBody = functionBody(code, "list");
  if (!listBody || !/\brow\b/.test(listBody)) {
    problems.push("list() must map rows through row()");
  }
  return problems;
}

test("control_ops extensions siteAccess row check rejects missing, hardcoded, commented, and bypassed cases", () => {
  const passingSiteAccess = `
fn row(x: &Value) -> Value {
    json!({
        "id": field("id", json!("")),
        "siteAccess": site_access(x),
        "sites": field("sites", json!([])),
    })
}
fn list(c: &AppCoordinator, _: u64, p: Value, done: Done) {
    later(c, done, async move { Ok(Value::Array(items.iter().map(row).collect())) });
}
`;
  const passingFieldFallback = `
fn row(x: &Value) -> Value {
    json!({
        "id": field("id", json!("")),
        "siteAccess": field("siteAccess", Value::Null),
        "sites": field("sites", json!([])),
    })
}
fn list(c: &AppCoordinator, _: u64, p: Value, done: Done) {
    later(c, done, async move { Ok(Value::Array(items.iter().map(row).collect())) });
}
`;
  const missingInRow = `
fn row(x: &Value) -> Value {
    json!({
        "id": field("id", json!("")),
        "sites": field("sites", json!([])),
    })
}
fn list(c: &AppCoordinator, _: u64, p: Value, done: Done) {
    later(c, done, async move { Ok(Value::Array(items.iter().map(row).collect())) });
}
fn configure() {
    let _ = json!({ "siteAccess": "ON_CLICK" });
}
#[cfg(test)]
mod tests {
    fn t() { let _ = json!({ "siteAccess": "ON_ALL_SITES" }); }
}
`;
  const hardcodedValueNull = `
fn row(x: &Value) -> Value {
    json!({
        "id": field("id", json!("")),
        "siteAccess": Value::Null,
        "sites": field("sites", json!([])),
    })
}
fn list(c: &AppCoordinator, _: u64, p: Value, done: Done) {
    later(c, done, async move { Ok(Value::Array(items.iter().map(row).collect())) });
}
`;
  const hardcodedNull = `
fn row(x: &Value) -> Value {
    json!({
        "id": field("id", json!("")),
        "siteAccess": null,
        "sites": field("sites", json!([])),
    })
}
fn list(c: &AppCoordinator, _: u64, p: Value, done: Done) {
    later(c, done, async move { Ok(Value::Array(items.iter().map(row).collect())) });
}
`;
  const lineComment = "/" + "/";
  const commentedOut = `
fn row(x: &Value) -> Value {
    json!({
        "id": field("id", json!("")),
        ${lineComment} "siteAccess": site_access(x),
        "sites": field("sites", json!([])),
    })
}
fn list(c: &AppCoordinator, _: u64, p: Value, done: Done) {
    later(c, done, async move { Ok(Value::Array(items.iter().map(row).collect())) });
}
`;
  const listBypassesRow = `
fn row(x: &Value) -> Value {
    json!({
        "id": field("id", json!("")),
        "siteAccess": site_access(x),
        "sites": field("sites", json!([])),
    })
}
fn list(c: &AppCoordinator, _: u64, p: Value, done: Done) {
    later(c, done, async move { Ok(Value::Array(items)) });
}
`;

  assert.deepEqual(siteAccessRowProblems(passingSiteAccess), []);
  assert.deepEqual(siteAccessRowProblems(passingFieldFallback), []);
  assert.deepEqual(siteAccessRowProblems(missingInRow), ['row() must expose "siteAccess"']);
  assert.deepEqual(siteAccessRowProblems(hardcodedValueNull), ['row() must not hardcode "siteAccess" to null']);
  assert.deepEqual(siteAccessRowProblems(hardcodedNull), ['row() must not hardcode "siteAccess" to null']);
  assert.deepEqual(siteAccessRowProblems(commentedOut), ['row() must expose "siteAccess"']);
  assert.deepEqual(siteAccessRowProblems(listBypassesRow), ["list() must map rows through row()"]);
});

test("extensions.list row() exposes siteAccess from the engine row (#20652)", () => {
  const source = read(`${app}/control_ops/extensions.rs`);
  assert.deepEqual(siteAccessRowProblems(source), []);
});
