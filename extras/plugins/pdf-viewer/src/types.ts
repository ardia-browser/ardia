import type { Edge } from "./dock.ts";
import type { TextLook } from "./typing.ts";
import type { Cover } from "./lift.ts";
import type { FindMatch, FindProgress, TileEvent } from "./client.ts";
import type { DrawStyle, Edges, Handle, MarkStyle, Sketch, StrokeStyle } from "./draw.ts";
import type { DropKind } from "./drops.ts";
import type { ReadPart } from "./anchor.ts";
import type { Point, Rect, Size } from "./layout.ts";
import type { Bindings } from "./shortcuts.ts";

export type Tool = "select" | "hand" | "rect" | "diamond" | "ellipse" | "arrow" | "line" | "polygon" | "ink" | "marker" | "text" | "image" | "eraser" | "highlight" | "underline" | "strikeout" | "note" | "signature" | "redact";
export type MarkupTool = "highlight" | "underline" | "strikeout" | "squiggly" | "redact";
export type Paper = "theme" | "light" | "sepia" | "dark";
export type Mode = "page" | "read";
export type ZoomMode = "auto" | "fitWidth" | "fitPage" | "custom";
export type RowSetting = 1 | 2 | 4 | 8 | "auto";
export type SidebarTab = "pages" | "outline" | "notes" | "layers" | "info";
export type Status = "idle" | "loading" | "password" | "ready" | "error";
export type Granularity = "char" | "word" | "line";
export type ErrorKind = "open" | "save" | "print" | "export" | "edit" | "ocr" | "find" | "attachment";

export type DocInfo = {
  docId: string;
  pages: Size[];
  title: string | null;
  author: string | null;
  subject: string | null;
  producer: string | null;
  encrypted: boolean;
  hasOutline: boolean;
  hasLayers: boolean;
  hasForms: boolean;
  attachments: number;
};

export type OutlineItem = { id: string; title: string; page: number | null; top: number | null; url: string | null; children: OutlineItem[] };
export type Annot = { id: string; index: number; kind: string; page: number; rects: Rect[]; color: string; contents: string; author: string | null; modified: string | null; resolved: boolean; replies: number[]; thread: Array<{ author: string | null; text: string }> };
export type Layer = { id: string; name: string; visible: boolean };
export type FieldKind = "text" | "checkbox" | "radio" | "choice" | "signature" | "button";
export type FormField = { id: string; page: number; rect: Rect; kind: FieldKind; name: string; value: string; options: string[]; readOnly: boolean; onState: string | null };
export type Attachment = { index: number; name: string; size: number; description: string | null };
export type Link = { rect: Rect; page: number | null; top: number | null; url: string | null };
export type FlowBlock = { kind: string; text: string; level: number; page: number; number?: string | null; rect?: Rect | null };
export type Crop = { path: string; whole: Size | null };
export type Selection = { page: number; rects: Rect[]; text: string; markdown: string; anchor: Point; focus: Point };
export type Stroke = { page: number; points: Array<[number, number]> };
export type Draft = { kind: "note" | "text"; page: number; at: Point; text: string; annotId: string | null; rects: Rect[]; caret?: number; anchor?: number; look?: TextLook; room?: number | null; own?: boolean };
export type ReadSelection = { text: string; parts: ReadPart[]; x: number; y: number; width: number; height: number; pressed: boolean };
export type SignatureSheet = { page: number; at: Point };
export type SavedSignature = { id: string; name: string; strokes: Array<Array<[number, number]>>; text: string | null; width: number; height: number };
export type FieldEdit = { fieldId: string; value: string };
export type Problem = { kind: ErrorKind; title: string; message: string; retry: boolean };
export type Notice = { text: string; at: number };
export type Tile = TileEvent & { at: number };
export type Thumb = { path: string | null; solid: string | null; w: number; h: number };

export type PendingOverlay =
  | { id: string; page: number; untilRev: number; kind: "highlight" | "underline" | "strikeout" | "redact"; rects: Rect[]; color: string }
  | { id: string; page: number; untilRev: number; kind: "shape"; sketch: Sketch }
  | { id: string; page: number; untilRev: number; kind: "lifted"; cover: Cover; moved: boolean; rect: Rect; style: MarkStyle | null; text: string }
  | { id: string; page: number; untilRev: number; kind: "mark"; style: MarkStyle; rect: Rect; text: string }
  | { id: string; page: number; untilRev: number; kind: "ink"; points: Array<[number, number]>; color: string; width: number; opacity: number }
  | { id: string; page: number; untilRev: number; kind: "signature"; rect: Rect; strokes: Array<Array<[number, number]>>; text: string | null; color: string; width: number };


export type MarkSource = "annot" | "image" | "redaction";

export type SelectedAnnot = {
  id: string;
  source: MarkSource;
  kind: string;
  rects: Rect[];
  path: string | null;
  page: number;
  index: number;
  rect: Rect;
  originalRect: Rect;
  mode: "idle" | "move" | "resize";
  startPoint: Point;
  strokes: Array<Array<[number, number]>>;
  text: string | null;
  color: string;
  handle: Handle | null;
  style: MarkStyle | null;
  ends: Array<[number, number]>;
};

export type PlacedMarks = { rev: number; images: Array<{ id: string; rect: Rect }>; redactions: Array<{ step: number; rects: Rect[] }> };

export type FileDrop =
  | { phase: "over"; kind: DropKind; count: number; page: number; point: Point; at: Point; slot: number }
  | { phase: "choose"; paths: string[]; at: Point; slot: number };

export type FindState = {
  open: boolean;
  query: string;
  caseSensitive: boolean;
  wholeWord: boolean;
  regex: boolean;
  searchId: number | string | null;
  matches: FindMatch[];
  active: number;
  scanned: number;
  total: number;
  done: boolean;
  focusNonce: number;
};

export type Viewport = { width: number; height: number; scale: number };
export type ScrollTarget = { top: number; left: number; nonce: number };

export type Prefs = {
  paper: Paper;
  perRow: RowSetting;
  zoomMode: ZoomMode;
  readPaper: Paper;
  readSize: number;
  color: string;
  inkColor: string;
  inkWidth: number;
  inkOpacity: number;
  fillColor: string;
  strokeStyle: StrokeStyle;
  edges: Edges;
  shortcuts: Bindings;
  sidebarOpen: boolean;
  cover: boolean;
  r2l: boolean;
  bars: "one" | "two";
  toolbarPosition: Edge;
};

export type PickerFor = "mark" | "stroke" | "fill" | "selected";

export type EditResult = {
  changed: number[];
  pages: Size[] | null;
  dirty: boolean;
  canUndo: boolean;
  canRedo: boolean;
  annotId: string | null;
  imageId: string | null;
  rect: Rect | null;
};

export type { DrawStyle, Edges, MarkStyle, Sketch, StrokeStyle };
export type { FindMatch, FindProgress, Point, Rect, Size, TileEvent };
