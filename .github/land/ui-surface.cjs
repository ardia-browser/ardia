const { execFileSync } = require("node:child_process");

const DESKTOP_UI_PREFIXES = ["crates/ardia-ui/src/", "crates/ardia-theme/src/"];
const EXCLUDED_PATH = /(?:^|\/)(?:tests?|i18n)\/|(?:^|\/)tests\.rs$|_tests?\.rs$/;
const NAMED_FILES = 3;

const COUNT_SIGNALS = [
  ["new_element", /\b(?:div|svg|img)\s*\(\s*\)/g],
  ["new_icon", /\bIcon::[A-Z]\w+/g],
  ["new_chrome_shape", /\.(?:rounded_full|rounded_t[lr]?|rounded_b[lr]?|rounded_[lr](?:_full)?|border_1|border_2|border_[lrtb](?:_\d+)?|shadow_\w*)\s*\(/g],
  ["new_settings_control", /\brow\s*\(\s*"|\bControl::(?:Toggle|Popup|Choice|Cards|Checklist|Button|Action|Link|Slider|Segmented)\b/g],
];

const SETTINGS_ROW_RE = /\brow\s*\(\s*"[^"]+"\s*,\s*[A-Z]\w+\s*,/g;

function isDesktopUiSurfaceFile(file) {
  if (typeof file !== "string" || !file.endsWith(".rs") || EXCLUDED_PATH.test(file)) return false;
  return DESKTOP_UI_PREFIXES.some((prefix) => file.startsWith(prefix));
}

function parsePatchLines(patch) {
  const lines = String(patch || "").split(/\r?\n/);
  const hasHunk = lines.some((line) => line.startsWith("@@ "));
  const added = [];
  const removed = [];
  let inHunk = !hasHunk;
  for (const line of lines) {
    if (line.startsWith("@@ ")) {
      inHunk = true;
      continue;
    }
    if (!inHunk) continue;
    if (line.startsWith("+")) {
      if (!hasHunk && line.startsWith("+++ ")) continue;
      added.push(line.slice(1));
    } else if (line.startsWith("-")) {
      if (!hasHunk && line.startsWith("--- ")) continue;
      removed.push(line.slice(1));
    }
  }
  return { added, removed };
}

function countMatches(text, pattern) {
  if (!text) return 0;
  let count = 0;
  const regex = new RegExp(pattern.source, pattern.flags);
  while (regex.exec(text) !== null) count += 1;
  return count;
}

function settingsRowKeys(text) {
  const keys = new Set();
  if (!text) return keys;
  const regex = new RegExp(SETTINGS_ROW_RE.source, SETTINGS_ROW_RE.flags);
  let match;
  while ((match = regex.exec(text)) !== null) {
    keys.add(match[0].replace(/\s+/g, " ").trim());
  }
  return keys;
}

function fileNameOf(file) {
  if (!file || typeof file !== "object") return "";
  return typeof file.filename === "string" ? file.filename : typeof file.path === "string" ? file.path : "";
}

function isTruncatedPatch(file) {
  if (typeof file.patch === "string") return false;
  if (file.additions === 0) return false;
  if (file.changes === 0) return false;
  return true;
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
    if (isTruncatedPatch(file)) {
      truncatedFiles.push(filename);
      continue;
    }
    if (typeof file.patch !== "string") continue;
    const { added, removed } = parsePatchLines(file.patch);
    const addedText = added.join("\n");
    const removedText = removed.join("\n");
    const fileCounts = {};
    for (const [name, pattern] of COUNT_SIGNALS) {
      const a = countMatches(addedText, pattern);
      const r = countMatches(removedText, pattern);
      totals[name].added += a;
      totals[name].removed += r;
      fileCounts[name] = { added: a, removed: r };
    }
    const fileAddedRows = settingsRowKeys(addedText);
    const fileRemovedRows = settingsRowKeys(removedText);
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

  if (truncatedFiles.length) {
    const shown = truncatedFiles.slice(0, NAMED_FILES).join(", ") + (truncatedFiles.length > NAMED_FILES ? " and more" : "");
    return {
      state: "unknown",
      detail: `GitHub omitted the patch for ${shown}`,
      files: truncatedFiles,
      signals: [],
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
    const { added, removed } = parsePatchLines(patch);
    files.push({
      filename,
      status,
      additions: added.length,
      deletions: removed.length,
      changes: added.length + removed.length,
      patch,
    });
  }
  return files;
}

function analyzeDiff(diffText) {
  return analyzeFiles(parseUnifiedDiff(diffText));
}

function readGitDiff(range, cwd = process.cwd()) {
  if (typeof range !== "string" || !range || range.startsWith("-")) {
    throw new Error(`Invalid git diff range: ${String(range)}`);
  }
  return execFileSync("git", ["diff", "--no-color", "--no-ext-diff", range], {
    cwd,
    encoding: "utf8",
    maxBuffer: 50 * 1024 * 1024,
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
    result = analyzeDiff(readGitDiff(diffRange));
  } catch (error) {
    process.stderr.write(`${error.message || error}\n`);
    return 2;
  }
  if (asJson) {
    process.stdout.write(`${JSON.stringify(result, null, 2)}\n`);
  } else if (result.state === "needs_approval") {
    process.stdout.write(`Needs owner UI sign-off (ui-approved): ${result.files.join(", ")} (${result.signals.join(", ")})\n`);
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
  DESKTOP_UI_PREFIXES,
  EXCLUDED_PATH,
  COUNT_SIGNALS,
  SETTINGS_ROW_RE,
  isDesktopUiSurfaceFile,
  parsePatchLines,
  parseUnifiedDiff,
  analyzeFiles,
  analyzeDiff,
  readGitDiff,
  runCli,
};
