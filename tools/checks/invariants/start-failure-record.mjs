import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";

test("the app reads the very record of a failed start that the Windows launcher writes", () => {
  const launcher = read("engine/windows/src/ardia/win/start_failure.h");
  const app = read("crates/app/src/launch_guard.rs");
  const file = launcher.match(/kRecordFile\[\] = L"([^"]+)"/)?.[1];
  assert.ok(file, "start_failure.h names no file for its record");
  const saved = read("engine/windows/src/ardia/win/main.cc").match(/base::File record\([\s\S]*?\);/)?.[0] ?? "";
  assert.match(saved, /kRecordFile[\s\S]*FLAG_CREATE \|/, "a failed start never replaces a record the app may be reading");
  assert.equal(app.match(/START_FAILURE: &str = "([^"]+)"/)?.[1], file);
  const kinds = (source, block) => [...(source.match(block)?.[0] ?? "").matchAll(/"([a-z]+)"/g)].map((kind) => kind[1]);
  const declared = launcher.match(/enum class Kind \{([^}]*)\}/)?.[1].match(/k\w+/g) ?? [];
  const written = kinds(launcher, /const char\* Name\(Kind kind\) \{[\s\S]*?\n\}/);
  assert.equal(written.length, declared.length, "every kind of failed start has its own name");
  assert.deepEqual(kinds(app, /\["library"[^\]]*\]/), written);
  const left = read("crates/shell-migration/src/names.rs");
  assert.ok(left.includes(`"${file}"`), "a move to another shell leaves the record behind");
});

test("Windows tells the person before Chromium ends the browser over graphics that can't start", () => {
  const patch = read("engine/windows/patches/chromium-win-graphics-unusable.patch");
  for (const fatal of ["GPU process isn't usable", "Software Compositing: gpu_channel_host is null"]) {
    assert.match(patch, new RegExp(`\\+ +g_ardia_win_graphics_unusable\\(\\);\\n\\+ +\\}\\n\\+#endif[^\\n]*\\n +LOG\\(FATAL\\) << "${fatal}`), fatal);
  }
  assert.match(read("engine/windows/series-win"), /^chromium chromium-win-graphics-unusable\.patch$/m);
  assert.match(read("engine/windows/src/ardia/win/main.cc"), /g_ardia_win_graphics_unusable = &TellGraphicsUnusable;/);
});
