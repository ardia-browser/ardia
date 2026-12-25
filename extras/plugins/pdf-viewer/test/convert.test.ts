import { test } from "node:test";
import assert from "node:assert/strict";
import { CONVERT_PDFA_LEVELS, initialConvertState, marginPoints, moveImageItem, parseConvertPageRange, stripExportExtension, suggestedExportName, supportedConvertFormats } from "../src/convert.ts";

test("supportedConvertFormats lists all fromPdf and toPdf formats", () => {
  const formats = supportedConvertFormats();
  const ids = formats.map((f) => f.id);
  for (const required of ["jpg", "png", "docx", "xlsx", "pdfa", "markdown", "text", "json", "images-to-pdf"]) {
    assert.ok(ids.includes(required), `expected format ${required}`);
  }
  const jpg = formats.find((f) => f.id === "jpg");
  const png = formats.find((f) => f.id === "png");
  const toPdf = formats.find((f) => f.id === "images-to-pdf");
  assert.equal(jpg?.extension, "jpg");
  assert.equal(jpg?.multiExtension, "zip");
  assert.equal(png?.extension, "png");
  assert.equal(png?.multiExtension, "zip");
  assert.equal(toPdf?.direction, "toPdf");
  assert.equal(toPdf?.extension, "pdf");
  assert.deepEqual(
    CONVERT_PDFA_LEVELS.map((l) => l.id),
    ["2b"],
  );
});

test("suggestedExportName strips extensions and appends target format extensions", () => {
  assert.equal(suggestedExportName("Report.pdf", "docx"), "Report.docx");
  assert.equal(suggestedExportName("QUARTERLY.PDF", "xlsx"), "QUARTERLY.xlsx");
  assert.equal(suggestedExportName("notes.pdf", "markdown"), "notes.md");
  assert.equal(suggestedExportName("notes.pdf", "md"), "notes.md");
  assert.equal(suggestedExportName("notes.pdf", "text"), "notes.txt");
  assert.equal(suggestedExportName("notes.pdf", "txt"), "notes.txt");
  assert.equal(suggestedExportName("notes.pdf", "json"), "notes.json");
  assert.equal(suggestedExportName("archive.pdf", "pdfa"), "archive-pdfa.pdf");
  assert.equal(suggestedExportName("archive.pdf", "PDF/A"), "archive-pdfa.pdf");
  assert.equal(suggestedExportName("photo.jpg", "images-to-pdf"), "photo.pdf");
  assert.equal(suggestedExportName("scan.PNG", "images-to-pdf"), "scan.pdf");
});

test("suggestedExportName preserves dots in stem and strips directory paths", () => {
  assert.equal(suggestedExportName("v1.2.final.pdf", "docx"), "v1.2.final.docx");
  assert.equal(suggestedExportName("report.2026", "markdown"), "report.2026.md");
  assert.equal(suggestedExportName("/Users/me/Annual Report.pdf", "xlsx"), "Annual Report.xlsx");
  assert.equal(suggestedExportName("C:\\Docs\\Tax 2025.PDF", "pdfa"), "Tax 2025-pdfa.pdf");
  assert.equal(suggestedExportName("", "docx"), "Document.docx");
  assert.equal(suggestedExportName("   ", "images-to-pdf"), "Images.pdf");
  assert.equal(suggestedExportName(".pdf", "text"), "Document.txt");
  assert.equal(stripExportExtension("draft.v3.pdf"), "draft.v3");
});

test("suggestedExportName distinguishes single-page vs multi-page and extract image outputs", () => {
  assert.equal(suggestedExportName("deck.pdf", "jpg"), "deck.jpg");
  assert.equal(suggestedExportName("deck.pdf", "jpg", { multiPage: false }), "deck.jpg");
  assert.equal(suggestedExportName("deck.pdf", "jpg", { multiPage: true }), "deck-images.zip");
  assert.equal(suggestedExportName("deck.pdf", "jpeg", { multiPage: false }), "deck.jpg");
  assert.equal(suggestedExportName("deck.pdf", "png", { multiPage: false }), "deck.png");
  assert.equal(suggestedExportName("deck.pdf", "png", { multiPage: true }), "deck-images.zip");
  assert.equal(suggestedExportName("deck.pdf", "jpg", { mode: "extract" }), "deck-images.zip");
  assert.equal(suggestedExportName("deck.pdf", "png", { multiPage: false, mode: "extract" }), "deck-images.zip");
});

test("parseConvertPageRange parses 1-based ranges into sorted 0-based page indices", () => {
  assert.equal(parseConvertPageRange("", 10), null);
  assert.equal(parseConvertPageRange("  all  ", 10), null);
  assert.deepEqual(parseConvertPageRange("1", 10), [0]);
  assert.deepEqual(parseConvertPageRange("1-3, 5, 2-4", 10), [0, 1, 2, 3, 4]);
  assert.deepEqual(parseConvertPageRange("0", 10), []);
  assert.deepEqual(parseConvertPageRange("11", 10), []);
  assert.deepEqual(parseConvertPageRange("5-2", 10), []);
  assert.deepEqual(parseConvertPageRange("1, abc", 10), []);
});

test("moveImageItem reorders image lists safely within bounds", () => {
  const list = ["a.jpg", "b.png", "c.jpg"];
  assert.deepEqual(moveImageItem(list, 1, -1), ["b.png", "a.jpg", "c.jpg"]);
  assert.deepEqual(moveImageItem(list, 1, 1), ["a.jpg", "c.jpg", "b.png"]);
  assert.deepEqual(moveImageItem(list, 0, -1), ["a.jpg", "b.png", "c.jpg"]);
  assert.deepEqual(moveImageItem(list, 2, 1), ["a.jpg", "b.png", "c.jpg"]);
  assert.equal(marginPoints("none"), 0);
  assert.equal(marginPoints("small"), 18);
  assert.equal(marginPoints("big"), 36);
  assert.equal(initialConvertState().pdfaLevel, "2b");
});
