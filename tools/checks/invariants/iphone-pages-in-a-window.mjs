import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";
import { topLevelArgs } from "../../../scripts/lib/rust-structure.mjs";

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
  const strings = [], literal = /\/\/[^\n]*|\/\*|(#*)("""|")|(?<regex>(?<hashes>#+)\/[^]*?\/\k<hashes>|(?<=[=(,:[]\s*)\/(?![\s/*])(?:\\.|[^\\/\n])+\/)/y;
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
      } else if (code[at++] === "\n") clean += "\n";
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
const made = /(?:\b((?:self\.)?\w+)(?:\s*:\s*[\w.?!]+)?\s*=\s*(?:try\s+)?)?(\bwindow\.show\(\s*(?:try\s+)?)?(?:\bWKWebView(?:\.init)?\(|\b(?!window\b|Self\b)\w+\.show\(|\b((?:self\.)?\w+)\.makeLive\()/g;

const inlineLoad = (code, start, end) =>
  /^[?!]?\s*\.(?:load\w*|startDownload)\(/.test(code.slice(endOf(code, end, "(", ")")))
  || [...code.slice(0, start).matchAll(/\bload\w*\(|\\\(/g)].findLast(({ index, 0: call }) => end <= endOf(code, index + call.length, "(", ")"))?.[0].startsWith("load");

const pageArgument = (arg) => {
  let value = arg.trim().replace(/^\w+\s*:\s*/, "");
  while (value.endsWith(")")) {
    const wrapper = /^(?:(?:try[?!]?\s+)?#require)?\(/.exec(value);
    if (!wrapper) return;
    value = wrapper[0] === "(" ? value.slice(1, -1).trim() : topLevelArgs(value.slice(wrapper[0].length - 1))[0];
  }
  return /^((?:self\.)?\w+)[?!]?(?:\.webView[?!]?)?$/.exec(value)?.[1];
};

const closureHeader = (rest) => {
  const list = /^\s*\[/.exec(rest)?.[0].length;
  const from = list ? endOf(rest, list, "[", "]") : 0;
  const [before, names] = /^\s*(?!in\b)(\(|\w+(?:\s*,\s*\w+)*)/.exec(rest.slice(from)) ?? [""];
  if (!names && !list) return;
  const start = from + before.length - (names?.length ?? 0);
  const end = names === "(" ? endOf(rest, start + 1, "(", ")") : from + before.length;
  const tail = /^(?:\s*\b(?:async|throws(?:\s*\([^(){}]*\))?))*(?:\s*->[^{};=]*?)?\s*\bin\b/.exec(rest.slice(end))?.[0];
  if (!tail) return;
  const params = rest.slice(start, end);
  return {
    end: end + tail.length,
    captures: list ? topLevelArgs(`(${rest.slice(list, from - 1)})`).map((arg) => /(\w+)\s*(?:=(.*))?$/s.exec(arg.trim())).filter(Boolean).map(([, name, value]) => [name, value ?? name]) : [],
    names: names ? topLevelArgs(params.startsWith("(") ? params : `(${params})`).map((arg) => arg.split(/\s*:/, 1)[0]) : [],
  };
};

const localNames = (code, at, word) => {
  const open = code.indexOf("{", at);
  const header = code.slice(at, open);
  if (open < 0 || /[;}]/.test(header)) return;
  if (word === "catch") return { open, names: [...header.matchAll(/\b(?:let|var)\s+(\w+|\([^()]*\))/g)].flatMap(([, names]) => names.match(/\w+/g) ?? []) };
  const start = header.indexOf("(");
  const end = endOf(header, start + 1, "(", ")");
  if (start < 0 || /\b(?:func|let|var|init)\b/.test(header.slice(end))) return;
  return { open, names: topLevelArgs(header.slice(start, end)).map((arg) => arg.split(":", 1)[0].trim().split(/\s+/).at(-1)) };
};

const loopHeader = (code, at) => {
  const pattern = /^(?!\s*:)[^{};=]*?\bin\b/.exec(code.slice(at))?.[0];
  if (!pattern) return;
  const end = at + pattern.length;
  let open = end;
  for (let depth = 0; open < code.length && (depth || code[open] !== "{"); open++) {
    if ("([{".includes(code[open])) depth++;
    if (")]}".includes(code[open]) && --depth < 0) return;
  }
  const binding = pattern.replace(/\s*\bin$/, "").replace(/^\s*(?:try\s+)?(?:await\s+)?/, "");
  const names = /^case\b(?!\s+(?:let|var)\b)/.test(binding)
    ? [...binding.matchAll(/\b(?:let|var)\s+(\w+|\([^()]*\))/g)].map((match) => match[1]).join()
    : binding.replace(/^(?:case\s+)?(?:let|var)\b/, "").replace(/^\s*(\w+|\([^()]*\))\s*:.*$/s, "$1");
  const items = /^\s*\[/.exec(code.slice(end, open))?.[0];
  const close = items && endOf(code, end + items.length, "[", "]");
  const whole = items && /^\s*(?:where\b|$)/.test(code.slice(close, open));
  return {
    end, open, waits: /\bawait\b/.test(pattern),
    names: [...names.matchAll(/(?<![.\w])\w+\b(?!\s*:)/g)].map(([name]) => name),
    items: whole && !names.includes("(") ? topLevelArgs(`(${code.slice(end + items.length, close - 1)})`) : [],
  };
};

const uses = (body, page, start = 0, callback, remade = Infinity) => {
  const fields = new Map(), scopes = [new Map()];
  const scopeOf = (name) => name.startsWith("self.") ? fields : scopes.findLast((scope) => scope.has(name)) ?? fields;
  const key = (name) => name.replace(/^self\./, "");
  const isPage = (name) => name && scopeOf(name).get(key(name));
  let active = false, loaded = false, shown = false, waited = false, conditional = false;
  let depth = 0, bindingDepth = -1, nextBinding = -1, patternEnd = 0;
  const loops = new Map();
  const tokens = /[{}()[\];\n]|,\s*(?=\w+\s*(?::|=(?!=)))|\bload\w*\(|(?<![.\w])(?:(let|var)\s+)?((?:self\.)?\w+)/g;
  for (const { 0: token, 1: keyword, 2: word, index } of body.matchAll(tokens)) {
    if (!active && index >= start) {
      scopeOf(page).set(key(page), true);
      active = true;
    }
    if (index >= remade) {
      fields.set(key(page), false);
      remade = Infinity;
    }
    if (index < patternEnd) continue;
    const end = index + token.length, rest = body.slice(end);
    const loop = word === "for" && !keyword && loopHeader(body, end);
    if (loop) {
      const tracked = active && loop.items.some((item) => isPage(pageArgument(item)));
      loops.set(loop.open, loop.names.map((name) => [name, tracked]));
      patternEnd = loop.end;
      waited ||= active && loop.waits;
      continue;
    }
    const local = (word === "catch" || word === "func") && !keyword && localNames(body, end, word);
    if (local) {
      loops.set(local.open, local.names.map((name) => [name, false]));
      patternEnd = local.open;
      continue;
    }
    if (keyword) bindingDepth = depth;
    if (token.endsWith("(") || token === "[") depth++;
    else if (token === ")" || token === "]") depth--;
    else if (token.startsWith(",") && depth === bindingDepth) nextBinding = end;
    else if ("{};".includes(token) || (token === "\n" && depth === bindingDepth)) bindingDepth = -1;
    if (/^[()[\],;\n]/.test(token)) continue;
    const declaration = keyword || index === nextBinding;
    if ((word === "if" || word === "while") && /^(?:[^{};]*,)?\s*(?:let|var)\b/.test(rest)) {
      scopes.push(new Map());
      conditional = true;
    } else if (token === "{") {
      const closure = closureHeader(rest);
      const captures = closure?.captures.map(([name, value]) => [name, isPage(pageArgument(value))]) ?? [];
      if (!conditional) scopes.push(new Map());
      const forwarded = callback?.test(body.slice(0, index));
      for (const [name, tracked] of captures) scopes.at(-1).set(name, tracked);
      if (closure) patternEnd = end + closure.end;
      for (const name of closure?.names ?? []) scopes.at(-1).set(name, forwarded && name === key(page));
      for (const [name, tracked] of loops.get(index) ?? []) scopes.at(-1).set(name, tracked);
      conditional = false;
    } else if (token === "}") scopes.pop();
    else if (!active) {
      if (declaration) scopes.at(-1).set(word, false);
    } else if (word === "await") waited = true;
    else if ((word === "window" || word === "self.window") && !waited) {
      const open = /^\.show\(/.exec(rest)?.[0].length;
      if (open && isPage(pageArgument(topLevelArgs(rest.slice(open - 1, endOf(rest, open, "(", ")")))[0] ?? ""))) shown = true;
    } else if (token.endsWith("(")) {
      const args = topLevelArgs(body.slice(end - 1, endOf(body, end, "(", ")")));
      if (args.some((arg) => isPage(pageArgument(arg)))) loaded = true;
    } else if (isPage(word) && /^[?!]?(?:\.webView[?!]?)?\s*\.(?:load\w*|startDownload)\(/.test(rest)) {
      loaded = true;
    } else {
      const assignment = /^(?:\s*:\s*[\w.?!]+)?\s*=(?!=)\s*([^;\n{}]*)/.exec(rest);
      if (!assignment && !declaration) continue;
      const scope = declaration ? scopes.at(-1) : scopeOf(word);
      const shorthand = conditional || /^\s*(?:else\b|,)/.test(rest);
      const source = assignment ? pageArgument(topLevelArgs(`(${assignment[1]})`)[0].replace(/\s+else$/, "")) : shorthand && word;
      scope.set(key(word), isPage(source));
    }
  }
  return { loaded, shown, waited };
};

const checkType = (type) => {
  const methods = [], headers = /(?<![.\w])(?:func\s+(\w+)|init)\s*(?:<[^(){}]+>\s*)?\([^{}]*\)[^{}]*\{/g;
  let fields = "", at = 0;
  for (let header; (header = headers.exec(type));) {
    const prefix = type.slice(at, header.index);
    fields += prefix + "\n";
    const start = headers.lastIndex;
    at = headers.lastIndex = endOf(type, start, "{", "}");
    const open = header.index + header[0].indexOf("(");
    const params = topLevelArgs(type.slice(open, endOf(type, open + 1, "(", ")")));
    const body = [...params.map((arg) => arg.replace(/^(?:\w+\s+)?(\w+)\s*:/, "let $1:")), type.slice(start, at - 1)].join("\n");
    methods.push({ body, name: header[1], test: /@Test\b/.test(prefix), init: header[0].startsWith("init") });
  }
  fields += type.slice(at);
  const tagged = loadsPages(type);
  const check = ({ body, stored, test, name, init }) => [...body.matchAll(made)].flatMap(({ 0: call, 1: assigned, 2: shown, 3: live, index }) => {
    if (shown) return [];
    const page = live ?? assigned, end = index + call.length;
    const inline = inlineLoad(body, index, end);
    if (!page) return tagged || inline ? [call.trim()] : [];
    const local = uses(body, page, end);
    if (local.shown) return [];
    const field = !stored && !test && (page.startsWith("self.") || !new RegExp(`\\b(?:let|var)\\s+${page}\\b`).test(body.slice(0, end)));
    if (stored || init && field) {
      const users = methods.map((method) => ({ ...method, ...uses(method.body, page) }));
      const initializers = users.filter((use) => use.init);
      if (initializers.length && initializers.every((use) => use.shown)) return [];
      const callsOf = ({ name }) => name ? methods.flatMap((caller) => [...caller.body.matchAll(new RegExp(`\\b${name}(?=\\s*[({])`, "g"))].map(({ index }) => ({ caller, before: caller.body.slice(0, index) }))) : [];
      const hostedByCallers = (method, path = []) => {
        if (method.test || method.init || path.includes(method)) return false;
        const calls = callsOf(method).filter(({ caller }) => caller.test || caller.init || callsOf(caller).length);
        return calls.length > 0 && calls.every(({ caller, before }) => uses(before, page).shown || hostedByCallers(caller, [...path, method]));
      };
      if (users.some((use, i) => !use.shown && (use.loaded || tagged && use.test) && !hostedByCallers(methods[i]))) return [call.trim()];
      if (users.some((use) => use.shown)) return [];
    }
    const callback = name && new RegExp(`\\b${name}\\s*(?:\\([^{}]*\\)\\s*)?$`);
    const hosted = (code) => {
      const calls = name ? [...code.matchAll(new RegExp(`\\b${name}(?=\\s*[({])`, "g"))].map(({ 0: text, index }) => index + text.length) : [];
      const loads = (calls.length ? calls : [0]).map((at, i) => uses(code, `self.${page.replace(/^self\./, "")}`, at, undefined, calls[i + 1])).filter((use) => use.loaded);
      return !local.waited && loads.length > 0 && loads.every((use) => use.shown);
    };
    const helper = !stored && !test && methods.some((method) => {
      const use = uses(method.body, page, 0, method.test ? callback : undefined);
      return use.loaded && (method.test ? !(field && hosted(method.body)) : field && !use.shown);
    });
    return tagged || inline || local.loaded || helper ? [call.trim()] : [];
  });
  return [{ body: fields, stored: true }, ...methods].flatMap(check);
};
const unhosted = (source) => {
  const code = codeOnly(source), found = [];
  for (let at = 0; at < code.length;) {
    const open = code.indexOf("{", at), end = open < 0 ? code.length : endOf(code, open + 1, "{", "}");
    found.push(...checkType(code.slice(at, end)));
    at = end;
  }
  return found;
};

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
    ...["// await the load", "/* await\nthe load */", "/* a /* b */ await\n*/", 'log("/*")\n// /*',
      'log("await \\(name(of: "the load"))")\nlog(#"await "it""#)', 'let page = """\n  await "it"\n  """']
      .map((text) => ["let tab = web.show(opened)", ...text.split("\n"), "try window.show(tab)", "try await load(tab)"]),
    ['let code = "WKWebView()"', "// web.show(opened)"],
    ["let opened = try #require(model.selectedTab), tab = web.show(opened)", "let window = try PageWindow()", "try window.show(tab)"],
    ["tab.makeLive()", "let window = try PageWindow()", "try window.show(tab)", "try await load(tab)"],
    ["try Self.show(address, html, in: view)"],
  ]) assert.deepEqual(unhosted(suite(...lines)), [], lines.join("\n"));
  const plain = (...lines) => suite(...lines).replace(", .loadsPages", "");
  for (const body of ["let view = WKWebView()", "let view = WKWebView(); try pairings.load(); view.layoutIfNeeded()",
    "let tab = web.show(opened); try pairings.load(); tab.expandBar()", "tab.makeLive(); try pairings.load()"])
    assert.deepEqual(unhosted(plain(body)), [], `loads no page: ${body}`);
  for (const body of ["let download = await WKWebView().startDownload(using: request)", "try await load(page, into: WKWebView())"])
    assert.equal(unhosted(plain(body)).length, 1, body);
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
const fixture = (setup, test = "browse()") => `struct A {\n  var view: WKWebView\n  ${setup}\n  func browse() { view.load(request) }\n  @Test func check() async throws { ${test} }\n}\n`;
const preparing = (rest, test) => fixture(`func prepare() { self.view = WKWebView()${rest} }`, test).replace(/ {2}func browse.*\n/, "");
const loader = (...tests) => stored(...tests).replace("  @Test", "  func browse() { view.load(request) }\n  func open() { browse() }\n  @Test");
const layout = "view.layoutIfNeeded()";
const download = "let download = await view.startDownload(using: request)";
const hosted = `try window.show(view); ${download}`;

for (const [name, source, expected = 1] of [
  ["load in interpolation", untagged('let view = WKWebView(); log("\\(view.load(request))")')],
  ["raw interpolation", untagged('log(#"\\#(load(html, into: WKWebView()))"#)')],
  ["nested interpolation", untagged('let view = WKWebView(); log("outer \\(view.load(request("inner \\(id)")))")')],
  ["multiline interpolation", untagged('log("""\n  \\(WKWebView().load(request))\n  """)')],
  ["page made in a string passed to a load call", untagged('loadSettings("\\(WKWebView())")'), 0],
  ["page in a string passed to a load call", untagged('let view = WKWebView(); loadSettings("\\(view)")'), 0],
  ["page made in a nested string passed to a load call", untagged('loadSettings("\\(name("\\(WKWebView())"))")'), 0],
  ["page loaded inside a string passed to a load call", untagged('loadSettings("\\(load(html, into: WKWebView()))")')],
  ["page made after a string in a load call", untagged('load("\\(name)", into: WKWebView())')],
  ["await in interpolation", untagged('let view = WKWebView(); log("\\(await status())"); try window.show(view); view.load(request)')],
  ["fixture used by a later test", stored(layout, download)],
  ["fixture in an unindented suite", stored(layout, download).replace(/^ +/gm, "")],
  ["hosting in a different test", stored(hosted, download)],
  ["loader called after its page is hosted", loader("try window.show(view); browse()"), 0],
  ["loader called through another helper after hosting", loader("try window.show(view); open()"), 0],
  ["initializer fixture hosted by the loader's caller", fixture("init() { self.view = WKWebView() }", "try window.show(view); browse()"), 0],
  ["loader with one unhosted caller", loader("try window.show(view); browse()", "browse()")],
  ["loader called again in a test that hosts too late", loader("browse(); try window.show(view); browse()")],
  ["loader called after hosting another page", loader("try window.show(other); browse()")],
  ["loader called after hosting past an await", loader("await ready(); try window.show(view); browse()")],
  ["alias of a stored fixture", stored(layout, "let page = self.view; page.load(request)")],
  ["alias of a live tab's view", untagged("tab.makeLive(); let view = tab.webView; view?.load(request)")],
  ["local alias", untagged("let view = WKWebView(); let page = view; page.load(request)")],
  ["chained alias passed to load", untagged("let view = WKWebView(); let a = view; let page = a; try await load(html, into: page)")],
  ["reassigned alias cannot host the original", untagged("let view = WKWebView(); var page = view; page = other; try window.show(page); let active = view; active.load(request)")],
  ["hosting an alias too late", untagged("let tab = web.show(opened); let page = tab; await load(page); try window.show(page)")],
  ["hosting through an alias", untagged("let view = WKWebView(); let page = view; try window.show(page); view.load(request)"), 0],
  ["load after the creation block", untagged("do { tab.makeLive() }; tab.load(page)")],
  ["hosting after the creation block", "@Suite(.loadsPages)\n" + untagged("do { tab.makeLive() }; try window.show(tab)"), 0],
  ["outer alias reassigned in a block", untagged("let view = WKWebView(); var page = view; do { page = other }; try window.show(page); view.load(request)")],
  ["outer alias assigned in a block", untagged("let view = WKWebView(); var page = other; do { page = view }; page.load(request)")],
  ["parenthesized argument", untagged("let view = WKWebView(); try await load((view))")],
  ["unwrapped argument", untagged("tab.makeLive(); try await load(try #require(tab.webView))")],
  ["explicit tab receiver", untagged("self.tab.makeLive(); self.tab.load(page)")],
  ["local shadow of an explicit receiver", untagged("let view = other; self.view = WKWebView(); view.load(request)"), 0],
  ["explicit view receiver", untagged("self.view = WKWebView(); self.view.load(request)")],
  ...["if let tab = other", "while let tab = next()", "if ready, let tab = other"].map((condition) =>
    [`shadow ends after ${condition}`, untagged(`tab.makeLive(); ${condition} { _ = tab }; tab.load(page)`)]),
  ["conditional alias of the live view", untagged("tab.makeLive(); if let view = tab.webView { view.load(request) }")],
  ["require with a diagnostic", untagged('tab.makeLive(); try await load(try #require(tab.webView, "missing page"))')],
  ["alias unwrapped with a diagnostic", untagged('tab.makeLive(); let view = try #require(tab.webView, "missing page"); view.load(request)')],
  ["nested labeled load argument", untagged("tab.makeLive(); try await load(html, into: (try #require(tab.webView, message(a, b))))")],
  ["explicit window receiver", untagged("let view = WKWebView(); try self.window.show(view); view.load(request)"), 0],
  ["page made in a default argument", "struct A { func browse(_ view: WKWebView = WKWebView()) { view.load(request) } }"],
  ["default argument in a tagged suite", "@Suite(.loadsPages) struct A { func browse(view: WKWebView = WKWebView()) {} }"],
  ...["let", "var"].map((kind) => [`shorthand guard ${kind}`, untagged(`let view: WKWebView? = WKWebView(); guard ${kind} view else { return }; view.load(request)`)]),
  ["host after guard", "@Suite(.loadsPages)\n" + untagged("let view: WKWebView? = WKWebView(); guard let view else { return }; try window.show(view); view.load(request)"), 0],
  ["guard alias", untagged("let view: WKWebView? = WKWebView(); guard let page = view else { return }; page.load(request)")],
  ["separate generic helpers", "struct A { func browse<T>(_ value: T) { tab.makeLive(); tab.load(page) }\nfunc unused<T>(_ value: T) throws where T: Equatable { try window.show(tab) }\n@Test func check() { browse(0) } }"],
  ["fixture made in an initializer", fixture("init() { self.view = WKWebView() }")],
  ["fixture made in an initializer without self", fixture("init() { view = WKWebView() }")],
  ["live tab made in an initializer", "struct A { init() { tab.makeLive() }\nfunc browse() { tab.load(page) }\n@Test func check() { browse() } }"],
  ["fixture made in a setup method", fixture("func prepare() { self.view = WKWebView() }", "prepare(); browse()")],
  ["initializer fixture hosted in the initializer", fixture("init() throws { self.view = WKWebView(); try window.show(self.view) }"), 0],
  ["initializer fixture hosted by the test", fixture("init() { self.view = WKWebView() }", "try window.show(view); view.load(request)").replace(/ {2}func browse.*\n/, ""), 0],
  ["setup fixture hosted by its loader", fixture("func prepare() { self.view = WKWebView() }", "prepare(); try browse()").replace("{ view.load", "throws { try window.show(view); view.load"), 0],
  ...[["show(view); view.load(request)", 0], ["show(self.view); view.load(request)", 0], ["show(other); view.load(request)"], ["layout(); view.load(request)"]].map(([rest, expected]) =>
    [`setup fixture after ${rest}`, preparing("", `prepare(); try window.${rest}`), expected]),
  ["setup fixture shown before its setup", preparing("", "try window.show(view); prepare(); view.load(request)")],
  ["setup fixture made again after it was shown", preparing("", "prepare(); try window.show(view); view.load(request); prepare(); view.load(request)")],
  ["setup fixture shown after an await", preparing("", "prepare(); await ready(); try window.show(view); view.load(request)")],
  ["setup fixture whose setup awaits", preparing("; await ready()", "await prepare(); try window.show(view); view.load(request)")],
  ["setup fixture beside a local page", preparing("", "let view = other; prepare(); view.load(request)"), 0],
  ["tab shown before a helper makes it again for a callback", "struct A { func browse(_ steps: (WebTab) -> Void) { tab.makeLive(); steps(tab) }\n@Test func check() throws { try window.show(tab); browse { tab in tab.load(page) } } }"],
  ["first page loaded after a later setup's page is shown", preparing("", "prepare(); let old = view; prepare(); try window.show(view); old.load(request)")],
  ["first page shown after a later setup", preparing("", "prepare(); let old = view; prepare(); try window.show(old); old.load(request)"), 0],
  ["both setups' pages shown", preparing("", "prepare(); let old = view; try window.show(old); prepare(); try window.show(view); old.load(request); view.load(request)"), 0],
  ...["self.tab", "tab"].flatMap((tab) => [["browse", 1], ["run", 0]].map(([call, expected]) =>
    [`${tab} made live for a callback of ${call}`, `struct A { func browse(_ steps: (WebTab) -> Void) { ${tab}.makeLive(); steps(tab) }\n@Test func check() { ${call} { tab in tab.load(page) } } }`, expected])),
  ...["(page)", "page!", "#require(page)", "try #require(page)", 'try #require(page, "missing page")'].map((shown) =>
    [`hosting ${shown}`, untagged(`let view: WKWebView? = WKWebView(); let page = view; try window.show(${shown}); page?.load(request)`), 0]),
  ["hosting another unwrapped page", untagged("let view: WKWebView? = WKWebView(); try window.show(try #require(other)); view?.load(request)")],
  ["hosting an unwrapped page after an await", untagged("let view: WKWebView? = WKWebView(); await ready(); try window.show(try #require(view)); view?.load(request)")],
  ["initializer fixture that loads nothing", fixture("init() { self.view = WKWebView() }", layout).replace(/ {2}func browse.*\n/, ""), 0],
  ["initializer local beside a stored view", fixture("init() { let view = WKWebView(); view.layoutIfNeeded() }"), 0],
  ["initializer default argument beside a stored view", fixture("init(view: WKWebView = WKWebView()) { view.layoutIfNeeded() }"), 0],
  ["shadowed alias load", untagged("let view = WKWebView(); let page = view; run { page in page.load(request) }"), 0],
  ["unrelated closure parameter", "struct A { func layout() { tab.makeLive() }\n@Test func check() { run { tab in tab.load(page) } } }", 0],
  ...["page", "(first, page)", "[weak self] first, page", "(page: WKWebView) throws -> Void", "(page: WKWebView) async throws(LoadError) -> [String: Int]",
    "(first: (Int) -> Void, page: WKWebView) -> Void", "page throws -> Void"].map((params) => [`closure shadow: ${params}`, untagged(`let view = WKWebView(); let page = view; try withExtendedLifetime(other) { ${params} in try window.show(page) }; view.load(request)`)]),
  ...['#/"/#', '##/"/# /##', '/"/', '#/\n  " # quote\n/#'].map((regex) => [`load after the regex ${regex.replace(/\s+/g, " ")}`, untagged(`_ = ${regex}\nlet view = WKWebView()\nview.load(request)`)]),
  ["division beside a string", untagged('log(a / b, "x", c / d); let view = WKWebView(); view.load(request)')],
  ["load in an interpolation beside a regex", untagged('let view = WKWebView(); log("\\(text.replacing(#/"/#, with: "")) \\(view.load(request))")')],
  ...["[view = other] _ in _ = view", "[view = other] in _ = view", "[weak view = other] (item: Int) in _ = view", "[id, view = other] in _ = view"].map((closure) =>
    [`capture shadow: ${closure}`, untagged(`let view = WKWebView(); withExtendedLifetime(other) { ${closure} }; view.load(request)`)]),
  ["load of a capture shadow", untagged("let view = WKWebView(); run { [view = other] in view.load(request) }"), 0],
  ...["[view]", "[weak view]", "[page = view]"].map((list) => [`load of a captured page: ${list}`, untagged(`let view = WKWebView(); run { ${list} in ${list.includes("page") ? "page" : "view"}?.load(request) }`)]),
  ["hosting a captured page", untagged("let view = WKWebView(); try run { [page = view] in try window.show(page) }; view.load(request)"), 0],
  ...["let view", "let view as LoadError", "LoadError.failed(let view)", "let (view, code) as Pair"].map((pattern) =>
    [`catch shadow: ${pattern}`, untagged(`let view = WKWebView(); do { try operation() } catch ${pattern} { _ = view }; view.load(request)`)]),
  ["load of a catch shadow", untagged("let view = WKWebView(); do { try operation() } catch let view { view.load(request) }"), 0],
  ["hosting in a catch block", untagged("let view = WKWebView(); do { try operation() } catch { try window.show(view) }; view.load(request)"), 0],
  ...["_ page: WKWebView", "page: WKWebView", "in page: WKWebView = make(1, 2)", "_ id: Int, page: WKWebView"].map((params) =>
    [`nested function shadow: ${params}`, untagged(`let view = WKWebView(); let page = view; func host(${params}) throws { try window.show(page) }; try host(other); view.load(request)`)]),
  ["nested function using the outer page", untagged("let view = WKWebView(); func host(_ id: Int) throws { try window.show(view) }; try host(1); view.load(request)"), 0],
  ["host in a closure with a return type", untagged("let view = WKWebView(); let page = view; try withExtendedLifetime(other) { (other: WKWebView) throws -> Void in try window.show(page) }; view.load(request)"), 0],
  ["function type in a closure's first statement", untagged("let view = WKWebView(); let page = view; run { (page as () -> Void)()\n for item in items { page.load(item) } }")],
  ...["let first = 0, page", "var first = pair(1, 2), page", "let first = [1, 2],\n page"].map((binding) => [`local binding ${binding.trim().replace(/\s+/g, " ")}`, untagged(`let view = WKWebView(); let page = other; do { ${binding} = view }; try window.show(page); view.load(request)`)]),
  ...["page in [other]", "page: WKWebView in [other]", "case let page in [other]", "case let page? in [other]", "case .some(let page) in [other]", "(index, page) in [other].enumerated()",
    "case let (index, page) in [other].enumerated()", "page in [other] where page.isLoading", "page in others.filter({ $0.isLoading })", "try await page in others"].map((loop) =>
    [`loop shadow: for ${loop}`, untagged(`let view = WKWebView(); let page = view; for ${loop} { try window.show(page) }; view.load(request)`)]),
  ...["page", "case let page", "case let (index, page)"].map((pattern) =>
    [`outer alias after a loop over ${pattern}`, untagged(`let view = WKWebView(); let page = view; for ${pattern} in others { _ = page }; page.load(request)`)]),
  ["load of a loop shadow", untagged("let view = WKWebView(); let page = view; for page in [other] { page.load(request) }"), 0],
  ["loop label beside an alias", untagged("let view = WKWebView(); let page = view; for case let .ready(page: item) in others { try window.show(page) }; view.load(request)"), 0],
  ["loop over the page itself", untagged("let view = WKWebView(); let page = view; for page in [page] { page.load(request) }")],
  ["hosting in a loop over the page", untagged("let view = WKWebView(); for page in [view, other] { try window.show(page) }; view.load(request)"), 0],
]) test(`iPhone page window (#18520) — ${name}`, () => assert.equal(unhosted(source).length, expected, source));

test("only a loaded page needs hosting in an untagged test", () => {
  for (const source of [
    stored(hosted, layout), stored(layout, hosted),
    stored(layout) + untagged("view.load(request)"),
    stored(download).replace("  @Test", "  init() throws { try window.show(view) }\n  @Test"),
    stored(layout, "let page = view; try window.show(page); page.load(request)"),
    untagged('log("escaped \\\\(WKWebView().load(request))")'), untagged('log(#"\\(WKWebView().load(request))"#)'),
    untagged('let view = WKWebView(); log("\\(name(of: "await )"))"); try window.show(view); view.load(request)'),
    untagged('let view = WKWebView(); let page = "\\(view)"; load(page)'),
    untagged('let view = WKWebView(); loadSettings("\\(view)")'),
    stored(layout, "let view = other; view.load(request)"),
    ...["let page = view; page.layoutIfNeeded()", "do { let page = view }; page.load(request)", "var page = view; page = other; page.load(request)"]
      .map((body) => untagged(`let view = WKWebView(); ${body}`)),
    untagged("do { let view = WKWebView() }; view.load(request)"),
    untagged("let view = WKWebView(); let page = view; do { let page = other }; try window.show(page); view.load(request)"),
    untagged("let view = WKWebView(); try window.show(view); try await load((view))"),
    untagged("tab.makeLive(); try window.show(tab); try await load(try #require(tab.webView))"),
    untagged("self.tab.makeLive(); try window.show(self.tab); self.tab.load(page)"),
    untagged("tab.makeLive(); if let tab = other { tab.load(page) }"),
    untagged("tab.makeLive(); try await load(try #require(other, describe(tab)))"),
    "struct A { func browse(_ view: WKWebView = WKWebView()) throws { try window.show(view); view.load(request) } }",
    "struct A { func loadLayout(_ view: WKWebView = WKWebView()) { view.layoutIfNeeded() } }",
    untagged("let view = WKWebView(); var page = other; do { let first = pair(a, b); page = view }; try window.show(page); view.load(request)"),
  ]) assert.deepEqual(unhosted(source), [], source);
});
