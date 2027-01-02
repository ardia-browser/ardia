import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

function specificSitesConfigureProblems(engineCc, linuxCc, rustSource, specSource) {
  const problems = [];
  const engineStart = engineCc.indexOf("AC_PROFILE_CALL(ac_extensions_configure)");
  const engineBody = engineStart >= 0 ? engineCc.slice(engineStart) : "";
  if (!engineBody.includes('"grantSite"') || !engineBody.includes('"revokeSite"')) {
    problems.push("ac_extensions_configure must handle grantSite and revokeSite");
  }
  const linuxStart = linuxCc.indexOf("Configuration(");
  const linuxBody = linuxStart >= 0 ? linuxCc.slice(linuxStart, linuxStart + 1200) : "";
  for (const key of ['"specificSites"', '"grantSite"', '"revokeSite"']) {
    if (!linuxBody.includes(key)) {
      problems.push(`ac_linux_extensions Configuration must accept ${key}`);
    }
  }
  const code = production(rustSource);
  const configureBody = functionBody(code, "configure") ?? "";
  if (!configureBody) {
    problems.push("missing fn configure");
  } else {
    if (/SPECIFIC_SITES_REFUSED|changing to specific sites needs engine support|if\s+access\s*==\s*"specificSites"\s*\{\s*return\s+Err\(refused\(/.test(configureBody)) {
      problems.push("configure() must not blanket-refuse specificSites");
    }
    for (const token of ['"grantSite"', '"revokeSite"', "extension_site_arg("]) {
      if (!configureBody.includes(token)) {
        problems.push(`configure() must include ${token}`);
      }
    }
  }
  const paramsBody = functionBody(code, "configure_params") ?? "";
  if (!paramsBody) {
    problems.push("missing fn configure_params");
  } else {
    if (/specificSites is refused/.test(paramsBody)) {
      problems.push("configure_params() must not claim specificSites is refused");
    }
    for (const key of ['"grantSite"', '"revokeSite"']) {
      if (!paramsBody.includes(key)) {
        problems.push(`configure_params() must expose ${key}`);
      }
    }
  }
  if (/specificSites is refused|`specificSites` is `refused`|changing to specific sites needs engine support/.test(specSource)) {
    problems.push("spec/control-socket.md must not say specificSites is refused");
  }
  if (!specSource.includes("grantSite") || !specSource.includes("revokeSite")) {
    problems.push("spec/control-socket.md must document grantSite and revokeSite");
  }
  return problems;
}

test("control_ops extensions specificSites invariant catches stale refusals, missing validation, commented code, and stale spec", () => {
  const engineOk = 'AC_PROFILE_CALL(ac_extensions_configure) { options.FindString("grantSite"); options.FindString("revokeSite"); }';
  const linuxOk = 'std::optional<base::DictValue> Configuration(const base::DictValue& input) { return "specificSites" && "grantSite" && "revokeSite"; }';
  const rustOk = `
fn configure(c: &AppCoordinator, connection: u64, p: Value, done: Done) {
    let grant = sites::extension_site_arg("a", "grantSite");
    let revoke = sites::extension_site_arg("b", "revokeSite");
    let _ = (grant, revoke, "grantSite", "revokeSite");
}
fn configure_params() -> Value {
    json!({ "properties": { "grantSite": {}, "revokeSite": {}, "siteAccess": {} } })
}
`;
  const specOk = "extensions.configure supports grantSite and revokeSite with specificSites.";
  const lineComment = "/" + "/";
  const refusedRust = rustOk.replace('let _ = (grant, revoke, "grantSite", "revokeSite");', 'if access == "specificSites" { return Err(refused(SPECIFIC_SITES_REFUSED)); }');
  const noParamsRust = rustOk.replace('"grantSite": {}, "revokeSite": {}, ', "");
  const noValidationRust = rustOk.replaceAll("extension_site_arg(", "unchecked(");
  const commentedRust = `
fn configure(c: &AppCoordinator, connection: u64, p: Value, done: Done) {
    let grant = sites::extension_site_arg("a", field);
    let revoke = sites::extension_site_arg("b", "revokeSite");
    ${lineComment} "grantSite"
    let _ = (grant, revoke, "revokeSite");
}
fn configure_params() -> Value {
    json!({ "properties": { "grantSite": {}, "revokeSite": {}, "siteAccess": {} } })
}
`;
  const staleSpec = "extensions.configure: specificSites is refused (changing to specific sites needs engine support); revokeSite.";

  assert.deepEqual(specificSitesConfigureProblems(engineOk, linuxOk, rustOk, specOk), []);
  assert.ok(specificSitesConfigureProblems(engineOk, linuxOk, refusedRust, specOk).includes("configure() must not blanket-refuse specificSites"));
  assert.ok(specificSitesConfigureProblems(engineOk, linuxOk, noParamsRust, specOk).includes('configure_params() must expose "grantSite"'));
  assert.ok(specificSitesConfigureProblems(engineOk, linuxOk, noValidationRust, specOk).includes("configure() must include extension_site_arg("));
  assert.ok(specificSitesConfigureProblems(engineOk, linuxOk, commentedRust, specOk).includes('configure() must include "grantSite"'));
  assert.ok(specificSitesConfigureProblems(engineOk, linuxOk, rustOk, staleSpec).includes("spec/control-socket.md must not say specificSites is refused"));
});

test("extensions.configure reconciles specificSites, grantSite, and revokeSite with the engine (#20650)", () => {
  const problems = specificSitesConfigureProblems(
    read("engine/chromium/src/chrome/browser/ardia/ac_extensions.cc"),
    read("engine/linux/src/ardia/linux/ac_linux_extensions.cc"),
    read(`${app}/control_ops/extensions.rs`),
    read("spec/control-socket.md"),
  );
  assert.deepEqual(problems, []);
});
