import assert from "node:assert/strict";
import { test } from "node:test";
import { read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

function extractBody(source, signature) {
  const start = source.indexOf(signature);
  if (start < 0) return null;
  const open = source.indexOf("{", start);
  if (open < 0) return null;
  let depth = 0;
  for (let at = open; at < source.length; at += 1) {
    if (source[at] === "{") depth += 1;
    else if (source[at] === "}" && --depth === 0) return source.slice(open, at + 1);
  }
  return null;
}

function checkTerminatedExtensionEnable(sources) {
  const problems = [];
  const extensionsCode = withoutComments(sources.extensionsCc, "ac_extensions.cc");
  const reloadCode = withoutComments(sources.reloadCc, "ac_extensions_reload.cc");
  const reloadHeader = withoutComments(sources.reloadH, "ac_extensions_reload.h");

  const setEnabled = extractBody(extensionsCode, "AC_PROFILE_CALL(ac_extensions_set_enabled)");
  if (!setEnabled) {
    problems.push("missing AC_PROFILE_CALL(ac_extensions_set_enabled)");
  } else {
    if (/const\s+bool\s+enabled\s*=[^;]*terminated_extensions/.test(setEnabled)) {
      problems.push("ac_extensions_set_enabled counts terminated_extensions as enabled");
    }
    if (!/const\s+bool\s+stopped\s*=\s*registry->terminated_extensions\(\)\.Contains\(id\)\s*;/.test(setEnabled)) {
      problems.push("ac_extensions_set_enabled must read terminated_extensions().Contains(id) into stopped");
    }
    if (!/if\s*\(\s*enable\s*==\s*enabled\s*&&\s*!stopped\s*\)/.test(setEnabled)) {
      problems.push("ac_extensions_set_enabled must not return early for a stopped extension");
    }
    const registryGuard = setEnabled.indexOf("if (!registry)");
    const registryRead = setEnabled.indexOf("registry->enabled_extensions()");
    if (registryGuard < 0 || registryRead < 0 || registryGuard > registryRead) {
      problems.push("ac_extensions_set_enabled must guard null registry before reading it");
    }
    const disableBranch = setEnabled.indexOf("if (!enable)");
    const delegateGuard = setEnabled.indexOf("if (!delegate)");
    const disableCall = setEnabled.indexOf("delegate->DisableExtension(");
    if (disableBranch < 0 || delegateGuard < disableBranch || disableCall < delegateGuard) {
      problems.push("ac_extensions_set_enabled must guard null delegate before DisableExtension");
    }
    const mayModify = setEnabled.indexOf("ardia::UserMayModify(");
    const policyGuard = setEnabled.search(/if\s*\(\s*!policy\s*\|\|\s*policy->MustRemainDisabled\(/);
    const reloadCall = setEnabled.indexOf("ardia::ReloadExtension(profile, extension, base::FilePath(), call.TakeReply())");
    const reloadBranch = setEnabled.search(
      /if\s*\(\s*stopped\s*\)\s*\{\s*return\s+ardia::ReloadExtension\(\s*profile,\s*extension,\s*base::FilePath\(\),\s*call\.TakeReply\(\)\s*\)\s*;/,
    );
    if (reloadBranch < 0 && reloadCall < 0) {
      problems.push("ac_extensions_set_enabled must reload a stopped extension via ardia::ReloadExtension");
    }
    const reloadAt = reloadBranch >= 0 ? reloadBranch : reloadCall;
    if (reloadAt >= 0) {
      if (mayModify < 0 || mayModify > reloadAt) {
        problems.push("ac_extensions_set_enabled must check UserMayModify before ReloadExtension");
      }
      if (disableBranch < 0 || disableBranch > reloadAt) {
        problems.push("ac_extensions_set_enabled must handle !enable before ReloadExtension");
      }
      if (policyGuard < 0 || policyGuard > reloadAt) {
        problems.push("ac_extensions_set_enabled must fail closed on null policy and MustRemainDisabled before ReloadExtension");
      }
    }
  }

  const reloadFn = extractBody(reloadCode, "void ReloadExtension(");
  if (!reloadFn) {
    problems.push("missing ardia::ReloadExtension in ac_extensions_reload.cc");
  } else {
    const profileGuard = reloadFn.indexOf("if (!profile || !extension)");
    const idUse = reloadFn.indexOf("extension->id()");
    if (profileGuard < 0 || idUse < 0 || profileGuard > idUse) {
      problems.push("ReloadExtension must guard !profile || !extension before extension->id()");
    }
    const movedRefusal = reloadFn.indexOf("return reply.Error(kMovedFolder);");
    const quietReload = reloadFn.indexOf("ReloadExtensionWithQuietFailure");
    const postTask = reloadFn.indexOf("PostTaskAndReplyWithResult");
    if (movedRefusal < 0 || quietReload < 0 || postTask < 0 || movedRefusal > quietReload || movedRefusal > postTask) {
      problems.push("ReloadExtension must check kMovedFolder before reloading or posting file tasks");
    }
    const registrarGuard = reloadFn.indexOf("if (!registrar)");
    const quietCall = reloadFn.indexOf("ReloadExtensionWithQuietFailure(id)");
    const okReply = reloadFn.indexOf("return reply.Ok();", quietCall >= 0 ? quietCall : 0);
    if (registrarGuard < 0 || quietReload < 0 || registrarGuard > quietReload) {
      problems.push("ReloadExtension must guard null registrar before ReloadExtensionWithQuietFailure");
    }
    if (quietCall < 0 || okReply < 0 || okReply < quietCall) {
      problems.push("ReloadExtension must return reply.Ok() only after ReloadExtensionWithQuietFailure(id)");
    } else {
      const postReload = reloadFn.slice(quietCall, okReply);
      if (!postReload.includes("ExtensionRegistry::Get(profile)")) {
        problems.push("ReloadExtension must re-read ExtensionRegistry::Get(profile) after ReloadExtensionWithQuietFailure");
      }
      if (!/if\s*\(\s*!registry\s*\|\|\s*registry->terminated_extensions\(\)\.Contains\(id\)\s*\)\s*\{\s*return\s+reply\.Error\(/.test(postReload)) {
        problems.push("ReloadExtension must report an error when the packed reload stays terminated or registry is null");
      }
      if (/\bextension->/.test(postReload)) {
        problems.push("ReloadExtension must not dereference extension after ReloadExtensionWithQuietFailure");
      }
    }
  }

  if (!/void\s+ReloadExtension\s*\(/.test(reloadHeader)) {
    problems.push("ac_extensions_reload.h must declare ReloadExtension");
  }
  if (!sources.buildGn.includes('"ac_extensions_reload.h"')) {
    problems.push("BUILD.gn must list ac_extensions_reload.h");
  }
  const winEntries = sources.acceptedWinSources.split(/\r?\n/).map((line) => line.trim());
  if (!winEntries.includes("ac_extensions_reload.h")) {
    problems.push("accepted-layer-sources.txt must list ac_extensions_reload.h");
  }
  return problems;
}

test("terminated-extension guard accepts valid code and rejects each regression", () => {
  const valid = {
    extensionsCc: `
AC_PROFILE_CALL(ac_extensions_set_enabled) {
  Profile* profile = call.profile();
  const std::string id = call.String("id");
  const bool enable = call.Bool("enabled");
  const extensions::Extension* extension = ardia::Find(profile, id);
  if (!extension) {
    return call.TakeReply().Error("No such extension");
  }
  if (!ardia::UserMayModify(profile, extension)) {
    return call.TakeReply().Error("The extension can't be changed");
  }
  extensions::ExtensionRegistry* registry = extensions::ExtensionRegistry::Get(profile);
  if (!registry) {
    return call.TakeReply().Error("No such extension");
  }
  const bool enabled = registry->enabled_extensions().Contains(id);
  const bool stopped = registry->terminated_extensions().Contains(id);
  if (enable == enabled && !stopped) {
    return call.TakeReply().Ok();
  }
  if (!enable) {
    const extensions::ManagementAPIDelegate* delegate = ardia::ManagementDelegate(profile);
    if (!delegate) {
      return call.TakeReply().Error("The extension can't be changed");
    }
    delegate->DisableExtension(profile, nullptr, id, extensions::disable_reason::DISABLE_USER_ACTION);
    return call.TakeReply().Ok();
  }
  extensions::ExtensionSystem* system = extensions::ExtensionSystem::Get(profile);
  extensions::ManagementPolicy* policy = system ? system->management_policy() : nullptr;
  if (!policy || policy->MustRemainDisabled(extension, nullptr)) {
    return call.TakeReply().Error("The extension can't be changed");
  }
  if (stopped) {
    return ardia::ReloadExtension(profile, extension, base::FilePath(), call.TakeReply());
  }
  ardia::StateFor<ardia::ExtensionsState>(profile).Enable(extension, call.TakeReply());
}`,
    reloadCc: `
void ReloadExtension(Profile* profile, const Extension* extension, const base::FilePath& requested_path, Reply reply) {
  if (!profile || !extension) {
    return reply.Error("No such extension");
  }
  const std::string id = extension->id();
  if (!requested_path.empty() && (!unpacked || !requested_path.IsAbsolute())) {
    return reply.Error(kMovedFolder);
  }
  if (!unpacked) {
    extensions::ExtensionRegistrar* registrar = extensions::ExtensionRegistrar::Get(profile);
    if (!registrar) {
      return reply.Error("The extension can't reload");
    }
    registrar->ReloadExtensionWithQuietFailure(id);
    ExtensionRegistry* registry = ExtensionRegistry::Get(profile);
    if (!registry || registry->terminated_extensions().Contains(id)) {
      return reply.Error("The extension didn't reload");
    }
    return reply.Ok();
  }
  extensions::GetExtensionFileTaskRunner()->PostTaskAndReplyWithResult(FROM_HERE, a, b);
}`,
    reloadH: "namespace ardia {\nvoid ReloadExtension(Profile* profile, const extensions::Extension* extension, const base::FilePath& requested_path, Reply reply);\n}\n",
    buildGn: '  "ac_extensions_reload.cc",\n  "ac_extensions_reload.h",\n',
    acceptedWinSources: "ac_extensions_reload.cc\nac_extensions_reload.h\n",
  };
  assert.deepEqual(checkTerminatedExtensionEnable(valid), []);

  const oldBug = {
    ...valid,
    extensionsCc: valid.extensionsCc
      .replace(
        "  const bool enabled = registry->enabled_extensions().Contains(id);\n  const bool stopped = registry->terminated_extensions().Contains(id);\n  if (enable == enabled && !stopped) {",
        "  const bool enabled = registry->enabled_extensions().Contains(id) || registry->terminated_extensions().Contains(id);\n  if (enable == enabled) {",
      ),
  };
  assert.ok(checkTerminatedExtensionEnable(oldBug).some((p) => p.includes("terminated_extensions as enabled")));

  const missingReload = {
    ...valid,
    extensionsCc: valid.extensionsCc.replace(
      "  if (stopped) {\n    return ardia::ReloadExtension(profile, extension, base::FilePath(), call.TakeReply());\n  }\n",
      "",
    ),
  };
  assert.ok(checkTerminatedExtensionEnable(missingReload).some((p) => p.includes("must reload a stopped extension")));

  const policyBypass = {
    ...valid,
    extensionsCc: valid.extensionsCc
      .replace(
        "  if (stopped) {\n    return ardia::ReloadExtension(profile, extension, base::FilePath(), call.TakeReply());\n  }\n",
        "",
      )
      .replace(
        "  extensions::ExtensionSystem* system =",
        "  if (stopped) {\n    return ardia::ReloadExtension(profile, extension, base::FilePath(), call.TakeReply());\n  }\n  extensions::ExtensionSystem* system =",
      ),
  };
  assert.ok(checkTerminatedExtensionEnable(policyBypass).some((p) => p.includes("MustRemainDisabled before ReloadExtension")));

  const disableBypass = {
    ...valid,
    extensionsCc: valid.extensionsCc
      .replace(
        "  if (stopped) {\n    return ardia::ReloadExtension(profile, extension, base::FilePath(), call.TakeReply());\n  }\n",
        "",
      )
      .replace(
        "  if (!enable) {",
        "  if (stopped) {\n    return ardia::ReloadExtension(profile, extension, base::FilePath(), call.TakeReply());\n  }\n  if (!enable) {",
      ),
  };
  assert.ok(checkTerminatedExtensionEnable(disableBypass).some((p) => p.includes("!enable before ReloadExtension")));

  assert.ok(
    checkTerminatedExtensionEnable({ ...valid, buildGn: '  "ac_extensions_reload.cc",\n' })
      .some((p) => p.includes("BUILD.gn")),
  );
  assert.ok(
    checkTerminatedExtensionEnable({ ...valid, acceptedWinSources: "ac_extensions_reload.cc\n" })
      .some((p) => p.includes("accepted-layer-sources.txt")),
  );
  assert.ok(
    checkTerminatedExtensionEnable({
      ...valid,
      reloadCc: valid.reloadCc.replace("  if (!profile || !extension) {\n    return reply.Error(\"No such extension\");\n  }\n", ""),
    }).some((p) => p.includes("!profile || !extension")),
  );
  assert.ok(
    checkTerminatedExtensionEnable({
      ...valid,
      reloadCc: valid.reloadCc.replace("    if (!registrar) {\n      return reply.Error(\"The extension can't reload\");\n    }\n", ""),
    }).some((p) => p.includes("null registrar")),
  );
  assert.ok(
    checkTerminatedExtensionEnable({
      ...valid,
      reloadCc: valid.reloadCc.replace(
        "    ExtensionRegistry* registry = ExtensionRegistry::Get(profile);\n    if (!registry || registry->terminated_extensions().Contains(id)) {\n      return reply.Error(\"The extension didn't reload\");\n    }\n",
        "",
      ),
    }).some((p) => p.includes("stays terminated")),
  );
  assert.ok(
    checkTerminatedExtensionEnable({
      ...valid,
      reloadCc: valid.reloadCc.replace(
        "registry->terminated_extensions().Contains(id)",
        "registry->terminated_extensions().Contains(extension->id())",
      ),
    }).some((p) => p.includes("must not dereference extension")),
  );
  assert.ok(
    checkTerminatedExtensionEnable({
      ...valid,
      extensionsCc: valid.extensionsCc.replace("  if (!registry) {\n    return call.TakeReply().Error(\"No such extension\");\n  }\n", ""),
    }).some((p) => p.includes("null registry")),
  );
  assert.ok(
    checkTerminatedExtensionEnable({
      ...valid,
      extensionsCc: valid.extensionsCc.replace("    if (!delegate) {\n      return call.TakeReply().Error(\"The extension can't be changed\");\n    }\n", ""),
    }).some((p) => p.includes("null delegate")),
  );
});

test("turning on a terminated extension reloads it safely through ReloadExtension", () => {
  const problems = checkTerminatedExtensionEnable({
    extensionsCc: read("engine/chromium/src/chrome/browser/ardia/ac_extensions.cc"),
    reloadCc: read("engine/chromium/src/chrome/browser/ardia/ac_extensions_reload.cc"),
    reloadH: read("engine/chromium/src/chrome/browser/ardia/ac_extensions_reload.h"),
    buildGn: read("engine/chromium/src/chrome/browser/ardia/BUILD.gn"),
    acceptedWinSources: read("engine/windows/accepted-layer-sources.txt"),
  });
  assert.deepEqual(problems, []);
});
