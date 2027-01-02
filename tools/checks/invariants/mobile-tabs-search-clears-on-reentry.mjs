import assert from "node:assert/strict";
import { test } from "node:test";
import { read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const DECK_MODEL = "apps/ios/ArdiaUI/Sources/ArdiaDeck/Model/DeckModel.swift";
const DECK_BOTTOM_BAR = "apps/ios/ArdiaUI/Sources/ArdiaDeck/Views/DeckBottomBar.swift";
const DECK_ROOT = "apps/ios/ArdiaUI/Sources/ArdiaDeck/Views/DeckRoot.swift";
const ANDROID_TAB_DECK = "apps/android/app/src/main/kotlin/com/ardia/android/ui/TabDeck.kt";

const blockBody = (source, pattern) => {
  const match = source.match(pattern);
  if (!match) return null;
  const open = source.indexOf("{", match.index + match[0].length - 1);
  if (open < 0) return null;
  let inString = false;
  for (let at = open, depth = 0; at < source.length; at++) {
    const ch = source[at];
    if (inString) {
      if (ch === "\\") at++;
      else if (ch === '"') inString = false;
      continue;
    }
    if (ch === '"') inString = true;
    else if (ch === "{") depth++;
    else if (ch === "}" && --depth === 0) return source.slice(open + 1, at);
  }
  return null;
};

const deckModelViolations = (source) => {
  const code = withoutComments(source, "DeckModel.swift");
  const found = [];
  const enter = blockBody(code, /\bpublic\s+func\s+enter\s*\(\s*focusing\b[^{]*\{/);
  if (!enter) {
    found.push("DeckModel.enter(focusing:) is missing");
  } else {
    const clearAt = enter.search(/\bquery\s*=\s*""/);
    const reloadAt = enter.search(/\breload\s*\(\s*holding:\s*false\s*\)/);
    if (clearAt < 0) found.push("DeckModel.enter(focusing:) must clear query on re-entry");
    else if (reloadAt >= 0 && clearAt > reloadAt) found.push("DeckModel.enter(focusing:) must clear query before reload(holding: false)");
  }
  const open = blockBody(code, /\bpublic\s+func\s+open\s*\(\s*_\s+tab:\s*DeckTab\s*\)\s*->\s*Bool\s*\{/);
  if (!open) {
    found.push("DeckModel.open(_:) is missing");
  } else if (!/\bleftAt\s*=\s*isSearching\s*\?\s*nil\s*:/.test(open)) {
    found.push("DeckModel.open(_:) must skip recording leftAt while isSearching is true");
  }
  return found;
};

const searchFieldViolations = (source) => {
  const code = withoutComments(source, "DeckBottomBar.swift");
  const found = [];
  const field = blockBody(code, /\bstruct\s+DeckSearchField\s*:\s*View\s*\{/);
  if (!field) {
    found.push("DeckSearchField is missing");
    return found;
  }
  if (/@State\b[^\n]*\bvar\s+\w+\s*(?::\s*String\b)?\s*=\s*""/.test(field)) {
    found.push("DeckSearchField must bind directly to deck.query instead of mirroring query in local @State");
  }
  const inlineTextFieldBinding = /\bTextField\s*\([^)]*\btext:\s*Binding\s*\(\s*get:\s*\{\s*deck\.query\s*\}\s*,\s*set:\s*\{\s*deck\.setQuery\s*\(\s*\$0\s*\)\s*\}\s*\)/.test(field);
  const bindingDecl = field.match(/\bvar\s+(\w+)\s*:\s*Binding\s*<\s*String\s*>\s*\{\s*Binding\s*\(\s*get:\s*\{\s*deck\.query\s*\}\s*,\s*set:\s*\{\s*deck\.setQuery\s*\(\s*\$0\s*\)\s*\}\s*\)\s*\}/);
  const textFieldArg = field.match(/\bTextField\s*\([^)]*\btext:\s*(\w+)\b/);
  const usesQueryBinding = inlineTextFieldBinding || (Boolean(bindingDecl) && textFieldArg?.[1] === bindingDecl[1]);
  if (!usesQueryBinding) {
    found.push("DeckSearchField must pass a direct deck.query/deck.setQuery Binding to TextField");
  }
  return found;
};

const hasDeckEntry = (closure) => {
  const params = closure.match(/^\s*(\w+)\s*,\s*(\w+)\s+in\b/);
  if (!params) return false;
  const [, prev, next] = params;
  const body = closure.slice(params[0].length);
  const enterAt = body.search(/\bcontroller\.enter\(\)/);
  if (enterAt < 0) return false;
  const beforeEnter = body.slice(0, enterAt);
  const eqMatches = [...beforeEnter.matchAll(/\b(\w+)\s*==\s*\.deck\b|\b\.deck\s*==\s*(\w+)\b/g)];
  const checksEntry = eqMatches.some((match) => (match[1] ?? match[2]) === next);
  const neqMatches = [...beforeEnter.matchAll(/\b(\w+)\s*!=\s*\.deck\b|\b\.deck\s*!=\s*(\w+)\b/g)];
  const rejectsNext = neqMatches.some((match) => (match[1] ?? match[2]) === next);
  const checksLeftOld = prev === "_" || neqMatches.some((match) => (match[1] ?? match[2]) === prev);
  return checksEntry && !rejectsNext && checksLeftOld;
};

const deckRootViolations = (source) => {
  const code = withoutComments(source, "DeckRoot.swift");
  const found = [];
  const root = blockBody(code, /\bstruct\s+DeckRoot\s*:\s*View\s*\{/);
  if (!root) {
    found.push("DeckRoot is missing");
    return found;
  }
  if (!/\.onAppear\s*\{\s*controller\.enter\(\)\s*\}/.test(root)) {
    found.push("DeckRoot must call controller.enter() in .onAppear");
  }
  const onSurfaceChange = blockBody(root, /\.onChange\s*\(\s*of:\s*app\.shell\.surface\s*\)[^{]*\{/);
  if (!onSurfaceChange || !hasDeckEntry(onSurfaceChange)) {
    found.push("DeckRoot must call controller.enter() when app.shell.surface transitions into .deck while mounted");
  }
  return found;
};

const androidTabDeckViolations = (source) => {
  const code = withoutComments(source, "TabDeck.kt");
  const found = [];
  const deck = blockBody(code, /\bfun\s+TabDeck\s*\([\s\S]*?\)\s*\{/);
  if (!deck) {
    found.push("TabDeck composable is missing");
    return found;
  }
  if (!/\bval\s+visit\s*=\s*visits\.current\s*\(\s*leaving\s*=\s*exiting\s*\)/.test(deck)) {
    found.push("TabDeck must track deck visits with visits.current(leaving = exiting)");
  }
  if (!/\bvar\s+query\s+by\s+remember\s*\(\s*incognito\s*,\s*visit\s*\)\s*\{\s*mutableStateOf\s*\(\s*""\s*\)\s*\}/.test(deck)) {
    found.push("TabDeck must key query state on both incognito and visit so re-entry clears search");
  }
  return found;
};

test("iPhone and Android Tabs clear their search query on re-entry without desyncing the search field (#20343)", () => {
  assert.deepEqual(deckModelViolations(read(DECK_MODEL)), []);
  assert.deepEqual(searchFieldViolations(read(DECK_BOTTOM_BAR)), []);
  assert.deepEqual(deckRootViolations(read(DECK_ROOT)), []);
  assert.deepEqual(androidTabDeckViolations(read(ANDROID_TAB_DECK)), []);
});

test("the Tabs search re-entry guard rejects stale queries, local @State mirrors, and missing re-entry hooks", () => {
  const validModel = [
    "public final class DeckModel {",
    "  public func enter(focusing selectedID: String?) {",
    '    query = ""',
    "    reload(holding: false)",
    "  }",
    "  public func open(_ tab: DeckTab) -> Bool {",
    "    leftAt = isSearching ? nil : (tab.id, CGFloat(scroll.value))",
    "    return true",
    "  }",
    "}",
  ].join("\n");
  const modelMissingClear = [
    "public final class DeckModel {",
    "  public func enter(focusing selectedID: String?) {",
    "    reload(holding: false)",
    "  }",
    "  public func open(_ tab: DeckTab) -> Bool {",
    "    leftAt = isSearching ? nil : (tab.id, CGFloat(scroll.value))",
    "    return true",
    "  }",
    "}",
  ].join("\n");
  const modelClearAfterReload = [
    "public final class DeckModel {",
    "  public func enter(focusing selectedID: String?) {",
    "    reload(holding: false)",
    '    query = ""',
    "  }",
    "  public func open(_ tab: DeckTab) -> Bool {",
    "    leftAt = isSearching ? nil : (tab.id, CGFloat(scroll.value))",
    "    return true",
    "  }",
    "}",
  ].join("\n");
  const modelSavesFilteredScroll = [
    "public final class DeckModel {",
    "  public func enter(focusing selectedID: String?) {",
    '    query = ""',
    "    reload(holding: false)",
    "  }",
    "  public func open(_ tab: DeckTab) -> Bool {",
    "    leftAt = (tab.id, CGFloat(scroll.value))",
    "    return true",
    "  }",
    "}",
  ].join("\n");
  assert.deepEqual(deckModelViolations(validModel), []);
  assert.equal(deckModelViolations(modelMissingClear).length, 1);
  assert.equal(deckModelViolations(modelClearAfterReload).length, 1);
  assert.equal(deckModelViolations(modelSavesFilteredScroll).length, 1);

  const validField = [
    "struct DeckSearchField: View {",
    "  let deck: DeckModel",
    "  private var queryBinding: Binding<String> {",
    "    Binding(get: { deck.query }, set: { deck.setQuery($0) })",
    "  }",
    "  var body: some View {",
    "    TextField(DeckCopy.searchTabs, text: queryBinding)",
    "  }",
    "}",
  ].join("\n");
  const fieldWithLocalMirror = [
    "struct DeckSearchField: View {",
    "  let deck: DeckModel",
    '  @State private var text = ""',
    "  private var queryBinding: Binding<String> {",
    "    Binding(get: { deck.query }, set: { deck.setQuery($0) })",
    "  }",
    "  var body: some View {",
    "    TextField(DeckCopy.searchTabs, text: queryBinding)",
    "  }",
    "}",
  ].join("\n");
  const fieldWithUnusedBinding = [
    "struct DeckSearchField: View {",
    "  let deck: DeckModel",
    "  private var queryBinding: Binding<String> {",
    "    Binding(get: { deck.query }, set: { deck.setQuery($0) })",
    "  }",
    "  var body: some View {",
    '    TextField(DeckCopy.searchTabs, text: .constant(""))',
    "  }",
    "}",
  ].join("\n");
  const fieldWithWrongBinding = [
    "struct DeckSearchField: View {",
    "  let deck: DeckModel",
    "  private var queryBinding: Binding<String> {",
    "    Binding(get: { deck.query }, set: { deck.setQuery($0) })",
    "  }",
    "  var body: some View {",
    "    TextField(DeckCopy.searchTabs, text: otherBinding)",
    "  }",
    "}",
  ].join("\n");
  const fieldWithoutDirectBinding = [
    "struct DeckSearchField: View {",
    "  let deck: DeckModel",
    "  var body: some View { EmptyView() }",
    "}",
  ].join("\n");
  assert.deepEqual(searchFieldViolations(validField), []);
  assert.equal(searchFieldViolations(fieldWithLocalMirror).length, 1);
  assert.equal(searchFieldViolations(fieldWithUnusedBinding).length, 1);
  assert.equal(searchFieldViolations(fieldWithWrongBinding).length, 1);
  assert.equal(searchFieldViolations(fieldWithoutDirectBinding).length, 1);

  const validRoot = [
    "public struct DeckRoot: View {",
    "  public var body: some View {",
    "    EmptyView()",
    "      .onAppear { controller.enter() }",
    "      .onChange(of: app.shell.surface) { old, next in",
    "        if old != .deck, next == .deck { controller.enter() }",
    "      }",
    "  }",
    "}",
  ].join("\n");
  const rootWithoutSurfaceHook = [
    "public struct DeckRoot: View {",
    "  public var body: some View {",
    "    EmptyView()",
    "      .onAppear { controller.enter() }",
    "  }",
    "}",
  ].join("\n");
  const rootWithReversedSurfaceCheck = [
    "public struct DeckRoot: View {",
    "  public var body: some View {",
    "    EmptyView()",
    "      .onAppear { controller.enter() }",
    "      .onChange(of: app.shell.surface) { old, next in",
    "        if old != .deck, next != .deck { controller.enter() }",
    "      }",
    "  }",
    "}",
  ].join("\n");
  const rootWithEmptySurfaceChange = [
    "public struct DeckRoot: View {",
    "  public var body: some View {",
    "    EmptyView()",
    "      .onAppear { controller.enter() }",
    "      .onChange(of: app.shell.surface) { _, _ in }",
    "      .onChange(of: other) { old, next in",
    "        if old != .deck, next == .deck { controller.enter() }",
    "      }",
    "  }",
    "}",
  ].join("\n");
  assert.deepEqual(deckRootViolations(validRoot), []);
  assert.equal(deckRootViolations(rootWithoutSurfaceHook).length, 1);
  assert.equal(deckRootViolations(rootWithReversedSurfaceCheck).length, 1);
  assert.equal(deckRootViolations(rootWithEmptySurfaceChange).length, 1);

  const validAndroid = [
    "fun TabDeck(exiting: Boolean) {",
    "    val visits = remember { DeckVisits() }",
    "    val visit = visits.current(leaving = exiting)",
    '    var query by remember(incognito, visit) { mutableStateOf("") }',
    "}",
  ].join("\n");
  const androidWithoutVisitKey = [
    "fun TabDeck(exiting: Boolean) {",
    "    val visits = remember { DeckVisits() }",
    "    val visit = visits.current(leaving = exiting)",
    '    var query by remember(incognito) { mutableStateOf("") }',
    "}",
  ].join("\n");
  assert.deepEqual(androidTabDeckViolations(validAndroid), []);
  assert.equal(androidTabDeckViolations(androidWithoutVisitKey).length, 1);
});
