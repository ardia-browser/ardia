import { test } from "node:test";
import assert from "node:assert/strict";
import { load } from "./support/build.mjs";
import { WS, u, hex, wrap, SPACE, PNG, enc, block, makeRecords, memorySink, recordsReader, recordsImport, memoryVfs, zipImport, livePages, pageTitled, textOf, addParagraph, merge } from "./support/importWorld.mjs";

const M = await load();
const { Y, model } = M;

const HOME = `Home ${hex(u(1))}.md`;

test("6: two Macs importing the same export at once each bring their own set, and neither body is lost or doubled", async () => {
  const files = { [HOME]: "# Home\n\nonly once\n" };
  const a = memorySink();
  const b = memorySink();
  await zipImport(a, files);
  await zipImport(b, files);
  merge(a, b);
  assert.equal(livePages(a.tree).filter((p) => p.parent === "").length, 2, "two landing pages");
  const homes = livePages(a.tree).filter((p) => p.title === "Home");
  assert.equal(homes.length, 2);
  for (const home of homes) assert.equal(textOf(a.docs.get(home.id)).match(/only once/g)?.length, 1, "each body once");

  const c = memorySink();
  const d = memorySink();
  await recordsImport(c, makeRecords());
  await recordsImport(d, makeRecords());
  merge(c, d);
  const both = livePages(c.tree).filter((p) => p.title === "Home");
  assert.equal(both.length, 2);
  for (const home of both) assert.equal(textOf(c.docs.get(home.id)).match(/hello from notion/g)?.length, 1);
});

test("7: relative attachments with the same name in different folders keep their own bytes", async () => {
  const s = memorySink();
  const one = new Uint8Array([...PNG, 1]);
  const two = new Uint8Array([...PNG, 2]);
  await zipImport(s, { "A/note.md": "# A\n\n![](photo.png)\n", "A/photo.png": one, "B/note.md": "# B\n\n![](photo.png)\n", "B/photo.png": two }, { source: "markdown" });
  const urls = livePages(s.tree)
    .filter((p) => p.title === "note")
    .map((p) => JSON.stringify(model.blocksOf(s.docs.get(p.id)).toJSON()).match(/file:([0-9a-f]{64})/)?.[1]);
  assert.equal(urls.length, 2);
  assert.notEqual(urls[0], urls[1], "each page points at its own photo");
});

test("7: a records attachment replaced with different bytes of the same size is read again", async () => {
  const key = "attachment:aaaaaaaa-0000-4000-8000-000000000001:pic.png";
  const image = block(u(3), "image", { properties: { source: [[key]] } });
  const recs = () => {
    const r = makeRecords({ homeContent: [u(2), u(3), u(60)], extraBlocks: [image] });
    r.files[key] = { path: "files/pic.png", name: "pic.png", size: PNG.length + 1 };
    return r;
  };
  const s = memorySink();
  await recordsImport(s, recs(), recordsReader(new Map([["files/pic.png", new Uint8Array([...PNG, 1])]])));
  const second = await recordsImport(s, recs(), recordsReader(new Map([["files/pic.png", new Uint8Array([...PNG, 2])]])));
  const want = Buffer.from(await crypto.subtle.digest("SHA-256", new Uint8Array([...PNG, 2]))).toString("hex");
  const home = second.ids.get(u(1));
  assert.match(JSON.stringify(model.blocksOf(s.docs.get(home)).toJSON()), new RegExp(`file:${want}`), "the new bytes are used");
});
