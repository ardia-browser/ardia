import assert from "node:assert/strict";
import { test } from "node:test";
import { read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const PLATFORMS = [
  {
    name: "mac",
    path: "engine/core/src/ardia/core/ac_extension_shortcuts.mm",
    sig: /\bbool\s+ExtensionShortcuts::PopulateCommands\s*\(([^)]*)\)\s*\{/,
  },
  {
    name: "linux",
    path: "engine/linux/src/ardia/linux/ac_linux_extension_keybindings.cc",
    sig: /\bbool\s+LinuxExtensionKeybindings::PopulateCommands\s*\(([^)]*)\)\s*\{/,
  },
  {
    name: "windows",
    path: "engine/windows/src/ardia/win/extension_action_shortcuts.cc",
    sig: /\bbool\s+ExtensionActionShortcuts::PopulateCommands\s*\(([^)]*)\)\s*\{/,
  },
];

const FORBIDDEN_BEFORE_GUARD =
  /\bCommandService::Get\s*\(|\bGetNamedCommands\s*\(|\bGetExtensionActionCommand\s*\(|\*\s*commands\b|\bcommands\s*(?:->|\[)|\bgoto\b/;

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

function extractPopulateCommands(masked, pattern) {
  const match = pattern.exec(masked);
  if (!match) return null;
  const firstParam = splitTopLevel(match[1], ",")[0] ?? "";
  const paramMatch = /\bconst\s+(?:extensions::)?Extension\s*\*\s*([A-Za-z_]\w*)$/.exec(
    firstParam.trim(),
  );
  if (!paramMatch) return null;
  const open = masked.indexOf("{", match.index + match[0].length - 1);
  if (open < 0) return null;
  const close = extractBalanced(masked, open, "{", "}");
  return close >= 0 ? { body: masked.slice(open, close + 1), extParam: paramMatch[1] } : null;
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

function splitTopLevel(expr, delimiter) {
  const parts = [];
  let depth = 0;
  let start = 0;
  for (let at = 0; at < expr.length; at++) {
    const ch = expr[at];
    if (ch === "(") depth++;
    else if (ch === ")") depth--;
    else if (depth === 0 && expr.startsWith(delimiter, at)) {
      parts.push(expr.slice(start, at).trim());
      at += delimiter.length - 1;
      start = at + 1;
    }
  }
  parts.push(expr.slice(start).trim());
  return parts;
}

function normalizeExpr(expr) {
  return expr.replace(/\s+/g, "");
}

function flattenLogical(expr, operator) {
  const stripped = stripOuterParens(expr);
  const parts = splitTopLevel(stripped, operator);
  if (parts.length === 1) return [stripped];
  const out = [];
  for (const part of parts) {
    out.push(...flattenLogical(part, operator));
  }
  return out;
}

function matchNullTarget(part) {
  const clean = stripOuterParens(part);
  const target = "([A-Za-z_]\\w*|browser_context\\s*\\(\\s*\\))";
  const match =
    new RegExp(`^!\\s*${target}$`).exec(clean) ||
    new RegExp(`^${target}\\s*==\\s*nullptr$`).exec(clean) ||
    new RegExp(`^nullptr\\s*==\\s*${target}$`).exec(clean);
  return match ? normalizeExpr(match[1]) : null;
}

function matchPresenceTarget(part) {
  const clean = stripOuterParens(part);
  const target = "([A-Za-z_]\\w*|browser_context\\s*\\(\\s*\\))";
  const match =
    new RegExp(`^${target}(?:\\s*!=\\s*nullptr)?$`).exec(clean) ||
    new RegExp(`^nullptr\\s*!=\\s*${target}$`).exec(clean);
  return match ? normalizeExpr(match[1]) : null;
}

function matchOtrReceiver(part) {
  const match = /^([A-Za-z_]\w*|browser_context\s*\(\s*\))\s*->\s*IsOffTheRecord\s*\(\s*\)$/.exec(part);
  return match ? normalizeExpr(match[1]) : null;
}

function matchNotIncognitoContext(part, extParam) {
  const prefix = /^!\s*(?:extensions::)?util::IsIncognitoEnabled\s*\(/.exec(part);
  if (!prefix) return null;
  const open = prefix[0].length - 1;
  const close = extractBalanced(part, open, "(", ")");
  if (close !== part.length - 1) return null;
  const args = splitTopLevel(part.slice(open + 1, close), ",");
  if (args.length !== 2 || !args[0] || !args[1]) return null;
  if (normalizeExpr(stripOuterParens(args[0])) !== `${extParam}->id()`) return null;
  const contextArg = normalizeExpr(stripOuterParens(args[1]));
  return contextArg || null;
}

function isOtrIncognitoConjunction(expr, extParam) {
  const stripped = stripOuterParens(expr);
  if (stripped.startsWith("!(")) return null;
  if (splitTopLevel(stripped, "||").length > 1) return null;
  const conjuncts = flattenLogical(stripped, "&&");
  const otrReceivers = [];
  const incognitoContexts = [];
  const presenceTargets = [];
  for (const raw of conjuncts) {
    const part = stripOuterParens(raw);
    if (part.startsWith("!(") || splitTopLevel(part, "||").length > 1) return null;
    const otr = matchOtrReceiver(part);
    if (otr) {
      otrReceivers.push(otr);
      continue;
    }
    const ctx = matchNotIncognitoContext(part, extParam);
    if (ctx) {
      incognitoContexts.push(ctx);
      continue;
    }
    const target = matchPresenceTarget(part);
    if (!target) return null;
    presenceTargets.push(target);
  }
  if (otrReceivers.length === 0 || incognitoContexts.length === 0) return null;
  const guardContext = otrReceivers[0];
  if (
    !otrReceivers.every((receiver) => receiver === guardContext) ||
    !incognitoContexts.every((ctx) => ctx === guardContext) ||
    !presenceTargets.every((target) => target === extParam || target === guardContext)
  ) {
    return null;
  }
  return guardContext;
}

function extractIncognitoGuardContext(expr, extParam) {
  const disjuncts = flattenLogical(expr, "||");
  const nullTargets = [];
  let guardContext = null;
  let guardCount = 0;
  for (const raw of disjuncts) {
    const matched = isOtrIncognitoConjunction(raw, extParam);
    if (matched) {
      guardContext = matched;
      guardCount++;
      continue;
    }
    const target = matchNullTarget(raw);
    if (!target) return null;
    nullTargets.push(target);
  }
  if (guardCount !== 1) return null;
  if (!nullTargets.every((target) => target === extParam || target === guardContext)) return null;
  return guardContext;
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
      if (/^else\b/.test(src.slice(elseAt))) return skipStatement(src, elseAt + 4);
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

function isUnconditionalReturnFalse(consequent) {
  return (
    consequent !== null &&
    (/^\{\s*return\s+false\s*;\s*\}$/.test(consequent.text) ||
      /^return\s+false\s*;$/.test(consequent.text))
  );
}

function findCommandServiceGetCalls(slice) {
  const calls = [];
  const pattern = /\bCommandService::Get\s*\(/g;
  for (const match of slice.matchAll(pattern)) {
    const open = match.index + match[0].length - 1;
    const close = extractBalanced(slice, open, "(", ")");
    if (close < 0) return null;
    const args = splitTopLevel(slice.slice(open + 1, close), ",");
    if (args.length !== 1 || !args[0]) return null;
    calls.push({
      index: match.index,
      context: normalizeExpr(stripOuterParens(args[0])),
    });
  }
  return calls;
}

function isReassignedBefore(slice, name) {
  if (!/^[A-Za-z_]\w*$/.test(name)) return false;
  return (
    new RegExp(`(?<![A-Za-z0-9_.>:])${name}\\s*(?:[-+*/%&|^]|<<|>>)?=(?!=)`).test(slice) ||
    new RegExp(`(?<![A-Za-z0-9_.>:])${name}\\s*(?:\\+\\+|--)`).test(slice) ||
    new RegExp(`(?:(?<![A-Za-z0-9_&])&|\\+\\+|--)\\s*${name}\\b`).test(slice)
  );
}

function hasTopLevelGuard(body, extParam) {
  const inner = body.slice(1, -1);
  let at = 0;
  while (at < inner.length) {
    at = skipWhitespace(inner, at);
    if (at >= inner.length) break;
    if (inner[at] === ";") {
      at++;
      continue;
    }
    if (/^return\b/.test(inner.slice(at))) return false;
    const ifMatch = /^if\s*\(/.exec(inner.slice(at));
    if (ifMatch) {
      const open = at + ifMatch[0].length - 1;
      const close = extractBalanced(inner, open, "(", ")");
      if (close >= 0) {
        const cond = inner.slice(open + 1, close);
        const consequent = readConsequent(inner, close);
        const guardContext = extractIncognitoGuardContext(cond, extParam);
        if (guardContext && isUnconditionalReturnFalse(consequent)) {
          if (isReassignedBefore(inner.slice(0, at), extParam)) return false;
          const afterGuard = inner.slice(consequent.end);
          if (isReassignedBefore(afterGuard, extParam)) return false;
          const calls = findCommandServiceGetCalls(afterGuard);
          return Boolean(
            calls &&
              calls.length > 0 &&
              calls.every(
                (call) =>
                  call.context === guardContext &&
                  !isReassignedBefore(afterGuard.slice(0, call.index), guardContext),
              ),
          );
        }
      }
    }
    const nextRaw = skipStatement(inner, at);
    const next = nextRaw > at ? nextRaw : at + 1;
    const stmt = inner.slice(at, next);
    if (FORBIDDEN_BEFORE_GUARD.test(stmt)) return false;
    if (/\breturn\b(?!\s+false\s*;)/.test(stmt)) return false;
    at = next;
  }
  return false;
}

function checkPlatform(raw, spec) {
  const code = withoutComments(raw, spec.path);
  const masked = maskStrings(code);
  const found = [];
  if (!/^[ \t]*#include\s+"extensions\/browser\/extension_util\.h"/m.test(code)) {
    found.push(`${spec.name}: missing #include "extensions/browser/extension_util.h"`);
  }
  const method = extractPopulateCommands(masked, spec.sig);
  if (!method) {
    found.push(`${spec.name}: missing PopulateCommands body`);
  } else if (!hasTopLevelGuard(method.body, method.extParam)) {
    found.push(
      `${spec.name}: PopulateCommands must return false on IsOffTheRecord() && !IsIncognitoEnabled(${method.extParam}->id(), ...) using the same unmodified context passed to CommandService::Get`,
    );
  }
  return found;
}

const GOOD_MAC = `
#include "extensions/browser/extension_util.h"
bool ExtensionShortcuts::PopulateCommands(const extensions::Extension* extension,
                                          ui::CommandMap* commands) {
  content::BrowserContext* context = browser_context();
  if (!extension || !context ||
      (context->IsOffTheRecord() &&
       !extensions::util::IsIncognitoEnabled(extension->id(), context))) {
    return false;
  }
  extensions::CommandService* service =
      extensions::CommandService::Get(context);
  bool named = service->GetNamedCommands(
      extension->id(), extensions::CommandService::ACTIVE,
      extensions::CommandService::REGULAR, commands);
  extensions::Command action;
  bool has_action = service->GetExtensionActionCommand(
      extension->id(), extensions::ActionInfo::Type::kAction,
      extensions::CommandService::ACTIVE, &action, nullptr);
  if (has_action) {
    (*commands)[action.command_name()] = action;
  }
  return named || has_action;
}
`;

const GOOD_LINUX = `
#include "extensions/browser/extension_util.h"
bool LinuxExtensionKeybindings::PopulateCommands(const extensions::Extension* extension, ui::CommandMap* commands) {
  if (browser_context()->IsOffTheRecord() &&
      !extensions::util::IsIncognitoEnabled(extension->id(), browser_context())) {
    return false;
  }
  extensions::CommandService* service = extensions::CommandService::Get(browser_context());
  const bool named = service->GetNamedCommands(extension->id(), extensions::CommandService::ACTIVE,
                                               extensions::CommandService::REGULAR, commands);
  return named;
}
`;

const GOOD_WINDOWS = `
#include "extensions/browser/extension_util.h"
bool ExtensionActionShortcuts::PopulateCommands(
    const extensions::Extension* extension,
    ui::CommandMap* commands) {
  content::BrowserContext* context = browser_context();
  if (context->IsOffTheRecord() &&
      !extensions::util::IsIncognitoEnabled(extension->id(), context)) {
    return false;
  }
  extensions::CommandService* service = extensions::CommandService::Get(context);
  extensions::Command action;
  if (service->GetExtensionActionCommand(extension->id(), type,
                                         extensions::CommandService::ACTIVE,
                                         &action, nullptr)) {
    (*commands)[action.command_name()] = action;
    return true;
  }
  return false;
}
`;

test("all desktop PopulateCommands implementations guard incognito extensions", () => {
  const problems = PLATFORMS.flatMap((spec) => checkPlatform(read(spec.path), spec));
  assert.deepEqual(problems, []);
});

test("valid incognito guard forms pass across mac, linux, and windows", () => {
  const [mac, linux, windows] = PLATFORMS;
  assert.deepEqual(checkPlatform(GOOD_MAC, mac), []);
  assert.deepEqual(checkPlatform(GOOD_LINUX, linux), []);
  assert.deepEqual(checkPlatform(GOOD_WINDOWS, windows), []);
  const separateNullCheck = GOOD_MAC.replace(
    `  if (!extension || !context ||
      (context->IsOffTheRecord() &&
       !extensions::util::IsIncognitoEnabled(extension->id(), context))) {
    return false;
  }`,
    `  if (!extension || !context) return false;
  if (context == nullptr ||
      (context->IsOffTheRecord() &&
       !extensions::util::IsIncognitoEnabled(extension->id(), context))) {
    return false;
  }`,
  );
  assert.deepEqual(checkPlatform(separateNullCheck, mac), []);
});

test("invalid or weakened incognito guards are rejected", () => {
  const [mac, linux, windows] = PLATFORMS;
  const macGuard = `  if (!extension || !context ||
      (context->IsOffTheRecord() &&
       !extensions::util::IsIncognitoEnabled(extension->id(), context))) {
    return false;
  }\n`;
  const linuxGuard = `  if (browser_context()->IsOffTheRecord() &&
      !extensions::util::IsIncognitoEnabled(extension->id(), browser_context())) {
    return false;
  }\n`;
  const windowsGuard = `  if (context->IsOffTheRecord() &&
      !extensions::util::IsIncognitoEnabled(extension->id(), context)) {
    return false;
  }\n`;
  const lineComment = "/" + "/ ";
  const mutations = [
    ["missing include", GOOD_MAC, mac, '#include "extensions/browser/extension_util.h"\n', ""],
    [
      "commented-out include",
      GOOD_MAC,
      mac,
      '#include "extensions/browser/extension_util.h"',
      `${lineComment}#include "extensions/browser/extension_util.h"`,
    ],
    ["missing PopulateCommands", GOOD_MAC, mac, "ExtensionShortcuts::PopulateCommands", "ExtensionShortcuts::Other"],
    ["missing guard mac", GOOD_MAC, mac, macGuard, ""],
    ["missing guard linux", GOOD_LINUX, linux, linuxGuard, ""],
    ["missing guard windows", GOOD_WINDOWS, windows, windowsGuard, ""],
    ["inverted IsOffTheRecord", GOOD_MAC, mac, "context->IsOffTheRecord()", "!context->IsOffTheRecord()"],
    [
      "inverted IsIncognitoEnabled missing bang",
      GOOD_MAC,
      mac,
      "!extensions::util::IsIncognitoEnabled",
      "extensions::util::IsIncognitoEnabled",
    ],
    [
      "inverted IsIncognitoEnabled double bang",
      GOOD_MAC,
      mac,
      "!extensions::util::IsIncognitoEnabled",
      "!!extensions::util::IsIncognitoEnabled",
    ],
    [
      "or instead of and in guard",
      GOOD_LINUX,
      linux,
      "browser_context()->IsOffTheRecord() &&\n      !extensions::util::IsIncognitoEnabled",
      "browser_context()->IsOffTheRecord() ||\n      !extensions::util::IsIncognitoEnabled",
    ],
    [
      "weakening && false",
      GOOD_LINUX,
      linux,
      "!extensions::util::IsIncognitoEnabled(extension->id(), browser_context())",
      "!extensions::util::IsIncognitoEnabled(extension->id(), browser_context()) && false",
    ],
    [
      "weakening && flag plain",
      GOOD_WINDOWS,
      windows,
      "!extensions::util::IsIncognitoEnabled(extension->id(), context)",
      "!extensions::util::IsIncognitoEnabled(extension->id(), context) && flag",
    ],
    [
      "weakening && flag inside parens",
      GOOD_MAC,
      mac,
      "!extensions::util::IsIncognitoEnabled(extension->id(), context)))",
      "!extensions::util::IsIncognitoEnabled(extension->id(), context) && flag))",
    ],
    [
      "weakening && flag outside parens",
      GOOD_MAC,
      mac,
      "if (!extension || !context ||\n      (context->IsOffTheRecord() &&\n       !extensions::util::IsIncognitoEnabled(extension->id(), context)))",
      "if ((!extension || !context ||\n      (context->IsOffTheRecord() &&\n       !extensions::util::IsIncognitoEnabled(extension->id(), context))) && flag)",
    ],
    ["guard returns true", GOOD_MAC, mac, "return false;", "return true;"],
    [
      "guard after CommandService::Get",
      GOOD_MAC,
      mac,
      `${macGuard}  extensions::CommandService* service =\n      extensions::CommandService::Get(context);\n`,
      `  extensions::CommandService* service =\n      extensions::CommandService::Get(context);\n${macGuard}`,
    ],
    [
      "commands bracket mutation before guard",
      GOOD_MAC,
      mac,
      macGuard,
      `  (*commands)["x"] = {};\n${macGuard}`,
    ],
    [
      "commands arrow mutation before guard",
      GOOD_MAC,
      mac,
      macGuard,
      `  commands->clear();\n${macGuard}`,
    ],
    ["early unconditional return true", GOOD_MAC, mac, macGuard, `  return true;\n${macGuard}`],
    [
      "early conditional return true",
      GOOD_MAC,
      mac,
      macGuard,
      `  if (flag) return true;\n${macGuard}`,
    ],
    [
      "early conditional braced non-false return",
      GOOD_MAC,
      mac,
      macGuard,
      `  if (flag) { return named; }\n${macGuard}`,
    ],
    [
      "guard inside nested if",
      GOOD_MAC,
      mac,
      macGuard,
      `  if (flag) {\n${macGuard}  }\n`,
    ],
    [
      "guard inside else if",
      GOOD_WINDOWS,
      windows,
      windowsGuard,
      `  if (flag) { (void)extension; } else if (context->IsOffTheRecord() &&\n      !extensions::util::IsIncognitoEnabled(extension->id(), context)) { return false; }\n`,
    ],
    [
      "mismatched BrowserContext",
      GOOD_WINDOWS,
      windows,
      "context->IsOffTheRecord()",
      "other->IsOffTheRecord()",
    ],
    [
      "original BrowserContext checked while CommandService::Get uses private context",
      GOOD_WINDOWS,
      windows,
      `  content::BrowserContext* context = browser_context();
  if (context->IsOffTheRecord() &&
      !extensions::util::IsIncognitoEnabled(extension->id(), context)) {
    return false;
  }`,
      `  content::BrowserContext* context = browser_context();
  content::BrowserContext* original = context->GetOriginalBrowserContext();
  if (original->IsOffTheRecord() &&
      !extensions::util::IsIncognitoEnabled(extension->id(), original)) {
    return false;
  }`,
    ],
    [
      "guard context reassigned before CommandService::Get",
      GOOD_MAC,
      mac,
      `${macGuard}  extensions::CommandService* service =`,
      `${macGuard}  context = other;\n  extensions::CommandService* service =`,
    ],
    [
      "CommandService::Get removed after guard",
      GOOD_MAC,
      mac,
      "  extensions::CommandService* service =\n      extensions::CommandService::Get(context);\n",
      "  extensions::CommandService* service = nullptr;\n",
    ],
    [
      "IsIncognitoEnabled checks extension->name()",
      GOOD_MAC,
      mac,
      "!extensions::util::IsIncognitoEnabled(extension->id(), context)",
      "!extensions::util::IsIncognitoEnabled(extension->name(), context)",
    ],
    [
      "IsIncognitoEnabled checks literal string id",
      GOOD_WINDOWS,
      windows,
      "!extensions::util::IsIncognitoEnabled(extension->id(), context)",
      '!extensions::util::IsIncognitoEnabled("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", context)',
    ],
    [
      "extension reassigned before guard",
      GOOD_MAC,
      mac,
      macGuard,
      `  extension = other;\n${macGuard}`,
    ],
    [
      "unrelated context pointer && context in linux guard",
      GOOD_LINUX,
      linux,
      linuxGuard,
      `  content::BrowserContext* context = nullptr;\n  if (browser_context()->IsOffTheRecord() &&\n      !extensions::util::IsIncognitoEnabled(extension->id(), browser_context()) && context) {\n    return false;\n  }\n`,
    ],
    [
      "unrelated context pointer !context || in linux guard",
      GOOD_LINUX,
      linux,
      linuxGuard,
      `  content::BrowserContext* context = nullptr;\n  if (!context || (browser_context()->IsOffTheRecord() &&\n      !extensions::util::IsIncognitoEnabled(extension->id(), browser_context()))) {\n    return false;\n  }\n`,
    ],
    [
      "guard inside string literal",
      GOOD_MAC,
      mac,
      macGuard,
      `  const char* decoy = "if (context->IsOffTheRecord() && !extensions::util::IsIncognitoEnabled(extension->id(), context)) { return false; }";\n  (void)decoy;\n`,
    ],
  ];

  for (const [label, source, spec, from, to] of mutations) {
    const mutated = source.replace(from, to);
    assert.notEqual(mutated, source, label);
    const found = checkPlatform(mutated, spec);
    assert.ok(found.length > 0, `${label} should fail`);
  }
});
