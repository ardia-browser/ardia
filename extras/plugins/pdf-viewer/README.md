# Darkline PDF

A manifest 3 Ardia plugin that replaces the PDF viewer with a calm native one, built on Darkline's
offline engine and drawn with Ardia's GPUI widgets.

- Opens `file://` and web PDFs (`.pdf` addresses, arXiv and OpenReview PDF routes, and any page the
  tab reports as `application/pdf`) in the tab's `content.root` slot.
- Smooth continuous scrolling with instant previews and sharp 512 px tiles, pinch and ⌘-scroll zoom
  around the pointer, and 1, 2, 4 or 8 pages per row (Auto steps into a grid as you zoom out).
- Select, copy and copy as Markdown; highlight, underline, strike out, notes, free text, drawing,
  redaction, signatures, form filling and page operations, with undo and redo.
- Draw rectangles, diamonds, ellipses, arrows, lines, freehand, text and images straight on the page, with
  stroke, background, width, dash, edges and opacity. Select a mark to restyle, move, resize or erase it.
- Notes wash the words they are about, or leave a small marker at the page's edge. Their cards sit in the
  right margin when a single page leaves room and open in a popover in every other layout. A resolved note
  leaves the page and stays in the sidebar.
- Reorder pages by dragging, with Shift and ⌘ (Ctrl) selection; split by clicking between page thumbnails;
  compress to a target size, with an estimate beside each level.
- Select text in Page or Read to copy, highlight, add a note or search for it in a split tab.
- Draw with a pen, a marker, rectangles, diamonds, ellipses, arrows, lines and polygons (click each corner, then
  press Enter or click the first one again). Click a mark to select it, drag it or its handles, Option-drag to
  copy it, and change its color, width, line, edges and opacity beside it. The color wheel picks any color.
- Click with Text and type right on the page; double-click text to change it where it is.
- One toolbar that turns into the tools you're using, with Back; the arrow at its end shows both bars instead,
  and the choice is remembered.
- Every shortcut can be changed in **More › Keyboard Shortcuts** (`?`).
- Drop an image on a page to place it, or a PDF to insert, append, compare or open it.
- Find with case, whole word and pattern options; outline (or a generated one), notes, layers,
  attachments and document info in the sidebar.
- Read Mode reflows the text into a reading column with Paper, Sepia and Dark looks. Display equations and
  tables are drawn in the reader's ink, figures keep their colors, and subscripts and superscripts stay set.
- Drag, double-click or triple-click to pick exactly the letters, word or paragraph you want, then highlight,
  note or copy them, or search for them in a split beside the PDF.
- `ardia://plugin/pdf-viewer/open` is an empty workspace with **Open PDF…** and **New Blank PDF**.
- **New Blank PDF** (command palette, More menu, Tools) opens one empty page in a new tab: Letter in the Americas, A4
  elsewhere. It lives in the plugin's storage until the first Save, which asks where to keep it and moves the tab there.
- Drag the toolbar, or throw it, to the bottom or back to the top. **Toolbar** in the More menu and **Move PDF Toolbar to
  the Other Edge** in the command palette do the same. Its menus then open upward, and the place is remembered.
- Rest the pointer between two pages, above the first or below the last, on the page or in the sidebar, and a small
  **+** adds a blank page of the neighboring size. **Insert Blank Page** in the More menu adds one after the current page.

## Commands

| Command | Keys |
| --- | --- |
| Open PDF… | Cmd/Ctrl+Alt+O |
| Toggle Original PDF Viewer | Cmd/Ctrl+Alt+Shift+O |
| Toggle PDF Sidebar | Cmd/Ctrl+Alt+Shift+S |
| Toggle PDF Read Mode | Cmd/Ctrl+Alt+Shift+M |
| Find in PDF | Cmd/Ctrl+Alt+Shift+F |
| Save PDF, Print PDF, Zoom In/Out, Fit to Width/Page, Run Offline OCR on Page | Command bar |

Inside the viewer the tools use Excalidraw's keys: `1`/`V` select, `H` hand, `2`/`R` rectangle, `3`/`D`
diamond, `4`/`O` ellipse, `5`/`A` arrow, `6`/`L` line, `7`/`P` draw, `8`/`T` text, `9` image, `0`/`E` eraser,
`Q` keep the tool; and `M` highlight, `U` underline, `K` strikethrough, `N` note, `G` sign, `B` redact. ⌥← and ⌥→ go
back and forward after a jump. ⌘0 is actual size, ⇧1 fit page and ⇧2 fit width. `?` lists the rest. `src/shortcuts.ts` holds every default, and
a plain key never fires while a field has the keyboard.

## Layout

| File | What it does |
| --- | --- |
| `src/main.ts` | Follows tabs, mounts the viewer on PDF tabs, routes commands. |
| `src/watcher.ts` | Per-tab slot lifecycle: probe, register, swap documents, release, original-viewer opt-out. |
| `src/detect.ts` | PDF address and content type detection, file paths, per-tab opt-outs. |
| `src/client.ts` | The `ardia-darkline` daemon: spawn, line framing, ids, timeouts, events, restarts. |
| `src/download.ts`, `src/links.ts` | Web PDF downloads with the system's downloader as a fallback, and what each kind of link opens. |
| `src/layout.ts` | Port of Darkline's `view-core` layout and tile planner. |
| `src/store.ts` | Per-tab document state, editing, find, save and print, and the shared registry. |
| `src/parse.ts` | Defensive readers for daemon answers. |
| `src/host.ts` | Binds the above to `ardia/*` host modules. |
| `src/organize.ts`, `src/security.ts`, `src/convert.ts`, `src/layout-ops.ts`, `src/compare.ts` | Pure state, validation and request building behind each tool sheet. |
| `src/tools.ts`, `src/toolbar.ts`, `src/thumbs.ts`, `src/outline.ts`, `src/plates.ts` | The tool catalog, toolbar metrics, page windowing, current outline entry and page previews. |
| `src/marks.ts`, `src/notes.ts`, `src/drops.ts`, `src/pages.ts` | What each kind of mark allows and which one a click picks, where note cards go, what a dropped file is for, and how page numbers shift. |
| `src/draw.ts`, `src/shortcuts.ts`, `src/keys.ts`, `src/pick.ts` | Shapes, handles, dashes and what is sent for them; commands, chords and custom keys; picking a tool. |
| `src/scripts.ts` | Subscripts, superscripts and math letters as text. |
| `src/tiles.ts`, `src/matches.ts`, `src/note-list.ts`, `src/read-run.ts` | Bounded caches kept by page, search results in page order, the Notes list, and the few pages Read keeps mounted. |
| `src/anchor.ts`, `src/read.ts`, `src/when.ts` | Matching words between the page and Read Mode, Read's scrolling and selection bar, and comment times. |
| `src/read-text.ts`, `src/face.ts`, `src/face-table.ts` | Read's own line breaking, hit testing and selection where Ardia has no `SelectableText`, and the letter widths and kerning they measure with. |
| `src/select.ts`, `src/typing.ts`, `src/glyphs.ts`, `src/color.ts` | Picking letters on the page without asking the engine, laying out typed text, the engine's letter outlines, and the color wheel. |
| `src/lift.ts` | What covers a mark's old place while it is dragged, resized or restyled. |
| `src/glide.ts`, `src/trail.ts`, `src/still.ts`, `src/claims.ts` | Springs, Back and Forward, less motion, and keys the browser would keep. |
| `src/skills.ts`, `src/wire.ts`, `engine/daemon/contract.json` | Everything the viewer can ask of the engine, what the running engine takes, and how a shape goes to one that doesn't know it. |
| `src/glass.ts` | Whether Liquid Glass is on, for Ardia versions that don't say. |
| `src/split.ts` | Searching for the picked words in a split beside the PDF. |
| `src/look.ts`, `src/press.ts` | Paper and mark colors; press claiming, and holding redraws while a press is on its way. |
| `src/ui/*` | The component library. Every surface, button, row, field, sheet and movement comes from here. |
| `src/viewer.tsx`, `src/components/*` | The views, built only from `src/ui`. |

`test/ui.test.ts` fails when a view brings its own glass, field, pressable `div`, divider or `Animated`, and when the
gaps in a bar aren't all 2 points inside a cluster and one fixed distance between clusters. Bars are laid out in
`src/toolbar.ts` from their clusters, so change them there. `test/press.test.ts` presses every button in every bar and
panel at five widths and fails when one only changes its own look. It runs the real views on a small stand-in for the
shell (`test/stage`), so it needs no packages and no Ardia.

Three things about 0.2.53 the library works around, each fixed in later versions of Ardia:

- A press is dropped when the view redraws while it's on its way. `Press` holds redraws until the click lands, and
  `Nearness` spaces them out while the pointer is over a bar.
- `Animated` counts the time it sat still as part of the next movement, so a first frame could skip most of it.
  `Glide` sets off with one nearly still frame first.
- `<LiquidGlass>` without children lies under everything the plugin draws and only shows the window behind it.

`Presence` keeps what closes on screen while it fades, with its buttons already off. Reduce Motion is followed by
`Animated` itself; `MotionProbe` finds out for the arrow, which the plugin turns frame by frame.

Ardia runs at most 16 calls at once for a plugin and refuses the rest. The watcher asks about four tabs at a time, known
PDFs first, so a window with a hundred tabs still leaves room for the document's own calls.

A shape without a fill is picked by its line only (`hitOf` in `src/marks.ts`), so what's inside it stays within reach
even while it's selected. Order on the page is order in the PDF: Send to Back draws again what was under the mark, as
one undo, and isn't offered when something there can't be drawn again.

The shell delivers a press to every layer under the pointer, front first, and handlers can't stop it.
So a control that sits on something clickable calls `claimPress()`, the layer behind checks
`pressIsClaimed()`, and the toolbar, sidebar and find bar step aside while a sheet is open.

Ardia 0.2.53 and older can't put controls inside `<LiquidGlass>`, so `ui/Surface.tsx` checks
`LiquidGlass.acceptsChildren` and lays the glass behind them there. That glass ignores the Liquid Glass setting, so
`src/glass.ts` reads the setting and keeps solid plates when it's off or macOS has no Liquid Glass. Those versions also have only a one-line
`TextInput` that never takes focus by itself, and no file drops: `hostWraps()` checks
`TextInput.events` before anything counts on more, and a dropped file opens in a tab as before. Without `SelectableText`, Read
sets its own lines from the system font's letter widths and picks letters through a `Canvas` over them. Without `openInSplit`, a
search opens a background tab and joins it to the PDF with `splits.create`; when the PDF is already in a split someone made, it
opens a tab of its own. Later searches load in the same pane through the control catalog's `tabs.navigate`, since the one in
`ardia/tabs` answers but leaves a split's other pane where it was in 0.2.53. Without `onEscape`, Escape goes to Ardia and a click
puts a selection away. The plugin runtime has no web APIs such as `TextEncoder`, `URL` or `fetch`; `test/ui.test.ts` rejects them.

`src/skills.ts` lists every method, edit, shape and option the viewer sends, and `engine/daemon/contract.json` is the
same list for the engine: `test/contract.test.ts` and `engine/daemon/tests/rpc.rs` fail when either side is missing
one, so add to both. The engine answers `ping` with what it `accepts`. One that doesn't is the first build, which has
no polygons, dashes, fills, restyling or moving images: `opsFor` sends it closed ink strokes and single deletes, the
Background colors are hidden, and a mark's own style is remembered while the document is open.

Dragging or resizing a mark changes nothing in the PDF until it is let go. The engine draws the page without it, and the
mark on its own, when the pointer comes near (`renderRegion` with `without` and `object`); `src/lift.ts` holds that
picture over the old place from the first frame until the redrawn page is on screen, so there is never a second copy.
Until it is ready the mark stays still. Text is drawn from the engine's own letter outlines (`glyphs`) on the pixels the
engine puts them on, and `src/typing.ts` breaks lines exactly as the engine does, so editing, dragging and the saved page
look the same. A side handle changes where lines break, a corner changes the size, and the box always fits its text.

Zoom, page turns and jumps glide on one critically damped spring (`src/glide.ts`) that a new press retargets in the
middle; the wheel, a click or a pinch stops it at once. A jump longer than a screen starts just short of its goal. All of
it is instant when the system asks for less motion (`src/still.ts`). `src/trail.ts` remembers where a jump left from.

The open sidebar takes its room from the page and from Read (`side` and `beside` in `src/store.ts`), so it never covers
words; under 580 points of width there is no room to give and it lies on top. Opening a menu, Tools or a dialog must not
move or hide it, which `test/press.test.ts` checks at four widths in both modes.

The browser keeps keys such as ⌘F, ⌘S and ⌘+ from a page. `src/claims.ts` registers them as live shortcuts only while a PDF
is the active tab, under names of their own (`…:key`), so giving them back never drops a shortcut from `plugin.json`.

An edited page keeps its old pixels on top while the new ones decode underneath, then the pixels and the
overlay change together (`settlePage` in `src/store.ts`). Edits run one at a time in the order they were
made, and an edit that moves pages carries their pixels along (`carryPages`), as do its undo and redo.

Nothing drawn or scrolled may walk every page: a document can have thousands. `computeLayout` sums row heights
once per page list and answers positions from them, lists draw through `stackWindow` or `gridWindow`, and marks,
fields, matches and tiles are looked up by page. Tiles, thumbnails, links and text are dropped oldest first, and
`dropTiles` deletes their files, but never while a tile is still on its way. A view redraws every `SCROLL_CELL`
of scrolling, not every event, and thumbnails that were scrolled past are never asked for.

Past `READ_WHOLE` pages Read loads text `READ_CHUNK` pages at a time and mounts only those near the view, on a
fixed runway (`src/read-run.ts`). A page is measured in a hidden copy before it goes in above the reader, so
nothing on screen moves. Where Read sets its own lines every height is known, so a shorter document mounts only the
pages and blocks near the view too (`exactRun`, `readNear`); with `SelectableText` it's mounted whole, which keeps
Select All complete.

Where `ScrollView.events` has `zoom`, Ardia magnifies the page itself while you pinch and reports one running
scale; the viewer draws at that scale and says so with `zoomGesture` and `zoomScale`. Older versions send `pinch`.

A pinch only scales what is already drawn: `pinch` in `src/store.ts` keeps the gesture's own unrounded
zoom, page arrangement and anchor, moves once per frame, asks only for previews, and draws sharp tiles
once it ends or rests for `PINCH_IDLE_MS`.

A redaction removes content at once, so its Delete replays the history without it (`dropRedaction`).
It can only name redactions made since the PDF was opened or saved and since pages last moved; Undo
covers the rest.

Web PDFs and drawn tiles are files in the plugin's storage folder. Closing a tab deletes its files, and the next
start deletes whatever a quit or a crash left behind (`clearLeftovers`), a private window's included.

Ardia's downloader can't complete a certificate chain when a site leaves out a certificate its root store
doesn't hold, as `ncert.nic.in` does, though the browser itself can. When a download can't reach a site,
`src/download.ts` asks the system's `curl`, which fetches the missing certificate and still verifies the
site, and picks up where a dropped connection stopped. It never retries an error status, a timeout, an oversized file or a refused redirect, and on Linux
`curl` has the same limit, so those sites offer the original viewer.

Read never measures its blocks: `estimateTops` guesses where each page starts, and `pageAtScroll` pins the
guess to the page last jumped to. An engine without `renderRegion` lends whole-page pictures instead.

## Engine protocol

The plugin starts `<plugin>/bin/ardia-darkline` (or `ardia-darkline` on `PATH`) with
`--cache-dir <storage>/tile-cache` and speaks newline-delimited JSON-RPC on stdin and stdout.
Page coordinates are PDF points with the origin at the page's top left. The daemon answers
rectangles as `[x, y, w, h]` and accepts either `[x, y, w, h]` or `{ x, y, w, h }`; points are
`[x, y]` or `{ x, y }`; colors are `#rrggbb` or `[r, g, b]` (0–1 or 0–255). Every call but `open`
carries `docId`.

| Method | Params the plugin sends | Result |
| --- | --- | --- |
| `open` | `path`, `password?` | `docId`, `pageCount`, `pages: [{ index, width, height, rotation, label }]`, `title`, `author`, `subject`, `producer`, `encrypted`, `hasForms`, `hasOutline`, `hasLayers`, `attachments` (count), `dirty`, `canUndo`, `canRedo`, `revision` |
| `close` | | `{ ok }` |
| `renderTiles` | `generation` (a newer one replaces the document's queue), `theme` (`paper` or `light`, `sepia`, `dark`, `invert`), `jobs: [{ key?, page, scaleQ \| scale, col, row, preview, theme? }]` in priority order (`tiles` is an alias of `jobs`) | `{ queued }`; pixels arrive as `tile` events |
| `renderThumbnail` | `page`, `maxPx` (longest side; `width` is an alias), `theme` | `{ key, path, w, h, solid }` |
| `textPage` | `page` | `{ text, source, chars, words, lines }` |
| `selectText` | `startPage`, `endPage`, `startPt`, `endPt`, `granularity` (`char`, `word`, `line`); `page`, `from`, `to` are aliases | `{ text, markdown, page, rects, rectsByPage }` (`rects` are the start page's) |
| `find` | `searchId` (number or string), `query`, `caseSensitive`, `wholeWord`, `regex`, `startPage` | `{ searchId }`; matches arrive as `findProgress` events |
| `cancelFind` | | `{ ok }` |
| `outline` | `generate?` | `items: [{ title, page, top, open, children }]` |
| `links` | `page` | `links: [{ rect, kind: "page", page, top } \| { rect, kind: "uri", uri }]` |
| `annots` | `page?` | `annots: [{ id: "<page>:<index>", index, page, subtype, kind, rect, lines?, color: [r, g, b, a], contents, author, modified, replyTo, state }]`; `replyTo` is the index a reply answers |
| `annotStyle` | `page`, `index` | `{ kind, color, fillColor, width, dash, opacity, subject, fontSize, strokes }` |
| `layers` / `setLayer` | — / `id` (number or numeric string), `visible` | `layers: [{ id, name, visible, depth, locked }]`; a layer stays as set across edits and saves |
| `attachments` / `saveAttachment` | — / `index` or `name`, `destPath` (`path` is an alias) | `attachments: [{ index, name, mime, size, description }]` |
| `forms` | | `fields: [{ name, page, kind, rect, value, readOnly, required, options?, onState?, label? }]` |
| `flow` | `pages?` | `blocks: [{ kind, page, text, markdown, level?, region?, number?, spans? }]`, `bodySize`; a `formula` has its equation's `number`, and `spans` are `[text, shift]` with 1 raised and -1 lowered |
| `renderRegion` | `page`, `rect`, `scale`, `theme`, `paper?`, `ink?`, `pixels?` (`[x, y, w, h]` at `scale`, instead of rounding `rect`), `without?` (a `deleteAnnot` or `deleteImage` op), `object?` | `{ key, path, w, h, object? }`, a PNG; `ink` draws the region's ink in that color on nothing, and leaves colors in it alone; `without` draws the page as if that op had run, changing nothing, and `object: true` adds a second PNG with only what it took away |
| `glyphs` | `text` (up to 512 characters) | `glyphs: { "<character>": [width, [x, y, ...]] }`, each character as a text box draws it: its advance and its outline as one closed line, baseline at 0 and y down, in thousandths of the size |
| `edit` | `op: { type, ...fields }` (or `op: "<type>"` with the fields beside it) | edit result |
| `undo`, `redo` | | edit result |
| `save` | `path?`, `copy?` | `{ path, bytes, copy, dirty, canUndo, canRedo, revision, mode, status }`; `copy: true` writes the edited PDF elsewhere and keeps the document dirty with its history |
| `placed` | `page` | `{ page, images: [{ id, rect }], redactions: [{ step, rects }] }`, the added images and this session's redactions |
| `insertImage` | `page`, `imagePath` (JPEG, PNG, WebP, and on macOS GIF, TIFF and HEIC), `at` (its center, sized to fit) or `rect`, `contain?` (keep its shape inside `rect`), `opacity?` | edit result plus `imageId`, `rect` |
| `dropTiles` | `names` of files in the cache directory that belong to `docId` | `{ dropped }` |
| `insertPdf` | `path`, `at?` (page index, the end without it), `password?` | edit result plus `insertedAt`, `insertedCount` |
| `newPdf` | `destPath` (nothing may be there), `pageSize?` (`letter`, `a4`) | `{ path, bytes, pageCount }`, a PDF of one empty page |
| `dropRedaction` | `step` from `placed` | edit result |
| `compressPdf` | `destPath`, `level` (`low`, `recommended`, `extreme`) or `targetBytes` (1024 or more) | `{ path, originalBytes, compressedBytes, savedBytes, savedPercent, imagesRecompressed }`, plus `targetBytes`, `met`, `maxDpi`, `quality` for a target; the closest size is written when none fits |
| `estimateCompression` | `level` | the same sizes without writing a file |
| `ocrPage` | `page`, `embed?`, `dpi?` | edit result plus `words`, `text`, `engine`, `embedded` |
| `export` | `format` (`markdown`, `text`, `docx`, `xlsx`, `png`), `destPath` (`path` is an alias), `pages?` | `{ path, bytes }` |

`edit` operation types and their fields: `highlight`, `underline`, `strikeout`, `squiggly` (`page`,
`rects`, `color?`, `contents?`); `redact` (`page`, `rects`); `note` (`page`, `at` or `rect`,
`contents` or `text`, `color?`; with `index` or `id: "<page>:<index>"` it changes the text, color or
both of that annotation, whatever its kind);
`freetext` (`page`, `rect`, `text`, `fontSize` or `size`, `color?`); `ink` (`page`, `strokes`,
`color?`, `width?`); `shape` (`page`, `kind`: `rect`, `circle`, `polygon`, `arrow`, `line`; `rect`,
`points` or `start`/`end`; `color?`, `fillColor?`, `width?`, `dash?`, `opacity?`, `subject?`); `restyle` (`page`,
`index` and any of those, where `fillColor: null` clears it, or `fontSize` and `contents`; a text box always ends up tall enough for its text); `resolve` (`page`, `index`,
`resolved`); `deleteAnnots` (`page`, `indexes`, one step to undo); `moveImage` (`page`, `imageId`, `rect`); `deleteImage`
(`page`, `imageId`); `moveAnnot` (`page`, `index` or `id`, `rect`); `signature` (`page`, `rect`, `strokes` in points inside `rect` or scaled 0–1, or
`text` alone for a typed one); `setField` (`name`, `value`); `rotatePages` (`pages`, `delta` or
`degrees`); `deletePages` (`pages`); `reorderPages` (`order`); `insertBlank` (`afterPage` or
`after`, `width`/`height` or `size`); `deleteAnnot` (`page`, `index` or `id`).

An edit result is `{ docId, changed: [pages], pages: [{ index, width, height, rotation, label }],
pageCount, dirty, canUndo, canRedo, revision, annotId }`. `annotId` is `"<page>:<index>"` for an
annotation the edit added or changed, else `null`; `changed` lists the pages to redraw (undo and
redo name the pages the step touched). The plugin rebuilds its layout only when `pages` differ.

A `tile` event carries `docId`, `key`, `page`, `scaleQ`, `col`, `row`, `preview`, `theme`, `path`
(a BMP in the cache directory) or `solid` (`#rrggbb` for a one-color tile), `x`, `y`, `w`, `h` in
the page's pixels at `scaleQ / 256` pixels per point, `pw`, `ph` and `generation`. `key` echoes the
job's `key` (the plugin sends `<page>.<revision>:<scaleQ>:p` or `<page>.<revision>:<scaleQ>:<col>:<row>`,
so renders from before an edit are dropped); without one it is the cache file's name, which is
unique per document, revision, layer state, page, scale, tile and theme. A tile that falls outside
its page at the quantized scale is skipped rather than failing the batch.

`findProgress` events carry `docId`, `searchId`, `page` (the first page with matches, `-1` for progress only; an event can hold several pages), `matches: [{
page, index, snippet, rects, start, end }]`, `scanned`, `total` and `done`.

Error codes: `1001` password required, `1002` wrong password (the plugin also reads `4010` and
`4011`), `1003` unknown document, `1004` page out of range, `1005` cancelled, `1006` I/O, `1007`
unsupported, `1000` engine error, and JSON-RPC's `-32700`, `-32601`, `-32602`. The client adds
`-32000` timeout, `-32001` engine stopped and `-32002` engine unavailable, restarts the engine up
to three times a minute and reopens documents.

## Tests

```sh
extras/plugins/pdf-viewer/build.sh
CARGO_TARGET_DIR=target/opus-darkline-engine cargo test --manifest-path extras/plugins/pdf-viewer/engine/Cargo.toml
node --test extras/plugins/pdf-viewer/test/*.test.ts
```

`test/daemon-e2e.test.ts` drives the built `bin/ardia-darkline` through the plugin's client and
store on a generated three-page PDF, and is skipped until that binary exists. `bin/` is not
committed.

## Install

It's one of Ardia's official plugins (`apps/browser/official-plugins.json`): install it from Settings ›
Plugins or during onboarding.

To try a change, copy this folder, with the engine binary at `bin/ardia-darkline`, to
`~/.config/ardia/plugins/pdf-viewer`, then turn it on in Settings › Plugins after reviewing what it
asks for. Ardia can't install the official one while that copy is there, so remove it first.

With that copy installed, sending the sources again reloads it in the running Ardia:

```sh
rsync -a --exclude engine/ --exclude test/ --exclude bin/ extras/plugins/pdf-viewer/ ~/.config/ardia/plugins/pdf-viewer/
```

A reload restarts the engine, so changes to an open PDF that aren't saved are lost. Host and engine changes need
their own builds.

## Release

`package.mjs <platform> <binary> <out dir>` packs what Ardia downloads: the manifest, `src/`, the engine, and
the licenses of everything built into it (`licenses.mjs`). It adds `"official": true`, which this folder's
manifest leaves out because Ardia refuses an official plugin it didn't install itself.

`ardia-browser/plugins` builds, signs and publishes the six platforms from a commit on this repo's `main`
(`plugins/pdf-viewer/README.md` there). The version in `plugin.json`, `engine/daemon/Cargo.toml` and the
catalog must match. Then `scripts/release/official-plugins.py pin pdf-viewer <version>` records the hashes.
