import type { PageSize } from "./blank.ts";
import type { CompressLevel } from "./security.ts";
import type { PageNumberPosition, WatermarkPosition } from "./layout-ops.ts";

export const METHODS = [
  "ping", "open", "close", "renderTiles", "dropTiles", "renderThumbnail", "renderRegion", "textPage", "selectText", "find", "cancelFind", "outline", "links", "annots", "annotStyle", "glyphs",
  "layers", "setLayer", "attachments", "saveAttachment", "forms", "flow", "edit", "undo", "redo", "save", "ocrPage", "export", "mergePdfs", "splitPdf", "extractPages", "organizePages",
  "compressPdf", "estimateCompression", "repairPdf", "ocrDocument", "protectPdf", "unlockPdf", "imagesToPdf", "pdfToImages", "convertPdfA", "exportDocument", "addPageNumbers",
  "addWatermark", "cropPages", "insertImage", "placed", "dropRedaction", "insertPdf", "newPdf", "comparePdfs",
] as const;
export const EDITS = [
  "highlight", "underline", "strikeout", "squiggly", "note", "freetext", "ink", "shape", "redact", "signature", "setField", "rotatePages", "deletePages", "reorderPages", "insertBlank",
  "moveAnnot", "restyle", "resolve", "deleteAnnots", "deleteAnnot", "moveImage", "deleteImage",
] as const;
export const LOOKS = ["paper", "without", "text"] as const;
export const SHAPES = ["rect", "circle", "polygon", "arrow", "line"] as const;

const all = <T extends string>(values: Record<T, true>): T[] => Object.keys(values) as T[];

export const OPTIONS = {
  "splitPdf.mode": all<"ranges" | "every" | "all">({ ranges: true, every: true, all: true }),
  "mergePdfs.outlineMode": all<"keep" | "files" | "none">({ keep: true, files: true, none: true }),
  "compressPdf.level": all<CompressLevel>({ low: true, recommended: true, extreme: true }),
  "imagesToPdf.pageSize": all<"fit" | "letter" | "a4">({ fit: true, letter: true, a4: true }),
  "newPdf.pageSize": all<PageSize>({ letter: true, a4: true }),
  "pdfToImages.format": all<"jpg" | "png">({ jpg: true, png: true }),
  "pdfToImages.mode": all<"pages" | "extract">({ pages: true, extract: true }),
  "exportDocument.format": all<"docx" | "xlsx" | "markdown" | "text">({ docx: true, xlsx: true, markdown: true, text: true }),
  "convertPdfA.level": all<"2b">({ "2b": true }),
  "addPageNumbers.position": all<PageNumberPosition>({ "top-left": true, "top-center": true, "top-right": true, "bottom-left": true, "bottom-center": true, "bottom-right": true }),
  "addWatermark.position": all<WatermarkPosition>({ center: true, tile: true, "top-left": true, "top-right": true, "bottom-left": true, "bottom-right": true }),
  "cropPages.unit": all<"pt" | "percent">({ pt: true, percent: true }),
  "selectText.granularity": all<"char" | "word" | "line">({ char: true, word: true, line: true }),
  "renderThumbnail.theme": all<"light" | "sepia" | "dark">({ light: true, sepia: true, dark: true }),
};

export type Method = (typeof METHODS)[number];
export type Edit = (typeof EDITS)[number];
export type Skills = { methods: ReadonlySet<string>; edits: ReadonlySet<string>; shapes: ReadonlySet<string>; looks: ReadonlySet<string> };

const FIRST_LACKS = {
  methods: ["dropTiles", "renderRegion", "annotStyle", "glyphs", "estimateCompression", "placed", "dropRedaction", "insertPdf", "newPdf"],
  edits: ["restyle", "resolve", "deleteAnnots", "moveImage", "deleteImage"],
  shapes: ["polygon"],
};

const without = (values: readonly string[], lacks: readonly string[]): ReadonlySet<string> => new Set(values.filter((value) => !lacks.includes(value)));

export const EVERY_SKILL: Skills = { methods: new Set(METHODS), edits: new Set(EDITS), shapes: new Set(SHAPES), looks: new Set(LOOKS) };
export const FIRST_SKILLS: Skills = { methods: without(METHODS, FIRST_LACKS.methods), edits: without(EDITS, FIRST_LACKS.edits), shapes: without(SHAPES, FIRST_LACKS.shapes), looks: new Set() };

export function skillsOf(ping: unknown): Skills {
  if (typeof ping !== "object" || ping === null) return EVERY_SKILL;
  const { accepts } = ping as { accepts?: Record<string, unknown> };
  if (typeof accepts !== "object" || accepts === null) return FIRST_SKILLS;
  const named = (key: keyof Skills): ReadonlySet<string> => new Set(Array.isArray(accepts[key]) ? (accepts[key] as unknown[]).filter((name): name is string => typeof name === "string") : []);
  return { methods: named("methods"), edits: named("edits"), shapes: named("shapes"), looks: named("looks") };
}

export const drawsWithout = (skills: Skills): boolean => skills.looks.has("without") && skills.methods.has("renderRegion");
export const keepsText = (skills: Skills): boolean => skills.looks.has("text") && keepsStyle(skills);
export const keepsStyle = (skills: Skills): boolean => skills.edits.has("restyle") && skills.methods.has("annotStyle");
