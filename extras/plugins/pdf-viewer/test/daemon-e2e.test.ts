import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import type { ChildProcessWithoutNullStreams } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import { DarklineClient } from "../src/client.ts";
import type { Exited, Output, ProcessPort } from "../src/client.ts";
import { parseAnnots, parseFindMatches, parseMarkStyle, parseSelection, parseTextPage } from "../src/parse.ts";
import { Registry, buildSignature } from "../src/store.ts";
import type { DocumentStore, Services } from "../src/store.ts";
import type { Tool } from "../src/types.ts";
import { DRAW_TOOLS, isShapeTool } from "../src/draw.ts";
import type { Edges, StrokeStyle } from "../src/draw.ts";
import { caretAt, rangeRects } from "../src/select.ts";
import { METHODS, SHAPES, skillsOf } from "../src/skills.ts";

const BINARY = fileURLToPath(new URL(`../bin/ardia-darkline${process.platform === "win32" ? ".exe" : ""}`, import.meta.url));
const missing = existsSync(BINARY) ? false : `build ${BINARY} with extras/plugins/pdf-viewer/build.sh first`;

const PAGES: Array<[string, string[]]> = [
  ["Introduction", ["Ardia reads documents quickly.", "The darkline engine renders every page.", "Search finds the word zebra here."]],
  ["Methods", ["Tiles are drawn in parallel.", "Each tile is encoded as a bitmap.", "Another zebra appears on page two."]],
  ["Results", ["Editing previews without saving.", "Undo and redo rebuild the history.", "The final zebra closes the document."]],
];

function escapePdf(text: string): string {
  return text.replace(/\\/g, "\\\\").replace(/\(/g, "\\(").replace(/\)/g, "\\)");
}

function samplePdf(): Buffer {
  const objs: string[] = [];
  const n = PAGES.length;
  const font = 3 + n * 2;
  const outline = font + 1;
  const firstItem = outline + 1;
  const link = firstItem + n;
  objs.push(`<< /Type /Catalog /Pages 2 0 R /Outlines ${outline} 0 R /PageMode /UseOutlines >>`);
  objs.push(`<< /Type /Pages /Kids [${PAGES.map((_, i) => `${3 + i * 2} 0 R`).join(" ")}] /Count ${n} >>`);
  PAGES.forEach(([title, lines], i) => {
    const annots = i === 0 ? ` /Annots [${link} 0 R]` : "";
    objs.push(`<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 ${font} 0 R >> >> /Contents ${4 + i * 2} 0 R${annots} >>`);
    let content = `BT /F1 28 Tf 72 700 Td (${escapePdf(title)}) Tj ET\n`;
    lines.forEach((line, k) => {
      content += `BT /F1 14 Tf 72 ${640 - k * 28} Td (${escapePdf(line)}) Tj ET\n`;
    });
    content += "0.2 0.4 0.8 rg 72 300 200 120 re f\n";
    objs.push(`<< /Length ${Buffer.byteLength(content, "latin1")} >>\nstream\n${content}endstream`);
  });
  objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
  objs.push(`<< /Type /Outlines /First ${firstItem} 0 R /Last ${firstItem + n - 1} 0 R /Count ${n} >>`);
  PAGES.forEach(([title], i) => {
    const prev = i > 0 ? ` /Prev ${firstItem + i - 1} 0 R` : "";
    const next = i + 1 < n ? ` /Next ${firstItem + i + 1} 0 R` : "";
    objs.push(`<< /Title (${title}) /Parent ${outline} 0 R /Dest [${3 + i * 2} 0 R /XYZ 0 792 0]${prev}${next} >>`);
  });
  objs.push("<< /Type /Annot /Subtype /Link /Rect [72 600 400 620] /Border [0 0 0] /A << /S /GoTo /D [5 0 R /XYZ 0 792 0] >> >>");
  let out = "%PDF-1.7\n%\xe2\xe3\xcf\xd3\n";
  const offsets: number[] = [];
  objs.forEach((obj, i) => {
    offsets.push(Buffer.byteLength(out, "latin1"));
    out += `${i + 1} 0 obj\n${obj}\nendobj\n`;
  });
  const xref = Buffer.byteLength(out, "latin1");
  out += `xref\n0 ${objs.length + 1}\n0000000000 65535 f\r\n`;
  for (const offset of offsets) out += `${String(offset).padStart(10, "0")} 00000 n\r\n`;
  out += `trailer\n<< /Size ${objs.length + 1} /Root 1 0 R /Info << /Title (Darkline Sample) /Author (Ardia) >> >>\nstartxref\n${xref}\n%%EOF\n`;
  return Buffer.from(out, "latin1");
}

function nodePort(): { port: ProcessPort; children: Map<number, ChildProcessWithoutNullStreams> } {
  const children = new Map<number, ChildProcessWithoutNullStreams>();
  const outputs = new Set<(event: Output) => void>();
  const exits = new Set<(event: Exited) => void>();
  let next = 1;
  const port: ProcessPort = {
    spawn: async (command, args) => {
      const id = next++;
      const child = spawn(command, args, { stdio: ["pipe", "pipe", "pipe"] });
      children.set(id, child);
      child.stdout.setEncoding("utf8");
      child.stderr.setEncoding("utf8");
      child.stdout.on("data", (data: string) => outputs.forEach((listener) => listener({ id, stream: "stdout", data })));
      child.stderr.on("data", (data: string) => outputs.forEach((listener) => listener({ id, stream: "stderr", data })));
      child.on("exit", (code) => {
        children.delete(id);
        exits.forEach((listener) => listener({ id, code, signal: null }));
      });
      await new Promise<void>((resolve, reject) => {
        child.once("spawn", () => resolve());
        child.once("error", reject);
      });
      return { id };
    },
    write: async (id, data) => {
      const child = children.get(id);
      if (!child) throw new Error(`no process ${id}`);
      await new Promise<void>((resolve, reject) => child.stdin.write(data, (error) => (error ? reject(error) : resolve())));
    },
    kill: async (id) => {
      children.get(id)?.kill("SIGTERM");
    },
    onOutput: (listener) => {
      outputs.add(listener);
    },
    onExit: (listener) => {
      exits.add(listener);
    },
  };
  return { port, children };
}

async function until<T>(what: string, check: () => T | null | undefined | false, ms = 30000): Promise<T> {
  const started = Date.now();
  for (;;) {
    const value = check();
    if (value) return value;
    if (Date.now() - started > ms) throw new Error(`timed out waiting for ${what}`);
    await new Promise((done) => setTimeout(done, 20));
  }
}

function isBmp(path: string): boolean {
  const bytes = readFileSync(path);
  return bytes.length > 54 && bytes[0] === 0x42 && bytes[1] === 0x4d;
}

const PLUGIN_KEY = /^\d+\.\d+:\d+:(?:p|\d+:\d+)$/;

test("the real Darkline daemon answers every call the viewer makes", { skip: missing, timeout: 240000 }, async () => {
  const dir = mkdtempSync(join(tmpdir(), "darkline-e2e-"));
  const cache = join(dir, "cache");
  const pdf = join(dir, "sample.pdf");
  writeFileSync(pdf, samplePdf());
  const { port, children } = nodePort();
  const engine = new DarklineClient({ port, launch: async () => ({ command: BINARY, args: ["--cache-dir", cache] }), timeoutMs: 120000 });
  const printed: string[] = [];
  const printedHeads: string[] = [];
  const removed: string[] = [];
  const copied: string[] = [];
  const savePaths: string[] = [];
  const services: Services = {
    engine,
    download: async () => {},
    stagingPath: async (name) => join(dir, name),
    remove: async (path) => {
      removed.push(path);
      rmSync(path, { force: true });
    },
    readPref: async () => null,
    writePref: async () => {},
    copy: async (text) => {
      copied.push(text);
    },
    chooseSavePath: async () => savePaths.shift() ?? null,
    print: async (path) => {
      printed.push(path);
      printedHeads.push(readFileSync(path).subarray(0, 5).toString());
    },
    openUrl: async () => {},
    searchBeside: async () => {},
    defer: (run, ms) => setTimeout(run, ms),
    cancel: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
    now: () => Date.now(),
  };
  const registry = new Registry(services);
  try {
    const doc: DocumentStore = registry.open("tab-e2e", pathToFileURL(pdf).href);
    await until("the document to open", () => doc.status === "ready" || doc.status === "error");
    assert.equal(doc.status, "ready", doc.problem?.message);
    assert.equal(doc.sizes.length, 3);
    assert.deepEqual(doc.sizes[0], { w: 612, h: 792 });
    assert.equal(doc.info?.title, "Darkline Sample");
    assert.equal(doc.info?.hasOutline, true);
    assert.equal(doc.info?.attachments, 0);
    const docId = doc.docId;
    assert.ok(docId);

    await until("the outline", () => doc.outline && doc.outline.length === 3);
    assert.deepEqual(doc.outline?.map((item) => [item.title, item.page]), [["Introduction", 0], ["Methods", 1], ["Results", 2]]);

    doc.setViewport({ scrollTop: 0, scrollLeft: 0, viewportWidth: 800, viewportHeight: 700, scaleFactor: 2 });
    await until("a preview and a sharp tile on disk", () => {
      const tiles = [...doc.tiles.values()];
      return tiles.some((tile) => tile.preview && tile.path) && tiles.some((tile) => !tile.preview && (tile.path || tile.solid));
    });
    for (const tile of doc.tiles.values()) {
      assert.match(tile.key, PLUGIN_KEY, "the daemon echoes the viewer's tile key");
      if (!tile.path) continue;
      assert.ok(tile.path.endsWith(".bmp"), tile.path);
      assert.ok(isBmp(tile.path), `${tile.path} is a BMP`);
      assert.ok(!tile.path.includes(tile.key), "cache files keep their own collision-free names");
    }
    assert.ok(readdirSync(cache).some((name) => name.endsWith(".bmp")));

    doc.setPaper("dark");
    await until("dark tiles", () => [...doc.tiles.values()].some((tile) => tile.theme === "dark" && tile.path?.includes("-dark")));
    doc.setPaper("light");
    await until("paper tiles again", () => [...doc.tiles.values()].some((tile) => tile.theme === "paper" && tile.preview));

    await doc.requestThumbs(0, 2);
    const thumb = doc.thumbs.get(0);
    assert.ok(thumb, "page 1 has a thumbnail");
    assert.ok(thumb.path && isBmp(thumb.path), "the thumbnail is a BMP");
    assert.ok(Math.max(thumb.w, thumb.h) <= 296 && thumb.w > 0);

    const text = (await engine.request("textPage", { docId, page: 1 })) as { text: string; source: string };
    assert.equal(text.source, "pdf");
    assert.match(text.text, /Tiles are drawn in parallel/);

    await doc.selectAll();
    assert.ok(doc.selection, "Select All selects the page's text");
    assert.match(doc.selection.text, /Introduction/);
    assert.ok(doc.selection.rects.length > 0);
    assert.equal(typeof doc.selection.rects[0].x, "number");
    const raw = (await engine.request("selectText", { docId, page: 0, from: { x: 70, y: 75 }, to: { x: 400, y: 160 }, granularity: "word" })) as { rects: unknown[]; rectsByPage: Record<string, unknown[]> };
    assert.ok(raw.rects.length > 0 && raw.rectsByPage["0"].length === raw.rects.length, "selectText answers rects and rectsByPage");
    await doc.copySelection(true);
    assert.ok(copied.at(-1)?.includes("Introduction"));

    doc.openFind();
    doc.setQuery("zebra");
    await until("find to finish", () => doc.find.done && doc.find.matches.length === 3);
    assert.deepEqual(doc.find.matches.map((match) => match.page), [0, 1, 2]);
    assert.equal(typeof doc.find.matches[0].rects[0].x, "number");
    assert.match(doc.find.matches[0].snippet, /zebra/);
    assert.equal(parseFindMatches([]).length, 0);
    doc.closeFind();

    await doc.loadLinks(0);
    assert.equal(doc.links.get(0)?.[0]?.page, 1);

    await doc.setMode("read");
    assert.ok(doc.flow, "Read Mode reflows the document");
    assert.ok(doc.flow.some((block) => block.kind === "heading"));
    assert.ok(doc.flow.some((block) => block.text.includes("Tiles are drawn in parallel")));
    await doc.setMode("page");

    await doc.markSelection("highlight");
    assert.equal(doc.problem, null, doc.problem?.message);
    assert.deepEqual([doc.dirty, doc.canUndo], [true, true]);
    await doc.loadAnnots();
    const highlight = doc.annots.find((annot) => annot.kind === "highlight");
    assert.ok(highlight, "the highlight is listed");
    assert.match(highlight.color, /^#[0-9a-f]{6}$/);
    assert.equal(highlight.id, `0:${highlight.index}`);

    doc.setTool("note");
    doc.pointerDown({ page: 1, point: { x: 500, y: 60 }, clickCount: 1, shift: false, pressed: true });
    doc.pointerUp({ page: 1, point: { x: 500, y: 60 }, clickCount: 1, shift: false, pressed: false });
    doc.updateDraft("Check this");
    await doc.commitDraft();
    assert.equal(doc.problem, null, doc.problem?.message);
    await doc.loadAnnots();
    const note = doc.annots.find((annot) => annot.kind === "note" && annot.contents === "Check this");
    assert.ok(note, "the note is listed");
    doc.openNote(note.id, true);
    doc.updateDraft("Checked");
    await doc.commitDraft();
    assert.equal(doc.problem, null, doc.problem?.message);
    await doc.loadAnnots();
    assert.ok(doc.annots.some((annot) => annot.kind === "note" && annot.contents === "Checked"), "the note's text changes in place");

    const edited = (await engine.request("edit", { docId, op: { type: "underline", page: 2, rects: [{ x: 72, y: 150, w: 200, h: 16 }], color: "#e5484d" } })) as { changed: number[]; annotId: string; pages: unknown[]; revision: number };
    assert.deepEqual(edited.changed, [2]);
    assert.match(edited.annotId, /^2:\d+$/);
    assert.equal(edited.pages.length, 3);
    assert.equal(typeof edited.revision, "number");

    doc.setTool("ink");
    doc.pointerDown({ page: 1, point: { x: 100, y: 500 }, clickCount: 1, shift: false, pressed: true });
    for (let i = 1; i <= 6; i++) doc.pointerMove({ page: 1, point: { x: 100 + i * 12, y: 500 + (i % 2) * 14 }, clickCount: 1, shift: false, pressed: true });
    doc.pointerUp({ page: 1, point: { x: 180, y: 510 }, clickCount: 1, shift: false, pressed: false });
    await until("the ink edit", () => doc.annots.some((annot) => annot.kind === "ink") || doc.problem);
    assert.equal(doc.problem, null, doc.problem?.message);

    await doc.rotatePages([2], 90);
    assert.equal(doc.problem, null, doc.problem?.message);
    assert.deepEqual(doc.sizes[2], { w: 792, h: 612 });

    doc.setTool("redact");
    doc.pointerDown({ page: 0, point: { x: 60, y: 130 }, clickCount: 1, shift: false, pressed: true });
    doc.pointerMove({ page: 0, point: { x: 560, y: 160 }, clickCount: 1, shift: false, pressed: true });
    doc.pointerUp({ page: 0, point: { x: 560, y: 160 }, clickCount: 1, shift: false, pressed: false });
    await new Promise((done) => setTimeout(done, 0));
    await until("the redaction", () => engine.pendingCount() === 0);
    const pageText = async () => ((await engine.request("textPage", { docId, page: 0 })) as { text: string }).text;
    assert.equal(doc.problem, null, doc.problem?.message);
    assert.doesNotMatch(await pageText(), /Ardia reads documents/);

    await doc.undo();
    assert.match(await pageText(), /Ardia reads documents/, "undo brings the text back");
    assert.equal(doc.canRedo, true);
    await doc.redo();
    assert.doesNotMatch(await pageText(), /Ardia reads documents/, "redo removes it again");
    assert.equal(doc.canRedo, false);

    doc.setTool("signature");
    doc.pointerDown({ page: 1, point: { x: 380, y: 700 }, clickCount: 1, shift: false, pressed: true });
    await doc.placeSignature({ id: "sig", name: "Ada", strokes: [[[2, 2], [20, 14], [40, 2], [60, 14]]], text: null, width: 64, height: 18 }, false);
    assert.equal(doc.problem, null, doc.problem?.message);
    assert.equal(registry.signatures.length, 0);

    await doc.print();
    assert.equal(doc.problem, null, doc.problem?.message);
    const printCopy = printed.at(-1);
    assert.equal(printedHeads.at(-1), "%PDF-", "printing writes a PDF copy");
    await until("the print copy to be removed", () => !!printCopy && removed.includes(printCopy) && !existsSync(printCopy));
    assert.deepEqual([doc.dirty, doc.canUndo], [true, true], "a print copy leaves the document dirty with its history");
    const copyReply = (await engine.request("save", { docId, path: join(dir, "copy.pdf"), copy: true })) as { dirty: boolean; canUndo: boolean; copy: boolean };
    assert.deepEqual([copyReply.copy, copyReply.dirty, copyReply.canUndo], [true, true, true]);
    const copyPath = join(dir, "save-a-copy.pdf");
    savePaths.push(copyPath);
    assert.equal(await doc.save(true), true);
    assert.equal(doc.problem, null, doc.problem?.message);
    assert.equal(readFileSync(copyPath).subarray(0, 5).toString(), "%PDF-");
    assert.deepEqual([doc.dirty, doc.canUndo, doc.localPath()], [true, true, pdf], "Save a copy… keeps the edits, history and file");
    assert.equal(doc.notice?.text, "Saved copy to save-a-copy.pdf");

    assert.equal(await doc.save(false), true);
    assert.equal(doc.problem, null, doc.problem?.message);
    assert.deepEqual([doc.dirty, doc.canUndo], [false, false]);
    const reopened = (await engine.request("open", { path: pdf })) as { docId: string; pages: Array<{ width: number; rotation: number }> };
    assert.equal(reopened.pages[2].rotation, 90);
    const savedAnnots = (await engine.request("annots", { docId: reopened.docId })) as { annots: Array<{ contents: string }> };
    assert.ok(savedAnnots.annots.some((annot) => annot.contents === "Checked"), "a saved note survives reopening");
    await engine.request("close", { docId: reopened.docId });

    await doc.loadAnnots();
    const ink = doc.annots.find((annot) => annot.kind === "ink");
    assert.ok(ink);
    const before = doc.annots.length;
    await doc.deleteAnnot(ink.id);
    assert.equal(doc.problem, null, doc.problem?.message);
    await doc.loadAnnots();
    assert.equal(doc.annots.length, before - 1);

    if (process.platform === "darwin") {
      await doc.runOcr(1);
      assert.equal(doc.problem, null, doc.problem?.message);
      assert.equal(doc.dirty, true, "embedded OCR text is an edit");
    }

    const markdown = join(dir, "out.md");
    savePaths.push(markdown);
    await doc.exportMarkdown();
    assert.equal(doc.problem, null, doc.problem?.message);
    assert.match(readFileSync(markdown, "utf8"), /Tiles are drawn in parallel/);

    await registry.close("tab-e2e");
    await until("the document's cache files to go", () => !readdirSync(cache).some((name) => name.startsWith(`${docId}-`)));
  } finally {
    await engine.stop();
    for (const child of children.values()) child.kill("SIGKILL");
    rmSync(dir, { recursive: true, force: true });
  }
});

const PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==", "base64");

test("every kind of edit undoes to the same pixels and redoes to the same change", { skip: missing, timeout: 240000 }, async (t) => {
  const dir = mkdtempSync(join(tmpdir(), "darkline-undo-"));
  const pdf = join(dir, "sample.pdf");
  const picture = join(dir, "dot.png");
  const other = join(dir, "other.pdf");
  writeFileSync(pdf, samplePdf());
  writeFileSync(other, samplePdf());
  writeFileSync(picture, PNG);
  const { port, children } = nodePort();
  const engine = new DarklineClient({ port, launch: async () => ({ command: BINARY, args: ["--cache-dir", join(dir, "cache")] }), timeoutMs: 120000 });
  const services: Services = {
    engine,
    download: async () => {},
    stagingPath: async (name) => join(dir, name),
    remove: async () => {},
    readPref: async () => null,
    writePref: async () => {},
    copy: async () => {},
    chooseSavePath: async () => null,
    print: async () => {},
    openUrl: async () => {},
    searchBeside: async () => {},
    defer: (run, ms) => setTimeout(run, ms),
    cancel: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
    now: () => Date.now(),
  };
  try {
    const doc = new Registry(services).open("tab-undo", pathToFileURL(pdf).href);
    await until("the document to open", () => doc.status === "ready" || doc.status === "error");
    assert.equal(doc.status, "ready", doc.problem?.message);
    const docId = doc.docId;
    const look = async () => {
      await doc.loadAnnots();
      const pages = await Promise.all(
        doc.sizes.map(async (size, page) => {
          const thumb = (await engine.request("renderThumbnail", { docId, page, maxPx: 400, theme: "paper" })) as { path: string | null; solid: string | null };
          return `${size.w}x${size.h} ${thumb.path ? createHash("sha1").update(readFileSync(thumb.path)).digest("hex") : thumb.solid}`;
        }),
      );
      return JSON.stringify({ pages, marks: doc.annots.map(({ id, kind, rects, color, contents }) => ({ id, kind, rects, color, contents })) });
    };
    const point = (page: number, x: number, y: number, pressed = true) => ({ page, point: { x, y }, clickCount: 1, shift: false, pressed });
    const mark = async (kind: "highlight" | "underline" | "strikeout" | "squiggly" | "redact", y: number) => {
      doc.selection = { page: 0, rects: [{ x: 72, y, w: 180, h: 16 }], text: "words", markdown: "words", anchor: { x: 0, y: 0 }, focus: { x: 0, y: 0 } };
      await doc.markSelection(kind);
    };
    const signature = buildSignature("s", [[[0, 0], [60, 24], [120, 4]]], null);
    assert.ok(signature);
    const idle = async () => {
      await new Promise((done) => setTimeout(done, 0));
      await until("the engine to settle", () => engine.pendingCount() === 0);
    };
    const shape = async (tool: Tool) => {
      doc.selectedAnnot = null;
      doc.applyStyle({ stroke: "#e5484d", width: 4, edges: "sharp" });
      doc.setTool(tool);
      doc.pointerDown(point(1, 100, 500));
      doc.pointerMove(point(1, 200, 560));
      doc.pointerUp(point(1, 200, 560, false));
      await idle();
    };
    const known = await engine.request("placed", { docId, page: 0 }).then(
      () => true,
      () => false,
    );
    const last = () => doc.annots.filter((annot) => annot.page === 0 && annot.kind !== "link").at(-1)!;
    const edits: Array<[string, () => Promise<unknown>]> = [
      ["highlight", () => mark("highlight", 145)],
      ["recolor", () => { doc.selectMark(last().id); return doc.recolorSelected("#4cc2ff"); }],
      ["note on a highlight", () => { doc.openNote(last().id, true); doc.updateDraft("line one\nline two"); return doc.commitDraft(); }],
      ["underline", () => mark("underline", 173)],
      ["strikeout", () => mark("strikeout", 201)],
      ["squiggly", () => mark("squiggly", 229)],
      ["sticky note", () => { doc.setTool("note"); doc.pointerDown(point(0, 500, 90)); doc.pointerUp(point(0, 500, 90, false)); doc.updateDraft("check"); return doc.commitDraft(); }],
      ["text box", () => { doc.setTool("text"); doc.pointerDown(point(0, 300, 640)); doc.updateDraft("typed\nhere"); return doc.commitDraft(); }],
      ["signature", () => { doc.signatureSheet = { page: 0, at: { x: 80, y: 600 } }; return doc.placeSignature(signature, false); }],
      ["moving a mark", () => doc.edit("moveAnnot", { page: 0, index: last().index, rect: { x: 200, y: 560, w: 100, h: 40 } }, [0])],
      ["deleting a mark", () => doc.deleteAnnot(last().id)],
      ["rectangle", () => shape("rect")],
      ["ellipse", () => shape("ellipse")],
      ["line", () => shape("line")],
      ["arrow", () => shape("arrow")],
      ["redaction", () => mark("redact", 145)],
      ["image", () => (known ? doc.placeImage(picture, 2, { x: 300, y: 600 }) : doc.applyToolEdit("insertImage", { page: 2, imagePath: picture, rect: [200, 560, 120, 80] }, "Adding image…", ""))],
      ["page numbers", () => doc.addPageNumbers({ position: "bottom-center", format: "{n}", startNumber: 1, fontSize: 12, marginPt: 28, color: "#000000" })],
      ["rotation", () => doc.rotatePages([1], 90)],
      ["a blank page", () => doc.insertBlank(0)],
      ["reordering", () => doc.movePage(0, 1)],
      ["deleting a page", () => doc.deletePages([1])],
      ["organizing", () => doc.organizePages([{ page: 2 }, ...(known ? [{ page: null }] : []), { page: 0, rotate: 90 }])],
    ];
    const draws = await engine.request("annotStyle", { docId, page: 0, index: 0 }).then(
      () => true,
      (error: Error) => !/method/i.test(error.message),
    );
    if (draws) {
      const newest = async () => {
        await doc.loadAnnots();
        return doc.annots.filter((annot) => annot.page === 1 && annot.kind !== "link").at(-1)!.index;
      };
      const at = edits.findIndex(([name]) => name === "redaction");
      edits.splice(
        at,
        0,
        ["diamond", () => shape("diamond")],
        ["restyling a diamond", async () => doc.edit("restyle", { page: 1, index: await newest(), color: "#1971c2", fillColor: "#a5d8ff", width: 2, dash: [6, 4], opacity: 0.6 }, [1])],
        ["moving a diamond", async () => doc.edit("moveAnnot", { page: 1, index: await newest(), rect: { x: 240, y: 420, w: 140, h: 90 } }, [1])],
        ["erasing two at once", async () => { const index = await newest(); return doc.edit("deleteAnnots", { page: 1, indexes: [index - 1, index] }, [1]); }],
      );
    } else t.diagnostic(`${BINARY} is an older build: diamonds, restyling and erasing several marks are checked by engine/daemon/tests/rpc.rs only`);
    if (known) edits.push(["another PDF", () => doc.insertPdfs([other], 1)]);
    else t.diagnostic(`${BINARY} is an older build: inserting a PDF, and undo after a blank page was organized in, are checked by engine/daemon/tests/rpc.rs only`);
    const states = [await look()];
    for (const [name, run] of edits) {
      await run();
      assert.equal(doc.problem, null, `${name}: ${doc.problem?.message}`);
      assert.equal(doc.canUndo, true, name);
      states.push(await look());
      assert.notEqual(states.at(-1), states.at(-2), `${name} changes the document`);
    }
    for (let i = edits.length - 1; i >= 0; i--) {
      assert.equal(doc.canUndo, true, edits[i][0]);
      await doc.undo();
      assert.equal(doc.problem, null, doc.problem?.message);
      assert.equal(await look(), states[i], `undo ${edits[i][0]}`);
    }
    assert.equal(doc.canUndo, false);
    assert.equal(doc.dirty, false, "undoing everything leaves nothing to save");
    for (let i = 0; i < edits.length; i++) {
      assert.equal(doc.canRedo, true, edits[i][0]);
      await doc.redo();
      assert.equal(doc.problem, null, doc.problem?.message);
      assert.equal(await look(), states[i + 1], `redo ${edits[i][0]}`);
    }
    assert.equal(doc.canRedo, false);
  } finally {
    await engine.stop();
    for (const child of children.values()) child.kill();
    rmSync(dir, { recursive: true, force: true });
  }
});

test("nothing the toolbar draws, restyles, moves or erases is ever refused, whatever engine is installed", { skip: missing, timeout: 240000 }, async () => {
  const dir = mkdtempSync(join(tmpdir(), "darkline-draw-"));
  const pdf = join(dir, "sample.pdf");
  const picture = join(dir, "dot.png");
  writeFileSync(pdf, samplePdf());
  writeFileSync(picture, PNG);
  const { port, children } = nodePort();
  const engine = new DarklineClient({ port, launch: async () => ({ command: BINARY, args: ["--cache-dir", join(dir, "cache")] }), timeoutMs: 120000 });
  const services = { engine, stagingPath: async (name: string) => join(dir, name), remove: async (path: string) => rmSync(path, { force: true }), readPref: async () => null, writePref: async () => {}, openUrl: async () => {}, defer: (run: () => void, ms: number) => setTimeout(run, ms), cancel: (handle: unknown) => clearTimeout(handle as ReturnType<typeof setTimeout>), now: () => Date.now() } as unknown as Services;
  try {
    const doc = new Registry(services).open("tab-draw", pathToFileURL(pdf).href);
    await until("the document to open", () => doc.status === "ready" || doc.status === "error");
    const idle = async () => {
      for (let round = 0; round < 3; round++) {
        await new Promise((done) => setTimeout(done, 0));
        await until("the engine to settle", () => engine.pendingCount() === 0);
      }
    };
    const fine = (what: string) => assert.equal(doc.problem, null, `${what}: ${doc.problem?.message}`);
    const at = (x: number, y: number, pressed = true) => ({ page: 1, point: { x, y }, clickCount: 1, shift: false, pressed });
    const marks = () => doc.annots.filter((annot) => annot.page === 1).length;
    for (const tool of DRAW_TOOLS.filter(isShapeTool)) {
      for (const edges of ["sharp", "round"] as Edges[]) {
        for (const line of ["solid", "dashed", "dotted"] as StrokeStyle[]) {
          const name = `${tool} ${edges} ${line}`;
          doc.selectedAnnot = null;
          doc.applyStyle({ stroke: "#e5484d", fill: "#ffc9c9", width: 4, edges, line, opacity: 0.8 });
          doc.setTool(tool);
          const before = marks();
          doc.pointerDown(at(100, 500));
          doc.pointerMove(at(200, 560));
          doc.pointerUp(at(200, 560, false));
          await idle();
          fine(name);
          assert.equal(marks(), before + 1, `${name} is one mark`);
          const made = doc.selectedAnnot;
          assert.equal(made?.style?.shape, tool, `${name} is selected with its style`);
          assert.equal(made?.style?.line, line);
          doc.applyStyle({ stroke: "#1971c2", width: 2 });
          await idle();
          fine(`restyling a ${name}`);
          assert.equal(marks(), before + 1);
          assert.equal(doc.selectedAnnot?.style?.stroke, "#1971c2");
          assert.ok(doc.annots.some((annot) => annot.id === doc.selectedAnnot?.id), "the selection follows the mark");
          const { rect } = doc.annots.find((annot) => annot.id === doc.selectedAnnot?.id)!.rects.map((entry) => ({ rect: entry }))[0];
          const [end] = doc.selectedAnnot!.ends.slice(-1);
          const corner = end ? { x: end[0], y: end[1] } : { x: doc.selectedAnnot!.rect.x + doc.selectedAnnot!.rect.w, y: doc.selectedAnnot!.rect.y + doc.selectedAnnot!.rect.h };
          doc.pointerDown(at(corner.x, corner.y));
          doc.pointerMove(at(corner.x + 60, corner.y + 40));
          doc.pointerUp(at(corner.x + 60, corner.y + 40, false));
          await idle();
          fine(`resizing a ${name}`);
          const grown = doc.annots.find((annot) => annot.id === doc.selectedAnnot?.id);
          assert.ok(grown && Math.abs(grown.rects[0].w - rect.w - 60) < 8 && Math.abs(grown.rects[0].h - rect.h - 40) < 8, `${name} grows by what was dragged: ${JSON.stringify([rect, grown?.rects])}`);
          for (let step = 0; step < 3; step++) await doc.undo();
          await doc.loadAnnots();
          assert.equal(marks(), before, `${name} takes three undos, one for each change`);
        }
      }
    }
    const kept = marks();
    doc.selectedAnnot = null;
    doc.applyStyle({ stroke: "#e5484d", width: 2, line: "solid", opacity: 1 });
    doc.setTool("polygon");
    for (const [x, y] of [[300, 300], [400, 280], [440, 360]]) {
      doc.pointerDown(at(x, y));
      doc.pointerUp(at(x, y, false));
    }
    assert.equal(doc.corners?.points.length, 3);
    assert.equal(doc.closePolygon(), true);
    await idle();
    fine("a polygon");
    assert.equal(marks(), kept + 1);
    assert.equal(doc.selectedAnnot?.style?.shape, "polygon", "it stays selected, ready to be restyled");
    const boxOf = (id: string | undefined) => doc.annots.find((annot) => annot.id === id)?.rects[0];
    const before = boxOf(doc.selectedAnnot?.id)!;
    doc.pointerDown({ ...at(350, 290), alt: true });
    doc.pointerMove(at(370, 390));
    doc.pointerUp(at(370, 390, false));
    await idle();
    fine("a copy");
    assert.equal(marks(), kept + 2, "Option-drag leaves the first where it was");
    assert.ok(Math.abs(boxOf(doc.selectedAnnot?.id)!.y - before.y - 100) < 2);
    doc.pointerDown(at(370, 390));
    doc.pointerMove(at(370, 470));
    await idle();
    assert.equal(marks(), kept + 2, "a drag changes nothing in the PDF until it ends");
    await until("the drag to lift off the page", () => doc.lifts.on(1).length === 1);
    assert.equal(doc.movesNow()?.ready, true);
    doc.pointerUp(at(370, 470, false));
    await idle();
    assert.equal(marks(), kept + 2);
    await doc.undo();
    await doc.loadAnnots();
    assert.equal(marks(), kept + 2, "a move is one undo");
    for (let step = 0; step < 2; step++) await doc.undo();
    await doc.loadAnnots();
    assert.equal(marks(), kept);
    doc.setTool("text");
    doc.pointerDown(at(100, 420));
    doc.typeWords("Typed right here");
    await doc.commitDraft();
    await idle();
    fine("text");
    const words = doc.annots.find((annot) => annot.page === 1 && annot.contents === "Typed right here")!;
    assert.ok(words && Math.abs(words.rects[0].x - 98) < 0.6, "the words are kept where they were typed");
    doc.openText(words.id);
    doc.typeWords(", twice");
    await doc.commitDraft();
    await idle();
    fine("text again");
    const changed = doc.annots.filter((annot) => annot.page === 1 && annot.contents.startsWith("Typed"));
    assert.deepEqual(changed.map((annot) => [annot.contents, annot.rects[0].x, annot.rects[0].y]), [["Typed right here, twice", words.rects[0].x, words.rects[0].y]]);
    await doc.undo();
    await doc.loadAnnots();
    assert.ok(doc.annots.some((annot) => annot.contents === "Typed right here"), "an edit is one undo");
    const long = "Résumé notes — a “longer” line, typed to wrap\nthen another; and gypsy jumping";
    doc.setTool("text");
    doc.pointerDown(at(80, 500));
    doc.typeWords(long);
    await doc.commitDraft();
    await until("the words to be selected", () => doc.selectedAnnot?.kind === "freetext" && doc.selectedAnnot.style !== null);
    const kept4 = (rect: { x: number; y: number; w: number; h: number }) => [rect.x, rect.y, rect.w, rect.h];
    const agrees = async (what: string) => {
      await idle();
      fine(what);
      const selected = doc.selectedAnnot!;
      const saved = parseAnnots(await engine.request("annots", { docId: doc.docId, page: 1 })).find((annot) => annot.id === selected.id)!;
      kept4(saved.rects[0]).forEach((value, side) => assert.ok(Math.abs(value - kept4(selected.rect)[side]) < 0.06, `${what}: ${kept4(saved.rects[0])} is not ${kept4(selected.rect)}`));
      const { fontSize } = parseMarkStyle(await engine.request("annotStyle", { docId: doc.docId, page: 1, index: selected.index }));
      assert.ok(Math.abs(fontSize! - selected.style!.fontSize!) < 0.01, what);
      const rows = Math.round((selected.rect.h - 4) / (selected.style!.fontSize! * 1.2));
      assert.ok(Math.abs(selected.rect.h - 4 - rows * selected.style!.fontSize! * 1.2) < 0.06, `${what} holds whole lines`);
    };
    await agrees("typing");
    for (const fontSize of [24, 10, 16, 12]) {
      doc.applyStyle({ fontSize });
      await agrees(`size ${fontSize}`);
    }
    for (const [handle, dx, dy] of [["e", -150, 0], ["e", 60, 0], ["w", -30, 0], ["se", 60, 5], ["nw", 40, 40], ["ne", 30, -60]] as const) {
      const { rect } = doc.selectedAnnot!;
      const x = handle.includes("w") ? rect.x : rect.x + rect.w;
      const y = handle.length === 1 ? rect.y + rect.h / 2 : handle.includes("n") ? rect.y : rect.y + rect.h;
      doc.pointerDown(at(x, y));
      for (let step = 1; step <= 5; step++) doc.pointerMove(at(x + (dx * step) / 5, y + (dy * step) / 5));
      doc.pointerUp(at(x + dx, y + dy, false));
      await agrees(`dragging ${handle}`);
    }
    doc.writeOnSelected();
    await until("the words to open", () => doc.draft?.kind === "text");
    assert.equal(doc.draft?.text, long);
    const held = doc.textBox()!.rect;
    doc.typeWords(" too");
    assert.deepEqual([doc.textBox()!.rect.x, doc.textBox()!.rect.y], [held.x, held.y], "typing never moves the first line");
    await doc.commitDraft();
    await until("the words to be selected again", () => doc.selectedAnnot?.style?.shape === "text");
    await agrees("editing again");
    doc.selectedAnnot = null;
    doc.openText(doc.annots.find((annot) => annot.contents === "Typed right here")!.id);
    doc.escape();
    await idle();
    assert.ok(doc.annots.some((annot) => annot.contents === "Typed right here"), "leaving without a change keeps the text");
    doc.selectedAnnot = null;
    doc.setTool("ink");
    for (const y of [300, 320]) {
      doc.pointerDown(at(100, y));
      doc.pointerMove(at(160, y + 8));
      doc.pointerUp(at(220, y, false));
      await idle();
    }
    fine("the pen");
    const drawn = marks();
    doc.selectedAnnot = null;
    doc.setTool("eraser");
    doc.pointerDown(at(160, 306));
    doc.pointerMove(at(160, 326));
    doc.pointerUp(at(160, 326, false));
    await idle();
    fine("the eraser");
    assert.equal(marks(), drawn - 2);
    await doc.undo();
    await doc.loadAnnots();
    assert.equal(marks(), drawn, "one undo brings back all it erased");
    assert.equal(await doc.placeImage(picture, 1, { x: 300, y: 300 }), true);
    fine("an image where the page was clicked");
    assert.equal(await doc.placeImageIn(picture, 1, { x: 300, y: 300, w: 120, h: 60 }), true);
    fine("an image in a frame");
    await doc.needEstimates();
    fine("size estimates");
  } finally {
    await engine.stop();
    for (const child of children.values()) child.kill();
    rmSync(dir, { recursive: true, force: true });
  }
});

test("an engine takes every method and shape it says it takes", { skip: missing, timeout: 60000 }, async () => {
  const dir = mkdtempSync(join(tmpdir(), "darkline-skills-"));
  const { port, children } = nodePort();
  const engine = new DarklineClient({ port, launch: async () => ({ command: BINARY, args: ["--cache-dir", join(dir, "cache")] }), timeoutMs: 60000 });
  try {
    const skills = skillsOf(await engine.request("ping"));
    for (const method of METHODS) {
      const code = await engine.request(method, {}).then(() => 0, (error: { code?: number }) => error.code ?? 0);
      assert.equal(code !== -32601, skills.methods.has(method), method);
    }
    const pdf = join(dir, "sample.pdf");
    writeFileSync(pdf, samplePdf());
    const { docId } = (await engine.request("open", { path: pdf })) as { docId: string };
    const text = parseTextPage(await engine.request("textPage", { docId, page: 1 }));
    for (const [from, to] of [[[80, 150], [260, 150]], [[300, 208], [90, 152]], [[10, 10], [600, 780]], [[150, 100], [151, 100]], [[500, 170], [70, 185]]]) {
      const engines = parseSelection(await engine.request("selectText", { docId, startPage: 1, endPage: 1, startPt: from, endPt: to, granularity: "char" }), 1);
      const [a, b] = [from, to].map(([x, y]) => caretAt(text, { x, y })).sort((one, two) => one - two);
      const here = rangeRects(text, a, b);
      assert.equal(here.length, engines.rects.length, `${from} to ${to}`);
      here.forEach((rect, index) => {
        for (const side of ["x", "y", "w", "h"] as const) assert.ok(Math.abs(rect[side] - engines.rects[index][side]) < 1.01, `${side} of line ${index}: ${rect[side]} and ${engines.rects[index][side]}`);
      });
    }
    for (const kind of SHAPES) {
      const said = await engine.request("edit", { docId, op: { type: "shape", kind, page: 0 } }).then(() => "", (error: Error) => error.message);
      assert.equal(!said.startsWith("unknown shape"), skills.shapes.has(kind), kind);
    }
  } finally {
    await engine.stop();
    for (const child of children.values()) child.kill();
    rmSync(dir, { recursive: true, force: true });
  }
});
