import assert from "node:assert/strict";
import { test } from "node:test";
import { read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const ADAPTERS = [
  {
    name: "mac",
    path: "engine/core/src/ardia/core/ardiacore_tab_extensions.mm",
    helper: "EnabledExtension",
    helperSig: /\bconst\s+extensions::Extension\*\s+EnabledExtension\s*\([^)]*\)\s*\{/,
    methods: [
      {
        name: "executeExtensionAction:",
        sig: /- \(NSString\*\)executeExtensionAction:\(NSString\*\)extensionId\s*\{/,
        sink: /->RunAction\s*\(/,
      },
      {
        name: "actionStatesForExtensions:",
        sig: /- \(NSDictionary<NSString\*, NSDictionary\*>\*\)actionStatesForExtensions:\s*\(NSArray<NSString\*>\*\)extensionIds\s*\{/,
        sink: /->GetExtensionAction\s*\(/,
      },
      {
        name: "sidePanelURLForExtension:",
        sig: /- \(NSString\*\)sidePanelURLForExtension:\(NSString\*\)extensionId\s*\{/,
        sink: /\bSidePanelService::Get\s*\(/,
      },
    ],
  },
  {
    name: "linux",
    path: "engine/linux/src/ardia/linux/ac_linux_extension_service.cc",
    helper: "Enabled",
    helperSig: /\bconst\s+extensions::Extension\*\s+Enabled\s*\([^)]*\)\s*\{/,
    methods: [
      {
        name: "LinuxExecuteExtensionAction",
        sig: /\bstd::string\s+LinuxExecuteExtensionAction\s*\([^)]*\)\s*\{/,
        sink: /->RunAction\s*\(/,
      },
      {
        name: "ActionStatesOf",
        sig: /\bbase::DictValue\s+ActionStatesOf\s*\([^)]*\)\s*\{/,
        sink: /->GetExtensionAction\s*\(/,
      },
      {
        name: "SidePanelUrlOf",
        sig: /\bbase::Value\s+SidePanelUrlOf\s*\([^)]*\)\s*\{/,
        sink: /\bSidePanelService::Get\s*\(/,
      },
    ],
  },
  {
    name: "windows",
    path: "engine/windows/src/ardia/win/webui/webui_extensions.cc",
    helper: "EnabledExtension",
    helperSig: /\bconst\s+extensions::Extension\*\s+EnabledExtension\s*\([^)]*\)\s*\{/,
    methods: [
      {
        name: "ExecuteExtensionAction",
        sig: /\bstd::string\s+ExecuteExtensionAction\s*\([^)]*\)\s*\{/,
        sink: /->RunAction\s*\(/,
      },
      {
        name: "ExtensionActionStatesOf",
        sig: /\bstd::optional<base::DictValue>\s+ExtensionActionStatesOf\s*\([^)]*\)\s*\{/,
        sink: /->GetExtensionAction\s*\(/,
      },
      {
        name: "ExtensionSidePanelUrl",
        sig: /\bstd::string\s+ExtensionSidePanelUrl\s*\([^)]*\)\s*\{/,
        sink: /\bSidePanelService::Get\s*\(/,
      },
    ],
  },
];

function maskStrings(code) {
  return code.replace(/"(?:\\[\s\S]|[^"\\])*"|'(?:\\[\s\S]|[^'\\])*'/g, (literal) =>
    literal.replace(/[^\n]/g, " "),
  );
}

function extractBalanced(code, openIndex, openChar, closeChar) {
  let depth = 0;
  for (let at = openIndex; at < code.length; at++) {
    if (code[at] === openChar) depth++;
    else if (code[at] === closeChar && --depth === 0) return at;
  }
  return -1;
}

function extractBracedBody(code, masked, pattern) {
  const match = pattern.exec(masked);
  if (!match) return null;
  const open = masked.indexOf("{", match.index + match[0].length - 1);
  if (open < 0) return null;
  const close = extractBalanced(masked, open, "{", "}");
  if (close < 0) return null;
  return { text: code.slice(open, close + 1), masked: masked.slice(open, close + 1) };
}

function extractParenExpr(masked, openIndex) {
  const close = extractBalanced(masked, openIndex, "(", ")");
  if (close < 0) return null;
  return { expr: masked.slice(openIndex + 1, close), close };
}

function stripOuterParens(expr) {
  let current = expr.trim();
  while (current.startsWith("(")) {
    const close = extractBalanced(current, 0, "(", ")");
    if (close !== current.length - 1) break;
    current = current.slice(1, close).trim();
  }
  return current;
}

function splitTopLevel(expr, operator) {
  const parts = [];
  let depth = 0;
  let start = 0;
  for (let at = 0; at < expr.length; at++) {
    const ch = expr[at];
    if (ch === "(") depth++;
    else if (ch === ")") depth--;
    else if (depth === 0 && expr.startsWith(operator, at)) {
      parts.push(expr.slice(start, at).trim());
      at += operator.length - 1;
      start = at + 1;
    }
  }
  parts.push(expr.slice(start).trim());
  return parts;
}

function collectConjuncts(expr) {
  const stripped = stripOuterParens(expr);
  if (splitTopLevel(stripped, "||").length > 1) return null;
  const parts = splitTopLevel(stripped, "&&");
  const out = [];
  for (const part of parts) {
    const item = stripOuterParens(part);
    if (item.startsWith("!(")) return null;
    if (splitTopLevel(item, "||").length > 1) return null;
    if (splitTopLevel(item, "&&").length > 1) {
      const nested = collectConjuncts(item);
      if (!nested) return null;
      out.push(...nested);
    } else {
      out.push(item);
    }
  }
  return out;
}

function isOffTheRecordIncognitoGuard(expr) {
  const conjuncts = collectConjuncts(expr);
  if (!conjuncts) return false;
  const isOtr = (part) => /^[A-Za-z_]\w*->IsOffTheRecord\(\s*\)$/.test(part);
  const isIncognito = (part) =>
    /^!\s*(?:extensions::)?util::IsIncognitoEnabled\(\s*[^,)]+,\s*[^,)]+\)$/.test(part);
  const isPresence = (part) =>
    /^(?:extension|context)(?:\s*!=\s*nullptr)?$/.test(part) ||
    /^nullptr\s*!=\s*(?:extension|context)$/.test(part);
  return (
    conjuncts.some(isOtr) &&
    conjuncts.some(isIncognito) &&
    conjuncts.every((part) => isOtr(part) || isIncognito(part) || isPresence(part))
  );
}

function skipWhitespace(src, start) {
  let at = start;
  while (at < src.length && /\s/.test(src[at])) at++;
  return at;
}

function skipStatement(src, start) {
  const at = skipWhitespace(src, start);
  if (at >= src.length) return src.length;
  if (src[at] === ";") return at + 1;
  if (src[at] === "{") {
    const close = extractBalanced(src, at, "{", "}");
    return close >= 0 ? close + 1 : src.length;
  }
  const control = /^(if|for|while|switch)\s*\(/.exec(src.slice(at));
  if (control) {
    const open = at + control[0].length - 1;
    const close = extractBalanced(src, open, "(", ")");
    if (close < 0) return src.length;
    const after = skipStatement(src, close + 1);
    if (control[1] === "if") {
      const elseAt = skipWhitespace(src, after);
      if (/^else\b/.test(src.slice(elseAt))) {
        return skipStatement(src, elseAt + 4);
      }
    }
    return after;
  }
  for (let cursor = at; cursor < src.length; cursor++) {
    const ch = src[cursor];
    if (ch === "(") {
      const close = extractBalanced(src, cursor, "(", ")");
      if (close < 0) return src.length;
      cursor = close;
    } else if (ch === "{") {
      const close = extractBalanced(src, cursor, "{", "}");
      if (close < 0) return src.length;
      cursor = close;
    } else if (ch === ";") {
      return cursor + 1;
    }
  }
  return src.length;
}

function readConsequent(masked, afterClose) {
  const at = skipWhitespace(masked, afterClose + 1);
  if (masked[at] === "{") {
    const close = extractBalanced(masked, at, "{", "}");
    return close >= 0 ? { text: masked.slice(at, close + 1), end: close + 1 } : null;
  }
  const semi = masked.indexOf(";", at);
  return semi >= 0 ? { text: masked.slice(at, semi + 1), end: semi + 1 } : null;
}

function isUnconditionalReturnNull(consequent) {
  if (!consequent) return false;
  return (
    /^\{\s*return\s+nullptr\s*;\s*\}$/.test(consequent) ||
    /^return\s+nullptr\s*;$/.test(consequent)
  );
}

function hasIncognitoGuard(body) {
  const inner = body.masked.slice(1, -1);
  let at = 0;
  while (at < inner.length) {
    at = skipWhitespace(inner, at);
    if (at >= inner.length) break;
    if (inner[at] === ";") {
      at++;
      continue;
    }
    const ifMatch = /^if\s*\(/.exec(inner.slice(at));
    if (ifMatch) {
      const open = at + ifMatch[0].length - 1;
      const parsed = extractParenExpr(inner, open);
      if (parsed) {
        const consequent = readConsequent(inner, parsed.close);
        if (
          consequent &&
          isOffTheRecordIncognitoGuard(parsed.expr) &&
          isUnconditionalReturnNull(consequent.text)
        ) {
          return true;
        }
      }
    }
    const next = skipStatement(inner, at);
    at = next > at ? next : at + 1;
  }
  return false;
}

function checkAdapter(raw, spec) {
  const code = withoutComments(raw, spec.path);
  const masked = maskStrings(code);
  const found = [];

  if (!/#include\s+"extensions\/browser\/extension_util\.h"/.test(code)) {
    found.push(`${spec.name}: missing #include "extensions/browser/extension_util.h"`);
  }

  const helper = extractBracedBody(code, masked, spec.helperSig);
  if (!helper) {
    found.push(`${spec.name}: missing ${spec.helper} helper`);
  } else {
    if (!/\bextensions::ExtensionRegistry::Get\s*\(/.test(helper.masked) || !/\benabled_extensions\s*\(\s*\)\s*\.\s*GetByID\s*\(/.test(helper.masked)) {
      found.push(`${spec.name}: ${spec.helper} must look up enabled_extensions().GetByID via ExtensionRegistry::Get`);
    }
    if (!hasIncognitoGuard(helper)) {
      found.push(`${spec.name}: ${spec.helper} must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)`);
    }
  }

  const helperCall = new RegExp(`\\b${spec.helper}\\s*\\(`);
  for (const method of spec.methods) {
    const body = extractBracedBody(code, masked, method.sig);
    if (!body) {
      found.push(`${spec.name}: missing ${method.name}`);
      continue;
    }
    if (/\benabled_extensions\s*\(\s*\)\s*\.\s*GetByID\s*\(/.test(body.masked) || /\bGetExtensionById\s*\(/.test(body.masked)) {
      found.push(`${spec.name}: ${method.name} bypasses ${spec.helper} with a direct registry lookup`);
    }
    const callMatch = helperCall.exec(body.masked);
    const sinkMatch = method.sink.exec(body.masked);
    if (!callMatch) {
      found.push(`${spec.name}: ${method.name} must call ${spec.helper}(...)`);
    } else if (!sinkMatch) {
      found.push(`${spec.name}: ${method.name} is missing its expected extension action sink`);
    } else if (callMatch.index >= sinkMatch.index) {
      found.push(`${spec.name}: ${method.name} must call ${spec.helper}(...) before its action sink`);
    }
  }

  return found;
}

const GOOD_MAC = `
#include "extensions/browser/extension_util.h"
namespace {
const extensions::Extension* EnabledExtension(content::BrowserContext* context,
                                              const std::string& id) {
  if (!context) {
    return nullptr;
  }
  extensions::ExtensionRegistry* registry =
      extensions::ExtensionRegistry::Get(context);
  const extensions::Extension* extension =
      registry ? registry->enabled_extensions().GetByID(id) : nullptr;
  if (extension && context->IsOffTheRecord() &&
      !extensions::util::IsIncognitoEnabled(id, context)) {
    return nullptr;
  }
  return extension;
}
}
@implementation ArdiaCoreTab (Extensions)
- (NSString*)executeExtensionAction:(NSString*)extensionId {
  const extensions::Extension* extension = EnabledExtension(
      _contents->GetBrowserContext(), base::SysNSStringToUTF8(extensionId));
  return runner->RunAction(extension, true) ? @"popup" : @"none";
}
- (NSDictionary<NSString*, NSDictionary*>*)actionStatesForExtensions:
    (NSArray<NSString*>*)extensionIds {
  for (NSString* extensionId in extensionIds) {
    const extensions::Extension* extension =
        EnabledExtension(context, base::SysNSStringToUTF8(extensionId));
    auto* action = extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*extension);
    (void)action;
  }
  return @{};
}
- (NSString*)sidePanelURLForExtension:(NSString*)extensionId {
  const extensions::Extension* extension =
      EnabledExtension(context, base::SysNSStringToUTF8(extensionId));
  auto* service = extension ? extensions::SidePanelService::Get(context) : nullptr;
  return service ? @"" : nil;
}
@end
`;

const GOOD_LINUX = `
#include "extensions/browser/extension_util.h"
const extensions::Extension* Enabled(content::BrowserContext* context, const std::string& id) {
  const extensions::Extension* extension = extensions::ExtensionRegistry::Get(context)->enabled_extensions().GetByID(id);
  if (extension && context->IsOffTheRecord() && !extensions::util::IsIncognitoEnabled(id, context)) return nullptr;
  return extension;
}
base::DictValue ActionStatesOf(content::WebContents* contents, const base::ListValue& ids) {
  const extensions::Extension* extension = Enabled(context, id.GetString());
  auto* action = extension ? extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*extension) : nullptr;
  (void)action;
  return {};
}
base::Value SidePanelUrlOf(content::WebContents* contents, const std::string& extension_id) {
  const extensions::Extension* extension = Enabled(context, extension_id);
  auto* service = extension ? extensions::SidePanelService::Get(context) : nullptr;
  return service ? base::Value() : base::Value();
}
std::string LinuxExecuteExtensionAction(content::WebContents* contents, const base::ListValue& values) {
  const extensions::Extension* extension = Enabled(contents->GetBrowserContext(), values[0].GetString());
  return runner->RunAction(extension, true) ? "popup" : "none";
}
`;

const GOOD_WINDOWS = `
#include "extensions/browser/extension_util.h"
const extensions::Extension* EnabledExtension(content::BrowserContext* context,
                                              const std::string& id) {
  const extensions::Extension* extension =
      extensions::ExtensionRegistry::Get(context)->enabled_extensions().GetByID(id);
  if (extension && context->IsOffTheRecord() &&
      !extensions::util::IsIncognitoEnabled(id, context)) {
    return nullptr;
  }
  return extension;
}
std::string ExecuteExtensionAction(content::WebContents* contents,
                                   const base::ListValue* values) {
  const extensions::Extension* extension =
      EnabledExtension(contents->GetBrowserContext(), (*values)[0].GetString());
  return runner->RunAction(extension, true) ? "popup" : "none";
}
std::optional<base::DictValue> ExtensionActionStatesOf(
    content::WebContents* contents,
    const base::ListValue& ids) {
  const extensions::Extension* extension =
      EnabledExtension(context, id.GetString());
  auto* action = extension ? extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*extension) : nullptr;
  (void)action;
  return {};
}
std::string ExtensionSidePanelUrl(content::WebContents* contents,
                                  const std::string& extension_id) {
  const extensions::Extension* extension =
      EnabledExtension(context, extension_id);
  auto* service = extension ? extensions::SidePanelService::Get(context) : nullptr;
  return service ? "" : "";
}
`;

test("desktop extension action helpers enforce IsIncognitoEnabled in private contexts (#20648)", () => {
  for (const spec of ADAPTERS) {
    assert.deepEqual(checkAdapter(read(spec.path), spec), [], spec.name);
  }
});

test("the incognito extension action invariant rejects missing, inverted, weakened, or bypassed guards", () => {
  const [mac, linux, windows] = ADAPTERS;
  const macSample = { ...mac, path: "mac-sample.mm" };
  const linuxSample = { ...linux, path: "linux-sample.cc" };
  const windowsSample = { ...windows, path: "windows-sample.cc" };

  assert.deepEqual(checkAdapter(GOOD_MAC, macSample), []);
  assert.deepEqual(checkAdapter(GOOD_LINUX, linuxSample), []);
  assert.deepEqual(checkAdapter(GOOD_WINDOWS, windowsSample), []);

  const mutations = [
    [
      "missing extension_util include",
      GOOD_MAC,
      macSample,
      '#include "extensions/browser/extension_util.h"\n',
      "",
      'mac: missing #include "extensions/browser/extension_util.h"',
    ],
    [
      "missing mac incognito guard",
      GOOD_MAC,
      macSample,
      `  if (extension && context->IsOffTheRecord() &&
      !extensions::util::IsIncognitoEnabled(id, context)) {
    return nullptr;
  }\n`,
      "",
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "missing linux incognito guard",
      GOOD_LINUX,
      linuxSample,
      "  if (extension && context->IsOffTheRecord() && !extensions::util::IsIncognitoEnabled(id, context)) return nullptr;\n",
      "",
      "linux: Enabled must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "missing windows incognito guard",
      GOOD_WINDOWS,
      windowsSample,
      `  if (extension && context->IsOffTheRecord() &&
      !extensions::util::IsIncognitoEnabled(id, context)) {
    return nullptr;
  }\n`,
      "",
      "windows: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "inverted IsIncognitoEnabled check",
      GOOD_MAC,
      macSample,
      "!extensions::util::IsIncognitoEnabled(id, context)",
      "extensions::util::IsIncognitoEnabled(id, context)",
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "negated IsOffTheRecord check",
      GOOD_MAC,
      macSample,
      "context->IsOffTheRecord()",
      "!context->IsOffTheRecord()",
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "or instead of and in guard",
      GOOD_MAC,
      macSample,
      "context->IsOffTheRecord() &&\n      !extensions::util::IsIncognitoEnabled(id, context)",
      "context->IsOffTheRecord() ||\n      !extensions::util::IsIncognitoEnabled(id, context)",
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "negated grouped guard",
      GOOD_MAC,
      macSample,
      "if (extension && context->IsOffTheRecord() &&\n      !extensions::util::IsIncognitoEnabled(id, context))",
      "if (!(extension && context->IsOffTheRecord() &&\n      !extensions::util::IsIncognitoEnabled(id, context)))",
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "guard returns extension instead of nullptr",
      GOOD_MAC,
      macSample,
      `!extensions::util::IsIncognitoEnabled(id, context)) {
    return nullptr;
  }`,
      `!extensions::util::IsIncognitoEnabled(id, context)) {
    return extension;
  }`,
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "guard body is empty",
      GOOD_MAC,
      macSample,
      `!extensions::util::IsIncognitoEnabled(id, context)) {
    return nullptr;
  }`,
      `!extensions::util::IsIncognitoEnabled(id, context)) {
  }`,
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "mac executeExtensionAction bypass",
      GOOD_MAC,
      macSample,
      "EnabledExtension(\n      _contents->GetBrowserContext(), base::SysNSStringToUTF8(extensionId))",
      "extensions::ExtensionRegistry::Get(_contents->GetBrowserContext())->enabled_extensions().GetByID(base::SysNSStringToUTF8(extensionId))",
      "mac: executeExtensionAction: bypasses EnabledExtension with a direct registry lookup",
    ],
    [
      "mac actionStatesForExtensions bypass",
      GOOD_MAC,
      macSample,
      "EnabledExtension(context, base::SysNSStringToUTF8(extensionId));\n    auto* action",
      "extensions::ExtensionRegistry::Get(context)->enabled_extensions().GetByID(base::SysNSStringToUTF8(extensionId));\n    auto* action",
      "mac: actionStatesForExtensions: bypasses EnabledExtension with a direct registry lookup",
    ],
    [
      "mac sidePanelURLForExtension bypass",
      GOOD_MAC,
      macSample,
      "EnabledExtension(context, base::SysNSStringToUTF8(extensionId));\n  auto* service",
      "extensions::ExtensionRegistry::Get(context)->enabled_extensions().GetByID(base::SysNSStringToUTF8(extensionId));\n  auto* service",
      "mac: sidePanelURLForExtension: bypasses EnabledExtension with a direct registry lookup",
    ],
    [
      "linux ActionStatesOf bypass",
      GOOD_LINUX,
      linuxSample,
      "Enabled(context, id.GetString())",
      "extensions::ExtensionRegistry::Get(context)->enabled_extensions().GetByID(id.GetString())",
      "linux: ActionStatesOf bypasses Enabled with a direct registry lookup",
    ],
    [
      "windows ExecuteExtensionAction bypass",
      GOOD_WINDOWS,
      windowsSample,
      "EnabledExtension(contents->GetBrowserContext(), (*values)[0].GetString())",
      "extensions::ExtensionRegistry::Get(contents->GetBrowserContext())->enabled_extensions().GetByID((*values)[0].GetString())",
      "windows: ExecuteExtensionAction bypasses EnabledExtension with a direct registry lookup",
    ],
    [
      "helper called after RunAction",
      GOOD_MAC,
      macSample,
      `  const extensions::Extension* extension = EnabledExtension(
      _contents->GetBrowserContext(), base::SysNSStringToUTF8(extensionId));
  return runner->RunAction(extension, true) ? @"popup" : @"none";`,
      `  bool ran = runner->RunAction(nullptr, true);
  const extensions::Extension* extension = EnabledExtension(
      _contents->GetBrowserContext(), base::SysNSStringToUTF8(extensionId));
  return ran && extension ? @"popup" : @"none";`,
      "mac: executeExtensionAction: must call EnabledExtension(...) before its action sink",
    ],
    [
      "weakening && false conjunct",
      GOOD_MAC,
      macSample,
      "!extensions::util::IsIncognitoEnabled(id, context))",
      "!extensions::util::IsIncognitoEnabled(id, context) && false)",
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "weakening && some_flag conjunct",
      GOOD_MAC,
      macSample,
      "!extensions::util::IsIncognitoEnabled(id, context))",
      "!extensions::util::IsIncognitoEnabled(id, context) && some_flag)",
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "weakening linux && extension->is_platform_app() conjunct",
      GOOD_LINUX,
      linuxSample,
      "!extensions::util::IsIncognitoEnabled(id, context))",
      "!extensions::util::IsIncognitoEnabled(id, context) && extension->is_platform_app())",
      "linux: Enabled must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "nested braced if wrapper",
      GOOD_MAC,
      macSample,
      `  if (extension && context->IsOffTheRecord() &&
      !extensions::util::IsIncognitoEnabled(id, context)) {
    return nullptr;
  }`,
      `  if (flag) {
    if (extension && context->IsOffTheRecord() &&
        !extensions::util::IsIncognitoEnabled(id, context)) {
      return nullptr;
    }
  }`,
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "nested unbraced if wrapper",
      GOOD_LINUX,
      linuxSample,
      "  if (extension && context->IsOffTheRecord() && !extensions::util::IsIncognitoEnabled(id, context)) return nullptr;",
      "  if (flag) if (extension && context->IsOffTheRecord() && !extensions::util::IsIncognitoEnabled(id, context)) return nullptr;",
      "linux: Enabled must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "else if conditional wrapper",
      GOOD_LINUX,
      linuxSample,
      "  if (extension && context->IsOffTheRecord() && !extensions::util::IsIncognitoEnabled(id, context)) return nullptr;",
      "  if (flag) { return extension; } else if (extension && context->IsOffTheRecord() && !extensions::util::IsIncognitoEnabled(id, context)) return nullptr;",
      "linux: Enabled must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
  ];

  for (const [label, source, spec, from, to, expected] of mutations) {
    const mutated = source.replace(from, to);
    assert.notEqual(mutated, source, label);
    const found = checkAdapter(mutated, spec);
    assert.ok(found.includes(expected), `${label}: ${JSON.stringify(found)}`);
  }
});
