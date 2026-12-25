import type { KeyPayload, ViewContext } from "ardia/ui";
import { active } from "ardia/tabs";
import { initialCompareViewState } from "./compare.ts";
import type { CompareResult } from "./compare.ts";
import { CompareView } from "./components/CompareView.tsx";
import { ConvertModal } from "./components/ConvertModal.tsx";
import { FindBar } from "./components/FindBar.tsx";
import { LayoutModal } from "./components/LayoutModal.tsx";
import { OrganizeModal } from "./components/OrganizeModal.tsx";
import { EmptyState, PasswordSheet, ProblemPill, TrailPill, SignatureSheet, StatusPill } from "./components/Overlays.tsx";
import { DrawPanel, panelPlace, roomForPanel } from "./components/Draw.tsx";
import type { DropChoice } from "./components/Drops.tsx";
import { ShortcutsSheet } from "./components/ShortcutsSheet.tsx";
import { DocumentStatus, PageCanvas } from "./components/PageCanvas.tsx";
import { ReadMode } from "./components/ReadMode.tsx";
import { SecurityModal } from "./components/SecurityModal.tsx";
import { SIDEBAR_WIDTH, Sidebar } from "./components/Sidebar.tsx";
import { NO_POPOVERS, Toolbar, openSubBar } from "./components/Toolbar.tsx";
import { initialConvertState, suggestedExportName } from "./convert.ts";
import { chooseOutputDir, chooseSaveFile, isMac, openFile, openPicked, pickImages, pickPdfs, pickSinglePdf, registry, watcher, pastedText, claimKeys, followGlass, openBlank } from "./host.ts";
import { keyAction } from "./keys.ts";
import { pickTool } from "./pick.ts";
import { chordOf, commandFor, normalizeKey, validChord } from "./shortcuts.ts";
import { initialLayoutModalState } from "./layout-ops.ts";
import { px } from "./look.ts";
import { buildOrganizeItems, extractSelection, initialOrganizeState, sanitizeSplitPrefix, splitEveryValue } from "./organize.ts";
import { beginFrame, pressIsClaimed } from "./press.ts";
import { initialSecurityState } from "./security.ts";
import type { DocumentStore } from "./store.ts";
import type { ToolTarget } from "./tools.ts";
import { CONTAIN, MotionProbe, Presence, SheetStage, paneLook } from "./ui/index.ts";
import type { Feedback } from "./ui/index.ts";
import { initialUi } from "./view-state.ts";
import type { SetUi, ToolSheet, Ui } from "./view-state.ts";

type Props = { tabId?: string };

const MAX_WAITS = 40;

function recordKey(doc: DocumentStore, ui: Ui, setUi: SetUi, event: KeyPayload): void {
  const id = ui.recording;
  const { registry } = doc;
  const chord = chordOf(event, isMac());
  if (!id || !chord) return;
  if (chord === "escape") {
    setUi({ recording: null, conflict: null });
    return;
  }
  if (chord === "backspace" || chord === "delete") {
    registry.bindKey(id, null);
    setUi({ recording: null, conflict: null });
    return;
  }
  if (!validChord(chord)) return;
  const holder = commandFor(chord, registry.bindings);
  if (holder && holder.id !== id) {
    setUi({ conflict: chord });
    return;
  }
  registry.bindKey(id, chord);
  setUi({ recording: null, conflict: null });
}

const NUDGES: Record<string, [number, number]> = { left: [-1, 0], right: [1, 0], up: [0, -1], down: [0, 1] };

function nudges(doc: DocumentStore, event: KeyPayload): boolean {
  const step = NUDGES[normalizeKey(event.key)];
  const { alt, control, platform, shift } = event.modifiers;
  if (!step || alt || control || platform || doc.mode === "read") return false;
  const reach = shift ? 10 : 1;
  return doc.nudge(step[0] * reach, step[1] * reach);
}

function drawKeys(doc: DocumentStore, event: KeyPayload): boolean {
  const key = normalizeKey(event.key);
  if (doc.corners) {
    if (key === "enter") return doc.closePolygon();
    if (key === "backspace" || key === "delete") return doc.dropCorner();
  }
  if (doc.draft?.kind !== "text") return false;
  const command = isMac() ? event.modifiers.platform : event.modifiers.control;
  if (key === "escape" || (key === "enter" && command)) void doc.commitDraft();
  else if (command && key === "v") {
    const place = doc.typingAt();
    void pastedText().then((words) => (place === doc.typingAt() ? doc.typeWords(words) : undefined));
  }
  else if (command && (key === "c" || key === "x")) void doc.cutTyped(key === "x");
  else if (command && (key === "s" || key === "p")) {
    void doc.commitDraft();
    return false;
  } else doc.typeKey(event);
  return true;
}

function handleKey(doc: DocumentStore, ui: Ui, setUi: SetUi, openShortcuts: () => void, event: KeyPayload): void {
  if (ui.sheet === "shortcuts" && ui.recording) {
    recordKey(doc, ui, setUi, event);
    return;
  }
  const locked = doc.status === "password";
  const covered = !!ui.sheet || !!doc.signatureSheet || locked;
  if (!covered && !doc.find.open && !ui.jump && drawKeys(doc, event)) return;
  const typing = covered || doc.find.open || !!doc.draft || !!doc.fieldEdit || ui.jump;
  if (!typing && nudges(doc, event)) return;
  const action = keyAction(event, { typing: typing && ui.sheet !== "shortcuts", mac: isMac(), bindings: doc.registry.bindings });
  if (!action) return;
  if (ui.sheet === "shortcuts" && action === "shortcuts") {
    setUi({ sheet: null });
    return;
  }
  if (covered && action !== "escape" && (locked || (action !== "save" && action !== "saveAs"))) return;
  if (typeof action === "object") {
    pickTool(doc, setUi, action.tool);
    return;
  }
  switch (action) {
    case "escape":
      if (locked) {
        setUi({ password: "" });
        doc.cancelPassword();
      } else if (doc.signatureSheet) {
        setUi({ signatureStrokes: [], signatureText: "", signatureDrawing: false });
        doc.closeSignatureSheet();
      } else if (ui.sheet) {
        if (doc.problem) doc.dismissProblem();
        setUi({ sheet: null });
      }
      else if (ui.menu || ui.toolsHub || ui.jump || ui.styling) setUi(NO_POPOVERS);
      else doc.escape();
      return;
    case "deleteSelection":
      void doc.deleteSelectedAnnot();
      return;
    case "duplicate":
      void doc.duplicateSelected();
      return;
    case "bringToFront":
      void doc.restack("front");
      return;
    case "sendToBack":
      void doc.restack("back");
      return;
    case "find":
      doc.openFind();
      return;
    case "findNext":
      doc.stepMatch(1);
      return;
    case "findPrevious":
      doc.stepMatch(-1);
      return;
    case "shortcuts":
      openShortcuts();
      return;
    case "toggleLock":
      doc.toggleLock();
      return;
    case "back":
      doc.retrace(-1);
      return;
    case "forward":
      doc.retrace(1);
      return;
    case "actualSize":
      doc.zoomTo(1);
      return;
    case "zoomIn":
      doc.zoomStep(1);
      return;
    case "zoomOut":
      doc.zoomStep(-1);
      return;
    case "fitWidth":
      doc.setZoomMode("fitWidth");
      return;
    case "fitPage":
      doc.setZoomMode("fitPage");
      return;
    case "save":
      void doc.save(false);
      return;
    case "saveAs":
      void doc.save(true);
      return;
    case "print":
      void doc.print();
      return;
    case "undo":
      if (!doc.draft && !doc.fieldEdit) void doc.undo();
      return;
    case "redo":
      if (!doc.draft && !doc.fieldEdit) void doc.redo();
      return;
    case "copy":
      void doc.copySelection(false);
      return;
    case "copyMarkdown":
      void doc.copySelection(true);
      return;
    case "selectAll":
      void doc.selectAll();
      return;
    case "nextPage":
      doc.stepPage(1);
      return;
    case "previousPage":
      doc.stepPage(-1);
      return;
    case "screenDown":
      doc.scrollScreen(1);
      return;
    case "screenUp":
      doc.scrollScreen(-1);
      return;
    case "firstPage":
      doc.goToPage(0);
      return;
    case "lastPage":
      doc.goToPage(doc.sizes.length - 1);
      return;
    case "toggleSidebar":
      doc.toggleSidebar();
      return;
    case "toggleReadMode":
      doc.toggleReadMode();
      return;
    default:
      return;
  }
}

function Ground(props: { pane: ReturnType<typeof paneLook> }) {
  const { corners, ground, fill } = props.pane;
  return (
    <div class={`size-full ${corners} ${ground}`}>
      <div class={`size-full ${corners} ${fill}`} />
    </div>
  );
}

export default function PdfViewer(props: Props, cx: ViewContext<Props>) {
  const docs = registry();
  const tabId = props && typeof props.tabId === "string" ? props.tabId : null;
  const doc = tabId ? docs.get(tabId) : null;
  followGlass();
  claimKeys();
  const pane = paneLook(docs.themeDark, docs.pane);
  beginFrame(cx);
  const [, setVersion] = cx.useState<number>(0);
  const [ui, setUiState] = cx.useState<Ui>(() => initialUi());
  const bound = cx.useRef<DocumentStore | null>(null);
  const waits = cx.useRef<number>(0);
  const setUi: SetUi = (patch) =>
    setUiState((current) => {
      const next = typeof patch === "function" ? patch(current) : patch;
      return Object.keys(next).length ? { ...current, ...next } : current;
    });
  if (doc && bound.current !== doc) {
    bound.current = doc;
    doc.bind(`view:${cx.viewId}`, (version: number) => setVersion(version));
  }
  const onOpen = () => {
    void openPicked(tabId ?? active()?.id ?? null);
  };
  const onNew = () => {
    void openBlank();
  };
  if (!tabId) return <EmptyState pane={pane} onOpen={onOpen} onNew={onNew} />;
  if (!doc) {
    if (waits.current < MAX_WAITS) {
      waits.current++;
      setTimeout(() => setVersion((version) => version + 1), 50);
    }
    return <Ground pane={pane} />;
  }
  const onOriginal = () => {
    void watcher().toggleOriginal(tabId);
  };
  const settleCanvas = () => {
    if (doc.problem) doc.dismissProblem();
    if (doc.selection) doc.clearSelection();
    doc.selectedAnnot = null;
    doc.setTool("select");
  };
  const openSheet = (sheet: ToolSheet, patch: Partial<Ui>) => {
    settleCanvas();
    setUi({ ...NO_POPOVERS, ...patch, sheet, hoveredThumb: null });
  };
  const closeSheet = () => {
    if (doc.problem) doc.dismissProblem();
    setUi({ sheet: null });
  };
  const closeWhen = (work: Promise<unknown>) => {
    void work.then((done) => {
      if (done) closeSheet();
    });
  };
  const runCompare = async (chosen: string | null = null) => {
    const other = chosen ?? (await pickSinglePdf("Choose PDF to compare"));
    if (!other) return;
    openSheet("compare", { compareLoading: true, compareError: null });
    const result = (await doc.comparePdfs(other)) as CompareResult | null;
    if (result) {
      setUi({ compareLoading: false, compareResult: result, compare: initialCompareViewState(result) });
      return;
    }
    setUi({ compareLoading: false, compareError: doc.problem?.message ?? "Another task is still running. Try again when it finishes." });
    if (doc.problem) doc.dismissProblem();
  };
  const onToolTarget = (target: ToolTarget) => {
    if ("action" in target) {
      if (target.action === "new-pdf") {
        onNew();
        return;
      }
      if (doc.mode === "read") void doc.setMode("page");
      if (target.action === "draw") {
        if (!doc.sketching) doc.toggleSketching();
      } else if (target.action === "blank-page") void doc.insertBlank(doc.page);
      else if (target.action === "sign") doc.openSignatureTool();
      else if (doc.tool !== "redact") doc.setTool("redact");
      return;
    }
    if (target.modal === "organize") openSheet("organize", { organize: initialOrganizeState({ tab: target.tab, pageCount: doc.sizes.length, docPath: doc.localPath(), docName: doc.name }) });
    else if (target.modal === "security") openSheet("security", { security: initialSecurityState(target.tab) });
    else if (target.modal === "convert") openSheet("convert", { convert: { ...initialConvertState(), tab: target.tab, section: target.section }, convertPdfa: null, convertDoc: null, convertImages: null });
    else if (target.modal === "layout") openSheet("layout", { layout: initialLayoutModalState(target.tab) });
    else void runCompare();
  };
  const openShortcuts = () => openSheet("shortcuts", { recording: null, conflict: null });
  const onDrop = (choice: DropChoice, paths: string[], slot: number) => {
    if (choice === "insert") void doc.insertPdfs(paths, slot);
    else if (choice === "end") void doc.insertPdfs(paths, doc.sizes.length);
    else if (choice === "compare") void runCompare(paths[0]);
    else for (const path of paths) void openFile(path);
  };
  const mergeFiles = async () => {
    const target = await chooseSaveFile("Merged.pdf", ["pdf"]);
    return target ? doc.mergePdfs(ui.organize.mergePaths, target, ui.organize.outlineMode) : null;
  };
  const splitFile = async () => {
    const { splitMode, splitRanges, splitEvery, splitPrefix } = ui.organize;
    const prefix = sanitizeSplitPrefix(splitPrefix, "split");
    const destDir = await chooseOutputDir(prefix);
    if (!destDir) return null;
    return doc.splitPdf({ destDir, mode: splitMode, prefix, ...(splitMode === "ranges" ? { ranges: splitRanges.trim() } : {}), ...(splitMode === "every" ? { every: splitEveryValue(splitEvery) } : {}) });
  };
  const extractFile = async () => {
    const { pages } = extractSelection(ui.organize.extractInput, doc.sizes.length);
    if (!pages.length) return null;
    const target = await chooseSaveFile(`${doc.name.replace(/\.pdf$/i, "")}-extracted.pdf`, ["pdf"]);
    return target ? doc.extractPages(pages, target) : null;
  };
  const shown = doc.status === "ready" || (doc.status === "loading" && !!doc.info);
  const locked = doc.status === "password";
  const signing = shown && !!doc.signatureSheet;
  const comparing = shown && ui.sheet === "compare";
  const sheetOpen = locked || signing || (shown && !!ui.sheet && !comparing);
  const covered = sheetOpen || comparing;
  const room = doc.viewport;
  const sidebarVisible = shown && doc.sidebarOpen && !comparing;
  const styling = ui.styling && doc.sketching && !roomForPanel(doc);
  const popover = shown && !covered && (ui.menu || ui.toolsHub || ui.jump || styling);
  const panel = shown && doc.mode === "page" && !covered && !popover ? panelPlace(doc, sidebarVisible ? SIDEBAR_WIDTH + 12 : 0) : null;
  const dismissible = locked || !!ui.sheet || ui.menu || ui.toolsHub || ui.jump || styling || doc.canEscape();
  const feedback: Feedback | null = doc.problem ? { tone: "error", title: doc.problem.title, detail: doc.problem.message } : doc.busy ? { tone: "busy", title: doc.busy } : null;
  const dismissSheet = () => {
    if (locked) {
      setUi({ password: "" });
      doc.cancelPassword();
    } else if (signing) {
      setUi({ signatureStrokes: [], signatureText: "", signatureDrawing: false });
      doc.closeSignatureSheet();
    } else closeSheet();
  };
  doc.covered = covered || ui.menu || ui.toolsHub;
  const shared = { room, docName: doc.name, busy: !!doc.busy, feedback, onClose: dismissSheet };
  const sheet = locked ? (
    <PasswordSheet doc={doc} ui={ui} setUi={setUi} onClose={dismissSheet} />
  ) : signing ? (
    <SignatureSheet doc={doc} registry={docs} ui={ui} setUi={setUi} now={() => Date.now()} onClose={dismissSheet} />
  ) : ui.sheet === "organize" ? (
    <OrganizeModal
      {...shared}
      sizes={doc.sizes}
      thumbs={doc.thumbs}
      state={ui.organize}
      onStateChange={(patch) => setUi((current) => ({ organize: { ...current.organize, ...(typeof patch === "function" ? patch(current.organize) : patch) } }))}
      onNeedThumb={(page) => doc.needThumb(page)}
      onPickPdfFiles={() => pickPdfs()}
      onOrganize={() => closeWhen(doc.organizePages(buildOrganizeItems(ui.organize.cards, doc.sizes.length)))}
      onMerge={() => closeWhen(mergeFiles())}
      onSplit={() => closeWhen(splitFile())}
      onExtract={() => closeWhen(extractFile())}
    />
  ) : ui.sheet === "security" ? (
    <SecurityModal
      {...shared}
      pageCount={doc.sizes.length}
      currentPage={doc.page}
      state={ui.security}
      onStateChange={(patch) => setUi((current) => ({ security: { ...current.security, ...(typeof patch === "function" ? patch(current.security) : patch) } }))}
      onPickFile={() => pickSinglePdf("Choose PDF")}
      estimates={doc.estimates}
      onNeedEstimates={() => void doc.needEstimates()}
      onCompress={(choice) => doc.compressPdf(choice)}
      onRepair={(sourcePath) => doc.repairPdf(sourcePath)}
      onOcr={(options) => doc.ocrDocument(options)}
      onProtect={(options) => doc.protectPdf(options)}
      onUnlock={(options) => doc.unlockPdf(options)}
    />
  ) : ui.sheet === "convert" ? (
    <ConvertModal
      {...shared}
      pageCount={doc.sizes.length}
      state={ui.convert}
      setState={(patch) => setUi((current) => ({ convert: { ...current.convert, ...(typeof patch === "function" ? patch(current.convert) : patch) } }))}
      pdfaResult={ui.convertPdfa}
      documentResult={ui.convertDoc}
      imagesResult={ui.convertImages}
      onPickImages={() => {
        void pickImages(true).then((picked) => {
          if (picked.length) setUi((current) => ({ convert: { ...current.convert, imagePaths: [...current.convert.imagePaths, ...picked] } }));
        });
      }}
      onExportImages={(params) => {
        const name = suggestedExportName(doc.name, params.format, { multiPage: (params.pages?.length ?? doc.sizes.length) > 1, mode: params.mode });
        void doc.pdfToImages(params, name).then((convertImages) => {
          if (convertImages) setUi({ convertImages });
        });
      }}
      onExportDocument={(params) => {
        void doc.exportDocument(params, suggestedExportName(doc.name, params.format)).then((result) => {
          if (result) setUi({ convertDoc: result as Ui["convertDoc"] });
        });
      }}
      onConvertPdfA={(params) => {
        void doc.convertPdfA(params.level).then((convertPdfa) => {
          if (convertPdfa) setUi({ convertPdfa });
        });
      }}
      onImagesToPdf={(params) => closeWhen(doc.imagesToPdf(params))}
    />
  ) : ui.sheet === "layout" ? (
    <LayoutModal
      {...shared}
      state={ui.layout}
      onStateChange={(patch) => setUi((current) => ({ layout: { ...current.layout, ...patch } }))}
      currentPage={doc.page}
      pageCount={doc.sizes.length}
      currentPageSize={doc.sizes[doc.page] ?? doc.sizes[0] ?? { w: 612, h: 792 }}
      onApplyPageNumbers={(req) => closeWhen(doc.addPageNumbers(req))}
      onApplyWatermark={(req) => closeWhen(doc.addWatermark(req))}
      onApplyCrop={(req) => closeWhen(doc.cropPages(req))}
      onApplyRotate={(req) => {
        void doc.rotatePages(req.pages, req.degrees === -90 ? -90 : req.degrees === 180 ? 180 : 90);
        closeSheet();
      }}
      onPickImage={async () => (await pickImages(false))[0] ?? null}
    />
  ) : ui.sheet === "shortcuts" ? (
    <ShortcutsSheet registry={docs} ui={ui} setUi={setUi} mac={isMac()} room={room} onClose={dismissSheet} />
  ) : null;
  return (
    <div class={`relative size-full overflow-hidden text-foreground ${pane.corners} ${pane.ground}`} onKeyDown={(event: KeyPayload) => handleKey(doc, ui, setUi, openShortcuts, event)} {...(dismissible ? { onEscape: (event: KeyPayload) => handleKey(doc, ui, setUi, openShortcuts, event) } : {})}>
      <MotionProbe />
      <div key="ground" class={`absolute inset-0 ${pane.corners} ${pane.fill}`} />
      {!comparing ? shown ? doc.mode === "read" ? <ReadMode doc={doc} /> : <PageCanvas doc={doc} mac={isMac()} onDrop={onDrop} /> : <DocumentStatus doc={doc} onOriginal={onOriginal} /> : null}
      {shown ? (
        <Presence id="sidebar-host" open={sidebarVisible} kind="panel" at={{ x: 12, y: doc.toolbarEdge === "top" ? 62 : 12 }} away={{ x: -(SIDEBAR_WIDTH + 12) }} class={`absolute h-[${px(Math.max(0, room.height - 74))}] w-[${px(SIDEBAR_WIDTH)}]`}>
          {sidebarVisible ? <Sidebar doc={doc} ui={ui} setUi={setUi} /> : null}
        </Presence>
      ) : null}
      {shown ? <FindBar key="find-host" doc={doc} covered={covered || ui.menu || ui.toolsHub} lowered={doc.bars === "two" && openSubBar(doc, ui) !== null} /> : null}
      {popover ? (
        <div
          key="popover-backdrop"
          class={`absolute inset-0 ${CONTAIN}`}
          onMouseDown={() => {
            doc.blockCanvasPointer();
            if (!pressIsClaimed()) setUi(NO_POPOVERS);
          }}
        />
      ) : null}
      {shown ? <Toolbar key="toolbar" covered={covered} doc={doc} ui={ui} setUi={setUi} mac={isMac()} onOriginal={onOriginal} onOpen={onOpen} onNew={onNew} onShortcuts={openShortcuts} onToolTarget={onToolTarget} /> : null}
      <Presence id="draw-panel" open={!!panel} at={{ x: 0 }} away={{ x: -8 }} class="absolute top-0">
        {panel ? (
          <div class={`absolute top-[${px(panel.y)}] left-[${px(panel.x)}]`}>
            <DrawPanel doc={doc} />
          </div>
        ) : null}
      </Presence>
      {comparing ? (
        <CompareView
          key="compare"
          room={room}
          nameA={doc.name}
          result={ui.compareResult}
          loading={ui.compareLoading}
          error={ui.compareError}
          state={ui.compare}
          onStateChange={(patch) => setUi((current) => ({ compare: { ...current.compare, ...patch } }))}
          onPress={() => doc.blockCanvasPointer()}
          onPickOther={() => void runCompare()}
          onClose={closeSheet}
        />
      ) : null}
      <SheetStage open={sheetOpen} onPress={() => doc.blockCanvasPointer()} onDismiss={dismissSheet}>
        {sheet}
      </SheetStage>
      {shown ? <TrailPill doc={doc} covered={covered} left={sidebarVisible ? SIDEBAR_WIDTH + 28 : 16} lift={doc.toolbarEdge === "bottom" ? 62 : 12} /> : null}
      <ProblemPill doc={doc} covered={covered} />
      <StatusPill doc={doc} covered={covered} />
    </div>
  );
}
