import type { ConvertSectionId, ConvertTab } from "./convert.ts";
import type { LayoutTab } from "./layout-ops.ts";
import type { OrganizeTab } from "./organize.ts";
import type { SecurityTab } from "./security.ts";

export type ToolTarget =
  | { modal: "organize"; tab: OrganizeTab }
  | { modal: "security"; tab: SecurityTab }
  | { modal: "convert"; tab: ConvertTab; section: ConvertSectionId }
  | { modal: "layout"; tab: LayoutTab }
  | { modal: "compare" }
  | { action: "sign" | "redact" | "draw" | "blank-page" | "new-pdf" };

export type ToolEntry = {
  id: string;
  label: string;
  detail: string;
  icon: string;
  target: ToolTarget;
};

export type ToolGroup = {
  id: string;
  title: string;
  tools: ToolEntry[];
};

export const PDF_TOOL_GROUPS: ToolGroup[] = [
  {
    id: "organize",
    title: "Organize",
    tools: [
      { id: "new-pdf", label: "New Blank PDF", detail: "Start an empty PDF in a new tab", icon: "doc", target: { action: "new-pdf" } },
      { id: "merge", label: "Merge PDFs", detail: "Combine multiple PDFs in order", icon: "doc.on.doc", target: { modal: "organize", tab: "merge" } },
      { id: "split", label: "Split PDF", detail: "Split by ranges or every N pages", icon: "rectangle.split.2x1", target: { modal: "organize", tab: "split" } },
      { id: "extract", label: "Extract Pages", detail: "Pull selected pages into a new PDF", icon: "doc.badge.plus", target: { modal: "organize", tab: "extract" } },
      { id: "organize", label: "Organize Pages", detail: "Reorder, duplicate, blank or delete pages", icon: "square.grid.2x2", target: { modal: "organize", tab: "organize" } },
      { id: "blank-page", label: "Insert Blank Page", detail: "Add an empty page after the one you're on", icon: "doc.badge.plus", target: { action: "blank-page" } },
    ],
  },
  {
    id: "optimize",
    title: "Optimize",
    tools: [
      { id: "compress", label: "Compress PDF", detail: "Shrink file size with quality presets", icon: "arrow.down.right.and.arrow.up.left", target: { modal: "security", tab: "compress" } },
      { id: "repair", label: "Repair PDF", detail: "Recover damaged PDF structure", icon: "wrench.and.screwdriver", target: { modal: "security", tab: "repair" } },
      { id: "ocr", label: "OCR PDF", detail: "Make scanned pages searchable offline", icon: "text.viewfinder", target: { modal: "security", tab: "ocr" } },
    ],
  },
  {
    id: "convert",
    title: "Convert",
    tools: [
      { id: "images-to-pdf", label: "Images to PDF", detail: "Turn images into a sized PDF", icon: "photo.on.rectangle", target: { modal: "convert", tab: "toPdf", section: "images" } },
      { id: "pdf-to-images", label: "PDF to JPG or PNG", detail: "Render pages or extract embedded images", icon: "photo.stack", target: { modal: "convert", tab: "fromPdf", section: "images" } },
      { id: "pdf-to-word", label: "PDF to Word", detail: "Export an editable .docx document", icon: "doc.richtext", target: { modal: "convert", tab: "fromPdf", section: "docx" } },
      { id: "pdf-to-excel", label: "PDF to Excel", detail: "Export detected tables to .xlsx", icon: "tablecells", target: { modal: "convert", tab: "fromPdf", section: "xlsx" } },
      { id: "pdf-to-pdfa", label: "PDF to PDF/A", detail: "Convert to archival PDF/A-2b", icon: "archivebox", target: { modal: "convert", tab: "fromPdf", section: "pdfa" } },
      { id: "pdf-to-md", label: "PDF to Markdown", detail: "Export structured Markdown or plain text", icon: "number", target: { modal: "convert", tab: "fromPdf", section: "markdown" } },
    ],
  },
  {
    id: "edit",
    title: "Edit & Layout",
    tools: [
      { id: "numbers", label: "Page Numbers", detail: "Stamp customizable page numbers", icon: "list.number", target: { modal: "layout", tab: "numbers" } },
      { id: "watermark", label: "Watermark", detail: "Add text or image watermarks", icon: "drop", target: { modal: "layout", tab: "watermark" } },
      { id: "crop", label: "Crop Pages", detail: "Trim page margins in pt or %", icon: "crop", target: { modal: "layout", tab: "crop" } },
      { id: "rotate", label: "Rotate Pages", detail: "Batch rotate all, odd, even or range", icon: "rotate.right", target: { modal: "layout", tab: "rotate" } },
      { id: "insert", label: "Images & Shapes", detail: "Draw shapes, arrows, text and images on the page", icon: "square.on.circle", target: { action: "draw" } },
    ],
  },
  {
    id: "security",
    title: "Security & Review",
    tools: [
      { id: "protect", label: "Protect PDF", detail: "Encrypt with AES-256 and set permissions", icon: "lock", target: { modal: "security", tab: "protect" } },
      { id: "unlock", label: "Unlock PDF", detail: "Remove password restrictions", icon: "lock.open", target: { modal: "security", tab: "unlock" } },
      { id: "compare", label: "Compare PDF", detail: "See visual and text changes side by side", icon: "rectangle.2.swap", target: { modal: "compare" } },
      { id: "sign", label: "Sign PDF", detail: "Draw or type movable signatures", icon: "signature", target: { action: "sign" } },
      { id: "redact", label: "Redact PDF", detail: "Permanently black out sensitive content", icon: "eye.slash", target: { action: "redact" } },
    ],
  },
];

export const HUB_COLUMN = 172;
export const HUB_WIDE = 760;

const WIDE_COLUMNS = [["organize", "optimize"], ["convert"], ["edit"], ["security"]];
const SLIM_COLUMNS = [["organize", "convert"], ["optimize", "edit", "security"]];

export function hubColumns(viewportWidth: number): ToolGroup[][] {
  const plan = viewportWidth > 0 && viewportWidth < HUB_WIDE ? SLIM_COLUMNS : WIDE_COLUMNS;
  return plan.map((ids) => ids.flatMap((id) => PDF_TOOL_GROUPS.filter((group) => group.id === id)));
}

export function hubWidth(viewportWidth: number): number {
  return hubColumns(viewportWidth).length * HUB_COLUMN + 24;
}

export function toolDetail(id: string | null): string | null {
  if (!id) return null;
  for (const group of PDF_TOOL_GROUPS) {
    const tool = group.tools.find((entry) => entry.id === id);
    if (tool) return tool.detail;
  }
  return null;
}
