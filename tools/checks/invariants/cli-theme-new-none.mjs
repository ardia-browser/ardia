import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");
const THEME_CLI = "plugins/cli/ts/src/theme-cli.ts";
const NEW_HINT = /\bardia\s+theme\s+new\b/i;
const LIST_HINT = /\bardia\s+theme\s+new\s+NAME\b/;
const parse = (src) => ts.createSourceFile(THEME_CLI, src, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
const unwrap = (n) => { while (n && (ts.isParenthesizedExpression(n) || ts.isNonNullExpression(n) || ts.isAsExpression(n) || ts.isSatisfiesExpression?.(n) || ts.isTypeAssertionExpression?.(n))) n = n.expression; return n; };
const lit = (n, want) => { const e = unwrap(n); return Boolean(e && (ts.isStringLiteral(e) || ts.isNoSubstitutionTemplateLiteral(e)) && (want === undefined || e.text === want)); };
const isArgsName = (n, argsId) => { const e = unwrap(n); const b = e && (ts.isPropertyAccessExpression(e) ? e.name.text === "name" && unwrap(e.expression) : ts.isElementAccessExpression(e) ? lit(e.argumentExpression, "name") && unwrap(e.expression) : null); return Boolean(argsId && b && ts.isIdentifier(b) && b.text === argsId); };
const isNoneCmp = (n, nameId, argsId, neg = false) => {
  const e = unwrap(n);
  if (!e) return false;
  if (ts.isPrefixUnaryExpression(e) && e.operator === ts.SyntaxKind.ExclamationToken) return isNoneCmp(e.operand, nameId, argsId, !neg);
  if (!ts.isBinaryExpression(e)) return false;
  const op = e.operatorToken.kind;
  if (!(neg ? op === ts.SyntaxKind.ExclamationEqualsEqualsToken || op === ts.SyntaxKind.ExclamationEqualsToken : op === ts.SyntaxKind.EqualsEqualsEqualsToken || op === ts.SyntaxKind.EqualsEqualsToken)) return false;
  const isName = (x) => { const u = unwrap(x); return Boolean(u && ((nameId && ts.isIdentifier(u) && u.text === nameId) || isArgsName(u, argsId))); };
  return (isName(e.left) && lit(e.right, "none")) || (lit(e.left, "none") && isName(e.right));
};
const throwsOnly = (s) => ts.isThrowStatement(s) || (ts.isBlock(s) && s.statements.length === 1 && ts.isThrowStatement(s.statements[0]));
const findFn = (file, name) => {
  for (const s of file.statements) {
    if (ts.isFunctionDeclaration(s) && s.name?.text === name && s.body) return s;
    if (ts.isVariableStatement(s)) for (const d of s.declarationList.declarations) {
      const i = d.initializer && unwrap(d.initializer);
      if (ts.isIdentifier(d.name) && d.name.text === name && i && (ts.isArrowFunction(i) || ts.isFunctionExpression(i)) && ts.isBlock(i.body)) return i;
    }
  }
  return null;
};

export function checkThemeNew(source) {
  const fn = findFn(parse(source), "themeNew");
  if (!fn) return ["themeNew not found"];
  const argsId = fn.parameters[0] && ts.isIdentifier(fn.parameters[0].name) ? fn.parameters[0].name.text : null;
  let nameId = null;
  for (const s of fn.body.statements) {
    if (nameId === null && ts.isVariableStatement(s) && (s.declarationList.flags & ts.NodeFlags.Const) !== 0 && s.declarationList.declarations.length === 1) {
      const d = s.declarationList.declarations[0];
      if (ts.isIdentifier(d.name) && d.initializer && isArgsName(d.initializer, argsId)) { nameId = d.name.text; continue; }
      const init = d.initializer && unwrap(d.initializer);
      if (ts.isObjectBindingPattern(d.name) && d.name.elements.length === 1 && init && ts.isIdentifier(init) && init.text === argsId) {
        const el = d.name.elements[0];
        const key = el.propertyName ? (ts.isIdentifier(el.propertyName) ? el.propertyName.text : null) : ts.isIdentifier(el.name) ? el.name.text : null;
        if (key === "name" && !el.initializer && !el.dotDotDotToken && ts.isIdentifier(el.name)) { nameId = el.name.text; continue; }
      }
    }
    if (nameId && ts.isExpressionStatement(s)) {
      const e = unwrap(s.expression);
      const c = e && ts.isCallExpression(e) && e.arguments.length === 1 && unwrap(e.arguments[0]);
      const cal = e && ts.isCallExpression(e) ? unwrap(e.expression) : null;
      const isCheck = cal && ((ts.isIdentifier(cal) && cal.text === "checkThemeName") || (ts.isPropertyAccessExpression(cal) && cal.name.text === "checkThemeName" && ts.isIdentifier(unwrap(cal.expression)) && unwrap(cal.expression).text === "files"));
      if (isCheck && c && ts.isIdentifier(c) && c.text === nameId) continue;
    }
    if (ts.isIfStatement(s) && isNoneCmp(s.expression, nameId, argsId, false) && throwsOnly(s.thenStatement)) return [];
    return ["themeNew must guard name === 'none' with throw before any other statement"];
  }
  return ["themeNew must guard name === 'none' with throw before any other statement"];
}

export function checkExistingTheme(source) {
  const file = parse(source);
  const fn = findFn(file, "existingTheme");
  if (!fn) return ["existingTheme not found"];
  const param = fn.parameters.find((p) => ts.isIdentifier(p.name) && p.name.text === "name") ?? fn.parameters[1];
  if (!param || !ts.isIdentifier(param.name)) return ["existingTheme name parameter not found"];
  const nameId = param.name.text;
  const problems = [];
  const checkTarget = (n) => {
    const t = unwrap(n);
    if (!t) return;
    if (ts.isIdentifier(t) && t.text === nameId) problems.push(`existingTheme reassigns ${nameId}`);
    else if (ts.isObjectLiteralExpression(t)) for (const p of t.properties) checkTarget(ts.isShorthandPropertyAssignment(p) ? p.name : ts.isPropertyAssignment(p) ? p.initializer : ts.isSpreadAssignment(p) ? p.expression : null);
    else if (ts.isArrayLiteralExpression(t)) for (const el of t.elements) checkTarget(ts.isSpreadElement(el) ? el.expression : el);
    else if (ts.isBinaryExpression(t) && t.operatorToken.kind === ts.SyntaxKind.EqualsToken) checkTarget(t.left);
  };
  const scanName = (n) => {
    if ((ts.isVariableDeclaration(n) || ts.isBindingElement(n) || ts.isParameter(n) || ts.isFunctionDeclaration(n) || ts.isFunctionExpression(n) || ts.isClassDeclaration(n)) && n.name && ts.isIdentifier(n.name) && n.name.text === nameId) problems.push(`existingTheme shadows ${nameId}`);
    if (ts.isBinaryExpression(n) && n.operatorToken.kind >= ts.SyntaxKind.FirstAssignment && n.operatorToken.kind <= ts.SyntaxKind.LastAssignment) checkTarget(n.left);
    if ((ts.isPrefixUnaryExpression(n) || ts.isPostfixUnaryExpression(n)) && (n.operator === ts.SyntaxKind.PlusPlusToken || n.operator === ts.SyntaxKind.MinusMinusToken)) checkTarget(n.operand);
    if ((ts.isForInStatement(n) || ts.isForOfStatement(n)) && !ts.isVariableDeclarationList(n.initializer)) checkTarget(n.initializer);
    if (ts.isIdentifier(n) && n.text === "themeList") problems.push("existingTheme calls themeList");
    ts.forEachChild(n, scanName);
  };
  scanName(fn.body);
  if (problems.length) return problems;
  const flat = (n, cs, prune = true) => {
    const e = unwrap(n);
    if (!e) return "\0";
    if (ts.isStringLiteral(e) || ts.isNoSubstitutionTemplateLiteral(e)) return e.text;
    if (ts.isIdentifier(e)) return cs.get(e.text) ?? "\0";
    if (ts.isTemplateExpression(e)) return e.head.text + e.templateSpans.map((s) => flat(s.expression, cs, prune) + s.literal.text).join("");
    if (ts.isBinaryExpression(e) && e.operatorToken.kind === ts.SyntaxKind.PlusToken) return flat(e.left, cs, prune) + flat(e.right, cs, prune);
    if (ts.isConditionalExpression(e)) return prune && isNoneCmp(e.condition, nameId, null, false) ? flat(e.whenTrue, cs, prune) : prune && isNoneCmp(e.condition, nameId, null, true) ? flat(e.whenFalse, cs, prune) : `${flat(e.whenTrue, cs, prune)}\0${flat(e.whenFalse, cs, prune)}`;
    return "\0";
  };
  const modConsts = new Map();
  for (const s of file.statements) if (ts.isVariableStatement(s) && (s.declarationList.flags & ts.NodeFlags.Const) !== 0) for (const d of s.declarationList.declarations) if (ts.isIdentifier(d.name) && d.initializer) { const t = flat(d.initializer, modConsts, false); if (!t.includes("\0")) modConsts.set(d.name.text, t); }
  const drop = (b, m) => { if (!b) return; if (ts.isIdentifier(b)) m.delete(b.text); else for (const el of b.elements ?? []) drop(el.name, m); };
  const scanOutside = (n, inList, cs) => {
    if (ts.isBlock(n) || ts.isCaseClause(n) || ts.isDefaultClause(n)) {
      const lcs = new Map(cs);
      for (const s of n.statements) {
        if (ts.isVariableStatement(s)) {
          for (const d of s.declarationList.declarations) {
            if (!ts.isIdentifier(d.name)) scanOutside(d.name, inList, lcs);
            drop(d.name, lcs);
            if (d.initializer) scanOutside(d.initializer, inList, lcs);
            if ((s.declarationList.flags & ts.NodeFlags.Const) !== 0 && ts.isIdentifier(d.name) && d.initializer) { const t = flat(d.initializer, lcs, false); if (!t.includes("\0")) lcs.set(d.name.text, t); }
          }
          continue;
        }
        scanOutside(s, inList, lcs);
      }
      return;
    }
    if (ts.isFunctionLike(n) && n.body) {
      const fcs = new Map(cs);
      for (const p of n.parameters) {
        if (!ts.isIdentifier(p.name)) scanOutside(p.name, inList, fcs);
        if (p.initializer) scanOutside(p.initializer, inList, fcs);
        drop(p.name, fcs);
      }
      return scanOutside(n.body, inList, fcs);
    }
    if (ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n) || ts.isTemplateExpression(n) || (ts.isBinaryExpression(n) && n.operatorToken.kind === ts.SyntaxKind.PlusToken)) {
      const t = flat(n, cs, false);
      if (NEW_HINT.test(t) && !(inList && LIST_HINT.test(t))) return void problems.push(inList ? "themeList has dynamic ardia theme new hint" : "helper contains ardia theme new hint");
    }
    ts.forEachChild(n, (c) => scanOutside(c, inList, cs));
  };
  for (const s of file.statements) if (s !== fn && !(ts.isVariableStatement(s) && s.declarationList.declarations.some((d) => d.initializer && unwrap(d.initializer) === fn))) scanOutside(s, ts.isFunctionDeclaration(s) && s.name?.text === "themeList", modConsts);
  const hasCall = (n) => { let f = false; const v = (c) => { if (f) return; if (ts.isCallExpression(c) || ts.isNewExpression(c)) return void (f = true); ts.forEachChild(c, v); }; v(n); return f; };
  const exprHint = (n, hs, cs) => {
    if (!n) return false;
    if (ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n)) return NEW_HINT.test(n.text);
    if (ts.isIdentifier(n)) return hs.has(n.text) || (cs.has(n.text) && NEW_HINT.test(cs.get(n.text)));
    if (ts.isTemplateExpression(n)) return NEW_HINT.test(flat(n, cs)) || n.templateSpans.some((s) => exprHint(s.expression, hs, cs));
    if (ts.isBinaryExpression(n)) {
      const op = n.operatorToken.kind;
      if (op === ts.SyntaxKind.PlusToken && NEW_HINT.test(flat(n, cs))) return true;
      return exprHint(n.left, hs, cs) || (!(op === ts.SyntaxKind.AmpersandAmpersandToken && isNoneCmp(n.left, nameId, null, true)) && !(op === ts.SyntaxKind.BarBarToken && isNoneCmp(n.left, nameId, null, false)) && exprHint(n.right, hs, cs));
    }
    if (ts.isConditionalExpression(n)) return exprHint(n.condition, hs, cs) || (!isNoneCmp(n.condition, nameId, null, true) && exprHint(n.whenTrue, hs, cs)) || (!isNoneCmp(n.condition, nameId, null, false) && exprHint(n.whenFalse, hs, cs));
    let f = false; ts.forEachChild(n, (c) => { if (!f && exprHint(c, hs, cs)) f = true; }); return f;
  };
  const exits = (s) => ts.isThrowStatement(s) || ts.isReturnStatement(s) || (ts.isBlock(s) && s.statements.some(exits));
  const walkStmts = (stmts, lh, lc, canBreak) => {
    for (const s of stmts) {
      if (ts.isVariableStatement(s)) {
        for (const d of s.declarationList.declarations) {
          if (!ts.isIdentifier(d.name) && exprHint(d.name, lh, lc)) problems.push("existingTheme emits 'ardia theme new' when name === 'none'");
          drop(d.name, lh);
          drop(d.name, lc);
          if ((s.declarationList.flags & ts.NodeFlags.Const) !== 0 && ts.isIdentifier(d.name) && d.initializer && !hasCall(d.initializer)) { if (exprHint(d.initializer, lh, lc)) lh.add(d.name.text); else { const t = flat(d.initializer, lc); if (!t.includes("\0")) lc.set(d.name.text, t); } }
          else if (d.initializer && exprHint(d.initializer, lh, lc)) problems.push("existingTheme emits 'ardia theme new' when name === 'none'");
        }
        continue;
      }
      walk(s, lh, lc);
      if (canBreak && (exits(s) || (ts.isIfStatement(s) && ((isNoneCmp(s.expression, nameId, null, false) && exits(s.thenStatement)) || (s.elseStatement && isNoneCmp(s.expression, nameId, null, true) && exits(s.elseStatement)))))) break;
    }
  };
  const walk = (n, hs, cs) => {
    if (!n) return;
    if (ts.isBlock(n)) return walkStmts(n.statements, new Set(hs), new Map(cs), true);
    if (ts.isIfStatement(n)) { if (exprHint(n.expression, hs, cs)) problems.push("existingTheme emits 'ardia theme new' when name === 'none'"); if (!isNoneCmp(n.expression, nameId, null, true)) walk(n.thenStatement, hs, cs); if (n.elseStatement && !isNoneCmp(n.expression, nameId, null, false)) walk(n.elseStatement, hs, cs); return; }
    if (ts.isThrowStatement(n) || ts.isReturnStatement(n) || ts.isExpressionStatement(n)) return void (n.expression && exprHint(n.expression, hs, cs) && problems.push("existingTheme emits 'ardia theme new' when name === 'none'"));
    if (ts.isSwitchStatement(n)) { if (exprHint(n.expression, hs, cs)) problems.push("existingTheme emits 'ardia theme new' when name === 'none'"); walkStmts(n.caseBlock.clauses.flatMap((cl) => [...cl.statements]), new Set(hs), new Map(cs), false); return; }
    ts.forEachChild(n, (c) => walk(c, hs, cs));
  };
  walk(fn.body, new Set(), new Map(modConsts));
  return problems;
}

test("themeNew refuses none before writing and existingTheme omits theme new suggestion for none (#20680)", () => {
  const source = read(THEME_CLI);
  assert.deepEqual(checkThemeNew(source), []);
  assert.deepEqual(checkExistingTheme(source), []);
});

test("the theme-named-none invariant catches all reviewed bypasses and accepts valid guards (#20680)", () => {
  const wrapNew = (b) => `function themeNew(args: Args, where: Places): number {\n${b}\n return 0;\n}`;
  const wrapOld = (b, e = "") => `${e}\nfunction existingTheme(where: Places, name: string): string {\n const path = where.theme(name);\n${b}\n return path;\n}`;
  for (const [label, src] of [
    ["return 0 before guard", wrapNew('const name = args["name"]; if (name === "none") return 0; if (name === "none") throw new ConfigError("bad");')],
    ["Set.delete before guard", wrapNew('const name = args["name"]; const RESERVED = new Set(["none"]); RESERVED.delete("none"); if (RESERVED.has(name)) throw Error("reserved");')],
    ["save helper before guard", 'function save(w: Places, n: string) { files.writeJson(w.theme(n), {}, false); }\n' + wrapNew('const name = args["name"]; save(where, name); if (name === "none") throw Error("reserved");')],
    ["branch-reassigned alias", wrapNew('const name = args["name"]; let c = name; if (args.source) c = "base"; if (c === "none") throw Error("bad");')],
    ["ignored helper return 1", 'function refuse(n: string) { if (n === "none") return 1; }\n' + wrapNew('const name = args["name"]; refuse(name); files.writeJson(where.theme(name), {}, false);')],
    ["guard after mkdirs", wrapNew('const name = args["name"]; mkdirs(where.themes, true, true); if (name === "none") throw new ConfigError("bad");')],
    ["missing guard", wrapNew('const name = args["name"]; files.writeJson(where.theme(name), {}, false);')],
    ["inverted !==", wrapNew('const name = args["name"]; if (name !== "none") throw new ConfigError("bad");')],
  ]) assert.ok(checkThemeNew(src).length > 0, label);
  for (const [label, src] of [
    ["bracket name + checkThemeName", wrapNew('const name = args["name"] as string; files.checkThemeName(name); if (name === "none") throw new ConfigError("bad");')],
    ["dot name + reversed", wrapNew('const name = args.name; if ("none" === name) throw new ConfigError("bad");')],
    ["destructured name", wrapNew('const { name } = args; if (name === "none") throw new ConfigError("bad");')],
  ]) assert.deepEqual(checkThemeNew(src), [], label);
  for (const [label, src] of [
    ["arrow helper with hint", wrapOld('if (!where.found) throw Error(missingMessage(name));', 'const missingMessage = (name: string) => "ardia theme new " + name;')],
    ["module split const hint", wrapOld('if (!where.found) throw Error(missingMessage(name));', 'const A = "ardia theme "; const B = "new "; const missingMessage = (n: string) => A + B + n;')],
    ["helper local split const hint", wrapOld('throw Error(missingMessage(name));', 'function missingMessage(n: string) { const a = "ardia theme "; const b = "new "; return a + b + n; }')],
    ["helper destructured default hint", wrapOld('throw Error(missingMessage(name));', 'function missingMessage(n: string) { const { hint = "ardia theme new " + n } = {}; return hint; }')],
    ["helper destructured param default hint", wrapOld('throw Error(missingMessage());', 'function missingMessage({ hint = "ardia theme new " + n } = {}) { return hint; }')],
    ["shadowed name const", wrapOld('{ const name = "other"; if (name !== "none") throw Error("ardia theme new other"); }')],
    ["reassigned name", wrapOld('name = "other"; if (!where.found) throw Error("missing");')],
    ["unguarded const hint", wrapOld('const hint = " (ardia theme new " + name + " makes one)"; if (!where.found) throw Error("missing " + name + hint);')],
    ["switch case none const hint", wrapOld('switch (name) { case "none": const hint = "ardia theme new none"; throw Error(hint); }')],
    ["inverted ternary", wrapOld('if (!where.found) throw Error(`no theme named ${name}${name === "none" ? ` (ardia theme new ${name} makes one)` : ""}`);')],
    ["unconditional hint", wrapOld('if (!where.found) throw Error(`no theme named ${name} (ardia theme new ${name} makes one)`);')],
    ["split + concat", wrapOld('if (!where.found) throw Error("ardia theme " + "new " + name);')],
  ]) assert.ok(checkExistingTheme(src).length > 0, label);
  for (const [label, src] of [
    ["guarded const hint", wrapOld('const hint = " (ardia theme new " + name + " makes one)"; if (!where.found) throw Error("missing " + name + (name === "none" ? "" : hint));')],
    ["baseline === ternary", wrapOld('if (!exists(path)) throw new ConfigError(`no theme named ${name}${name === "none" ? "" : ` (ardia theme new ${name} makes one)`}`);')],
    ["!== ternary", wrapOld('if (!exists(path)) throw new ConfigError(`no theme named ${name}${name !== "none" ? ` (ardia theme new ${name} makes one)` : ""}`);')],
    ["early none throw", wrapOld('if (!exists(path)) { if (name === "none") throw new ConfigError("no theme named none"); throw new ConfigError(`ardia theme new ${name}`); }')],
    ["themeList static NAME hint", wrapOld('if (!exists(path)) throw new ConfigError("no theme named " + name);', 'function themeList(io: Io) { io.complain(`no themes yet (ardia theme new NAME makes one)`); }')],
  ]) assert.deepEqual(checkExistingTheme(src), [], label);
});
