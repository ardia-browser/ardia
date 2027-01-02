import { createServer } from "node:net";
import "../libc-loaded.ts";
import { announcePath } from "../../src/browse/daemon/announce.ts";
import { fromControl, resolveInstance } from "../../src/browse/endpoint.ts";

const [mode, target] = process.argv.slice(2) as [string, string];

async function outcome(): Promise<string | null> {
  if (mode === "idle") return resolveInstance({ data_dir: target });
  if (mode === "impostor") await new Promise<void>((resolve) => createServer().listen(announcePath(target), resolve));
  return (await fromControl(target, null, undefined, mode === "reused" ? () => true : undefined)).ws;
}

console.log(await outcome().catch(String));
process.exit(0);
