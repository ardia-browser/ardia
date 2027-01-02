import { spawn } from "node:child_process";
import { cpSync, existsSync, rmSync, watch, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, sep } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const fork = process.env.T3CODE_FORK ?? join(homedir(), "t3code-ardia");
const plugin = process.argv[2] ?? join(homedir(), ".config/ardia/plugins/t3-code");
const port = process.env.PORT ?? "5733";
const marker = join(plugin, "dev.json");
const SHIPPED = ["plugin.json", "serve.mjs", "src"];

function run() {
  const mirror = () => {
    for (const name of SHIPPED) cpSync(join(here, name), join(plugin, name), { recursive: true });
  };
  let settle;
  const watcher = watch(here, { recursive: true }, (_, name) => {
    if (!name || !SHIPPED.includes(name.split(sep)[0])) return;
    clearTimeout(settle);
    settle = setTimeout(mirror, 50);
  });
  mirror();

  const vite = spawn("pnpm", ["exec", "vp", "dev"], {
    cwd: join(fork, "apps/web"),
    env: { ...process.env, PORT: port, T3CODE_SINGLE_ORIGIN_DEV: "1" },
    stdio: ["ignore", "pipe", "inherit"],
  });
  vite.stdout.on("data", (data) => {
    process.stdout.write(data);
    if (existsSync(marker) || !String(data).includes(port)) return;
    writeFileSync(marker, JSON.stringify({ url: `http://127.0.0.1:${port}` }));
    console.log(`Live reload is on in ${plugin}. Stop with Ctrl-C to go back to the built app.`);
  });

  const stop = () => {
    clearTimeout(settle);
    watcher.close();
    rmSync(marker, { force: true });
    vite.kill();
  };
  vite.on("exit", (code) => {
    stop();
    process.exitCode = code ?? 0;
  });
  process.on("SIGINT", stop);
  process.on("SIGTERM", stop);
}

if (existsSync(join(plugin, "plugin.json"))) run();
else {
  console.error(`Install the plugin in ${plugin} first.`);
  process.exitCode = 1;
}
