import { existsSync, readFileSync, statSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const ts = require("typescript");

const NATIVE = new Set(["expo-modules-core", "@ardia/ardiacore", "@ardia/shell"]);
const STUB_BODY = `const make = () => new Proxy(function () {}, { get: (_, key) => (key === "then" || typeof key === "symbol" ? undefined : make()), apply: () => make(), construct: () => make() });`;

const escape = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

function importedNames(parentURL, specifier) {
  const source = readFileSync(fileURLToPath(parentURL), "utf8");
  const names = new Set();
  const pattern = new RegExp(`(?:import|export)\\s+(?:type\\s+)?\\{([^}]*)\\}\\s*from\\s*["']${escape(specifier)}["']`, "g");
  for (const match of source.matchAll(pattern)) {
    for (const part of match[1].split(",")) {
      const name = part.trim().replace(/^type\s+/, "").split(/\s+as\s+/)[0].trim();
      if (name) names.add(name);
    }
  }
  return [...names];
}

function stubURL(names) {
  const exports = names.map((name) => `export const ${name} = make();`).join("\n");
  return `data:text/javascript,${encodeURIComponent(`${STUB_BODY}\n${exports}\nexport default make();`)}`;
}

export async function resolve(specifier, context, next) {
  if (NATIVE.has(specifier) && context.parentURL) {
    return { url: stubURL(importedNames(context.parentURL, specifier)), shortCircuit: true };
  }
  let resolved;
  try {
    resolved = await next(specifier, context);
  } catch (error) {
    if (error.code !== "ERR_MODULE_NOT_FOUND" || !context.parentURL || specifier.startsWith("node:")) throw error;
    const base = fileURLToPath(new URL(specifier, context.parentURL));
    const candidate = [`${base}.ts`, `${base}/index.ts`].find((file) => existsSync(file) && statSync(file).isFile());
    if (!candidate) throw error;
    resolved = { url: new URL(`file://${candidate}`).href, shortCircuit: true };
  }
  if (resolved.url.endsWith(".tsx") && context.parentURL) {
    return { url: stubURL(importedNames(context.parentURL, specifier)), shortCircuit: true };
  }
  return resolved;
}

export async function load(url, context, next) {
  if (!url.startsWith("file://") || !url.endsWith(".ts")) return next(url, context);
  const source = readFileSync(fileURLToPath(url), "utf8");
  const { outputText } = ts.transpileModule(source, {
    fileName: fileURLToPath(url),
    compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 },
  });
  return { format: "module", source: outputText, shortCircuit: true };
}
