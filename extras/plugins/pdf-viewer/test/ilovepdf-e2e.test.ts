import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { DarklineClient } from "../src/client.ts";
import type { Exited, Output, ProcessPort } from "../src/client.ts";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "..");
const binary = join(root, "bin", process.platform === "win32" ? "ardia-darkline.exe" : "ardia-darkline");

function buildPdf(pages: Array<{ title: string; body: string[]; accent?: [number, number, number] }>): Buffer {
  const esc = (s: string) => s.replace(/\\/g, "\\\\").replace(/\(/g, "\\(").replace(/\)/g, "\\)");
  const objs: string[] = [];
  const pageIds: number[] = [];
  const fontBold = 3;
  const fontReg = 4;
  objs.push("<< /Type /Catalog /Pages 2 0 R >>");
  objs.push("");
  objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>");
  objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
  for (const page of pages) {
    const [r, g, b] = page.accent ?? [0.18, 0.32, 0.72];
    const lines = [
      "1 1 1 rg 0 0 612 792 re f",
      `${r} ${g} ${b} rg 0 712 612 80 re f`,
      "1 1 1 rg BT /F1 22 Tf 48 744 Td (" + esc(page.title) + ") Tj ET",
      "0.12 0.13 0.16 rg",
    ];
    let y = 660;
    for (const row of page.body) {
      lines.push(`BT /F2 13 Tf 48 ${y} Td (${esc(row)}) Tj ET`);
      y -= 24;
    }
    const stream = lines.join("\n") + "\n";
    const contentId = objs.length + 1;
    objs.push(`<< /Length ${Buffer.byteLength(stream)} >>\nstream\n${stream}endstream`);
    const pageId = objs.length + 1;
    pageIds.push(pageId);
    objs.push(
      `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 ${fontBold} 0 R /F2 ${fontReg} 0 R >> >> /Contents ${contentId} 0 R >>`,
    );
  }
  objs[1] = `<< /Type /Pages /Kids [${pageIds.map((id) => `${id} 0 R`).join(" ")}] /Count ${pageIds.length} >>`;
  let out = "%PDF-1.7\n";
  const offsets: number[] = [];
  for (let i = 0; i < objs.length; i++) {
    offsets.push(Buffer.byteLength(out));
    out += `${i + 1} 0 obj\n${objs[i]}\nendobj\n`;
  }
  const xref = Buffer.byteLength(out);
  out += `xref\n0 ${objs.length + 1}\n0000000000 65535 f \n`;
  for (const offset of offsets) out += `${String(offset).padStart(10, "0")} 00000 n \n`;
  out += `trailer\n<< /Size ${objs.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return Buffer.from(out, "binary");
}

function makeSamplePng(): Buffer {
  const crcTable = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    crcTable[n] = c >>> 0;
  }
  const crc32 = (buf: Buffer) => {
    let c = 0xffffffff;
    for (let i = 0; i < buf.length; i++) c = crcTable[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (type: string, data: Buffer) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length, 0);
    const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body), 0);
    return Buffer.concat([len, body, crc]);
  };
  const w = 160;
  const h = 100;
  const raw = Buffer.alloc((w * 3 + 1) * h);
  for (let y = 0; y < h; y++) {
    const row = y * (w * 3 + 1);
    raw[row] = 0;
    for (let x = 0; x < w; x++) {
      const p = row + 1 + x * 3;
      raw[p] = Math.round(70 + (x / w) * 140);
      raw[p + 1] = Math.round(90 + (y / h) * 110);
      raw[p + 2] = 220;
    }
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8;
  ihdr[9] = 2;
  const zlib = Buffer.concat([Buffer.from([0x78, 0x01])]);
  const blocks: Buffer[] = [zlib];
  let offset = 0;
  while (offset < raw.length) {
    const take = Math.min(65535, raw.length - offset);
    const last = offset + take >= raw.length ? 1 : 0;
    const hdr = Buffer.alloc(5);
    hdr[0] = last;
    hdr.writeUInt16LE(take, 1);
    hdr.writeUInt16LE(~take & 0xffff, 3);
    blocks.push(hdr, raw.subarray(offset, offset + take));
    offset += take;
  }
  let s1 = 1;
  let s2 = 0;
  for (let i = 0; i < raw.length; i++) {
    s1 = (s1 + raw[i]) % 65521;
    s2 = (s2 + s1) % 65521;
  }
  const adler = Buffer.alloc(4);
  adler.writeUInt32BE(((s2 << 16) | s1) >>> 0, 0);
  blocks.push(adler);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", ihdr),
    chunk("IDAT", Buffer.concat(blocks)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

function nodePort(): ProcessPort {
  const children = new Map<number, ReturnType<typeof spawn>>();
  let nextId = 1;
  const outputListeners: Array<(event: Output) => void> = [];
  const exitListeners: Array<(event: Exited) => void> = [];
  return {
    async spawn(command, args) {
      const id = nextId++;
      const child = spawn(command, args, { stdio: ["pipe", "pipe", "pipe"] });
      children.set(id, child);
      child.stdout.setEncoding("utf8");
      child.stdout.on("data", (data: string) => {
        for (const listener of outputListeners) listener({ id, stream: "stdout", data });
      });
      child.stderr.setEncoding("utf8");
      child.stderr.on("data", (data: string) => {
        for (const listener of outputListeners) listener({ id, stream: "stderr", data });
      });
      child.on("exit", (code, signal) => {
        children.delete(id);
        for (const listener of exitListeners) listener({ id, code, signal });
      });
      return { id };
    },
    async write(id, data) {
      const child = children.get(id);
      if (!child?.stdin.writable) throw new Error("closed");
      child.stdin.write(data);
    },
    async kill(id) {
      children.get(id)?.kill("SIGTERM");
    },
    onOutput(listener) {
      outputListeners.push(listener);
    },
    onExit(listener) {
      exitListeners.push(listener);
    },
  };
}

test("all iLovePDF RPCs succeed end-to-end against real ardia-darkline", { skip: !existsSync(binary) }, async () => {
  const dir = mkdtempSync(join(tmpdir(), "ardia-ilovepdf-e2e-"));
  const cacheDir = join(dir, "cache");
  mkdirSync(cacheDir, { recursive: true });
  const pdfA = join(dir, "contract-v1.pdf");
  const pdfB = join(dir, "contract-v2.pdf");
  const pdfExtra = join(dir, "appendix.pdf");
  const imgPath = join(dir, "badge.png");
  writeFileSync(
    pdfA,
    buildPdf([
      { title: "Q4 Financial Summary", body: ["Revenue: $4,200,000", "Operating Margin: 28.4%", "Status: Draft for Review"] },
      { title: "Regional Breakdown", body: ["North America   $2,400,000   +18%", "Europe          $1,250,000   +14%", "Asia-Pacific    $550,000     +22%"] },
      { title: "Board Resolution", body: ["Resolved by unanimous written consent.", "Effective Date: December 24, 2026."] },
    ]),
  );
  writeFileSync(
    pdfB,
    buildPdf([
      { title: "Q4 Financial Summary", body: ["Revenue: $4,850,000", "Operating Margin: 31.2%", "Status: Final Approved"], accent: [0.12, 0.52, 0.34] },
      { title: "Regional Breakdown", body: ["North America   $2,400,000   +18%", "Europe          $1,250,000   +14%", "Asia-Pacific    $550,000     +22%"] },
      { title: "Board Resolution", body: ["Resolved by unanimous written consent.", "Effective Date: December 31, 2026."] },
    ]),
  );
  writeFileSync(pdfExtra, buildPdf([{ title: "Appendix A: Terms", body: ["Additional disclosures and definitions."], accent: [0.46, 0.22, 0.58] }]));
  writeFileSync(imgPath, makeSamplePng());

  const client = new DarklineClient({
    port: nodePort(),
    launch: async () => ({ command: binary, args: ["--cache-dir", cacheDir] }),
    timeoutMs: 60000,
  });

  try {
    const opened = (await client.request("open", { path: pdfA })) as { docId: string; pageCount: number };
    assert.equal(opened.pageCount, 3);
    const docId = opened.docId;

    const mergedPath = join(dir, "merged.pdf");
    const merged = (await client.request("mergePdfs", { paths: [pdfA, pdfExtra], destPath: mergedPath, outlineMode: "files" })) as { pageCount: number; bytes: number };
    assert.equal(merged.pageCount, 4);
    assert.ok(merged.bytes > 0 && existsSync(mergedPath));

    const splitDir = join(dir, "split-out");
    mkdirSync(splitDir, { recursive: true });
    const split = (await client.request("splitPdf", { docId, destDir: splitDir, mode: "ranges", ranges: "1-2, 3", prefix: "report" })) as { count: number; files: Array<{ path: string; pages: number[] }> };
    assert.equal(split.count, 2);
    assert.ok(existsSync(split.files[0].path));

    const extractedPath = join(dir, "extracted.pdf");
    const extracted = (await client.request("extractPages", { docId, pages: [0, 2], destPath: extractedPath })) as { pageCount: number };
    assert.equal(extracted.pageCount, 2);
    assert.ok(existsSync(extractedPath));

    const compressedPath = join(dir, "compressed.pdf");
    const compressed = (await client.request("compressPdf", { docId, destPath: compressedPath, level: "recommended" })) as { compressedBytes: number };
    assert.ok(compressed.compressedBytes > 0 && existsSync(compressedPath));

    const repairedPath = join(dir, "repaired.pdf");
    const repaired = (await client.request("repairPdf", { sourcePath: pdfA, destPath: repairedPath })) as { pageCount: number; summary: string };
    assert.equal(repaired.pageCount, 3);
    assert.ok(repaired.summary.length > 0 && existsSync(repairedPath));

    const protectedPath = join(dir, "protected.pdf");
    const prot = (await client.request("protectPdf", { docId, destPath: protectedPath, userPassword: "secret", allowPrint: true, allowCopy: false })) as { encrypted: boolean };
    assert.equal(prot.encrypted, true);
    assert.ok(existsSync(protectedPath));

    const unlockedPath = join(dir, "unlocked.pdf");
    const unl = (await client.request("unlockPdf", { sourcePath: protectedPath, password: "secret", destPath: unlockedPath })) as { encrypted: boolean };
    assert.equal(unl.encrypted, false);
    assert.ok(existsSync(unlockedPath));

    const imgPdfPath = join(dir, "from-images.pdf");
    const imgPdf = (await client.request("imagesToPdf", { paths: [imgPath], destPath: imgPdfPath, pageSize: "a4", marginPt: 18 })) as { pageCount: number };
    assert.equal(imgPdf.pageCount, 1);
    assert.ok(existsSync(imgPdfPath));

    const jpgPath = join(dir, "page-1.jpg");
    const toImg = (await client.request("pdfToImages", { docId, destPath: jpgPath, format: "jpg", dpi: 120, pages: [0], mode: "pages" })) as { count: number };
    assert.equal(toImg.count, 1);
    assert.ok(statSync(jpgPath).size > 500);

    const docxPath = join(dir, "report.docx");
    const docx = (await client.request("exportDocument", { docId, destPath: docxPath, format: "docx" })) as { bytes: number };
    assert.ok(docx.bytes > 500 && readFileSync(docxPath).subarray(0, 2).toString("ascii") === "PK");

    const xlsxPath = join(dir, "report.xlsx");
    const xlsx = (await client.request("exportDocument", { docId, destPath: xlsxPath, format: "xlsx" })) as { bytes: number };
    assert.ok(xlsx.bytes > 500 && readFileSync(xlsxPath).subarray(0, 2).toString("ascii") === "PK");

    const pdfaPath = join(dir, "archive.pdf");
    const pdfa = (await client.request("convertPdfA", { docId, destPath: pdfaPath, level: "2b" })) as { level: string; bytes: number };
    assert.equal(pdfa.level, "2b");
    assert.ok(pdfa.bytes > 0 && existsSync(pdfaPath));

    const compared = (await client.request("comparePdfs", { docId, otherPath: pdfB, dpi: 110 })) as { changedPages: number[]; pages: Array<{ imageDiff?: string }> };
    assert.ok(compared.changedPages.length >= 2);
    assert.ok(compared.pages.some((p) => p.imageDiff && existsSync(p.imageDiff)));

    const numRes = (await client.request("addPageNumbers", { docId, position: "bottom-center", format: "Page {n} of {total}", startNumber: 1, fontSize: 11 })) as { revision: number };
    assert.ok(numRes.revision > 0);

    const wmRes = (await client.request("addWatermark", { docId, text: "CONFIDENTIAL", opacity: 0.25, rotation: -45, fontSize: 48, position: "center" })) as { revision: number };
    assert.ok(wmRes.revision > numRes.revision);

    const cropRes = (await client.request("cropPages", { docId, top: 36, right: 36, bottom: 36, left: 36, pages: [0], unit: "pt" })) as { revision: number };
    assert.ok(cropRes.revision > wmRes.revision);

    const imgIns = (await client.request("insertImage", { docId, page: 0, imagePath: imgPath, rect: { x0: 420, y0: 560, x1: 540, y1: 635 }, opacity: 1 })) as { revision: number };
    assert.ok(imgIns.revision > cropRes.revision);

    const shapeRes = (await client.request("addShape", { docId, page: 0, kind: "rect", rect: { x0: 44, y0: 580, x1: 300, y1: 685 }, strokeColor: "#2563eb", strokeWidth: 2 })) as { revision: number };
    assert.ok(shapeRes.revision > imgIns.revision);

    const orgRes = (await client.request("organizePages", { docId, items: [{ page: 0 }, { page: null }, { page: 2, rotate: 90 }] })) as { pageCount: number };
    assert.equal(orgRes.pageCount, 3);

    const ocrRes = (await client.request("ocrDocument", { docId, pages: [0], dpi: 150, embed: true })) as { pagesProcessed: number };
    assert.equal(ocrRes.pagesProcessed, 1);

    await client.request("close", { docId });
  } finally {
    client.stop();
    rmSync(dir, { recursive: true, force: true });
  }
});
