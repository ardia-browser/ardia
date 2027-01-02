import assert from "node:assert/strict";
import { test } from "node:test";
import { read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const SINK_RUN_ACTION = /->RunAction\s*\(/;
const SINK_GET_EXTENSION_ACTION = /->GetExtensionAction\s*\(/;
const SINK_SIDE_PANEL_GET = /\bSidePanelService::Get\s*\(/;
const SINK_GET_OPTIONS = /->GetOptions\s*\(/;
const ALL_SINK_PATTERNS = [
  SINK_RUN_ACTION,
  SINK_GET_EXTENSION_ACTION,
  SINK_SIDE_PANEL_GET,
  SINK_GET_OPTIONS,
];
const EXTENSION_ARG_SINKS = new Set([
  SINK_RUN_ACTION,
  SINK_GET_EXTENSION_ACTION,
  SINK_GET_OPTIONS,
]);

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
        sinks: [SINK_RUN_ACTION],
      },
      {
        name: "actionStatesForExtensions:",
        sig: /- \(NSDictionary<NSString\*, NSDictionary\*>\*\)actionStatesForExtensions:\s*\(NSArray<NSString\*>\*\)extensionIds\s*\{/,
        sinks: [SINK_GET_EXTENSION_ACTION],
      },
      {
        name: "sidePanelURLForExtension:",
        sig: /- \(NSString\*\)sidePanelURLForExtension:\(NSString\*\)extensionId\s*\{/,
        sinks: [SINK_SIDE_PANEL_GET, SINK_GET_OPTIONS],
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
        sinks: [SINK_RUN_ACTION],
      },
      {
        name: "ActionStatesOf",
        sig: /\bbase::DictValue\s+ActionStatesOf\s*\([^)]*\)\s*\{/,
        sinks: [SINK_GET_EXTENSION_ACTION],
      },
      {
        name: "SidePanelUrlOf",
        sig: /\bbase::Value\s+SidePanelUrlOf\s*\([^)]*\)\s*\{/,
        sinks: [SINK_SIDE_PANEL_GET, SINK_GET_OPTIONS],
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
        sinks: [SINK_GET_EXTENSION_ACTION, SINK_RUN_ACTION],
      },
      {
        name: "ExtensionActionStatesOf",
        sig: /\bstd::optional<base::DictValue>\s+ExtensionActionStatesOf\s*\([^)]*\)\s*\{/,
        sinks: [SINK_GET_EXTENSION_ACTION],
      },
      {
        name: "ExtensionSidePanelUrl",
        sig: /\bstd::string\s+ExtensionSidePanelUrl\s*\([^)]*\)\s*\{/,
        sinks: [SINK_SIDE_PANEL_GET, SINK_GET_OPTIONS],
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

function normalizeExpr(expr) {
  return expr
    .trim()
    .replace(/\s+/g, " ")
    .replace(/\s*(->|\.|::|\(|\)|,)\s*/g, "$1");
}

function isIdentMutated(src, ident) {
  return (
    new RegExp(
      `(?<!\\.)(?<!->)\\b${ident}\\s*(?:[+\\-*/%&|^]|<<|>>)?(?<![=!<>])=(?!=)`,
    ).test(src) ||
    new RegExp(
      `(?<!\\.)(?<!->)\\b${ident}\\s*(?:\\.|->)\\s*(?:assign|clear|erase|replace|append|push_back|pop_back|resize|swap)\\s*\\(`,
    ).test(src) ||
    new RegExp(
      `(?:\\+\\+|--)\\s*${ident}\\b|(?<!\\.)(?<!->)\\b${ident}\\s*(?:\\+\\+|--)`,
    ).test(src)
  );
}

function isExprMutated(src, expr) {
  const norm = normalizeExpr(expr);
  if (/^[A-Za-z_]\w*$/.test(norm)) {
    return isIdentMutated(src, norm);
  }
  const root = /^([A-Za-z_]\w*)(?:\.|->)/.exec(norm);
  if (root && isIdentMutated(src, root[1])) {
    return true;
  }
  const escaped = norm.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp(
    `${escaped}\\s*(?:[+\\-*/%&|^]|<<|>>)?(?<![=!<>])=(?!=)`,
  ).test(src);
}

function extractHelperLookup(body) {
  const regMatches = [...body.masked.matchAll(/\bextensions::ExtensionRegistry::Get\s*\(/g)];
  if (regMatches.length !== 1) return null;
  const regOpen = regMatches[0].index + regMatches[0][0].length - 1;
  const regParsed = extractParenExpr(body.masked, regOpen);
  if (
    !regParsed ||
    splitTopLevel(regParsed.expr, ",").length !== 1 ||
    regParsed.expr.trim().length === 0 ||
    body.text.slice(regOpen + 1, regParsed.close) !== regParsed.expr
  ) {
    return null;
  }
  const contextArg = normalizeExpr(stripOuterParens(regParsed.expr));
  if (!contextArg) return null;

  const idMatches = [...body.masked.matchAll(/\benabled_extensions\s*\(\s*\)\s*\.\s*GetByID\s*\(/g)];
  if (idMatches.length !== 1) return null;
  const idOpen = idMatches[0].index + idMatches[0][0].length - 1;
  const idParsed = extractParenExpr(body.masked, idOpen);
  if (
    !idParsed ||
    splitTopLevel(idParsed.expr, ",").length !== 1 ||
    idParsed.expr.trim().length === 0 ||
    body.text.slice(idOpen + 1, idParsed.close) !== idParsed.expr
  ) {
    return null;
  }
  const idArg = normalizeExpr(stripOuterParens(idParsed.expr));
  if (!idArg) return null;

  return {
    contextArg,
    idArg,
    regIndex: regMatches[0].index,
    idIndex: idMatches[0].index,
  };
}

function isOffTheRecordIncognitoGuard(expr, contextArg, idArg, extVar) {
  const normContext = normalizeExpr(contextArg);
  const normId = normalizeExpr(idArg);
  const normExt = extVar ? normalizeExpr(extVar) : null;
  if (!normContext || !normId) return false;
  const conjuncts = collectConjuncts(expr);
  if (!conjuncts) return false;
  const isOtr = (part) => {
    const match = /^([\s\S]+?)\s*->\s*IsOffTheRecord\s*\(\s*\)$/.exec(part);
    return Boolean(match && normalizeExpr(stripOuterParens(match[1])) === normContext);
  };
  const isIncognito = (part) => {
    const prefix = /^!\s*(?:extensions::)?util::IsIncognitoEnabled\s*\(/.exec(part);
    if (!prefix) return false;
    const parsed = extractParenExpr(part, prefix[0].length - 1);
    if (!parsed || parsed.close !== part.length - 1) return false;
    const args = splitTopLevel(parsed.expr, ",");
    if (args.length !== 2) return false;
    const arg0 = normalizeExpr(stripOuterParens(args[0]));
    const arg1 = normalizeExpr(stripOuterParens(args[1]));
    return (
      (arg0 === normId || (normExt !== null && arg0 === `${normExt}->id()`)) &&
      arg1 === normContext
    );
  };
  const presenceTargets = normExt ? [normExt, normContext] : [normContext];
  const isPresence = (part) => {
    if (presenceTargets.includes(normalizeExpr(part))) return true;
    const neq = /^([\s\S]+?)\s*!=\s*([\s\S]+)$/.exec(part);
    if (!neq) return false;
    const lhs = normalizeExpr(stripOuterParens(neq[1]));
    const rhs = normalizeExpr(stripOuterParens(neq[2]));
    return (
      (presenceTargets.includes(lhs) && rhs === "nullptr") ||
      (lhs === "nullptr" && presenceTargets.includes(rhs))
    );
  };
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

function hasIncognitoGuard(body, lookup) {
  const inner = body.masked.slice(1, -1);
  const rawInner = body.text.slice(1, -1);
  const regPos = lookup.regIndex - 1;
  const idPos = lookup.idIndex - 1;
  let seenReg = false;
  let seenGetById = false;
  let extVar = null;
  let at = 0;
  while (at < inner.length) {
    at = skipWhitespace(inner, at);
    if (at >= inner.length) break;
    if (inner[at] === ";") {
      at++;
      continue;
    }
    if (/^return\b/.test(inner.slice(at))) {
      return false;
    }
    const nextRaw = skipStatement(inner, at);
    const next = nextRaw > at ? nextRaw : at + 1;
    const stmt = inner.slice(at, next);
    const ifMatch = /^if\s*\(/.exec(stmt);
    if (ifMatch) {
      const open = at + ifMatch[0].length - 1;
      const parsed = extractParenExpr(inner, open);
      if (parsed) {
        const consequent = readConsequent(inner, parsed.close);
        if (
          consequent &&
          rawInner.slice(open + 1, parsed.close) === parsed.expr &&
          isOffTheRecordIncognitoGuard(parsed.expr, lookup.contextArg, lookup.idArg, extVar) &&
          isUnconditionalReturnNull(consequent.text)
        ) {
          const rest = inner.slice(consequent.end);
          if (extVar && isExprMutated(rest, extVar)) return false;
          if (
            (!seenReg || !seenGetById) &&
            (isExprMutated(rest, lookup.contextArg) || isExprMutated(rest, lookup.idArg))
          ) {
            return false;
          }
          return true;
        }
      }
    }
    if (/\breturn\b(?!\s+nullptr\s*;)/.test(stmt)) {
      return false;
    }
    if (isExprMutated(stmt, lookup.contextArg) || isExprMutated(stmt, lookup.idArg)) {
      return false;
    }
    if (regPos >= at && regPos < next) {
      seenReg = true;
    }
    if (idPos >= at && idPos < next) {
      seenGetById = true;
      const extBind = /^[^;?]*?\b([A-Za-z_]\w*)\s*(?<![=!<>])=(?!=)/.exec(stmt);
      if (extBind) {
        extVar = extBind[1];
      }
    } else if (extVar && isExprMutated(stmt, extVar)) {
      return false;
    }
    at = next;
  }
  return false;
}

function splitTopLevelTernary(expr) {
  let parenDepth = 0;
  let ternaryDepth = 0;
  let qMark = -1;
  for (let at = 0; at < expr.length; at++) {
    const ch = expr[at];
    if (ch === "(") parenDepth++;
    else if (ch === ")") parenDepth--;
    else if (parenDepth === 0 && ch === "?") {
      if (ternaryDepth === 0) qMark = at;
      ternaryDepth++;
    } else if (parenDepth === 0 && ch === ":") {
      if (expr[at + 1] === ":") {
        at++;
        continue;
      }
      if (ternaryDepth === 1 && qMark >= 0) {
        return {
          cond: expr.slice(0, qMark).trim(),
          trueExpr: expr.slice(qMark + 1, at).trim(),
          falseExpr: expr.slice(at + 1).trim(),
          qMark,
          colon: at,
        };
      }
      if (ternaryDepth > 0) ternaryDepth--;
    }
  }
  return null;
}

function isNonNullVarCheck(part, vars) {
  for (const name of vars) {
    if (
      new RegExp(`^${name}(?:\\s*!=\\s*nullptr)?$`).test(part) ||
      new RegExp(`^nullptr\\s*!=\\s*${name}$`).test(part)
    ) {
      return true;
    }
  }
  return false;
}

function isNullVarCheck(part, vars) {
  for (const name of vars) {
    if (
      new RegExp(`^!\\s*${name}$`).test(part) ||
      new RegExp(`^${name}\\s*==\\s*nullptr$`).test(part) ||
      new RegExp(`^nullptr\\s*==\\s*${name}$`).test(part)
    ) {
      return true;
    }
  }
  return false;
}

function conditionRequiresNonNull(expr, vars) {
  const conjuncts = collectConjuncts(expr);
  return Boolean(conjuncts && conjuncts.some((part) => isNonNullVarCheck(part, vars)));
}

function conditionTriggersOnNull(expr, vars) {
  const stripped = stripOuterParens(expr);
  return splitTopLevel(stripped, "||").some((part) => isNullVarCheck(stripOuterParens(part), vars));
}

function isUnconditionalExit(consequent) {
  if (!consequent) return false;
  return (
    /^\{\s*(?:return\b[^;]*|continue)\s*;\s*\}$/.test(consequent) ||
    /^(?:return\b[^;]*|continue)\s*;$/.test(consequent)
  );
}

function enclosingBlock(masked, targetIndex) {
  const stack = [];
  for (let at = 0; at < masked.length; at++) {
    if (masked[at] === "{") {
      stack.push(at);
    } else if (masked[at] === "}" && stack.length > 0) {
      const open = stack.pop();
      if (open < targetIndex && targetIndex < at) {
        return { open, close: at };
      }
    }
  }
  return null;
}

function firstTopLevelArg(argList) {
  let parenDepth = 0;
  let braceDepth = 0;
  let bracketDepth = 0;
  for (let at = 0; at < argList.length; at++) {
    const ch = argList[at];
    if (ch === "(") parenDepth++;
    else if (ch === ")") parenDepth--;
    else if (ch === "{") braceDepth++;
    else if (ch === "}") braceDepth--;
    else if (ch === "[") bracketDepth++;
    else if (ch === "]") bracketDepth--;
    else if (ch === "," && parenDepth === 0 && braceDepth === 0 && bracketDepth === 0) {
      return argList.slice(0, at).trim();
    }
  }
  return argList.trim();
}

function checkMethodSinks(body, spec, method) {
  const calls = [...body.masked.matchAll(new RegExp(`\\b${spec.helper}\\s*\\(`, "g"))];
  if (calls.length === 0) {
    return [`${spec.name}: ${method.name} must call ${spec.helper}(...)`];
  }
  if (calls.length > 1) {
    return [`${spec.name}: ${method.name} must call ${spec.helper}(...) exactly once`];
  }

  const bindMatch = new RegExp(
    `\\b([A-Za-z_]\\w*)\\s*(?<![=!<>])=(?!=)\\s*${spec.helper}\\s*\\(`,
  ).exec(body.masked);
  if (!bindMatch || bindMatch.index + bindMatch[0].length !== calls[0].index + calls[0][0].length) {
    return [`${spec.name}: ${method.name} must bind ${spec.helper}(...) to a variable`];
  }

  const varName = bindMatch[1];
  const writes = [
    ...body.masked.matchAll(new RegExp(`\\b${varName}\\s*(?<![=!<>])=(?!=)`, "g")),
  ];
  if (writes.length !== 1) {
    return [`${spec.name}: ${method.name} must not reassign ${varName}`];
  }

  const expectedSinks = [];
  for (const pattern of ALL_SINK_PATTERNS) {
    const flags = pattern.flags.includes("g") ? pattern.flags : `${pattern.flags}g`;
    const matches = [...body.masked.matchAll(new RegExp(pattern.source, flags))];
    if (!method.sinks.includes(pattern)) {
      if (matches.length > 0) {
        return [`${spec.name}: ${method.name} contains unexpected extension action sink`];
      }
      continue;
    }
    if (matches.length === 0) {
      return [`${spec.name}: ${method.name} is missing its expected extension action sink`];
    }
    if (matches.length > 1) {
      return [`${spec.name}: ${method.name} must contain each expected extension action sink exactly once`];
    }
    expectedSinks.push({
      sink: pattern,
      start: matches[0].index,
      end: matches[0].index + matches[0][0].length,
    });
  }

  if (expectedSinks.some((occ) => occ.start < bindMatch.index)) {
    return [`${spec.name}: ${method.name} must call ${spec.helper}(...) before its action sink`];
  }

  const derefRe = new RegExp(`^\\*\\s*${varName}$`);
  for (const occ of expectedSinks) {
    if (!EXTENSION_ARG_SINKS.has(occ.sink)) continue;
    const parsedArgs = extractParenExpr(body.masked, occ.end - 1);
    const firstArg = parsedArgs ? firstTopLevelArg(parsedArgs.expr) : "";
    if (firstArg !== varName && !derefRe.test(firstArg)) {
      return [`${spec.name}: ${method.name} must pass ${varName} from ${spec.helper}(...) to its action sink`];
    }
  }

  const unguardedMessage = `${spec.name}: ${method.name} must null-guard ${varName} from ${spec.helper}(...) before its action sink`;
  const block = enclosingBlock(body.masked, bindMatch.index);
  if (!block) {
    return [unguardedMessage];
  }

  const base = block.open + 1;
  const blockInner = body.masked.slice(base, block.close);
  let at = skipStatement(blockInner, bindMatch.index - base);
  const bindStmtEnd = base + at;
  if (expectedSinks.some((occ) => occ.start < bindStmtEnd || occ.end > block.close)) {
    return [unguardedMessage];
  }

  const sinksInSpan = (absStart, absEnd) => {
    const idxs = [];
    for (let i = 0; i < expectedSinks.length; i++) {
      const occ = expectedSinks[i];
      if (occ.start >= absStart && occ.end <= absEnd) {
        idxs.push(i);
      }
    }
    return idxs;
  };
  const covered = new Set();
  const markCovered = (absStart, absEnd) => {
    for (const idx of sinksInSpan(absStart, absEnd)) covered.add(idx);
  };
  const hasSink = (absStart, absEnd) => sinksInSpan(absStart, absEnd).length > 0;

  const gatedVars = new Set([varName]);
  let guarded = false;

  while (at < blockInner.length) {
    at = skipWhitespace(blockInner, at);
    if (at >= blockInner.length) break;
    if (blockInner[at] === ";") {
      at++;
      continue;
    }
    const nextRaw = skipStatement(blockInner, at);
    const next = nextRaw > at ? nextRaw : at + 1;
    const stmt = blockInner.slice(at, next);
    const absStart = base + at;
    const absEnd = base + next;

    if (guarded) {
      markCovered(absStart, absEnd);
      at = next;
      continue;
    }
    const ifMatch = /^if\s*\(/.exec(stmt);
    if (ifMatch) {
      const open = at + ifMatch[0].length - 1;
      const parsed = extractParenExpr(blockInner, open);
      const consequent = parsed ? readConsequent(blockInner, parsed.close) : null;
      if (parsed && consequent) {
        const condStart = base + open + 1;
        const condEnd = base + parsed.close;
        const consStart = base + skipWhitespace(blockInner, parsed.close + 1);
        const consEnd = base + consequent.end;
        const elseAt = skipWhitespace(blockInner, consequent.end);
        const hasElse = /^else\b/.test(blockInner.slice(elseAt));
        const elseStart = base + elseAt;
        if (
          !hasElse &&
          conditionTriggersOnNull(parsed.expr, gatedVars) &&
          isUnconditionalExit(consequent.text)
        ) {
          if (hasSink(condStart, condEnd) || hasSink(consStart, consEnd)) {
            return [unguardedMessage];
          }
          guarded = true;
        } else if (conditionRequiresNonNull(parsed.expr, gatedVars)) {
          if (hasSink(condStart, condEnd) || (hasElse && hasSink(elseStart, absEnd))) {
            return [unguardedMessage];
          }
          markCovered(consStart, consEnd);
        } else if (hasSink(absStart, absEnd)) {
          return [unguardedMessage];
        }
      } else if (hasSink(absStart, absEnd)) {
        return [unguardedMessage];
      }
      at = next;
      continue;
    }
    const assign = /^([^;?]*?\b([A-Za-z_]\w*)\s*(?<![=!<>])=(?!=))([\s\S]*);$/.exec(stmt);
    if (assign) {
      const rhsAbsStart = absStart + assign[1].length;
      const ternary = splitTopLevelTernary(assign[3]);
      if (
        ternary &&
        conditionRequiresNonNull(ternary.cond, gatedVars) &&
        /^(?:nullptr|nil)$/.test(ternary.falseExpr.trim())
      ) {
        const trueStart = rhsAbsStart + ternary.qMark + 1;
        const trueEnd = rhsAbsStart + ternary.colon;
        if (
          hasSink(rhsAbsStart, rhsAbsStart + ternary.qMark) ||
          hasSink(trueEnd + 1, absEnd)
        ) {
          return [unguardedMessage];
        }
        markCovered(trueStart, trueEnd);
        gatedVars.add(assign[2]);
        at = next;
        continue;
      }
      gatedVars.delete(assign[2]);
    }
    if (hasSink(absStart, absEnd)) {
      return [unguardedMessage];
    }
    at = next;
  }

  if (expectedSinks.some((_, idx) => !covered.has(idx))) {
    return [unguardedMessage];
  }
  return [];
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
    const lookup = extractHelperLookup(helper);
    if (!lookup) {
      found.push(`${spec.name}: ${spec.helper} must look up enabled_extensions().GetByID via ExtensionRegistry::Get`);
    } else if (!hasIncognitoGuard(helper, lookup)) {
      found.push(`${spec.name}: ${spec.helper} must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)`);
    }
  }

  for (const method of spec.methods) {
    const body = extractBracedBody(code, masked, method.sig);
    if (!body) {
      found.push(`${spec.name}: missing ${method.name}`);
      continue;
    }
    if (/\benabled_extensions\s*\(\s*\)\s*\.\s*GetByID\s*\(/.test(body.masked) || /\bGetExtensionById\s*\(/.test(body.masked)) {
      found.push(`${spec.name}: ${method.name} bypasses ${spec.helper} with a direct registry lookup`);
    }
    found.push(...checkMethodSinks(body, spec, method));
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
  auto* runner = extensions::ExtensionActionRunner::GetForWebContents(_contents);
  if (!extension || !runner) {
    return @"none";
  }
  return runner->RunAction(extension, true) ? @"popup" : @"none";
}
- (NSDictionary<NSString*, NSDictionary*>*)actionStatesForExtensions:
    (NSArray<NSString*>*)extensionIds {
  for (NSString* extensionId in extensionIds) {
    const extensions::Extension* extension =
        EnabledExtension(context, base::SysNSStringToUTF8(extensionId));
    extensions::ExtensionAction* action =
        extension ? extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*extension) : nullptr;
    if (!action) {
      continue;
    }
    (void)action;
  }
  return @{};
}
- (NSString*)sidePanelURLForExtension:(NSString*)extensionId {
  const extensions::Extension* extension =
      EnabledExtension(context, base::SysNSStringToUTF8(extensionId));
  auto* service = extension ? extensions::SidePanelService::Get(context) : nullptr;
  if (!service) {
    return nil;
  }
  auto options = service->GetOptions(*extension, self.tabId);
  return options.path ? @"" : nil;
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
  for (const auto& id : ids) {
    const extensions::Extension* extension = Enabled(context, id.GetString());
    extensions::ExtensionAction* action = extension ? extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*extension) : nullptr;
    if (!action) continue;
    (void)action;
  }
  return {};
}
base::Value SidePanelUrlOf(content::WebContents* contents, const std::string& extension_id) {
  const extensions::Extension* extension = Enabled(context, extension_id);
  auto* service = extension ? extensions::SidePanelService::Get(context) : nullptr;
  if (!service) return base::Value();
  const auto options = service->GetOptions(*extension, tab_id);
  return options.path ? base::Value() : base::Value();
}
std::string LinuxExecuteExtensionAction(content::WebContents* contents, const base::ListValue& values) {
  const extensions::Extension* extension = Enabled(contents->GetBrowserContext(), values[0].GetString());
  auto* runner = extensions::ExtensionActionRunner::GetForWebContents(contents);
  if (!extension || !runner) return "none";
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
  auto* runner = extensions::ExtensionActionRunner::GetForWebContents(contents);
  const extensions::ExtensionAction* action =
      extension ? extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*extension) : nullptr;
  if (!action || !runner) {
    return "none";
  }
  return runner->RunAction(extension, true) ? "popup" : "none";
}
std::optional<base::DictValue> ExtensionActionStatesOf(
    content::WebContents* contents,
    const base::ListValue& ids) {
  for (const base::Value& id : ids) {
    const extensions::Extension* extension =
        EnabledExtension(context, id.GetString());
    extensions::ExtensionAction* action =
        extension ? extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*extension) : nullptr;
    if (!action) {
      continue;
    }
    (void)action;
  }
  return {};
}
std::string ExtensionSidePanelUrl(content::WebContents* contents,
                                  const std::string& extension_id) {
  const extensions::Extension* extension =
      EnabledExtension(context, extension_id);
  auto* service =
      extension ? extensions::SidePanelService::Get(context) : nullptr;
  if (!service) {
    return "";
  }
  const auto options = service->GetOptions(*extension, tab_id);
  return options.path ? "" : "";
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
  const macEnclosingIf = GOOD_MAC.replace(
    `  auto* runner = extensions::ExtensionActionRunner::GetForWebContents(_contents);
  if (!extension || !runner) {
    return @"none";
  }
  return runner->RunAction(extension, true) ? @"popup" : @"none";`,
    `  if (extension) {
    return runner->RunAction(extension, true) ? @"popup" : @"none";
  }
  return @"none";`,
  );
  assert.notEqual(macEnclosingIf, GOOD_MAC);
  assert.deepEqual(checkAdapter(macEnclosingIf, macSample), []);
  const macExtensionIdMethod = GOOD_MAC.replace(
    "!extensions::util::IsIncognitoEnabled(id, context)",
    "!extensions::util::IsIncognitoEnabled(extension->id(), context)",
  );
  assert.notEqual(macExtensionIdMethod, GOOD_MAC);
  assert.deepEqual(checkAdapter(macExtensionIdMethod, macSample), []);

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
      "EnabledExtension(context, base::SysNSStringToUTF8(extensionId));\n    extensions::ExtensionAction* action",
      "extensions::ExtensionRegistry::Get(context)->enabled_extensions().GetByID(base::SysNSStringToUTF8(extensionId));\n    extensions::ExtensionAction* action",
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
  auto* runner = extensions::ExtensionActionRunner::GetForWebContents(_contents);
  if (!extension || !runner) {
    return @"none";
  }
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
    [
      "unconditional return extension before mac guard",
      GOOD_MAC,
      macSample,
      "  const extensions::Extension* extension =\n      registry ? registry->enabled_extensions().GetByID(id) : nullptr;",
      "  const extensions::Extension* extension =\n      registry ? registry->enabled_extensions().GetByID(id) : nullptr;\n  return extension;",
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "unconditional return nullptr before linux guard",
      GOOD_LINUX,
      linuxSample,
      "  const extensions::Extension* extension = extensions::ExtensionRegistry::Get(context)->enabled_extensions().GetByID(id);",
      "  const extensions::Extension* extension = extensions::ExtensionRegistry::Get(context)->enabled_extensions().GetByID(id);\n  return nullptr;",
      "linux: Enabled must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "conditional return extension before mac guard",
      GOOD_MAC,
      macSample,
      "  const extensions::Extension* extension =\n      registry ? registry->enabled_extensions().GetByID(id) : nullptr;",
      "  const extensions::Extension* extension =\n      registry ? registry->enabled_extensions().GetByID(id) : nullptr;\n  if (flag) return extension;",
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "conditional braced return extension before linux guard",
      GOOD_LINUX,
      linuxSample,
      "  const extensions::Extension* extension = extensions::ExtensionRegistry::Get(context)->enabled_extensions().GetByID(id);",
      "  const extensions::Extension* extension = extensions::ExtensionRegistry::Get(context)->enabled_extensions().GetByID(id);\n  if (flag) { return extension; }",
      "linux: Enabled must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "discarded EnabledExtension return value",
      GOOD_MAC,
      macSample,
      "  const extensions::Extension* extension = EnabledExtension(\n      _contents->GetBrowserContext(), base::SysNSStringToUTF8(extensionId));",
      "  EnabledExtension(\n      _contents->GetBrowserContext(), base::SysNSStringToUTF8(extensionId));",
      "mac: executeExtensionAction: must bind EnabledExtension(...) to a variable",
    ],
    [
      "missing null check before RunAction",
      GOOD_MAC,
      macSample,
      `  if (!extension || !runner) {
    return @"none";
  }\n`,
      "",
      "mac: executeExtensionAction: must null-guard extension from EnabledExtension(...) before its action sink",
    ],
    [
      "weakened null check before RunAction",
      GOOD_MAC,
      macSample,
      "if (!extension || !runner)",
      "if (!extension && !runner)",
      "mac: executeExtensionAction: must null-guard extension from EnabledExtension(...) before its action sink",
    ],
    [
      "missing service null check before GetOptions",
      GOOD_LINUX,
      linuxSample,
      "  if (!service) return base::Value();\n",
      "",
      "linux: SidePanelUrlOf must null-guard extension from Enabled(...) before its action sink",
    ],
    [
      "missing ternary guard around SidePanelService::Get",
      GOOD_MAC,
      macSample,
      "auto* service = extension ? extensions::SidePanelService::Get(context) : nullptr;",
      "auto* service = extensions::SidePanelService::Get(context);",
      "mac: sidePanelURLForExtension: must null-guard extension from EnabledExtension(...) before its action sink",
    ],
    [
      "missing ternary guard around GetExtensionAction",
      GOOD_WINDOWS,
      windowsSample,
      `    extensions::ExtensionAction* action =
        extension ? extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*extension) : nullptr;`,
      `    extensions::ExtensionAction* action =
        extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*extension);`,
      "windows: ExtensionActionStatesOf must null-guard extension from EnabledExtension(...) before its action sink",
    ],
    [
      "windows ExecuteExtensionAction unguarded GetExtensionAction with RunAction guard kept",
      GOOD_WINDOWS,
      windowsSample,
      `  const extensions::ExtensionAction* action =
      extension ? extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*extension) : nullptr;
  if (!action || !runner) {
    return "none";
  }`,
      `  const extensions::ExtensionAction* action =
      extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*extension);
  if (!extension || !runner) {
    return "none";
  }`,
      "windows: ExecuteExtensionAction must null-guard extension from EnabledExtension(...) before its action sink",
    ],
    [
      "mac actionStatesForExtensions unguarded GetExtensionAction after loop without lookup",
      GOOD_MAC,
      macSample,
      "  return @{};\n}",
      "  (void)extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*extension);\n  return @{};\n}",
      "mac: actionStatesForExtensions: must contain each expected extension action sink exactly once",
    ],
    [
      "linux ActionStatesOf unguarded GetExtensionAction after loop with second lookup",
      GOOD_LINUX,
      linuxSample,
      "  return {};\n}",
      "  const extensions::Extension* second = Enabled(context, id);\n  (void)extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*second);\n  return {};\n}",
      "linux: ActionStatesOf must call Enabled(...) exactly once",
    ],
    [
      "mac executeExtensionAction second lookup followed by unguarded RunAction",
      GOOD_MAC,
      macSample,
      `  return runner->RunAction(extension, true) ? @"popup" : @"none";`,
      `  bool first = runner->RunAction(extension, true);
  const extensions::Extension* second = EnabledExtension(
      _contents->GetBrowserContext(), base::SysNSStringToUTF8(extensionId));
  return first && runner->RunAction(second, true) ? @"popup" : @"none";`,
      "mac: executeExtensionAction: must call EnabledExtension(...) exactly once",
    ],
    [
      "mac executeExtensionAction wrong-variable guard via second lookup",
      GOOD_MAC,
      macSample,
      `  if (!extension || !runner) {
    return @"none";
  }`,
      `  const extensions::Extension* second = EnabledExtension(
      _contents->GetBrowserContext(), base::SysNSStringToUTF8(extensionId));
  if (!second || !runner) {
    return @"none";
  }`,
      "mac: executeExtensionAction: must call EnabledExtension(...) exactly once",
    ],
    [
      "mac executeExtensionAction nested-block second lookup",
      GOOD_MAC,
      macSample,
      `  return runner->RunAction(extension, true) ? @"popup" : @"none";`,
      `  if (extension) {
    bool first = runner->RunAction(extension, true);
    const extensions::Extension* second = EnabledExtension(
        _contents->GetBrowserContext(), base::SysNSStringToUTF8(extensionId));
    if (!second) {
      return @"none";
    }
    return first && runner->RunAction(second, true) ? @"popup" : @"none";
  }
  return @"none";`,
      "mac: executeExtensionAction: must call EnabledExtension(...) exactly once",
    ],
    [
      "wrong extension variable passed to RunAction",
      GOOD_MAC,
      macSample,
      "runner->RunAction(extension, true)",
      "runner->RunAction(other, true)",
      "mac: executeExtensionAction: must pass extension from EnabledExtension(...) to its action sink",
    ],
    [
      "wrong extension variable passed to GetExtensionAction",
      GOOD_WINDOWS,
      windowsSample,
      `    extensions::ExtensionAction* action =
        extension ? extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*extension) : nullptr;`,
      `    extensions::ExtensionAction* action =
        extension ? extensions::ExtensionActionManager::Get(context)->GetExtensionAction(*other) : nullptr;`,
      "windows: ExtensionActionStatesOf must pass extension from EnabledExtension(...) to its action sink",
    ],
    [
      "wrong extension variable passed to GetOptions",
      GOOD_LINUX,
      linuxSample,
      "service->GetOptions(*extension, tab_id)",
      "service->GetOptions(*other, tab_id)",
      "linux: SidePanelUrlOf must pass extension from Enabled(...) to its action sink",
    ],
    [
      "reassigned extension after null guard",
      GOOD_MAC,
      macSample,
      `  return runner->RunAction(extension, true) ? @"popup" : @"none";`,
      `  extension = other;
  return runner->RunAction(extension, true) ? @"popup" : @"none";`,
      "mac: executeExtensionAction: must not reassign extension",
    ],
    [
      "unexpected sink added to sidePanelURLForExtension",
      GOOD_MAC,
      macSample,
      "  auto options = service->GetOptions(*extension, self.tabId);",
      "  (void)runner->RunAction(extension, true);\n  auto options = service->GetOptions(*extension, self.tabId);",
      "mac: sidePanelURLForExtension: contains unexpected extension action sink",
    ],
    [
      "wrong literal id in linux IsIncognitoEnabled",
      GOOD_LINUX,
      linuxSample,
      "IsIncognitoEnabled(id, context)",
      'IsIncognitoEnabled("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", context)',
      "linux: Enabled must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "wrong literal id in windows IsIncognitoEnabled",
      GOOD_WINDOWS,
      windowsSample,
      "IsIncognitoEnabled(id, context)",
      'IsIncognitoEnabled("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", context)',
      "windows: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "wrong literal id in mac IsIncognitoEnabled",
      GOOD_MAC,
      macSample,
      "IsIncognitoEnabled(id, context)",
      'IsIncognitoEnabled("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", context)',
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "wrong identifier id in linux IsIncognitoEnabled",
      GOOD_LINUX,
      linuxSample,
      "IsIncognitoEnabled(id, context)",
      "IsIncognitoEnabled(other_id, context)",
      "linux: Enabled must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "wrong context in mac IsIncognitoEnabled",
      GOOD_MAC,
      macSample,
      "IsIncognitoEnabled(id, context)",
      "IsIncognitoEnabled(id, other_context)",
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "wrong context in windows IsOffTheRecord",
      GOOD_WINDOWS,
      windowsSample,
      "context->IsOffTheRecord()",
      "other_context->IsOffTheRecord()",
      "windows: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "reassigning id before linux guard",
      GOOD_LINUX,
      linuxSample,
      "  if (extension && context->IsOffTheRecord()",
      "  id = other_id;\n  if (extension && context->IsOffTheRecord()",
      "linux: Enabled must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
    [
      "reassigning context before mac guard",
      GOOD_MAC,
      macSample,
      "  if (extension && context->IsOffTheRecord()",
      "  context = other_context;\n  if (extension && context->IsOffTheRecord()",
      "mac: EnabledExtension must return nullptr when IsOffTheRecord() && !IsIncognitoEnabled(...)",
    ],
  ];

  for (const [label, source, spec, from, to, expected] of mutations) {
    const mutated = source.replace(from, to);
    assert.notEqual(mutated, source, label);
    const found = checkAdapter(mutated, spec);
    assert.ok(found.includes(expected), `${label}: ${JSON.stringify(found)}`);
  }
});
