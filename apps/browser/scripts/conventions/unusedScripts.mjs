import { posix } from "node:path";

const SCRIPT = /^scripts\/.*\.(?:mjs|cjs|js|sh|py|ps1|swift|cc|c|mm|m)$/;
const FOUND_BY_FOLDER = /\.test\.\w+$|(?:^|\/)test_[^/]+\.py$|^scripts\/gpui-invariants\/[^/]+\.mjs$|\/(?:__init__|sitecustomize)\.py$/;
const NEVER_A_CALLER = /^third_party\/|(?:^|\/)(?:pnpm-lock\.yaml|Cargo\.lock)$|\.(?:png|jpe?g|webp|gif|ico|icns|tiff|mp4|mov|wav|mp3|woff2?|ttf|otf|pdf|zip|gz|xz|zst|patch)$/i;
const LIKELY_CALLER = /^(?:scripts|\.github|\.agents|package\.json)/;
const FILE_NAME = /[\w.-]+\.(?:mjs|cjs|js|sh|py|ps1|swift|cc|c|mm|m)(?![\w-])/g;
const PYTHON = /\.py$|(?:^|\/)[^./]+$/;
const PYTHON_IMPORT = /^[ \t]*(?:from|import)[ \t][^\n]+/gm;

export function unusedScripts(paths, read) {
  const unnamed = new Map();
  for (const path of paths) {
    if (!SCRIPT.test(path) || FOUND_BY_FOLDER.test(path)) continue;
    const name = posix.basename(path);
    unnamed.set(name, [...(unnamed.get(name) ?? []), path]);
  }
  const callers = paths.filter((path) => !NEVER_A_CALLER.test(path));
  const likely = callers.filter((path) => LIKELY_CALLER.test(path));
  for (const path of new Set([...likely, ...callers])) {
    if (!unnamed.size) break;
    const text = read(path);
    const names = [...text.matchAll(FILE_NAME)].map(([name]) => name);
    if (PYTHON.test(path)) for (const [line] of text.matchAll(PYTHON_IMPORT)) names.push(...line.match(/\w+/g).map((word) => `${word}.py`));
    for (const name of names) {
      const itself = unnamed.get(name)?.filter((script) => script === path) ?? [];
      if (itself.length) unnamed.set(name, itself);
      else unnamed.delete(name);
    }
  }
  return [...unnamed.values()].flat().sort();
}
