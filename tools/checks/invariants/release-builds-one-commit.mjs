import assert from "node:assert/strict";
import { posix } from "node:path";
import { test } from "node:test";
import { workflows } from "../../../scripts/ci/workflows.mjs";

const PLATFORMS = ["_os-macos", "_os-linux", "_os-windows"];
const PICKED = "${{ needs.generalized-tests.outputs.source_sha }}";
const isCheckout = (step) => step.uses?.startsWith("actions/checkout@");
const needs = (job) => [job.needs ?? []].flat();
const GIT = /\bgit((?:\s+(?:(?:-[cC]|--git-dir|--work-tree|--namespace|--config-env)(?:=|\s+)(?:"[^"]*"|'[^']*'|[^\s"'])+|--?[\w-]+(?:=(?:"[^"]*"|'[^']*'|[^\s"'])+)?))*)\s+([a-z][\w-]*)/g;
const FOLDER = /\s(?:-C|--git-dir|--work-tree)(?:=|\s+)((?:"[^"]*"|'[^']*'|[^\s"'])+)/g;
const MOVES = new Set(["checkout", "switch", "reset", "restore", "pull", "merge", "rebase"]);
const SHELL_PREFIX = new Set(["if", "then", "elif", "else", "do", "done", "fi", "!", "{", "time", "exec", "command", "builtin"]);
const DECL_CMD = new Set(["export", "local", "readonly", "declare", "typeset"]);
const GIT_VALUE_OPT = /^(?:-[cC]|--git-dir|--work-tree|--namespace|--config-env)$/;
const WORKTREE_ADD_VALUE_OPT = /^(?:-[bB]|--reason)$/;
const WORKTREE_INSPECT = new Set(["list", "move", "lock", "unlock", "repair"]);
const ROOT_PREFIX = /^(<(?:RUNNER_TEMP|WORKSPACE|WORKTREE:\d+)>)(?:\/+(.*))?$/;
const ENV_ASSIGN = /^([A-Za-z_]\w*)=(.*)$/s;
const SIMPLE_VAR = /^\$(?:\{([A-Za-z_]\w*)\}|([A-Za-z_]\w*))$/;
const gitCommands = (run) =>
  [...run.matchAll(GIT)].map(({ 1: options, 2: name, index }) => ({ name, index, folders: [...options.matchAll(FOLDER)].map((match) => match[1]) }));
const movesCheckout = (run) =>
  gitCommands(run).some(({ name, folders }) => MOVES.has(name) && !(folders.length === 1 && folders[0] === '"$RUNNER_TEMP/metadata"'));

function readSubst(text, start) {
  let depth = 1;
  let quote = null;
  let i = start + 2;
  while (i < text.length && depth > 0) {
    const ch = text[i];
    if (quote === "'") {
      if (ch === "'") quote = null;
      i++;
      continue;
    }
    if (ch === "\\" && i + 1 < text.length) {
      i += 2;
      continue;
    }
    if (quote === '"') {
      if (ch === '"') quote = null;
      else if (ch === "$" && text[i + 1] === "(") i = readSubst(text, i).end - 1;
      i++;
      continue;
    }
    if (ch === "'" || ch === '"') quote = ch;
    else if (ch === "$" && text[i + 1] === "(") {
      i = readSubst(text, i).end;
      continue;
    } else if (ch === "(") depth++;
    else if (ch === ")") depth--;
    i++;
  }
  return { body: text.slice(start + 2, depth === 0 ? i - 1 : i), end: i };
}

function shellEvents(text) {
  const events = [];
  let words = [];
  let redirects = [];
  let expectRedirect = false;
  let i = 0;
  const pushWord = (word) => {
    if (expectRedirect) {
      redirects.push(word);
      expectRedirect = false;
    } else {
      words.push(word);
    }
  };
  const flush = () => {
    if (!words.length && !redirects.length) return;
    for (const word of [...words, ...redirects])
      for (const subst of word.substs) {
        events.push({ kind: "push" });
        events.push(...shellEvents(subst));
        events.push({ kind: "pop" });
      }
    events.push({ kind: "cmd", words, redirects });
    words = [];
    redirects = [];
    expectRedirect = false;
  };
  while (i < text.length) {
    const ch = text[i];
    if (ch === " " || ch === "\t" || ch === "\r") {
      i++;
      continue;
    }
    if (ch === "#") {
      while (i < text.length && text[i] !== "\n") i++;
      continue;
    }
    if (ch === "\n" || ch === ";") {
      flush();
      i++;
      continue;
    }
    if (ch === "(" || ch === ")") {
      flush();
      events.push({ kind: ch === "(" ? "push" : "pop" });
      i++;
      continue;
    }
    if ((ch === "&" && text[i + 1] === "&") || (ch === "|" && text[i + 1] === "|")) {
      flush();
      i += 2;
      continue;
    }
    if (ch === "|" || ch === "&") {
      flush();
      i++;
      continue;
    }
    const redir = text.slice(i).match(/^(\d*)(<<<|<<-?|>>|[<>]&?)/);
    if (redir) {
      i += redir[0].length;
      if (redir[2] === "<<<" || redir[2] === "<<" || redir[2] === "<<-") continue;
      expectRedirect = true;
      continue;
    }
    const parts = [];
    const substs = [];
    while (i < text.length && !/[\s;|&()<>]/.test(text[i])) {
      const c = text[i];
      if (c === "'") {
        const end = text.indexOf("'", i + 1);
        const stop = end < 0 ? text.length : end;
        parts.push({ text: text.slice(i + 1, stop), single: true });
        i = end < 0 ? text.length : end + 1;
      } else if (c === '"') {
        i++;
        let buf = "";
        while (i < text.length && text[i] !== '"') {
          if (text[i] === "\\" && i + 1 < text.length && /[\\"$`\n]/.test(text[i + 1])) {
            if (text[i + 1] !== "\n") {
              if (buf) parts.push({ text: buf, single: false });
              buf = "";
              parts.push({ text: text[i + 1], single: true });
            }
            i += 2;
          } else if (text.startsWith("${{", i)) {
            const end = text.indexOf("}}", i + 3);
            const stop = end < 0 ? text.length : end + 2;
            buf += text.slice(i, stop);
            i = stop;
          } else if (text[i] === "$" && text[i + 1] === "(") {
            const isArith = text[i + 2] === "(";
            const sub = readSubst(text, i);
            if (!isArith) substs.push(sub.body);
            buf += text.slice(i, sub.end);
            i = sub.end;
          } else if (text[i] === "`") {
            let j = i + 1;
            while (j < text.length && text[j] !== "`") j += text[j] === "\\" ? 2 : 1;
            substs.push(text.slice(i + 1, j));
            buf += text.slice(i, Math.min(j + 1, text.length));
            i = Math.min(j + 1, text.length);
          } else {
            buf += text[i++];
          }
        }
        if (buf) parts.push({ text: buf, single: false });
        if (text[i] === '"') i++;
      } else if (c === "\\" && i + 1 < text.length) {
        if (text[i + 1] !== "\n") parts.push({ text: text[i + 1], single: true });
        i += 2;
      } else if (text.startsWith("${{", i)) {
        const end = text.indexOf("}}", i + 3);
        const stop = end < 0 ? text.length : end + 2;
        parts.push({ text: text.slice(i, stop), single: false });
        i = stop;
      } else if (c === "$" && text[i + 1] === "{") {
        let j = i + 2;
        let depth = 1;
        while (j < text.length && depth > 0) {
          if (text[j] === "\\" && j + 1 < text.length) {
            j += 2;
            continue;
          }
          if (text[j] === "{") depth++;
          else if (text[j] === "}") depth--;
          j++;
        }
        parts.push({ text: text.slice(i, j), single: false });
        i = j;
      } else if (c === "$" && /[A-Za-z_]/.test(text[i + 1] ?? "")) {
        let j = i + 2;
        while (j < text.length && /\w/.test(text[j])) j++;
        parts.push({ text: text.slice(i, j), single: false });
        i = j;
      } else if (c === "$" && text[i + 1] === "(") {
        const isArith = text[i + 2] === "(";
        const sub = readSubst(text, i);
        if (!isArith) substs.push(sub.body);
        parts.push({ text: text.slice(i, sub.end), single: false });
        i = sub.end;
      } else if (c === "`") {
        let j = i + 1;
        while (j < text.length && text[j] !== "`") j += text[j] === "\\" ? 2 : 1;
        substs.push(text.slice(i + 1, j));
        parts.push({ text: text.slice(i, Math.min(j + 1, text.length)), single: false });
        i = Math.min(j + 1, text.length);
      } else {
        let start = i;
        while (i < text.length && !/[\s;|&()<>'"\\$`]/.test(text[i])) i++;
        if (i === start) {
          parts.push({ text: text[i], single: false });
          i++;
        } else {
          parts.push({ text: text.slice(start, i), single: false });
        }
      }
    }
    pushWord({ parts, substs });
  }
  flush();
  return events;
}

function getEnv(vars, name) {
  if (vars.has(name)) return vars.get(name);
  const lower = name.toLowerCase();
  for (const [key, value] of vars) if (key.toLowerCase() === lower) return value;
  return undefined;
}

function expandRaw(text, vars, outputs, cwd, expandShell) {
  let out = String(text).replace(/\$\{\{\s*([^}]+?)\s*\}\}/g, (match, expr) => {
    const key = expr.trim().toLowerCase();
    if (key === "runner.temp") return "<RUNNER_TEMP>";
    if (key === "github.workspace") return "<WORKSPACE>";
    const envMatch = expr.trim().match(/^env\.([A-Za-z_]\w*)$/i);
    if (envMatch) return getEnv(vars, envMatch[1]) ?? match;
    const outMatch = expr.trim().match(/^steps\.([\w-]+)\.outputs\.([\w-]+)$/i);
    if (outMatch) return outputs.get(`${outMatch[1].toLowerCase()}.${outMatch[2].toLowerCase()}`) ?? match;
    return match;
  });
  if (!expandShell) return out;
  for (let pass = 0; pass < 5; pass++) {
    const next = out.replace(/\$\{([A-Za-z_]\w*)\}|\$([A-Za-z_]\w*)/g, (match, braced, bare) => {
      const name = braced ?? bare;
      if (name === "RUNNER_TEMP") return "<RUNNER_TEMP>";
      if (name === "GITHUB_WORKSPACE") return "<WORKSPACE>";
      if (name === "PWD") return cwd ?? "<WORKSPACE>";
      return vars.has(name) ? vars.get(name) : match;
    });
    if (next === out) break;
    out = next;
  }
  return out;
}

const rawWord = (word) => word.parts.map((part) => part.text).join("");
function expandWord(word, vars, outputs, cwd) {
  const grouped = [];
  for (const part of word.parts) {
    const prev = grouped.at(-1);
    if (prev && prev.single === part.single) prev.text += part.text;
    else grouped.push({ text: part.text, single: part.single });
  }
  return grouped.map((part) => expandRaw(part.text, vars, outputs, cwd, !part.single)).join("");
}

function normalizePath(raw, base = "<WORKSPACE>") {
  const trimmed = String(raw).trim();
  if (!trimmed || /^[a-z][a-z0-9+.-]*:\/\//i.test(trimmed)) return null;
  if (trimmed.startsWith("/")) return posix.normalize(trimmed).replace(/\/+$/, "") || "/";
  const rooted = trimmed.match(ROOT_PREFIX);
  if (rooted) {
    const rel = posix.normalize(rooted[2] ?? "").replace(/\/+$/, "");
    return !rel || rel === "." ? rooted[1] : `${rooted[1]}/${rel}`;
  }
  if (!base || trimmed.startsWith("$") || trimmed.startsWith("~")) return null;
  return normalizePath(`${base}/${trimmed}`, null);
}

const isExplicitOrSlashPath = (value) => value.startsWith("/") || value.startsWith("<") || value.includes("/");
const hitsWorktree = (path, worktrees) =>
  Boolean(path) && [...worktrees].some((dir) => path === dir || (dir === "/" ? path.startsWith("/") : path.startsWith(`${dir}/`)));

function shellDashCScript(cmd, args) {
  if (!/^(?:sh|bash|dash|zsh|ksh|ash)$/.test(posix.basename(cmd))) return null;
  for (let i = 0; i < args.length; i++) {
    const arg = args[i];
    if (arg === "--") break;
    if (arg === "-o" || arg === "+o" || /^-[A-Za-z]*o$/.test(arg)) {
      i++;
      continue;
    }
    if (arg === "-c" || /^-[A-Za-z]*c[A-Za-z]*$/.test(arg)) return args[i + 1] ?? null;
    if (!arg.startsWith("-") && !arg.startsWith("+")) return null;
  }
  return null;
}

const decodeEscapes = (text) => text.replace(/\\([nrt\\])/g, (_, ch) => ({ n: "\n", r: "\r", t: "\t", "\\": "\\" }[ch]));

function extractExportPairs(cmd, args) {
  const name = posix.basename(cmd);
  const items = [];
  if (name === "echo") {
    let i = 0;
    let interpret = false;
    while (i < args.length && /^-[neE]+$/.test(args[i])) {
      for (const flag of args[i].slice(1)) {
        if (flag === "e") interpret = true;
        else if (flag === "E") interpret = false;
      }
      i++;
    }
    const joined = args.slice(i).join(" ");
    if (joined) items.push(interpret ? decodeEscapes(joined) : joined);
  } else if (name === "printf" && args.length) {
    const start = args[0] === "--" ? 1 : 0;
    const fmt = args[start];
    const rest = args.slice(start + 1);
    if (fmt != null) {
      let index = 0;
      do {
        const prev = index;
        items.push(fmt.replace(/\\([nrt\\])|%(%|s)/g, (_, esc, spec) => {
          if (esc) return { n: "\n", r: "\r", t: "\t", "\\": "\\" }[esc];
          if (spec === "%") return "%";
          return rest[index++] ?? "";
        }));
        if (index === prev || index >= rest.length) break;
      } while (true);
    }
  }
  const pairs = [];
  for (const item of items)
    for (const line of item.split(/\r?\n/)) {
      const match = line.match(ENV_ASSIGN);
      if (match) pairs.push([match[1], match[2]]);
    }
  return pairs;
}

function resolveWorkingDir(step, vars, outputs, defaultWd) {
  const rawWd = step["working-directory"] ?? defaultWd;
  if (rawWd == null || String(rawWd).trim() === "") return "<WORKSPACE>";
  return normalizePath(expandRaw(rawWd, vars, outputs, "<WORKSPACE>", false), "<WORKSPACE>");
}

function analyzePublishStep(step, text, state, defaultWd) {
  let vars = new Map([...state.baseEnv, ...state.exportedEnv]);
  const stepWorktrees = new Set();
  const stepExportsEnv = new Map();
  const stepExportsOut = new Map();
  const blockStack = [];
  const scopeStack = [];
  let dirStack = [];
  let addedAny = false;
  let reused = false;

  const checkPath = (candidate, base, allowBare) => {
    if (!candidate) return;
    if (!allowBare && !isExplicitOrSlashPath(candidate)) return;
    const norm = normalizePath(candidate, base);
    if (hitsWorktree(norm, state.worktrees)) reused = true;
  };
  const checkWordCandidates = (value, base) => {
    checkPath(value, base, false);
    const eq = value.match(/^[^=]+=(.+)$/s);
    if (eq) checkPath(eq[1], base, false);
    const flag = value.match(/^-[A-Za-z](.+)$/s);
    if (flag) checkPath(flag[1], base, false);
  };
  const recordExport = (target, key, val, base) => {
    const stored = isExplicitOrSlashPath(val) ? (normalizePath(val, base) ?? val) : val;
    target.set(key, stored);
  };

  for (const [key, raw] of Object.entries(step.env ?? {})) {
    const expanded = expandRaw(raw, vars, state.exportedOutputs, "<WORKSPACE>", false);
    checkPath(expanded, "<WORKSPACE>", false);
    vars.set(key, expanded);
  }
  const initialCwd = resolveWorkingDir(step, vars, state.exportedOutputs, defaultWd);
  let cwd = initialCwd;
  if (hitsWorktree(cwd, state.worktrees)) reused = true;
  if (step.uses?.startsWith("./")) checkPath(expandRaw(step.uses, vars, state.exportedOutputs, "<WORKSPACE>", false), "<WORKSPACE>", true);

  const allocDynamic = () => `<WORKTREE:${state.dynamicCount++}>`;
  const pushScope = () => scopeStack.push({ cwd, vars: new Map(vars), dirStack: [...dirStack] });
  const popScope = () => {
    if (!scopeStack.length) return;
    ({ cwd, vars, dirStack } = scopeStack.pop());
  };

  const runCmd = (words, redirects, depth) => {
    const expandedRedirects = redirects.map((word) => expandWord(word, vars, state.exportedOutputs, cwd));
    for (const target of expandedRedirects) checkWordCandidates(target, cwd);
    const writesEnv = redirects.some((word) => /(?:^|\$|\{)GITHUB_ENV\b/.test(rawWord(word)) || /GITHUB_ENV/.test(expandWord(word, vars, state.exportedOutputs, cwd)));
    const writesOut = redirects.some((word) => /(?:^|\$|\{)GITHUB_OUTPUT\b/.test(rawWord(word)) || /GITHUB_OUTPUT/.test(expandWord(word, vars, state.exportedOutputs, cwd)));

    let start = 0;
    while (start < words.length && SHELL_PREFIX.has(rawWord(words[start]))) {
      if (rawWord(words[start]) === "{") blockStack.push([]);
      start++;
    }
    const body = words.slice(start);
    if (body.length === 1 && rawWord(body[0]) === "}") {
      const collected = blockStack.pop() ?? [];
      for (const [key, val, base] of collected) {
        if (writesEnv) recordExport(stepExportsEnv, key, val, base);
        if (writesOut) recordExport(stepExportsOut, key, val, base);
        if (!writesEnv && !writesOut && blockStack.length) blockStack.at(-1).push([key, val, base]);
      }
      return;
    }
    if (!body.length) return;

    const firstRaw = rawWord(body[0]);
    if (DECL_CMD.has(firstRaw)) {
      for (const word of body.slice(1)) {
        const raw = rawWord(word);
        if (raw.startsWith("-")) continue;
        const exp = expandWord(word, vars, state.exportedOutputs, cwd);
        checkWordCandidates(exp, cwd);
        const match = raw.match(ENV_ASSIGN);
        if (match) {
          const val = /\$\(|`/.test(match[2]) ? `<DYNAMIC:${state.dynamicCount++}>` : expandWord({ parts: word.parts, substs: [] }, vars, state.exportedOutputs, cwd).slice(match[1].length + 1);
          vars.set(match[1], val);
        }
      }
      return;
    }

    let idx = 0;
    const prefixAssigns = [];
    while (idx < body.length && ENV_ASSIGN.test(rawWord(body[idx]))) {
      const word = body[idx++];
      const raw = rawWord(word);
      const match = raw.match(ENV_ASSIGN);
      const val = /\$\(|`/.test(match[2]) ? `<DYNAMIC:${state.dynamicCount++}>` : expandWord({ parts: word.parts, substs: [] }, vars, state.exportedOutputs, cwd).slice(match[1].length + 1);
      checkPath(val, cwd, false);
      prefixAssigns.push([match[1], val]);
    }
    if (idx === body.length) {
      for (const [key, val] of prefixAssigns) vars.set(key, val);
      return;
    }

    const cmdWords = body.slice(idx);
    const expanded = cmdWords.map((word) => expandWord(word, vars, state.exportedOutputs, cwd));
    for (const value of expanded) checkWordCandidates(value, cwd);
    const [cmd, ...args] = expanded;
    const baseName = posix.basename(cmd);

    if (baseName === "cd") {
      let target = null;
      for (let i = 0; i < args.length; i++) {
        if (args[i] === "--") { target = args[i + 1] ?? null; break; }
        if (/^-[LPe@]+$/.test(args[i])) continue;
        target = args[i];
        break;
      }
      if (target === null || target === "-") cwd = null;
      else {
        checkPath(target, cwd, true);
        cwd = normalizePath(target, cwd);
      }
      return;
    }
    if (baseName === "pushd") {
      let target = null;
      for (let i = 0; i < args.length; i++) {
        if (args[i] === "--") { target = args[i + 1] ?? null; break; }
        if (args[i] === "-n") continue;
        target = args[i];
        break;
      }
      dirStack.push(cwd);
      if (target !== null) {
        checkPath(target, cwd, true);
        cwd = normalizePath(target, cwd);
      }
      return;
    }
    if (baseName === "popd") {
      if (dirStack.length) cwd = dirStack.pop();
      return;
    }
    if (baseName === "env") {
      let envDir = null;
      let i = 0;
      while (i < args.length) {
        const arg = args[i];
        if (arg === "--") { i++; break; }
        if (arg === "-C" || arg === "--chdir") { envDir = args[i + 1] ?? null; i += 2; continue; }
        if (arg.startsWith("--chdir=")) { envDir = arg.slice(8); i++; continue; }
        if (arg.startsWith("-C") && arg.length > 2) { envDir = arg.slice(2); i++; continue; }
        if (arg === "-u" || arg === "--unset") { i += 2; continue; }
        if (arg.startsWith("-") || ENV_ASSIGN.test(arg)) { i++; continue; }
        break;
      }
      if (envDir !== null) checkPath(envDir, cwd, true);
      const saved = cwd;
      if (envDir !== null) cwd = normalizePath(envDir, cwd);
      if (i < args.length && depth < 4) runCmd(cmdWords.slice(i + 1), [], depth + 1);
      cwd = saved;
      return;
    }
    const inline = shellDashCScript(cmd, args);
    if (inline !== null && depth < 4) {
      pushScope();
      walk(shellEvents(inline), depth + 1);
      popScope();
      return;
    }
    if (baseName === "eval" && depth < 4) {
      walk(shellEvents(args.join(" ")), depth + 1);
      return;
    }
    if (baseName === "git") {
      let gitC = cwd;
      let i = 0;
      while (i < args.length && args[i].startsWith("-")) {
        const opt = args[i];
        if (opt === "--") { i++; break; }
        if (opt === "-C") {
          const dir = args[i + 1];
          checkPath(dir, gitC, true);
          gitC = normalizePath(dir, gitC);
          i += 2;
          continue;
        }
        if (opt.startsWith("-C") && opt.length > 2) {
          const dir = opt.slice(2);
          checkPath(dir, gitC, true);
          gitC = normalizePath(dir, gitC);
          i++;
          continue;
        }
        if (opt === "--work-tree" || opt === "--git-dir") {
          checkPath(args[i + 1], gitC, true);
          i += 2;
          continue;
        }
        if (opt.startsWith("--work-tree=") || opt.startsWith("--git-dir=")) {
          checkPath(opt.slice(opt.indexOf("=") + 1), gitC, true);
          i++;
          continue;
        }
        if (GIT_VALUE_OPT.test(opt)) { i += 2; continue; }
        i++;
      }
      if (args[i] === "worktree") {
        const sub = args[i + 1];
        const rest = args.slice(i + 2);
        const restRaw = cmdWords.slice(i + 3);
        if (sub === "add") {
          addedAny = true;
          let endOpts = false;
          for (let j = 0; j < rest.length; j++) {
            const tok = rest[j];
            if (!endOpts && tok === "--") { endOpts = true; continue; }
            if (!endOpts && tok.startsWith("-")) {
              if (WORKTREE_ADD_VALUE_OPT.test(tok)) j++;
              continue;
            }
            if (/<DYNAMIC:\d+>|\$\(|`/.test(tok)) {
              const id = allocDynamic();
              stepWorktrees.add(id);
              const varMatch = restRaw[j] && rawWord(restRaw[j]).match(SIMPLE_VAR);
              if (varMatch) vars.set(varMatch[1] ?? varMatch[2], id);
            } else {
              const dir = normalizePath(tok, gitC);
              if (hitsWorktree(dir, state.worktrees)) reused = true;
              if (dir) stepWorktrees.add(dir);
            }
            break;
          }
        } else if (sub === "move") {
          addedAny = true;
          const pos = [];
          let endOpts = false;
          for (let j = 0; j < rest.length; j++) {
            if (!endOpts && rest[j] === "--") { endOpts = true; continue; }
            if (!endOpts && rest[j].startsWith("-")) continue;
            pos.push([rest[j], restRaw[j]]);
          }
          for (const [tok] of pos.slice(0, 2)) checkPath(tok, gitC, true);
          if (pos[1]) {
            const [dst, dstRaw] = pos[1];
            if (/<DYNAMIC:\d+>|\$\(|`/.test(dst)) {
              const id = allocDynamic();
              stepWorktrees.add(id);
              const varMatch = dstRaw && rawWord(dstRaw).match(SIMPLE_VAR);
              if (varMatch) vars.set(varMatch[1] ?? varMatch[2], id);
            } else {
              const dir = normalizePath(dst, gitC);
              if (dir) stepWorktrees.add(dir);
            }
          }
        } else if (sub === "remove") {
          let endOpts = false;
          for (const tok of rest) {
            if (!endOpts && tok === "--") { endOpts = true; continue; }
            if (!endOpts && tok.startsWith("-")) continue;
            checkPath(tok, gitC, true);
            break;
          }
        } else if (WORKTREE_INSPECT.has(sub) && state.hasWorktree) {
          reused = true;
        }
      }
      return;
    }

    const pairs = extractExportPairs(cmd, args);
    if (pairs.length) {
      for (const [key, val] of pairs) {
        if (writesEnv) recordExport(stepExportsEnv, key, val, cwd);
        if (writesOut) recordExport(stepExportsOut, key, val, cwd);
        if (!writesEnv && !writesOut && blockStack.length) blockStack.at(-1).push([key, val, cwd]);
      }
    }
  };

  const walk = (events, depth = 0) => {
    for (const event of events) {
      if (event.kind === "push") pushScope();
      else if (event.kind === "pop") popScope();
      else runCmd(event.words, event.redirects, depth);
    }
  };

  walk(shellEvents(text));
  if (addedAny) {
    state.hasWorktree = true;
    for (const dir of stepWorktrees) state.worktrees.add(dir);
  }
  for (const [key, val] of stepExportsEnv) state.exportedEnv.set(key, val);
  if (step.id) {
    const id = step.id.toLowerCase();
    for (const [key, val] of stepExportsOut) state.exportedOutputs.set(`${id}.${key.toLowerCase()}`, val);
  }
  return { reused, startsInWorkspace: initialCwd === "<WORKSPACE>" };
}

function runsOnlyReleaseScripts(run, hasEarlierWorktree, startsInWorkspace) {
  const added = gitCommands(run).find(({ name }) => name === "worktree");
  if (!added && !hasEarlierWorktree) return true;
  const limit = added ? run.slice(0, added.index) : run;
  const before = startsInWorkspace ? limit.split(/\b(?:cd|pushd)\b/)[0] : "";
  const anchored = [...before.matchAll(/^(\w+)="\$PWD\/scripts\/[\w/-]+\.mjs"$/gm)];
  const names = anchored.map((match) => match[1]).filter((name) => run.split(`${name}=`).length === 2);
  const rest = anchored.reduce((text, [line]) => text.replace(line, ""), run);
  return !rest.includes("scripts/") && [...run.matchAll(/\bnode\s+(\S+)/g)].every(([, script]) => names.some((name) => script === `"$${name}"`));
}

function problems({ release, ...platforms }) {
  const found = [];
  const check = (ok, message) => ok || found.push(message);
  for (const [name, { on, jobs }] of Object.entries(platforms)) {
    check(on.workflow_call.inputs.ref?.default === "", `${name} takes an optional ref`);
    for (const [id, { steps }] of Object.entries(jobs))
      for (const step of steps.filter(isCheckout)) check(step.with?.ref === "${{ inputs.ref }}", `${name}/${id} checks out inputs.ref`);
  }
  const { "generalized-tests": picks, "windows-signpath": signpath, ...jobs } = release.jobs;
  check(signpath.if.includes("inputs.commit == ''"), "SignPath, which builds main, refuses commit");
  check(picks.outputs.source_sha === "${{ steps.source.outputs.source_sha }}", "generalized-tests outputs the picked commit");
  const at = (match) => picks.steps.findIndex(match);
  const [checkout, source, moved] = [at(isCheckout), at(({ id }) => id === "source"), at(({ run }) => run?.startsWith("git checkout --force --detach"))];
  check(checkout === 0 && source > checkout && moved === source + 1, "generalized-tests picks the commit, then checks it out");
  check(picks.steps[moved]?.run === 'git checkout --force --detach "$SOURCE_SHA"' && picks.steps[moved]?.env.SOURCE_SHA === "${{ steps.source.outputs.source_sha }}", "generalized-tests checks out the picked commit");
  check(picks.steps.find(({ id }) => id === "plan")?.env.SOURCE_SHA === "${{ steps.source.outputs.source_sha }}", "generalized-tests looks up the picked commit's CI");
  picks.steps.forEach((step, index) => {
    const repository = step.uses?.startsWith("./") || /\bscripts\//.test(step.run ?? "");
    check(!repository || index === source || index > moved, `generalized-tests runs ${step.name ?? step.uses} on the picked commit`);
    check(!isCheckout(step) || index === checkout, "generalized-tests checks out once");
  });
  const defaultWd = jobs.publish.defaults?.run?.["working-directory"] ?? release.defaults?.run?.["working-directory"];
  const baseEnv = new Map();
  for (const sourceEnv of [release.env, jobs.publish.env])
    for (const [key, raw] of Object.entries(sourceEnv ?? {}))
      baseEnv.set(key, expandRaw(raw, baseEnv, new Map(), "<WORKSPACE>", false));
  const state = { baseEnv, exportedEnv: new Map(), exportedOutputs: new Map(), worktrees: new Set(), hasWorktree: false, dynamicCount: 0 };
  for (const step of jobs.publish.steps) {
    const label = step.name ?? step.id ?? step.uses ?? "(unnamed)";
    const text = (step.run ?? "").replaceAll("\\\n", " ");
    const hadWorktree = state.hasWorktree;
    const { reused, startsInWorkspace } = analyzePublishStep(step, text, state, defaultWd);
    check(!movesCheckout(text), `publish stays on the picked commit in ${label}`);
    check(runsOnlyReleaseScripts(text, hadWorktree, startsInWorkspace), `publish runs only the picked commit's scripts in ${label}`);
    check(!reused, `publish never reuses an earlier main worktree in ${label}`);
  }
  for (const [id, job] of Object.entries(jobs)) {
    const refs = job.uses ? [job.with?.ref] : job.steps.filter(isCheckout).map((step) => step.with?.ref);
    for (const ref of refs) check(ref === PICKED, `release/${id} builds the picked commit`);
    check(!refs.length || needs(job).includes("generalized-tests"), `release/${id} can read the picked commit`);
  }
  for (const [name, workflow] of Object.entries({ release, ...platforms }))
    check(!/github\.sha|GITHUB_SHA/i.test(JSON.stringify(workflow)), `${name} never reads the dispatched commit`);
  return found;
}

const real = () => structuredClone(Object.fromEntries(["release", ...PLATFORMS].map((name) => [name, workflows[name]])));

test("every release job builds, signs, tests and tags the commit generalized-tests picked, not main's newest one", () => {
  assert.deepEqual(problems(real()), []);
});

test("the release commit check catches each way back to the dispatched commit", () => {
  const broken = (change) => {
    const files = real();
    change(files);
    return problems(files);
  };
  for (const name of PLATFORMS)
    for (const [id, { steps }] of Object.entries(workflows[name].jobs))
      steps.forEach((step, index) => {
        if (isCheckout(step)) assert.deepEqual(broken((files) => delete files[name].jobs[id].steps[index].with.ref), [`${name}/${id} checks out inputs.ref`]);
      });
  for (const id of ["macos", "linux", "windows"]) assert.deepEqual(broken(({ release }) => delete release.jobs[id].with.ref), [`release/${id} builds the picked commit`]);
  assert.deepEqual(broken(({ release }) => delete release.jobs.publish.steps.find(isCheckout).with.ref), ["release/publish builds the picked commit"]);
  assert.deepEqual(broken(({ release }) => (release.jobs.publish.needs = ["macos"])), ["release/publish can read the picked commit"]);
  assert.deepEqual(broken(({ release }) => (release.jobs.publish.env.TAG_SHA = "${{ github.sha }}")), ["release never reads the dispatched commit"]);
  const plan = (release) => release.jobs["generalized-tests"].steps.find(({ id }) => id === "plan");
  for (const other of ["${{ github.workflow_sha }}", "${{ inputs.commit }}", undefined])
    assert.deepEqual(broken(({ release }) => (plan(release).env.SOURCE_SHA = other)), ["generalized-tests looks up the picked commit's CI"]);
  const site = "Update Nix pins and site downloads";
  const siteStep = (from, to) =>
    broken(({ release }) => {
      const step = release.jobs.publish.steps.find(({ name }) => name === site);
      assert.ok(step.run.includes(from), from);
      step.run = step.run.replace(from, () => to);
    });
  const fetched = "git fetch origin main\n";
  for (const command of [
    "git checkout --force --detach FETCH_HEAD",
    "git -c core.hooksPath=/dev/null checkout --force --detach FETCH_HEAD",
    'git -c "core.hooksPath=/dev/null" -c user.name="a b" switch --detach FETCH_HEAD',
    "git -c core.hooksPath=/dev/null \\\n  checkout FETCH_HEAD",
    "git --no-pager checkout FETCH_HEAD",
    'git -C "$GITHUB_WORKSPACE" checkout FETCH_HEAD',
    'git -C "$RUNNER_TEMP/metadata" -C "$GITHUB_WORKSPACE" checkout FETCH_HEAD',
    'git -C "$RUNNER_TEMP/metadata" --work-tree="$PWD" checkout FETCH_HEAD',
    "git -c core.hooksPath=/dev/null pull origin main",
  ])
    assert.deepEqual(siteStep(fetched, `${fetched}${command}\n`), [`publish stays on the picked commit in ${site}`], command);
  const call = 'node "$validated"';
  for (const [from, to] of [
    [call, "node scripts/release/site-version.mjs"],
    [call, "node ./scripts/release/site-version.mjs"],
    [call, 'node "$site/scripts/release/site-version.mjs"'],
    [call, 'node "$PWD/scripts/release/site-version.mjs"'],
    [call, 'node "$other"'],
    [call, `node --import ./hook.mjs "$validated"`],
    [call, `bash scripts/release/feed.sh && ${call}`],
    ['validated="$PWD/', 'validated="$site/'],
    ['validated="$PWD/', 'cd "$RUNNER_TEMP/site"\nvalidated="$PWD/'],
    ['validated="$PWD/', 'pushd "$RUNNER_TEMP/site"\nvalidated="$PWD/'],
    [fetched, `${fetched}validated="$site/version.mjs"\n`],
  ])
    assert.deepEqual(siteStep(from, to), [`publish runs only the picked commit's scripts in ${site}`], to);
  assert.ok(broken(({ release }) => release.jobs["generalized-tests"].steps.splice(3, 1)).length > 0, "no switch to the picked commit");
  assert.ok(broken(({ release }) => release.jobs["generalized-tests"].steps.splice(1, 0, { uses: "./.github/actions/checks" })).length > 0, "checks before the switch");
});

test("the release commit check catches later publish steps reusing an earlier main worktree and accepts valid isolated worktrees", () => {
  const nix = "Update Nix pins and site downloads";
  const broken = (change) => {
    const files = real();
    change(files);
    return problems(files);
  };
  const after = (...steps) => ({ release }) => {
    const list = release.jobs.publish.steps;
    list.splice(list.findIndex(({ name }) => name === nix) + 1, 0, ...steps);
  };
  const replaceNix = (from, to) => ({ release }) => {
    const step = release.jobs.publish.steps.find(({ name }) => name === nix);
    assert.ok(step.run.includes(from), from);
    step.run = step.run.replace(from, () => to);
  };
  const scriptsMsg = (name) => `publish runs only the picked commit's scripts in ${name}`;
  const reuseMsg = (name) => `publish never reuses an earlier main worktree in ${name}`;

  for (const [step, expected] of [
    [{ name: "Refresh site metadata", run: 'cd "$RUNNER_TEMP/site"\nnode scripts/release/site-version.mjs "$VERSION"' }, [scriptsMsg("Refresh site metadata"), reuseMsg("Refresh site metadata")]],
    [{ name: "Cross-cd", run: 'cd "$RUNNER_TEMP/site" && ls' }, [reuseMsg("Cross-cd")]],
    [{ name: "Cross-cd-unquoted", run: "cd $RUNNER_TEMP/site && ls" }, [reuseMsg("Cross-cd-unquoted")]],
    [{ name: "Cross-cd-unquoted-braced", run: "cd ${RUNNER_TEMP}/site && ls" }, [reuseMsg("Cross-cd-unquoted-braced")]],
    [{ name: "Cross-node", run: 'node "$RUNNER_TEMP/site/scripts/release/extra.mjs"' }, [scriptsMsg("Cross-node"), reuseMsg("Cross-node")]],
    [{ name: "Cross-git", run: 'git -C "$RUNNER_TEMP/site" status' }, [reuseMsg("Cross-git")]],
    [{ name: "Cross-git-unquoted", run: "git -C $RUNNER_TEMP/site status" }, [reuseMsg("Cross-git-unquoted")]],
    [{ name: "Cross-braced", run: 'cd "${RUNNER_TEMP}/site" && ls' }, [reuseMsg("Cross-braced")]],
    [{ name: "Cross-expr", run: 'cd "${{ runner.temp }}/site" && ls' }, [reuseMsg("Cross-expr")]],
    [{ name: "Cross-expr-unquoted", run: "cd ${{ runner.temp }}/site && ls" }, [reuseMsg("Cross-expr-unquoted")]],
    [{ name: "Cross-wd", "working-directory": "${{ runner.temp }}/site", run: "ls" }, [reuseMsg("Cross-wd")]],
    [{ name: "Cross-wd-node", "working-directory": "${{ runner.temp }}/site", run: 'node scripts/release/site-version.mjs "$VERSION"' }, [scriptsMsg("Cross-wd-node"), reuseMsg("Cross-wd-node")]],
    [{ name: "Cross-env", env: { SITE_DIR: "${{ runner.temp }}/site" }, run: 'cd "$SITE_DIR" && ls' }, [reuseMsg("Cross-env")]],
    [{ name: "Cross-var", run: 'base="$RUNNER_TEMP"\ncd "$base/site" && ls' }, [reuseMsg("Cross-var")]],
    [{ name: "Cross-quotes", run: 'cd "$RUNNER_TEMP"/"site" && ls' }, [reuseMsg("Cross-quotes")]],
    [{ name: "Cross-dotdot", run: 'cd "$RUNNER_TEMP/./foo/../site/" && ls' }, [reuseMsg("Cross-dotdot")]],
    [{ name: "Cross-two-cd", run: 'cd "$RUNNER_TEMP"\ncd site\nls' }, [reuseMsg("Cross-two-cd")]],
    [{ name: "Cross-pushd", run: 'pushd "$RUNNER_TEMP/site" && ls' }, [reuseMsg("Cross-pushd")]],
    [{ name: "Cross-env-chdir", run: 'env --chdir="$RUNNER_TEMP/site" ls' }, [reuseMsg("Cross-env-chdir")]],
    [{ name: "Cross-bash-c", run: `bash -c 'cd "$RUNNER_TEMP/site" && ls'` }, [reuseMsg("Cross-bash-c")]],
    [{ name: "Cross-eval", run: `eval 'cd "$RUNNER_TEMP/site"'` }, [reuseMsg("Cross-eval")]],
    [{ name: "Cross-list", run: 'dir=$(git worktree list --porcelain | tail -n 1)\ncd "$dir" && ls' }, [reuseMsg("Cross-list")]],
    [{ name: "Cross-unanchored", run: 'cd "$OTHER"\nnode scripts/release/site-version.mjs "$VERSION"' }, [scriptsMsg("Cross-unanchored")]],
    [{ name: "Cross-readd", run: 'git worktree add --detach "$RUNNER_TEMP/site" FETCH_HEAD' }, [reuseMsg("Cross-readd")]],
  ])
    assert.deepEqual(broken(after(step)), expected, step.name);

  assert.deepEqual(
    broken((files) => {
      replaceNix("gh workflow run", 'echo "SITE=$site" >> "$GITHUB_ENV"\ngh workflow run')(files);
      after({ name: "From-env", run: 'cd "$SITE" && ls' })(files);
    }),
    [reuseMsg("From-env")],
  );
  assert.deepEqual(
    broken((files) => {
      replaceNix("gh workflow run", '{ echo "SITE=$site"; } >> "$GITHUB_ENV"\ngh workflow run')(files);
      after({ name: "From-grouped-env", run: 'cd "$SITE" && ls' })(files);
    }),
    [reuseMsg("From-grouped-env")],
  );
  assert.deepEqual(
    broken((files) => {
      replaceNix("gh workflow run", 'printf \'SITE=%s\\n\' "$site" >> "$GITHUB_ENV"\ngh workflow run')(files);
      after({ name: "From-printf-env", run: 'cd "$SITE" && ls' })(files);
    }),
    [reuseMsg("From-printf-env")],
  );
  assert.deepEqual(
    broken((files) => {
      replaceNix("gh workflow run", 'echo -e \'A=1\\nSITE=\'"$site" >> "$GITHUB_ENV"\ngh workflow run')(files);
      after({ name: "From-echo-e-env", run: 'cd "$SITE" && ls' })(files);
    }),
    [reuseMsg("From-echo-e-env")],
  );
  assert.deepEqual(
    broken((files) => {
      replaceNix("gh workflow run", 'echo "SITE_ROOT=$RUNNER_TEMP" >> "$GITHUB_ENV"\ngh workflow run')(files);
      after({ name: "From-root-env", run: 'cd "$SITE_ROOT/site" && ls' })(files);
    }),
    [reuseMsg("From-root-env")],
  );
  assert.deepEqual(
    broken((files) => {
      replaceNix("gh workflow run", 'echo "SITE=$site" >> "$GITHUB_ENV"\ngh workflow run')(files);
      after(
        { name: "Overwrite-env", run: 'echo "SITE=$RUNNER_TEMP/other" >> "$GITHUB_ENV"' },
        { name: "Use-overwritten", run: 'cd "$SITE" && ls' },
      )(files);
    }),
    [],
  );
  assert.deepEqual(
    broken((files) => {
      replaceNix("git worktree add", '(site="$RUNNER_TEMP/scratch"; mkdir -p "$site")\ngit worktree add')(files);
      after({ name: "After-subshell-shadow", run: 'cd "$RUNNER_TEMP/site" && ls' })(files);
    }),
    [reuseMsg("After-subshell-shadow")],
  );
  assert.deepEqual(
    broken((files) => {
      replaceNix("gh workflow run", 'echo "SITE=$site" >> "$GITHUB_ENV"\ngh workflow run')(files);
      after({ name: "After-subshell-env", run: '(SITE="$RUNNER_TEMP/other"; cd "$SITE") && cd "$SITE" && ls' })(files);
    }),
    [reuseMsg("After-subshell-env")],
  );
  for (const [wd, expected] of [
    [".", []],
    ["./", []],
    ["${{ github.workspace }}", []],
    ["site", [scriptsMsg(nix)]],
  ])
    assert.deepEqual(
      broken(({ release }) => {
        release.jobs.publish.defaults = { run: { "working-directory": wd } };
      }),
      expected,
      wd,
    );
  assert.deepEqual(
    broken((files) => {
      replaceNix('site="$RUNNER_TEMP/site"', 'site=$(mktemp -d)')(files);
      replaceNix("gh workflow run", 'echo "SITE=$site" >> "$GITHUB_ENV"\ngh workflow run')(files);
      after({ name: "From-dynamic-env", run: 'cd "$SITE" && ls' })(files);
    }),
    [reuseMsg("From-dynamic-env")],
  );
  assert.deepEqual(
    broken((files) => {
      const step = files.release.jobs.publish.steps.find(({ name }) => name === nix);
      step.id = "nix";
      step.run = step.run.replace("gh workflow run", 'echo "site=$site" >> "$GITHUB_OUTPUT"\ngh workflow run');
      after({ name: "From-output", run: 'cd "${{ steps.nix.outputs.site }}" && ls' })(files);
    }),
    [reuseMsg("From-output")],
  );
  for (const [label, from, to] of [
    ["flags", 'git worktree add --detach "$site" FETCH_HEAD', 'git -c core.hooksPath=/dev/null worktree add -B pin --reason "pin update" "$site" FETCH_HEAD'],
    ["unquoted", 'site="$RUNNER_TEMP/site"', "site=$RUNNER_TEMP/site"],
    ["inline", 'git worktree add --detach "$site" FETCH_HEAD', 'git worktree add --detach "$RUNNER_TEMP/site" FETCH_HEAD'],
  ])
    assert.deepEqual(
      broken((files) => {
        replaceNix(from, to)(files);
        after({ name: `After-${label}`, run: 'cd "$RUNNER_TEMP/site" && ls' })(files);
      }),
      [reuseMsg(`After-${label}`)],
      label,
    );

  for (const [step, expected] of [
    [{ name: "Rel-wd", "working-directory": "main-wt", run: "ls" }, [reuseMsg("Rel-wd")]],
    [{ name: "Rel-cd", run: "cd ./main-wt && ls" }, [reuseMsg("Rel-cd")]],
    [{ name: "Rel-uses", uses: "./main-wt/.github/actions/check" }, [reuseMsg("Rel-uses")]],
    [{ name: "Rel-flag", run: "gh workflow run deploy.yml --ref main -f service=main-wt" }, []],
  ])
    assert.deepEqual(
      broken((files) => {
        replaceNix('site="$RUNNER_TEMP/site"', 'site="main-wt"')(files);
        after(step)(files);
      }),
      expected,
      step.name,
    );

  for (const step of [
    { name: "Notify", run: 'echo "done"' },
    { name: "Deploy", run: "gh workflow run deploy.yml --ref main -f service=site" },
    { name: "Sibling-file", run: 'echo ok > "$RUNNER_TEMP/site-report.txt"' },
    { name: "Sibling-dir", run: 'mkdir -p "$RUNNER_TEMP/site2" && cd "$RUNNER_TEMP/site2" && ls' },
    { name: "Anchored-later", run: 'validated="$PWD/scripts/release/check.mjs"\nnode "$validated" "$VERSION"' },
    { name: "Hash-dist", "working-directory": "dist", run: "sha256sum *" },
  ])
    assert.deepEqual(broken(after(step)), [], step.name);

  const isolated = {
    name: "Second isolated worktree",
    run: 'validated="$PWD/scripts/release/site-version.mjs"\ndocs="$RUNNER_TEMP/site-docs"\ngit fetch origin main\ngit worktree add --detach "$docs" FETCH_HEAD\n(cd "$docs" && node "$validated" "$VERSION")',
  };
  assert.deepEqual(broken(after(isolated)), []);
  assert.deepEqual(broken(after(isolated, { name: "Reuse-docs", run: 'cd "$RUNNER_TEMP/site-docs" && ls' })), [reuseMsg("Reuse-docs")]);
});
