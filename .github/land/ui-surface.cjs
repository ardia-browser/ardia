const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");

const DESKTOP_UI_PREFIXES = ["crates/ui/src/", "crates/theme/src/"];
const EXCLUDED_PATH = /(?:^|\/)(?:tests?|i18n)\/|^crates\/(?:ui|theme)\/src\/mock(?:\.rs$|\/)|(?:^|\/)tests\.rs$|_tests?\.rs$/;
const NAMED_FILES = 3;
const UI_SURFACE_NEEDS_APPROVAL = "Needs human UI sign-off";
const UI_APPROVERS = fs.readFileSync(path.join(__dirname, "..", "UI_APPROVERS.td"), "utf8")
  .split(/\r?\n/)
  .map((line) => line.trim().toLowerCase())
  .filter((line) => line && !line.startsWith("#"));
const UI_APPROVAL_GUIDANCE = `After reviewing before/after visual proof, a reviewer in .github/UI_APPROVERS.td (${UI_APPROVERS.map((login) => "@" + login).join(", ")}) can approve the current head on GitHub. A human contributor or maintainer who reviewed the proof can also add ui-approved or explicitly ask their agent in chat to add it. Agents must never add it on their own. If neither has label access, ask a maintainer who does. Exception: a change under rule 3, 4 or 5 of The Owner's Golden Rules in AGENTS.md needs the owner's own approval. Another contributor's approval, or an agent reporting that the owner agreed, is not enough.`;

const COUNT_SIGNALS = [
  ["new_element", /\b(?:svg|img|gradient_fill|(?:\w*Button|MenuItem)::new)\s*\(|\bdiv\s*\(\s*\)/g],
  ["new_icon", countRenderedIcons],
  ["new_chrome_shape", /\.(?:(?:rounded|border)\s*\(\s*[^)\s]|(?:rounded_full|rounded_t[lr]?|rounded_b[lr]?|rounded_[lr](?:_full)?|border_1|border_2|border_[lrtb](?:_\d+)?|shadow_\w*)\s*\()/g],
  ["new_settings_control", /\brow\s*\(\s*"[^"\n]+"\s*,|\bControl::(?:Toggle|Popup|Choice|Cards|Checklist|Button|Action|Link|Slider|Segmented|Custom)\s*\(/g],
];

const SETTINGS_ROW_RE = /\brow\s*\(\s*"([^"]+)"\s*,\s*(?:Pane::)?([A-Z]\w+)\s*,/g;
const CFG_START_RE = /^\s*#\[\s*cfg\s*\(/;
const CFG_ATTR_RE = /^\s*#\[\s*cfg\s*\(((?:[^"\]]|"(?:\\.|[^"\\])*")*)\)\s*\]/;
const RUST_ATTR_RE = /^\s*#\[/;
const HUNK_HEADER_RE = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$/;
const HUNK_TEST_HEADER_RE = /\bmod\s+(?:tests?|\w+_tests?)\b/;

function isDesktopUiSurfaceFile(file) {
  if (typeof file !== "string" || !file.endsWith(".rs") || EXCLUDED_PATH.test(file)) return false;
  return DESKTOP_UI_PREFIXES.some((prefix) => file.startsWith(prefix));
}

function stripRustLiterals(line) {
  return line.replace(/"(?:\\.|[^"\\])*"/g, "\"\"").replace(/'(?:\\.|[^'\\])'/g, "''");
}

function braceDelta(line) {
  const clean = stripRustLiterals(line);
  let delta = 0;
  for (let i = 0; i < clean.length; i += 1) {
    if (clean[i] === "{") delta += 1;
    else if (clean[i] === "}") delta -= 1;
  }
  return delta;
}

function testOnlyAttribute(line) {
  const attr = CFG_ATTR_RE.exec(line);
  if (!attr) return null;
  const tokens = attr[1].match(/\w+(?:\s*=\s*"(?:\\.|[^"\\])*")?|[^\s]/g) || [];
  const values = new Map([["test", false], ["true", true], ["false", false]]);
  let pos;
  function evaluate() {
    const token = tokens[pos++];
    if (!token || !/^\w/.test(token)) throw new Error();
    if (tokens[pos] !== "(") {
      const key = token.replace(/\s*=\s*"/, '="');
      return values.get(key) ?? key;
    }
    pos++;
    const args = [];
    while (tokens[pos] !== ")") {
      args.push(evaluate());
      if (tokens[pos] !== ",") break;
      pos++;
    }
    if (tokens[pos++] !== ")") throw new Error();
    if (token === "not" && args.length === 1) return typeof args[0] === "boolean" ? !args[0] : args[0];
    if (token !== "all" && token !== "any") throw new Error();
    const decisive = token === "any";
    return args.includes(decisive) ? decisive : args.find((arg) => typeof arg === "string") ?? !decisive;
  }
  function possible() {
    pos = 0;
    const key = evaluate();
    if (tokens[pos] === ",") pos++;
    if (pos !== tokens.length) return true;
    if (typeof key === "boolean") return key;
    for (const value of [false, true]) {
      values.set(key, value);
      if (possible()) return true;
    }
    values.delete(key);
    return false;
  }
  try {
    return possible() ? null : attr[0];
  } catch {
    return null;
  }
}

function createTestState() {
  return { cfg: "", pending: false, inBlock: false, depth: 0, inHeaderTest: false };
}

function advanceTestState(state, line) {
  if (state.inHeaderTest) {
    if (/^\}\s*$/.test(line)) state.inHeaderTest = false;
    return true;
  }
  if (state.inBlock) {
    state.depth += braceDelta(line);
    if (state.depth <= 0) {
      state.inBlock = false;
      state.depth = 0;
    }
    return true;
  }
  if (state.cfg || CFG_START_RE.test(line)) {
    state.cfg += line + "\n";
    if (!line.includes("]")) return false;
    line = state.cfg;
    state.cfg = "";
  }
  let code = line;
  const attr = testOnlyAttribute(line);
  if (attr) {
    state.pending = true;
    code = line.slice(attr.length);
    if (!code.trim()) return true;
  }
  if (!state.pending) return false;
  const trimmed = code.trim();
  if (!trimmed || RUST_ATTR_RE.test(code)) return true;
  const clean = stripRustLiterals(code);
  const openIdx = clean.indexOf("{");
  const semiIdx = clean.indexOf(";");
  if (openIdx !== -1 && (semiIdx === -1 || openIdx < semiIdx)) {
    const delta = braceDelta(code);
    if (delta > 0) {
      state.inBlock = true;
      state.depth = delta;
    }
    state.pending = false;
  } else if (semiIdx !== -1) {
    state.pending = false;
  }
  return true;
}

function inlineTestLines(source) {
  const excluded = new Set();
  if (typeof source !== "string" || !source) return excluded;
  const state = createTestState();
  const lines = source.split(/\r?\n/);
  for (let i = 0; i < lines.length; i += 1) {
    if (advanceTestState(state, lines[i])) excluded.add(i + 1);
  }
  return excluded;
}

function resetHunkTestState(state, headerContext, contiguous) {
  if (!contiguous) {
    state.cfg = "";
    state.inBlock = false;
    state.depth = 0;
    state.pending = false;
  }
  state.inHeaderTest = !state.inBlock && (CFG_START_RE.test(headerContext)
    ? Boolean(testOnlyAttribute(headerContext)) : HUNK_TEST_HEADER_RE.test(headerContext));
}

function isRemovedLineInTest(oldLine, newLine, excludedOldLines, excludedNewLines, patchTest) {
  if (excludedOldLines && oldLine > 0) return excludedOldLines.has(oldLine);
  if (excludedNewLines && newLine > 1 && excludedNewLines.has(newLine) && excludedNewLines.has(newLine - 1)) {
    return true;
  }
  return patchTest;
}

function parsePatchLines(patch, options = {}) {
  const excludedNewLines = options && options.excludedNewLines ? options.excludedNewLines : null;
  const excludedOldLines = options && options.excludedOldLines ? options.excludedOldLines : null;
  const lines = String(patch || "").split(/\r?\n/);
  const hasHunk = lines.some((line) => line.startsWith("@@ "));
  const added = [];
  const removed = [];
  const hunks = [];
  const beforeState = createTestState();
  const afterState = createTestState();
  let current = hasHunk ? null : { before: [], after: [], added: [], removed: [] };
  if (current) hunks.push(current);
  let oldLine = 0;
  let newLine = 0;

  for (const line of lines) {
    if (line.startsWith("@@ ")) {
      const header = HUNK_HEADER_RE.exec(line);
      const nextOldLine = header ? Number(header[1]) : 0;
      const nextNewLine = header ? Number(header[2]) : 0;
      const headerContext = header ? header[3] : "";
      const oldContiguous = Boolean(current && oldLine > 0 && nextOldLine === oldLine);
      const newContiguous = Boolean(current && newLine > 0 && nextNewLine === newLine);
      oldLine = nextOldLine;
      newLine = nextNewLine;
      resetHunkTestState(beforeState, headerContext, oldContiguous);
      resetHunkTestState(afterState, headerContext, newContiguous);
      current = { before: [], after: [], added: [], removed: [] };
      hunks.push(current);
      continue;
    }
    if (!current) continue;
    if (line.startsWith("\\")) continue;
    if (line.startsWith("+")) {
      if (!hasHunk && line.startsWith("+++ ")) continue;
      const text = line.slice(1);
      const patchTest = advanceTestState(afterState, text);
      const inTest = excludedNewLines && newLine > 0 ? excludedNewLines.has(newLine) : patchTest;
      if (!inTest) {
        added.push(text);
        current.added.push(text);
        current.after.push(text);
      }
      if (newLine > 0) newLine += 1;
    } else if (line.startsWith("-")) {
      if (!hasHunk && line.startsWith("--- ")) continue;
      const text = line.slice(1);
      const patchTest = advanceTestState(beforeState, text);
      const inTest = isRemovedLineInTest(oldLine, newLine, excludedOldLines, excludedNewLines, patchTest);
      if (!inTest) {
        removed.push(text);
        current.removed.push(text);
        current.before.push(text);
      }
      if (oldLine > 0) oldLine += 1;
    } else if (line.startsWith(" ")) {
      const text = line.slice(1);
      const beforePatchTest = advanceTestState(beforeState, text);
      const afterPatchTest = advanceTestState(afterState, text);
      const beforeInTest = excludedOldLines && oldLine > 0
        ? excludedOldLines.has(oldLine)
        : beforePatchTest || Boolean(excludedNewLines && newLine > 0 && excludedNewLines.has(newLine));
      const afterInTest = excludedNewLines && newLine > 0
        ? excludedNewLines.has(newLine)
        : afterPatchTest;
      if (!beforeInTest) {
        current.before.push(text);
      }
      if (!afterInTest) {
        current.after.push(text);
      }
      if (oldLine > 0) oldLine += 1;
      if (newLine > 0) newLine += 1;
    }
  }
  return { added, removed, hunks };
}

const ICON_RENDERER = /^(?:\w*Button::\w+|IconTile::new|(?:\w+_)?(?:button|glyph|tile)|(?:symbol_|trailing_)?icon|glyph_box|close_button_with_radius|child|children|leading|trailing|svg|data|empty_state|action|toolbar|stepper|arrow|field|field_control|chip|submenu|item|page_item|option|toast_card|toast_icon_frame|glyph_layer|(?:copied|idea|new_tab)_layers)$/;

function countRenderedIcons(text) {
  if (!text.includes("Icon::")) return 0;
  const stack = [];
  let count = 0;
  const tokens = /\/\/[^\n]*|\bIcon::[A-Z]\w*|\b((?:\w+::)?\w+)\s*\(|[(){};\[\]]/g;
  for (const token of stripRustLiterals(text).matchAll(tokens)) {
    const [part, call] = token;
    const parent = stack.at(-1);
    if (call) {
      const name = call.split("::").pop();
      if (name === "Some") stack.push(parent);
      else stack.push(ICON_RENDERER.test(call) || ICON_RENDERER.test(name) ? { counted: false } : null);
    } else if (part.startsWith("Icon::")) {
      if (parent && !parent.counted) {
        parent.counted = true;
        count++;
      }
    } else if (part === ";") stack.length = 0;
    else if (part === "{" || part === "[") {
      stack.push(parent && /^\s*(?:\w+::)*Icon::/.test(token.input.slice(token.index + 1)) ? parent : null);
    } else if (part === "(") stack.push(null);
    else if (!part.startsWith("//")) stack.pop();
  }
  return count;
}

function textChild(arg) {
  return /^(?:r#*"|"|format!|(?:label|title|text|caption)\s*\(|(?:gpui::)?(?:SharedString|String)::(?:from|new|new_static)\b|(?:crate::)?i18n::(?:t|shared|text)\b)/.test(arg)
    || /^(?:\w+\.)*\w+(?:\.(?:clone|into)\(\))?\s*[,)\]]/.test(arg)
    || /^[\w.:]+(?:\([^()]*\))?\.(?:to_string\(\)|to_owned\(\)|join\(\s*")/.test(arg);
}

function divSignals(text, start) {
  let painted = false;
  let textChildSeen = false;
  const method = /\s*\.(\w+)\s*\(\s*/y;
  const args = /"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])'|\/\/[^\n]*|[()]|\n;\n/g;
  method.lastIndex = start;
  let match;
  while ((match = method.exec(text))) {
    if (/^(?:bg|rounded\w*|border(?:_\d+)?|shadow\w*|on_click|text_size)$/.test(match[1])) painted = true;
    if (match[1] === "child" || match[1] === "children") {
      const arg = text.slice(method.lastIndex);
      const list = /^(?:(?:vec!)?\[|Some\()\s*/;
      if (match[1] === "child" ? textChild(arg) : list.test(arg) && textChild(arg.replace(list, ""))) textChildSeen = true;
      if (painted && textChildSeen) return 2;
    }
    args.lastIndex = method.lastIndex;
    let depth = 1;
    while (depth) {
      const token = args.exec(text)?.[0];
      if (!token || token === "\n;\n") return 1;
      if (token === "(") depth++;
      if (token === ")") depth--;
    }
    method.lastIndex = args.lastIndex;
  }
  return Number(painted) + Number(textChildSeen);
}

function countMatches(text, pattern) {
  if (!text) return 0;
  if (typeof pattern === "function") return pattern(text);
  let count = 0;
  const regex = new RegExp(pattern.source, pattern.flags);
  let match;
  while ((match = regex.exec(text))) {
    count += match[0].startsWith("div") ? divSignals(text, regex.lastIndex) : 1;
  }
  return count;
}

function settingsRowKeys(text) {
  const keys = new Set();
  if (!text) return keys;
  const regex = new RegExp(SETTINGS_ROW_RE.source, SETTINGS_ROW_RE.flags);
  let match;
  while ((match = regex.exec(text)) !== null) {
    keys.add(`${match[1]}:${match[2]}`);
  }
  return keys;
}

function fileNameOf(file) {
  if (!file || typeof file !== "object") return "";
  return typeof file.filename === "string" ? file.filename : typeof file.path === "string" ? file.path : "";
}

function isTruncatedPatch(file) {
  if (file.changes === 0) return false;
  if (typeof file.patch !== "string") return true;
  return file.changes > (file.patch.match(/^[+-]/gm) || []).length;
}

function productionLines(source) {
  const excluded = inlineTestLines(source);
  return source.split(/\r?\n/).filter((_, i) => !excluded.has(i + 1));
}

function signalText(lines) {
  let checkDepth = 0;
  const rendered = lines.map((line) => {
    if (!checkDepth && !/\.when\(\s*(?:\w+\.)?checked\s*,/.test(line)) return line;
    checkDepth = Math.max(0, checkDepth + braceDelta(line));
    return line.replace(/\bIcon::Check\b/g, "checked");
  });
  const bindings = new Map();
  const bindingOrArgument = /"(?:\\.|[^"\\])*"|\/\/[^\n]*|\blet\s+(?:mut\s+)?(\w+)(?:\s*:[^=;]+)?\s*=\s*(?=([^;]+);)|(?<=[(,])\s*(\w+)(?:\.(?:into|clone)\(\))?(?=\s*[,)])/g;
  return rendered.join("\n")
    .replace(bindingOrArgument, (part, id, expr, arg) => {
      if (!id) return bindings.get(arg) ?? part;
      if (/^(?:(?:\w+::)*Icon::[A-Z]|(?:match|if)\b[^;]*\bIcon::[A-Z])/.test(expr)) bindings.set(id, "Icon::Bound");
      else if (/^div\s*\(/.test(expr)) bindings.set(id, "layout()");
      else bindings.delete(id);
      return part;
    })
    .replace(/\bControl::\w+\s*\([^()]*\)\s*(?==>|else\b|if\b|=)/g, "")
    .replace(/(MenuItem::new\([^\n]*?\)\s*\.icon\()Icon::\w+\)/g, "$1existing)")
    .replace(/(\b\w+\.(?:rounded\w*|border\w*|shadow\w*)\()[^;{}\n]*?\)\s*\}\s*else\s*\{\s*\1/g, "$1");
}

function analyzeFiles(files) {
  const qualifying = (Array.isArray(files) ? files : []).filter((file) => isDesktopUiSurfaceFile(fileNameOf(file)));
  if (!qualifying.length) return { state: "unneeded", files: [], signals: [], counts: {} };

  const totals = Object.fromEntries(COUNT_SIGNALS.map(([name]) => [name, { added: 0, removed: 0 }]));
  const perFile = [];
  const addedRows = new Set();
  const removedRows = new Set();
  const truncatedFiles = [];

  for (const file of qualifying) {
    const filename = fileNameOf(file);
    let hunks;
    if (isTruncatedPatch(file)) {
      const before = file.status === "added" ? "" : file.beforeContent;
      const after = file.status === "removed" ? "" : file.content;
      if (typeof before !== "string" || typeof after !== "string") {
        truncatedFiles.push(file);
        continue;
      }
      hunks = [{ before: productionLines(before), after: productionLines(after) }];
    } else {
      const excludedNewLines = typeof file.content === "string" ? inlineTestLines(file.content) : null;
      const excludedOldLines = typeof file.beforeContent === "string" ? inlineTestLines(file.beforeContent) : null;
      hunks = parsePatchLines(file.patch, { excludedNewLines, excludedOldLines }).hunks;
    }
    const addedText = hunks.map((hunk) => signalText(hunk.after)).join("\n;\n");
    const removedText = hunks.map((hunk) => signalText(hunk.before)).join("\n;\n");
    const fileCounts = {};
    for (const [name, pattern] of COUNT_SIGNALS) {
      const a = countMatches(addedText, pattern);
      const r = countMatches(removedText, pattern);
      totals[name].added += a;
      totals[name].removed += r;
      fileCounts[name] = { added: a, removed: r };
    }
    const fileAddedRows = new Set();
    const fileRemovedRows = new Set();
    for (const hunk of hunks) {
      const beforeKeys = settingsRowKeys(hunk.before.join("\n"));
      const afterKeys = settingsRowKeys(hunk.after.join("\n"));
      for (const key of afterKeys) {
        if (!beforeKeys.has(key)) fileAddedRows.add(key);
      }
      for (const key of beforeKeys) {
        if (!afterKeys.has(key)) fileRemovedRows.add(key);
      }
    }
    for (const key of fileAddedRows) addedRows.add(key);
    for (const key of fileRemovedRows) removedRows.add(key);
    perFile.push({ filename, counts: fileCounts, addedRows: fileAddedRows });
  }

  const signals = [];
  for (const [name] of COUNT_SIGNALS) {
    if (totals[name].added > totals[name].removed) signals.push(name);
  }
  const newRows = [...addedRows].filter((key) => !removedRows.has(key));
  if (newRows.length) signals.push("settings_row_changed");

  if (truncatedFiles.some((file) => file.additions !== 0 || signals.length)) {
    const shown = truncatedFiles.map(fileNameOf).slice(0, NAMED_FILES).join(", ") + (truncatedFiles.length > NAMED_FILES ? " and more" : "");
    return {
      state: "unknown",
      detail: `GitHub omitted the patch for ${shown}`,
      files: truncatedFiles.map(fileNameOf),
      signals: [],
      counts: totals,
    };
  }

  if (signals.length) {
    const newRowSet = new Set(newRows);
    const offending = [];
    for (const entry of perFile) {
      const hitCount = signals.some((signal) => signal !== "settings_row_changed" && entry.counts[signal] && entry.counts[signal].added > entry.counts[signal].removed);
      const hitRow = newRowSet.size > 0 && [...entry.addedRows].some((key) => newRowSet.has(key));
      if (hitCount || hitRow) offending.push(entry.filename);
    }
    return {
      state: "needs_approval",
      files: offending.length ? offending : qualifying.map(fileNameOf),
      signals,
      counts: totals,
    };
  }

  return { state: "clean", files: [], signals: [], counts: totals };
}

function unquoteGitPath(raw) {
  const trimmed = raw.trim();
  if (trimmed.startsWith("\"") && trimmed.endsWith("\"")) {
    return trimmed.slice(1, -1).replace(/\\(["\\])/g, "$1");
  }
  return trimmed;
}

function stripDiffPrefix(raw, prefix) {
  const path = unquoteGitPath(raw);
  return path.startsWith(prefix) ? path.slice(prefix.length) : path;
}

function parseUnifiedDiff(diffText) {
  const text = String(diffText || "");
  if (!text.trim()) return [];
  const sections = text.split(/^diff --git /m).slice(1);
  const files = [];
  for (const section of sections) {
    const lines = section.split(/\r?\n/);
    let oldPath = "";
    let newPath = "";
    let status = "modified";
    let binary = false;
    let hunkStart = -1;
    for (let i = 0; i < lines.length; i += 1) {
      const line = lines[i];
      if (line.startsWith("@@ ")) {
        hunkStart = i;
        break;
      }
      if (line.startsWith("new file mode ")) status = "added";
      else if (line.startsWith("deleted file mode ")) status = "removed";
      else if (line.startsWith("rename from ")) oldPath = unquoteGitPath(line.slice("rename from ".length));
      else if (line.startsWith("rename to ")) newPath = unquoteGitPath(line.slice("rename to ".length));
      else if (line.startsWith("--- ")) {
        const raw = line.slice(4);
        if (raw !== "/dev/null") oldPath = stripDiffPrefix(raw, "a/");
      } else if (line.startsWith("+++ ")) {
        const raw = line.slice(4);
        if (raw !== "/dev/null") newPath = stripDiffPrefix(raw, "b/");
      } else if (line.startsWith("Binary files ") || line === "GIT binary patch") {
        binary = true;
      }
    }
    const filename = newPath || oldPath;
    if (!filename) continue;
    if (binary) {
      files.push({ filename, status, changes: 1, additions: status === "removed" ? 0 : 1, deletions: status === "added" ? 0 : 1 });
      continue;
    }
    if (hunkStart === -1) {
      files.push({ filename, status, changes: 0, additions: 0, deletions: 0, patch: "" });
      continue;
    }
    const patch = lines.slice(hunkStart).join("\n");
    const additions = (patch.match(/^\+/gm) || []).length;
    const deletions = (patch.match(/^-/gm) || []).length;
    files.push({
      filename,
      oldFilename: oldPath || filename,
      status,
      additions,
      deletions,
      changes: additions + deletions,
      patch,
    });
  }
  return files;
}

function readGitDiff(range, cwd = process.cwd()) {
  if (typeof range !== "string" || !range || range.startsWith("-")) {
    throw new Error(`Invalid git diff range: ${String(range)}`);
  }
  return execFileSync("git", ["diff", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/", range], {
    cwd,
    encoding: "utf8",
    maxBuffer: 50 * 1024 * 1024,
  });
}

function readGitBlob(ref, filePath, cwd) {
  if (!ref || !filePath || ref.startsWith("-")) return null;
  try {
    return execFileSync("git", ["show", `${ref}:${filePath}`], {
      cwd,
      encoding: "utf8",
      maxBuffer: 50 * 1024 * 1024,
      stdio: ["ignore", "pipe", "ignore"],
    });
  } catch {
    return null;
  }
}

function resolveDiffRefs(range, cwd) {
  if (range.includes("...")) {
    const [leftRaw, rightRaw] = range.split("...");
    const left = leftRaw || "HEAD";
    const right = rightRaw || "HEAD";
    let beforeRef = left;
    if (!left.startsWith("-") && !right.startsWith("-")) {
      try {
        beforeRef = execFileSync("git", ["merge-base", left, right], {
          cwd,
          encoding: "utf8",
          stdio: ["ignore", "pipe", "ignore"],
        }).trim() || left;
      } catch {
        beforeRef = left;
      }
    }
    return { beforeRef, afterRef: right };
  }
  if (range.includes("..")) {
    const [leftRaw, rightRaw] = range.split("..");
    return { beforeRef: leftRaw || "HEAD", afterRef: rightRaw || "HEAD" };
  }
  return { beforeRef: range, afterRef: null };
}

function attachGitContents(files, range, cwd = process.cwd()) {
  const { beforeRef, afterRef } = resolveDiffRefs(range, cwd);
  return files.map((file) => {
    if (!isDesktopUiSurfaceFile(file.filename) || typeof file.patch !== "string") return file;
    const enriched = { ...file };
    if (afterRef) {
      const content = readGitBlob(afterRef, file.filename, cwd);
      if (content !== null) enriched.content = content;
    } else {
      try {
        enriched.content = fs.readFileSync(path.join(cwd, file.filename), "utf8");
      } catch {
      }
    }
    const beforeContent = readGitBlob(beforeRef, file.oldFilename || file.filename, cwd);
    if (beforeContent !== null) enriched.beforeContent = beforeContent;
    return enriched;
  });
}

function runCli(argv = process.argv.slice(2)) {
  let diffRange = "";
  let commit = "";
  let asJson = false;
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--diff") {
      diffRange = argv[i + 1] || "";
      i += 1;
    } else if (arg === "--commit") {
      commit = argv[i + 1] || "";
      i += 1;
    } else if (arg === "--json") {
      asJson = true;
    } else if (arg === "--help" || arg === "-h") {
      process.stdout.write("Usage: node .github/land/ui-surface.cjs --diff <range> [--json]\n       node .github/land/ui-surface.cjs --commit <sha> [--json]\n");
      return 0;
    } else {
      process.stderr.write(`Unknown argument: ${arg}\n`);
      return 2;
    }
  }
  if (commit) {
    if (!/^[0-9a-f]{7,40}$/i.test(commit)) {
      process.stderr.write(`Invalid commit SHA: ${commit}\n`);
      return 2;
    }
    diffRange = `${commit}~1..${commit}`;
  }
  if (!diffRange) {
    process.stderr.write("Missing --diff <range> or --commit <sha>\n");
    return 2;
  }
  let result;
  try {
    const files = attachGitContents(parseUnifiedDiff(readGitDiff(diffRange)), diffRange);
    result = analyzeFiles(files);
  } catch (error) {
    process.stderr.write(`${error.message || error}\n`);
    return 2;
  }
  if (asJson) {
    process.stdout.write(`${JSON.stringify(result, null, 2)}\n`);
  } else if (result.state === "needs_approval") {
    process.stdout.write(`${UI_SURFACE_NEEDS_APPROVAL} (ui-approved or current-head review): ${result.files.join(", ")} (${result.signals.join(", ")})\n${UI_APPROVAL_GUIDANCE}\n`);
  } else if (result.state === "unknown") {
    process.stdout.write(`Couldn't check UI surfaces: ${result.detail}\n`);
  } else {
    process.stdout.write(`OK (${result.state}): no new or moved UI chrome or Settings controls detected\n`);
  }
  if (result.state === "needs_approval") return 1;
  if (result.state === "unknown") return 2;
  return 0;
}

if (require.main === module) {
  process.exitCode = runCli();
}

module.exports = {
  UI_SURFACE_NEEDS_APPROVAL,
  UI_APPROVAL_GUIDANCE,
  UI_APPROVERS,
  isTruncatedPatch,
  DESKTOP_UI_PREFIXES,
  EXCLUDED_PATH,
  COUNT_SIGNALS,
  SETTINGS_ROW_RE,
  isDesktopUiSurfaceFile,
  inlineTestLines,
  settingsRowKeys,
  parsePatchLines,
  parseUnifiedDiff,
  analyzeFiles,
  readGitDiff,
  runCli,
};
