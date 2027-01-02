import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { app, functionBody, production, read, root } from "../../../scripts/lib/gpui-source.mjs";

function reloadPostStateProblems(extensionsSource, reloadSource, specSource) {
  const problems = [];
  const extensionsCode = production(extensionsSource);
  const reloadBody = functionBody(extensionsCode, "reload") ?? "";
  if (!reloadBody) {
    problems.push("missing fn reload");
  } else {
    if (/Ok\(\s*json!\(\s*\{\s*"ok"\s*:\s*true\s*\}\s*\)\s*\)/.test(reloadBody)) {
      problems.push('reload() must not return bare Ok(json!({ "ok": true }))');
    }
    if (!reloadBody.includes("reload::execute(") && (!reloadBody.includes("fresh(") && !reloadBody.includes("extension_of("))) {
      problems.push("reload() must delegate to reload::execute() or read post-reload state");
    }
  }
  if (/"extensions\.reload"[^;]*?"\{ok\}"/.test(extensionsCode)) {
    problems.push('METHODS must not declare "extensions.reload" with bare "{ok}"');
  }
  const helperCode = production(reloadSource);
  const executeBody = functionBody(helperCode, "execute") ?? "";
  if (!executeBody) {
    problems.push("missing fn execute in extensions/reload.rs");
  } else {
    for (const token of ["extension_of(", ".reload(", "fresh(", "verify_post_reload("]) {
      if (!executeBody.includes(token)) {
        problems.push(`reload::execute() must include ${token}`);
      }
    }
  }
  const verifyBody = functionBody(helperCode, "verify_post_reload") ?? "";
  if (!verifyBody) {
    problems.push("missing fn verify_post_reload in extensions/reload.rs");
  } else {
    for (const token of ["extension_enabled(", "didnt(", "blockedByPolicy", '"ok": true', '"enabled"', '"state"']) {
      if (!verifyBody.includes(token)) {
        problems.push(`verify_post_reload() must include ${token}`);
      }
    }
    if (!/\bNone\b|\blet Some\(\s*after\s*\)\s*=\s*after\s+else\b/.test(verifyBody)) {
      problems.push("verify_post_reload() must handle missing post-reload row");
    }
    if (!verifyBody.includes("ExtensionInstallSource::Unpacked") && !verifyBody.includes("is_unpacked(")) {
      problems.push("verify_post_reload() must distinguish unpacked extensions");
    }
  }
  if (!specSource.includes("extensions.reload") || !/Developer Mode/i.test(specSource) || !/enabled.*state|state.*enabled/i.test(specSource)) {
    problems.push("spec/control-socket.md must document extensions.reload post-reload state verification and Developer Mode");
  }
  return problems;
}

test("control_ops extensions.reload post-state invariant rejects bare ok, missing readback, commented checks, and stale spec", () => {
  const extensionsOk = `
fn reload(c: &AppCoordinator, connection: u64, p: Value, done: Done) {
    let t = or_done!(engine_target(c, &p), done);
    later(c, done, reload::execute(t, c.weak(), connection, p["id"].clone()));
}
pub const METHODS: &[SocketMethod] = &[
    method! {
        "extensions.reload", true, Later(reload), "{ok, id, name, enabled, state}",
        "Reload an extension and verify its post-reload state",
        extension_params()
    },
];
`;
  const reloadOk = `
pub(super) fn verify_post_reload(before: &Value, after: Option<&Value>) -> Result<Value, ControlError> {
    let was_enabled = extension_enabled(before);
    let Some(after) = after else {
        return Err(didnt("missing"));
    };
    let now_enabled = extension_enabled(after);
    if was_enabled && !now_enabled {
        if flag(after, "blockedByPolicy") {
            return Err(didnt("policy"));
        }
        if is_unpacked(before, after) {
            return Err(didnt("unpacked"));
        }
        return Err(didnt("disabled"));
    }
    Ok(json!({ "ok": true, "id": after["id"], "name": name_of(after), "enabled": now_enabled, "state": "ENABLED" }))
}
pub(super) async fn execute(t: EngineTarget, weak: Weak<AppCoordinator>, connection: u64, id_param: Value) -> Result<Value, ControlError> {
    let before = extension_of(&t, &id_param).await?;
    Services::new(t.engine.as_ref(), &t.dir).extensions().reload(&id).await?;
    let list = fresh(t.engine.clone(), t.dir.clone()).await?;
    verify_post_reload(&before, list.first())
}
`;
  const specOk = "extensions.reload checks enabled and state after reload and fails when an unpacked extension ends up disabled (Developer Mode may be off).";
  const lineComment = "/" + "/";
  const bareOkExtensions = `
fn reload(c: &AppCoordinator, connection: u64, p: Value, done: Done) {
    later(c, done, async move { Ok(json!({ "ok": true })) });
}
pub const METHODS: &[SocketMethod] = &[
    method! {
        "extensions.reload", true, Later(reload), "{ok}",
        "Reload an extension",
        extension_params()
    },
];
`;
  const noReadbackReload = reloadOk.replace("let list = fresh(t.engine.clone(), t.dir.clone()).await?;", "let list: Vec<Value> = Vec::new();");
  const noPolicyVerify = reloadOk.replace('flag(after, "blockedByPolicy")', "false");
  const noMissingCheck = reloadOk.replace("let Some(after) = after else {", "let after = after.unwrap(); if false {");
  const commentedReload = `
pub(super) fn verify_post_reload(before: &Value, after: Option<&Value>) -> Result<Value, ControlError> {
    let was_enabled = extension_enabled(before);
    let Some(after) = after else {
        return Err(didnt("missing"));
    };
    let now_enabled = extension_enabled(after);
    ${lineComment} is_unpacked(before, after) blockedByPolicy
    Ok(json!({ "ok": true, "enabled": now_enabled, "state": "ENABLED" }))
}
pub(super) async fn execute(t: EngineTarget, weak: Weak<AppCoordinator>, connection: u64, id_param: Value) -> Result<Value, ControlError> {
    let before = extension_of(&t, &id_param).await?;
    Services::new(t.engine.as_ref(), &t.dir).extensions().reload(&id).await?;
    ${lineComment} fresh(t.engine.clone(), t.dir.clone()).await?
    verify_post_reload(&before, None)
}
`;
  const staleSpec = "extensions.reload reloads an extension.";

  assert.deepEqual(reloadPostStateProblems(extensionsOk, reloadOk, specOk), []);
  assert.ok(reloadPostStateProblems(bareOkExtensions, reloadOk, specOk).includes('reload() must not return bare Ok(json!({ "ok": true }))'));
  assert.ok(reloadPostStateProblems(bareOkExtensions, reloadOk, specOk).includes('METHODS must not declare "extensions.reload" with bare "{ok}"'));
  assert.ok(reloadPostStateProblems(extensionsOk, noReadbackReload, specOk).includes("reload::execute() must include fresh("));
  assert.ok(reloadPostStateProblems(extensionsOk, noPolicyVerify, specOk).includes("verify_post_reload() must include blockedByPolicy"));
  assert.ok(reloadPostStateProblems(extensionsOk, noMissingCheck, specOk).includes("verify_post_reload() must handle missing post-reload row"));
  assert.ok(reloadPostStateProblems(extensionsOk, commentedReload, specOk).includes("reload::execute() must include fresh("));
  assert.ok(reloadPostStateProblems(extensionsOk, commentedReload, specOk).includes("verify_post_reload() must distinguish unpacked extensions"));
  assert.ok(reloadPostStateProblems(extensionsOk, reloadOk, staleSpec).includes("spec/control-socket.md must document extensions.reload post-reload state verification and Developer Mode"));
});

test("extensions.reload verifies post-reload state (#20651)", () => {
  const reloadPath = `${app}/control_ops/extensions/reload.rs`;
  const reloadSource = existsSync(join(root, reloadPath)) ? read(reloadPath) : "";
  const problems = reloadPostStateProblems(
    read(`${app}/control_ops/extensions.rs`),
    reloadSource,
    read("spec/control-socket.md"),
  );
  assert.deepEqual(problems, []);
});
