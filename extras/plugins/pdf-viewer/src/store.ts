import { ERROR_UNKNOWN_METHOD, RpcError, isPasswordError, messageOf } from "./client.ts";
import type { DownloadWatch } from "./download.ts";
import { linkTarget } from "./links.ts";
import { readInk, pageOn } from "./look.ts";
import { addMatches, firstMatchFrom } from "./matches.ts";
import { READ_CLEARANCE, READ_FOOT, READ_INSET, READ_PROBE, READ_TOP, estimatePage, firstLeafTop, readColumn } from "./read.ts";
import { caretAt, rangeRects, rangeText } from "./select.ts";
import { LINE, TEXT_PAD, boxOfText, caretNear, guessedSize, keptRoom, resizedText, roomAt, startAt, typeStroke } from "./typing.ts";
import type { TextBox } from "./typing.ts";
import { FIRST_LETTERS, learnGlyphs, strangers, undrawable } from "./glyphs.ts";
import { Lifts, liftArea } from "./lift.ts";
import { FRAME_MS, LONGEST_STEP, SLIDE_RESPONSE, ZOOM_RESPONSE, dips, nearStart, rests, springAt, step, toward } from "./glide.ts";
import type { Spring } from "./glide.ts";
import { Trail } from "./trail.ts";
import type { Place, Reason } from "./trail.ts";
import type { Cover, Lifted, Picture } from "./lift.ts";
import type { Stroke as KeyStroke, Typed } from "./typing.ts";
import { RUNWAY, advanceRun, exactRun, runBottom, runPageAt, startRun, unmeasured } from "./read-run.ts";
import { REACH_SIDE, hitText, layoutPage, markRects, partOf, rangeAt, readReach, spanOf } from "./read-text.ts";
import type { Grain, Hit, PageText, ReadPick } from "./read-text.ts";
import type { Run, RunPages } from "./read-run.ts";
import { TileMap, groupByPage, trimOldest } from "./tiles.ts";
import type { FindProgress, TileEvent } from "./client.ts";
import { documentKey, fileNameOf, fileUrlOf, localPathOf, pageFragment } from "./detect.ts";
import {
  DEFAULT_ARRANGE,
  GAP,
  MAX_ZOOM,
  MIN_ZOOM,
  anchorScroll,
  autoPerRow,
  clampScroll,
  clampZoom,
  computeLayout,
  fitPageZoom,
  fitWidthZoom,
  isGrid,
  maxWidth,
  pageAt,
  pageRect,
  planTiles,
  previewJob,
  range,
  rectToView,
  revealScroll,
  stepZoom,
  toPage,
  toView,
  windowBase,
} from "./layout.ts";
import type { Arrange, Layout, Plan, TileJob } from "./layout.ts";
import { dragKind, insertionAt, sortDrops } from "./drops.ts";
import { afterPress, drawsHeldFor } from "./press.ts";
import { leavesOf, lineAt, orderPage, rectsUnderRead, washesOn, wordsUnder } from "./anchor.ts";
import type { Leaf, ReadWash, TextPage } from "./anchor.ts";
import { LEAST_SHAPE, clampPoint, constrained, dashOf, extentOf, handleAt, handlesFor, innerRect, isShapeTool, isStraight, mapped, resizedRect, wireOutline, wireShape } from "./draw.ts";
import { GAP_INTENT_MS } from "./gaps.ts";
import { BAR } from "./ui/tokens.ts";
import { BarDock } from "./dock.ts";
import type { Edge } from "./dock.ts";
import type { DrawStyle, Edges, MarkStyle, Sketch, StrokeStyle } from "./draw.ts";
import { EVERY_SKILL, drawsWithout, keepsStyle, keepsText, skillsOf } from "./skills.ts";
import type { Edit, Skills } from "./skills.ts";
import { centeredRect, containedRect, lookKey, markOp, opsFor, sketchLook } from "./wire.ts";
import type { Op } from "./wire.ts";
import { mergeBindings, rebind, restore } from "./shortcuts.ts";
import type { Bindings } from "./shortcuts.ts";
import { annotsAt, canHoldNote, canMove, canResize, grabsAtOnce, hasNote, hitOf, inside, isDrawn, isPin, isTextMark, meet, overlaps, shiftedId, unionRect, withoutAnnots } from "./marks.ts";
import { markerRect, noteBoard, spreadMarkers } from "./notes.ts";
import type { NoteBoard } from "./notes.ts";
import { follow, inverseOrder, orderAfterDelete, orderAfterInsert } from "./pages.ts";
import type { PageOrder } from "./pages.ts";
import { engineTheme, parseAnnots, parseAttachments, parseBodySize, parseEdit, parseFields, parseFindMatches, parseFlow, parseInfo, parseLayers, parseLinks, parseMarkStyle, parseOutline, parsePlaced, parseSelection, parseTextPage, parseThumb, sameTheme } from "./parse.ts";
import type { Annot, Attachment, Crop, DocInfo, Draft, EditResult, FieldEdit, FileDrop, FindState, FlowBlock, FormField, Granularity, Layer, Link, MarkupTool, Mode, Notice, OutlineItem, Paper, PendingOverlay, PickerFor, PlacedMarks, Point, Prefs, Problem, ReadSelection, Rect, RowSetting, SavedSignature, ScrollTarget, SelectedAnnot, Selection, SidebarTab, SignatureSheet, Size, Status, Stroke, Thumb, Tile, Tool, Viewport, ZoomMode } from "./types.ts";

export type Engine = {
  request<T = unknown>(method: string, params?: Record<string, unknown>, options?: { timeoutMs?: number }): Promise<T>;
  onTile(listener: (event: TileEvent) => void): () => void;
  onFind(listener: (event: FindProgress) => void): () => void;
  onRestart(listener: () => void): () => void;
};

export type Services = {
  engine: Engine;
  download(url: string, path: string, watch: DownloadWatch): Promise<void>;
  stagingPath(name: string): Promise<string>;
  remove(path: string): Promise<unknown>;
  readPref(key: string): Promise<unknown>;
  writePref(key: string, value: unknown): Promise<unknown>;
  copy(text: string): Promise<unknown>;
  chooseSavePath(name: string, extensions: string[]): Promise<string | null>;
  print(path: string): Promise<unknown>;
  openUrl(url: string): Promise<unknown>;
  searchBeside(tabId: string, query: string): Promise<unknown>;
  drawsText?: boolean;
  defer(run: () => void, ms: number): unknown;
  cancel(handle: unknown): void;
  now(): number;
  isDark?: () => boolean;
  themeInk?: () => string | null;
  themePane?: () => string | null;
  isMac?: () => boolean;
  stillness?: () => boolean;
  blank?: { owns: (path: string) => boolean; prepare: (path: string) => Promise<void> };
  moveTab?: (tabId: string, url: string) => Promise<unknown>;
  onThemeChange?: (listener: (dark: boolean) => void) => void;
};

export const DEFAULT_PREFS: Prefs = {
  paper: "theme",
  perRow: 1,
  zoomMode: "auto",
  readPaper: "theme",
  readSize: 17,
  color: "#ffd400",
  inkColor: "#1e1e1e",
  inkWidth: 2,
  inkOpacity: 1,
  fillColor: "",
  strokeStyle: "solid",
  edges: "round",
  shortcuts: {},
  sidebarOpen: false,
  cover: false,
  r2l: false,
  bars: "one",
  toolbarPosition: "top",
};

export const HIGHLIGHT_COLORS = ["#ffd400", "#5fd068", "#4cc2ff", "#ff6fb5", "#b28dff", "#ff8a3d"];
export const READ_SIZES = [14, 15, 16, 17, 19, 21, 24];
export const TILE_CACHE = 480;
export const TILE_CACHE_BYTES = 160 * 1024 * 1024;
export const THUMB_CACHE = 240;
export const THUMB_WORKERS = 6;
export const LINK_CACHE = 256;
export const TEXT_CACHE = 48;
export const SCROLL_CELL = 192;
export const READ_WHOLE = 64;
export const READ_CHUNK = 16;
export const READ_CHUNKS = 8;
const LOOSE_BATCH = 24;
const MEASURE_AT_ONCE = 2;
const MEASURE_WHOLE = 8;
const SHIFT_MS = 250;
const THUMB_PAINT_MS = 32;
const LINK_PARTS = 6;
const PICK_EDGE = 28;
const PICK_STEP = 26;
const CROP_CACHE = 96;
export const TILE_BATCH = 160;
export const THUMB_WIDTH = 296;
export const FIND_DEBOUNCE = 180;
export const PLAN_THROTTLE = 24;
export const SWAP_HOLD_MS = 90;
const LEAD_MS = 320;
const MOST_BESIDE = 24;
const THEME_HOLD_MS = 34;
export const SIGNATURE_WIDTH = 160;
export const NOTICE_MS = 2400;
const NEAR_PAGES = 2;
const FOLLOW_CELL = 64;
const SIZE_WAIT_MS = 160;
const SIZE_TRIES = 12;
const MARKER = { width: 14, opacity: 0.4 };
const COPY_STEP = 12;
const READ_CELL = 240;
const READ_MARGIN = 560;
const TEXT_REST_MS = 220;
const WHOLE_PAGE_PX = 1800;
export const TOP_INSET = 60;
export const PINCH_IDLE_MS = 130;
export const PINCH_PREVIEW_MS = 140;
export const SIDEBAR_COVER = 280;
const LEAST_BESIDE = 300;
export const NUDGE_MS = 350;
const PIN = 20;
const LINE_COLOR = "#e5484d";
const SIGNATURE_SIZE = 28;
const SIGNATURE_INK = "#1c1c24";
const SAME_PRESS_MS = 60;

type HistoryStep = { order: PageOrder | null; calls: number };

const LOOKS_KEPT = 4000;
const ERASER_STEP = 4;

const KEEPS_TEXT = new Set(["highlight", "underline", "strikeout", "squiggly", "note", "ink", "shape", "signature", "moveAnnot", "deleteAnnot", "deleteAnnots", "restyle", "resolve", "moveImage", "deleteImage"]);
const WIDE_PAGE = 0.5;
const EDITOR_WIDTH = 316;
const EDITOR_HEIGHT = 196;
const CHOICE_EDITOR_HEIGHT = 264;

export function emptyFind(): FindState {
  return { open: false, query: "", caseSensitive: false, wholeWord: false, regex: false, searchId: null, matches: [], active: -1, scanned: 0, total: 0, done: true, focusNonce: 0 };
}

export function hashText(value: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < value.length; i++) {
    hash ^= value.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash.toString(16).padStart(8, "0");
}

function keyRev(key: string): number | null {
  const match = /^\d+\.(\d+):/.exec(key);
  return match ? Number(match[1]) : null;
}

function distance(a: Point, b: Point): number {
  return Math.hypot(a.x - b.x, a.y - b.y);
}

function normalizedRect(a: Point, b: Point): Rect {
  return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) };
}

function lastWhere<T>(items: readonly T[], test: (item: T) => boolean): T | null {
  for (let i = items.length - 1; i >= 0; i--) if (test(items[i])) return items[i];
  return null;
}

function parseAnnotIndex(id: string | null): number | null {
  if (!id) return null;
  const parts = id.split(":");
  const raw = parts.length > 1 ? parts[1] : parts[0];
  const parsed = Number(raw);
  return Number.isInteger(parsed) && parsed >= 0 ? parsed : null;
}

type Gesture = { zoom: number; page: number; point: Point; at: Point; arrange: Arrange; scaleQ: number; live?: { id: number; scale: number; from: number }; glide?: ZoomGlide };
type ZoomGlide = { zoom: Spring; x: Spring; y: Spring; side: Spring; goal: { zoom: number; zoomMode: ZoomMode; scroll: Point; page: number } };
type Slide = { x: Spring; y: Spring; goal: Point; page: number };
type Shown = { list: Annot[]; washed: Set<string> };

export type LiveZoom = { gesture: number; scale: number; localX: number; localY: number; phase: string };

export type CompressLevel = "low" | "recommended" | "extreme";
export type Estimate = { state: "working" | "failed" } | { state: "ready"; before: number; after: number };
export type StylePatch = Partial<DrawStyle> & { fontSize?: number };

export type PointerInput = { page: number; point: Point; clickCount: number; shift: boolean; pressed: boolean; alt?: boolean };

export class DocumentStore {
  readonly tabId: string;
  readonly registry: Registry;
  url = "";
  name = "Document.pdf";
  path: string | null = null;
  sourcePath: string | null = null;
  covered = false;
  private overSidebar = false;
  unsaved = false;
  gap: string | null = null;
  private nextGap: string | null = null;
  private gapTimer: unknown = null;
  savePath: string | null = null;
  status: Status = "idle";
  problem: Problem | null = null;
  passwordWrong = false;
  info: DocInfo | null = null;
  sizes: Size[] = [];
  docId: string | null = null;
  viewport: Viewport = { width: 0, height: 0, scale: 2 };
  inset = TOP_INSET;
  readonly dock: BarDock;
  private easing: unknown = null;
  scroll: Point = { x: 0, y: 0 };
  scrollBase = 0;
  target: ScrollTarget = { top: 0, left: 0, nonce: 0 };
  zoom = 1;
  zoomMode: ZoomMode;
  perRow: RowSetting;
  cover: boolean;
  r2l: boolean;
  page = 0;
  paper: Paper;
  readonly tiles = new TileMap();
  thumbs = new Map<number, Thumb>();
  plan: Plan | null = null;
  sidebarOpen: boolean;
  sidebarTab: SidebarTab = "pages";
  tool: Tool = "select";
  color: string;
  inkColor: string;
  inkWidth: number;
  inkOpacity: number;
  textSize = 12;
  stroke: Stroke | null = null;
  drag: { page: number; from: Point; to: Point } | null = null;
  selection: Selection | null = null;
  pendingOverlays: PendingOverlay[] = [];
  selectedAnnot: SelectedAnnot | null = null;
  find: FindState = emptyFind();
  outline: OutlineItem[] | null = null;
  outlineLoading = false;
  annots: Annot[] = [];
  layers: Layer[] = [];
  fields: FormField[] = [];
  attachments: Attachment[] = [];
  links = new Map<number, Link[]>();
  flow: FlowBlock[] | null = null;
  flowLoading = false;
  mode: Mode = "page";
  readRun: Run = startRun(0);
  readFirstOrder = 0;
  readTarget = { top: 0, nonce: 0 };
  zoomAnswer = { gesture: 0, scale: 1 };
  readPaper: Paper;
  readSize: number;
  dirty = false;
  canUndo = false;
  canRedo = false;
  busy: string | null = null;
  draft: Draft | null = null;
  signatureSheet: SignatureSheet | null = null;
  fieldEdit: FieldEdit | null = null;
  notice: Notice | null = null;
  focusedNote: string | null = null;
  hoveredNote: string | null = null;
  drop: FileDrop | null = null;
  placed = new Map<number, PlacedMarks>();
  fillColor: string;
  strokeStyle: StrokeStyle;
  edges: Edges;
  toolLocked = false;
  sketching = false;
  drawing: (Sketch & { page: number }) | null = null;
  imageGhost: { path: string; page: number; at: Point; from: Point | null } | null = null;
  erasing: { page: number; indexes: Set<number>; images: Set<string>; at?: Point } | null = null;
  panning = false;
  readSelection: ReadSelection | null = null;
  readSelectNonce = 0;
  readClearNonce = 0;
  readTop = 0;
  asks = 0;
  private sizeHandle: unknown = null;
  private readAim: number | null = null;
  private topsCache: { texts: NonNullable<DocumentStore["pageTexts"]>; tops: number[] } | null = null;
  private drawnReadTop = 0;
  private drawnScroll: Point = { x: 0, y: 0 };
  private selectLocal: { page: number; from: Point; to: Point; start: number; end: number } | null = null;
  private textHandle: unknown = null;
  private freshWashes: Array<{ parts: ReadSelection["parts"]; color: string }> = [];
  private pick: ReadPick | null = null;
  private picking = false;
  private pickPoint: { x: number; view: number } | null = null;
  private pickTimer: unknown = null;
  private pageTexts: { flow: FlowBlock[]; fit: string; title: string; pages: Map<number, PageText> } | null = null;
  flowBody = 10;
  crops = new Map<string, Crop | null>();
  private cropsInFlight = new Set<string>();
  private wholePages = false;
  private readFrom = 0;
  private readonly chunks = new Map<number, FlowBlock[]>();
  private readonly chunksLoading = new Set<number>();
  private flowTicket = 0;
  private flowPages: { flow: FlowBlock[]; pages: Map<number, FlowBlock[]> } | null = null;
  private lineCache: { leaves: Leaf[]; pages: Map<number, Leaf[]>; lines: Map<number, Map<FlowBlock, Leaf[]>> } | null = null;
  private readHeights = new Map<number, number>();
  private readGuesses = new Map<number, number>();
  private readFit = "";
  private readShift: { delta: number; until: number } | null = null;
  estimates = new Map<CompressLevel, Estimate>();
  initialPage: number | null = null;
  version = 0;
  private password: string | null = null;
  private retrySave: { path: string; copy: boolean } | null = null;
  received = 0;
  hoveredLink = false;
  readLink: Link | null = null;
  private staged: string | null = null;
  private loadToken = 0;
  private revs = new Map<number, number>();
  private held = new Map<number, number>();
  private swaps = new Map<number, { rev: number; handle: unknown }>();
  private sentSignature = "";
  private planHandle: unknown = null;
  private flushHandle: unknown = null;
  private findHandle: unknown = null;
  private noticeHandle: unknown = null;
  private searchCounter = 0;
  private tileGeneration = 0;
  private tilesAsked = 0;
  private tilesAwaited = new Set<string>();
  private thumbsInFlight = new Set<number>();
  private thumbsWanted = new Set<number>();
  private thumbRound = false;
  private thumbWorkers = 0;
  private thumbsDone: Promise<void> = Promise.resolve();
  private thumbPaint: unknown = null;
  private looseThumbs: string[] = [];
  private speed = 0;
  private repainted = -1;
  private scrolledAt = 0;
  private removing: Promise<unknown> = Promise.resolve();
  private removesFiles = false;
  private annotPages: { annots: Annot[]; pages: Map<number, Annot[]> } | null = null;
  private fieldPages: { fields: FormField[]; pages: Map<number, FormField[]> } | null = null;
  private drawnAt = "";
  private thumbsStale = new Set<number>();
  private linksInFlight = new Map<number, Promise<void>>();
  private selectRunning: Promise<void> | null = null;
  private selectQueued: { page: number; from: Point; to: Point; granularity: Granularity } | null = null;
  private baseRev = 0;
  private sizesStamp = 0;
  private overlaySeq = 0;
  private gesture: Gesture | null = null;
  private gestureFrame: unknown = null;
  private slide: Slide | null = null;
  private glideFrame: unknown = null;
  private glidedAt = 0;
  readonly trail = new Trail();
  private gestureIdle: unknown = null;
  private gesturePreviewAt = 0;
  skills: Skills = EVERY_SKILL;
  private styleBefore: MarkStyle | null = null;
  corners: { page: number; points: Array<[number, number]>; at: Point } | null = null;
  readonly lifts = new Lifts({
    draw: (mark, rev, scale) => this.drawLift(mark, rev, scale),
    defer: (run, ms) => this.services.defer(run, ms),
    drop: (paths) => this.looseThumbs.push(...paths),
    changed: () => this.changed(),
  });
  private hold: Cover | null = null;
  private draftHold: Cover | null = null;
  private grabbed: SelectedAnnot | null = null;
  pinDrag: { id: string; page: number; at: Point } | null = null;
  private copying = false;
  private failures = 0;
  picker: { subject: PickerFor; hex: string | null } | null = null;
  private undoOrders: HistoryStep[] = [];
  private redoOrders: HistoryStep[] = [];
  private readonly looks = new Map<string, MarkStyle>();
  private readonly madeLooks = new Map<string, MarkStyle>();
  private readonly asked = new Set<string>();
  private readonly glyphsAsked = new Set<string>();
  private readonly renamed = new Map<string, string>();
  private waiting = 0;
  private readonly naturalSizes = new Map<string, Size>();
  private turn: Promise<unknown> = Promise.resolve();
  private annotTicket = 0;
  private flowStale = false;
  private imagePaths = new Map<string, string>();
  private texts = new Map<number, TextPage>();
  private textsLoading = new Set<number>();
  private textStamp = 0;
  private shownCache: { annots: Annot[]; pages: Map<number, Shown> } | null = null;
  private leafCache: { flow: FlowBlock[]; leaves: Leaf[] } | null = null;
  private washCache: { annots: Annot[]; stamp: number; leaves: Leaf[]; washes: Map<number, ReadWash[]>; first: number; end: number } | null = null;
  private pan: { x: number; y: number; scroll: Point; moved: boolean } | null = null;
  private nudgeHandle: unknown = null;
  private lastNote: string | null = null;
  private draftedAt = Number.NEGATIVE_INFINITY;
  private editStamp = 0;
  private suppressCanvasUntil = 0;
  private suppressedAt = 0;
  private canvasPressAt = Number.NEGATIVE_INFINITY;
  private zoomLockUntil = 0;
  private signatureVisuals = new Map<string, { strokes: Array<Array<[number, number]>>; text: string | null; color: string }>();
  private press: { page: number; at: Point; moved: boolean; link: Link | null; clickCount: number; last?: Point } | null = null;
  private cachedLayout: { signature: string; layout: Layout } | null = null;
  private readonly views = new Map<string, (version: number) => void>();

  constructor(tabId: string, registry: Registry) {
    this.tabId = tabId;
    this.registry = registry;
    const prefs = registry.prefs;
    this.zoomMode = prefs.zoomMode;
    this.perRow = prefs.perRow;
    this.cover = prefs.cover;
    this.r2l = prefs.r2l;
    this.dock = new BarDock(prefs.toolbarPosition);
    this.makeRoom(true);
    this.paper = prefs.paper;
    this.sidebarOpen = prefs.sidebarOpen;
    this.color = prefs.color;
    this.inkColor = prefs.inkColor;
    this.inkWidth = prefs.inkWidth;
    this.inkOpacity = prefs.inkOpacity;
    this.fillColor = prefs.fillColor;
    this.strokeStyle = prefs.strokeStyle;
    this.edges = prefs.edges;
    this.readPaper = prefs.readPaper;
    this.readSize = prefs.readSize;
  }

  private get services(): Services {
    return this.registry.services;
  }

  get pageColor(): string | null {
    return this.paper === "theme" && this.skills.looks.has("paper") ? pageOn(this.registry.pane, this.themeDark) : null;
  }

  get themeDark(): boolean {
    return this.registry.themeDark;
  }

  onHostThemeChanged(): void {
    if (this.paper === "theme") {
      this.holdPixels(null);
      this.baseRev++;
      for (const page of this.sizes.map((_, index) => index)) this.thumbsStale.add(page);
      this.sentSignature = "";
      this.repaint();
    }
    this.changed();
  }

  private repaint(): void {
    this.repainted = this.baseRev;
    if (this.planHandle !== null) this.services.cancel(this.planHandle);
    this.planHandle = null;
    void this.runPlan();
  }

  bind(viewKey: string, listener: (version: number) => void): () => void {
    this.views.set(viewKey, listener);
    this.awaitSize();
    return () => {
      if (this.views.get(viewKey) === listener) this.views.delete(viewKey);
    };
  }

  private awaitSize(tries = 0): void {
    if (tries >= SIZE_TRIES || this.sizeHandle !== null) return;
    this.sizeHandle = this.services.defer(() => {
      this.sizeHandle = null;
      if (this.viewport.width > 0 || !this.views.size) return;
      if (this.status === "ready") {
        this.asks++;
        this.changed();
      }
      if (this.status === "ready") this.awaitSize(tries + 1);
    }, SIZE_WAIT_MS);
  }

  viewCount(): number {
    return this.views.size;
  }

  changed(): void {
    this.keepGrip();
    this.version++;
    this.drawnAt = this.scrollCell();
    this.drawnReadTop = this.readTop;
    this.drawnScroll = this.scroll;
    if (this.flushHandle === null) this.flushHandle = this.services.defer(() => this.draw(), 0);
  }

  private shownAt = Number.NEGATIVE_INFINITY;

  private draw(): void {
    this.flushHandle = null;
    const held = drawsHeldFor(this.isGliding() ? Number.NEGATIVE_INFINITY : this.shownAt);
    if (held > 0) {
      const waits = this.services.defer(() => {
        forget();
        this.draw();
      }, held);
      this.flushHandle = waits;
      const forget = afterPress(() => {
        if (this.flushHandle !== waits) return;
        this.services.cancel(waits);
        this.draw();
      });
      return;
    }
    this.shownAt = Date.now();
    for (const listener of [...this.views.values()]) listener(this.version);
  }

  blockCanvasPointer(ms = 380): void {
    this.suppressedAt = this.services.now();
    this.suppressCanvasUntil = Math.max(this.suppressCanvasUntil, this.suppressedAt + ms);
  }

  notes(layout: Layout = this.layout()): NoteBoard {
    return noteBoard({
      layout,
      annots: this.notesNearby(),
      washed: (annot) => this.isWashed(annot),
      range: this.visibleRange(),
      scroll: this.scroll,
      viewport: { width: this.viewport.width, height: this.viewport.height - this.foot },
      covered: this.sidebarOpen ? SIDEBAR_COVER : 0,
      focused: this.focusedNote,
      draft: this.draft,
    });
  }

  textOf(page: number): TextPage | null {
    const known = this.texts.get(page);
    if (known) return known;
    if (!this.textsLoading.has(page)) void this.loadText(page);
    return null;
  }

  private async loadText(page: number): Promise<TextPage | null> {
    const known = this.texts.get(page);
    const docId = this.docId;
    if (known || !docId) return known ?? null;
    this.textsLoading.add(page);
    const stamp = this.textStamp;
    let text: TextPage = { chars: [], lines: [] };
    try {
      text = parseTextPage(await this.services.engine.request("textPage", { docId, page }));
    } catch {
      text = { chars: [], lines: [] };
    }
    this.textsLoading.delete(page);
    if (docId !== this.docId) return null;
    if (stamp !== this.textStamp) return this.loadText(page);
    this.texts.set(page, text);
    trimOldest(this.texts, TEXT_CACHE, (known) => Math.abs(known - page) <= NEAR_PAGES);
    this.shownCache?.pages.delete(page);
    this.washCache = null;
    this.changed();
    return text;
  }

  private forgetText(): void {
    this.textStamp++;
    this.texts.clear();
    this.shownCache = null;
    this.washCache = null;
  }

  annotsOn(page: number): readonly Annot[] {
    if (this.annotPages?.annots !== this.annots) this.annotPages = { annots: this.annots, pages: groupByPage(this.annots) };
    return this.annotPages.pages.get(page) ?? [];
  }

  fieldsOn(page: number): readonly FormField[] {
    if (this.fieldPages?.fields !== this.fields) this.fieldPages = { fields: this.fields, pages: groupByPage(this.fields) };
    return this.fieldPages.pages.get(page) ?? [];
  }

  shownOn(page: number): readonly Annot[] {
    return this.shown(page).list;
  }

  shownAnnot(id: string): Annot | null {
    const annot = this.annots.find((entry) => entry.id === id);
    return annot ? this.shownOn(annot.page).find((entry) => entry.id === id) ?? null : null;
  }

  isWashed(annot: Annot): boolean {
    return isTextMark(annot.kind) || this.shown(annot.page).washed.has(annot.id);
  }

  private notesNearby(): Annot[] {
    if (!this.annots.length) return [];
    const [from, to] = this.visibleRange();
    const near: Annot[] = [];
    for (let page = from; page < to; page++) near.push(...this.shownOn(page));
    return near;
  }

  private shown(page: number): Shown {
    if (this.shownCache?.annots !== this.annots) this.shownCache = { annots: this.annots, pages: new Map() };
    const cached = this.shownCache.pages.get(page);
    if (cached) return cached;
    const washed = new Set<string>();
    const markers: Array<{ at: number; rect: Rect }> = [];
    let waiting = false;
    const size = this.sizes[page];
    const list = this.annotsOn(page).map((annot, at) => {
      const pin = isPin(annot.kind) ? annot.rects[0] : null;
      if (!pin || !size) return annot;
      const text = this.textOf(page);
      if (!text) waiting = true;
      const words = text ? wordsUnder(text, pin) : [];
      if (words.length) {
        washed.add(annot.id);
        return { ...annot, rects: words };
      }
      const middle = pin.y + pin.h / 2;
      const line = text ? lineAt(text, middle) : null;
      const rect = markerRect(size, line ? line.y + line.h / 2 : middle);
      markers.push({ at, rect });
      return { ...annot, rects: [rect] };
    });
    spreadMarkers(markers.map((entry) => entry.rect)).forEach((rect, index) => (list[markers[index].at] = { ...list[markers[index].at], rects: [rect] }));
    const next = { list, washed };
    if (!waiting) this.shownCache.pages.set(page, next);
    return next;
  }

  readLeaves(): Leaf[] {
    if (!this.flow) return [];
    if (this.leafCache?.flow !== this.flow) this.leafCache = { flow: this.flow, leaves: leavesOf(this.readTitle(), this.flow) };
    return this.leafCache.leaves;
  }

  readWashes(): Map<number, ReadWash[]> {
    const leaves = this.readLeaves();
    const cached = this.washCache;
    const { first, end } = this.readRun;
    if (cached && cached.annots === this.annots && cached.stamp === this.textStamp && cached.leaves === leaves && cached.first <= first && cached.end >= end) return cached.washes;
    const washes = new Map<number, ReadWash[]>();
    let waiting = false;
    for (let page = this.readRun.first; page < this.readRun.end; page++) {
      const marked = this.shownOn(page).filter((annot) => !annot.resolved && this.isWashed(annot));
      if (!marked.length) continue;
      const text = this.textOf(page);
      if (!text) {
        waiting = true;
        continue;
      }
      for (const [order, list] of washesOn(text, leaves.filter((leaf) => leaf.page === page), marked)) washes.set(order, list);
    }
    if (!waiting) this.washCache = { annots: this.annots, stamp: this.textStamp, leaves, washes, first, end };
    return washes;
  }

  editorRect(layout: Layout = this.layout()): Rect | null {
    if (this.focusedNote || this.draft?.kind === "note") {
      const card = this.notes(layout).cards.find((entry) => entry.state !== "quiet");
      return card ? { x: card.x, y: card.y + this.inset, w: card.w, h: card.h } : null;
    }
    if (this.fieldEdit) {
      const field = this.fields.find((entry) => entry.id === this.fieldEdit?.fieldId);
      if (!field) return null;
      const rect = rectToView(layout, field.page, field.rect);
      const left = Math.max(8, Math.min(layout.width - (EDITOR_WIDTH + 8), rect.x));
      return { x: left, y: rect.y + rect.h + this.inset + 6, w: EDITOR_WIDTH, h: field.kind === "choice" ? CHOICE_EDITOR_HEIGHT : EDITOR_HEIGHT };
    }
    return null;
  }

  async load(url: string): Promise<void> {
    const token = ++this.loadToken;
    await this.closeDocument();
    if (token !== this.loadToken) return;
    this.discard(this.staged);
    this.staged = null;
    this.path = null;
    this.sourcePath = null;
    this.url = url;
    this.name = fileNameOf(url);
    this.initialPage = pageFragment(url);
    this.status = "loading";
    this.received = 0;
    this.problem = null;
    this.password = null;
    this.passwordWrong = false;
    this.resetDocumentState();
    this.changed();
    try {
      const local = localPathOf(url);
      let path = local;
      if (!path) {
        path = await this.services.stagingPath(`${hashText(documentKey(url))}-${hashText(this.tabId)}-${token}.pdf`);
        await this.stage(url, path, token);
        if (token !== this.loadToken) {
          this.discard(path);
          return;
        }
        this.staged = path;
      }
      if (token !== this.loadToken) return;
      this.unsaved = !!local && this.services.blank?.owns(local) === true;
      if (this.unsaved) await this.services.blank?.prepare(path);
      if (token !== this.loadToken) return;
      this.path = path;
      this.sourcePath = this.unsaved ? null : local;
      await this.openPath(token);
    } catch (error) {
      if (token !== this.loadToken) return;
      this.fail("open", "Couldn't open PDF", error, true);
    }
  }

  private async stage(url: string, path: string, token: number): Promise<void> {
    const wanted = () => token === this.loadToken;
    const onBytes = (bytes: number) => {
      if (!wanted() || bytes === this.received) return;
      this.received = bytes;
      this.changed();
    };
    try {
      await this.services.download(url, path, { wanted, onBytes });
    } catch (error) {
      this.discard(path);
      throw error;
    }
  }

  private discard(path: string | null): void {
    if (path) void this.services.remove(path).catch(() => {});
  }

  async submitPassword(password: string): Promise<void> {
    if (this.status !== "password") return;
    this.password = password;
    this.status = "loading";
    this.changed();
    await this.openPath(this.loadToken);
  }

  cancelPassword(): void {
    this.status = "error";
    this.problem = { kind: "open", title: "Couldn't open PDF", message: "This PDF needs its password to open.", retry: true };
    this.changed();
  }

  async retry(): Promise<void> {
    const problem = this.problem;
    this.problem = null;
    if (!problem || problem.kind === "open") {
      await this.load(this.url);
      return;
    }
    this.changed();
    if (problem.kind === "save") await (this.retrySave ? this.saveTo(this.retrySave.path, this.retrySave.copy) : this.save(false));
    else if (problem.kind === "print") await this.print();
    else if (problem.kind === "export") await this.exportMarkdown();
    else if (problem.kind === "ocr") await this.runOcr(this.page);
  }

  dismissProblem(): void {
    this.problem = null;
    if (this.status === "error" && this.docId) this.status = "ready";
    this.changed();
  }

  async dispose(): Promise<void> {
    this.loadToken++;
    this.views.clear();
    for (const handle of [this.planHandle, this.findHandle, this.flushHandle, this.noticeHandle, this.gestureFrame, this.gestureIdle, this.nudgeHandle, this.thumbPaint, this.pickTimer]) if (handle !== null) this.services.cancel(handle);
    this.pickTimer = this.thumbPaint = this.planHandle = this.findHandle = this.flushHandle = this.noticeHandle = this.gestureFrame = this.gestureIdle = null;
    this.gesture = null;
    await this.closeDocument();
    this.discard(this.staged);
    this.staged = null;
    this.status = "idle";
  }

  async reopen(): Promise<void> {
    if (!this.path || this.status === "idle") return;
    const lostEdits = this.dirty;
    const page = this.page;
    if (this.docId) this.registry.unroute(this.docId);
    this.docId = null;
    this.clearRenders();
    this.initialPage = page;
    this.status = "loading";
    this.changed();
    await this.openPath(this.loadToken);
    if (lostEdits && (this.status as Status) === "ready") {
      this.problem = { kind: "edit", title: "The PDF engine restarted", message: "Changes you hadn't saved were lost.", retry: false };
      this.changed();
    }
  }

  private async closeDocument(): Promise<void> {
    const docId = this.docId;
    if (!docId) return;
    this.registry.unroute(docId);
    this.docId = null;
    await this.services.engine.request("close", { docId }).catch(() => {});
  }

  private resetDocumentState(): void {
    this.info = null;
    this.sizes = [];
    this.docId = null;
    this.busy = null;
    this.lifts.clear();
    this.trail.clear();
    this.slide = null;
    this.hold = this.draftHold = this.grabbed = this.pinDrag = null;
    this.copying = false;
    this.looks.clear();
    this.clearRenders();
    this.selection = null;
    this.pendingOverlays = [];
    this.selectedAnnot = null;
    this.focusedNote = null;
    this.hoveredNote = null;
    this.drop = null;
    this.forgetGap();
    this.gesture = null;
    this.placed.clear();
    this.imagePaths.clear();
    this.forgetText();
    this.estimates.clear();
    this.endDrawing();
    this.readSelection = null;
    this.readLink = null;
    this.endPick();
    this.wholePages = false;
    this.forgetCrops();
    this.hoveredLink = false;
    this.resetHistory();
    this.signatureVisuals.clear();
    this.find = emptyFind();
    this.outline = null;
    this.annots = [];
    this.layers = [];
    this.fields = [];
    this.attachments = [];
    this.forgetFlow();
    this.flow = null;
    this.mode = "page";
    this.dirty = false;
    this.canUndo = false;
    this.canRedo = false;
    this.draft = null;
    this.signatureSheet = null;
    this.fieldEdit = null;
    this.savePath = null;
    this.scroll = { x: 0, y: 0 };
    this.scrollBase = 0;
    this.page = 0;
    this.cachedLayout = null;
  }

  private endDrawing(): void {
    this.drawing = null;
    this.corners = null;
    this.imageGhost = null;
    this.erasing = null;
    this.pan = null;
    this.panning = false;
  }

  private resetHistory(): void {
    this.undoOrders = [];
    this.redoOrders = [];
  }

  private clearRenders(): void {
    this.tiles.clear();
    this.tilesAwaited.clear();
    this.held.clear();
    for (const page of [...this.swaps.keys()]) this.cancelSwap(page);
    for (const thumb of this.thumbs.values()) if (thumb.path) this.looseThumbs.push(thumb.path);
    this.thumbs.clear();
    this.thumbsStale.clear();
    this.thumbsWanted.clear();
    this.links.clear();
    this.lifts.clear();
    this.hold = this.draftHold = null;
    this.thumbsInFlight.clear();
    this.linksInFlight.clear();
    this.sentSignature = "";
    this.plan = null;
  }

  private async openPath(token: number): Promise<void> {
    try {
      const params: Record<string, unknown> = { path: this.path };
      if (this.password !== null) params.password = this.password;
      const [raw, ping] = await Promise.all([this.services.engine.request("open", params, { timeoutMs: 60000 }), this.services.engine.request("ping").catch(() => null)]);
      const info = parseInfo(raw);
      this.skills = skillsOf(ping);
      this.askGlyphs(FIRST_LETTERS);
      if (token !== this.loadToken) {
        if (info.docId) await this.services.engine.request("close", { docId: info.docId }).catch(() => {});
        return;
      }
      this.adopt(info);
    } catch (error) {
      if (token !== this.loadToken) return;
      const password = isPasswordError(error);
      if (password) {
        this.status = "password";
        this.passwordWrong = password === "wrong" || this.password !== null;
        this.password = null;
        this.changed();
        return;
      }
      this.fail("open", "Couldn't open PDF", error, true);
    }
  }

  private adopt(info: DocInfo): void {
    this.info = info;
    this.docId = info.docId;
    this.sizes = info.pages;
    this.status = "ready";
    this.passwordWrong = false;
    this.cachedLayout = null;
    this.registry.route(info.docId, this);
    if (this.viewport.width > 0) this.settleInitialView();
    else this.awaitSize();
    this.changed();
    void this.loadAnnots();
    if (info.hasForms) void this.loadFields();
    if (info.hasLayers) void this.loadLayers();
    if (info.attachments > 0) void this.loadAttachments();
    if (info.hasOutline) void this.loadOutline(false);
  }

  private fail(kind: Problem["kind"], title: string, error: unknown, fatal: boolean): void {
    this.problem = { kind, title, message: friendly(error), retry: kind !== "edit" && kind !== "find" };
    if (fatal) this.status = "error";
    this.busy = null;
    this.changed();
  }

  showNotice(text: string): void {
    this.notice = { text, at: this.services.now() };
    if (this.noticeHandle !== null) this.services.cancel(this.noticeHandle);
    this.noticeHandle = this.services.defer(() => {
      this.noticeHandle = null;
      this.notice = null;
      this.changed();
    }, NOTICE_MS);
    this.changed();
  }

  private get sideRoom(): number {
    return this.sidebarOpen && this.viewport.width - SIDEBAR_COVER >= LEAST_BESIDE ? SIDEBAR_COVER : 0;
  }

  get side(): number {
    return this.gesture?.glide?.side.value ?? this.sideRoom;
  }

  get beside(): number {
    return this.viewport.width - this.sideRoom;
  }

  private get middle(): number {
    return (this.side + this.viewport.width) / 2;
  }

  arrange(): Arrange {
    if (this.gesture) return this.gesture.arrange;
    const perRow = this.perRow === "auto" ? autoPerRow(this.sizes, this.zoom, this.beside) : this.perRow;
    return { perRow, cover: this.cover, r2l: this.r2l };
  }

  layout(): Layout {
    const arrange = this.arrange();
    const signature = `${this.zoom}|${arrange.perRow}|${arrange.cover}|${arrange.r2l}|${arrange.free === true}|${this.viewport.width}|${this.viewport.height}|${this.viewport.scale}|${this.sizes.length}|${this.sizesStamp}|${this.side}`;
    if (this.cachedLayout && this.cachedLayout.signature === signature) return this.cachedLayout.layout;
    const layout = computeLayout(this.sizes, this.zoom, [this.viewport.width, this.viewport.height], this.viewport.scale, arrange, this.side);
    this.cachedLayout = { signature, layout };
    return layout;
  }

  private fitZoom(mode: ZoomMode, page: number): number {
    const view: [number, number] = [Math.max(1, this.beside), Math.max(1, this.viewport.height - TOP_INSET + GAP)];
    const arrange = { ...DEFAULT_ARRANGE, perRow: this.perRow === "auto" ? 1 : this.perRow, cover: this.cover };
    if (mode === "fitPage") return fitPageZoom(this.sizes, arrange, page, view);
    const width = fitWidthZoom(this.sizes, arrange, page, view[0]);
    if (mode === "fitWidth") return width;
    const size = this.sizes[page] ?? { w: 612, h: 792 };
    const wide = size.w > size.h * (1 + WIDE_PAGE);
    return clampZoom(Math.min(width, wide ? width : Math.max(1, Math.min(1.5, width))));
  }

  private settleInitialView(): void {
    if (this.zoomMode !== "custom") this.zoom = this.fitZoom(this.zoomMode, this.initialPage ?? 0);
    this.cachedLayout = null;
    if (this.initialPage !== null) {
      const page = Math.min(this.initialPage, Math.max(0, this.sizes.length - 1));
      this.initialPage = null;
      this.goToPage(page);
    }
    this.schedulePlan();
  }

  setViewport(event: { scrollTop: number; scrollLeft: number; viewportWidth: number; viewportHeight: number; scaleFactor?: number }): void {
    const width = Math.max(0, event.viewportWidth);
    const height = Math.max(0, event.viewportHeight);
    const scale = event.scaleFactor && event.scaleFactor > 0 ? event.scaleFactor : this.viewport.scale;
    const resized = width !== this.viewport.width || height !== this.viewport.height || scale !== this.viewport.scale;
    const first = this.viewport.width === 0 && width > 0;
    if (resized && this.gesture) this.settleZoom();
    if (resized) this.endSlide();
    this.viewport = { width, height, scale };
    const zoomLocked = (this.gesture !== null || this.slide !== null || this.services.now() < this.zoomLockUntil) && !resized && !first;
    if (!zoomLocked) {
      this.clockScroll(Math.max(0, event.scrollTop) + this.scrollBase - this.inset - this.scroll.y);
      this.scroll = { x: Math.max(0, event.scrollLeft), y: Math.max(0, event.scrollTop) + this.scrollBase - this.inset };
    }
    if (this.status !== "ready") return;
    if (first) {
      this.settleInitialView();
      this.changed();
      return;
    }
    if (resized && this.zoomMode !== "custom") {
      const page = this.page;
      this.zoom = this.fitZoom(this.zoomMode, page);
      this.cachedLayout = null;
      this.showPage(page);
    }
    if (!zoomLocked) {
      this.keepWindow();
      this.updatePage();
      this.schedulePlan();
      if (resized || (this.followsScroll() && Math.hypot(this.scroll.x - this.drawnScroll.x, this.scroll.y - this.drawnScroll.y) > FOLLOW_CELL) || this.scrollCell() !== this.drawnAt) this.changed();
    }
  }

  mountedRange(): [number, number] {
    const layout = this.layout();
    const reach = this.viewport.height * 1.5;
    const lead = Math.max(-2, Math.min(2, this.lead() / Math.max(1, this.viewport.height))) * this.viewport.height;
    const [from, to] = range(layout, this.scroll.y - reach + Math.min(0, lead), this.scroll.y + this.viewport.height + reach + Math.max(0, lead));
    const [first, end] = this.visibleRange();
    return [Math.max(Math.min(from, first), first - MOST_BESIDE), Math.min(Math.max(to, end), end + MOST_BESIDE)];
  }

  private clockScroll(moved: number): void {
    const now = this.services.now();
    const took = Math.max(8, now - this.scrolledAt);
    this.scrolledAt = now;
    this.speed = took > LEAD_MS ? 0 : this.speed * 0.6 + (moved / took) * 0.4;
  }

  private lead(): number {
    if (this.services.now() - this.scrolledAt > LEAD_MS) return 0;
    const most = this.viewport.height * 12;
    return Math.max(-most, Math.min(most, this.speed * LEAD_MS));
  }

  private scrollCell(): string {
    const [from, to] = this.visibleRange();
    return `${Math.floor(this.scroll.x / SCROLL_CELL)}:${Math.floor(this.scroll.y / SCROLL_CELL)}:${from}:${to}:${this.scrollBase}`;
  }

  private followsScroll(): boolean {
    return !!(this.selection || this.selectedAnnot || this.draft || this.fieldEdit || this.focusedNote || this.drop);
  }

  private keepWindow(): void {
    const top = this.scroll.y + this.inset;
    const base = windowBase(this.layout().height + this.inset + this.foot, top, this.viewport.height, this.scrollBase);
    if (base === this.scrollBase) return;
    this.scrollBase = base;
    this.target = { top, left: this.scroll.x, nonce: this.target.nonce + 1 };
  }

  private updatePage(): void {
    if (!this.sizes.length) return;
    const layout = this.layout();
    const next = pageAt(layout, this.scroll.y + this.inset + (this.viewport.height - this.inset) / 3);
    if (next !== this.page) {
      this.page = next;
      this.changed();
    }
  }

  scrollTo(point: Point): void {
    if (this.gesture) this.settleZoom();
    this.slide = null;
    this.moveTo(point);
    this.schedulePlan();
  }

  private moveTo(point: Point): void {
    const layout = this.layout();
    const total = { ...layout, height: layout.height + this.inset + this.foot };
    const scale = this.viewport.scale > 0 ? this.viewport.scale : 1;
    const snap = (value: number) => (this.gesture ? value : Math.round(value * scale) / scale);
    const clamped = clampScroll(total, { x: snap(point.x), y: snap(point.y + this.inset) }, [this.viewport.width, this.viewport.height]);
    this.scroll = { x: clamped.x, y: clamped.y - this.inset };
    this.scrollBase = windowBase(layout.height + this.inset + this.foot, clamped.y, this.viewport.height, this.scrollBase);
    this.target = { top: clamped.y, left: clamped.x, nonce: this.target.nonce + 1 };
    this.updatePage();
    this.changed();
  }

  pageScroll(layout: Layout, page: number): number {
    if (!layout.count || layout.rowTop(page) === layout.rowTop(0)) return -this.inset;
    return layout.rowTop(page) - this.inset - 4;
  }

  isGliding(): boolean {
    return this.slide !== null || !!this.gesture?.glide;
  }

  private glides(): boolean {
    return this.status === "ready" && this.mode === "page" && this.viewport.width > 0 && this.sizes.length > 0 && !this.still;
  }

  private nextFrame(): void {
    this.glidedAt = this.services.now();
    if (this.glideFrame !== null) return;
    this.glideFrame = this.services.defer(() => {
      this.glideFrame = null;
      this.advance();
    }, FRAME_MS);
  }

  private advance(): void {
    const seconds = Math.min(LONGEST_STEP, Math.max(0, this.services.now() - this.glidedAt) / 1000);
    const { gesture, slide } = this;
    if (gesture?.glide) {
      const { glide } = gesture;
      glide.zoom = step(glide.zoom, seconds, ZOOM_RESPONSE);
      glide.x = step(glide.x, seconds, ZOOM_RESPONSE);
      glide.y = step(glide.y, seconds, ZOOM_RESPONSE);
      glide.side = step(glide.side, seconds, ZOOM_RESPONSE);
      if (rests(glide.zoom, 5e-4) && rests(glide.x, 0.3) && rests(glide.y, 0.3) && rests(glide.side, 0.3)) {
        this.settleZoom();
        return;
      }
      this.showGlide(gesture, glide);
    } else if (slide) {
      slide.x = step(slide.x, seconds, SLIDE_RESPONSE);
      slide.y = step(slide.y, seconds, SLIDE_RESPONSE);
      if (rests(slide.x, 0.4) && rests(slide.y, 0.4)) {
        this.endSlide();
        return;
      }
      this.showSlide(slide);
    } else return;
    this.nextFrame();
  }

  private showGlide(gesture: Gesture, glide: ZoomGlide): void {
    gesture.zoom = Math.exp(glide.zoom.value);
    gesture.at = { x: glide.x.value, y: glide.y.value };
    this.zoom = gesture.zoom;
    this.zoomMode = glide.goal.zoomMode;
    this.moveTo(this.anchored(gesture));
    this.page = glide.goal.page;
  }

  private showSlide(slide: Slide): void {
    this.moveTo({ x: slide.x.value, y: slide.y.value });
    this.page = slide.page;
  }

  private endSlide(): void {
    const { slide } = this;
    this.slide = null;
    if (!slide) return;
    this.moveTo(slide.goal);
    this.page = slide.page;
    this.zoomLockUntil = this.services.now() + 90;
    this.schedulePlan();
  }

  tapped: { id: string; at: number } | null = null;

  tap(id: string): void {
    this.tapped = this.glides() ? { id, at: this.services.now() } : null;
  }

  tapScale(id: string): number {
    return this.tapped?.id === id ? dips(this.services.now() - this.tapped.at) : 1;
  }

  yieldScroll(): void {
    this.trail.moved();
    if (this.gesture?.glide) this.settleZoom();
    if (!this.slide) return;
    this.slide = null;
    this.schedulePlan();
  }

  private glideZoom(apply: () => void): void {
    const layout = this.layout();
    if (!this.glides() || isGrid(layout.arrange) || (this.gesture && !this.gesture.glide)) {
      apply();
      return;
    }
    const before = this.gesture;
    const from = layout.zoom;
    const at = before?.at ?? { x: this.middle, y: this.viewport.height / 3 };
    const { page, point } = before ?? toPage(layout, { x: this.scroll.x + at.x, y: this.scroll.y + at.y });
    const scaleQ = this.currentScale();
    const { side } = this;
    this.settleZoom();
    apply();
    const end = this.layout();
    const goal = { zoom: this.zoom, zoomMode: this.zoomMode, scroll: { ...this.scroll }, page: this.page };
    if (isGrid(end.arrange) || page >= this.sizes.length) return;
    const lands = toView(end, page, point);
    const to = { zoom: Math.log(end.zoom), x: lands.x - goal.scroll.x, y: lands.y - goal.scroll.y };
    if (Math.abs(to.zoom - Math.log(from)) < 1e-3 && Math.hypot(to.x - at.x, to.y - at.y) < 1 && Math.abs(side - this.side) < 1) return;
    void this.runPlan();
    const old = before?.glide;
    const glide: ZoomGlide = {
      zoom: toward(old?.zoom ?? springAt(Math.log(from)), to.zoom),
      x: toward(old?.x ?? springAt(at.x), to.x),
      y: toward(old?.y ?? springAt(at.y), to.y),
      side: toward(old?.side ?? springAt(side), this.sideRoom),
      goal,
    };
    this.gesture = { zoom: from, page, point, at, arrange: { ...end.arrange, free: true }, scaleQ, glide };
    this.showGlide(this.gesture, glide);
    this.nextFrame();
  }

  private glideScroll(apply: () => void): void {
    if (!this.glides()) {
      apply();
      return;
    }
    if (this.gesture) this.settleZoom();
    const { slide: before } = this;
    const from = { ...this.scroll };
    if (before) {
      this.moveTo(before.goal);
      this.page = before.page;
    }
    apply();
    const goal = { ...this.scroll };
    const { page } = this;
    const view = this.viewport.height;
    const start = nearStart(from.y, goal.y, view);
    if (Math.abs(goal.y - from.y) < 1 && Math.abs(goal.x - from.x) < 1) return;
    void this.runPlan();
    const far = start !== from.y;
    const keep = before && !far;
    const slide: Slide = {
      x: keep ? { ...before.x, value: from.x, target: goal.x } : springAt(far ? goal.x : from.x, goal.x),
      y: keep ? { ...before.y, value: from.y, target: goal.y } : springAt(start, goal.y),
      goal,
      page,
    };
    this.slide = slide;
    this.showSlide(slide);
    this.nextFrame();
  }

  private placeNow(): Place {
    const { page } = this;
    if (this.mode === "read" || !this.sizes.length) return { page, down: 0, left: 0 };
    const layout = this.layout();
    return { page, down: (this.scroll.y - layout.rowTop(page)) / layout.zoom, left: this.scroll.x };
  }

  private travel(apply: () => void, reason: Reason = "jump"): void {
    this.endSlide();
    const from = this.placeNow();
    const { y } = this.scroll;
    this.glideScroll(apply);
    const to = this.slide?.goal.y ?? this.scroll.y;
    if (this.page !== from.page || Math.abs(to - y) > this.viewport.height) this.trail.left(from, reason);
    this.changed();
  }

  retrace(direction: -1 | 1): void {
    this.endSlide();
    const to = this.trail.go(direction, this.placeNow());
    if (!to || to.page >= this.sizes.length) return;
    this.glideScroll(() => {
      this.showPage(to.page);
      if (this.mode === "read") return;
      this.scrollTo({ x: to.left, y: this.layout().rowTop(to.page) + to.down * this.layout().zoom });
      this.page = to.page;
    });
    this.changed();
  }

  goToPage(page: number): void {
    this.travel(() => this.showPage(page));
  }

  private showPage(page: number): void {
    if (!this.sizes.length) return;
    const at = Math.min(Math.max(0, Math.round(page)), this.sizes.length - 1);
    if (this.mode === "read") {
      this.page = at;
      this.aimRead(at);
      this.changed();
      return;
    }
    const layout = this.layout();
    this.page = at;
    const rect = pageRect(layout, at);
    const left = rect.w > this.beside ? rect.x - this.side - GAP : this.scroll.x;
    this.scrollTo({ x: left, y: this.pageScroll(layout, at) });
    this.page = at;
  }

  stepPage(direction: 1 | -1): void {
    this.glideScroll(() => this.turnPage(direction));
  }

  private turnPage(direction: 1 | -1): void {
    const layout = this.layout();
    const perRow = Math.max(1, layout.arrange.perRow);
    let target = this.page + direction * perRow;
    if (direction > 0) {
      const top = layout.rowTop(this.page);
      let next = this.page;
      while (next < this.sizes.length && layout.rowTop(next) === top) next++;
      target = next;
    } else {
      const top = layout.rowTop(this.page);
      const current = this.pageScroll(layout, this.page);
      if (this.scroll.y > current + 1) target = this.page;
      else {
        let previous = this.page;
        while (previous > 0 && layout.rowTop(previous - 1) === top) previous--;
        target = previous - 1;
      }
    }
    this.showPage(Math.min(Math.max(0, target), this.sizes.length - 1));
  }

  scrollScreen(direction: 1 | -1): void {
    this.glideScroll(() => this.scrollTo({ x: this.scroll.x, y: this.scroll.y + direction * Math.max(40, this.viewport.height - 48) }));
  }

  pinch(delta: number, at: Point, phase?: string): void {
    if (this.status !== "ready" || this.mode !== "page" || !this.sizes.length) return;
    if (phase === "started" && this.gesture) this.settleZoom();
    if (this.gesture?.glide) this.settleZoom();
    if (!this.gesture) {
      if (phase === "ended") return;
      this.beginZoom(at);
    }
    const gesture = this.gesture;
    if (!gesture) return;
    if (Number.isFinite(delta) && delta !== 0) {
      const factor = Math.exp(Math.max(-0.5, Math.min(0.5, delta)));
      gesture.zoom = Math.min(MAX_ZOOM, Math.max(Math.min(MIN_ZOOM, gesture.zoom), gesture.zoom * factor));
    }
    gesture.at = at;
    this.trackZoom(phase);
  }

  liveZoom(event: LiveZoom): void {
    const { gesture: id, scale } = event;
    if (!Number.isFinite(scale) || scale <= 0) return;
    if (this.status !== "ready" || this.mode !== "page" || !this.sizes.length) {
      this.zoomAnswer = { gesture: id, scale };
      this.changed();
      return;
    }
    if (this.gesture && this.gesture.live?.id !== id) this.settleZoom();
    if (!this.gesture) this.beginZoom({ x: event.localX, y: event.localY });
    const { gesture } = this;
    if (!gesture) return;
    gesture.live ??= { id, scale, from: gesture.zoom / (this.zoomAnswer.gesture === id ? this.zoomAnswer.scale : 1) };
    gesture.live.scale = scale;
    gesture.zoom = Math.min(MAX_ZOOM, Math.max(Math.min(MIN_ZOOM, gesture.zoom), gesture.live.from * scale));
    this.trackZoom(event.phase);
  }

  private trackZoom(phase: string | undefined): void {
    if (phase === "ended") {
      this.settleZoom();
      return;
    }
    this.gestureFrame ??= this.services.defer(() => {
      this.gestureFrame = null;
      this.followZoom();
    }, 0);
    if (this.gestureIdle !== null) this.services.cancel(this.gestureIdle);
    this.gestureIdle = this.services.defer(() => {
      this.gestureIdle = null;
      this.settleZoom();
    }, PINCH_IDLE_MS);
  }

  zoomEnds(): { least: boolean; most: boolean } {
    const zoom = this.sizes.length ? this.layout().zoom : this.zoom;
    return { least: zoom <= MIN_ZOOM + 1e-3, most: zoom >= MAX_ZOOM - 1e-3 };
  }

  zoomRange(): { min: number; max: number } {
    const from = this.gesture?.live?.from ?? this.layout().zoom;
    return { min: Math.min(1, MIN_ZOOM / from), max: Math.max(1, MAX_ZOOM / from) };
  }

  pagesFit(): boolean {
    const { rows, zoom, count } = this.layout();
    const across = Math.min(rows.perRow, Math.max(1, count));
    return across * maxWidth(this.sizes) * zoom + (across - 1) * GAP <= this.beside && !this.sideRoom;
  }

  isZooming(): boolean {
    return this.gesture !== null;
  }

  private beginZoom(at: Point): void {
    this.slide = null;
    const layout = this.layout();
    const { page, point } = toPage(layout, { x: this.scroll.x + at.x, y: this.scroll.y + at.y });
    const scaleQ = this.currentScale();
    this.gesture = { zoom: layout.zoom, page, point, at, arrange: { ...layout.arrange, free: true }, scaleQ };
    this.gesturePreviewAt = this.services.now();
    if (this.planHandle !== null) this.services.cancel(this.planHandle);
    this.planHandle = null;
    this.cancelTiles();
  }

  private cancelTiles(): void {
    const { docId } = this;
    this.sentSignature = "";
    if (!docId || !this.tilesAwaited.size) return;
    this.tilesAwaited.clear();
    void this.services.engine.request("renderTiles", { docId, generation: ++this.tileGeneration, jobs: [] }).catch(() => {});
  }

  private answerZoom(gesture: Gesture): void {
    if (gesture.live) this.zoomAnswer = { gesture: gesture.live.id, scale: gesture.live.scale };
  }

  private anchored(gesture: Gesture): Point {
    const target = toView(this.layout(), Math.min(gesture.page, this.sizes.length - 1), gesture.point);
    return { x: target.x - gesture.at.x, y: target.y - gesture.at.y };
  }

  private followZoom(): void {
    const gesture = this.gesture;
    if (!gesture) return;
    this.zoom = gesture.zoom;
    this.zoomMode = "custom";
    this.answerZoom(gesture);
    this.moveTo(this.anchored(gesture));
    if (this.services.now() - this.gesturePreviewAt < PINCH_PREVIEW_MS) return;
    this.gesturePreviewAt = this.services.now();
    void this.runPlan();
  }

  private settleZoom(): void {
    const gesture = this.gesture;
    for (const handle of [this.gestureFrame, this.gestureIdle]) if (handle !== null) this.services.cancel(handle);
    this.gestureFrame = this.gestureIdle = null;
    if (!gesture) return;
    this.gesture = null;
    if (gesture.glide) {
      const { goal } = gesture.glide;
      this.zoom = goal.zoom;
      this.zoomMode = goal.zoomMode;
      this.cachedLayout = null;
      this.zoomLockUntil = this.services.now() + 90;
      this.sentSignature = "";
      this.moveTo(goal.scroll);
      this.page = goal.page;
      void this.runPlan();
      return;
    }
    this.answerZoom(gesture);
    if (this.perRow !== "auto" && isGrid(gesture.arrange)) this.perRow = "auto";
    this.zoom = clampZoom(gesture.zoom);
    this.zoomMode = "custom";
    this.cachedLayout = null;
    this.zoomLockUntil = this.services.now() + 90;
    this.sentSignature = "";
    this.moveTo(this.anchored(gesture));
    void this.runPlan();
  }

  setZoom(zoom: number, anchor?: Point): void {
    if (this.gesture) this.settleZoom();
    if (!this.sizes.length) {
      this.zoom = clampZoom(zoom);
      return;
    }
    const before = this.layout();
    if (this.perRow !== "auto" && isGrid(before.arrange)) this.perRow = "auto";
    this.zoom = clampZoom(zoom);
    this.zoomMode = "custom";
    this.cachedLayout = null;
    const after = this.layout();
    const point = anchor ?? { x: this.middle, y: this.viewport.height / 3 };
    this.zoomLockUntil = this.services.now() + 90;
    this.scrollTo(anchorScroll(before, after, this.scroll, point, -this.inset));
  }

  zoomBy(factor: number, anchor?: Point): void {
    if (!Number.isFinite(factor) || factor <= 0) return;
    this.setZoom(this.layout().zoom * factor, anchor);
  }

  zoomStep(direction: 1 | -1): void {
    this.glideZoom(() => this.setZoom(stepZoom(this.layout().zoom, direction)));
  }

  zoomTo(zoom: number): void {
    this.glideZoom(() => this.setZoom(zoom));
  }

  setZoomMode(mode: ZoomMode): void {
    this.glideZoom(() => this.fitTo(mode));
  }

  private fitTo(mode: ZoomMode): void {
    const page = this.page;
    this.zoomMode = mode;
    if (mode === "custom") this.zoom = 1;
    if (this.perRow !== "auto" && this.perRow >= 4) this.perRow = 1;
    if (mode !== "custom") this.zoom = this.fitZoom(mode, page);
    this.cachedLayout = null;
    this.registry.savePrefs({ zoomMode: mode === "custom" ? "auto" : mode });
    this.showPage(page);
  }

  cycleZoom(): void {
    const order: ZoomMode[] = ["fitWidth", "fitPage", "custom"];
    const current = this.zoomMode === "custom" && Math.abs(this.layout().zoom - 1) > 0.001 ? -1 : order.indexOf(this.zoomMode);
    const next = order[(current + 1 + order.length) % order.length] ?? "fitWidth";
    this.setZoomMode(next);
  }

  setPerRow(perRow: RowSetting): void {
    const page = this.page;
    this.perRow = perRow;
    if (perRow !== "auto" && perRow <= 2 && this.zoomMode !== "custom") this.zoom = this.fitZoom(this.zoomMode, page);
    this.cachedLayout = null;
    this.registry.savePrefs({ perRow });
    this.showPage(page);
  }

  toggleCover(): void {
    this.cover = !this.cover;
    this.cachedLayout = null;
    this.registry.savePrefs({ cover: this.cover });
    this.showPage(this.page);
  }

  toggleR2l(): void {
    this.r2l = !this.r2l;
    this.cachedLayout = null;
    this.registry.savePrefs({ r2l: this.r2l });
    this.changed();
    this.schedulePlan();
  }

  rev(page: number): number {
    return this.baseRev + (this.revs.get(page) ?? 0);
  }

  schedulePlan(): void {
    if (this.planHandle !== null) return;
    this.planHandle = this.services.defer(() => {
      this.planHandle = null;
      void this.runPlan();
    }, PLAN_THROTTLE);
  }

  async runPlan(): Promise<void> {
    if (this.status !== "ready" || !this.docId || this.viewport.width <= 0 || this.mode !== "page") return;
    const layout = this.layout();
    if (this.gesture) {
      if (!isGrid(layout.arrange)) await this.requestTiles(this.missingPreviews(layout));
      return;
    }
    const plan = planTiles(layout, this.scroll, [this.viewport.width, this.viewport.height], (page) => this.rev(page), this.lead());
    this.plan = plan;
    for (let page = plan.visible[0]; page < plan.visible[1]; page++) {
      void this.loadLinks(page);
      this.settlePage(page);
    }
    this.wantText();
    this.learnSelected();
    const missing: TileJob[] = [];
    for (const job of plan.jobs) {
      if (!this.tiles.has(job.key)) missing.push(job);
      if (missing.length >= TILE_BATCH) break;
    }
    this.evict(plan.show);
    const signature = missing.map((job) => job.key).join(",");
    if (signature === this.sentSignature) return;
    this.sentSignature = signature;
    if (!(await this.requestTiles(missing)) && this.sentSignature === signature) this.sentSignature = "";
  }

  private missingPreviews(layout: Layout): TileJob[] {
    const [from, to] = range(layout, this.scroll.y - this.viewport.height, this.scroll.y + 2 * this.viewport.height);
    const jobs: TileJob[] = [];
    for (let page = from; page < to && jobs.length < TILE_BATCH; page++) {
      const job = previewJob(layout, page, this.rev(page));
      if (!this.tiles.has(job.key)) jobs.push(job);
    }
    return jobs;
  }

  private onPaper(): { paper?: string } {
    const paper = this.pageColor;
    return paper ? { paper } : {};
  }

  private async requestTiles(missing: TileJob[]): Promise<boolean> {
    const docId = this.docId;
    if (!missing.length || !docId) return true;
    try {
      const theme = engineTheme(this.paper, this.themeDark);
      const generation = ++this.tileGeneration;
      this.tilesAwaited = new Set(missing.map((job) => job.key));
      this.tilesAsked++;
      const jobs = missing.map((job) => ({ key: job.key, page: job.page, scaleQ: job.scaleQ, col: job.col, row: job.row, preview: job.preview, theme }));
      await this.removing;
      if (docId !== this.docId || generation !== this.tileGeneration) return true;
      await this.services.engine.request("renderTiles", { docId, generation, theme, ...this.onPaper(), jobs });
      return true;
    } catch {
      return false;
    } finally {
      this.tilesAsked = Math.max(0, this.tilesAsked - 1);
    }
  }

  private evict(keep: Set<string>): void {
    this.tiles.touch(keep);
    this.tiles.trim({ count: TILE_CACHE, bytes: TILE_CACHE_BYTES }, (tile) => keep.has(tile.key) || this.onScreenHeld(tile));
    trimOldest(this.links, LINK_CACHE, (page) => Math.abs(page - this.page) <= NEAR_PAGES * 8);
    this.releaseFiles();
  }

  private releaseFiles(): void {
    const { docId } = this;
    if (!docId || this.tilesAsked > 0 || this.tilesAwaited.size || this.thumbsInFlight.size || this.cropsInFlight.size) return;
    const paths = this.tiles.takeLoose(LOOSE_BATCH);
    if (this.looseThumbs.length >= LOOSE_BATCH) paths.push(...this.looseThumbs.splice(0));
    if (!paths.length) return;
    if (this.removesFiles) {
      this.removeFiles(paths);
      return;
    }
    this.removing = this.services.engine.request("dropTiles", { docId, names: paths.map(baseName) }).catch((error: unknown) => {
      if (!(error instanceof RpcError) || error.code !== ERROR_UNKNOWN_METHOD) return;
      this.removesFiles = true;
      return this.removeFiles(paths);
    });
  }

  private removeFiles(paths: string[]): Promise<unknown> {
    this.removing = Promise.all(paths.map((path) => this.services.remove(path).catch(() => {})));
    return this.removing;
  }

  private onScreenHeld(tile: Tile): boolean {
    if (!this.plan || tile.page < this.plan.visible[0] || tile.page >= this.plan.visible[1]) return false;
    return this.held.get(tile.page) === keyRev(tile.key);
  }

  private plannedSharpKeys(page: number): string[] {
    if (!this.plan) return [];
    const current = this.rev(page);
    return this.plan.tiles.filter((job) => job.page === page && keyRev(job.key) === current).map((job) => job.key);
  }

  private hasCurrentPreview(page: number): boolean {
    const current = this.rev(page);
    for (const [key, tile] of this.tiles.on(page)) if (tile.preview && keyRev(key) === current) return true;
    return false;
  }

  private holdPixels(pages: ReadonlySet<number> | null): void {
    for (const [key, tile] of this.tiles) {
      if (pages && !pages.has(tile.page)) continue;
      const shown = this.held.get(tile.page) ?? this.rev(tile.page);
      if (keyRev(key) === shown) this.held.set(tile.page, shown);
      else this.tiles.delete(key);
    }
    for (const page of [...this.swaps.keys()]) if (!pages || pages.has(page)) this.cancelSwap(page);
  }

  private cancelSwap(page: number): void {
    const swap = this.swaps.get(page);
    if (!swap) return;
    this.services.cancel(swap.handle);
    this.swaps.delete(page);
  }

  private pageReady(page: number): boolean {
    const sharp = this.repainted === this.baseRev && !this.revs.get(page) ? [] : this.plannedSharpKeys(page);
    return sharp.length ? sharp.every((key) => this.tiles.has(key)) : this.hasCurrentPreview(page);
  }

  private needsSwap(page: number): boolean {
    const rev = this.rev(page);
    if (this.held.has(page) || this.lifts.waits(page, rev) || this.pendingOverlays.some((entry) => entry.page === page && entry.untilRev <= rev)) return true;
    if (!this.plannedSharpKeys(page).length) return false;
    const scale = this.currentScale();
    for (const tile of this.tiles.on(page).values()) if (!tile.preview && tile.scaleQ !== scale) return true;
    return false;
  }

  private settlePage(page: number): void {
    const rev = this.rev(page);
    if (this.swaps.get(page)?.rev === rev || !this.needsSwap(page) || !this.pageReady(page) || this.staysHeld(page) || this.gesture?.glide) return;
    this.cancelSwap(page);
    const handle = this.services.defer(() => {
      this.swaps.delete(page);
      if (rev === this.rev(page) && this.pageReady(page) && !this.staysHeld(page)) this.finishSwap(page);
    }, this.repainted === this.baseRev ? THEME_HOLD_MS : SWAP_HOLD_MS);
    this.swaps.set(page, { rev, handle });
  }

  private staysHeld(page: number): boolean {
    return this.held.has(page) && this.lifts.holding(page, this.rev(page));
  }

  private finishSwap(page: number): void {
    const rev = this.rev(page);
    const scale = this.currentScale();
    const sharp = this.plannedSharpKeys(page).length > 0;
    const preview = this.hasCurrentPreview(page);
    for (const [key, tile] of [...this.tiles.on(page)]) {
      const old = (keyRev(key) ?? -1) < rev;
      if (tile.preview ? old && preview : old || (sharp && tile.scaleQ !== scale)) this.tiles.delete(key);
    }
    this.held.delete(page);
    this.pendingOverlays = this.pendingOverlays.filter((entry) => entry.page !== page || entry.untilRev > rev);
    this.lifts.settled(page, rev);
    this.changed();
  }

  private currentScale(): number {
    if (this.gesture) return this.gesture.scaleQ;
    const layout = this.layout();
    return Math.max(1, Math.round(layout.zoom * layout.scale * 256));
  }

  takeTile(event: TileEvent): void {
    if (event.docId !== this.docId || !sameTheme(event.theme, this.paper, this.themeDark)) return;
    const currentRev = this.rev(event.page);
    const key = event.key || (event.preview ? `${event.page}.${currentRev}:${event.scaleQ}:p` : `${event.page}.${currentRev}:${event.scaleQ}:${event.col}:${event.row}`);
    const rev = keyRev(key);
    if (rev !== null && rev !== currentRev) return;
    this.tiles.set(key, { ...event, key, at: this.services.now() });
    if (this.tilesAwaited.delete(key) && !this.tilesAwaited.size) this.evict(this.plan?.show ?? new Set([key]));
    this.settlePage(event.page);
    this.changed();
  }

  previewsFor(page: number): Tile[] {
    const wanted = this.tiles.get(previewJob(this.layout(), page, this.rev(page)).key) ?? null;
    const held = this.held.get(page);
    let under: Tile | null = null;
    for (const [key, tile] of this.tiles.on(page)) {
      if (!tile.preview || tile === wanted) continue;
      if (held !== undefined && keyRev(key) !== held) continue;
      if (!under || (keyRev(key) ?? 0) > (keyRev(under.key) ?? 0) || (keyRev(key) === keyRev(under.key) && tile.scaleQ > under.scaleQ)) under = tile;
    }
    const layers = held === undefined ? [under, wanted] : [wanted, under];
    return layers.filter((tile): tile is Tile => tile !== null);
  }

  previewFor(page: number): Tile | null {
    return this.previewsFor(page).at(-1) ?? null;
  }

  sharpTilesFor(page: number): Tile[] {
    const scale = this.currentScale();
    const rev = this.rev(page);
    const held = this.held.get(page);
    const shown = held ?? rev;
    const current: Tile[] = [];
    const others: Tile[] = [];
    let nearest = Infinity;
    let nearestScale = 0;
    for (const tile of this.tiles.on(page).values()) {
      if (tile.preview) continue;
      const tileRev = keyRev(tile.key) ?? 0;
      if (tileRev === rev && tile.scaleQ === scale) {
        current.push(tile);
      } else if (tileRev === shown) {
        others.push(tile);
        const off = Math.abs(Math.log(Math.max(1, tile.scaleQ) / scale));
        if (off < nearest) {
          nearest = off;
          nearestScale = tile.scaleQ;
        }
      }
    }
    const byAge = (a: Tile, b: Tile) => a.at - b.at;
    const other = others.filter((tile) => tile.scaleQ === nearestScale).sort(byAge);
    current.sort(byAge);
    return held === undefined ? [...other, ...current] : [...current, ...other];
  }

  private invalidatePages(pages: number[]): void {
    const set = new Set(pages);
    this.holdPixels(set);
    for (const page of set) {
      this.revs.set(page, (this.revs.get(page) ?? 0) + 1);
      this.thumbsStale.add(page);
      this.links.delete(page);
    }
    this.sentSignature = "";
    if (this.planHandle !== null) {
      this.services.cancel(this.planHandle);
      this.planHandle = null;
    }
    void this.runPlan();
  }

  private invalidateAll(): void {
    const pages = this.sizes.map((_, index) => index);
    this.invalidatePages(pages);
  }

  needThumb(page: number): void {
    if (page < 0 || page >= this.sizes.length) return;
    if (!this.thumbRound) {
      this.thumbRound = true;
      this.thumbsWanted.clear();
      void Promise.resolve().then(() => {
        this.thumbRound = false;
        this.drawThumbs();
      });
    }
    const known = this.thumbs.get(page);
    if (known) {
      this.thumbs.delete(page);
      this.thumbs.set(page, known);
    }
    if ((!known || this.thumbsStale.has(page)) && !this.thumbsInFlight.has(page)) this.thumbsWanted.add(page);
  }

  async requestThumbs(from: number, to: number): Promise<void> {
    for (let page = Math.max(0, from); page < Math.min(to, this.sizes.length); page++) this.needThumb(page);
    await Promise.resolve();
    await this.thumbsDone;
  }

  private drawThumbs(): void {
    const workers = [this.thumbsDone];
    for (let spare = Math.min(THUMB_WORKERS - this.thumbWorkers, this.thumbsWanted.size); spare > 0; spare--) workers.push(this.thumbWorker());
    this.thumbsDone = Promise.all(workers).then(() => {});
  }

  private async thumbWorker(): Promise<void> {
    this.thumbWorkers++;
    for (let [page] = this.thumbsWanted; page !== undefined; [page] = this.thumbsWanted) {
      this.thumbsWanted.delete(page);
      await this.loadThumb(page);
    }
    this.thumbWorkers--;
  }

  private async loadThumb(page: number): Promise<void> {
    const { docId, paper, themeDark: dark } = this;
    if (!docId) return;
    const rev = this.rev(page);
    this.thumbsInFlight.add(page);
    try {
      await this.removing;
      const thumb = parseThumb(await this.services.engine.request("renderThumbnail", { docId, page, maxPx: THUMB_WIDTH, theme: engineTheme(paper, dark), ...this.onPaper() }));
      if (docId !== this.docId || paper !== this.paper || dark !== this.themeDark || !thumb) return;
      const old = this.thumbs.get(page)?.path;
      if (old && old !== thumb.path) this.looseThumbs.push(old);
      this.thumbs.delete(page);
      this.thumbs.set(page, thumb);
      if (rev === this.rev(page)) this.thumbsStale.delete(page);
      for (const dropped of trimOldest(this.thumbs, THUMB_CACHE)) if (dropped.path) this.looseThumbs.push(dropped.path);
      this.thumbPaint ??= this.services.defer(() => {
        this.thumbPaint = null;
        this.changed();
      }, THUMB_PAINT_MS);
    } catch {
      return;
    } finally {
      this.thumbsInFlight.delete(page);
      this.releaseFiles();
    }
  }

  setPaper(paper: Paper): void {
    if (paper === this.paper) return;
    this.paper = paper;
    this.holdPixels(null);
    this.baseRev++;
    for (let page = 0; page < this.sizes.length; page++) this.thumbsStale.add(page);
    this.sentSignature = "";
    this.registry.savePrefs({ paper });
    this.repaint();
    this.changed();
  }

  hoverSidebar(over: boolean): void {
    if (this.overSidebar === over) return;
    this.overSidebar = over;
    this.changed();
  }

  get keepsStill(): boolean {
    return (this.covered || (this.overSidebar && this.sidebarOpen)) && this.layout().width <= this.viewport.width;
  }

  toggleSidebar(): void {
    this.overSidebar = false;
    this.openSide(!this.sidebarOpen);
    this.registry.savePrefs({ sidebarOpen: this.sidebarOpen });
    this.changed();
  }

  private holdRead(page: number, share: number): void {
    if (this.drawsText) {
      this.followRead();
      return;
    }
    this.aimRead(page);
    if (share <= 0) return;
    this.readTop = this.pageTop(page) + share * (this.knownHeight(page) ?? this.guessHeight(page));
    this.readTarget = { top: this.readTop, nonce: this.readTarget.nonce + 1 };
    this.followRead();
  }

  private openSide(open: boolean): void {
    if (this.sidebarOpen === open) return;
    if (this.mode === "read" || !this.sizes.length || this.viewport.width <= 0) {
      const { page } = this;
      const fit = readColumn(this.beside);
      const share = (this.readTop - this.pageTop(page)) / Math.max(1, this.knownHeight(page) ?? this.guessHeight(page));
      this.sidebarOpen = open;
      this.cachedLayout = null;
      if (this.mode === "read" && this.flow && readColumn(this.beside) !== fit) this.holdRead(page, share);
      return;
    }
    this.glideZoom(() => {
      const at = { x: this.middle, y: this.inset };
      const { page, point } = toPage(this.layout(), { x: this.scroll.x + at.x, y: this.scroll.y + at.y });
      this.sidebarOpen = open;
      if (this.zoomMode !== "custom") this.zoom = this.fitZoom(this.zoomMode, this.page);
      this.cachedLayout = null;
      const to = toView(this.layout(), page, point);
      this.scrollTo({ x: to.x - this.middle, y: to.y - at.y });
    });
  }

  setSidebarTab(tab: SidebarTab): void {
    this.sidebarTab = tab;
    this.openSide(true);
    if (tab === "outline" && this.outline === null) void this.loadOutline(false);
    if (tab === "notes") void this.loadAnnots();
    if (tab === "info" && this.info && this.info.attachments > 0 && !this.attachments.length) void this.loadAttachments();
    this.changed();
  }

  setTool(tool: Tool): void {
    this.flushNudge();
    this.dismissNote();
    this.endDrawing();
    this.picker = null;
    if (this.mode === "read" && tool !== "select") void this.setMode("page");
    this.tool = this.tool === tool && tool !== "select" ? "select" : tool;
    if (isShapeTool(this.tool) || this.tool === "polygon" || this.tool === "ink" || this.tool === "marker" || this.tool === "text" || this.tool === "eraser") this.sketching = true;
    else if (this.tool !== "select" && this.tool !== "hand") this.sketching = false;
    this.stroke = null;
    this.drag = null;
    this.draft = null;
    this.fieldEdit = null;
    if (this.tool !== "select" && this.tool !== "signature") this.selectedAnnot = null;
    if (this.tool !== "select" && this.tool !== "highlight" && this.tool !== "underline" && this.tool !== "strikeout" && this.tool !== "hand") this.selection = null;
    this.changed();
  }

  toggleSketching(): void {
    if (!this.sketching) {
      this.setTool("select");
      this.sketching = true;
    } else {
      this.sketching = false;
      this.setTool("select");
    }
    this.changed();
  }

  togglePicker(subject: PickerFor): void {
    this.picker = this.picker?.subject === subject ? null : { subject, hex: null };
    this.changed();
  }

  typeHex(hex: string | null): void {
    if (this.picker) this.picker = { ...this.picker, hex };
    this.changed();
  }

  pickedColor(subject: PickerFor): string {
    if (subject === "mark") return this.color;
    if (subject === "selected") return this.selectedAnnot?.color ?? this.color;
    const style = this.selectedAnnot?.style;
    if (subject === "stroke") return this.draft?.look?.color ?? style?.stroke ?? this.inkColor;
    return (style ? style.fill : this.fillColor) || "#ffc9c9";
  }

  pickColor(subject: PickerFor, color: string, done: boolean): void {
    if (subject === "mark") {
      if (done) this.setColor(color);
      else {
        this.color = color;
        this.changed();
      }
    } else if (subject === "selected") {
      if (done) void this.recolorSelected(color);
    } else if (done) this.applyStyle(subject === "stroke" ? { stroke: color } : { fill: color });
    else this.previewStyle(subject === "stroke" ? { stroke: color } : { fill: color });
  }

  get bars(): "one" | "two" {
    return this.registry.prefs.bars;
  }

  get toolbarEdge(): Edge {
    return this.registry.prefs.toolbarPosition;
  }

  get still(): boolean {
    return this.services.stillness?.() ?? false;
  }

  get foot(): number {
    const { tool } = this;
    const under = this.toolbarEdge === "bottom" && this.bars === "two" && this.mode === "page" && (this.sketching || tool === "highlight" || tool === "underline" || tool === "strikeout");
    return TOP_INSET - this.inset + (under ? BAR.drop : 0);
  }

  makeRoom(atOnce = false): void {
    const wanted = this.toolbarEdge === "top" ? TOP_INSET : 0;
    if (this.easing !== null) this.services.cancel(this.easing);
    this.easing = null;
    if (this.inset === wanted) return;
    const atTop = this.scroll.y <= 1 - this.inset;
    const shows = wanted < this.inset ? this.scroll.y < 0 : atTop;
    const still = atOnce || !shows || this.mode === "read" || this.status !== "ready";
    const step = Math.sign(wanted - this.inset) * Math.max(1, Math.ceil(Math.abs(wanted - this.inset) * 0.28));
    this.inset = still ? wanted : this.inset + step;
    if (this.status === "ready" && this.mode === "page") this.moveTo({ x: this.scroll.x, y: atTop ? -this.inset : this.scroll.y });
    if (this.inset !== wanted) this.easing = this.services.defer(() => this.makeRoom(), 16);
  }

  toggleBars(): void {
    this.registry.savePrefs({ bars: this.bars === "one" ? "two" : "one" });
    this.changed();
  }

  toggleLock(): void {
    this.toolLocked = !this.toolLocked;
    this.changed();
  }

  strokeLook(): { color: string; width: number; opacity: number } {
    return this.tool === "marker" ? { color: this.color, ...MARKER } : { color: this.inkColor, width: this.inkWidth, opacity: this.inkOpacity };
  }

  private finishTool(): void {
    if (!this.toolLocked) this.tool = "select";
  }

  startImage(path: string): void {
    this.setTool("select");
    this.selectedAnnot = null;
    this.selection = null;
    this.tool = "image";
    this.sketching = true;
    const layout = this.layout();
    const { page, point } = toPage(layout, { x: this.scroll.x + this.middle, y: this.scroll.y + this.viewport.height / 2 });
    this.imageGhost = { path, page, at: point, from: null };
    this.changed();
  }

  canFill(): boolean {
    return keepsStyle(this.skills);
  }

  drawStyle(): DrawStyle {
    return { stroke: this.inkColor, fill: this.canFill() ? this.fillColor : "", width: this.inkWidth, line: this.strokeStyle, edges: this.edges, opacity: this.inkOpacity };
  }

  applyStyle(asked: StylePatch): void {
    const worn = this.styleBefore ?? this.selectedAnnot?.style ?? null;
    this.styleBefore = null;
    const patch: StylePatch = worn ? (Object.fromEntries(Object.entries(asked).filter(([key, value]) => worn[key as keyof StylePatch] !== value)) as StylePatch) : asked;
    this.previewStyle(asked);
    this.styleBefore = null;
    this.registry.savePrefs({ inkColor: this.inkColor, fillColor: this.fillColor, inkWidth: this.inkWidth, strokeStyle: this.strokeStyle, edges: this.edges, inkOpacity: this.inkOpacity });
    if (Object.keys(patch).length) void this.restyleSelected(patch);
    this.changed();
  }

  previewStyle(patch: StylePatch): void {
    if (patch.stroke !== undefined) this.inkColor = patch.stroke;
    if (patch.fill !== undefined) this.fillColor = patch.fill;
    if (patch.width !== undefined) this.inkWidth = Math.max(0.5, Math.min(32, patch.width));
    if (patch.line !== undefined) this.strokeStyle = patch.line;
    if (patch.edges !== undefined) this.edges = patch.edges;
    if (patch.fontSize !== undefined) this.textSize = patch.fontSize;
    if (patch.opacity !== undefined) this.inkOpacity = Math.max(0.1, Math.min(1, patch.opacity));
    if (this.styleText({ ...(patch.fontSize === undefined ? {} : { size: patch.fontSize }), ...(patch.stroke === undefined ? {} : { color: patch.stroke }), ...(patch.opacity === undefined ? {} : { opacity: this.inkOpacity }) })) return;
    const current = this.selectedAnnot;
    if (current?.style) {
      this.styleBefore ??= current.style;
      this.grasp();
      this.selectedAnnot = this.dressed(current, { ...current.style, ...patch });
    }
    this.changed();
  }

  private async restyleSelected(patch: StylePatch): Promise<void> {
    this.flushNudge();
    const current = this.selectedAnnot;
    const style = current?.style;
    if (!current || current.source !== "annot" || !style) return;
    if (!keepsStyle(this.skills)) {
      await this.replaceMark(current, style);
      return;
    }
    const params: Record<string, unknown> = {};
    if (patch.stroke !== undefined) params.color = patch.stroke;
    if (patch.fill !== undefined) params.fillColor = patch.fill || null;
    if (patch.width !== undefined) params.width = style.width;
    if (patch.line !== undefined || (patch.width !== undefined && style.line !== "solid")) params.dash = dashOf(style.line, style.width);
    if (patch.fontSize !== undefined) params.fontSize = patch.fontSize;
    if (patch.fontSize !== undefined && keepsText(this.skills)) params.rect = current.rect;
    if (patch.opacity !== undefined) params.opacity = style.opacity;
    if (patch.edges !== undefined) {
      const { kind: _, ...outline } = wireOutline(style.shape, innerRect(current.rect, style), style.edges);
      Object.assign(params, outline);
    }
    if (!Object.keys(params).length) return;
    if (patch.stroke !== undefined) this.annots = this.annots.map((entry) => (entry.id === current.id ? { ...entry, color: patch.stroke ?? entry.color } : entry));
    const result = await this.landUnder(current, "restyle", { page: current.page, index: current.index, ...params });
    if (result) this.madeLooks.set(current.id, style);
  }

  contentsOf(id: string): string {
    return (this.annots.find((entry) => entry.id === id)?.contents ?? "").replace(/\r\n?/g, "\n");
  }

  private sizeOf(page: number): Size {
    return this.sizes[page] ?? { w: 612, h: 792 };
  }

  private dressed(current: SelectedAnnot, style: MarkStyle): SelectedAnnot {
    const next = { ...current, style, color: style.stroke };
    const before = current.style?.fontSize;
    if (style.shape !== "text" || !style.fontSize || !before || style.fontSize === before) return next;
    const text = this.contentsOf(current.id);
    const { rect } = boxOfText(text, style.fontSize, { x: current.rect.x, y: current.rect.y }, keptRoom(current.rect, text, before, this.sizeOf(current.page)), this.sizeOf(current.page));
    return { ...next, rect, rects: [rect], originalRect: { ...rect } };
  }

  private markOf(current: Pick<SelectedAnnot, "id" | "source" | "page" | "index">, rect: Rect): Lifted {
    return { id: current.id, page: current.page, rect, index: current.index, image: current.source === "image" };
  }

  private tileScale(): number {
    return this.currentScale() / 256;
  }

  private learnSelected(): void {
    const { selectedAnnot: current, draft } = this;
    if (!drawsWithout(this.skills) || this.waiting > 0) return;
    const typed = draft?.kind === "text" ? this.annots.find((entry) => entry.id === draft.annotId) : null;
    const rect = typed && unionRect(typed.rects);
    if (typed && rect) {
      const mark = this.markOf({ id: typed.id, source: "annot", page: typed.page, index: typed.index }, rect);
      if (this.draftHold) this.lifts.learn(mark, this.rev(typed.page), this.tileScale());
      else this.draftHold = this.lifts.grip(mark, this.rev(typed.page), this.tileScale());
      return;
    }
    if (!current || !canMove(current.kind) || current.mode !== "idle" || this.hold) return;
    this.lifts.learn(this.markOf(current, current.originalRect), this.rev(current.page), this.tileScale());
  }

  private async drawLift(mark: Lifted, rev: number, scale: number): Promise<Picture | null> {
    const { docId } = this;
    const { page, rect, index } = mark;
    if (!docId || !drawsWithout(this.skills)) return null;
    const { scale: fit, area } = liftArea(rect, this.sizeOf(page), scale);
    const without = mark.image ? { type: "deleteImage", page, imageId: mark.id } : { type: "deleteAnnot", page, index };
    try {
      if (this.waiting > 0) await this.turn;
      if (docId !== this.docId || rev !== this.rev(page)) return null;
      const params = { docId, page, rect: { x: area.x / fit, y: area.y / fit, w: area.w / fit, h: area.h / fit }, scale: fit, pixels: [area.x, area.y, area.w, area.h], theme: engineTheme(this.paper, this.themeDark), ...this.onPaper(), without, object: true };
      const reply = (await this.services.engine.request("renderRegion", params)) as { path?: unknown; object?: unknown } | null;
      if (docId !== this.docId || typeof reply?.path !== "string" || typeof reply.object !== "string") return null;
      return { under: reply.path, object: reply.object, scale: fit, area };
    } catch {
      return null;
    }
  }

  private grasp(): Cover | null {
    const current = this.selectedAnnot;
    if (!current || this.copying || !drawsWithout(this.skills)) return null;
    if (this.hold?.id !== current.id) {
      this.letGo();
      this.hold = this.lifts.grip(this.markOf(current, current.originalRect), this.rev(current.page), this.tileScale());
    }
    return this.hold;
  }

  private letGo(): void {
    const { hold } = this;
    this.hold = null;
    if (!hold) return;
    this.lifts.release(hold, null);
    this.settlePage(hold.page);
  }

  private keepGrip(): void {
    const { selectedAnnot: current, draft } = this;
    if (this.hold && (this.hold.id !== current?.id || (current.mode === "idle" && !this.styleBefore && this.nudgeHandle === null))) this.letGo();
    if (this.draftHold && this.draftHold.id !== draft?.annotId) {
      const { page } = this.draftHold;
      this.lifts.release(this.draftHold, null);
      this.draftHold = null;
      this.settlePage(page);
    }
  }

  movesNow(): { cover: Cover | null; object: boolean; ready: boolean } | null {
    const current = this.selectedAnnot;
    if (!current) return null;
    const { rect, originalRect: from, mode } = current;
    const away = rect.x !== from.x || rect.y !== from.y || rect.w !== from.w || rect.h !== from.h;
    const dragged = mode !== "idle" && this.press?.moved === true;
    if (!dragged && !away && !this.styleBefore) return null;
    const cover = this.hold?.id === current.id ? this.hold : null;
    return { cover, object: !this.styleBefore && rect.w === from.w && rect.h === from.h, ready: this.copying || !cover || cover.picture !== null };
  }

  showsPending(entry: PendingOverlay): boolean {
    if (entry.kind !== "lifted") return true;
    if (entry.cover === this.hold ? this.movesNow() !== null : entry.cover === this.draftHold) return false;
    return this.pendingOverlays.findLast((other) => other.kind === "lifted" && other.cover === entry.cover) === entry;
  }

  private async landUnder(current: SelectedAnnot, op: Edit, params: Record<string, unknown>): Promise<EditResult | null> {
    const cover = this.hold?.id === current.id ? this.hold : drawsWithout(this.skills) ? this.lifts.grip(this.markOf(current, current.originalRect), this.rev(current.page), this.tileScale()) : null;
    this.hold = null;
    return this.landOn(cover, current.page, { rect: current.rect, style: current.style, text: this.contentsOf(current.id), moved: op === "moveAnnot" }, () => opsFor({ type: op, ...params }, this.skills));
  }

  private async landOn(cover: Cover | null, page: number, look: { rect: Rect; style: MarkStyle | null; text: string; moved: boolean }, build: () => Op[], made: ((result: EditResult) => void) | null = null): Promise<EditResult | null> {
    const { style } = look;
    const overlay: PendingOverlay | null = cover ? { ...this.newOverlay(page), kind: "lifted", cover, ...look } : style ? { ...this.newOverlay(page), kind: "mark", ...look, style } : null;
    const result = await this.requestUnder(overlay, page, build, false, made);
    if (cover) this.lifts.release(cover, result ? this.rev(page) : null);
    if (cover && result) this.settlePage(page);
    return result;
  }

  private async loadStyle(): Promise<void> {
    const docId = this.docId;
    const current = this.selectedAnnot;
    if (!docId || !current || current.source !== "annot" || !(isDrawn(current.kind) || current.kind === "freetext")) return;
    const ticket = this.annotTicket;
    if (current.style || !keepsStyle(this.skills)) return;
    let style: MarkStyle;
    try {
      style = parseMarkStyle(await this.services.engine.request("annotStyle", { docId, page: current.page, index: current.index }));
    } catch {
      return;
    }
    const now = this.selectedAnnot;
    if (docId !== this.docId || ticket !== this.annotTicket || !now || now.id !== current.id || now.mode !== "idle") return;
    this.selectedAnnot = { ...now, style, ends: isStraight(style.shape) ? style.strokes[0] ?? [] : [], color: style.stroke };
    this.changed();
  }

  nudge(dx: number, dy: number): boolean {
    const current = this.selectedAnnot;
    if (!current || current.mode !== "idle" || !canMove(current.kind)) return false;
    const size = this.sizes[current.page] ?? { w: 612, h: 792 };
    const x = Math.max(0, Math.min(Math.max(0, size.w - current.rect.w), current.rect.x + dx));
    const y = Math.max(0, Math.min(Math.max(0, size.h - current.rect.h), current.rect.y + dy));
    this.grasp();
    this.selectedAnnot = this.carried(current, { ...current.rect, x, y });
    if (this.nudgeHandle !== null) this.services.cancel(this.nudgeHandle);
    this.nudgeHandle = this.services.defer(() => {
      this.nudgeHandle = null;
      this.commitNudge();
    }, NUDGE_MS);
    this.changed();
    return true;
  }

  private flushNudge(): void {
    if (this.nudgeHandle === null) return;
    this.services.cancel(this.nudgeHandle);
    this.nudgeHandle = null;
    this.commitNudge();
  }

  private commitNudge(): void {
    const current = this.selectedAnnot;
    if (!current || (current.rect.x === current.originalRect.x && current.rect.y === current.originalRect.y)) return;
    this.selectedAnnot = { ...current, originalRect: { ...current.rect } };
    void this.moveMark(current);
  }

  private carried(current: SelectedAnnot, rect: Rect): SelectedAnnot {
    const strokes = current.style?.strokes.map((stroke) => mapped(stroke, current.rect, rect));
    return { ...current, rect, rects: [rect], ends: mapped(current.ends, current.rect, rect), style: current.style && strokes ? { ...current.style, strokes } : current.style };
  }

  private onGrid(value: number): number {
    const scale = this.tileScale();
    return Math.round(value * scale) / scale;
  }

  startPan(x: number, y: number): void {
    if (this.tool !== "hand" || this.services.now() < this.suppressCanvasUntil) return;
    this.pan = { x, y, scroll: { ...this.scroll }, moved: false };
    this.panning = true;
    this.changed();
  }

  movePan(x: number, y: number): void {
    if (!this.pan) return;
    if (!this.pan.moved && Math.hypot(x - this.pan.x, y - this.pan.y) < 4) return;
    this.pan.moved = true;
    this.scrollTo({ x: this.pan.scroll.x - (x - this.pan.x), y: this.pan.scroll.y - (y - this.pan.y) });
  }

  endPan(released = false): void {
    if (!this.pan) return;
    const { x, y, scroll, moved } = this.pan;
    if (released && !moved) {
      const { page, point } = toPage(this.layout(), { x: scroll.x + x, y: scroll.y + y });
      void this.pressLink(page, point);
    }
    this.pan = null;
    this.panning = false;
    this.changed();
  }

  openSignatureTool(): void {
    this.stroke = null;
    this.drag = null;
    this.draft = null;
    this.fieldEdit = null;
    this.selection = null;
    this.selectedAnnot = null;
    this.focusedNote = null;
    this.tool = "signature";
    const page = this.page;
    const size = this.sizes[page] ?? { w: 612, h: 792 };
    const layout = this.layout();
    const rect = pageRect(layout, page);
    const zoom = Math.max(0.1, layout.zoom);
    const viewCenterX = this.scroll.x + this.middle;
    const viewCenterY = this.scroll.y + Math.max(120, this.viewport.height / 2);
    const rawX = this.viewport.width > 0 ? (viewCenterX - rect.x) / zoom - SIGNATURE_WIDTH / 2 : size.w / 2 - SIGNATURE_WIDTH / 2;
    const rawY = this.viewport.height > 0 ? (viewCenterY - rect.y) / zoom - 28 : size.h / 2 - 28;
    const at = {
      x: Math.max(16, Math.min(Math.max(16, size.w - SIGNATURE_WIDTH - 16), rawX)),
      y: Math.max(16, Math.min(Math.max(16, size.h - 72), rawY)),
    };
    this.signatureSheet = { page, at };
    this.changed();
  }

  setColor(color: string): void {
    this.color = color;
    this.registry.savePrefs({ color });
    this.changed();
  }

  setInkColor(inkColor: string): void {
    this.inkColor = inkColor;
    this.registry.savePrefs({ inkColor });
    this.changed();
  }

  setInkWidth(inkWidth: number): void {
    this.inkWidth = Math.max(0.5, Math.min(32, inkWidth));
    this.registry.savePrefs({ inkWidth: this.inkWidth });
    this.changed();
  }

  setInkOpacity(inkOpacity: number): void {
    this.inkOpacity = Math.max(0.15, Math.min(1, inkOpacity));
    this.registry.savePrefs({ inkOpacity: this.inkOpacity });
    this.changed();
  }

  setTextSize(size: number): void {
    this.textSize = Math.max(8, Math.min(48, size));
    this.changed();
  }

  async loadOutline(generate: boolean): Promise<void> {
    const docId = this.docId;
    if (!docId || this.outlineLoading) return;
    this.outlineLoading = true;
    this.changed();
    try {
      const result = await this.services.engine.request("outline", generate ? { docId, generate: true } : { docId }, { timeoutMs: 120000 });
      if (docId === this.docId) this.outline = parseOutline(result);
    } catch (error) {
      if (docId === this.docId) {
        this.outline = this.outline ?? [];
        if (generate) this.fail("edit", "Couldn't generate an outline", error, false);
      }
    } finally {
      this.outlineLoading = false;
      this.changed();
    }
  }

  async loadAnnots(): Promise<void> {
    const docId = this.docId;
    if (!docId) return;
    const ticket = this.annotTicket;
    try {
      const result = await this.services.engine.request("annots", { docId });
      if (docId === this.docId && ticket === this.annotTicket) {
        this.annots = parseAnnots(result);
        this.asked.clear();
        this.keepLooks();
        const drawn = new Set(this.annots.filter((annot) => !isTextMark(annot.kind) && !isPin(annot.kind)).map((annot) => annot.id));
        for (const id of [...this.signatureVisuals.keys()]) if (!drawn.has(id)) this.signatureVisuals.delete(id);
        this.followSelected();
        this.changed();
      }
    } catch {
      return;
    }
  }

  private keepLooks(): void {
    if (!this.madeLooks.size) return;
    for (const annot of this.annots) {
      const look = this.madeLooks.get(annot.id);
      const rect = look && unionRect(annot.rects);
      if (rect) this.looks.set(lookKey(annot.page, rect), look);
    }
    this.madeLooks.clear();
    trimOldest(this.looks, LOOKS_KEPT);
  }

  private async replaceMark(current: SelectedAnnot, style: MarkStyle): Promise<void> {
    const { page, id, rect } = current;
    const cover = this.hold?.id === id ? this.hold : drawsWithout(this.skills) ? this.lifts.grip(this.markOf(current, current.originalRect), this.rev(page), this.tileScale()) : null;
    this.hold = null;
    const result = await this.landOn(
      cover,
      page,
      { rect, style, text: this.contentsOf(id), moved: false },
      () => {
        const at = this.currentId(id);
        const mark = markOp(page, style, rect, this.annots.find((entry) => entry.id === at)?.contents ?? "");
        const index = parseAnnotIndex(at);
        return mark && index !== null ? [{ type: "deleteAnnot", page, index }, ...opsFor(mark, this.skills)] : [];
      },
      this.became(id, style),
    );
    if (result) this.changed();
  }

  private became(id: string, style: MarkStyle): (result: EditResult) => void {
    return (result) => {
      const index = parseAnnotIndex(result.annotId);
      if (!result.annotId || index === null) return;
      if (result.annotId !== id) this.renamed.set(id, result.annotId);
      this.madeLooks.set(result.annotId, style);
      const selected = this.selectedAnnot;
      if (selected?.id === id) this.selectedAnnot = { ...selected, id: result.annotId, index };
    };
  }

  private currentId(id: string): string {
    let at = id;
    for (let hops = 0; hops < 64; hops++) {
      const next = this.renamed.get(at);
      if (next === undefined) return at;
      this.renamed.delete(at);
      at = next;
    }
    return at;
  }

  private followSelected(): void {
    const current = this.selectedAnnot;
    if (!current || current.source !== "annot" || current.mode !== "idle" || this.nudgeHandle !== null) return;
    const annot = this.annots.find((entry) => entry.id === current.id);
    if (!annot) return;
    const rect = unionRect(annot.rects) ?? current.rect;
    this.selectedAnnot = { ...current, rect: { ...rect }, originalRect: { ...rect }, rects: annot.rects };
    this.learnSelected();
    void this.loadStyle();
  }

  async loadLayers(): Promise<void> {
    const docId = this.docId;
    if (!docId) return;
    try {
      const result = await this.services.engine.request("layers", { docId });
      if (docId === this.docId) {
        this.layers = parseLayers(result);
        this.changed();
      }
    } catch {
      return;
    }
  }

  async loadFields(): Promise<void> {
    const docId = this.docId;
    if (!docId) return;
    try {
      const result = await this.services.engine.request("forms", { docId });
      if (docId === this.docId) {
        this.fields = parseFields(result);
        this.changed();
      }
    } catch {
      return;
    }
  }

  async loadAttachments(): Promise<void> {
    const docId = this.docId;
    if (!docId) return;
    try {
      const result = await this.services.engine.request("attachments", { docId });
      if (docId === this.docId) {
        this.attachments = parseAttachments(result);
        this.changed();
      }
    } catch {
      return;
    }
  }

  loadLinks(page: number): Promise<void> {
    const docId = this.docId;
    if (!docId || this.links.has(page)) return Promise.resolve();
    const running = this.linksInFlight.get(page);
    if (running) return running;
    const loading = this.services.engine.request("links", { docId, page }).then(
      (result) => {
        if (this.linksInFlight.get(page) === loading) this.links.set(page, parseLinks(result));
      },
      () => {},
    ).finally(() => {
      if (this.linksInFlight.get(page) === loading) this.linksInFlight.delete(page);
    });
    this.linksInFlight.set(page, loading);
    return loading;
  }

  private opens(link: Link): boolean {
    return link.page !== null || (link.url !== null && linkTarget(link.url, this.url) !== null);
  }

  private linkAt(page: number, point: Point): Link | null {
    const links = (this.links.get(page) ?? []).filter((entry) => this.opens(entry));
    return lastWhere(links, (entry) => inside(point, entry.rect)) ?? lastWhere(links, (entry) => inside(point, entry.rect, 1)) ?? null;
  }

  private linkWins(page: number, point: Point, link: Link | null): boolean {
    return link !== null && this.tool === "select" && !this.sketching && this.marksAt(page, point).every((annot) => isDrawn(annot.kind));
  }

  private async pressLink(page: number, point: Point): Promise<boolean> {
    const docId = this.docId;
    await this.loadLinks(page);
    const link = docId === this.docId ? this.linkAt(page, point) : null;
    if (link) await this.followLink(link);
    return link !== null;
  }

  private async pressEmpty(page: number, point: Point): Promise<void> {
    if (!this.links.has(page) && (await this.pressLink(page, point))) return;
    await this.pickPlaced(page, point);
  }

  async toggleLayer(id: string): Promise<void> {
    const docId = this.docId;
    const layer = this.layers.find((entry) => entry.id === id);
    if (!docId || !layer) return;
    const visible = !layer.visible;
    this.layers = this.layers.map((entry) => (entry.id === id ? { ...entry, visible } : entry));
    this.invalidateAll();
    this.changed();
    try {
      await this.services.engine.request("setLayer", { docId, id: /^\d+$/.test(id) ? Number(id) : id, visible });
      this.invalidateAll();
    } catch (error) {
      this.layers = this.layers.map((entry) => (entry.id === id ? { ...entry, visible: !visible } : entry));
      this.fail("edit", "Couldn't change the layer", error, false);
    }
    this.changed();
  }

  openFind(): void {
    const again = !this.find.open && this.find.query.trim().length > 0;
    this.find = { ...this.find, open: true, focusNonce: this.find.focusNonce + 1 };
    if (!this.find.query && this.selection && this.selection.text.length <= 128) this.setQuery(this.selection.text.trim());
    else if (again) this.setQuery(this.find.query);
    this.changed();
  }

  closeFind(): void {
    if (this.findHandle !== null) this.services.cancel(this.findHandle);
    this.findHandle = null;
    this.stopFind();
    this.find = { ...emptyFind(), query: this.find.query, caseSensitive: this.find.caseSensitive, wholeWord: this.find.wholeWord, regex: this.find.regex };
    this.changed();
  }

  private stopFind(): void {
    const { docId } = this;
    if (docId && this.find.searchId !== null && !this.find.done) void this.services.engine.request("cancelFind", { docId }).catch(() => {});
  }

  setQuery(query: string): void {
    this.stopFind();
    this.find = { ...this.find, query, searchId: null, done: !query.trim() };
    if (this.findHandle !== null) this.services.cancel(this.findHandle);
    this.findHandle = this.services.defer(() => {
      this.findHandle = null;
      void this.search();
    }, FIND_DEBOUNCE);
    this.changed();
  }

  toggleFindOption(option: "caseSensitive" | "wholeWord" | "regex"): void {
    this.find = { ...this.find, [option]: !this.find[option] };
    void this.search();
    this.changed();
  }

  async search(): Promise<void> {
    const docId = this.docId;
    const query = this.find.query;
    const searchId = ++this.searchCounter;
    if (!docId || !query.trim()) {
      this.find = { ...this.find, searchId: null, matches: [], active: -1, scanned: 0, total: 0, done: true };
      this.changed();
      return;
    }
    if (this.find.regex) {
      try {
        new RegExp(query);
      } catch {
        this.find = { ...this.find, searchId: null, matches: [], active: -1, done: true };
        this.changed();
        return;
      }
    }
    this.find = { ...this.find, searchId, matches: [], active: -1, scanned: 0, total: this.sizes.length, done: false };
    this.changed();
    try {
      const result = (await this.services.engine.request("find", {
        docId,
        searchId,
        query,
        caseSensitive: this.find.caseSensitive,
        wholeWord: this.find.wholeWord,
        regex: this.find.regex,
        startPage: this.page,
      })) as { searchId?: number | string } | null;
      if (this.find.searchId === searchId && result && result.searchId !== undefined && result.searchId !== searchId) {
        this.find = { ...this.find, searchId: result.searchId };
      }
    } catch (error) {
      if (this.find.searchId === searchId) {
        this.find = { ...this.find, done: true };
        this.fail("find", "Couldn't search this PDF", error, false);
      }
    }
  }

  takeFind(event: FindProgress): void {
    if (event.docId !== this.docId || this.find.searchId === null || String(event.searchId) !== String(this.find.searchId)) return;
    const { matches } = this.find;
    let active = addMatches(matches, parseFindMatches(event.matches), this.find.active);
    const first = active < 0 && matches.length > 0;
    if (first) {
      const at = firstMatchFrom(matches, this.page);
      active = at < matches.length ? at : 0;
    }
    this.find = { ...this.find, active, scanned: event.scanned ?? this.find.scanned, total: event.total ?? this.find.total, done: !!event.done };
    if (first) this.revealMatch();
    this.changed();
  }

  stepMatch(direction: 1 | -1): void {
    const count = this.find.matches.length;
    if (!count) {
      if (this.find.query && this.find.searchId === null) void this.search();
      return;
    }
    this.find = { ...this.find, active: (this.find.active + direction + count) % count };
    this.revealMatch();
    this.changed();
  }

  private revealMatch(): void {
    this.travel(() => this.showMatch(), "find");
  }

  private showMatch(): void {
    const match = this.find.matches[this.find.active];
    if (!match) return;
    const rect = match.rects[0] ?? { x: 0, y: 0, w: 1, h: 1 };
    const layout = this.layout();
    this.page = match.page;
    this.scrollTo(revealScroll(layout, match.page, rect, this.scroll, [this.viewport.width, this.viewport.height], this.side));
  }

  isPressing(): boolean {
    return this.press !== null && this.press.moved;
  }

  private lookOf(annot: Annot): MarkStyle | null {
    const rect = unionRect(annot.rects);
    const look = this.madeLooks.get(annot.id) ?? (rect ? this.looks.get(lookKey(annot.page, rect)) : undefined);
    if (!look) return null;
    const near = [1, 3, 5].every((at) => Math.abs(Number.parseInt(look.stroke.slice(at, at + 2), 16) - Number.parseInt(annot.color.slice(at, at + 2), 16)) < 4);
    return near || annot.kind === "freetext" ? look : { ...look, stroke: annot.color };
  }

  private marksAt(page: number, point: Point, accept?: (annot: Annot) => boolean): Annot[] {
    return annotsAt(this.shownOn(page), page, point, this.layout().zoom, accept, (annot) => this.lookOf(annot));
  }

  private isUnsure(annot: Annot, point: Point): boolean {
    return hitOf(annot, point, this.layout().zoom, this.lookOf(annot)) === "maybe";
  }

  private wordAt(page: number, point: Point): boolean {
    const text = this.texts.get(page);
    return !!text && wordsUnder(text, { x: point.x - 0.5, y: point.y - 0.5, w: 1, h: 1 }).length > 0;
  }

  private holds(selected: SelectedAnnot, point: Point): boolean {
    if (!inside(point, selected.rect, isDrawn(selected.kind) ? 8 / Math.max(0.25, this.layout().zoom) : 0)) return false;
    const annot = this.shownAnnot(selected.id);
    if (!annot || !isDrawn(selected.kind)) return true;
    const own = { ...annot, rects: [selected.rect] };
    const hit = hitOf(own, point, this.layout().zoom, selected.style ?? this.lookOf(annot));
    if (hit === "edge") return true;
    const [top] = this.marksAt(selected.page, point, (entry) => entry.id !== selected.id || hit === "body");
    if (top && top.id !== selected.id) return false;
    return hit === "body" || (hit === "maybe" && !this.wordAt(selected.page, point) && !this.linkAt(selected.page, point));
  }

  private learnLift(page: number, point: Point): void {
    if (this.lifts.busy || !drawsWithout(this.skills) || this.waiting > 0 || this.tool !== "select") return;
    const [annot] = this.marksAt(page, point, (entry) => canMove(entry.kind));
    const image = annot ? null : lastWhere(this.placedNow(page)?.images ?? [], (entry) => inside(point, entry.rect));
    const mark = annot ? this.markOf({ id: annot.id, source: "annot", page, index: annot.index }, unionRect(annot.rects) ?? annot.rects[0]) : image ? this.markOf({ id: image.id, source: "image", page, index: 0 }, image.rect) : null;
    if (mark && mark.id !== this.selectedAnnot?.id) this.lifts.learn(mark, this.rev(page), this.tileScale());
  }

  private learnLooks(page: number, point: Point): void {
    const docId = this.docId;
    if (!docId || !keepsStyle(this.skills)) return;
    const ticket = this.annotTicket;
    for (const annot of this.shownOn(page)) {
      const rect = unionRect(annot.rects);
      if (!rect || !(isDrawn(annot.kind) || annot.kind === "freetext") || !inside(point, rect, 8) || this.lookOf(annot) || this.asked.has(annot.id)) continue;
      this.asked.add(annot.id);
      void this.services.engine.request("annotStyle", { docId, page, index: annot.index }).then((reply) => {
        if (docId === this.docId && ticket === this.annotTicket) this.looks.set(lookKey(page, rect), parseMarkStyle(reply));
      }, () => {});
    }
  }

  private selectionOf(annot: Annot, mode: SelectedAnnot["mode"], startPoint: Point): SelectedAnnot {
    const visual = this.signatureVisuals.get(annot.id);
    const rect = unionRect(annot.rects) ?? { x: 0, y: 0, w: 1, h: 1 };
    const look = visual ? null : this.lookOf(annot);
    return {
      id: annot.id,
      source: "annot",
      kind: visual ? "signature" : annot.kind,
      page: annot.page,
      index: annot.index,
      rects: annot.rects,
      rect: { ...rect },
      originalRect: { ...rect },
      mode,
      startPoint,
      strokes: visual?.strokes ?? [],
      text: visual?.text ?? null,
      color: visual?.color ?? annot.color ?? "#1c1c24",
      path: null,
      handle: null,
      style: look,
      ends: look && isStraight(look.shape) ? look.strokes[0] ?? [] : [],
    };
  }

  private otherSelection(source: "image" | "redaction", id: string, page: number, index: number, rects: Rect[], mode: SelectedAnnot["mode"], startPoint: Point): SelectedAnnot {
    const rect = unionRect(rects) ?? { x: 0, y: 0, w: 1, h: 1 };
    return { id, source, kind: source === "image" ? "image" : "redact", page, index, rects, rect: { ...rect }, originalRect: { ...rect }, mode, startPoint, strokes: [], text: null, color: "#000000", path: this.imagePaths.get(id) ?? null, handle: null, style: null, ends: [] };
  }

  private placedNow(page: number): PlacedMarks | null {
    const placed = this.placed.get(page);
    return placed && placed.rev === this.rev(page) ? placed : null;
  }

  async loadPlaced(page: number): Promise<PlacedMarks | null> {
    const docId = this.docId;
    const known = this.placedNow(page);
    if (known || !docId || !this.skills.methods.has("placed")) return known;
    const rev = this.rev(page);
    let placed: PlacedMarks;
    try {
      placed = parsePlaced(await this.services.engine.request("placed", { docId, page }), rev);
    } catch {
      placed = { rev, images: [], redactions: [] };
    }
    if (docId !== this.docId || rev !== this.rev(page)) return null;
    this.placed.set(page, placed);
    return placed;
  }

  private grabAt(page: number, point: Point): SelectedAnnot | null {
    const signed = (annot: Annot) => this.signatureVisuals.has(annot.id) || grabsAtOnce(annot.kind) || (this.sketching && isDrawn(annot.kind));
    const [annot] = this.marksAt(page, point, signed);
    if (annot) return this.selectionOf(annot, "move", point);
    const image = lastWhere(this.placedNow(page)?.images ?? [], (entry) => inside(point, entry.rect));
    return image && !this.marksAt(page, point).length ? this.otherSelection("image", image.id, page, 0, [image.rect], "move", point) : null;
  }

  private async pickPlaced(page: number, point: Point): Promise<void> {
    const placed = await this.loadPlaced(page);
    if (!placed || this.selectedAnnot || this.draft || this.press || this.selection) return;
    const image = lastWhere(placed.images, (entry) => inside(point, entry.rect));
    const redaction = lastWhere(placed.redactions, (entry) => entry.rects.some((rect) => inside(point, rect)));
    if (image) this.selectedAnnot = this.otherSelection("image", image.id, page, 0, [image.rect], "idle", point);
    else if (redaction) this.selectedAnnot = this.otherSelection("redaction", `r${redaction.step}`, page, redaction.step, redaction.rects, "idle", point);
    else return;
    this.changed();
  }

  private select(annot: Annot, point: Point): void {
    this.picker = null;
    this.styleBefore = null;
    this.selectedAnnot = this.selectionOf(annot, "idle", point);
    this.selection = null;
    this.changed();
    this.learnSelected();
    void this.loadStyle();
    if (isDrawn(annot.kind)) void this.loadText(annot.page);
  }

  private pickMark(page: number, point: Point): boolean {
    const hits = this.marksAt(page, point, (annot) => (!annot.resolved || !isPin(annot.kind)) && (!this.isUnsure(annot, point) || !this.wordAt(page, point)));
    const again = hits.findIndex((annot) => annot.id === this.lastNote);
    this.lastNote = null;
    const annot = hits[again >= 0 ? (again + 1) % hits.length : 0];
    if (!annot) return false;
    if (hasNote(annot)) {
      this.openNote(annot.id);
      if (isPin(annot.kind)) return true;
    }
    this.select(annot, point);
    return true;
  }

  selectMark(id: string): void {
    const annot = this.shownAnnot(id);
    if (!annot) return;
    this.dismissNote();
    if (hasNote(annot)) this.openNote(id);
    if (isPin(annot.kind)) this.selectedAnnot = null;
    else this.select(annot, { x: 0, y: 0 });
    this.reveal(annot.page, unionRect(annot.rects) ?? { x: 0, y: 0, w: 1, h: 1 });
  }

  private reveal(page: number, rect: Rect): void {
    this.travel(() => this.bring(page, rect));
  }

  private bring(page: number, rect: Rect): void {
    if (this.mode === "read") void this.setMode("page");
    const target = rectToView(this.layout(), page, rect);
    const { width, height } = this.viewport;
    const away = target.y < this.scroll.y + this.inset + GAP || target.y + target.h > this.scroll.y + height - this.foot - GAP;
    const aside = target.x < this.scroll.x + this.side || target.x + target.w > this.scroll.x + width;
    if (away || aside) this.scrollTo({ x: aside ? target.x + target.w / 2 - this.middle : this.scroll.x, y: away ? target.y - height / 3 : this.scroll.y });
    this.changed();
  }

  hover(page: number, point: Point): void {
    this.learnLooks(page, point);
    this.learnLift(page, point);
    const [annot] = this.marksAt(page, point, (entry) => hasNote(entry) && !entry.resolved);
    this.hoverNote(annot?.id ?? null);
    const link = this.tool === "select" && !annot && this.linkAt(page, point) !== null;
    if (link === this.hoveredLink) return;
    this.hoveredLink = link;
    this.changed();
  }

  hoverNote(id: string | null): void {
    if (this.hoveredNote === id) return;
    this.hoveredNote = id;
    this.changed();
  }

  openNote(id: string, write = false): void {
    const annot = this.annots.find((entry) => entry.id === id);
    if (!annot) return;
    if (this.draft && this.draft.annotId !== id) void this.commitDraft();
    this.focusedNote = id;
    this.selection = null;
    const from = annot.rects[0] ?? { x: 0, y: 0 };
    if (write && annot.kind === "freetext") {
      this.openText(id);
      return;
    }
    if (write) this.draft = { kind: "note", page: annot.page, at: { x: from.x, y: from.y }, text: annot.contents, annotId: id, rects: [] };
    this.changed();
  }

  dismissNote(): void {
    if (this.draft) void this.commitDraft();
    if (this.focusedNote === null) return;
    this.focusedNote = null;
    this.changed();
  }

  private handleUnder(current: SelectedAnnot, point: Point): SelectedAnnot["handle"] {
    if (!canResize(current.kind)) return null;
    const reach = (current.kind === "freetext" ? 7 : 10) / Math.max(0.25, this.layout().zoom);
    return handleAt(current.rect, handlesFor(current.kind, current.ends.length > 1), current.ends, point, reach);
  }

  pressDesk(): void {
    const now = this.services.now();
    if (now < this.suppressCanvasUntil || now - this.canvasPressAt < 80) return;
    if (this.drop) this.closeDrop();
    if (this.selectedAnnot || this.focusedNote || this.draft || this.fieldEdit) this.settleSelection();
  }

  pointerDown(input: PointerInput): void {
    if (this.status !== "ready") return;
    if (this.services.now() < this.suppressCanvasUntil) return;
    this.canvasPressAt = this.services.now();
    this.yieldScroll();
    if (this.drop) {
      this.closeDrop();
      return;
    }
    if (this.gesture) this.settleZoom();
    if (this.tool === "hand") return;
    this.flushNudge();
    const { page, point } = input;
    if (this.draft?.kind === "text" && this.draft.page === page) {
      const box = this.textBox();
      if (box && inside(point, box.rect, 6 / Math.max(0.25, this.layout().zoom))) {
        this.press = { page, at: point, moved: false, link: null, clickCount: input.clickCount };
        this.pointText(point, input.shift);
        const typed = this.typed();
        if (typed && input.clickCount >= 3) this.take({ ...typed, anchor: 0, caret: typed.text.length });
        else if (typed && input.clickCount === 2) this.typeKey({ key: "right", modifiers: { shift: true, control: false, alt: true, platform: false } });
        return;
      }
    }
    if (this.draft && input.clickCount >= 2 && this.services.now() - this.draftedAt < 450) return;
    this.lastNote = this.focusedNote;
    if (this.draft || this.fieldEdit || this.focusedNote) {
      const layout = this.layout();
      const box = this.editorRect(layout);
      if (box) {
        const viewPoint = rectToView(layout, page, { x: point.x, y: point.y, w: 0, h: 0 });
        const padded: Rect = { x: box.x - 10, y: box.y - 10, w: box.w + 20, h: box.h + 20 };
        if (inside({ x: viewPoint.x, y: viewPoint.y + this.inset }, padded)) return;
      }
      const wrote = this.draft !== null || this.fieldEdit !== null;
      this.fieldEdit = null;
      this.press = null;
      this.dismissNote();
      this.changed();
      if (wrote || this.tool !== "select") return;
    }
    if (this.selectedAnnot && (this.tool === "select" || this.tool === "signature")) {
      this.copying = input.alt === true && !!this.selectedAnnot.style;
      if (this.selectedAnnot.page === page) {
        const handle = this.handleUnder(this.selectedAnnot, point);
        if (handle) {
          this.selectedAnnot = { ...this.selectedAnnot, mode: "resize", handle, startPoint: point, originalRect: { ...this.selectedAnnot.rect } };
          this.grabbed = this.selectedAnnot;
          this.press = { page, at: point, moved: false, link: null, clickCount: input.clickCount };
          this.changed();
          return;
        }
        if (canMove(this.selectedAnnot.kind) && this.holds(this.selectedAnnot, point)) {
          this.selectedAnnot = { ...this.selectedAnnot, mode: "move", startPoint: point, originalRect: { ...this.selectedAnnot.rect } };
          this.grabbed = this.selectedAnnot;
          this.press = { page, at: point, moved: false, link: null, clickCount: input.clickCount };
          this.changed();
          return;
        }
      }
      this.selectedAnnot = null;
      this.changed();
    }
    if (this.tool === "select") {
      void this.loadPlaced(page);
      const grabbed = this.fieldAt(page, point) ? null : this.grabAt(page, point);
      if (grabbed) {
        this.copying = input.alt === true && !!grabbed.style;
        this.styleBefore = null;
        this.selectedAnnot = this.grabbed = grabbed;
        this.selection = null;
        this.learnSelected();
        this.press = { page, at: point, moved: false, link: null, clickCount: input.clickCount };
        this.changed();
        return;
      }
    }
    if (this.tool === "note") {
      const [pin] = this.marksAt(page, point, (annot) => hasNote(annot) && !annot.resolved);
      if (pin) {
        this.press = null;
        this.openNote(pin.id);
        return;
      }
    }
    if (this.tool === "polygon") {
      this.addCorner(page, point, input.clickCount, input.shift);
      return;
    }
    this.press = { page, at: point, moved: false, link: null, clickCount: input.clickCount };
    if (isShapeTool(this.tool)) {
      this.drawing = { page, shape: this.tool, from: point, to: point, style: this.drawStyle() };
      this.changed();
      return;
    }
    if (this.tool === "eraser") {
      this.erasing = { page, indexes: new Set(), images: new Set() };
      void this.loadPlaced(page);
      this.eraseAt(page, point);
      return;
    }
    if (this.tool === "image" && this.imageGhost) {
      this.imageGhost = { ...this.imageGhost, page, at: point, from: point };
      this.changed();
      return;
    }
    if (this.tool === "select") {
      const field = this.fieldAt(page, point);
      if (field) {
        this.press = null;
        this.activateField(field);
        return;
      }
      this.press.link = this.linkAt(page, point);
    }
    if (this.tool === "select" || this.tool === "highlight" || this.tool === "underline" || this.tool === "strikeout") {
      if (input.clickCount >= 2) {
        this.requestSelection(page, point, point, input.clickCount >= 3 ? "line" : "word");
        return;
      }
      if (input.shift && this.selection && this.selection.page === page) {
        this.requestSelection(page, this.selection.anchor, point, "char");
        return;
      }
      if (this.selection) {
        this.selection = null;
        this.changed();
      }
      return;
    }
    if (this.tool === "ink" || this.tool === "marker") {
      this.stroke = { page, points: [[point.x, point.y]] };
      this.changed();
      return;
    }
    if (this.tool === "redact") {
      this.drag = { page, from: point, to: point };
      this.changed();
      return;
    }
    if (this.tool === "text") {
      const look = { size: this.textSize, color: this.inkColor, opacity: this.inkOpacity };
      this.draft = { kind: "text", page, at: startAt(point, look.size, this.sizes[page] ?? { w: 612, h: 792 }), text: "", annotId: null, rects: [], caret: 0, anchor: 0, look };
      this.draftedAt = this.services.now();
      this.press = null;
      this.changed();
      return;
    }
    if (this.tool === "signature") {
      this.signatureSheet = { page, at: point };
      this.press = null;
      this.changed();
    }
  }

  private addCorner(page: number, point: Point, clicks: number, straight: boolean): void {
    const drawn = this.corners?.page === page ? this.corners : null;
    const size = this.sizes[page] ?? { w: 612, h: 792 };
    if (!drawn) {
      this.corners = { page, points: [[point.x, point.y]], at: point };
      this.changed();
      return;
    }
    const last = drawn.points[drawn.points.length - 1];
    const at = clampPoint(straight ? constrained("line", { x: last[0], y: last[1] }, point) : point, size);
    const near = (to: [number, number]) => Math.hypot(to[0] - at.x, to[1] - at.y) < 9 / Math.max(0.25, this.layout().zoom);
    if (clicks >= 2 || (drawn.points.length > 2 && near(drawn.points[0]))) {
      if (!near(last) && !near(drawn.points[0])) drawn.points.push([at.x, at.y]);
      this.closePolygon();
      return;
    }
    if (near(last)) return;
    this.corners = { page, points: [...drawn.points, [at.x, at.y]], at };
    this.changed();
  }

  dropCorner(): boolean {
    if (!this.corners) return false;
    const points = this.corners.points.slice(0, -1);
    this.corners = points.length ? { ...this.corners, points } : null;
    this.changed();
    return true;
  }

  closePolygon(): boolean {
    const drawn = this.corners;
    if (!drawn) return false;
    this.corners = null;
    if (drawn.points.length > 2) {
      const { page, points } = drawn;
      const draw = this.drawStyle();
      const style: MarkStyle = { ...draw, shape: "polygon", edges: "sharp", fontSize: null, strokes: [points] };
      this.finishTool();
      void this.addMark(page, style, extentOf(points));
    }
    this.changed();
    return true;
  }

  private async addMark(page: number, style: MarkStyle, rect: Rect, contents = ""): Promise<void> {
    const mark = markOp(page, style, rect, contents);
    if (!mark) return;
    const result = await this.requestUnder({ ...this.newOverlay(page), kind: "mark", style, rect, text: contents }, page, () => opsFor(mark, this.skills));
    this.remember(result, style);
    if (result) this.selectedAnnot = null;
    this.selectMade(result, page);
  }

  private stackOf(current: SelectedAnnot, to: "front" | "back"): Annot[] {
    const met = this.annots.filter((annot) => annot.page === current.page && annot.id !== current.id && annot.rects.some((rect) => meet(rect, current.rect)));
    return met.filter((annot) => (to === "front" ? annot.index > current.index : annot.index < current.index) && !isPin(annot.kind)).sort((a, b) => a.index - b.index);
  }

  private canRedraw(annot: Annot): boolean {
    return !!this.lookOf(annot) && !annot.replies.length;
  }

  canRestack(to: "front" | "back"): boolean {
    const current = this.selectedAnnot;
    const own = current && this.annots.find((annot) => annot.id === current.id);
    if (!current?.style || !own || own.replies.length) return false;
    const met = this.stackOf(current, to);
    return met.length > 0 && (to === "front" || met.every((annot) => this.canRedraw(annot)));
  }

  async restack(to: "front" | "back"): Promise<void> {
    this.flushNudge();
    const current = this.selectedAnnot;
    if (!current?.style || current.mode !== "idle" || !this.canRestack(to)) return;
    if (to === "front") {
      await this.replaceMark(current, current.style);
      return;
    }
    const { page, id } = current;
    const above = this.stackOf(current, "back").map((annot) => ({ id: annot.id, contents: annot.contents, rect: unionRect(annot.rects), look: this.lookOf(annot) }));
    const at = (name: string) => parseAnnotIndex(this.currentId(name));
    let own: number | null = null;
    const result = await this.requestUnder(
      null,
      page,
      () => {
        own = at(id);
        const marks = above.map((entry) => ({ index: at(entry.id), op: entry.look && entry.rect ? markOp(page, entry.look, entry.rect, entry.contents) : null }));
        if (own === null || marks.some(({ index, op }) => index === null || !op)) return [];
        const deletes = marks.map(({ index }) => index as number).sort((a, b) => b - a);
        own -= deletes.filter((index) => index < (own as number)).length;
        return [...deletes.map((index) => ({ type: "deleteAnnot" as const, page, index })), ...marks.flatMap(({ op }) => opsFor(op as Op, this.skills))];
      },
      false,
      (done) => {
        const last = parseAnnotIndex(done.annotId);
        if (last === null || own === null) return;
        above.forEach((entry, place) => {
          const now = `${page}:${last - (above.length - 1 - place)}`;
          if (now !== entry.id) this.renamed.set(entry.id, now);
          if (entry.look) this.madeLooks.set(now, entry.look);
        });
        const now = `${page}:${own}`;
        if (now !== id) this.renamed.set(id, now);
        if (current.style) this.madeLooks.set(now, current.style);
        const selected = this.selectedAnnot;
        if (selected?.id === id) this.selectedAnnot = { ...selected, id: now, index: own };
      },
    );
    if (result) this.changed();
  }

  canDuplicate(): boolean {
    return !!this.selectedAnnot?.style;
  }

  async duplicateSelected(): Promise<void> {
    this.flushNudge();
    const current = this.selectedAnnot;
    if (!current?.style || current.mode !== "idle") return;
    const size = this.sizes[current.page] ?? { w: 612, h: 792 };
    const x = Math.min(Math.max(0, size.w - current.rect.w), current.rect.x + COPY_STEP);
    const y = Math.min(Math.max(0, size.h - current.rect.h), current.rect.y + COPY_STEP);
    const moved = this.carried(current, { ...current.rect, x, y });
    if (moved.style) await this.addMark(current.page, moved.style, moved.rect, this.contentsOf(current.id));
  }

  private async landCopy(current: SelectedAnnot): Promise<void> {
    if (current.style) await this.addMark(current.page, current.style, current.rect, this.contentsOf(current.id));
  }

  private cancelDrag(): void {
    this.press = null;
    this.copying = false;
    this.selectedAnnot = this.grabbed ? { ...this.grabbed, mode: "idle", handle: null } : null;
    this.grabbed = null;
    this.changed();
  }

  pointerMove(input: PointerInput): void {
    if (this.press && !input.pressed) this.pointerUp({ ...input, page: this.press.page, point: this.press.last ?? this.press.at });
    const press = this.press;
    if (this.corners && this.corners.page === input.page) {
      const last = this.corners.points[this.corners.points.length - 1];
      this.corners = { ...this.corners, at: input.shift ? constrained("line", { x: last[0], y: last[1] }, input.point) : input.point };
      this.changed();
      return;
    }
    if (press && this.draft?.kind === "text" && input.pressed) {
      this.pointText(input.point, true);
      return;
    }
    if (!press && !input.pressed) {
      if (this.services.now() - this.suppressedAt > SAME_PRESS_MS) this.suppressCanvasUntil = 0;
      if (this.tool === "image" && this.imageGhost) {
        this.imageGhost = { ...this.imageGhost, page: input.page, at: input.point };
        this.changed();
        return;
      }
      if (this.panning) this.endPan();
      this.hover(input.page, input.point);
    }
    if (!press || !input.pressed || input.page !== press.page) return;
    press.last = input.point;
    if (this.selectedAnnot && this.selectedAnnot.mode !== "idle" && this.selectedAnnot.page === input.page) {
      if (!press.moved && distance(press.at, input.point) < 1.5) return;
      if (!press.moved) this.grasp();
      press.moved = true;
      const size = this.sizes[input.page] ?? { w: 612, h: 792 };
      const orig = this.selectedAnnot.originalRect;
      const dx = input.point.x - this.selectedAnnot.startPoint.x;
      const dy = input.point.y - this.selectedAnnot.startPoint.y;
      const { handle, ends } = this.selectedAnnot;
      if (this.selectedAnnot.mode === "move") {
        const x = Math.max(0, Math.min(Math.max(0, size.w - orig.w), orig.x + this.onGrid(dx)));
        const y = Math.max(0, Math.min(Math.max(0, size.h - orig.h), orig.y + this.onGrid(dy)));
        this.selectedAnnot = this.carried(this.selectedAnnot, { x, y, w: orig.w, h: orig.h });
      } else if ((handle === "from" || handle === "to") && ends.length > 1) {
        const fixed = handle === "from" ? ends[ends.length - 1] : ends[0];
        const anchor = { x: fixed[0], y: fixed[1] };
        const to = clampPoint(input.shift ? constrained("line", anchor, input.point) : input.point, size);
        const next: Array<[number, number]> = handle === "from" ? [[to.x, to.y], fixed] : [fixed, [to.x, to.y]];
        const style = this.selectedAnnot.style;
        this.selectedAnnot = { ...this.selectedAnnot, ends: next, style: style ? { ...style, strokes: [next] } : null };
      } else if (handle && this.selectedAnnot.style?.shape === "text" && this.grabbed?.style?.fontSize) {
        const to = resizedRect(orig, handle, dx, dy, true, size);
        const text = this.contentsOf(this.selectedAnnot.id);
        const box = resizedText(text, { rect: orig, size: this.grabbed.style.fontSize }, handle, to, size);
        this.selectedAnnot = { ...this.selectedAnnot, rect: box.rect, rects: [box.rect], style: { ...this.selectedAnnot.style, fontSize: box.size } };
      } else if (handle) {
        const keeps = this.selectedAnnot.source === "image" || !isDrawn(this.selectedAnnot.kind);
        this.selectedAnnot = this.carried(this.selectedAnnot, resizedRect(orig, handle, dx, dy, keeps !== input.shift, size));
      }
      this.changed();
      return;
    }
    if (!press.moved && distance(press.at, input.point) < Math.max(3, 4 / this.layout().zoom)) return;
    if (!press.moved && this.tool === "select" && press.clickCount <= 1) this.grabPin(press.page, press.at);
    press.moved = true;
    if (this.pinDrag) {
      this.pinDrag = { ...this.pinDrag, at: this.pinSpot(input.page, input.point) };
      this.changed();
      return;
    }
    if (this.drawing) {
      const { from, shape } = this.drawing;
      const size = this.sizes[input.page] ?? { w: 612, h: 792 };
      const to = input.shift && isShapeTool(shape) ? constrained(shape, from, input.point) : input.point;
      this.drawing = { ...this.drawing, to: clampPoint(to, size) };
      this.changed();
      return;
    }
    if (this.erasing) {
      this.eraseAt(input.page, input.point);
      return;
    }
    if (this.imageGhost?.from) {
      this.imageGhost = { ...this.imageGhost, at: input.point };
      this.changed();
      return;
    }
    if ((this.tool === "ink" || this.tool === "marker") && this.stroke) {
      const last = this.stroke.points[this.stroke.points.length - 1];
      if (!last || Math.hypot(last[0] - input.point.x, last[1] - input.point.y) >= 0.75) {
        this.stroke.points.push([input.point.x, input.point.y]);
        this.changed();
      }
      return;
    }
    if (this.tool === "redact" && this.drag) {
      this.drag = { ...this.drag, to: input.point };
      this.changed();
      return;
    }
    if (press.clickCount <= 1 && !this.selectHere(press.page, press.at, input.point)) this.requestSelection(press.page, press.at, input.point, "char");
  }

  pointerUp(input: PointerInput): void {
    this.endPan();
    if (this.press && this.press.page === input.page && distance(this.press.last ?? this.press.at, input.point) >= (this.press.moved ? 0.5 : 6)) this.pointerMove({ ...input, pressed: true });
    const press = this.press;
    this.press = null;
    if (!press) return;
    if (press.moved && (this.selectedAnnot?.mode ?? "idle") === "idle") this.changed();
    if (this.draft?.kind === "text") return;
    if (this.pinDrag) {
      void this.dropPin(this.pinDrag);
      return;
    }
    if (this.selectedAnnot && this.selectedAnnot.mode !== "idle") {
      const current = this.selectedAnnot;
      const straightened = current.handle === "from" || current.handle === "to";
      const changed =
        (straightened && press.moved) ||
        Math.abs(current.rect.x - current.originalRect.x) > 0.5 ||
        Math.abs(current.rect.y - current.originalRect.y) > 0.5 ||
        Math.abs(current.rect.w - current.originalRect.w) > 0.5 ||
        Math.abs(current.rect.h - current.originalRect.h) > 0.5;
      this.selectedAnnot = { ...current, mode: "idle", handle: null, originalRect: { ...current.rect }, rects: changed ? [{ ...current.rect }] : current.rects };
      this.grabbed = null;
      const copies = this.copying && press.moved;
      this.copying = false;
      if (copies) void this.landCopy(current);
      else if (changed) void this.moveMark(current);
      else if (press.clickCount >= 2 && current.kind === "freetext") this.openText(current.id);
      this.changed();
      if (!current.style) void this.loadStyle();
      return;
    }
    if (this.drawing) {
      const sketch = this.drawing;
      this.drawing = null;
      if (press.moved && Math.hypot(sketch.to.x - sketch.from.x, sketch.to.y - sketch.from.y) >= LEAST_SHAPE) void this.addSketch(sketch);
      this.changed();
      return;
    }
    if (this.erasing) {
      void this.commitErase();
      return;
    }
    if (this.imageGhost?.from) {
      const { path, page, from, at } = this.imageGhost;
      this.imageGhost = null;
      this.tool = "select";
      const frame = normalizedRect(from, at);
      void (press.moved && frame.w >= 16 && frame.h >= 16 ? this.placeImageIn(path, page, frame) : this.placeImage(path, page, at));
      return;
    }
    if ((this.tool === "ink" || this.tool === "marker") && this.stroke) {
      const stroke = this.stroke;
      this.stroke = null;
      if (press.moved && input.page === stroke.page) stroke.points.push([input.point.x, input.point.y]);
      if (stroke.points.length >= 2) {
        const look = this.strokeLook();
        void this.editUnder({ ...this.newOverlay(stroke.page), kind: "ink", points: stroke.points, ...look }, "ink", { page: stroke.page, strokes: [stroke.points], ...look }, stroke.page).then((result) =>
          this.remember(result, { shape: "ink", edges: "sharp", stroke: look.color, fill: "", width: look.width, line: "solid", opacity: look.opacity, fontSize: null, strokes: [stroke.points] }),
        );
        return;
      }
      this.changed();
      return;
    }
    if (this.tool === "redact" && this.drag) {
      const drag = input.page === this.drag.page ? { ...this.drag, to: input.point } : this.drag;
      this.drag = null;
      const rect = normalizedRect(drag.from, drag.to);
      if (rect.w >= 2 && rect.h >= 2) {
        void this.editUnder({ ...this.newOverlay(drag.page), kind: "redact", rects: [rect], color: "#000000" }, "redact", { page: drag.page, rects: [rect] }, drag.page);
        return;
      }
      this.changed();
      return;
    }
    const marking = this.tool === "highlight" || this.tool === "underline" || this.tool === "strikeout";
    if (!press.moved && press.clickCount <= 1 && (this.tool === "select" || marking) && !this.linkWins(press.page, press.at, press.link) && this.pickMark(press.page, press.at)) return;
    if (!press.moved && press.link && this.tool === "select") {
      void this.followLink(press.link);
      return;
    }
    if (!press.moved && press.clickCount <= 1 && this.tool === "select") {
      void this.pressEmpty(press.page, press.at);
      return;
    }
    if (this.tool === "note") {
      void this.startNote(press.page, press.at, press.moved);
      return;
    }
    if ((press.moved || press.clickCount >= 2) && (this.tool === "highlight" || this.tool === "underline" || this.tool === "strikeout")) {
      const tool = this.tool;
      if (this.selectLocal) {
        this.selectLocal = null;
        void this.markSelection(tool);
        return;
      }
      void this.flushSelection().then(() => {
        if (this.selection) void this.markSelection(tool);
      });
    }
    this.settleLocal();
  }

  private async startNote(page: number, point: Point, dragged: boolean): Promise<void> {
    if (dragged) {
      await this.flushSelection();
      if (this.selection) this.noteOnSelection();
      return;
    }
    this.openDraft(page, point, []);
    const opened = this.draftedAt;
    const text = await this.loadText(page);
    const rects = text ? wordsUnder(text, { x: point.x - 1, y: point.y - 1, w: 2, h: 2 }) : [];
    if (!this.draft || this.draftedAt !== opened || !rects.length) return;
    this.draft = { ...this.draft, rects };
    this.changed();
  }

  private openDraft(page: number, at: Point, rects: Rect[]): void {
    this.selection = null;
    this.focusedNote = null;
    this.selectedAnnot = null;
    this.draft = { kind: "note", page, at, text: "", annotId: null, rects };
    this.draftedAt = this.services.now();
    this.changed();
  }

  noteOnSelection(): void {
    const selection = this.selection;
    if (!selection?.rects.length) return;
    this.openDraft(selection.page, { x: selection.rects[0].x, y: selection.rects[0].y }, selection.rects);
  }

  private eraseAt(page: number, point: Point): void {
    const erasing = this.erasing;
    if (!erasing || erasing.page !== page) return;
    const before = erasing.indexes.size + erasing.images.size;
    const from = erasing.at ?? point;
    const steps = Math.max(1, Math.ceil(Math.hypot(point.x - from.x, point.y - from.y) / ERASER_STEP));
    erasing.at = point;
    for (let step = 1; step <= steps; step++) {
      const at = { x: from.x + ((point.x - from.x) * step) / steps, y: from.y + ((point.y - from.y) * step) / steps };
      const [annot] = annotsAt(this.annots, page, at, this.layout().zoom, (entry) => !isPin(entry.kind) && !erasing.indexes.has(entry.index) && !this.isUnsure(entry, at), (entry) => this.lookOf(entry));
      if (annot) erasing.indexes.add(annot.index);
      const image = lastWhere(this.placedNow(page)?.images ?? [], (entry) => inside(at, entry.rect));
      if (image) erasing.images.add(image.id);
    }
    if (erasing.indexes.size + erasing.images.size !== before) this.changed();
  }

  private async commitErase(): Promise<void> {
    const erasing = this.erasing;
    this.erasing = null;
    this.changed();
    if (!erasing) return;
    const { page } = erasing;
    const indexes = [...erasing.indexes].sort((a, b) => a - b);
    if (indexes.length === 1) await this.deleteMark(`${page}:${indexes[0]}`, page, indexes[0]);
    else if (indexes.length) {
      this.forgetMarks(page, indexes);
      await this.edit("deleteAnnots", { page, indexes }, [page]);
    }
    for (const imageId of erasing.images) await this.edit("deleteImage", { page, imageId }, [page]);
  }

  private async addSketch(sketch: Sketch & { page: number }): Promise<void> {
    const { page, ...drawn } = sketch;
    this.finishTool();
    const result = await this.editUnder({ ...this.newOverlay(page), kind: "shape", sketch: drawn }, "shape", wireShape(page, drawn), page);
    this.remember(result, sketchLook(drawn));
    this.selectMade(result, page);
  }

  private remember(result: EditResult | null, look: MarkStyle): void {
    if (result?.annotId) this.madeLooks.set(result.annotId, look);
  }

  private selectMade(result: EditResult | null, page: number): void {
    const index = parseAnnotIndex(result?.annotId ?? null);
    if (!result?.annotId || index === null || this.toolLocked || this.tool !== "select" || this.selectedAnnot || this.press) return;
    const id = result.annotId;
    void this.loadAnnots().then(() => {
      const annot = this.annots.find((entry) => entry.id === id && entry.page === page);
      if (annot && this.tool === "select" && !this.selectedAnnot && !this.press && !this.draft) this.select(annot, { x: 0, y: 0 });
    });
  }

  private selectHere(page: number, from: Point, to: Point): boolean {
    const text = this.texts.get(page);
    if (!text?.chars.length) return false;
    const [a, b] = [caretAt(text, from), caretAt(text, to)];
    const [start, end] = [Math.min(a, b), Math.max(a, b)];
    const known = this.selectLocal;
    this.selectLocal = { page, from, to, start, end };
    if (known && this.selection && known.page === page && known.start === start && known.end === end) return true;
    const words = start < end ? rangeText(text, start, end) : "";
    this.selection = words.trim() ? { page, rects: rangeRects(text, start, end), text: words, markdown: words, anchor: from, focus: to } : null;
    this.changed();
    return true;
  }

  private settleLocal(): void {
    const local = this.selectLocal;
    this.selectLocal = null;
    if (local && this.selection) this.requestSelection(local.page, local.from, local.to, "char");
  }

  private wantText(): void {
    if (this.textHandle !== null) this.services.cancel(this.textHandle);
    this.textHandle = this.services.defer(() => {
      this.textHandle = null;
      if (this.mode !== "page" || this.gesture || this.press) return;
      const [from, to] = this.visibleRange();
      for (let page = from; page < Math.min(to, from + 3); page++) this.textOf(page);
    }, TEXT_REST_MS);
  }

  private requestSelection(page: number, from: Point, to: Point, granularity: Granularity): void {
    this.selectQueued = { page, from, to, granularity };
    this.kickSelection();
  }

  private kickSelection(): void {
    if (this.selectRunning) return;
    this.selectRunning = this.drainSelection().then(() => {
      this.selectRunning = null;
      if (this.selectQueued) this.kickSelection();
    });
  }

  private async drainSelection(): Promise<void> {
    while (this.selectQueued) {
      const job = this.selectQueued;
      this.selectQueued = null;
      const docId = this.docId;
      if (!docId) return;
      try {
        const result = parseSelection(
          await this.services.engine.request("selectText", {
            docId,
            startPage: job.page,
            endPage: job.page,
            startPt: [job.from.x, job.from.y],
            endPt: [job.to.x, job.to.y],
            granularity: job.granularity,
          }),
          job.page,
        );
        if (docId === this.docId) {
          this.selection = result.text ? { page: job.page, rects: result.rects, text: result.text, markdown: result.markdown, anchor: job.from, focus: job.to } : null;
          this.changed();
        }
      } catch {
        this.selection = null;
        this.changed();
      }
    }
  }

  async flushSelection(): Promise<void> {
    while (this.selectRunning) await this.selectRunning;
  }

  async selectAll(): Promise<void> {
    if (this.mode === "read") {
      this.readSelectNonce++;
      const leaves = this.readLeaves();
      const last = leaves[leaves.length - 1];
      if (this.drawsText && last) {
        this.pick = { from: { order: leaves[0].order, start: 0, end: 0 }, to: { order: last.order, start: last.text.length, end: last.text.length }, grain: "char" };
        this.publishPick();
      }
      this.changed();
      return;
    }
    const size = this.sizes[this.page];
    if (!size) return;
    this.requestSelection(this.page, { x: 0, y: 0 }, { x: size.w, y: size.h }, "char");
    await this.flushSelection();
  }

  clearSelection(): void {
    this.selection = null;
    this.changed();
  }

  setReadSelection(selection: ReadSelection): void {
    if (!selection.text.trim() && !this.readSelection) return;
    this.readSelection = selection.text.trim() ? { ...selection, x: selection.x - REACH_SIDE, y: selection.y + this.readOrigin() - this.firstReach() } : null;
    this.readLink = null;
    this.changed();
    if (this.readSelection && !selection.pressed) void this.findReadLink(this.readSelection);
  }

  noteReadScroll(event: { scrollTop: number; viewportWidth: number; viewportHeight: number; contentHeight?: number }): void {
    const moved = event.scrollTop !== this.readTop;
    const resized = event.viewportWidth !== this.viewport.width || event.viewportHeight + READ_INSET !== this.viewport.height;
    this.readTop = event.scrollTop;
    if (resized) this.viewport = { ...this.viewport, width: event.viewportWidth, height: event.viewportHeight + READ_INSET };
    if (this.mode !== "read") {
      if (resized) this.changed();
      return;
    }
    this.readTop = this.settleShift(event.scrollTop);
    const before = this.readRun;
    this.followRead();
    const page = this.flow?.length ? runPageAt(this.readRun, this.readPages(), this.readTop + READ_CLEARANCE + READ_PROBE) : this.page;
    const turned = page !== this.page;
    if (turned) this.page = page;
    if (resized || turned || before !== this.readRun || (moved && this.readSelection && Math.abs(this.readTop - this.drawnReadTop) > FOLLOW_CELL) || (this.drawsText && Math.abs(this.readTop - this.drawnReadTop) > READ_CELL)) this.changed();
  }

  private settleShift(top: number): number {
    const shift = this.readShift;
    if (!shift) return top;
    if (this.services.now() < shift.until && Math.abs(top - this.readTarget.top) > Math.abs(shift.delta) / 2) return top + shift.delta;
    this.readShift = null;
    return top;
  }

  private readTops(): number[] | null {
    if (!this.drawsText || !this.readWhole() || !this.flow || !this.chunks.has(0)) return null;
    this.pageText(0);
    const texts = this.pageTexts;
    if (!texts) return null;
    if (this.topsCache?.texts !== texts) {
      const tops = [0];
      for (let page = 0; page < this.sizes.length; page++) tops.push(tops[page] + this.pageText(page).height);
      this.topsCache = { texts, tops };
    }
    return this.topsCache.tops;
  }

  readNear(top: number, height: number): boolean {
    return top + height > this.readTop - READ_MARGIN && top < this.readTop + this.viewport.height + READ_MARGIN;
  }

  readTail(): number {
    const { first, end, y } = this.readRun;
    const tops = this.readTops();
    if (tops) return tops[tops.length - 1] - y - (tops[end] - tops[first]) + READ_FOOT;
    return !this.flow?.length || end >= this.sizes.length ? READ_FOOT : RUNWAY / 2;
  }

  readWhole(): boolean {
    return this.sizes.length <= READ_WHOLE;
  }

  private readPages(): RunPages {
    return { count: this.sizes.length, has: (page) => this.chunks.has(this.chunkOf(page)), known: (page) => this.knownHeight(page), guess: (page) => this.guessHeight(page) };
  }

  private knownHeight(page: number): number | null {
    if (this.drawsText) return this.flow && this.chunks.has(this.chunkOf(page)) ? this.pageText(page).height : null;
    return this.readHeights.get(page) ?? null;
  }

  private chunkOf(page: number): number {
    return this.readWhole() ? 0 : Math.floor(page / READ_CHUNK);
  }

  blocksOn(page: number): readonly FlowBlock[] {
    if (!this.flow) return [];
    if (this.flowPages?.flow !== this.flow) this.flowPages = { flow: this.flow, pages: groupByPage(this.flow) };
    return this.flowPages.pages.get(page) ?? [];
  }

  readTitle(): string {
    return this.info?.title || this.name.replace(/\.pdf$/i, "");
  }

  private guessHeight(page: number): number {
    const known = this.readGuesses.get(page);
    if (known !== undefined) return known;
    const high = estimatePage(page === 0 ? this.readTitle() : null, this.blocksOn(page), this.readSize, this.flowBody, readColumn(this.beside));
    this.readGuesses.set(page, high);
    return high;
  }

  private followExact(tops: readonly number[], share: number | null): void {
    const aim = this.readAim;
    this.readAim = null;
    if (aim !== null || share !== null) {
      const page = Math.min(this.sizes.length - 1, aim ?? this.page);
      const top = share === null ? tops[page] - (page ? READ_CLEARANCE : 0) : tops[page] + share * (tops[page + 1] - tops[page]) - READ_CLEARANCE;
      this.readTop = Math.max(0, top);
      this.readTarget = { top: this.readTop, nonce: this.readTarget.nonce + 1 };
    }
    const run = exactRun(tops, { top: this.readTop, height: this.viewport.height });
    if (run.first !== this.readRun.first || run.end !== this.readRun.end || run.y !== this.readRun.y) this.readRun = run;
  }

  private followRead(): void {
    const held = this.topsCache?.tops;
    const fit = `${readColumn(this.beside)}:${this.readSize}`;
    if (fit !== this.readFit) {
      this.readFit = fit;
      this.readHeights.clear();
      this.readGuesses.clear();
      if (this.pick && this.flow) void Promise.resolve().then(() => this.publishPick());
    }
    const tops = this.readTops();
    if (tops) {
      const old = held && held !== tops && this.readAim === null && held.length === tops.length ? (this.readTop + READ_CLEARANCE - held[this.page]) / Math.max(1, held[this.page + 1] - held[this.page]) : null;
      this.followExact(tops, old);
      return;
    }
    const { run, shift } = advanceRun(this.readRun, { top: this.readTop, height: this.viewport.height }, this.readPages(), this.readWhole());
    if (run.first !== this.readRun.first || run.end !== this.readRun.end || shift) this.readRun = run;
    if (shift) {
      this.readTop = Math.max(0, this.readTop + shift);
      this.readTarget = { top: this.readTop, nonce: this.readTarget.nonce + 1 };
      this.readShift = { delta: shift, until: this.services.now() + SHIFT_MS };
      if (this.readSelection) this.readSelection = { ...this.readSelection, y: this.readSelection.y + shift };
    }
    this.renumberRead();
    if (!this.flow || this.flowStale) return;
    const last = this.sizes.length - 1;
    for (const page of [run.first, run.end, run.end + 2, run.first - 2]) void this.loadChunk(this.chunkOf(Math.min(last, Math.max(0, page))));
  }

  private renumberRead(): void {
    const from = orderPage(this.readFirstOrder, this.readRun);
    if (from === this.readFirstOrder) return;
    this.readFirstOrder = from;
    this.readSelection = null;
    this.readLink = null;
  }

  readLines(page: number): Map<FlowBlock, Leaf[]> {
    const { flow } = this;
    const leaves = this.readLeaves();
    if (!flow) return new Map();
    if (this.lineCache?.leaves !== leaves) this.lineCache = { leaves, pages: groupByPage(leaves), lines: new Map() };
    const known = this.lineCache.lines.get(page);
    if (known) return known;
    const lines = new Map<FlowBlock, Leaf[]>();
    for (const leaf of this.lineCache.pages.get(page) ?? []) {
      const block = flow[leaf.block];
      if (block) lines.set(block, [...(lines.get(block) ?? []), leaf]);
    }
    this.lineCache.lines.set(page, lines);
    return lines;
  }

  private readOrigin(): number {
    const { first, y } = this.readRun;
    return first === 0 ? 0 : y + firstLeafTop(this.blocksOn(first), this.readSize, this.flowBody, readColumn(this.beside));
  }

  private firstReach(): number {
    const { first } = this.readRun;
    if (first === 0) return readReach(null, 0, 1).top;
    const [entry] = this.readLines(first);
    return entry ? readReach(entry[0], 0, entry[1].length).top : 0;
  }

  readMeasures(): number[] {
    return this.mode === "read" && this.flow ? unmeasured(this.readRun, this.readPages(), this.readWhole(), this.readWhole() ? MEASURE_WHOLE : MEASURE_AT_ONCE) : [];
  }

  noteReadHeight(page: number, height: number, width: number, size: number): void {
    if (this.mode !== "read" || !(height >= 0) || width !== this.beside || size !== this.readSize || this.readHeights.get(page) === height) return;
    this.readHeights.set(page, height);
    this.followRead();
    this.changed();
  }

  get drawsText(): boolean {
    return this.services.drawsText === true;
  }

  pageText(page: number): PageText {
    const flow = this.flow ?? [];
    const title = this.readTitle();
    const fit = `${readColumn(this.beside)}:${this.readSize}`;
    if (this.pageTexts?.flow !== flow || this.pageTexts.fit !== fit || this.pageTexts.title !== title) this.pageTexts = { flow, fit, title, pages: new Map() };
    const known = this.pageTexts.pages.get(page);
    if (known) return known;
    const lines = this.readLines(page);
    const made = layoutPage({
      page,
      title: page === 0 ? this.readLeaves()[0] ?? null : null,
      author: !!this.info?.author,
      blocks: this.blocksOn(page).filter((block) => block.kind !== "title" || page > 0),
      leavesOf: (block) => lines.get(block) ?? [],
      size: this.readSize,
      body: this.flowBody,
      column: readColumn(this.beside),
    });
    this.pageTexts.pages.set(page, made);
    return made;
  }

  private pageTop(page: number): number {
    let y = this.readRun.y;
    for (let at = this.readRun.first; at < Math.min(page, this.readRun.end); at++) y += this.pageText(at).height;
    return y;
  }

  private hitRead(x: number, y: number): { hit: Hit; text: string } | null {
    if (!this.flow || this.readRun.end <= this.readRun.first) return null;
    const pages = this.readPages();
    const page = y < this.readRun.y ? this.readRun.first : runPageAt(this.readRun, pages, y);
    for (const near of [page, page - 1, page + 1]) {
      if (near < this.readRun.first || near >= this.readRun.end) continue;
      const { boxes } = this.pageText(near);
      const hit = hitText(boxes, x, y - this.pageTop(near));
      const text = boxes.find((box) => box.leaf.order === hit?.order)?.leaf.text;
      if (hit && text !== undefined) return { hit, text };
    }
    return null;
  }

  pressRead(first: number, x: number, y: number, clicks: number, shift: boolean): boolean {
    if (this.services.now() < this.suppressCanvasUntil) return false;
    const found = this.hitRead(x, this.pageTop(first) + y);
    if (!found) return false;
    const grain: Grain = clicks >= 3 ? "block" : clicks === 2 ? "word" : "char";
    const range = rangeAt(found.hit, found.text, grain);
    this.pick = shift && this.pick ? { ...this.pick, to: range } : { from: range, to: range, grain };
    this.picking = true;
    this.publishPick();
    return true;
  }

  dragRead(first: number, x: number, y: number, pressed: boolean): void {
    if (!this.picking) return;
    if (!pressed) {
      this.releaseRead();
      return;
    }
    this.pickPoint = { x, view: this.pageTop(first) + y - this.readTop };
    this.followPick();
    this.edgePick();
  }

  releaseRead(): void {
    if (!this.picking) return;
    this.picking = false;
    this.stopEdge();
    this.publishPick();
  }

  private followPick(): void {
    const { pick, pickPoint } = this;
    if (!pick || !pickPoint) return;
    const found = this.hitRead(pickPoint.x, pickPoint.view + this.readTop);
    if (!found) return;
    const to = rangeAt(found.hit, found.text, pick.grain);
    if (to.order === pick.to.order && to.start === pick.to.start && to.end === pick.to.end) return;
    this.pick = { ...pick, to };
    this.publishPick();
  }

  private edgePick(): void {
    if (this.pickTimer !== null || !this.pickPoint) return;
    const foot = this.viewport.height - READ_INSET;
    const { view } = this.pickPoint;
    const past = view < PICK_EDGE ? view - PICK_EDGE : view > foot - PICK_EDGE ? view - foot + PICK_EDGE : 0;
    if (past === 0) return;
    this.pickTimer = this.services.defer(() => {
      this.pickTimer = null;
      if (!this.picking) return;
      const most = runBottom(this.readRun, this.readPages()) + READ_FOOT - foot;
      const top = Math.max(0, Math.min(most, this.readTop + Math.max(-PICK_STEP, Math.min(PICK_STEP, past / 3))));
      if (Math.abs(top - this.readTop) < 0.5) return;
      this.readTop = top;
      this.readTarget = { top, nonce: this.readTarget.nonce + 1 };
      this.followRead();
      this.followPick();
      this.edgePick();
      this.changed();
    }, 16);
  }

  private stopEdge(): void {
    if (this.pickTimer !== null) this.services.cancel(this.pickTimer);
    this.pickTimer = this.pickPoint = null;
  }

  private endPick(): void {
    this.pick = null;
    this.picking = false;
    this.stopEdge();
  }

  private publishPick(): void {
    const span = this.pick && spanOf(this.pick);
    const parts: ReadSelection["parts"] = [];
    if (span) {
      for (const leaf of this.readLeaves()) {
        const part = partOf(span, leaf);
        if (part) parts.push({ order: leaf.order, ...part, text: leaf.text.slice(part.start, part.end) });
      }
    }
    const text = parts.map((part) => part.text).join("\n\n");
    this.readLink = null;
    this.readSelection = text.trim() ? { text, parts, ...this.pickBox(), pressed: this.picking } : null;
    this.changed();
    if (this.readSelection && !this.picking) void this.findReadLink(this.readSelection);
  }

  private pickBox(): { x: number; y: number; width: number; height: number } {
    let box: Rect | null = null;
    for (let page = this.readRun.first; page < this.readRun.end; page++) {
      const top = this.pageTop(page);
      const rects = this.pickedOn(page);
      if (rects.length) box = unionRect([...(box ? [box] : []), ...rects.map((rect) => ({ ...rect, y: rect.y + top }))]);
    }
    const { x, y, w, h } = box ?? { x: 0, y: this.readTop, w: readColumn(this.beside), h: 0 };
    return { x, y: y - READ_TOP, width: w, height: h };
  }

  pickedOn(page: number): Rect[] {
    const span = this.pick && spanOf(this.pick);
    if (!span) return [];
    return this.pageText(page).boxes.flatMap((box) => {
      const part = partOf(span, box.leaf);
      return part ? markRects(box, part.start, part.end) : [];
    });
  }

  washedOn(page: number): Array<Rect & { color: string }> {
    const washes = this.readWashes();
    const fresh = this.freshWashes.flatMap(({ parts, color }) => parts.map((part) => ({ ...part, color })));
    return this.pageText(page).boxes.flatMap((box) => [...(washes.get(box.leaf.order) ?? []), ...fresh.filter((wash) => wash.order === box.leaf.order)].flatMap((wash) => markRects(box, wash.start, wash.end).map((rect) => ({ ...rect, color: wash.color }))));
  }

  readTopOf(page: number): number {
    return this.pageTop(page) - this.readRun.y;
  }

  cropFor(block: FlowBlock, width: number): Crop | null {
    const { rect, page, kind } = block;
    if (!rect || !this.docId) return null;
    const theme = engineTheme(this.readPaper, this.themeDark);
    const ink = kind === "figure" ? null : readInk(this.readPaper, this.themeDark, this.services.themeInk?.() ?? null);
    const scale = Math.max(1, Math.min(6, Math.ceil((width / rect.w) * 4) / 2));
    const key = this.wholePages ? `${page}:${theme}` : `${page}:${rect.x},${rect.y},${rect.w},${rect.h}:${ink ?? theme}:${scale}`;
    const known = this.crops.get(key);
    if (known === undefined && !this.cropsInFlight.has(key) && Math.abs(page - this.page) <= NEAR_PAGES) {
      this.cropsInFlight.add(key);
      void this.loadCrop(key, page, this.wholePages ? { method: "renderThumbnail", params: { page, maxPx: WHOLE_PAGE_PX, theme } } : { method: "renderRegion", params: { page, rect, scale, theme, ...(ink ? { ink } : {}) } });
    }
    return known ?? null;
  }

  private async loadCrop(key: string, page: number, ask: { method: string; params: Record<string, unknown> }): Promise<void> {
    const docId = this.docId;
    const { crops } = this;
    let crop: Crop | null = null;
    try {
      await this.removing;
      const thumb = parseThumb(await this.services.engine.request(ask.method, { docId, ...ask.params }));
      if (thumb?.path) crop = { path: thumb.path, whole: ask.method === "renderThumbnail" ? this.sizes[page] ?? null : null };
    } catch (error) {
      if (crops === this.crops && error instanceof RpcError && error.code === ERROR_UNKNOWN_METHOD) this.wholePages = true;
    }
    this.cropsInFlight.delete(key);
    if (crops !== this.crops) return;
    if (!(this.wholePages && ask.method === "renderRegion")) crops.set(key, crop);
    for (const old of trimOldest(crops, CROP_CACHE)) if (old) this.looseThumbs.push(old.path);
    this.changed();
  }

  private forgetCrops(): void {
    this.crops = new Map();
    this.cropsInFlight.clear();
  }

  private async findReadLink(selection: ReadSelection): Promise<void> {
    if (selection.parts.length > LINK_PARTS) return;
    for (const { page, rects } of await this.readRects()) {
      await this.loadLinks(page);
      const link = (this.links.get(page) ?? []).find((entry) => this.opens(entry) && rects.some((rect) => overlaps(rect, entry.rect)));
      if (this.readSelection !== selection) return;
      if (!link) continue;
      this.readLink = link;
      this.changed();
      return;
    }
  }

  async openReadLink(): Promise<void> {
    const link = this.readLink;
    this.clearReadSelection();
    if (link) await this.followLink(link);
  }

  clearReadSelection(): void {
    this.endPick();
    this.readSelection = null;
    this.readLink = null;
    this.readClearNonce++;
    this.changed();
  }

  private async readRects(): Promise<Array<{ page: number; rects: Rect[] }>> {
    const parts = this.readSelection?.parts ?? [];
    const leaves = this.readLeaves();
    const pageOf = new Map(leaves.map((leaf) => [leaf.order, leaf.page]));
    const found: Array<{ page: number; rects: Rect[] }> = [];
    const byPage = groupByPage(parts.map((part) => ({ part, page: pageOf.get(part.order) ?? 0 })));
    const own = groupByPage(leaves);
    for (const [page, picked] of byPage) {
      if (found.length) await new Promise<void>((done) => this.services.defer(done, 0));
      const text = await this.loadText(page);
      const rects = text ? rectsUnderRead(text, own.get(page) ?? [], picked.map((entry) => entry.part)) : [];
      if (rects.length) found.push({ page, rects });
    }
    return found;
  }

  async highlightRead(): Promise<void> {
    const selection = this.readSelection;
    const text = selection?.text ?? "";
    const color = this.color;
    const painted = { parts: selection?.parts ?? [], color };
    this.freshWashes = [...this.freshWashes, painted];
    const rects = this.readRects();
    this.clearReadSelection();
    try {
      await this.keepRead(await rects, text, color);
      await this.loadAnnots();
    } finally {
      this.freshWashes = this.freshWashes.filter((entry) => entry !== painted);
      this.changed();
    }
  }

  private async keepRead(found: Array<{ page: number; rects: Rect[] }>, text: string, color: string): Promise<void> {
    if (!found.length) this.showNotice("That text isn't on the page as written");
    for (const { page, rects } of found) await this.edit("highlight", { page, rects, text, color }, [page]);
  }

  async noteOnRead(): Promise<void> {
    const [first] = await this.readRects();
    this.clearReadSelection();
    if (!first) {
      this.showNotice("That text isn't on the page as written");
      return;
    }
    await this.setMode("page");
    this.reveal(first.page, unionRect(first.rects) ?? { x: 0, y: 0, w: 1, h: 1 });
    this.openDraft(first.page, { x: first.rects[0].x, y: first.rects[0].y }, first.rects);
  }

  selectedText(): string {
    return (this.mode === "read" ? this.readSelection?.text : this.selection?.text) ?? "";
  }

  async searchSelection(): Promise<void> {
    const query = this.selectedText().replace(/\s+/g, " ").trim();
    if (!query) return;
    try {
      await this.services.searchBeside(this.tabId, query);
      if (this.mode === "read") this.clearReadSelection();
      else this.clearSelection();
    } catch (error) {
      this.fail("edit", "Couldn't search for that", error, false);
    }
  }

  async needEstimates(): Promise<void> {
    if (this.estimates.size || !this.docId || !this.skills.methods.has("estimateCompression")) return;
    const levels: CompressLevel[] = ["recommended", "extreme", "low"];
    for (const level of levels) this.estimates.set(level, { state: "working" });
    const docId = this.docId;
    const stamp = this.editStamp;
    for (const level of levels) {
      let estimate: Estimate = { state: "failed" };
      try {
        const raw = (await this.services.engine.request("estimateCompression", { docId, level }, { timeoutMs: 600000 })) as { originalBytes?: unknown; compressedBytes?: unknown } | null;
        if (typeof raw?.originalBytes === "number" && typeof raw.compressedBytes === "number") estimate = { state: "ready", before: raw.originalBytes, after: raw.compressedBytes };
      } catch {
        estimate = { state: "failed" };
      }
      if (docId !== this.docId || stamp !== this.editStamp) return;
      this.estimates.set(level, estimate);
      this.changed();
    }
  }

  async copySelection(markdown: boolean): Promise<boolean> {
    if (this.mode === "read") {
      if (!this.readSelection) return false;
      await this.services.copy(this.readSelection.text);
      this.showNotice("Copied");
      return true;
    }
    const selection = this.selection;
    if (!selection) return false;
    await this.services.copy(markdown ? selection.markdown || selection.text : selection.text);
    this.showNotice(markdown ? "Copied as Markdown" : "Copied");
    return true;
  }

  async markSelection(kind: MarkupTool): Promise<void> {
    const selection = this.selection;
    if (!selection || !selection.rects.length) return;
    this.selection = null;
    const color = kind === "redact" ? "#000000" : kind === "highlight" ? this.color : this.markColor();
    const overlay: PendingOverlay | null = kind === "squiggly" ? null : { ...this.newOverlay(selection.page), kind, rects: selection.rects, color };
    const params: Record<string, unknown> = { page: selection.page, rects: selection.rects, text: selection.text };
    if (kind !== "redact") params.color = color;
    await this.editUnder(overlay, kind, params, selection.page);
  }

  private markColor(): string {
    return this.color === HIGHLIGHT_COLORS[0] ? LINE_COLOR : this.color;
  }

  markSwatches(): { colors: readonly string[]; value: string; pick: (color: string) => void } {
    if (this.tool !== "underline" && this.tool !== "strikeout") return { colors: HIGHLIGHT_COLORS, value: this.color, pick: (color) => this.setColor(color) };
    return { colors: [LINE_COLOR, ...HIGHLIGHT_COLORS.slice(1)], value: this.markColor(), pick: (color) => this.setColor(color === LINE_COLOR ? HIGHLIGHT_COLORS[0] : color) };
  }

  private fieldAt(page: number, point: Point): FormField | null {
    for (const field of this.fields) if (field.page === page && !field.readOnly && inside(point, field.rect)) return field;
    return null;
  }

  activateField(field: FormField): void {
    if (field.kind === "checkbox") {
      void this.setField(field.id, field.value ? "Off" : field.onState ?? "On", field.page);
      return;
    }
    if (field.kind === "radio") {
      void this.setField(field.id, field.onState ?? field.options[0] ?? "On", field.page);
      return;
    }
    if (field.kind === "signature") {
      this.signatureSheet = { page: field.page, at: { x: field.rect.x, y: field.rect.y } };
      this.changed();
      return;
    }
    if (field.kind === "button") return;
    this.fieldEdit = { fieldId: field.id, value: field.value };
    this.changed();
  }

  updateFieldEdit(value: string): void {
    if (!this.fieldEdit) return;
    this.fieldEdit = { ...this.fieldEdit, value };
    this.changed();
  }

  async commitFieldEdit(): Promise<void> {
    const edit = this.fieldEdit;
    this.fieldEdit = null;
    this.changed();
    if (!edit) return;
    const field = this.fields.find((entry) => entry.id === edit.fieldId);
    if (field && field.value !== edit.value) await this.setField(field.id, edit.value, field.page);
  }

  cancelFieldEdit(): void {
    this.fieldEdit = null;
    this.changed();
  }

  async setField(id: string, value: string, page: number): Promise<void> {
    const target = this.fields.find((field) => field.id === id);
    const name = target ? target.name : id;
    const shown = target && (target.kind === "checkbox" || target.kind === "radio") && value === "Off" ? "" : value;
    this.fields = this.fields.map((field) => {
      if (field.name !== name) return field;
      if (field.kind === "radio") return { ...field, value: field.id === id ? shown : "" };
      return { ...field, value: shown };
    });
    this.changed();
    await this.edit("setField", { name, value }, [page]);
  }

  async followLink(link: Pick<Link, "page" | "top" | "url">): Promise<void> {
    const target = link.page !== null ? { kind: "page" as const, page: link.page } : linkTarget(link.url ?? "", this.url);
    if (!target) {
      this.showNotice("This link can't be opened here");
      return;
    }
    if (target.kind === "page") {
      this.jumpTo(target.page, link.top);
      return;
    }
    try {
      if (target.kind === "web") await this.services.openUrl(target.url);
      else {
        await this.services.copy(target.text);
        this.showNotice(`Copied ${target.text}`);
      }
    } catch {
      this.showNotice("Couldn't open that link");
    }
  }

  jumpTo(page: number, top: number | null): void {
    this.travel(() => this.land(page, top));
  }

  private land(page: number, top: number | null): void {
    this.showPage(page);
    if (top === null || top <= 0 || this.mode === "read" || !this.sizes[page]) return;
    const layout = this.layout();
    const { x } = this.scroll;
    this.scrollTo({ x, y: pageRect(layout, page).y + Math.min(top, this.sizes[page].h) * layout.zoom - this.inset - 12 });
    this.page = page;
  }

  openText(id: string): void {
    const annot = this.annots.find((entry) => entry.id === id);
    if (!annot) return;
    if (this.lookOf(annot) || !keepsStyle(this.skills) || !this.docId) {
      this.writeText(annot, this.lookOf(annot));
      return;
    }
    const { docId, annotTicket } = this;
    const { page, index } = annot;
    void this.services.engine
      .request("annotStyle", { docId, page, index })
      .then(parseMarkStyle, () => null)
      .then((look) => {
        if (docId === this.docId && annotTicket === this.annotTicket && !this.draft) this.writeText(annot, look);
      });
  }

  private writeText(annot: Annot, known: MarkStyle | null): void {
    const { id, page, index } = annot;
    const rect = unionRect(annot.rects);
    if (!rect) return;
    if (this.draft && this.draft.annotId !== id) void this.commitDraft();
    const contents = this.contentsOf(id);
    const look = { size: known?.fontSize ?? guessedSize(rect, contents), color: known?.stroke ?? annot.color, opacity: known?.opacity ?? 1 };
    this.askGlyphs(contents);
    this.selection = null;
    this.focusedNote = null;
    this.selectedAnnot = null;
    this.draft = { kind: "text", page, at: { x: rect.x, y: rect.y }, text: contents, annotId: id, rects: [], caret: contents.length, anchor: contents.length, look, room: keptRoom(rect, contents, look.size, this.sizeOf(page)), own: known !== null };
    this.draftedAt = this.services.now();
    if (drawsWithout(this.skills)) this.draftHold = this.lifts.grip(this.markOf({ id, source: "annot", page, index }, rect), this.rev(page), this.tileScale());
    if (this.tool !== "text") this.tool = "select";
    this.changed();
  }

  private askGlyphs(text: string): void {
    const letters = strangers(text);
    if (!letters || !this.skills.methods.has("glyphs") || this.glyphsAsked.has(letters)) return;
    this.glyphsAsked.add(letters);
    for (let at = 0; at < letters.length; ) {
      const part = [...letters.slice(at)].slice(0, 400).join("");
      at += part.length;
      void this.services.engine.request("glyphs", { text: part }).then(
        (reply) => {
          learnGlyphs(part, reply);
          this.glyphsAsked.delete(letters);
          this.changed();
        },
        () => {},
      );
    }
  }

  textBox(): (TextBox & { size: number }) | null {
    const { draft } = this;
    if (draft?.kind !== "text") return null;
    const size = draft.look?.size ?? this.textSize;
    return { ...boxOfText(draft.text, size, draft.at, draft.room ?? null, this.sizeOf(draft.page)), size };
  }

  private typed(): Typed | null {
    const { draft } = this;
    return draft?.kind === "text" ? { text: draft.text, caret: draft.caret ?? draft.text.length, anchor: draft.anchor ?? draft.text.length } : null;
  }

  private take(typed: Typed): void {
    if (this.draft) this.draft = { ...this.draft, ...typed };
    this.askGlyphs(typed.text);
    this.changed();
  }

  typeKey(stroke: KeyStroke): boolean {
    const typed = this.typed();
    if (!typed || !this.draft) return false;
    const size = this.draft.look?.size ?? this.textSize;
    const next = typeStroke(typed, stroke, size, this.draft.room ?? roomAt(this.draft.at, this.sizeOf(this.draft.page)), this.services.isMac?.() ?? true);
    if (next) this.take(next);
    return next !== null;
  }

  typingAt(): object | null {
    return this.draft?.kind === "text" ? this.draft.at : null;
  }

  typeWords(words: string): void {
    const typed = this.typed();
    if (!typed) return;
    const [from, to] = [Math.min(typed.caret, typed.anchor), Math.max(typed.caret, typed.anchor)];
    const clean = words.replace(/\r\n?/g, "\n").replaceAll("\t", "    ").slice(0, 20000);
    this.take({ text: typed.text.slice(0, from) + clean + typed.text.slice(to), caret: from + clean.length, anchor: from + clean.length });
  }

  async cutTyped(removes: boolean): Promise<void> {
    const typed = this.typed();
    if (!typed || typed.caret === typed.anchor) return;
    const place = this.typingAt();
    await this.services.copy(typed.text.slice(Math.min(typed.caret, typed.anchor), Math.max(typed.caret, typed.anchor)));
    const now = this.typed();
    const same = place === this.typingAt() && now?.text === typed.text && now.caret === typed.caret && now.anchor === typed.anchor;
    if (removes && same) this.typeWords("");
  }

  private pointText(point: Point, reaches: boolean): void {
    const typed = this.typed();
    const box = this.textBox();
    if (!typed || !box || !this.draft) return;
    const caret = caretNear(typed.text, box.lines, box.size, { x: point.x - box.rect.x - TEXT_PAD, y: point.y - box.rect.y - TEXT_PAD });
    this.take({ text: typed.text, caret, anchor: reaches ? typed.anchor : caret });
  }

  styleText(patch: { size?: number; color?: string; opacity?: number }): boolean {
    const { draft } = this;
    if (draft?.kind !== "text" || !draft.look) return false;
    this.draft = { ...draft, look: { ...draft.look, ...patch } };
    this.changed();
    return true;
  }

  private async commitText(draft: Draft): Promise<void> {
    const { page, annotId, at } = draft;
    const cover = this.draftHold;
    this.draftHold = null;
    const text = draft.text.trimEnd();
    const look = draft.look ?? { size: this.textSize, color: this.inkColor, opacity: this.inkOpacity };
    const { rect } = boxOfText(text, look.size, at, draft.room ?? null, this.sizeOf(page));
    const style: MarkStyle = { shape: "text", edges: "sharp", stroke: look.color, fill: "", width: 1, line: "solid", opacity: look.opacity, fontSize: look.size, strokes: [] };
    if (!annotId) {
      const mark = text.trim() ? markOp(page, style, rect, text) : null;
      if (!mark) return;
      this.finishTool();
      const result = await this.requestUnder({ ...this.newOverlay(page), kind: "mark", style, rect, text }, page, () => opsFor(mark, this.skills));
      if (!result) return this.writeAgain(draft, text);
      this.remember(result, style);
      this.selectMade(result, page);
      return;
    }
    const letGo = () => {
      if (cover) this.lifts.release(cover, null);
      this.changed();
    };
    const annot = this.annots.find((entry) => entry.id === annotId);
    if (!annot) return letGo();
    if (!text.trim()) {
      letGo();
      await this.deleteMark(annotId, page, annot.index);
      return;
    }
    const known = this.lookOf(annot);
    const kept = known !== null && known.fontSize === look.size && known.stroke === look.color && known.opacity === look.opacity;
    if (text === this.contentsOf(annotId).trimEnd() && (kept || !draft.own)) {
      letGo();
      this.select(annot, at);
      return;
    }
    const inPlace = draft.own === true && keepsText(this.skills);
    const mark = markOp(page, style, rect, text);
    if (!mark) return letGo();
    const { stroke: color, opacity } = style;
    const build = (): Op[] => {
      const index = parseAnnotIndex(this.currentId(annotId));
      if (index === null) return [];
      if (inPlace) return opsFor({ type: "restyle", page, index, contents: text, rect, fontSize: look.size, color, opacity }, this.skills);
      return [{ type: "deleteAnnot", page, index }, ...opsFor(mark, this.skills)];
    };
    this.annots = this.annots.map((entry) => (entry.id === annotId ? { ...entry, contents: text, rects: [{ ...rect }], color } : entry));
    const result = await this.landOn(cover, page, { rect, style, text, moved: false }, build, this.became(annotId, style));
    if (!result) return this.writeAgain(draft, text);
    this.selectMade(result, page);
  }

  private writeAgain(draft: Draft, text: string): void {
    const odd = undrawable(text);
    if (odd && this.problem?.kind === "edit") this.problem = { ...this.problem, message: `The PDF can't show ${[...odd].slice(0, 6).join(" ")}. Take ${[...odd].length > 1 ? "them" : "it"} out to save this text.` };
    if (this.draft || this.selectedAnnot || this.press || this.annots.every((entry) => entry.id !== draft.annotId) === (draft.annotId !== null)) {
      this.changed();
      return;
    }
    this.draft = draft;
    this.draftedAt = this.services.now();
    const annot = this.annots.find((entry) => entry.id === draft.annotId);
    const rect = annot && unionRect(annot.rects);
    if (annot && rect && drawsWithout(this.skills)) this.draftHold = this.lifts.grip(this.markOf({ id: annot.id, source: "annot", page: draft.page, index: annot.index }, rect), this.rev(draft.page), this.tileScale());
    this.changed();
  }

  updateDraft(text: string): void {
    if (!this.draft) return;
    this.draft = { ...this.draft, text, caret: text.length, anchor: text.length };
    this.changed();
  }

  cancelDraft(): void {
    this.draft = null;
    this.changed();
  }

  async commitDraft(): Promise<void> {
    const draft = this.draft;
    this.draft = null;
    this.focusedNote = null;
    this.changed();
    if (!draft) return;
    if (draft.kind === "text") {
      await this.commitText(draft);
      return;
    }
    const text = draft.text.trimEnd();
    if (draft.annotId) {
      const annot = this.annots.find((entry) => entry.id === draft.annotId);
      if (!annot || text === annot.contents || text === annot.contents.replace(/[\r\n]/g, " ") || (!text.trim() && !isTextMark(annot.kind))) return;
      this.annots = this.annots.map((entry) => (entry.id === annot.id ? { ...entry, contents: text } : entry));
      this.changed();
      await this.edit("note", { page: draft.page, id: draft.annotId, index: annot.index, contents: text }, [draft.page]);
      return;
    }
    if (!text.trim()) return;
    if (draft.kind === "note") {
      const { page, rects } = draft;
      const top = Math.max(0, draft.at.y - 10);
      const index = 1 + Math.max(-1, ...this.annots.filter((entry) => entry.page === page).flatMap((entry) => [entry.index, ...entry.replies]));
      const kind = rects.length ? "highlight" : "note";
      const mark = { id: `${page}:${index}`, index, kind, page, rects: rects.length ? rects : [{ x: draft.at.x, y: top, w: 20, h: 20 }], color: this.color, contents: text, author: null, modified: new Date(this.services.now()).toISOString(), resolved: false, replies: [], thread: [] };
      this.annots = [...this.annots, mark];
      if (this.tool === "note") this.finishTool();
      this.changed();
      if (!rects.length) await this.edit("note", { page, at: [draft.at.x, top], contents: text, color: this.color }, [page]);
      else await this.editUnder({ ...this.newOverlay(page), kind: "highlight", rects, color: this.color }, "highlight", { page, rects, contents: text, color: this.color }, page);
      return;
    }
  }

  private async moveMark(current: SelectedAnnot): Promise<void> {
    const { page, rect, index, style, handle } = current;
    const resized = Math.abs(rect.w - current.originalRect.w) > 0.5 || Math.abs(rect.h - current.originalRect.h) > 0.5 || handle === "from" || handle === "to";
    if (current.source === "image") {
      const placed = this.placedNow(page);
      const result = await this.landUnder(current, "moveImage", { page, imageId: current.id, rect });
      if (result && placed) this.placed.set(page, { ...placed, rev: this.rev(page), images: placed.images.map((entry) => (entry.id === current.id ? { ...entry, rect } : entry)) });
      return;
    }
    if (style && resized && !keepsStyle(this.skills)) {
      await this.replaceMark(current, style);
      return;
    }
    this.annots = this.annots.map((entry) => (entry.id === current.id ? { ...entry, rects: [{ ...rect }] } : entry));
    const at = { page, index };
    const land = () => {
      if (handle === "from" || handle === "to") return this.landUnder(current, "restyle", { ...at, start: current.ends[0], end: current.ends[1] });
      if (resized && style?.shape === "polygon" && style.strokes[0]?.length) return this.landUnder(current, "restyle", { ...at, points: style.strokes[0] });
      if (resized && style?.shape === "text" && keepsText(this.skills)) return this.landUnder(current, "restyle", { ...at, rect, fontSize: style.fontSize });
      return this.landUnder(current, "moveAnnot", { ...at, id: current.id, rect });
    };
    const result = await land();
    if (result && style) this.madeLooks.set(current.id, style);
  }

  private grabPin(page: number, point: Point): void {
    const [pin] = this.marksAt(page, point, (annot) => isPin(annot.kind) && !annot.resolved && !this.isWashed(annot));
    if (!pin) return;
    this.selection = null;
    this.hoveredNote = null;
    this.pinDrag = { id: pin.id, page, at: this.pinSpot(page, point) };
  }

  private pinSpot(page: number, point: Point): Point {
    const size = this.sizeOf(page);
    const { x, w } = markerRect(size, 0);
    return { x: x + w / 2, y: Math.max(PIN / 2, Math.min(size.h - PIN / 2, point.y)) };
  }

  private async dropPin(drag: { id: string; page: number; at: Point }): Promise<void> {
    this.pinDrag = null;
    const annot = this.annots.find((entry) => entry.id === drag.id);
    if (!annot) return;
    const rect = { x: drag.at.x - PIN / 2, y: drag.at.y - PIN / 2, w: PIN, h: PIN };
    this.annots = this.annots.map((entry) => (entry.id === annot.id ? { ...entry, rects: [rect] } : entry));
    this.changed();
    await this.edit("moveAnnot", { page: drag.page, index: annot.index, id: annot.id, rect }, [drag.page]);
  }

  async resolveNote(id: string, resolved: boolean): Promise<void> {
    const annot = this.annots.find((entry) => entry.id === id);
    if (!annot || annot.resolved === resolved) return;
    if (this.draft?.annotId === id) this.draft = null;
    if (resolved && this.focusedNote === id) this.focusedNote = null;
    this.annots = this.annots.map((entry) => (entry.id === id ? { ...entry, resolved } : entry));
    this.changed();
    const result = await this.edit("resolve", { page: annot.page, index: annot.index, resolved }, [annot.page]);
    if (result && resolved) this.showNotice("Resolved. It stays in the sidebar.");
  }

  async recolorSelected(color: string): Promise<void> {
    const current = this.selectedAnnot;
    if (current?.style) {
      this.applyStyle({ stroke: color });
      return;
    }
    if (!current || current.source !== "annot" || current.color === color) return;
    this.selectedAnnot = { ...current, color };
    this.annots = this.annots.map((entry) => (entry.id === current.id ? { ...entry, color } : entry));
    this.changed();
    await this.edit("note", { page: current.page, id: current.id, index: current.index, color }, [current.page]);
  }

  async recolorNote(id: string, color: string): Promise<void> {
    const annot = this.annots.find((entry) => entry.id === id);
    if (!annot || annot.color === color) return;
    this.annots = this.annots.map((entry) => (entry.id === id ? { ...entry, color } : entry));
    this.changed();
    await this.edit("note", { page: annot.page, id, index: annot.index, color }, [annot.page]);
  }

  writeOnSelected(): void {
    const current = this.selectedAnnot;
    if (!current || current.source !== "annot") return;
    if (canHoldNote(current.kind) || current.kind === "freetext") this.openNote(current.id, true);
  }

  closeSignatureSheet(): void {
    this.signatureSheet = null;
    if (this.tool === "signature") this.tool = "select";
    this.changed();
  }

  async placeSignature(signature: SavedSignature, remember: boolean): Promise<void> {
    const sheet = this.signatureSheet;
    this.signatureSheet = null;
    this.changed();
    if (!sheet) return;
    if (remember) await this.registry.saveSignature(signature);
    const aspect = signature.height > 0 && signature.width > 0 ? signature.height / signature.width : 0.35;
    const field = this.fields.find((entry) => entry.kind === "signature" && entry.page === sheet.page && inside(sheet.at, entry.rect));
    const rect = field ? field.rect : { x: sheet.at.x, y: sheet.at.y, w: SIGNATURE_WIDTH, h: SIGNATURE_WIDTH * aspect };
    if (!signature.strokes.length && signature.text && keepsText(this.skills)) {
      this.tool = "select";
      this.selectedAnnot = null;
      const size = Math.max(8, Math.min(SIGNATURE_SIZE, ((field?.rect.h ?? Infinity) - 2 * TEXT_PAD) / LINE));
      const at = field ? { x: rect.x, y: rect.y } : sheet.at;
      this.askGlyphs(signature.text);
      const style: MarkStyle = { shape: "text", edges: "sharp", stroke: SIGNATURE_INK, fill: "", width: 1, line: "solid", opacity: 1, fontSize: size, strokes: [] };
      await this.addMark(sheet.page, style, boxOfText(signature.text, size, at, null, this.sizeOf(sheet.page)).rect, signature.text);
      if (!this.problem) this.showNotice("Signature placed — drag to move or resize");
      return;
    }
    const normStrokes = signature.strokes.map((stroke) => stroke.map(([x, y]) => [x / Math.max(1, signature.width), y / Math.max(1, signature.height)] as [number, number]));
    const strokes = normStrokes.map((stroke) => stroke.map(([x, y]) => [x * rect.w, y * rect.h] as [number, number]));
    const color = SIGNATURE_INK;
    const overlay: PendingOverlay = { ...this.newOverlay(sheet.page), kind: "signature", rect: { ...rect }, strokes: normStrokes, text: signature.text, color, width: 2 };
    const res = await this.editUnder(overlay, "signature", { page: sheet.page, rect, strokes, text: signature.text, color }, sheet.page);
    if (!res) return;
    const annotId = res.annotId;
    const index = parseAnnotIndex(annotId);
    if (annotId && index !== null) {
      this.signatureVisuals.set(annotId, { strokes: normStrokes, text: signature.text, color });
      this.selectedAnnot = {
        id: annotId,
        source: "annot",
        kind: "signature",
        rects: [{ ...rect }],
        path: null,
        page: sheet.page,
        index,
        rect: { ...rect },
        originalRect: { ...rect },
        mode: "idle",
        startPoint: { x: 0, y: 0 },
        strokes: normStrokes,
        text: signature.text,
        color,
        handle: null,
        style: null,
        ends: [],
      };
      this.showNotice("Signature placed — drag to move or resize");
    }
    this.tool = "select";
    this.changed();
  }

  async deleteSelectedAnnot(): Promise<void> {
    this.flushNudge();
    const current = this.selectedAnnot;
    if (!current) {
      if (this.focusedNote && !this.draft) await this.deleteAnnot(this.focusedNote);
      return;
    }
    if (current.source === "annot") {
      await this.deleteMark(current.id, current.page, current.index);
      return;
    }
    this.selectedAnnot = null;
    this.placed.delete(current.page);
    this.changed();
    if (current.source === "image") await this.edit("deleteImage", { page: current.page, imageId: current.id }, [current.page]);
    else await this.toolEdit("dropRedaction", { step: current.index }, "Removing the redaction…", "");
  }

  private newOverlay(page: number): { id: string; page: number; untilRev: number } {
    return { id: `ov-${++this.overlaySeq}`, page, untilRev: Number.POSITIVE_INFINITY };
  }

  private editUnder(overlay: PendingOverlay | null, op: Edit, params: Record<string, unknown>, page: number): Promise<EditResult | null> {
    return this.requestUnder(overlay, page, () => opsFor({ type: op, ...params }, this.skills));
  }

  private async requestUnder(overlay: PendingOverlay | null, page: number, build: () => Op[], joins = false, made: ((result: EditResult) => void) | null = null): Promise<EditResult | null> {
    if (overlay) this.pendingOverlays = [...this.pendingOverlays, overlay];
    this.changed();
    const result = await this.request(build, [page], null, false, joins, made);
    if (!overlay) return result;
    const untilRev = this.rev(page);
    this.pendingOverlays = result
      ? this.pendingOverlays.map((entry) => (entry.id === overlay.id ? { ...entry, untilRev } : entry))
      : this.pendingOverlays.filter((entry) => entry.id !== overlay.id);
    if (result) this.settlePage(page);
    this.changed();
    return result;
  }

  async edit(op: Edit, params: Record<string, unknown>, pages: number[], order: PageOrder | null = null): Promise<EditResult | null> {
    return this.request(() => opsFor({ type: op, ...params }, this.skills), pages, order, op === "setField");
  }

  private inTurn<T>(run: () => Promise<T>): Promise<T> {
    this.waiting++;
    const next = this.turn.then(run, run).finally(() => {
      if (--this.waiting === 0) this.renamed.clear();
    });
    this.turn = next.catch(() => {});
    return next;
  }

  private request(build: () => Op[], pages: number[], order: PageOrder | null = null, form = false, joins = false, made: ((result: EditResult) => void) | null = null): Promise<EditResult | null> {
    if (!form) this.annotTicket++;
    const docId = this.docId;
    const { failures } = this;
    return this.inTurn(async () => {
      if (docId !== this.docId) return null;
      const ops = docId ? build() : [];
      const outdated = failures !== this.failures && ops.some((op) => "index" in op || "indexes" in op);
      if (!ops.length || outdated) return null;
      const noted = made;
      let done: EditResult | null = null;
      let calls = 0;
      const changed = new Set<number>();
      const finish = () => {
        if (!done) return null;
        const result: EditResult = { ...(done as EditResult), changed: [...changed] };
        const last = this.undoOrders[this.undoOrders.length - 1];
        if (joins && last && !last.order) {
          this.undoOrders[this.undoOrders.length - 1] = { order: null, calls: last.calls + calls };
          this.redoOrders = [];
        } else this.recordOrders([order], calls);
        const keepsText = ops.every((op) => KEEPS_TEXT.has(op.type));
        if (!keepsText) this.forgetText();
        noted?.(result);
        this.apply(result, order, keepsText);
        if (!form) void this.loadAnnots();
        return result;
      };
      try {
        for (const op of ops) {
          const raw = await this.services.engine.request("edit", { docId, op });
          if (docId !== this.docId) return null;
          done = parseEdit(raw, pages);
          calls++;
          for (const page of done.changed) changed.add(page);
        }
        return finish();
      } catch (error) {
        if (docId === this.docId) {
          this.failures++;
          finish();
          if (form) void this.loadFields();
          else void this.loadAnnots();
          this.fail("edit", "Couldn't change the PDF", error, false);
        }
        return null;
      }
    });
  }

  private recordOrders(orders: Array<PageOrder | null>, calls = 1): void {
    this.undoOrders.push(...orders.map((order) => ({ order, calls })));
    this.redoOrders = [];
  }

  private apply(result: EditResult, order: PageOrder | null = null, keepsText = false): void {
    this.dirty = result.dirty;
    this.canUndo = result.canUndo;
    this.canRedo = result.canRedo;
    this.editStamp++;
    this.estimates.clear();
    const sizes = result.pages;
    if (sizes && (order || this.pagesDiffer(sizes))) {
      this.adoptPages(sizes, order ?? (sizes.length === this.sizes.length ? sizes.map((_, page) => page) : null));
    } else if (result.changed.length) {
      this.invalidatePages(result.changed);
    }
    if (this.flow && !keepsText) this.flowStale = true;
    if (this.mode === "read" && this.flowStale) void this.loadFlow();
    this.changed();
  }

  private adoptPages(sizes: Size[], order: PageOrder | null): void {
    const before = this.sizes;
    const anchor = this.page;
    const offset = before.length && this.viewport.width > 0 ? this.scroll.y - this.layout().rowTop(anchor) : 0;
    this.sizes = sizes;
    if (this.info) this.info = { ...this.info, pages: sizes };
    this.sizesStamp++;
    this.cachedLayout = null;
    this.placed.clear();
    if (order && order.length === sizes.length) {
      this.carryPages(order, before);
      this.page = follow(order, anchor);
    } else {
      this.baseRev++;
      this.clearRenders();
      this.page = Math.min(anchor, Math.max(0, sizes.length - 1));
    }
    if (this.viewport.width > 0 && this.mode === "page") this.scrollTo({ x: this.scroll.x, y: this.layout().rowTop(this.page) + offset });
    void this.loadFields();
    void this.runPlan();
  }

  private carryPages(order: PageOrder, before: Size[]): void {
    const rev = 1 + before.reduce((most, _, page) => Math.max(most, this.rev(page)), this.baseRev);
    const shown = new Map<number, Tile[]>();
    for (const [key, tile] of this.tiles) {
      if (keyRev(key) !== (this.held.get(tile.page) ?? this.rev(tile.page))) continue;
      const list = shown.get(tile.page);
      if (list) list.push(tile);
      else shown.set(tile.page, [tile]);
    }
    const tiles: Tile[] = [];
    const held = new Map<number, number>();
    const thumbs = new Map<number, Thumb>();
    order.forEach((old, page) => {
      if (old === null || !before[old] || Math.abs(before[old].w - this.sizes[page].w) > 0.01 || Math.abs(before[old].h - this.sizes[page].h) > 0.01) return;
      const thumb = this.thumbs.get(old);
      if (thumb) thumbs.set(page, thumb);
      for (const tile of shown.get(old) ?? []) {
        const key = tile.key.replace(/^\d+/, String(page));
        tiles.push({ ...tile, key, page });
        held.set(page, keyRev(key) ?? 0);
      }
    });
    this.trail.clear();
    const back = inverseOrder(order, before.length);
    this.annots = this.annots.flatMap((annot) => {
      const page = back[annot.page];
      return page === null || page === undefined ? [] : [{ ...annot, page, id: `${page}:${annot.index}` }];
    });
    this.carrySelection(back);
    this.clearRenders();
    this.pendingOverlays = [];
    for (const tile of tiles) this.tiles.set(tile.key, tile);
    this.held = held;
    this.thumbs = thumbs;
    const kept = new Set([...thumbs.values()].map((thumb) => thumb.path));
    this.looseThumbs = this.looseThumbs.filter((path) => !kept.has(path));
    this.thumbsStale = new Set(thumbs.keys());
    this.revs.clear();
    this.baseRev = rev;
  }

  private carrySelection(back: ReadonlyArray<number | null>): void {
    const current = this.selectedAnnot;
    if (!current) return;
    const page = back[current.page];
    const stays = current.source === "annot" && page !== null && page !== undefined;
    this.selectedAnnot = stays ? { ...current, page, id: `${page}:${current.index}` } : null;
  }

  private pagesDiffer(pages: Size[]): boolean {
    if (pages.length !== this.sizes.length) return true;
    return pages.some((size, index) => Math.abs(size.w - this.sizes[index].w) > 0.01 || Math.abs(size.h - this.sizes[index].h) > 0.01);
  }

  async undo(): Promise<void> {
    await this.history("undo");
  }

  async redo(): Promise<void> {
    await this.history("redo");
  }

  private history(method: "undo" | "redo"): Promise<void> {
    this.flushNudge();
    if (this.draft) this.cancelDraft();
    this.selectedAnnot = null;
    this.focusedNote = null;
    this.annotTicket++;
    const docId = this.docId;
    return this.inTurn(async () => {
      if (!docId || docId !== this.docId) return;
      try {
        const count = this.sizes.length;
        const from = method === "undo" ? this.undoOrders : this.redoOrders;
        const to = method === "undo" ? this.redoOrders : this.undoOrders;
        const step = from.pop() ?? null;
        const changed = new Set<number>();
        let result: EditResult | null = null;
        for (let call = 0; call < (step?.calls ?? 1); call++) {
          result = parseEdit(await this.services.engine.request(method, { docId }), this.sizes.map((_, index) => index));
          if (docId !== this.docId) return;
          for (const page of result.changed) changed.add(page);
        }
        if (!result) return;
        result = { ...result, changed: [...changed] };
        const order = step?.order ?? null;
        const applied = method === "undo" && order ? inverseOrder(order, result.pages?.length ?? count) : order;
        if (step) to.push(step);
        const touched = new Set(result.changed);
        this.pendingOverlays = this.pendingOverlays.filter((entry) => !touched.has(entry.page));
        for (const page of touched) this.lifts.clear(page);
        this.hold = this.draftHold = null;
        this.forgetText();
        this.apply(result, applied);
        void this.loadAnnots();
        if (this.fields.length) void this.loadFields();
      } catch (error) {
        this.fail("edit", method === "undo" ? "Couldn't undo" : "Couldn't redo", error, false);
      }
    });
  }

  async deleteAnnot(id: string): Promise<void> {
    const annot = this.annots.find((entry) => entry.id === id);
    if (annot) await this.deleteMark(id, annot.page, annot.index);
  }

  private async deleteMark(id: string, page: number, index: number): Promise<void> {
    const annot = this.annots.find((entry) => entry.id === id);
    const rect = annot && unionRect(annot.rects);
    const lifts = !!rect && canMove(annot.kind) && drawsWithout(this.skills);
    const cover = this.hold?.id === id ? this.hold : lifts ? this.lifts.grip(this.markOf({ id, source: "annot", page, index }, rect), this.rev(page), this.tileScale()) : null;
    this.hold = null;
    this.forgetMarks(page, [index, ...(annot?.replies ?? [])]);
    const result = await this.edit("deleteAnnot", { page, index }, [page]);
    if (cover) this.lifts.release(cover, result ? this.rev(page) : null);
    if (cover && result) this.settlePage(page);
    this.changed();
  }

  private shiftVisuals(page: number, removed: number[]): void {
    this.signatureVisuals = new Map([...this.signatureVisuals].flatMap(([key, visual]) => {
      const next = shiftedId(key, page, removed);
      return next === null ? [] : [[next, visual] as const];
    }));
  }

  private forgetMarks(page: number, removed: number[]): void {
    const kept = (entry: string | null) => (entry === null ? null : shiftedId(entry, page, removed));
    if (this.draft?.annotId && kept(this.draft.annotId) === null) this.draft = null;
    this.focusedNote = kept(this.focusedNote);
    this.hoveredNote = kept(this.hoveredNote);
    if (this.selectedAnnot?.source === "annot") {
      const next = kept(this.selectedAnnot.id);
      this.selectedAnnot = next === null ? null : { ...this.selectedAnnot, id: next, index: Number(next.split(":")[1]) };
    }
    this.shiftVisuals(page, removed);
    this.lifts.rename(page, (id) => shiftedId(id, page, removed));
    this.annots = withoutAnnots(this.annots, page, removed);
    this.changed();
  }

  async rotatePages(pages: number[], degrees: 90 | -90 | 180): Promise<void> {
    await this.edit("rotatePages", { pages, delta: degrees }, pages);
  }

  async deletePages(pages: number[]): Promise<void> {
    if (pages.length >= this.sizes.length) {
      this.problem = { kind: "edit", title: "Couldn't delete pages", message: "A PDF needs at least one page.", retry: false };
      this.changed();
      return;
    }
    await this.edit("deletePages", { pages }, pages, orderAfterDelete(this.sizes.length, pages));
  }

  async movePage(page: number, direction: 1 | -1): Promise<void> {
    const to = page + direction;
    if (to < 0 || to >= this.sizes.length) return;
    const order = this.sizes.map((_, index) => index);
    order[page] = to;
    order[to] = page;
    const result = await this.edit("reorderPages", { order }, [page, to], order);
    if (result) this.goToPage(to);
  }

  takesPages(): boolean {
    return this.status === "ready" && this.mode === "page" && !this.busy && this.tool === "select" && !this.sketching && !this.draft && !this.drop && !this.fieldEdit && !this.isZooming();
  }

  hoverGap(id: string, over: boolean): void {
    if (!over && this.gap !== id && this.nextGap !== id) return;
    if (this.gapTimer !== null) this.services.cancel(this.gapTimer);
    this.gapTimer = null;
    this.nextGap = over ? id : null;
    if (!over) {
      if (this.gap === null) return;
      this.gap = null;
      this.changed();
    } else if (this.gap !== id) {
      this.gapTimer = this.services.defer(() => {
        this.gapTimer = null;
        this.gap = this.nextGap;
        this.changed();
      }, GAP_INTENT_MS);
    }
  }

  private forgetGap(): void {
    if (this.gapTimer !== null) this.services.cancel(this.gapTimer);
    this.gapTimer = null;
    this.nextGap = null;
    this.gap = null;
  }

  async insertBlank(after: number): Promise<void> {
    this.forgetGap();
    const size = this.sizes[after] ?? this.sizes[0] ?? { w: 612, h: 792 };
    const result = await this.edit("insertBlank", { afterPage: after, width: size.w, height: size.h }, [after + 1], orderAfterInsert(this.sizes.length, after + 1, 1));
    if (result) this.goToPage(after + 1);
  }

  async setMode(mode: Mode): Promise<void> {
    this.mode = mode;
    if (mode === "read") {
      this.readFrom = this.page;
      this.aimRead(this.page);
    }
    this.changed();
    if (mode === "page") {
      if (this.page !== this.readFrom) {
        this.goToPage(this.page);
        return;
      }
      this.target = { top: this.scroll.y, left: this.scroll.x, nonce: this.target.nonce + 1 };
      this.schedulePlan();
      return;
    }
    if (this.flow && !this.flowStale) return;
    await this.loadFlow();
  }

  private forgetFlow(): void {
    this.flowTicket++;
    this.chunks.clear();
    this.chunksLoading.clear();
    this.flowPages = null;
    this.readHeights.clear();
    this.readGuesses.clear();
  }

  private async loadFlow(): Promise<void> {
    this.flowStale = false;
    this.flowTicket++;
    this.chunksLoading.clear();
    await this.loadChunk(this.chunkOf(this.readRun.first), true);
  }

  private async loadChunk(chunk: number, fresh = false): Promise<void> {
    const docId = this.docId;
    if (!docId || this.chunksLoading.has(chunk) || (!fresh && this.chunks.has(chunk))) return;
    this.chunksLoading.add(chunk);
    this.flowLoading = true;
    const ticket = this.flowTicket;
    const live = () => docId === this.docId && ticket === this.flowTicket;
    if (!this.flow) this.changed();
    try {
      const from = chunk * READ_CHUNK;
      const pages = Array.from({ length: Math.min(READ_CHUNK, this.sizes.length - from) }, (_, index) => from + index);
      const result = await this.services.engine.request("flow", this.readWhole() ? { docId } : { docId, pages }, { timeoutMs: 120000 });
      if (live()) this.takeChunk(chunk, parseFlow(result), parseBodySize(result), fresh);
    } catch (error) {
      if (live() && (fresh || !this.flow)) {
        this.mode = "page";
        this.flow = null;
        this.fail("edit", "Couldn't make a reading view", error, false);
      }
    } finally {
      if (ticket === this.flowTicket) this.chunksLoading.delete(chunk);
      this.flowLoading = this.chunksLoading.size > 0;
      this.changed();
    }
  }

  private takeChunk(chunk: number, blocks: FlowBlock[], body: number, fresh: boolean): void {
    if (fresh) {
      this.chunks.clear();
      this.readHeights.clear();
      this.readGuesses.clear();
      this.forgetCrops();
      this.flowBody = body;
      if (this.pick) this.clearReadSelection();
    }
    const empty = this.readRun.first === this.readRun.end;
    this.chunks.delete(chunk);
    this.chunks.set(chunk, blocks);
    const near = [this.chunkOf(this.readRun.first), this.chunkOf(Math.max(this.readRun.first, this.readRun.end - 1)), chunk];
    trimOldest(this.chunks, READ_CHUNKS, (known) => near.includes(known));
    this.flow = [...this.chunks].sort(([a], [b]) => a - b).flatMap(([, list]) => list);
    if (fresh && !empty) this.readRun = { ...this.readRun, end: this.readRun.first };
    if (this.mode === "read") this.followRead();
    if (empty) this.readTarget = { ...this.readTarget, nonce: this.readTarget.nonce + 1 };
  }

  private aimRead(page: number): void {
    const at = Math.min(Math.max(0, page), Math.max(0, this.sizes.length - 1));
    this.readRun = startRun(at);
    this.readTop = Math.max(0, this.readRun.y - (at === 0 ? 0 : READ_CLEARANCE));
    this.readTarget = { top: this.readTop, nonce: this.readTarget.nonce + 1 };
    this.readShift = null;
    this.readAim = at;
    this.followRead();
  }

  toggleReadMode(): void {
    void this.setMode(this.mode === "read" ? "page" : "read");
  }

  setReadPaper(paper: Paper): void {
    this.readPaper = paper;
    this.registry.savePrefs({ readPaper: paper });
    this.changed();
  }

  stepReadSize(direction: 1 | -1): void {
    const at = READ_SIZES.findIndex((size) => size >= this.readSize);
    const index = Math.min(READ_SIZES.length - 1, Math.max(0, (at < 0 ? READ_SIZES.length - 1 : at) + direction));
    this.readSize = READ_SIZES[index];
    this.registry.savePrefs({ readSize: this.readSize });
    this.changed();
  }

  async save(choose: boolean): Promise<boolean> {
    if (!this.docId || this.busy) return false;
    if (this.draft?.kind === "text") await this.commitDraft();
    const local = this.localPath();
    let target = choose ? null : local;
    if (!target) target = await this.services.chooseSavePath(this.name, ["pdf"]);
    if (!target) return false;
    return this.saveTo(target, choose && local !== null && target !== local);
  }

  private settleAt(target: string): void {
    this.unsaved = false;
    this.sourcePath = target;
    this.url = fileUrlOf(target);
    this.name = fileNameOf(this.url);
    void this.services.moveTab?.(this.tabId, this.url).catch(() => {});
  }

  localPath(): string | null {
    return this.savePath ?? this.sourcePath;
  }

  private async saveTo(target: string, copy = false): Promise<boolean> {
    const docId = this.docId;
    if (!docId || this.busy) return false;
    this.retrySave = null;
    this.busy = "Saving…";
    this.changed();
    try {
      const params: Record<string, unknown> = copy ? { docId, path: target, copy: true } : { docId, path: target };
      const saved = (await this.services.engine.request("save", params, { timeoutMs: 120000 })) as { canUndo?: unknown; canRedo?: unknown } | null;
      if (docId !== this.docId) return true;
      this.busy = null;
      if (copy) {
        this.showNotice(`Saved copy to ${baseName(target)}`);
        return true;
      }
      this.savePath = target;
      this.path = target;
      this.dirty = false;
      this.canUndo = saved?.canUndo === true;
      this.canRedo = saved?.canRedo === true;
      this.resetHistory();
      this.placed.clear();
      if (this.unsaved) this.settleAt(target);
      this.showNotice("Saved");
      return true;
    } catch (error) {
      this.retrySave = { path: target, copy };
      this.fail("save", "Couldn't save PDF", error, false);
      return false;
    }
  }

  async print(): Promise<void> {
    const docId = this.docId;
    if (!docId || this.busy) return;
    if (this.draft?.kind === "text") await this.commitDraft();
    if (docId !== this.docId || this.busy) return;
    this.busy = "Preparing to print…";
    this.changed();
    let temporary: string | null = null;
    try {
      let path = this.dirty || !this.path ? null : this.sourcePath ?? this.path;
      if (!path) {
        path = temporary = await this.services.stagingPath(`print-${hashText(docId)}.pdf`);
        await this.services.engine.request("save", { docId, path, copy: true }, { timeoutMs: 120000 });
      }
      await this.services.print(path);
      this.busy = null;
      this.changed();
    } catch (error) {
      this.fail("print", "Couldn't print PDF", error, false);
    } finally {
      this.discard(temporary);
    }
  }

  async exportMarkdown(): Promise<void> {
    const docId = this.docId;
    if (!docId) return;
    const target = await this.services.chooseSavePath(this.name.replace(/\.pdf$/i, "") + ".md", ["md"]);
    if (!target) return;
    this.busy = "Exporting…";
    this.changed();
    try {
      await this.services.engine.request("export", { docId, format: "markdown", destPath: target }, { timeoutMs: 300000 });
      this.busy = null;
      this.showNotice("Exported as Markdown");
    } catch (error) {
      this.fail("export", "Couldn't export PDF", error, false);
    }
  }

  async runOcr(page: number): Promise<void> {
    const docId = this.docId;
    if (!docId || this.busy) return;
    this.busy = `Recognizing text on page ${page + 1}…`;
    this.changed();
    try {
      const raw = await this.services.engine.request("ocrPage", { docId, page, embed: true }, { timeoutMs: 300000 });
      if (docId !== this.docId) return;
      this.busy = null;
      this.recordOrders([null]);
      this.forgetText();
      this.apply(parseEdit(raw, [page]));
      this.links.delete(page);
      this.showNotice(`Recognized text on page ${page + 1}`);
    } catch (error) {
      this.fail("ocr", "Couldn't recognize text", error, false);
    }
  }

  async callTool<T = Record<string, unknown>>(method: string, params: Record<string, unknown>, label: string, timeoutMs = 300000): Promise<T | null> {
    const docId = this.docId;
    if (this.busy) return null;
    this.busy = label;
    this.changed();
    try {
      const payload = docId && params.docId === undefined ? { docId, ...params } : params;
      const raw = (await this.services.engine.request(method, payload, { timeoutMs })) as T;
      this.busy = null;
      this.changed();
      return raw;
    } catch (error) {
      this.fail("edit", `${label.replace(/…$/, "")} failed`, error, false);
      return null;
    }
  }

  async applyToolEdit(method: string, params: Record<string, unknown>, label: string, notice: string, order: PageOrder | null = null): Promise<boolean> {
    return (await this.toolEdit(method, params, label, notice, order)) !== null;
  }

  private toolEdit(method: string, params: Record<string, unknown>, label: string, notice: string, order: PageOrder | null = null): Promise<EditResult | null> {
    if (!this.docId || this.busy) return Promise.resolve(null);
    this.busy = label;
    this.annotTicket++;
    this.changed();
    const docId = this.docId;
    return this.inTurn(async () => {
      if (!docId || docId !== this.docId) return null;
      try {
        const raw = await this.services.engine.request(method, { docId, ...params }, { timeoutMs: 300000 });
        if (docId !== this.docId) return null;
        this.busy = null;
        const result = parseEdit(raw, this.sizes.map((_, index) => index));
        this.recordOrders([order]);
        this.forgetText();
        this.apply(result, order);
        void this.loadAnnots();
        if (notice) this.showNotice(notice);
        return result;
      } catch (error) {
        if (docId === this.docId) this.fail("edit", `${label.replace(/…$/, "")} failed`, error, false);
        return null;
      }
    });
  }

  dragFiles(event: { phase: string; localX: number; localY: number; count: number; extensions: string[] }): void {
    if (this.status !== "ready" || this.mode !== "page" || !this.sizes.length) return;
    if (event.phase !== "over") {
      if (this.drop?.phase === "over") {
        this.drop = null;
        this.changed();
      }
      return;
    }
    const layout = this.layout();
    const at = { x: this.scroll.x + event.localX, y: this.scroll.y + event.localY };
    const { page, point } = toPage(layout, at);
    this.drop = { phase: "over", kind: dragKind(event.extensions), count: event.count, page, point, at, slot: insertionAt(layout, at) };
    this.changed();
  }

  async dropFiles(event: { paths: string[]; localX: number; localY: number }): Promise<void> {
    this.drop = null;
    this.changed();
    const { images, pdfs, others } = sortDrops(event.paths);
    for (const path of others) await this.services.openUrl(fileUrlOf(path)).catch(() => {});
    if (this.status !== "ready" || !this.sizes.length || this.mode !== "page") {
      for (const path of [...images, ...pdfs]) await this.services.openUrl(fileUrlOf(path)).catch(() => {});
      return;
    }
    const layout = this.layout();
    const at = { x: this.scroll.x + event.localX, y: this.scroll.y + event.localY };
    if (pdfs.length) {
      this.settleSelection();
      this.drop = { phase: "choose", paths: pdfs, at, slot: insertionAt(layout, at) };
      this.changed();
    }
    const { page, point } = toPage(layout, at);
    for (const [index, path] of images.entries()) await this.placeImage(path, page, { x: point.x + index * 18, y: point.y + index * 18 });
  }

  closeDrop(): void {
    if (!this.drop) return;
    this.drop = null;
    this.changed();
  }

  settleSelection(): void {
    this.dismissNote();
    this.selection = null;
    this.selectedAnnot = null;
    this.fieldEdit = null;
    this.changed();
  }

  async placeImage(path: string, page: number, at: Point): Promise<boolean> {
    const natural = this.canMoveImages() ? null : await this.naturalSize(path);
    const place = natural ? { rect: centeredRect(natural, this.sizes[page] ?? { w: 612, h: 792 }, at) } : { at: [at.x, at.y] };
    const result = await this.toolEdit("insertImage", { page, imagePath: path, ...place }, "Adding image…", "");
    if (result) this.showImage(result, path, page);
    return result !== null;
  }

  async placeImageIn(path: string, page: number, rect: Rect): Promise<boolean> {
    const natural = this.canMoveImages() ? null : await this.naturalSize(path);
    const result = await this.toolEdit("insertImage", { page, imagePath: path, rect: natural ? containedRect(natural, rect) : rect, contain: true }, "Adding image…", "");
    if (result) this.showImage(result, path, page);
    return result !== null;
  }

  canMoveImages(): boolean {
    return this.skills.edits.has("moveImage") && this.skills.methods.has("placed");
  }

  private async naturalSize(path: string): Promise<Size> {
    const known = this.naturalSizes.get(path);
    if (known) return known;
    let size: Size = { w: 240, h: 180 };
    let sheet: string | null = null;
    try {
      sheet = await this.services.stagingPath(`image-${hashText(path)}.pdf`);
      await this.services.engine.request("imagesToPdf", { paths: [path], destPath: sheet, pageSize: "fit", marginPt: 0, landscape: false });
      const opened = parseInfo(await this.services.engine.request("open", { path: sheet }));
      if (opened.docId) await this.services.engine.request("close", { docId: opened.docId }).catch(() => {});
      size = opened.pages[0] ?? size;
      this.naturalSizes.set(path, size);
    } catch {
      this.naturalSizes.delete(path);
    } finally {
      this.discard(sheet);
    }
    return size;
  }

  private showImage(result: EditResult, path: string, page: number): void {
    if (!this.canMoveImages()) {
      this.tool = "select";
      this.showNotice("Image added. Undo takes it back.");
      return;
    }
    if (!result.imageId || !result.rect) return;
    const { imageId, rect } = result;
    this.imagePaths.set(imageId, path);
    const placed = this.placed.get(page);
    this.placed.set(page, { rev: this.rev(page), images: [...(placed?.images ?? []), { id: imageId, rect }], redactions: placed?.redactions ?? [] });
    if (this.tool !== "select") this.tool = "select";
    this.selection = null;
    this.selectedAnnot = this.otherSelection("image", imageId, page, 0, [rect], "idle", { x: 0, y: 0 });
    this.changed();
  }

  async insertPdfs(paths: string[], at: number): Promise<boolean> {
    let slot = at;
    let added = 0;
    for (const path of paths) {
      const before = this.sizes.length;
      const result = await this.insertPdf(path, slot);
      if (!result) return false;
      slot += this.sizes.length - before;
      added += this.sizes.length - before;
    }
    this.goToPage(at);
    this.showNotice(`Added ${added} page${added === 1 ? "" : "s"}`);
    return true;
  }

  private async insertPdf(path: string, at: number): Promise<EditResult | null> {
    if (!this.docId || this.busy) return null;
    this.busy = "Adding pages…";
    this.annotTicket++;
    this.changed();
    const docId = this.docId;
    return this.inTurn(async () => {
      if (!docId || docId !== this.docId) return null;
      try {
        const raw = await this.services.engine.request("insertPdf", { docId, path, at }, { timeoutMs: 300000 });
        if (docId !== this.docId) return null;
        this.busy = null;
        const count = this.sizes.length;
        const result = parseEdit(raw, []);
        const order = orderAfterInsert(count, at, Math.max(0, (result.pages?.length ?? count) - count));
        this.recordOrders([order]);
        this.forgetText();
        this.apply(result, order);
        void this.loadAnnots();
        return result;
      } catch (error) {
        if (docId === this.docId) this.fail("edit", "Couldn't add those pages", isPasswordError(error) ? new Error("That PDF is locked. Unlock it with Tools › Protect first.") : error, false);
        return null;
      }
    });
  }

  async organizePages(items: Array<{ page: number | null; rotate?: number; width?: number; height?: number }>): Promise<boolean> {
    return this.applyToolEdit("organizePages", { items }, "Organizing pages…", "Updated pages", items.map((item) => item.page));
  }

  async mergePdfs(paths: string[], destPath: string, outlineMode: "keep" | "files" | "none" = "keep"): Promise<{ path: string; bytes: number; pageCount: number } | null> {
    const result = await this.callTool<{ path: string; bytes: number; pageCount: number }>("mergePdfs", { paths, destPath, outlineMode }, "Merging PDFs…");
    if (result) {
      this.showNotice(`Merged ${result.pageCount} pages into ${baseName(result.path)}`);
      void this.services.openUrl(fileUrlOf(result.path));
    }
    return result;
  }

  async splitPdf(params: { destDir: string; mode: "ranges" | "every" | "all"; ranges?: string; every?: number; prefix?: string }): Promise<{ count: number; files: Array<{ path: string; pages: number[]; bytes: number }> } | null> {
    const result = await this.callTool<{ count: number; files: Array<{ path: string; pages: number[]; bytes: number }> }>("splitPdf", params, "Splitting PDF…");
    if (result) this.showNotice(`Split into ${result.count} PDF${result.count === 1 ? "" : "s"}`);
    return result;
  }

  async extractPages(pages: number[], destPath: string): Promise<{ path: string; bytes: number; pageCount: number } | null> {
    const result = await this.callTool<{ path: string; bytes: number; pageCount: number }>("extractPages", { pages, destPath }, "Extracting pages…");
    if (result) {
      this.showNotice(`Extracted ${result.pageCount} page${result.pageCount === 1 ? "" : "s"} to ${baseName(result.path)}`);
      void this.services.openUrl(fileUrlOf(result.path));
    }
    return result;
  }

  async compressPdf(choice: { level: CompressLevel; targetBytes: number | null }): Promise<{ targetBytes?: number; met?: boolean; path: string; originalBytes: number; compressedBytes: number; savedBytes: number; savedPercent: number; imagesRecompressed?: number } | null> {
    const target = await this.services.chooseSavePath(this.name.replace(/\.pdf$/i, "") + "-compressed.pdf", ["pdf"]);
    if (!target) return null;
    type Compressed = { targetBytes?: number; met?: boolean; path: string; originalBytes: number; compressedBytes: number; savedBytes: number; savedPercent: number; imagesRecompressed?: number };
    const { targetBytes } = choice;
    if (targetBytes === null || keepsStyle(this.skills)) return this.callTool<Compressed>("compressPdf", { destPath: target, ...(targetBytes === null ? { level: choice.level } : { targetBytes }) }, "Compressing PDF…");
    let result: Compressed | null = null;
    for (const level of ["low", "recommended", "extreme"]) {
      result = await this.callTool<Compressed>("compressPdf", { destPath: target, level }, "Compressing PDF…");
      if (!result || result.compressedBytes <= targetBytes) break;
    }
    return result && { ...result, targetBytes, met: result.compressedBytes <= targetBytes };
  }

  async repairPdf(sourcePath: string | null): Promise<{ path: string; bytes: number; pageCount: number; damaged?: boolean; summary: string; repairs?: Array<{ kind: string; count?: number | null; description: string }>; objectsRecovered?: number | null; objectsLost?: number } | null> {
    const base = sourcePath ? baseName(sourcePath) : this.name;
    const target = await this.services.chooseSavePath(base.replace(/\.pdf$/i, "") + "-repaired.pdf", ["pdf"]);
    if (!target) return null;
    const params: Record<string, unknown> = sourcePath ? { sourcePath, destPath: target } : { destPath: target };
    const result = await this.callTool<{ path: string; bytes: number; pageCount: number; damaged?: boolean; summary: string; repairs?: Array<{ kind: string; count?: number | null; description: string }>; objectsRecovered?: number | null; objectsLost?: number }>("repairPdf", params, "Repairing PDF…");
    if (result) this.showNotice(`Saved repaired PDF to ${baseName(result.path)}`);
    return result;
  }

  async ocrDocument(options: { pages: number[] | null; dpi: number; embed: boolean }): Promise<{ pagesProcessed: number; totalWords: number; embedded: boolean; failedPages: number[] } | null> {
    const docId = this.docId;
    if (!docId || this.busy) return null;
    this.busy = "Running offline OCR…";
    this.changed();
    try {
      const raw = (await this.services.engine.request(
        "ocrDocument",
        { docId, pages: options.pages ?? undefined, dpi: options.dpi, embed: options.embed },
        { timeoutMs: 600000 },
      )) as { status?: unknown; pagesProcessed: number; totalWords: number; embedded: boolean; changed?: number[]; failedPages: number[] };
      if (docId !== this.docId) return null;
      this.busy = null;
      this.recordOrders((raw.changed ?? []).map(() => null));
      this.forgetText();
      if (raw.status) this.apply(parseEdit(raw.status, raw.changed ?? []));
      this.showNotice(`OCR complete (${raw.totalWords} words across ${raw.pagesProcessed} page${raw.pagesProcessed === 1 ? "" : "s"})`);
      return raw;
    } catch (error) {
      this.fail("ocr", "Couldn't run OCR", error, false);
      return null;
    }
  }

  async protectPdf(options: { userPassword: string; ownerPassword: string; allowPrint: boolean; allowCopy: boolean; allowModify: boolean; allowAnnotate: boolean }): Promise<{ path: string; bytes: number; encrypted: boolean } | null> {
    const target = await this.services.chooseSavePath(this.name.replace(/\.pdf$/i, "") + "-protected.pdf", ["pdf"]);
    if (!target) return null;
    const result = await this.callTool<{ path: string; bytes: number; encrypted: boolean }>("protectPdf", { destPath: target, ...options }, "Encrypting PDF…");
    if (result) this.showNotice(`Saved protected PDF to ${baseName(result.path)}`);
    return result;
  }

  async unlockPdf(options: { sourcePath: string | null; password: string }): Promise<{ path: string; bytes: number; encrypted: boolean } | null> {
    const base = options.sourcePath ? baseName(options.sourcePath) : this.name;
    const target = await this.services.chooseSavePath(base.replace(/\.pdf$/i, "") + "-unlocked.pdf", ["pdf"]);
    if (!target) return null;
    const params: Record<string, unknown> = { destPath: target };
    if (options.sourcePath) params.sourcePath = options.sourcePath;
    if (options.password) params.password = options.password;
    const result = await this.callTool<{ path: string; bytes: number; encrypted: boolean }>("unlockPdf", params, "Unlocking PDF…");
    if (result) this.showNotice(`Saved unlocked PDF to ${baseName(result.path)}`);
    return result;
  }

  async imagesToPdf(params: { paths: string[]; pageSize: "fit" | "letter" | "a4"; marginPt: number; landscape: boolean }): Promise<{ path: string; bytes: number; pageCount: number } | null> {
    const target = await this.services.chooseSavePath("images.pdf", ["pdf"]);
    if (!target) return null;
    const result = await this.callTool<{ path: string; bytes: number; pageCount: number }>("imagesToPdf", { ...params, destPath: target }, "Creating PDF from images…");
    if (result) {
      this.showNotice(`Created ${result.pageCount}-page PDF at ${baseName(result.path)}`);
      void this.services.openUrl(fileUrlOf(result.path));
    }
    return result;
  }

  async pdfToImages(params: { format: "jpg" | "png"; dpi: number; quality: number; mode: "pages" | "extract"; pages?: number[] }, defaultName: string): Promise<{ path: string; bytes: number; count: number; format: string } | null> {
    const ext = defaultName.endsWith(".zip") ? ["zip"] : [params.format];
    const target = await this.services.chooseSavePath(defaultName, ext);
    if (!target) return null;
    const result = await this.callTool<{ path: string; bytes: number; count: number; format: string }>("pdfToImages", { ...params, destPath: target }, "Exporting images…");
    if (result) this.showNotice(`Exported ${result.count} image${result.count === 1 ? "" : "s"} to ${baseName(result.path)}`);
    return result;
  }

  async exportDocument(params: { format: "docx" | "xlsx" | "markdown" | "text"; pages?: number[] }, defaultName: string): Promise<{ path: string; bytes: number; format: string; report?: Record<string, unknown> } | null> {
    const ext = params.format === "markdown" ? ["md"] : params.format === "text" ? ["txt"] : [params.format];
    const target = await this.services.chooseSavePath(defaultName, ext);
    if (!target) return null;
    const result = await this.callTool<{ path: string; bytes: number; format: string; report?: Record<string, unknown> }>("exportDocument", { ...params, destPath: target }, `Exporting ${params.format.toUpperCase()}…`);
    if (result) this.showNotice(`Exported ${baseName(result.path)}`);
    return result;
  }

  async convertPdfA(level: "2b"): Promise<{ path: string; bytes: number; level: "2b"; conformant: boolean; warnings: string[] } | null> {
    const target = await this.services.chooseSavePath(this.name.replace(/\.pdf$/i, "") + "-pdfa.pdf", ["pdf"]);
    if (!target) return null;
    const result = await this.callTool<{ path: string; bytes: number; level: "2b"; conformant: boolean; warnings: string[] }>("convertPdfA", { destPath: target, level }, "Converting to PDF/A…");
    if (result) this.showNotice(`Saved PDF/A-${result.level} to ${baseName(result.path)}`);
    return result;
  }

  async addPageNumbers(params: Record<string, unknown>): Promise<boolean> {
    return this.applyToolEdit("addPageNumbers", params, "Adding page numbers…", "Added page numbers");
  }

  async addWatermark(params: Record<string, unknown>): Promise<boolean> {
    return this.applyToolEdit("addWatermark", params, "Adding watermark…", "Added watermark");
  }

  async cropPages(params: Record<string, unknown>): Promise<boolean> {
    return this.applyToolEdit("cropPages", params, "Cropping pages…", "Cropped pages");
  }

  addShape(sketch: Sketch & { page: number }): Promise<void> {
    return this.addSketch(sketch);
  }

  async comparePdfs(otherPath: string): Promise<Record<string, unknown> | null> {
    return this.callTool<Record<string, unknown>>("comparePdfs", { otherPath }, "Comparing PDFs…");
  }

  async saveAttachment(name: string): Promise<void> {
    const docId = this.docId;
    if (!docId) return;
    const target = await this.services.chooseSavePath(name, []);
    if (!target) return;
    try {
      const attachment = this.attachments.find((entry) => entry.name === name);
      await this.services.engine.request("saveAttachment", attachment ? { docId, index: attachment.index, name, destPath: target } : { docId, name, destPath: target });
      this.showNotice(`Saved ${name}`);
    } catch (error) {
      this.fail("attachment", "Couldn't save attachment", error, false);
    }
  }

  canEscape(): boolean {
    return !!(this.drop || this.pinDrag || this.picker || this.drawing || this.corners || this.imageGhost?.from || this.erasing || this.readSelection || this.fieldEdit || this.draft || this.signatureSheet || this.selectedAnnot || this.focusedNote || this.find.open || this.selection) || this.tool !== "select" || (!!this.problem && this.status === "ready");
  }

  escape(): boolean {
    if (this.drop) this.closeDrop();
    else if (this.picker) this.togglePicker(this.picker.subject);
    else if (this.drawing || this.corners || this.imageGhost?.from || this.erasing) {
      this.endDrawing();
      this.press = null;
      this.changed();
    } else if (this.press?.moved && this.selectedAnnot && this.selectedAnnot.mode !== "idle") this.cancelDrag();
    else if (this.pinDrag) {
      this.pinDrag = this.press = null;
      this.changed();
    } else if (this.readSelection) this.clearReadSelection();
    else if (this.fieldEdit) this.cancelFieldEdit();
    else if (this.draft?.kind === "text") void this.commitDraft();
    else if (this.draft) this.cancelDraft();
    else if (this.signatureSheet) this.closeSignatureSheet();
    else if (this.selectedAnnot || this.focusedNote) {
      this.selectedAnnot = null;
      this.focusedNote = null;
      this.changed();
    } else if (this.find.open) this.closeFind();
    else if (this.selection) this.clearSelection();
    else if (this.tool !== "select") this.setTool("select");
    else if (this.problem && this.status === "ready") this.dismissProblem();
    else if (this.mode === "read") void this.setMode("page");
    else return false;
    return true;
  }

  async run(command: string): Promise<boolean> {
    switch (command) {
      case "pdf-viewer.find":
        this.openFind();
        return true;
      case "pdf-viewer.toggleSidebar":
        this.toggleSidebar();
        return true;
      case "pdf-viewer.toggleReadMode":
        this.toggleReadMode();
        return true;
      case "pdf-viewer.save":
        await this.save(false);
        return true;
      case "pdf-viewer.saveAs":
        await this.save(true);
        return true;
      case "pdf-viewer.findNext":
        this.stepMatch(1);
        return true;
      case "pdf-viewer.findPrevious":
        this.stepMatch(-1);
        return true;
      case "pdf-viewer.actualSize":
        this.zoomTo(1);
        return true;
      case "pdf-viewer.duplicate":
        await this.duplicateSelected();
        return true;
      case "pdf-viewer.print":
        await this.print();
        return true;
      case "pdf-viewer.back":
        this.retrace(-1);
        return true;
      case "pdf-viewer.forward":
        this.retrace(1);
        return true;
      case "pdf-viewer.zoomIn":
        this.zoomStep(1);
        return true;
      case "pdf-viewer.zoomOut":
        this.zoomStep(-1);
        return true;
      case "pdf-viewer.fitWidth":
        this.setZoomMode("fitWidth");
        return true;
      case "pdf-viewer.fitPage":
        this.setZoomMode("fitPage");
        return true;
      case "pdf-viewer.insertBlank":
        await this.insertBlank(this.page);
        return true;
      case "pdf-viewer.moveToolbar":
        this.registry.placeToolbar(this.toolbarEdge === "top" ? "bottom" : "top");
        return true;
      case "pdf-viewer.runOcr":
        await this.runOcr(this.page);
        return true;
      default:
        return false;
    }
  }

  visibleRange(): [number, number] {
    if (!this.sizes.length || this.viewport.height <= 0) return [0, Math.min(this.sizes.length, 3)];
    const layout = this.layout();
    return range(layout, this.scroll.y - this.viewport.height * 0.5, this.scroll.y + this.viewport.height * 1.5);
  }
}

function baseName(path: string): string {
  const parts = path.replace(/\\/g, "/").split("/");
  return parts[parts.length - 1] || path;
}

function friendly(error: unknown): string {
  if (error instanceof RpcError) return /^unknown (edit|method|shape)\b/.test(error.message) ? "This needs a newer PDF engine. Update the plugin to use it." : error.message;
  const text = messageOf(error);
  return text.length > 240 ? `${text.slice(0, 239)}…` : text;
}

export function signatureSize(rect: Rect): number {
  return Math.max(6, Math.min(96, rect.h * 0.6));
}

export function buildSignature(id: string, strokes: Array<Array<[number, number]>>, text: string | null): SavedSignature | null {
  const name = (text ?? "").trim();
  const drawn = strokes.filter((stroke) => stroke.length > 1);
  if (!drawn.length) {
    if (!name) return null;
    return { id, name, strokes: [], text: name, width: Math.max(80, name.length * 14), height: 36 };
  }
  let x0 = Infinity;
  let y0 = Infinity;
  let x1 = -Infinity;
  let y1 = -Infinity;
  for (const stroke of drawn) {
    for (const [x, y] of stroke) {
      x0 = Math.min(x0, x);
      y0 = Math.min(y0, y);
      x1 = Math.max(x1, x);
      y1 = Math.max(y1, y);
    }
  }
  const pad = 2;
  const moved = drawn.map((stroke) => stroke.map(([x, y]) => [x - x0 + pad, y - y0 + pad] as [number, number]));
  return { id, name: name || "Signature", strokes: moved, text: null, width: Math.max(1, x1 - x0) + pad * 2, height: Math.max(1, y1 - y0) + pad * 2 };
}

const PREFS_KEY = "prefs";
const SIGNATURES_KEY = "signatures";

export function mergePrefs(stored: unknown): Prefs {
  const raw = stored && typeof stored === "object" ? (stored as Partial<Prefs>) : {};
  const papers: Paper[] = ["theme", "light", "sepia", "dark"];
  const rows: RowSetting[] = [1, 2, 4, 8, "auto"];
  const modes: ZoomMode[] = ["auto", "fitWidth", "fitPage"];
  const validHex = (v: unknown): v is string => typeof v === "string" && /^#[0-9a-f]{6}$/i.test(v);
  return {
    paper: papers.includes(raw.paper as Paper) ? (raw.paper as Paper) : DEFAULT_PREFS.paper,
    perRow: rows.includes(raw.perRow as RowSetting) ? (raw.perRow as RowSetting) : DEFAULT_PREFS.perRow,
    zoomMode: modes.includes(raw.zoomMode as ZoomMode) ? (raw.zoomMode as ZoomMode) : DEFAULT_PREFS.zoomMode,
    readPaper: papers.includes(raw.readPaper as Paper) ? (raw.readPaper as Paper) : DEFAULT_PREFS.readPaper,
    readSize: READ_SIZES.includes(raw.readSize as number) ? (raw.readSize as number) : DEFAULT_PREFS.readSize,
    color: validHex(raw.color) ? raw.color : DEFAULT_PREFS.color,
    inkColor: validHex(raw.inkColor) ? raw.inkColor : DEFAULT_PREFS.inkColor,
    inkWidth: typeof raw.inkWidth === "number" && Number.isFinite(raw.inkWidth) ? Math.max(0.5, Math.min(32, raw.inkWidth)) : DEFAULT_PREFS.inkWidth,
    fillColor: raw.fillColor === "" || validHex(raw.fillColor) ? raw.fillColor : DEFAULT_PREFS.fillColor,
    strokeStyle: raw.strokeStyle === "dashed" || raw.strokeStyle === "dotted" ? raw.strokeStyle : "solid",
    edges: raw.edges === "sharp" ? "sharp" : "round",
    shortcuts: mergeBindings(raw.shortcuts),
    inkOpacity: typeof raw.inkOpacity === "number" && Number.isFinite(raw.inkOpacity) ? Math.max(0.15, Math.min(1, raw.inkOpacity)) : DEFAULT_PREFS.inkOpacity,
    sidebarOpen: typeof raw.sidebarOpen === "boolean" ? raw.sidebarOpen : DEFAULT_PREFS.sidebarOpen,
    cover: typeof raw.cover === "boolean" ? raw.cover : DEFAULT_PREFS.cover,
    r2l: typeof raw.r2l === "boolean" ? raw.r2l : DEFAULT_PREFS.r2l,
    bars: raw.bars === "two" ? "two" : "one",
    toolbarPosition: raw.toolbarPosition === "bottom" ? "bottom" : "top",
  };
}

export function mergeSignatures(stored: unknown): SavedSignature[] {
  if (!Array.isArray(stored)) return [];
  return stored
    .filter((entry): entry is SavedSignature => !!entry && typeof entry === "object" && typeof (entry as SavedSignature).id === "string")
    .map((entry) => ({
      id: entry.id,
      name: typeof entry.name === "string" ? entry.name : "Signature",
      strokes: Array.isArray(entry.strokes) ? entry.strokes : [],
      text: typeof entry.text === "string" ? entry.text : null,
      width: typeof entry.width === "number" ? entry.width : 320,
      height: typeof entry.height === "number" ? entry.height : 120,
    }))
    .slice(0, 12);
}

export class Registry {
  readonly services: Services;
  readonly docs = new Map<string, DocumentStore>();
  private readonly byDoc = new Map<string, DocumentStore>();
  prefs: Prefs = { ...DEFAULT_PREFS };
  signatures: SavedSignature[] = [];
  activeTabId: string | null = null;
  themeDark = false;
  pane: string | null = null;
  private prefsLoaded: Promise<void> | null = null;
  private readonly listeners = new Set<() => void>();

  constructor(services: Services) {
    this.services = services;
    this.themeDark = services.isDark?.() ?? false;
    this.pane = services.themePane?.() ?? null;
    services.onThemeChange?.((dark) => this.setThemeDark(dark));
    services.engine.onTile((event) => this.byDoc.get(event.docId)?.takeTile(event));
    services.engine.onFind((event) => this.byDoc.get(event.docId)?.takeFind(event));
    services.engine.onRestart(() => {
      this.byDoc.clear();
      for (const doc of this.docs.values()) void doc.reopen();
    });
  }

  setThemeDark(dark: boolean): void {
    const pane = this.services.themePane?.() ?? null;
    if (this.themeDark === dark && this.pane === pane) return;
    this.themeDark = dark;
    this.pane = pane;
    for (const listener of [...this.listeners]) listener();
    for (const doc of this.docs.values()) doc.onHostThemeChanged();
  }

  loadPrefs(): Promise<void> {
    if (!this.prefsLoaded) {
      this.prefsLoaded = (async () => {
        const [prefs, signatures] = await Promise.all([
          this.services.readPref(PREFS_KEY).catch(() => null),
          this.services.readPref(SIGNATURES_KEY).catch(() => null),
        ]);
        this.prefs = mergePrefs(prefs);
        this.signatures = mergeSignatures(signatures);
        for (const doc of this.docs.values()) doc.makeRoom(true);
        this.emit();
      })();
    }
    return this.prefsLoaded;
  }

  savePrefs(patch: Partial<Prefs>): void {
    this.prefs = mergePrefs({ ...this.prefs, ...patch });
    void this.services.writePref(PREFS_KEY, this.prefs).catch(() => {});
  }

  get bindings(): Bindings {
    return this.prefs.shortcuts;
  }

  placeToolbar(edge: Edge): void {
    if (this.prefs.toolbarPosition === edge) return;
    this.savePrefs({ toolbarPosition: edge });
    for (const doc of this.docs.values()) doc.makeRoom();
    this.emit();
  }

  bindKey(id: string, chord: string | null): void {
    this.setBindings(rebind(this.bindings, id, chord));
  }

  restoreKeys(id: string | null): void {
    this.setBindings(id === null ? {} : restore(this.bindings, id));
  }

  private setBindings(shortcuts: Bindings): void {
    this.savePrefs({ shortcuts });
    this.emit();
  }

  async saveSignature(signature: SavedSignature): Promise<void> {
    this.signatures = [signature, ...this.signatures.filter((entry) => entry.id !== signature.id)].slice(0, 12);
    this.emit();
    await this.services.writePref(SIGNATURES_KEY, this.signatures).catch(() => {});
  }

  async removeSignature(id: string): Promise<void> {
    this.signatures = this.signatures.filter((entry) => entry.id !== id);
    this.emit();
    await this.services.writePref(SIGNATURES_KEY, this.signatures).catch(() => {});
  }

  onChange(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  private emit(): void {
    for (const listener of [...this.listeners]) listener();
    for (const doc of this.docs.values()) doc.changed();
  }

  get(tabId: string): DocumentStore | null {
    return this.docs.get(tabId) ?? null;
  }

  open(tabId: string, url: string): DocumentStore {
    let doc = this.docs.get(tabId);
    if (!doc) {
      doc = new DocumentStore(tabId, this);
      this.docs.set(tabId, doc);
    } else if (documentKey(doc.url) === documentKey(url) && doc.status !== "error" && doc.status !== "idle") {
      return doc;
    }
    void doc.load(url);
    return doc;
  }

  async close(tabId: string): Promise<void> {
    const doc = this.docs.get(tabId);
    if (!doc) return;
    this.docs.delete(tabId);
    await doc.dispose();
  }

  route(docId: string, doc: DocumentStore): void {
    this.byDoc.set(docId, doc);
  }

  unroute(docId: string): void {
    this.byDoc.delete(docId);
  }

  routed(docId: string): DocumentStore | null {
    return this.byDoc.get(docId) ?? null;
  }

  async run(tabId: string | null, command: string): Promise<boolean> {
    const doc = tabId ? this.docs.get(tabId) : null;
    if (!doc) return false;
    return doc.run(command);
  }
}

export function sharedRegistry(create: () => Registry): Registry {
  const holder = globalThis as unknown as { __darklinePdf?: Registry };
  if (!holder.__darklinePdf) holder.__darklinePdf = create();
  return holder.__darklinePdf;
}
