import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";

const loadsPages = (type) => /\.(?:loadsPages|clearsWebsiteData)\b/.test(type);
const endOf = (code, at, open, close) => {
  for (let depth = 1; depth && at < code.length;) {
    const step = code.startsWith(open, at) ? 1 : code.startsWith(close, at) ? -1 : 0;
    depth += step;
    at += step ? open.length : 1;
  }
  return at;
};
const codeOnly = (code) => {
  const strings = [], literal = /\/\/[^\n]*|\/\*|(#*)("""|"(?=[^\n]*"))|(?<regex>(?<hashes>#+)\/(?:\\[^]|[^\\])*?\/\k<hashes>|(?<=(?:[=(,:[{?]|\b(?:return|case))\s*)\/(?![\s/*),]|=\s*[),])(?:\\.|[^\\/\n])+(?<!\s)\/)/y;
  let clean = "";
  for (let at = 0; at < code.length;) {
    const string = strings.at(-1);
    if (string?.depth === 0) {
      if (code.startsWith(string.close, at)) {
        clean += '"';
        at += string.close.length;
        strings.pop();
      } else if (code.startsWith(string.escape, at)) {
        at += string.escape.length;
        if (code[at++] !== "(") continue;
        clean += "\\(";
        string.depth++;
      } else if (code[at++] === "\n") {
        clean += "\n";
        if (!string.close.startsWith('"""')) strings.pop();
      }
      continue;
    }
    literal.lastIndex = at;
    const start = literal.exec(code);
    if (start?.[2]) {
      strings.push({ close: start[2] + start[1], escape: "\\" + start[1], depth: 0 });
      clean += '"';
      at = literal.lastIndex;
    } else if (start?.groups.regex) {
      clean += `""${start[0].replace(/[^\n]/g, "")}`;
      at = literal.lastIndex;
    } else if (start) {
      const end = start[0] === "/*" ? endOf(code, at + 2, "/*", "*/") : literal.lastIndex;
      clean += code.slice(at, end).replace(/[^\n]/g, " ");
      at = end;
    } else {
      if (string && code[at] === "(") string.depth++;
      if (string && code[at] === ")") string.depth--;
      clean += code[at++];
    }
  }
  return clean;
};
const made = /(?:\b(\w+)(?:\s*:\s*[\w.?!]+)?\s*=\s*(?:try\s+)?)?(\bwindow\.show\(\s*(?:try\s+)?)?(?:\bWKWebView(?:\.init)?\(|\b(?!window\b|Self\b)\w+\.show\(|\b(\w+)\.makeLive\()/g;
const withoutInterpolations = (code) => {
  for (let at, end; (at = code.indexOf("\\(")) >= 0; code = code.slice(0, at) + " ".repeat(end - at) + code.slice(end)) end = endOf(code, at + 2, "(", ")");
  return code;
};
const loadsItself = (type, body, page, start, end) => {
  const loaded = (code, isGiven) => [...code.matchAll(/\bload\w*\(/g)].some(({ 0: load, index }) => isGiven(index + load.length, endOf(code, index + load.length, "(", ")")));
  if (/^[?!]?\s*\.(?:load\w*|startDownload)\(/.test(body.slice(endOf(body, end, "(", ")")))) return true;
  if (loaded(body, (from, to) => from <= start && end <= to && withoutInterpolations(body.slice(from, to))[start - from] !== " ")) return true;
  const users = /@Test\b/.test(body) ? body : type;
  return Boolean(page) && (new RegExp(`\\b${page}[?!]?(?:\\.webView[?!]?)?\\s*\\.(?:load\\w*|startDownload)\\(`).test(users)
    || loaded(users, (from, to) => new RegExp(`\\b${page}\\b(?!\\s*:)`).test(withoutInterpolations(users.slice(from, to)))));
};
const named = ({ name }) => `(?<![\\w.])${name}\\b`;
const pageValue = (page) => {
  const value = `${named(page)}[?!]?(?:\\.webView\\b[?!]?)?(?:\\s*as!?\\s+[\\w.<>]+[?!]?)?`, grouped = `(?:${value}|\\(\\s*(?:${value}|\\(\\s*${value}\\s*\\))\\s*\\)[?!]?(?:\\s*as!?\\s+[\\w.<>]+[?!]?)?)`;
  return `(?:try[?!]?\\s+)?(?:#require\\(\\s*${grouped}\\s*(?:,[^()]*)?\\)|${grouped})`;
};
const withoutBodies = (code, bodies) => bodies.reduce((left, { start, end }) => left.slice(0, start) + left.slice(start, end - 1).replace(/[^\n]/g, " ") + left.slice(end - 1), code);
const ownText = (code, page) => {
  const rebound = new RegExp(`(?<func>\\bfunc\\b(?:[^{}]|\\{[^{}]*\\}(?=\\s*[,)]))*?\\b${page}\\s*:)|(?<inner>\\b(?:for|if|while)\\s(?:[^;\\n{}]|,\\s*\\n)*?)?(?:\\b(?:let|var|for|case)\\s[^=;\\n{}]*\\b${page}\\b|(?<![\\w.])${page}\\s*(?:(?:,[\\s\\w,]*)?\\bin\\b|:(?:[^(){}]|\\([^(){}]*\\))*\\)[^(){}\\n]*\\bin\\b)|\\([^()]*\\b${page}\\b[^()]*\\)\\s*in\\b|\\[[^\\]{}]*(?<![\\w.])${page}\\s*=(?!=)[^\\]{}]*\\])|(?<set>(?<![\\w.])${page}\\s*=(?!=)|\\([^()]*(?<![\\w.])${page}\\b(?!\\s*[?!]?\\.)[^()]*\\)\\s*=(?!=))`);
  const unwrapped = new RegExp(`\\b(?:let|var)\\s+${page}(?:\\s*(?::[^=;\\n{}]+)?=\\s*${pageValue({ name: page })})?(?=[^\\S\\n]*(?:[,;{}]|else\\b|$|\\n(?!\\s*[.?])))`, "g");
  for (let text = code.replace(unwrapped, (binding) => binding.replace(/[^\n]/g, " ")); ;) {
    const found = rebound.exec(text);
    if (!found) return text;
    const at = found.index, head = found.groups.func ? endOf(text, text.indexOf("(", at) + 1, "(", ")") : at;
    const block = found.groups.inner || found.groups.func ? text.indexOf("{", head) + 1 : at;
    const end = found.groups.set ? text.length : endOf(text, block || at, "{", "}");
    if (end >= text.length) return text.slice(0, at);
    text = text.slice(0, at) + text.slice(at, end - 1).replace(/[^\n]/g, " ") + text.slice(end - 1);
  }
};
const aliasesOf = (code, page, stored) => {
  const member = `(?:self|Self)\\.${page}`, whole = stored ? code.split(new RegExp(`${member}\\s*=(?!=)`), 1)[0] : code, text = ownText(whole, page);
  const found = [{ name: page, text, at: 0, direct: true }];
  if (stored) found.push({ name: member, text: new RegExp(`^(?:${page}\\s*=(?!=)|\\()`).test(whole.slice(text.length)) ? text : whole, at: 0, direct: true });
  for (const { text, at, ...source } of found) {
    const alias = new RegExp(`(?:\\b(?:let|var)\\s|(?<=(?:^|\\b(?:let|var)\\s)(?:(?!\\bfunc\\b)[^;{}])*),)\\s*(\\w+)(?:\\s*:[^=;\\n]+)?\\s*=\\s*${pageValue(source)}(?:\\s*\\?\\?[^;\\n{=<>&|]*)?(?=[^\\S\\n]*(?:[;{},]|else\\b|$|\\n(?!\\s*(?:[.?:&|+*/=<>-]|as\\b|is\\b))))`, "g");
    for (const { 0: binding, 1: name, index } of text.matchAll(alias)) {
      const from = at + index + binding.length, before = text.slice(0, index + (binding.startsWith(",") ? 1 : 0));
      const head = /\b(if|while|guard)\b(?:[^{};\n()]|\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)|,\s*\n|\n(?=\s*(?:,|&&|\|\|)))*$/.exec(before)?.[1], block = head && code.indexOf("{", from) + 1;
      const rest = head === "guard" && block ? withoutBodies(code, [{ start: block, end: endOf(code, block, "{", "}") }]) : code;
      if (!found.some((other) => other.name === name && other.at === from)) found.push({ name, text: ownText(rest.slice(from, endOf(rest, head !== "guard" && block || from, "{", "}")), name), at: from });
    }
  }
  return found;
};
const loads = ({ text, ...page }) => new RegExp(`${named(page)}[?!]?(?:\\.webView[?!]?)?\\s*\\.(?:load\\w*|startDownload)\\(`).test(text)
  || [...text.matchAll(/\bload\w*\(/g)].some(({ 0: load, index }) => new RegExp(`(?:[(,:?]|(?<![\\w\\])?!])\\[)\\s*${pageValue(page)}\\s*(?:[,)\\]]|\\?\\?|(?<=\\?[^,:]*):)`).test(withoutInterpolations(text.slice(index + load.length - 1, endOf(text, index + load.length, "(", ")")))));
const shows = (names, until) => names.some(({ text, at, ...page }) =>
  new RegExp(`\\bwindow\\.show\\(\\s*${pageValue(page)}\\s*(?:[,)]|\\?\\?)`).test(text.slice(0, Math.max(0, until - at))));
const isTest = (method) => /@Test\b/.test(method);
const bodiesOf = (code, head) => [...code.matchAll(head)].flatMap(({ 0: text, 1: name, index }) => {
  const after = index + text.length, from = text.endsWith("(") ? code.indexOf("{", endOf(code, after, "(", ")")) + 1 : after;
  const captures = text.endsWith("(") ? undefined : /^\s*\[/.exec(code.slice(from))?.[0].length, end = endOf(code, from, "{", "}");
  return from ? [{ name, body: code.slice(from, end - 1), start: captures ? endOf(code, from + captures, "[", "]") : from, end }] : [];
});
const functions = /(?<!@Test\b[^{}]*)\bfunc\s+(\w+)\s*(?:<[^(){}]*>\s*)?\(/g;
const localBodies = (code) => [...bodiesOf(code, functions), ...bodiesOf(code, /\b(?:let|var)\s+(\w+)[^={};\n]*=\s*\{/g)].filter(({ end }) => !/^\s*\(/.test(code.slice(end)));
const reachedCode = (code) => {
  let idle = localBodies(code);
  for (;;) {
    const text = withoutBodies(code, idle);
    const left = idle.filter(({ name }) => !new RegExp(`(?<!\\b(?:func|let|var)\\s+|\\.)\\b${name}\\b(?!(?<=[(,]\\s*${name})\\s*:)`).test(text));
    if (left.length === idle.length) return text;
    idle = left;
  }
};
const untilWait = (code) => {
  const at = code.search(/\bawait\b/), call = at < 0 ? undefined : /^await\s+(?:(?:self|[A-Z]\w*)\.)?\w+\(/.exec(code.slice(at))?.[0].length;
  const awaited = call ? code.slice(at, endOf(code, at + call, "(", ")")) : "";
  return at < 0 ? code : code.slice(0, at) + (/\bawait\b/.test(awaited.slice(5)) ? "" : awaited);
};
const callsHost = (type, code, local) => {
  const owner = /\b(?:struct|class|actor|enum|extension)\s+(\w+)/.exec(type)?.[1] ?? "Self";
  const methods = [...local, ...bodiesOf(type, functions)], calls = (text, { name }) => new RegExp(`(?<!\\bfunc\\s+|(?<!\\b(?:self|Self|${owner}))\\.)\\b${name}\\b\\s*[({]`).test(text);
  const hosts = methods.filter(({ body }) => /\bwindow\.show\(/.test(untilWait(body)));
  for (const host of hosts) hosts.push(...methods.filter((method) => !hosts.includes(method) && calls(untilWait(method.body), host)));
  return hosts.some((host) => calls(code, host));
};
const loadsUnshown = (type, source, page, stored, aliasOnly) => {
  const code = reachedCode(source), local = localBodies(code), early = untilWait(withoutBodies(code, local));
  return aliasesOf(code, page, stored).some((name) => !(aliasOnly && name.direct) && loads(name))
    && !shows(aliasesOf(early, page, stored), Infinity) && !callsHost(type, early, local);
};
const loadsFixture = (type, body, page, end) => loadsUnshown(type, body.slice(end), page, true, true)
  || type.split(/^ {2}\}/m).some((method) => method !== body && isTest(method) && loadsUnshown(type, method, page, true));
const unhosted = (code) => codeOnly(code).split(/^\}\s*$/m).flatMap((type) => type.split(/^ {2}\}/m).flatMap((body) =>
  [...body.matchAll(made)].flatMap(({ 0: call, 1: assigned, 2: shown, 3: live, index }) => {
    const end = index + call.length, page = live ?? assigned;
    if (shown) return [];
    const stored = page && /(?:^|\n) {2}(?:[@\w().]+ +)*(?:let|var) +$/.test(body.slice(0, index));
    const inits = stored ? bodiesOf(type, /(?<=\n {2}(?:[@\w().]+ +)*)init[?!]?\s*(?:<[^<>]*>)?\(/g).filter(({ body: setup }) => !/\bself\.init\(/.test(setup)) : [], hostedFirst = inits.length > 0 && inits.every(({ body: setup }) => /\bwindow\.show\(/.test(untilWait(setup)) || callsHost(type, untilWait(setup), []));
    if (page && !hostedFirst && (stored ? loadsFixture(type, body, page, end) : loadsUnshown(type, body.slice(end), page, false, true))) return [call.trim()];
    if (!(loadsPages(type) || loadsItself(type, body, page, index, end))) return [];
    const next = body.slice(end).split(/\bawait\b/, 1)[0];
    return page && new RegExp(`\\bwindow\\.show\\(\\s*${page}\\s*\\)`).test(next) ? [] : [call.trim()];
  })));

test("every page an iPhone runtime test loads is in a window, so WebKit doesn't suspend it (#18473)", () => {
  const files = execFileSync("git", ["-C", root, "ls-files", "-z", "--", "apps/ios/ArdiaRuntime/Tests/*.swift"], { encoding: "utf8" }).split("\0").filter(Boolean);
  assert.ok(files.filter((path) => loadsPages(read(path))).length >= 8);
  const found = files.flatMap((path) => unhosted(read(path)).map((call) => `${path}: ${call}`));
  assert.deepEqual(found, [], "show it in a PageWindow named window before the next await: WebKit may suspend a page outside a window on a busy Mac, and its load then never ends");
});

test("the window check tells a page in a window from one outside it", () => {
  const suite = (...lines) => `@Suite("a", .serialized, .loadsPages)\nstruct A {\n  @Test func b() async throws {\n${lines.map((line) => `    ${line}\n`).join("")}  }\n}\n`;
  for (const lines of [
    ["let view = WKWebView(frame: .zero, configuration: configuration)"],
    ["let view = WKWebView()", "try window.show(other)"],
    ["let view = WKWebView()", "try await load(view)", "try window.show(view)"],
    ["let view = WKWebView()", "// try window.show(view)", "try await load(view)"],
    ["let view = WKWebView()", "/* a /* b */ try window.show(view) */", "try await load(view)"],
    ["let view = WKWebView()", "try window.show(", "  other", ")"],
    ["web.show(opened)"],
    ["let tab = web.show(opened)", "try await load(tab)", "try window.show(tab)"],
    ["tab.makeLive()", "tab.load(page)"],
    ["tab.makeLive()", "try window.show(tab)", "try await load(tab)", "tab.unload()", "tab.makeLive()"],
  ]) assert.equal(unhosted(suite(...lines)).length, 1, lines.join("\n"));
  for (const lines of [
    ["let view = try window.show(WKWebView(frame: .zero, configuration: configuration))"],
    ["let view = WKWebView(frame: .zero, configuration: configuration)", "try window.show(view)", "try await load(view)"],
    ["let view = WKWebView()", "try window.show(", "  view", ")", "try await load(view)"],
    ["let view: WKWebView = WKWebView()", "try window.show(view)", "try await load(view)"],
    ["let tab = try window.show(web.show(opened))"],
    ["let tab = web.show(opened)", "// await the load", "try window.show(tab)", "try await load(tab)"],
    ["let tab = web.show(opened)", "/* await", "the load */", "try window.show(tab)", "try await load(tab)"],
    ["let tab = web.show(opened)", "/* a /* b */ await", "*/", "try window.show(tab)", "try await load(tab)"],
    ["let tab = web.show(opened)", 'log("/*")', "// /*", "try window.show(tab)", "try await load(tab)"],
    ['let tab = web.show(opened)', 'log("await \\(name(of: "the load"))")', 'log(#"await "it""#)', 'try window.show(tab)', 'try await load(tab)'],
    ['let tab = web.show(opened)', 'let page = """', '  await "it"', '  """', 'try window.show(tab)', 'try await load(tab)'],
    ['let code = "WKWebView()"', "// web.show(opened)"],
    ["let opened = try #require(model.selectedTab), tab = web.show(opened)", "let window = try PageWindow()", "try window.show(tab)"],
    ["tab.makeLive()", "let window = try PageWindow()", "try window.show(tab)", "try await load(tab)"],
    ["try Self.show(address, html, in: view)"],
  ]) assert.deepEqual(unhosted(suite(...lines)), [], lines.join("\n"));
  const plain = (...lines) => suite(...lines).replace(", .loadsPages", "");
  for (const lines of [
    ["let view = WKWebView()"],
    ["let view = WKWebView()", "try pairings.load()", "view.layoutIfNeeded()"],
    ["let tab = web.show(opened)", "try pairings.load()", "tab.expandBar()"],
    ["tab.makeLive()", "try pairings.load()"],
  ]) assert.deepEqual(unhosted(plain(...lines)), [], `loads no page: ${lines.join("\n")}`);
  for (const lines of [["let download = await WKWebView().startDownload(using: request)"], ["try await load(page, into: WKWebView())"]]) {
    assert.equal(unhosted(plain(...lines)).length, 1, lines.join("\n"));
  }
  for (const [page, create] of [["view", "let view = WKWebView()"], ["tab", "let tab = web.show(opened)"], ["tab", "tab.makeLive()"]]) {
    for (const load of [`${page}.load(request)`, `${page}.loadHTMLString(html, baseURL: nil)`, `try await load(${page}, host: name(of: site))`, `try await load(html, into: ${page})`]) {
      assert.equal(unhosted(plain(create, load, "try await wait()")).length, 1, `${create}\n${load}`);
      assert.deepEqual(unhosted(plain(create, `try window.show(${page})`, load, "try await wait()")), [], `${create}\n${load}`);
    }
  }
  const helper = (...shown) => `struct A {\n  static func browse(_ steps: (WebTab) async throws -> Void) async throws {\n    tab.makeLive()\n${shown.join("")}    try await steps(tab)\n  }\n\n  @Test func b() async throws {\n    try await Self.browse { tab in tab.load(page) }\n  }\n}\n`;
  assert.equal(unhosted(helper()).length, 1, "a helper's tab is loaded by the tests that use it");
  assert.deepEqual(unhosted(helper("    try window.show(tab)\n")), []);
  const layout = "\n  @Test func c() throws {\n    tab.makeLive()\n    tab.expandBar()\n  }\n}\n";
  assert.deepEqual(unhosted(helper("    try window.show(tab)\n").replace(/\}\n$/, layout)), [], "another test's load says nothing about a layout test");
});

const untagged = (body) => `struct A {\n  @Test func check() async throws {\n    ${body}\n  }\n}\n`;
const stored = (...methods) => `struct A {\n  let view = WKWebView()\n${methods.map((body, i) => `  @Test func check${i}() async throws {\n    ${body}\n  }`).join("\n")}\n}\n`;
const withMethods = (source, ...methods) => source.replace(/\}\n$/, `${methods.map((method) => `  ${method}\n`).join("")}}\n`);
const aliased = (body) => untagged(`let view = WKWebView(); ${body}`);
const layout = "view.layoutIfNeeded()", load = "view.load(request)", show = "try window.show(view)";
const quote = "#/\"\\/#\"/#";

for (const [name, source, expected = 1] of [
  ["load in an interpolation", untagged('log("\\(WKWebView().load(request))")')],
  ["load in a raw interpolation", untagged('log(#"\\#(WKWebView().load(request))"#)')],
  ["load in a nested interpolation", untagged('log("\\(name("\\(WKWebView().load(request))"))")')],
  ["await in an interpolation before hosting", aliased(`log("\\(await ready())"); ${show}; ${load}`)],
  ["escaped interpolation", untagged('log("escaped \\\\(WKWebView().load(request))")'), 0],
  ["plain text in a raw string", untagged('log(#"\\(WKWebView().load(request))"#)'), 0],
  ["page described in a load call's string", aliased('loadSettings("\\(view)")'), 0],
  ["page made in a load call's string", untagged('loadSettings("\\(WKWebView())")'), 0],
  ["quote in a regex", aliased(`let quote = /"/; ${load}`)],
  ["escaped delimiter in an extended regex", aliased(`let quote = ${quote}; ${load}`)],
  ["stored page loaded in a later test", stored(layout, load)],
  ["stored page loaded through self in a later test", stored(layout, "self.view.load(request)")],
  ["stored page passed to a load in a later test", stored(layout, "try await load(html, into: view)")],
  ["stored page hosted too late in a later test", stored(layout, `await ready(); ${show}; ${load}`)],
  ["stored page hosted in the later test", stored(layout, `${show}; ${load}`), 0],
  ["stored page hosted by its initializer", stored(layout, load).replace("  @Test", `  init() throws {\n    ${show}\n  }\n  @Test`), 0],
  ["stored page nobody loads", stored(layout, layout), 0],
  ["stored page hidden by a local page", stored(layout, `let view = other; ${load}`), 0],
  ["another object's page in a later test", stored(layout, "tab.view.load(request)"), 0],
  ["stored page loaded through an alias in a later test", stored(layout, "let page = view; page.load(request)")],
  ["alias load", aliased("let page = view; page.load(request)")],
  ["alias of an alias", aliased("let page = view; let last = page; last.load(request)")],
  ["alias passed to a load", aliased("let page = view; try await load(html, into: page)")],
  ["guard alias", aliased("guard let page = view else { return }; page.load(request)")],
  ["conditional alias", aliased("if let page = view { page.load(request) }")],
  ["required alias", aliased("let page = try #require(view); page.load(request)")],
  ["cast alias", aliased("let page = view as WKWebView; page.load(request)")],
  ["annotated alias", aliased("let page: Optional<WKWebView> = view; page?.load(request)")],
  ["alias hosted too late", aliased("let page = view; await ready(); try window.show(page); page.load(request)")],
  ["hosted alias", aliased("let page = view; try window.show(page); page.load(request)"), 0],
  ["alias of a hosted page", aliased(`let page = view; ${show}; page.load(request)`), 0],
  ["alias nobody loads", aliased("let page = view; page.layoutIfNeeded()"), 0],
  ["alias outside its block", aliased("do { let page = view }; page.load(request)"), 0],
  ["conditional alias outside its block", aliased("if let page = view { page.layoutIfNeeded() }; page.load(request)"), 0],
  ["reassigned alias", aliased("var page = view; page = other; page.load(request)"), 0],
  ["alias hidden by a closure parameter", aliased("let page = view; run { page in page.load(request) }"), 0],
  ["alias of a page whose child is shown", aliased("let page = view; try window.show(view.scrollView); page.load(request)")],
  ["alias shown after it is reassigned", aliased("var page = view; page.load(request); page = other; try window.show(page)")],
  ["alias shown before it is reassigned", aliased("var page = view; page.load(request); try window.show(page); page = other"), 0],
  ["alias of a hosted stored page beside a local one", "struct A {\n  let view: WKWebView\n  init() throws {\n    view = try window.show(WKWebView())\n  }\n  @Test func check() async throws {\n    let view = WKWebView(); let page = self.view; page.load(request)\n  }\n}\n", 0],
  ["stored page hosted through an alias by its initializer", stored(layout, "let page = view; page.load(request)").replace("  @Test", "  init() throws {\n    let page = view; try window.show(page)\n  }\n  @Test"), 0],
  ["page made in a load call's string beside a hosted one", untagged('loadSettings("\\(WKWebView())", try window.show(WKWebView()))'), 0],
  ["hosted alias unwrapped with a message", aliased('let page = view; try window.show(#require(page, "missing")); page.load(request)'), 0],
  ["alias after its source is reassigned", untagged("var view = WKWebView(); let page = view; view = other; page.load(request)")],
  ["alias hosted after its source is reassigned", aliased("var page = view; let copy = page; copy.load(request); page = other; try window.show(copy)"), 0],
  ["alias hosted after a block hides it", aliased("let page = view; page.load(request); do { let page = other }; try window.show(page)"), 0],
  ["alias loaded after a block hides it", aliased("let page = view; do { let page = other; try window.show(page) }; page.load(request)")],
  ["alias loaded after a loop hides it", aliased("let page = view; for page in others { page.layoutIfNeeded() }; page.load(request)")],
  ["conditional cast with a fallback", aliased("let page = view as? Subview ?? other; page.load(request)"), 0],
  ["alias hosted by a helper", aliased("let page = view; try host(page); page.load(request)").replace("  @Test", "  func host(_ shown: WKWebView) throws {\n    try window.show(shown)\n  }\n  @Test"), 0],
  ["alias hosted by a helper too late", aliased("let page = view; await ready(); try host(page); page.load(request)").replace("  @Test", "  func host(_ shown: WKWebView) throws {\n    try window.show(shown)\n  }\n  @Test")],
  ["stored page hosted by a helper in the later test", stored(layout, `try host(view); ${load}`).replace(/\}\n$/, "  func host(_ shown: WKWebView) throws {\n    try window.show(shown)\n  }\n}\n"), 0],
  ["alias beside an argument label of the same name", aliased('let page = view; open(page: URL(string: "a")); page.load(request)')],
  ["alias hosted after an argument label of the same name", aliased('let page = view; page.load(request); open(page: URL(string: "a")); try window.show(page)'), 0],
  ["alias hidden by a typed closure parameter", aliased("let page = view; run { (id: Int, page: WKWebView) throws -> Void in page.load(request) }"), 0],
  ["alias hidden by a nested function's parameter", aliased("let page = view; func open(page: WKWebView) { page.load(request) }"), 0],
  ["alias loaded after a nested function hides it", aliased("let page = view; func open(page: WKWebView) { page.reload() }; page.load(request)")],
  ["load in an extended regex's text", untagged('let pattern = #/"\\#(WKWebView().load(request))"/#'), 0],
  ["load in a longer extended regex's text", untagged("let pattern = ##/prefix\\#(WKWebView().load(request))/##"), 0],
  ["await in an extended regex's text", aliased(`let pattern = #/prefix\\#(await text())/#; ${show}; ${load}`), 0],
  ["alias loaded after a closure capture hides it", aliased("let page = view; run { [page = other] in page.layoutIfNeeded() }; page.load(request)")],
  ["alias hidden by a closure capture", aliased("let page = view; run { [page = other] in page.load(request) }"), 0],
  ["stored page loaded through self beside a local one", stored(layout, "let view = other; self.view.load(request)")],
  ["stored page hosted through self beside a local one", stored(layout, "let view = other; try window.show(self.view); self.view.load(request)"), 0],
  ["stored page replaced through self", stored(layout, "self.view = other; self.view.load(request)"), 0],
  ["stored page replaced by name", stored(layout, "view = other; self.view.load(request)"), 0],
  ["alias hosted with a cast", aliased("let page = view; try window.show(page as UIView); page.load(request)"), 0],
  ["alias whose child is shown", aliased("let page = view; try window.show(page?.scrollView); page.load(request)")],
  ["value read on the next line", aliased("let isLoading = view\n      .isLoading\n    loadSettings(isLoading)"), 0],
  ["comparison with a cast page", aliased("let same = view as UIView == other; loadSettings(same)"), 0],
  ["alias on its own line", aliased("let page = view\n    page.load(request)")],
  ["division operator before a load", aliased(`let divide: (Double, Double) -> Double = (/); ${load}; let ratio = 4.0 / 2.0`)],
  ["quote in a regex before a string", aliased(`let quote = /"/; log("a"); ${load}`)],
  ["argument label of the same name in a load call", aliased("let page = view; load(page: html); load(html, page: other)"), 0],
  ["alias compared in a load call", aliased("let page = view; loadSettings(page === other)"), 0],
  ["alias compared last in a load call", aliased("let page = view; loadSettings(other === page)"), 0],
  ["alias in one arm of a load argument", aliased("let page = view; load(ready ? page : other)")],
  ["alias in a list passed to a load", aliased("let page = view; load([other, page])")],
  ["alias cast in a load argument", aliased("let page = view; load(html, into: page as WKWebView)")],
  ["alias required in a load argument", aliased("let page = view; load(try #require(page))")],
  ["await in a bare regex before hosting", aliased("let page = view; let pattern = /await/; try window.show(page); page.load(request)"), 0],
  ["await between divisions before hosting", aliased("let page = view; let half = total / 2; await ready(); let ratio = 4 / 2; try window.show(page); page.load(request)")],
  ["second alias in one declaration", aliased("let page = view, copy = page; copy.load(request)")],
  ["alias hosted through a second one in its declaration", aliased("let page = view, copy = page; try window.show(copy); page.load(request)"), 0],
  ["second typed alias in one declaration", aliased("let count = pair(1, 2), page: WKWebView = view; page.load(request)")],
  ["default argument after a comma", aliased("func open(_ id: Int, page: WKWebView = view) { page.reload() }; page.load(request)"), 0],
  ["alias hidden by a wrapped closure parameter", aliased("let page = view\n    run { (\n      page: WKWebView\n    ) in\n      page.load(request)\n    }"), 0],
  ["alias hidden by a wrapped function parameter", aliased("let page = view\n    func open(\n      page: WKWebView\n    ) {\n      page.load(request)\n    }"), 0],
  ["alias hidden by a wrapped capture", aliased("let page = view\n    run { [\n      page = other\n    ] in\n      page.load(request)\n    }"), 0],
  ["alias hidden by a wrapped closure tuple", aliased("let page = view\n    run { (\n      id,\n      page\n    ) in\n      page.load(request)\n    }"), 0],
  ["alias loaded after a label and a loop", aliased("let page = view\n    open(page: other)\n    for (id, item) in items { item.open(id) }\n    page.load(request)")],
  ["alias loaded in a function nobody calls", aliased("let page = view; func unused() { page.load(request) }"), 0],
  ["alias loaded in a closure nobody calls", aliased("let page = view; let unused = { page.load(request) }"), 0],
  ["alias loaded in a function called later", aliased("let page = view; func browse() { page.load(request) }; browse()")],
  ["alias loaded in a closure passed on", aliased("let page = view; let browse = { page.load(request) }; run(browse)")],
  ["alias loaded in a closure called where it is written", aliased("let page = view; let done = { page.load(request) }()")],
  ["alias hosted in a function nobody calls", aliased("let page = view; func unused() { try? window.show(page) }; page.load(request)")],
  ["alias loaded after an unused function", aliased("let page = view; func unused() { page.reload() }; page.load(request)")],
  ["alias compared in a hosting argument", aliased("let page = view; try window.show(page === other ? other : other); page.load(request)")],
  ["alias hosted with a fallback", aliased("let page = view; try window.show(page ?? other); page.load(request)"), 0],
  ["await between a division operator and a division", aliased("let page = view; let divide: (Double, Double) -> Double = (/); await ready(); let ratio = 4 / 2; try window.show(page); page.load(request)")],
  ["load after a regex in an interpolation", aliased('print("\\(/[(]/)"); view.load(request)')],
  ["load after a division in an interpolation", aliased('print("\\(total / 2) \\(4 / 2)"); view.load(request)')],
  ["load between quotes in regexes", aliased(`log(/"/); ${load}; log(/"/)`)],
  ["load after quotes in two kinds of regex", aliased(`log(#/"/#); let quote = /"/; ${load}`)],
  ["stored page hosted by a helper nobody calls", withMethods(stored(layout, load), `func unused() throws {\n    ${show}\n  }`)],
  ["stored page hosted by a helper its test calls", withMethods(stored(layout, `try host(); ${load}`), `func host() throws {\n    ${show}\n  }`), 0],
  ["stored page hosted by a helper that calls another", withMethods(stored(layout, `try prepare(); ${load}`), `func host() throws {\n    ${show}\n  }`, "func prepare() throws {\n    try host()\n  }"), 0],
  ["stored page hosted by a helper its initializer calls", withMethods(stored(layout, load), `func host() throws {\n    ${show}\n  }`, "init() throws {\n    try host()\n  }"), 0],
  ["stored page hosted by a helper on one line", withMethods(stored(layout, `try host(); ${load}`), `func host() throws { ${show} }`), 0],
  ["alias loaded in a closure whose name another object uses", aliased("let page = view; let unused = { page.load(request) }; other.unused(unused: true)"), 0],
  ["alias loaded in an unused function with a closure default", aliased("let page = view; func unused(_ action: () -> Void = {}) { page.load(request) }"), 0],
  ["alias loaded in a closure chosen by a condition", aliased("let page = view; let browse = { page.load(request) }; run(ready ? browse : other)")],
  ["stored page hosted by another object's method", withMethods(stored(layout, `other.host(); ${load}`), `func host() throws {\n    ${show}\n  }`)],
  ["stored page hosted by a helper with a closure default", withMethods(stored(layout, `try self.host(); ${load}`), `func host(_ done: () -> Void = {}) throws {\n    ${show}\n  }`), 0],
  ["alias hidden by a parameter after a closure default", aliased("let page = view; func open(_ done: () -> Void = {}, page: WKWebView) { page.load(request) }; open(page: other)"), 0],
  ["alias hidden by a parameter before a closure default", aliased("let page = view; func open(page: WKWebView, _ done: () -> Void = {}) { page.load(request) }; open(page: other)"), 0],
  ["alias loaded in a function only an unused one calls", aliased("let page = view; func unused() { browse() }; func browse() { page.load(request) }"), 0],
  ["alias loaded in a function another one calls", aliased("let page = view; func open() { browse() }; func browse() { page.load(request) }; open()")],
  ["alias loaded in a closure only an unused one calls", aliased("let page = view; let browse = { page.load(request) }; let open = { browse() }; let unused = { open() }"), 0],
  ["alias hosted through a labeled parameter", withMethods(aliased("let page = view; try host(1, in: page); page.load(request)"), "func host(_ size: Int, in shown: WKWebView) throws {\n    try window.show(shown)\n  }"), 0],
  ["alias hosted through two helpers", withMethods(aliased("let page = view; try prepare(page); page.load(request)"), "func host(_ shown: WKWebView) throws {\n    try window.show(shown)\n  }", "func prepare(_ next: WKWebView) throws {\n    try host(next)\n  }"), 0],
  ["alias loaded in unused functions that call each other", aliased("let page = view; func first() { second() }; func second() { page.load(request); first() }"), 0],
  ["alias loaded in used functions that call each other", aliased("let page = view; func first() { second() }; func second() { page.load(request); first() }; first()")],
  ["alias of a stored page hosted by a later initializer", withMethods(stored("let page = view; page.load(request)"), `init() throws {\n    ${show}\n  }`), 0],
  ["alias hosted by an awaited helper before it waits", withMethods(aliased("let page = view; try await open(page); page.load(request)"), "func open(_ shown: WKWebView) async throws {\n    try window.show(shown)\n    await ready()\n  }"), 0],
  ["alias hosted by an awaited helper after it waits", withMethods(aliased("let page = view; try await open(page); page.load(request)"), "func open(_ shown: WKWebView) async throws {\n    await ready()\n    try window.show(shown)\n  }")],
  ["alias hosted after declaring a function that waits", aliased("let page = view; func later() async { await ready() }; try window.show(page); page.load(request); await later()"), 0],
  ["alias hosted by a function called after a wait", aliased("let page = view; func host() { try? window.show(page) }; await ready(); host(); page.load(request)")],
  ["alias hosted by a function called before a wait", aliased("let page = view; func host() { try? window.show(page) }; host(); await ready(); page.load(request)"), 0],
  ["alias hosted by a closure called before a wait", aliased("let page = view; let host = { try? window.show(page) }; host(); page.load(request)"), 0],
  ["alias hosted in an unused closure's capture list", aliased("let page = view; let unused = { [hosted = try? window.show(page)] in }; page.load(request)"), 0],
  ["alias loaded in an unused closure's capture list", aliased("let page = view; let unused = { [done = page.load(request)] in _ = done }")],
  ["alias hosted by a helper whose argument waits", withMethods(aliased("let page = view; try await host(page, token: await ready()); page.load(request)"), "func host(_ shown: WKWebView, token: Int) async throws {\n    try window.show(shown)\n  }")],
  ["conditional alias in a wrapped condition", untagged("let view: WKWebView? = WKWebView()\n    let page = other\n    if ready,\n      let page = view {\n      page.reload()\n    }\n    page.load(request)"), 0],
  ["conditional alias loaded in a wrapped condition's block", untagged("let view: WKWebView? = WKWebView()\n    if ready,\n      let page = view {\n      page.load(request)\n    }")],
  ["alias hidden by a wrapped condition", aliased("let page = view\n    if ready,\n      let page = other {\n      page.reload()\n    }\n    page.load(request)")],
  ["alias in parentheses", aliased("let page = (view); page.load(request)")],
  ["alias hosted through one in parentheses", aliased("let page = view; let copy = ((page)); try window.show(copy); page.load(request)"), 0],
  ["alias cast in parentheses", aliased("let page = (view as WKWebView); page.load(request)")],
  ["alias hosted after a tuple sets its members", aliased("let page = view; page.load(request); (page.tag, page.isHidden) = (1, true); try window.show(page)"), 0],
  ["alias shown after a tuple replaces it", aliased("var page = view; page.load(request); (page, count) = (other, 1); try window.show(page)")],
  ["alias hosted by a helper in parentheses", withMethods(aliased("let page = view; try host((page)); page.load(request)"), "func host(_ shown: WKWebView) throws {\n    try window.show(shown)\n  }"), 0],
  ["alias hosted by a helper with a cast", withMethods(aliased("let page = view; try host(page as WKWebView); page.load(request)"), "func host(_ shown: WKWebView) throws {\n    try window.show(shown)\n  }"), 0],
  ["alias hosted by a helper after requiring it", withMethods(aliased("let page = view; try host(try #require(page)); page.load(request)"), "func host(_ shown: WKWebView) throws {\n    try window.show(shown)\n  }"), 0],
  ["alias in parentheses passed to a load", aliased("let page = view; load((page))")],
  ["alias hosted in parentheses with a cast", aliased("let page = view; try window.show((page) as UIView); page.load(request)"), 0],
  ["alias hosted by a closure that takes it", aliased("let page = view; let host = { (shown: WKWebView) in try? window.show(shown) }; host(page); page.load(request)"), 0],
  ["alias hosted by a typed closure that takes it", aliased("let page = view; let host: (WKWebView) -> Void = { shown in try? window.show(shown) }; host(page); page.load(request)"), 0],
  ["alias hosted by a closure's shorthand argument", aliased("let page = view; let host: (WKWebView) -> Void = { try? window.show($0) }; host(page); page.load(request)"), 0],
  ["alias hosted by an awaited Self.host", withMethods(aliased("let page = view; try await Self.host(page); page.load(request)"), "static func host(_ shown: WKWebView) async throws {\n    try window.show(shown)\n  }"), 0],
  ["alias hosted by an awaited A.host", withMethods(aliased("let page = view; try await A.host(page); page.load(request)"), "static func host(_ shown: WKWebView) async throws {\n    try window.show(shown)\n  }"), 0],
  ["alias hosted by an awaited self.host", withMethods(aliased("let page = view; try await self.host(page); page.load(request)"), "static func host(_ shown: WKWebView) async throws {\n    try window.show(shown)\n  }"), 0],
  ["page some called helper hosts", withMethods(aliased("let page = view; try host(other); page.load(request)"), "func host(_ shown: WKWebView) throws {\n    try window.show(shown)\n  }"), 0],
  ["alias hosted by a function another one calls", aliased("let page = view; func host() { try? window.show(page) }; func prepare() { host() }; prepare(); page.load(request)"), 0],
  ["alias hosted through a renamed capture", aliased("let page = view; let host = { [shown = page] in try? window.show(shown) }; host(); page.load(request)"), 0],
  ["alias hosted by a helper after a generic argument", withMethods(aliased("let page = view; try host(Dictionary<String, Int>(), page); page.load(request)"), "func host(_ context: [String: Int], _ shown: WKWebView) throws {\n    try window.show(shown)\n  }"), 0],
  ["alias hosted by a helper with a trailing closure", withMethods(aliased("let page = view; try host { page }; page.load(request)"), "func host(_ make: () -> WKWebView) throws {\n    try window.show(make())\n  }"), 0],
  ["await between a division-assignment operator and a division", aliased("let divide: (inout Double, Double) -> Void = (/=); await ready(); let ratio = 4/2; try window.show(view); view.load(request)")],
  ["alias used as a subscript in a load call", aliased("let page = view; loadSettings(values[page])"), 0],
  ["alias hosted by another type's helper", withMethods(aliased("let page = view; Other.host(page); page.load(request)"), "func host(_ shown: WKWebView) throws {\n    try window.show(shown)\n  }")],
  ["alias hosted by its own type's helper", withMethods(aliased("let page = view; try A.host(page); page.load(request)"), "static func host(_ shown: WKWebView) throws {\n    try window.show(shown)\n  }"), 0],
  ["stored page hosted by only one of two initializers", withMethods(stored(layout, load), "init() {\n  }", `init(hosted: Bool) throws {\n    ${show}\n  }`)],
  ["guard alias's outer name loaded in its else block", untagged("let view: WKWebView? = WKWebView(); let page = other; guard let page = view else { page.load(request); return }; page.reload()"), 0],
  ["guard alias loaded after a later condition", aliased("guard let page = view, ready else { return }; page.load(request)")],
  ["stored page hosted by an initializer after it waits", withMethods(stored(layout, load), `init() async throws {\n    await ready()\n    ${show}\n  }`)],
  ["stored page hosted by an initializer before it waits", withMethods(stored(layout, load), `init() async throws {\n    ${show}\n    await ready()\n  }`), 0],
  ["alias hosted after unwrapping it by name", untagged("let view = WKWebView(); let page: WKWebView? = view; if let page { try window.show(page) }; page?.load(request)"), 0],
  ["alias hosted after unwrapping it as itself", untagged("let view = WKWebView(); let page: WKWebView? = view; if let page = page { try window.show(page) }; page?.load(request)"), 0],
  ["alias loaded after unwrapping it by name", untagged("let view = WKWebView(); let page: WKWebView? = view; guard let page else { return }; page.load(request)")],
  ["alias loaded after requiring it as itself", untagged("let view = WKWebView(); let page: WKWebView? = view; do { let page = try #require(page); page.load(request) }")],
  ["alias hidden by its own member", untagged("let view = WKWebView(); let page: WKWebView? = view; if let page = page.next { page.load(request) }"), 0],
  ["guard alias loaded in a later condition", untagged("let view: WKWebView? = WKWebView(); guard let page = view, page.load(request) != nil else { return }")],
  ["guard alias loaded in a later wrapped condition", untagged("let view: WKWebView? = WKWebView()\n    guard let page = view,\n      let done = page.load(request) else { return }")],
  ["stored page hosted by its initializer beside a nested type's", withMethods(stored(layout, load), `init() throws {\n    ${show}\n  }`, "struct Options {\n    init() {}\n  }"), 0],
  ["stored page hosted by an initializer another delegates to", withMethods(stored(layout, load), `init() throws {\n    ${show}\n  }`, "init(hosted: Bool) throws {\n    try self.init()\n  }"), 0],
  ["conditional alias after a closure condition", untagged("let view: WKWebView? = WKWebView(); let page = other; if ready({ true }), let page = view { page.reload() }; page.load(request)"), 0],
  ["conditional alias loaded after a closure condition", untagged("let view: WKWebView? = WKWebView(); if ready({ true }), let page = view { page.load(request) }")],
  ["page default between parameters", aliased("func browse(_ id: Int, page: WKWebView = view, extra: Int = 0) { page.load(request) }; browse(0, page: other)"), 0],
  ["alias hidden by a loop", aliased("let page = view; for page in others { page.load(request) }"), 0],
]) test(`iPhone page window (#18520): ${name}`, () => assert.equal(unhosted(source).length, expected, source));
