import { readFileSync } from "node:fs";
import { registerHooks, stripTypeScriptTypes } from "node:module";
import { fileURLToPath } from "node:url";
import { compileJsx } from "./jsx.ts";

const here = (name: string) => new URL(name, import.meta.url).href;

registerHooks({
  resolve(specifier, context, next) {
    if (specifier === "ardia/ui" || specifier === "ardia/ui/jsx-runtime" || specifier === "ardia/widgets") return { url: here("./shell.ts"), shortCircuit: true };
    if (specifier.startsWith("ardia/")) return { url: here("./modules.ts"), shortCircuit: true };
    if (/\/host\.ts$/.test(specifier) && context.parentURL?.includes("/src/")) return { url: here("./host.ts"), shortCircuit: true };
    return next(specifier, context);
  },
  load(url, context, next) {
    if (!url.endsWith(".tsx")) return next(url, context);
    const source = readFileSync(fileURLToPath(url), "utf8");
    return { format: "module", shortCircuit: true, source: stripTypeScriptTypes(compileJsx(source)) };
  },
});
