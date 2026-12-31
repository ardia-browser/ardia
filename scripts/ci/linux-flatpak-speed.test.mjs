import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { STUCK } from "../lib/stuck.mjs";

const encoder = fileURLToPath(new URL("../build/linux/flatpak-xz.c", import.meta.url));
const compile = (...args) => spawnSync("cc", args, { encoding: "utf8", timeout: STUCK, input: "#include <lzma.h>\n" });
const builds = process.platform === "linux" && compile("-E", "-x", "c", "-").status === 0;

test("the encoder asks OSTree for parts that fill 16 threads and stay below the 309 MB app binary", () => {
  const source = readFileSync(encoder, "utf8");
  const [, megabytes] = source.match(/"max-chunk-size", g_variant_new_uint32\((\d+)\)/) ?? [];
  const [, block] = source.match(/block_size = (\d+) << 20/);
  assert.ok(Number(megabytes) >= 16 * Number(block), `a part of ${megabytes} MB leaves threads idle at ${block} MiB a block`);
  assert.ok(Number(megabytes) <= 309, `a part of ${megabytes} MB is larger than the app binary and raises the memory an install needs`);
});

test("the preloaded encoder adds the part size and passes everything else through", { skip: !builds && "needs Linux, cc and liblzma-dev" }, (t) => {
  const dir = mkdtempSync(join(tmpdir(), "flatpak-xz-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "ostree.c"), `#include <stdint.h>
#include <stdio.h>
static uint32_t size;
static const char *name;
static void *source;
void *g_variant_dict_new(void *from) { source = from; return &size; }
void *g_variant_new_uint32(uint32_t value) { size = value; return &size; }
void g_variant_dict_insert_value(void *dict, const char *key, void *value) { name = key; }
void *g_variant_dict_end(void *dict) { return source; }
int ostree_repo_static_delta_generate(void *repo, int optimize, const char *from, const char *to, void *metadata, void *params, void *cancellable, void **error) {
  printf("%s %d %s %s %s %s %s=%u\\n", (char *)repo, optimize, from ? from : "none", to, (char *)metadata, (char *)params, name ? name : "none", size);
  return 7;
}
`);
  writeFileSync(join(dir, "main.c"), `int ostree_repo_static_delta_generate(void *, int, const char *, const char *, void *, void *, void *, void **);
int main(void) { return ostree_repo_static_delta_generate("repo", 1, 0, "commit", "metadata", "params", 0, 0); }
`);
  for (const args of [
    ["-shared", "-fPIC", encoder, "-llzma", "-o", join(dir, "encoder.so")],
    ["-shared", "-fPIC", join(dir, "ostree.c"), "-o", join(dir, "libostree.so")],
    [join(dir, "main.c"), `-L${dir}`, "-lostree", `-Wl,-rpath,${dir}`, "-o", join(dir, "main")],
  ]) {
    const { status, stderr } = compile(...args);
    assert.equal(status, 0, stderr);
  }
  const run = spawnSync(join(dir, "main"), [], { encoding: "utf8", timeout: STUCK, env: { ...process.env, LD_PRELOAD: join(dir, "encoder.so") } });
  assert.equal(run.status, 7, run.stderr);
  assert.equal(run.stdout, "repo 1 none commit metadata params max-chunk-size=300\n");
});
