import assert from "node:assert/strict";
import { mkdtempSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { releaseNote } from "./release-note.mjs";

const notesDir = fileURLToPath(new URL("../../apps/site/src/content/release-notes/", import.meta.url));
const note = (frontmatter) => {
  const path = join(mkdtempSync(join(tmpdir(), "ac-note-")), "0.0.1.md");
  writeFileSync(path, `---\n${frontmatter}\n---\n\n## Fixed\n`);
  return path;
};

test("every release note's frontmatter reads", () => {
  for (const name of readdirSync(notesDir).filter((n) => /^\d.*\.md$/.test(n))) {
    const { date, headline } = releaseNote(join(notesDir, name));
    assert.match(date, /^\d{4}-\d{2}-\d{2}$/, name);
    assert.ok(headline, name);
  }
});

test("a quoted headline loses its quotes, as YAML reads it", () => {
  assert.equal(releaseNote(note('date: 2026-01-01\nheadline: "Tabs: they nap now."')).headline, "Tabs: they nap now.");
  assert.equal(releaseNote(note("date: 2026-01-01\nheadline: 'It''s fine.'")).headline, "It's fine.");
});

test("a value YAML would read differently, an unknown key or a missing film is refused", () => {
  assert.throws(() => releaseNote(note("date: 2026-01-01\nheadline: Tabs: they nap now.")), /quote this value/);
  assert.throws(() => releaseNote(note("date: 2026-01-01\nheadline: x\nchannel: nightly")), /unknown key channel/);
  assert.throws(() => releaseNote(note("date: 2026-01-01\nheadline: x\nvideo: no-such-film")), /no apps\/site\/public\/release-videos/);
});

test("platform labels accept supported platforms and exact display names", () => {
  const path = note('date: 2026-01-01\nheadline: x');
  writeFileSync(path, `---\ndate: 2026-01-01\nheadline: x\n---\n\n## Fixed\n\n- <span class="platform-label" data-platforms="linux,windows">Linux, Windows</span> **A shared fix.**\n`);
  assert.match(releaseNote(path).body, /data-platforms="linux,windows"/);
});

test("platform labels reject unknown, repeated, misplaced or mismatched metadata", () => {
  for (const [platforms, label] of [["ios", "iOS"], ["linux,linux", "Linux, Linux"], ["linux", "Windows"]]) {
    const path = note(`date: 2026-01-01\nheadline: x`);
    writeFileSync(path, `---\ndate: 2026-01-01\nheadline: x\n---\n\n## Fixed\n\n- <span class="platform-label" data-platforms="${platforms}">${label}</span> **A fix.**\n`);
    assert.throws(() => releaseNote(path), /platform/);
  }
  const path = note('date: 2026-01-01\nheadline: x');
  writeFileSync(path, `---\ndate: 2026-01-01\nheadline: x\n---\n\n<span class="platform-label" data-platforms="linux">Linux</span>\n`);
  assert.throws(() => releaseNote(path), /start of a release-note item/);
});

test("platform labels must start a list item and use the exact metadata markup", () => {
  const path = note('date: 2026-01-01\nheadline: x');
  const source = (item) => `---\ndate: 2026-01-01\nheadline: x\n---\n\n## Fixed\n\n- ${item}\n`;
  writeFileSync(path, source(`**A fix.** <span class="platform-label" data-platforms="linux">Linux</span>`));
  assert.throws(() => releaseNote(path), /start of a release-note item/);
  writeFileSync(path, source(`<span class="platform-label extra" data-platforms="linux">Linux</span> **A fix.**`));
  assert.throws(() => releaseNote(path), /platform labels use/);
  writeFileSync(path, source('<SPAN class="platform-label" data-platforms="ios">iOS</SPAN> **A fix.**'));
  assert.throws(() => releaseNote(path), /platform labels use/);
});
