import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { functionBody, maskLiterals, matches, production, read, root, withoutComments } from "../../../scripts/lib/gpui-source.mjs";
import { closingBrace, topLevelArgs } from "../../../scripts/lib/rust-structure.mjs";

const SHARED = ["engine/desktop/src", "engine/chromium/src"];
const ENGINES = {
  Linux: ["engine/linux/src", ...SHARED],
  Windows: ["engine/windows/src", ...SHARED],
};

const unread = (name) => `a question named by ${name}`;

function namesPassedOn(text, name, index) {
  const helper = [...text.slice(0, index).matchAll(/\b(\w+)\(([^;{}]*)\)\s*(?:const\s*)?\{/g)].filter(([, , takes]) => new RegExp(`\\b${name}\\b`).test(takes)).at(-1);
  const calls = helper ? [...text.matchAll(new RegExp(`\\b${helper[1]}\\(\\s*(?:"(\\w+)"\\s*[,)]|([^,)]*))`, "g"))].filter((call) => call.index !== helper.index) : [];
  return calls.length ? calls.map(([, literal, passed]) => literal ?? unread(passed.trim())) : [unread(name)];
}

function asked(source) {
  const text = withoutComments(source, ".cc");
  return [...text.matchAll(/"question",\s*(?:"(\w+)"\s*\)|([A-Za-z_]\w*)\s*\)|([^;]*))/g)].flatMap(({ 1: literal, 2: name, 3: other, index }) => {
    if (literal) return [literal];
    return name ? namesPassedOn(text, name, index) : [unread(other.trim())];
  });
}

function* topLevel(code, start = 0) {
  let depth = 0;
  let angles = 0;
  for (let at = start; at < code.length; at++) {
    const ch = code[at];
    if (")]}".includes(ch)) depth--;
    if (!depth) {
      if (ch === "<" && (angles || /::\s*$/.test(code.slice(start, at)))) angles++;
      if (ch === ">" && angles && code[at - 1] !== "-") angles--;
      if (!angles) yield at;
    }
    if ("([{".includes(ch)) depth++;
  }
}

function findTopLevel(code, token, start = 0) {
  for (const at of topLevel(code, start)) if (code.startsWith(token, at)) return at;
  return -1;
}

function insidePattern(code) {
  const outer = [...topLevel(code)].map((at) => code[at]).join("");
  return /\b(?:let|for)\b(?!.*(?:=|\bin\b))/s.test(outer);
}

function inHeader(code, open) {
  const header = code.slice(0, open);
  const next = /^\s*(&&|\|\||[=!<>]=|\{)/.exec(code.slice(closingBrace(code, open) + 1))?.[1];
  return insidePattern(header) || (next === "{" ? !/^(?:if|match)\s*$/.test(header) : next !== undefined);
}

function splitTopLevel(source, separator, endsWithBlock = () => true) {
  const code = maskLiterals(source);
  const items = [];
  let from = 0;
  for (const at of topLevel(code)) {
    const ch = code[at];
    if (ch === "]" && /^\s*#\s*\[/.test(source.slice(from, at))) from = at + 1;
    const blockEnd = ch === "}" && !/^\s*(?:else\b|&&|\|\||[=!<>]?=|[.?,;{])/.test(source.slice(at + 1)) && endsWithBlock(code.slice(from, at));
    if (!blockEnd && ch !== separator) continue;
    const item = source.slice(from, blockEnd ? at + 1 : at).trim();
    if (item) items.push(item);
    from = at + 1;
  }
  const tail = source.slice(from).trim();
  if (tail) items.push(tail);
  return items;
}

function valueIsBlock(arm) {
  const arrow = findTopLevel(arm, "=>");
  const value = arm.slice(arrow + 2);
  return arrow >= 0 && /^\s*(?:'\w+\s*:\s*)?(?:(?:unsafe|const|loop)?\s*\{|(?:if|match|while|for)\b)/.test(value) && !insidePattern(value);
}

function arms(body) {
  return splitTopLevel(body, ",", valueIsBlock).map((arm) => {
    const arrow = findTopLevel(maskLiterals(arm), "=>");
    assert.ok(arrow >= 0, `cannot read match arm: ${arm}`);
    return { pattern: arm.slice(0, arrow).trim(), value: arm.slice(arrow + 2).trim() };
  });
}

const HANDLES_NONE = /^\.\s*(?:or|or_else|xor|unwrap_or\w*|map_or\w*|is_\w+)\b/;

const KEEPS_NONE = /^\.\s*(?:and|and_then)\b/;

function givesNone(suffix, at, position = 0) {
  const open = suffix.indexOf("(", at);
  const fallback = topLevelArgs(suffix.slice(open, findTopLevel(suffix, ")", open) + 1))[position] ?? "";
  return outcomes(fallback.replace(/^(?:move\s+)?\|[^|]*\|\s*(?:->[^{]*)?/, "")).every((path) => path.refuses);
}

function withPostfix(paths, suffix) {
  for (const at of topLevel(suffix)) {
    if (suffix[at] === "?") paths = paths.map((path) => path.refuses ? { ...path, exits: true } : path);
    if (suffix[at] !== ".") continue;
    const call = suffix.slice(at);
    const keeps = KEEPS_NONE.test(call);
    if (!keeps && !HANDLES_NONE.test(call)) continue;
    const none = givesNone(suffix, at);
    const otherwise = keeps ? none : /^\.\s*map_or/.test(call) && givesNone(suffix, at, 1);
    paths = paths.map((path) => path.exits ? path : { ...path, refuses: path.refuses ? keeps || none : otherwise });
  }
  return paths;
}

function outcomes(expr) {
  expr = expr.replace(/^let\b[^=]*=\s*(?=return\b)/, "");
  if (/^return\b/.test(expr)) {
    return outcomes(expr.slice(6).trim()).map((path) => ({ ...path, exits: true }));
  }
  const none = /^(?:Option(?:::<[^>]*>)?::)?None\b/.exec(expr);
  if (none) return withPostfix([{ exits: false, refuses: true }], maskLiterals(expr.slice(none[0].length)));
  if (!/^(?:\{|match\b|if\b)/.test(expr)) return [{ exits: false, refuses: false }];
  const code = maskLiterals(expr);
  let end = 0;
  for (const at of topLevel(code)) if (code[at] === "}") end = at + 1;
  assert.ok(end, `cannot read expression: ${expr}`);
  return withPostfix(branchOutcomes(expr.slice(0, end)), code.slice(end));
}

function branchOutcomes(expr) {
  if (expr.startsWith("{")) {
    const statements = splitTopLevel(expr.slice(1, -1), ";");
    const exits = [];
    for (const [i, statement] of statements.entries()) {
      const paths = outcomes(statement);
      if (i === statements.length - 1 || paths.every((path) => path.exits)) return exits.concat(paths);
      exits.push(...paths.filter((path) => path.exits));
    }
  } else {
    const code = maskLiterals(expr);
    let open = findTopLevel(code, "{");
    while (open >= 0 && inHeader(code, open)) open = findTopLevel(code, "{", closingBrace(code, open) + 1);
    assert.ok(open >= 0, `cannot read branches: ${expr}`);
    const condition = expr.slice(0, open).replace(/^(?:match|if)\s*/, "").trimEnd();
    if (/^\(\s*return\b/.test(condition)) return outcomes(condition.slice(1, -1).trim());
    const exits = [];
    if (!condition) {
      const end = closingBrace(code, open) + 1;
      const paths = outcomes(expr.slice(open, end));
      if (paths.every((path) => path.exits)) return paths;
      exits.push(...paths.filter((path) => path.exits));
      open = findTopLevel(code, "{", end);
      assert.ok(open >= 0, `cannot read branches: ${expr}`);
    }
    const close = closingBrace(code, open);
    if (expr.startsWith("if")) {
      const otherwise = expr.slice(close + 1).trim().replace(/^else\s*/, "");
      return exits.concat(outcomes(expr.slice(open, close + 1)), outcomes(otherwise));
    }
    for (const { pattern, value } of arms(expr.slice(open + 1, close))) {
      const guard = maskLiterals(pattern).match(/\bif\b(.*)/s)?.[1] ?? "";
      const block = findTopLevel(guard, "{");
      if (block >= 0) exits.push(...outcomes(guard.slice(block)).filter((path) => path.exits));
      exits.push(...outcomes(value));
    }
    return exits;
  }
  return [{ exits: false, refuses: false }];
}

const STATE_LOCK = /\bself\s*\.\s*state\s*\.\s*(?:try_)?lock\s*\(/;

function handlers(body) {
  const found = [];
  const statements = splitTopLevel(body.slice(1, -1), ";");
  let locked = false;
  for (const [i, statement] of statements.entries()) {
    const code = maskLiterals(statement);
    const head = /^(?:return\s+)?(?:Some\s*\(\s*)?match\b/.exec(code);
    const open = head ? findTopLevel(code, "{", head[0].length) : -1;
    const lock = code.search(STATE_LOCK);
    const beforeLock = !locked && (lock < 0 || lock > open);
    locked ||= lock >= 0;
    if (open < 0) continue;
    const close = closingBrace(code, open);
    const tail = i === statements.length - 1 && !/;\s*}$/.test(body);
    const returned = (tail || code.startsWith("return")) && !STATE_LOCK.test(code.slice(close + 1));
    for (const { pattern, value } of arms(statement.slice(open + 1, close))) {
      if (/\bif\b/.test(maskLiterals(pattern))) continue;
      const names = matches(pattern, /"(\w+)"/g);
      if (!names.length) continue;
      const paths = outcomes(value);
      const refuses = paths.every((path) => path.refuses);
      const exits = returned || paths.every((path) => path.exits);
      const early = beforeLock && exits && !STATE_LOCK.test(maskLiterals(value));
      for (const name of names) found.push({ name, refuses, early });
    }
  }
  return found;
}

function unanswered(questions, { desktop, policy }) {
  const own = handlers(functionBody(desktop, "answer") ?? "");
  const shared = ["decide", "answer_json"].flatMap((fn) => handlers(functionBody(policy, fn) ?? ""));
  return questions.filter((name) => {
    const early = name === "holdsTerminate";
    const answers = (early ? own : [...own, ...shared]).filter((arm) => arm.name === name);
    return !answers.length || answers.some((arm) => arm.refuses || (early && !arm.early));
  });
}

const code = { desktop: production(read("crates/engine/src/desktop/host_questions.rs")), policy: production(read("crates/engine/src/policy.rs")) };

test("the app answers every question the Linux and Windows engines ask, since no answer counts as a no (#18597)", () => {
  const questionsOf = (folders) => {
    const sources = execFileSync("git", ["-C", root, "grep", "-lE", "\"question\",", "--", ...folders], { encoding: "utf8" }).trim().split("\n");
    return [...new Set(sources.flatMap((path) => asked(read(path))))].sort();
  };
  const [linux, windows] = [questionsOf(ENGINES.Linux), questionsOf(ENGINES.Windows)];
  for (const name of ["dialogParent", "handleKey", "holdsTerminate", "preHandleKey", "swipeBack"]) assert.ok(linux.includes(name), `Linux asks ${name}`);
  for (const name of ["extensionActionShortcut", "handleKey", "swipeBack"]) assert.ok(windows.includes(name), `Windows asks ${name}`);
  assert.deepEqual(unanswered(linux, code), [], "Linux");
  assert.deepEqual(unanswered(windows, code), [], "Windows");
});

test("the question check reads names on the next line and through a helper, and reports one it can't read", () => {
  assert.deepEqual(asked('question.Set("question",\n    "holdsTerminate");'), ["holdsTerminate"]);
  const helper = 'bool AskKey(const char* name, int at) {\n  question.Set("question", name);\n}\n';
  assert.deepEqual(asked(`${helper}AskKey("handleKey", 1);\nAskKey(\n    "preHandleKey", 2);`), ["handleKey", "preHandleKey"]);
  assert.deepEqual(asked(`${helper}AskKey("handleKey", 1);\nAskKey(chosen, 2);\nAskKey(up ? "a" : "b", 3);`), ["handleKey", "a question named by chosen", 'a question named by up ? "a" : "b"']);
  assert.deepEqual(asked(helper), ["a question named by name"]);
  assert.deepEqual(asked('question.Set("question", std::string("linkToCopy"));\nquestion.Set("question", up ? "a" : "b");'), ['a question named by std::string("linkToCopy"))', 'a question named by up ? "a" : "b")']);
  assert.deepEqual(unanswered(asked(helper), code), ["a question named by name"]);
});

test("the question check notices one that is refused or unknown, wherever it would be answered", () => {
  const refuse = (file, arm, refusal) => {
    const edited = code[file].replace(arm, refusal);
    assert.notEqual(edited, code[file], refusal);
    return { ...code, [file]: edited };
  };
  const held = /Some\("holdsTerminate"\) => \{[^}]*\}/;
  for (const none of ["return None,", "{\n                let policy = self.policy.read().clone();\n                return None;\n            }", "{ drop(payload); return None; }", "{ if busy { log(); } None }", "{ note(); None }", "{ match kind { _ => return None, } }", "{ match kind { Kind::A => None, _ => match other { _ => None } } }"]) {
    assert.deepEqual(unanswered(["dialogParent", "holdsTerminate"], refuse("desktop", held, `Some("holdsTerminate") => ${none}`)), ["holdsTerminate"], none);
  }
  for (const name of ["handleKey", "preHandleKey", "extensionActionShortcut", "swipeBack"]) {
    const arm = new RegExp(`"${name}" =>`);
    assert.deepEqual(unanswered(["dialogParent", name], refuse("policy", arm, `"${name}" => return None, "was" =>`)), [name]);
    assert.deepEqual(unanswered(["dialogParent", name], refuse("policy", arm, '"was" =>')), [name]);
  }
  for (const answer of ["{ if busy { return None; } return Some(held()); }", '{ match kind { Kind::A => return None, _ => return Some(held()), } }\n            Some("later") => { drop(payload); return None; }']) {
    assert.deepEqual(unanswered(["dialogParent", "holdsTerminate"], refuse("desktop", held, `Some("holdsTerminate") => ${answer}`)), [], answer);
  }
  assert.deepEqual(unanswered(["dialogParent", "holdsTerminate"], refuse("desktop", held, "")), ["holdsTerminate"], "the shared policy is out of reach while the app is busy");
  assert.deepEqual(unanswered(["dialogParent", "somethingNew"], code), ["somethingNew"]);
  const policy = code.policy.replace("Some(match question", "return Some(match question");
  assert.notEqual(policy, code.policy);
  assert.deepEqual(unanswered(["handleKey", "preHandleKey", "swipeBack"], { ...code, policy }), []);
});

test("a question is refused only when every match arm refuses, including braced arms (#18793)", () => {
  const check = (body) => unanswered(["handleKey"], {
    policy: `fn decide() { match name { "handleKey" => ${body}, _ => return None } }`,
    desktop: "",
  });
  for (const refusal of [
    "match listening() { true => None, false => None }.or(None)?",
    "match listening() { true => None, false => None }.or_else(|| { None })?",
    "{ None }.xor(Option::None)?",
    "{ None }.map_or(None, |held| Some(held))?",
    "match listening() { true => None, false => None }.map(|_: ()| false)?",
    "{ None }.and_then(|x| x.or(Some(false)))?",
    "None.or(Some(false)).and(None)?",
    "{ None }.or(Some(false)).and_then(|_| None)?",
    "{ None }.or(Some(false)).map_or(Some(true), |_| None)?",
    "match listening() { true => Some(true), false => None }.or(Some(false)).and(None)?",
    "{ if std::iter::once(()).any(|_| { return false; }) {} return None; }",
    "match kind { _ if items.any(|_| { return false; }) => return None, _ => return None }",
    "match () { _ => { None } }?",
    "match () { _ => { return None; } }.unwrap_or(false)",
    "{ #[allow(clippy::needless_return)] return None; }",
    "match kind { _ => { return None; } }",
    "{ match kind { A => { log(); return None; } _ => { None } } }",
    "return match kind { A => None, _ => match other { _ => { None } } }",
    "match Result::<(), ()>::Ok(()) { _ => { if busy { return None; } else { return None; } } }",
  ]) assert.deepEqual(check(refusal), ["handleKey"], refusal);
  for (const answer of [
    "match listening() { true => None, false => None }.or(Some(false))?",
    "match listening() { true => None, false => None }.or_else(|| { Some(false) })?",
    "{ None }.or(None).unwrap_or(false)",
    "None.or(Some(false))?",
    "None.or(Some(false)).and(Some(true))?",
    "None.or(Some(false)).and(None).or(Some(true))?",
    "{ None }.or(Some(false)).and_then(|held| Some(held))?",
    "{ None }.map_or(Some(false), |_| None)?",
    "if listening() { None } else { return None; }.unwrap_or(false)",
    "match kind { _ => None }.filter(ready).or_else(fallback)?",
    "match () { _ => { None } }.unwrap_or(false)",
    "{ None }.unwrap_or(false)",
    "helper::<Result<bool, ()>>()",
    "match kind { A => { return None; } _ => { return Some(true); } }",
    "match { if ready { return Some(true); } kind } { _ => { return None; } }",
    "{ match kind { A => { if ready { return Some(true); } return None; }, _ => None } }",
  ]) assert.deepEqual(check(answer), [], answer);
});

test("braces in a pattern, a guard or a condition don't end a match arm (#18793)", () => {
  const check = (body) => unanswered(["handleKey"], {
    policy: `fn decide() { match name { "handleKey" => ${body}, _ => return None } }`,
    desktop: "",
  });
  for (const pattern of [
    "KeyEvent { characters, .. } if !characters.is_empty()",
    "KeyEvent { key: Key { code, .. }, .. } if code",
    "KeyEvent { a, .. } | Other { a }",
    "KeyEvent { a, .. } if { let b = a; b }",
    "KeyEvent { a, .. } if match a { 1 => true, _ => false }",
    "_ if unsafe { ready() } && other",
    "_ if let KeyEvent { a, .. } = event",
  ]) {
    assert.deepEqual(check(`match key_event(question)? { ${pattern} => listening(), _ => None }`), [], pattern);
    assert.deepEqual(check(`match key_event(question)? { ${pattern} => { return None; } _ => None }`), ["handleKey"], pattern);
  }
  for (const head of ["if let KeyEvent { a, .. } = event", "if let A { x } | B { x } = event", "if let A = a && let B { x } = b", "if unsafe { ready() } && other", "if unsafe { ready() }"]) {
    for (const [body, missing] of [[`${head} { None } else { Some(held()) }`, []], [`${head} { None } else { None }`, ["handleKey"]]]) {
      assert.deepEqual(check(body), missing, body);
      assert.deepEqual(check(`match kind { A => ${body} _ => None }`), missing, body);
    }
  }
  assert.deepEqual(check("match kind { A => Weight { a: 1 } + other, _ => None }"), []);
});

test("holdsTerminate must return before the desktop tries to lock state (#18793)", () => {
  const lock = "let state = self.state.try_lock()?;";
  const dispatch = (body) => `match name { Some("holdsTerminate") => { ${body} } _ => {} }`;
  const answer = "return Some(held());";
  const check = (body) => unanswered(["holdsTerminate"], { ...code, desktop: `fn answer() { ${body} }` });
  assert.deepEqual(check(`${dispatch(answer)} ${lock}`), []);
  assert.deepEqual(check(`let msg = "self.state.try_lock()"; ${dispatch(answer)} ${lock}`), []);
  assert.deepEqual(check('match name { Some("holdsTerminate") => Some(held()), _ => None }'), []);
  const wrapped = 'Some(match name { Some("holdsTerminate") => held(), _ => return None })';
  assert.deepEqual(check(wrapped), []);
  assert.deepEqual(check(`return ${wrapped};`), []);
  const mapped = 'match name { Some("holdsTerminate") => Some(held()), _ => None }.map(Value::Bool)';
  for (const early of [mapped, `return ${mapped};`, wrapped.replace(" })", " }).map(Value::Bool)"), `${mapped.replace("Some(held())", "return Some(held())")}.or_else(|| self.state.try_lock())`]) assert.deepEqual(check(early), [], early);
  for (const late of [
    `${wrapped}; ${lock}`,
    `${mapped}; ${lock}`,
    `${mapped}.and_then(|_| self.state.try_lock())`,
    `return ${mapped}.and_then(|_| self.state.try_lock());`,
    `${lock} ${dispatch(answer)}`,
    `${dispatch(answer).replace("=>", "if ready =>")} ${lock}`,
    dispatch(`${lock} ${answer}`),
    `${dispatch("if ready { return Some(held()); }")} ${lock}`,
    `if ready { ${dispatch(answer)} } ${lock}`,
  ]) assert.deepEqual(check(late), ["holdsTerminate"], late);
});
