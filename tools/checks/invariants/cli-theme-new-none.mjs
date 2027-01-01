import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");
const THEME_CLI = "plugins/cli/ts/src/theme-cli.ts";
const WRITE_SINKS = new Set(["mkdirs", "mkdirSync", "mkdir", "writeJson", "writeText", "writeFileSync", "writeFile", "openSync", "linkSync", "renameSync"]);
const NEW_HINT = /\bardia\s+theme\s+new\b/i;

const parseSource = (src) => ts.createSourceFile(THEME_CLI, src, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);

const unwrap = (node) => {
  while (node && (ts.isParenthesizedExpression(node) || ts.isNonNullExpression(node) || ts.isAsExpression(node) || ts.isSatisfiesExpression?.(node) || ts.isTypeAssertionExpression?.(node))) node = node.expression;
  return node;
};

function findFunctions(file) {
  const fns = new Map();
  for (const s of file.statements) {
    if (ts.isFunctionDeclaration(s) && s.name && s.body) fns.set(s.name.text, s);
    if (ts.isVariableStatement(s)) for (const d of s.declarationList.declarations) {
      const init = d.initializer && unwrap(d.initializer);
      if (ts.isIdentifier(d.name) && init && (ts.isArrowFunction(init) || ts.isFunctionExpression(init)) && ts.isBlock(init.body)) fns.set(d.name.text, init);
    }
  }
  return fns;
}

function exprText(node, consts, cond) {
  const e = unwrap(node);
  if (!e) return "\0";
  if (ts.isStringLiteral(e) || ts.isNoSubstitutionTemplateLiteral(e)) return e.text;
  if (ts.isIdentifier(e)) return consts.get(e.text) ?? "\0";
  if (ts.isTemplateExpression(e)) return e.head.text + e.templateSpans.map((s) => exprText(s.expression, consts, cond) + s.literal.text).join("");
  if (ts.isBinaryExpression(e)) {
    const op = e.operatorToken.kind;
    if (op === ts.SyntaxKind.PlusToken) return exprText(e.left, consts, cond) + exprText(e.right, consts, cond);
    if (cond && op === ts.SyntaxKind.AmpersandAmpersandToken) return cond(e.left, false) ? "" : cond(e.left, true) ? exprText(e.right, consts, cond) : `${exprText(e.left, consts, cond)}\0${exprText(e.right, consts, cond)}`;
    if (cond && op === ts.SyntaxKind.BarBarToken) return cond(e.left, true) ? exprText(e.left, consts, cond) : cond(e.left, false) ? exprText(e.right, consts, cond) : `${exprText(e.left, consts, cond)}\0${exprText(e.right, consts, cond)}`;
  }
  if (cond && ts.isConditionalExpression(e)) return cond(e.condition, true) ? exprText(e.whenTrue, consts, cond) : cond(e.condition, false) ? exprText(e.whenFalse, consts, cond) : `${exprText(e.whenTrue, consts, cond)}\0${exprText(e.whenFalse, consts, cond)}`;
  return "\0";
}

const staticString = (node, consts) => {
  const t = exprText(node, consts);
  return t.includes("\0") ? null : t;
};

function staticSet(node, consts, sets) {
  const e = unwrap(node);
  if (!e) return null;
  if (ts.isIdentifier(e)) return sets.get(e.text) ?? null;
  const arr = ts.isArrayLiteralExpression(e) ? e : ts.isNewExpression(e) && ts.isIdentifier(unwrap(e.expression)) && unwrap(e.expression).text === "Set" && e.arguments?.[0] ? unwrap(e.arguments[0]) : null;
  if (!arr || !ts.isArrayLiteralExpression(arr)) return null;
  const items = arr.elements.map((el) => staticString(el, consts));
  return items.includes(null) ? null : new Set(items);
}

function recordConst(decl, consts, sets, reassigned) {
  if (!ts.isIdentifier(decl.name) || !decl.initializer || reassigned?.has(decl.name.text)) return;
  const text = staticString(decl.initializer, consts);
  if (text !== null) consts.set(decl.name.text, text);
  else {
    const set = staticSet(decl.initializer, consts, sets);
    if (set !== null) sets.set(decl.name.text, set);
  }
}

function moduleConsts(file) {
  const [consts, sets] = [new Map(), new Map()];
  for (const s of file.statements) if (ts.isVariableStatement(s) && (s.declarationList.flags & ts.NodeFlags.Const) !== 0) for (const d of s.declarationList.declarations) recordConst(d, consts, sets);
  return { consts, sets };
}

function collectReassigned(root) {
  const out = new Set();
  const mark = (node) => {
    const t = unwrap(node);
    if (!t) return;
    if (ts.isIdentifier(t)) out.add(t.text);
    else if (ts.isPropertyAccessExpression(t) || ts.isElementAccessExpression(t)) { const b = unwrap(t.expression); if (b && ts.isIdentifier(b)) out.add(b.text); }
    else if (ts.isObjectLiteralExpression(t)) for (const p of t.properties) mark(ts.isShorthandPropertyAssignment(p) ? p.name : ts.isPropertyAssignment(p) ? p.initializer : ts.isSpreadAssignment(p) ? p.expression : null);
    else if (ts.isArrayLiteralExpression(t)) for (const el of t.elements) mark(ts.isSpreadElement(el) ? el.expression : el);
    else if (ts.isBinaryExpression(t) && t.operatorToken.kind === ts.SyntaxKind.EqualsToken) mark(t.left);
  };
  const visit = (n) => {
    if (ts.isBinaryExpression(n) && n.operatorToken.kind >= ts.SyntaxKind.FirstAssignment && n.operatorToken.kind <= ts.SyntaxKind.LastAssignment) mark(n.left);
    else if ((ts.isPrefixUnaryExpression(n) || ts.isPostfixUnaryExpression(n)) && (n.operator === ts.SyntaxKind.PlusPlusToken || n.operator === ts.SyntaxKind.MinusMinusToken)) mark(n.operand);
    else if ((ts.isForInStatement(n) || ts.isForOfStatement(n)) && !ts.isVariableDeclarationList(n.initializer)) mark(n.initializer);
    ts.forEachChild(n, visit);
  };
  visit(root);
  return out;
}

function isNameRef(node, names, args, consts) {
  const e = unwrap(node);
  if (!e) return false;
  if (ts.isIdentifier(e)) return names.has(e.text);
  const obj = (ts.isPropertyAccessExpression(e) && e.name.text === "name") || (ts.isElementAccessExpression(e) && staticString(e.argumentExpression, consts) === "name") ? unwrap(e.expression) : null;
  return Boolean(obj && ts.isIdentifier(obj) && args.has(obj.text));
}

function addAliases(decl, names, args, consts, reassigned) {
  if (ts.isIdentifier(decl.name) && decl.initializer && !reassigned.has(decl.name.text) && isNameRef(decl.initializer, names, args, consts)) names.add(decl.name.text);
  if (!ts.isObjectBindingPattern(decl.name) || !decl.initializer) return;
  const init = unwrap(decl.initializer);
  if (!init || !ts.isIdentifier(init) || !args.has(init.text)) return;
  for (const el of decl.name.elements) {
    const key = el.propertyName ? (ts.isIdentifier(el.propertyName) ? el.propertyName.text : staticString(el.propertyName, consts)) : ts.isIdentifier(el.name) ? el.name.text : null;
    if (key === "name" && ts.isIdentifier(el.name) && !reassigned.has(el.name.text)) names.add(el.name.text);
  }
}

function evalNone(node, want, names, args, consts, sets) {
  const e = unwrap(node);
  if (!e) return false;
  if (ts.isPrefixUnaryExpression(e) && e.operator === ts.SyntaxKind.ExclamationToken) return evalNone(e.operand, !want, names, args, consts, sets);
  if (ts.isBinaryExpression(e)) {
    const op = e.operatorToken.kind;
    if (op === ts.SyntaxKind.AmpersandAmpersandToken) return want ? evalNone(e.left, true, names, args, consts, sets) && evalNone(e.right, true, names, args, consts, sets) : evalNone(e.left, false, names, args, consts, sets) || evalNone(e.right, false, names, args, consts, sets);
    if (op === ts.SyntaxKind.BarBarToken) return want ? evalNone(e.left, true, names, args, consts, sets) || evalNone(e.right, true, names, args, consts, sets) : evalNone(e.left, false, names, args, consts, sets) && evalNone(e.right, false, names, args, consts, sets);
    const eq = op === ts.SyntaxKind.EqualsEqualsEqualsToken || op === ts.SyntaxKind.EqualsEqualsToken;
    const ne = op === ts.SyntaxKind.ExclamationEqualsEqualsToken || op === ts.SyntaxKind.ExclamationEqualsToken;
    if (eq || ne) {
      const [ln, rn] = [isNameRef(e.left, names, args, consts), isNameRef(e.right, names, args, consts)];
      const [ls, rs] = [ln ? "none" : staticString(e.left, consts), rn ? "none" : staticString(e.right, consts)];
      if (ln !== rn && ls !== null && rs !== null) return (eq ? ls === rs : ls !== rs) === want;
    }
  }
  if (ts.isCallExpression(e) && e.arguments.length === 1) {
    const c = unwrap(e.expression);
    const set = ts.isPropertyAccessExpression(c) && (c.name.text === "has" || c.name.text === "includes") && isNameRef(e.arguments[0], names, args, consts) ? staticSet(c.expression, consts, sets) : null;
    if (set !== null) return set.has("none") === want;
  }
  return false;
}

function hasWrite(node, consts) {
  let found = false;
  const visit = (c) => {
    if (!c || found || ts.isFunctionLike(c) || ts.isClassLike(c)) return;
    if (ts.isCallExpression(c)) {
      const cal = unwrap(c.expression);
      const key = cal && (ts.isIdentifier(cal) ? cal.text : ts.isPropertyAccessExpression(cal) ? cal.name.text : ts.isElementAccessExpression(cal) ? staticString(cal.argumentExpression, consts) : null);
      if (key !== null && WRITE_SINKS.has(key)) return void (found = true);
    }
    ts.forEachChild(c, visit);
  };
  visit(node);
  return found;
}

const isNonZeroNum = (node) => {
  const e = unwrap(node);
  if (e && ts.isNumericLiteral(e)) return Number(e.text) !== 0;
  return Boolean(e && ts.isPrefixUnaryExpression(e) && (e.operator === ts.SyntaxKind.MinusToken || e.operator === ts.SyntaxKind.PlusToken) && ts.isNumericLiteral(unwrap(e.operand)) && Number(unwrap(e.operand).text) !== 0);
};

function alwaysRefuses(stmt, consts, allowReturn) {
  if (ts.isThrowStatement(stmt)) return !hasWrite(stmt.expression, consts);
  if (ts.isReturnStatement(stmt)) return allowReturn && Boolean(stmt.expression) && !hasWrite(stmt.expression, consts) && isNonZeroNum(stmt.expression);
  if (ts.isBlock(stmt)) for (const s of stmt.statements) { if (alwaysRefuses(s, consts, allowReturn)) return true; if (hasWrite(s, consts)) return false; }
  return ts.isIfStatement(stmt) && !hasWrite(stmt.expression, consts) && Boolean(stmt.elseStatement) && alwaysRefuses(stmt.thenStatement, consts, allowReturn) && alwaysRefuses(stmt.elseStatement, consts, allowReturn);
}

function guardedBeforeWrite(fn, nameIds, argsIds, modConsts, modSets, fns, visited, allowReturn) {
  const reassigned = collectReassigned(fn.body);
  const [args, names] = [new Set([...argsIds].filter((id) => !reassigned.has(id))), new Set([...nameIds].filter((id) => !reassigned.has(id)))];
  const [consts, sets] = [new Map(modConsts), new Map(modSets)];
  for (const s of fn.body.statements) {
    if (ts.isVariableStatement(s)) {
      for (const d of s.declarationList.declarations) {
        if (d.initializer && hasWrite(d.initializer, consts)) return false;
        if ((s.declarationList.flags & ts.NodeFlags.Const) !== 0) recordConst(d, consts, sets, reassigned);
        addAliases(d, names, args, consts, reassigned);
      }
      continue;
    }
    if (ts.isIfStatement(s)) {
      if (hasWrite(s.expression, consts)) return false;
      if ((evalNone(s.expression, true, names, args, consts, sets) && alwaysRefuses(s.thenStatement, consts, allowReturn)) || (s.elseStatement && evalNone(s.expression, false, names, args, consts, sets) && alwaysRefuses(s.elseStatement, consts, allowReturn))) return true;
    } else if (ts.isExpressionStatement(s)) {
      const e = unwrap(s.expression);
      const cal = e && ts.isCallExpression(e) && !hasWrite(e, consts) ? unwrap(e.expression) : null;
      if (cal && ts.isIdentifier(cal) && fns.has(cal.text) && !visited.has(cal.text)) {
        const helper = fns.get(cal.text);
        const hNames = new Set(e.arguments.map((a, i) => (helper.parameters[i] && ts.isIdentifier(helper.parameters[i].name) && isNameRef(a, names, args, consts) ? helper.parameters[i].name.text : null)).filter(Boolean));
        if (hNames.size > 0 && guardedBeforeWrite(helper, hNames, new Set(), modConsts, modSets, fns, new Set([...visited, cal.text]), false)) return true;
      }
    }
    if (hasWrite(s, consts)) return false;
  }
  return false;
}

export function checkThemeNew(source) {
  const file = parseSource(source);
  const fns = findFunctions(file);
  const fn = fns.get("themeNew");
  if (!fn) return ["themeNew not found"];
  const { consts, sets } = moduleConsts(file);
  const argsParam = fn.parameters.find((p) => ts.isIdentifier(p.name) && p.name.text === "args") ?? fn.parameters[0];
  return guardedBeforeWrite(fn, new Set(), new Set(argsParam && ts.isIdentifier(argsParam.name) ? [argsParam.name.text] : []), consts, sets, fns, new Set(["themeNew"]), true) ? [] : ["themeNew must refuse 'none' via immutable name guard before writing"];
}

const alwaysExits = (s) => ts.isThrowStatement(s) || ts.isReturnStatement(s) || (ts.isBlock(s) && s.statements.some(alwaysExits)) || (ts.isIfStatement(s) && Boolean(s.elseStatement) && alwaysExits(s.thenStatement) && alwaysExits(s.elseStatement));

function checkExistingBody(body, nameIds, modConsts, modSets, fns, visited, problems) {
  const reassigned = collectReassigned(body);
  for (const id of nameIds) if (reassigned.has(id)) return void problems.push(`existingTheme reassigns ${id}`);
  const empty = new Set();
  const flag = (t) => { if (NEW_HINT.test(t)) problems.push("existingTheme emits 'ardia theme new' when name === 'none'"); };
  const walk = (n, cs, ss, ns) => {
    if (!n) return;
    const cond = (expr, want) => evalNone(expr, want, ns, empty, cs, ss);
    if (ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n)) return flag(n.text);
    if (ts.isIdentifier(n)) return void (cs.has(n.text) && flag(cs.get(n.text)));
    if (ts.isTemplateExpression(n)) return flag(exprText(n, cs, cond)), void n.templateSpans.forEach((s) => walk(s.expression, cs, ss, ns));
    if (ts.isBinaryExpression(n)) {
      if (n.operatorToken.kind === ts.SyntaxKind.PlusToken) flag(exprText(n, cs, cond));
      walk(n.left, cs, ss, ns);
      if (!(n.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken && cond(n.left, false)) && !(n.operatorToken.kind === ts.SyntaxKind.BarBarToken && cond(n.left, true))) walk(n.right, cs, ss, ns);
      return;
    }
    if (ts.isConditionalExpression(n)) {
      walk(n.condition, cs, ss, ns);
      if (!cond(n.condition, false)) walk(n.whenTrue, cs, ss, ns);
      if (!cond(n.condition, true)) walk(n.whenFalse, cs, ss, ns);
      return;
    }
    if (ts.isIfStatement(n)) {
      walk(n.expression, cs, ss, ns);
      if (!cond(n.expression, false)) walk(n.thenStatement, cs, ss, ns);
      if (n.elseStatement && !cond(n.expression, true)) walk(n.elseStatement, cs, ss, ns);
      return;
    }
    if (ts.isBlock(n)) {
      const [lcs, lss, lns] = [new Map(cs), new Map(ss), new Set(ns)];
      const lcond = (expr, want) => evalNone(expr, want, lns, empty, lcs, lss);
      for (const s of n.statements) {
        if (ts.isVariableStatement(s) && (s.declarationList.flags & ts.NodeFlags.Const) !== 0) {
          for (const d of s.declarationList.declarations) {
            if (d.initializer) walk(d.initializer, lcs, lss, lns);
            if (ts.isIdentifier(d.name) && d.initializer && !reassigned.has(d.name.text)) {
              const t = exprText(d.initializer, lcs, lcond);
              if (!t.includes("\0")) lcs.set(d.name.text, t);
              else recordConst(d, lcs, lss, reassigned);
              addAliases(d, lns, empty, lcs, reassigned);
            }
          }
          continue;
        }
        walk(s, lcs, lss, lns);
        if (alwaysExits(s) || (ts.isIfStatement(s) && ((lcond(s.expression, true) && alwaysExits(s.thenStatement)) || (s.elseStatement && lcond(s.expression, false) && alwaysExits(s.elseStatement))))) break;
      }
      return;
    }
    if (ts.isSwitchStatement(n)) {
      walk(n.expression, cs, ss, ns);
      const cls = n.caseBlock.clauses;
      const [ni, di, all] = [cls.findIndex((c) => ts.isCaseClause(c) && staticString(c.expression, cs) === "none"), cls.findIndex((c) => ts.isDefaultClause(c)), cls.every((c) => ts.isDefaultClause(c) || staticString(c.expression, cs) !== null)];
      const isName = isNameRef(n.expression, ns, empty, cs);
      if (isName && ni < 0 && di < 0 && all) return;
      const matched = isName && (ni >= 0 || all);
      for (let i = isName ? (ni >= 0 ? ni : all ? di : 0) : 0; i < cls.length; i += 1) {
        if (cls[i].statements.some((s) => (walk(s, cs, ss, ns), ts.isBreakStatement(s) || alwaysExits(s))) && matched) break;
      }
      return;
    }
    if (ts.isCallExpression(n)) {
      walk(n.expression, cs, ss, ns);
      n.arguments.forEach((a) => walk(a, cs, ss, ns));
      const cal = unwrap(n.expression);
      if (cal && ts.isIdentifier(cal) && fns.has(cal.text) && !visited.has(cal.text)) {
        const helper = fns.get(cal.text);
        const hNames = new Set(n.arguments.map((a, i) => (helper.parameters[i] && ts.isIdentifier(helper.parameters[i].name) && isNameRef(a, ns, empty, cs) ? helper.parameters[i].name.text : null)).filter(Boolean));
        checkExistingBody(helper.body, hNames, modConsts, modSets, fns, new Set([...visited, cal.text]), problems);
      }
      return;
    }
    ts.forEachChild(n, (c) => walk(c, cs, ss, ns));
  };
  walk(body, new Map(modConsts), new Map(modSets), new Set(nameIds));
}

export function checkExistingTheme(source) {
  const file = parseSource(source);
  const fns = findFunctions(file);
  const fn = fns.get("existingTheme");
  if (!fn) return ["existingTheme not found"];
  const { consts, sets } = moduleConsts(file);
  const param = fn.parameters.find((p) => ts.isIdentifier(p.name) && p.name.text === "name") ?? fn.parameters[1];
  const problems = [];
  checkExistingBody(fn.body, new Set(param && ts.isIdentifier(param.name) ? [param.name.text] : []), consts, sets, fns, new Set(["existingTheme"]), problems);
  return problems;
}

test("themeNew refuses none before writing and existingTheme omits theme new suggestion for none (#20680)", () => {
  const source = read(THEME_CLI);
  assert.deepEqual(checkThemeNew(source), []);
  assert.deepEqual(checkExistingTheme(source), []);
});

test("the theme-named-none invariant catches broken fixtures and accepts valid guards (#20680)", () => {
  const wrapNew = (body, extra = "") => `${extra}\nfunction themeNew(args: Args, where: Places, io: Io): number {\n  const name = args["name"] as string;\n  files.checkThemeName(name);\n${body}\n  return 0;\n}\n`;
  const wrapOld = (body, extra = "") => `${extra}\nfunction existingTheme(where: Places, name: string): string {\n  files.checkThemeName(name);\n  const path = where.theme(name);\n${body}\n  return path;\n}\n`;

  for (const [label, src] of [
    ["missing guard", wrapNew("mkdirs(where.themes, true, true); files.writeJson(where.theme(name), {}, false);")],
    ["guard after mkdirs", wrapNew('mkdirs(where.themes, true, true); if (name === "none") throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);')],
    ["guard after writeJson", wrapNew('files.writeJson(where.theme(name), {}, false); if (name === "none") throw new ConfigError("bad");')],
    ["inverted !==", wrapNew('if (name !== "none") throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);')],
    ["wrong literal", wrapNew('if (name === "default") throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);')],
    ["&& gated guard", wrapNew('const sourceName = args["source"] as string | undefined; if (name === "none" && sourceName !== undefined) throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);')],
    ["complain without exit", wrapNew('if (name === "none") io.complain("bad"); files.writeJson(where.theme(name), {}, false);')],
    ["return 0", wrapNew('if (name === "none") return 0; files.writeJson(where.theme(name), {}, false);')],
    ["wrong variable", wrapNew('const sourceName = args["source"] as string | undefined; if (sourceName === "none") throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);')],
    ["guard inside catch", wrapNew('try { files.readObject(where.theme(name), name); } catch { if (name === "none") throw new ConfigError("bad"); } files.writeJson(where.theme(name), {}, false);')],
    ["ignored helper return 1", wrapNew("refuseReserved(name); files.writeJson(where.theme(name), {}, false);", 'function refuseReserved(themeName: string): number { if (themeName === "none") return 1; return 0; }')],
    ["branch-reassigned alias", wrapNew('let candidate = name; if (args.source) { candidate = "base"; } if (candidate === "none") throw new Error("reserved"); mkdirs(where.themes);')],
    ["reassigned name", wrapNew('let n = args["name"] as string; n = "base"; if (n === "none") throw new Error("reserved"); mkdirs(where.themes);')],
    ["missing themeNew", "function other(): number { return 0; }"],
  ]) assert.ok(checkThemeNew(src).length > 0, `expected checkThemeNew rejection: ${label}`);

  for (const [label, src] of [
    ["baseline guard", wrapNew('if (name === "none") throw new ConfigError("bad"); mkdirs(where.themes, true, true); files.writeJson(where.theme(name), {}, false);')],
    ["reversed literal", wrapNew('if ("none" === name) throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);')],
    ["return 1", wrapNew('if (name === "none") return 1; files.writeJson(where.theme(name), {}, false);')],
    ["else throw", wrapNew('if (name !== "none") { files.writeJson(where.theme(name), {}, false); } else { throw new ConfigError("bad"); }')],
    ["Set.has", wrapNew('const RESERVED = new Set(["none"]); if (RESERVED.has(name)) throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);')],
    ["throwing helper", wrapNew("refuseReserved(name); files.writeJson(where.theme(name), {}, false);", 'function refuseReserved(themeName: string): void { if (themeName === "none") throw new ConfigError("bad"); }')],
  ]) assert.deepEqual(checkThemeNew(src), [], `expected checkThemeNew acceptance: ${label}`);

  for (const [label, src] of [
    ["unconditional hint", wrapOld('if (!exists(path)) throw new ConfigError(`no theme named ${name} (ardia theme new ${name} makes one)`);')],
    ["inverted === ternary", wrapOld('if (!exists(path)) throw new ConfigError(`no theme named ${name}${name === "none" ? ` (ardia theme new ${name} makes one)` : ""}`);')],
    ["inverted !== ternary", wrapOld('if (!exists(path)) throw new ConfigError(`no theme named ${name}${name !== "none" ? "" : ` (ardia theme new ${name} makes one)`}`);')],
    ["wrong name ternary", wrapOld('if (!exists(path)) throw new ConfigError(`no theme named ${name}${name === "default" ? "" : ` (ardia theme new ${name} makes one)`}`);')],
    ["unrelated ternary", wrapOld('if (!exists(path)) throw new ConfigError(`no theme named ${name}${exists(path) ? "" : ` (ardia theme new ${name} makes one)`}`);')],
    ["unconditional const hint", wrapOld('const hint = ` (ardia theme new ${name} makes one)`; if (!exists(path)) throw new ConfigError(`no theme named ${name}${hint}`);')],
    ["split + concatenation", wrapOld('if (!exists(path)) throw new ConfigError("no theme named " + name + " (ardia theme " + "new " + name + " makes one)");')],
    ["non-terminating if", wrapOld('if (name === "none") { where.show(path); } if (!exists(path)) throw new ConfigError(`no theme named ${name} (ardia theme new ${name} makes one)`);')],
    ["&& gated hint", wrapOld('if (!exists(path)) throw new ConfigError(`no theme named ${name}${name === "none" && ` (ardia theme new ${name} makes one)`}`);')],
    ["switch case none", wrapOld('if (!exists(path)) { switch (name) { case "none": throw new ConfigError("no theme named none (ardia theme new none makes one)"); default: throw new ConfigError("missing"); } }')],
    ["switch default hint", wrapOld('if (!exists(path)) { switch (name) { case "other": break; default: throw new ConfigError(`no theme named ${name} (ardia theme new ${name} makes one)`); } }')],
    ["reassigned name", wrapOld('name = "other"; if (!exists(path)) throw new ConfigError(`no theme named ${name}`);')],
    ["missing existingTheme", "function other(): string { return ''; }"],
  ]) assert.ok(checkExistingTheme(src).length > 0, `expected checkExistingTheme rejection: ${label}`);

  for (const [label, src] of [
    ["baseline === ternary", wrapOld('if (!exists(path)) throw new ConfigError(`no theme named ${name}${name === "none" ? "" : ` (ardia theme new ${name} makes one)`}`);')],
    ["!== ternary", wrapOld('if (!exists(path)) throw new ConfigError(`no theme named ${name}${name !== "none" ? ` (ardia theme new ${name} makes one)` : ""}`);')],
    ["const ternary hint", wrapOld('const hint = name === "none" ? "" : ` (ardia theme new ${name} makes one)`; if (!exists(path)) throw new ConfigError(`no theme named ${name}${hint}`);')],
    ["let assigned when not none", wrapOld('let hint = ""; if (name !== "none") hint = ` (ardia theme new ${name} makes one)`; if (!exists(path)) throw new ConfigError(`no theme named ${name}${hint}`);')],
    ["early throw for none", wrapOld('if (!exists(path)) { if (name === "none") throw new ConfigError(`no theme named ${name}`); throw new ConfigError(`no theme named ${name} (ardia theme new ${name} makes one)`); }')],
    ["module const after none throw", wrapOld('if (!exists(path)) { if (name === "none") throw new ConfigError(`no theme named ${name}`); throw new ConfigError(`no theme named ${name}${NEW_HINT}`); }', 'const NEW_HINT = " (ardia theme new NAME makes one)";')],
    ["switch safe case none", wrapOld('if (!exists(path)) { switch (name) { case "none": throw new ConfigError("no theme named none"); default: throw new ConfigError(`no theme named ${name} (ardia theme new ${name} makes one)`); } }')],
  ]) assert.deepEqual(checkExistingTheme(src), [], `expected checkExistingTheme acceptance: ${label}`);
});
