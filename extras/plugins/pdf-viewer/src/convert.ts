export type ConvertTab = "fromPdf" | "toPdf";
export type ConvertSectionId = "images" | "docx" | "xlsx" | "pdfa" | "markdown" | "text";
export type PdfImageFormat = "jpg" | "png";
export type PdfImageMode = "pages" | "extract";
export type PdfALevel = "2b";
export type ImageToPdfPageSize = "fit" | "letter" | "a4";
export type ImageToPdfMargin = "none" | "small" | "big";

export type ConvertFormatSpec = {
  id: string;
  label: string;
  extension: string;
  multiExtension?: string;
  direction: ConvertTab;
  icon: string;
  description: string;
};

export type ConvertPdfAResult = {
  path: string;
  bytes: number;
  level: string;
  conformant: boolean;
  warnings: string[];
};

export type ConvertDocumentResult = {
  path: string;
  bytes: number;
  format: string;
  report?: {
    pageCount?: number;
    words?: number;
    tableCount?: number;
    blockCount?: number;
  };
};

export type ConvertImagesResult = {
  path: string;
  bytes: number;
  count: number;
  format: string;
};

export type ConvertModalState = {
  tab: ConvertTab;
  section: ConvertSectionId;
  imageFormat: PdfImageFormat;
  imageDpi: number;
  imageQuality: number;
  imageMode: PdfImageMode;
  pageRange: string;
  pdfaLevel: PdfALevel;
  imagePaths: string[];
  pageSize: ImageToPdfPageSize;
  landscape: boolean;
  margin: ImageToPdfMargin;
};

export const CONVERT_IMAGE_DPIS: readonly number[] = [72, 150, 300];
export const CONVERT_QUALITY_PRESETS: ReadonlyArray<{ label: string; value: number }> = [
  { label: "Small (70%)", value: 70 },
  { label: "Balanced (85%)", value: 85 },
  { label: "High (95%)", value: 95 },
];
export const CONVERT_PDFA_LEVELS: ReadonlyArray<{ id: PdfALevel; label: string }> = [
  { id: "2b", label: "PDF/A-2b" },
];
export const IMAGE_TO_PDF_SIZES: ReadonlyArray<{ id: ImageToPdfPageSize; label: string }> = [
  { id: "fit", label: "Fit" },
  { id: "letter", label: "Letter" },
  { id: "a4", label: "A4" },
];
export const IMAGE_TO_PDF_MARGINS: ReadonlyArray<{ id: ImageToPdfMargin; label: string; pt: number }> = [
  { id: "none", label: "None", pt: 0 },
  { id: "small", label: "Small", pt: 18 },
  { id: "big", label: "Big", pt: 36 },
];

const KNOWN_EXTENSIONS = /\.(?:pdf|jpe?g|png|webp|docx|xlsx|md|markdown|txt|json|zip)$/i;

export function initialConvertState(): ConvertModalState {
  return {
    tab: "fromPdf",
    section: "images",
    imageFormat: "jpg",
    imageDpi: 150,
    imageQuality: 85,
    imageMode: "pages",
    pageRange: "",
    pdfaLevel: "2b",
    imagePaths: [],
    pageSize: "fit",
    landscape: false,
    margin: "none",
  };
}

export function supportedConvertFormats(): ConvertFormatSpec[] {
  return [
    { id: "jpg", label: "JPG Images", extension: "jpg", multiExtension: "zip", direction: "fromPdf", icon: "photo", description: "Render pages or extract embedded JPEG images" },
    { id: "png", label: "PNG Images", extension: "png", multiExtension: "zip", direction: "fromPdf", icon: "photo", description: "Render pages or extract lossless PNG images" },
    { id: "docx", label: "Word (.docx)", extension: "docx", direction: "fromPdf", icon: "doc.text", description: "Flowing document with headings, lists, tables and figures" },
    { id: "xlsx", label: "Excel (.xlsx)", extension: "xlsx", direction: "fromPdf", icon: "doc.on.doc", description: "Extract tables as formatted worksheets" },
    { id: "pdfa", label: "PDF/A-2b", extension: "pdf", direction: "fromPdf", icon: "checkmark.seal.fill", description: "Archival PDF/A-2b with sRGB output intent and XMP metadata" },
    { id: "markdown", label: "Markdown (.md)", extension: "md", direction: "fromPdf", icon: "doc.text", description: "CommonMark with GFM tables and footnotes" },
    { id: "text", label: "Plain Text (.txt)", extension: "txt", direction: "fromPdf", icon: "doc.plaintext", description: "Reading-order plain text" },
    { id: "json", label: "JSON (.json)", extension: "json", direction: "fromPdf", icon: "chevron.left.forwardslash.chevron.right", description: "Structured blocks and tables as JSON" },
    { id: "images-to-pdf", label: "Images to PDF", extension: "pdf", direction: "toPdf", icon: "photo", description: "Combine JPG and PNG images into a PDF" },
  ];
}

export function stripExportExtension(name: string): string {
  const leaf = name.trim().split(/[\\/]/).pop() ?? "";
  if (!leaf) return "";
  const stripped = leaf.replace(KNOWN_EXTENSIONS, "");
  return stripped.trim();
}

export function suggestedExportName(
  docName: string,
  format: string,
  options?: { multiPage?: boolean; mode?: PdfImageMode },
): string {
  const normalized = format.trim().toLowerCase().replace(/^\./, "");
  const fallbackStem = normalized === "images-to-pdf" ? "Images" : "Document";
  const stem = stripExportExtension(docName) || fallbackStem;
  const multi = options?.multiPage === true || options?.mode === "extract";
  switch (normalized) {
    case "jpg":
    case "jpeg":
      return multi ? `${stem}-images.zip` : `${stem}.jpg`;
    case "png":
      return multi ? `${stem}-images.zip` : `${stem}.png`;
    case "webp":
      return multi ? `${stem}-images.zip` : `${stem}.webp`;
    case "docx":
    case "word":
      return `${stem}.docx`;
    case "xlsx":
    case "excel":
      return `${stem}.xlsx`;
    case "pdfa":
    case "pdf/a":
    case "pdfa-2b":
      return `${stem}-pdfa.pdf`;
    case "markdown":
    case "md":
      return `${stem}.md`;
    case "text":
    case "txt":
      return `${stem}.txt`;
    case "json":
      return `${stem}.json`;
    case "pdf":
    case "images-to-pdf":
      return `${stem}.pdf`;
    default: {
      const safe = normalized.replace(/[^a-z0-9]+/g, "") || "out";
      return `${stem}.${safe}`;
    }
  }
}

export function parseConvertPageRange(input: string, pageCount: number): number[] | null {
  const trimmed = input.trim();
  if (!trimmed || trimmed.toLowerCase() === "all") return null;
  if (pageCount <= 0) return [];
  const chosen = new Set<number>();
  for (const part of trimmed.split(",")) {
    const token = part.trim();
    if (!token) return [];
    const rangeMatch = /^(\d+)\s*-\s*(\d+)$/.exec(token);
    if (rangeMatch) {
      const start = Number(rangeMatch[1]);
      const end = Number(rangeMatch[2]);
      if (start < 1 || end < start || end > pageCount) return [];
      for (let page = start; page <= end; page++) chosen.add(page - 1);
      continue;
    }
    if (!/^\d+$/.test(token)) return [];
    const page = Number(token);
    if (page < 1 || page > pageCount) return [];
    chosen.add(page - 1);
  }
  return [...chosen].sort((a, b) => a - b);
}

export function moveImageItem(paths: readonly string[], index: number, delta: -1 | 1): string[] {
  const target = index + delta;
  if (index < 0 || index >= paths.length || target < 0 || target >= paths.length) {
    return [...paths];
  }
  const next = [...paths];
  const [item] = next.splice(index, 1);
  next.splice(target, 0, item);
  return next;
}

export function marginPoints(margin: ImageToPdfMargin): number {
  const found = IMAGE_TO_PDF_MARGINS.find((entry) => entry.id === margin);
  return found ? found.pt : 0;
}
