package com.ardia.browser

import java.io.File
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.BeforeClass
import org.junit.Test

class PageTypedTextScriptTest {
    companion object {
        private lateinit var seen: JSONObject

        private val driver = """
const vm = require("vm");
const fs = require("fs");
const posted = [];
const bridgeListeners = [];
const documentListeners = {};
const windowListeners = {};
const timers = [];
class EventTarget {
  addEventListener(type, listener) { this.listeners = this.listeners || {}; (this.listeners[type] = this.listeners[type] || []).push(listener); }
}
const document = Object.assign(new EventTarget(), {
  set listeners(value) {},
  get listeners() { return documentListeners; },
});
const context = {
  ardiaPage: { postMessage: (text) => posted.push(text), addEventListener: (type, listener) => bridgeListeners.push(listener) },
  EventTarget,
  document,
  setTimeout: (run) => { timers.push(run); return timers.length; },
};
context.window = Object.assign(new EventTarget(), context, {
  set listeners(value) {},
  get listeners() { return windowListeners; },
});
vm.createContext(context);
const source = fs.readFileSync(process.argv[2], "utf8");
vm.runInContext(source, context);
vm.runInContext(source, context);
const fireDoc = (type, event) => { for (const fn of documentListeners[type] || []) fn(event); };
const fireWin = (type, event) => { for (const fn of windowListeners[type] || []) fn(event); };
const tell = (data) => bridgeListeners.forEach((fn) => fn({ data }));
const flushTimers = () => { while (timers.length) timers.shift()(); };
const makeForm = () => {
  const fields = [];
  return {
    nodeType: 1,
    tagName: "FORM",
    fields,
    contains(el) { return fields.includes(el); },
    add(el) { el.form = this; fields.push(el); return el; },
  };
};
const makeInput = (type, value = "", defaultValue = "") => ({
  nodeType: 1, tagName: "INPUT", type, value, defaultValue,
  checked: false, defaultChecked: false, disabled: false, readOnly: false, isConnected: true,
});
const makeTextarea = (value = "", defaultValue = "") => ({
  nodeType: 1, tagName: "TEXTAREA", value, defaultValue, disabled: false, readOnly: false, isConnected: true,
});
const makeSelect = () => {
  const optA = { selected: true, defaultSelected: true };
  const optB = { selected: false, defaultSelected: false };
  return { nodeType: 1, tagName: "SELECT", options: [optA, optB], disabled: false, isConnected: true };
};
const makeEditable = (text = "") => ({
  nodeType: 1, tagName: "DIV", isContentEditable: true, textContent: text, isConnected: true,
});
const seen = {};

const text = makeInput("text");
text.value = "programmatic";
fireDoc("input", { target: text, isTrusted: false });
seen.untrustedIgnored = posted.length;

for (const excluded of ["hidden", "password", "submit", "button", "reset", "image", "file"]) {
  const el = makeInput(excluded, "secret", "");
  fireDoc("input", { target: el, isTrusted: true });
}
seen.excludedIgnored = posted.length;

text.value = "hello world";
fireDoc("input", { target: text, isTrusted: true });
seen.afterTyping = posted.slice();

text.value = "hello world!";
fireDoc("input", { target: text, isTrusted: true });
seen.dedupedCount = posted.length;

text.value = "";
fireDoc("input", { target: text, isTrusted: true });
seen.afterClearing = posted.slice();

const area = makeTextarea();
area.value = "draft reply";
fireDoc("input", { target: area, isTrusted: true });
seen.textareaDirty = posted[posted.length - 1];
area.value = "";
fireDoc("input", { target: area, isTrusted: true });
seen.textareaCleared = posted[posted.length - 1];

const select = makeSelect();
select.options[0].selected = false;
select.options[1].selected = true;
fireDoc("change", { target: select, isTrusted: true });
seen.selectDirty = posted[posted.length - 1];
select.options[0].selected = true;
select.options[1].selected = false;
fireDoc("change", { target: select, isTrusted: true });
seen.selectCleared = posted[posted.length - 1];

const box = makeInput("checkbox");
box.checked = true;
fireDoc("change", { target: box, isTrusted: true });
seen.checkboxDirty = posted[posted.length - 1];
box.checked = false;
fireDoc("change", { target: box, isTrusted: true });
seen.checkboxCleared = posted[posted.length - 1];

const editor = makeEditable("");
fireDoc("focusin", { target: editor, isTrusted: true });
editor.textContent = "Rich draft";
fireDoc("input", { target: editor, isTrusted: true });
seen.editableDirty = posted[posted.length - 1];
fireDoc("focusout", { target: editor, isTrusted: true });
fireDoc("visibilitychange", { target: document, isTrusted: true });
seen.editableStaysDirtyOnBlur = posted[posted.length - 1];
fireDoc("focusin", { target: editor, isTrusted: true });
editor.textContent = "\u00a0";
fireDoc("input", { target: editor, isTrusted: true });
seen.editableCleared = posted[posted.length - 1];

const formA = makeForm();
const fieldA = formA.add(makeInput("text"));
fieldA.value = "search query";
fireDoc("input", { target: fieldA, isTrusted: true });
fireDoc("submit", { target: formA, isTrusted: true, defaultPrevented: false });
flushTimers();
seen.unpreventedSubmitKeepsPopulatedField = posted[posted.length - 1];
fieldA.value = "";
fireDoc("submit", { target: formA, isTrusted: true, defaultPrevented: false });
flushTimers();
seen.submitClearedFieldMarksClean = posted[posted.length - 1];

const spaForm = makeForm();
const spaField = spaForm.add(makeInput("text"));
spaField.value = "validation error draft";
fireDoc("input", { target: spaField, isTrusted: true });
const preventedKeep = { target: spaForm, isTrusted: true, defaultPrevented: false };
fireDoc("submit", preventedKeep);
preventedKeep.defaultPrevented = true;
flushTimers();
seen.preventedSubmitKeepsText = posted[posted.length - 1];

const preventedClear = { target: spaForm, isTrusted: true, defaultPrevented: false };
fireDoc("submit", preventedClear);
preventedClear.defaultPrevented = true;
spaField.value = "";
flushTimers();
seen.preventedSubmitClearedField = posted[posted.length - 1];

const spaRemoveForm = makeForm();
const spaRemoveField = spaRemoveForm.add(makeTextarea());
spaRemoveField.value = "removed after submit";
fireDoc("input", { target: spaRemoveField, isTrusted: true });
const preventedRemove = { target: spaRemoveForm, isTrusted: true, defaultPrevented: false };
fireDoc("submit", preventedRemove);
preventedRemove.defaultPrevented = true;
spaRemoveField.isConnected = false;
flushTimers();
seen.preventedSubmitRemovedField = posted[posted.length - 1];

const formC = makeForm();
const fieldC = formC.add(makeInput("text"));
fieldC.value = "to reset";
fireDoc("input", { target: fieldC, isTrusted: true });
fireDoc("reset", { target: formC, isTrusted: true, defaultPrevented: false });
fieldC.value = "";
flushTimers();
seen.resetCleared = posted[posted.length - 1];

const formResetEditable = makeForm();
const editableReset = formResetEditable.add(makeEditable("Original"));
fireDoc("focusin", { target: editableReset, isTrusted: true });
editableReset.textContent = "edited draft";
fireDoc("input", { target: editableReset, isTrusted: true });
fireDoc("reset", { target: formResetEditable, isTrusted: true, defaultPrevented: false });
flushTimers();
seen.allowedResetKeepsUntouchedEditable = posted[posted.length - 1];
fireDoc("reset", { target: formResetEditable, isTrusted: true, defaultPrevented: false });
editableReset.textContent = "Original";
flushTimers();
seen.allowedResetRestoredEditableClears = posted[posted.length - 1];

const formD = makeForm();
const editableD = formD.add(makeEditable(""));
fireDoc("focusin", { target: editableD, isTrusted: true });
editableD.textContent = "kept on prevented reset";
fireDoc("input", { target: editableD, isTrusted: true });
fireDoc("reset", { target: formD, isTrusted: true, defaultPrevented: true });
flushTimers();
seen.preventedResetKeepsEditable = posted[posted.length - 1];
editableD.textContent = "";
fireDoc("input", { target: editableD, isTrusted: true });

const preDisabled = makeInput("text", "blocked", "");
preDisabled.disabled = true;
const countBeforeLocked = posted.length;
fireDoc("input", { target: preDisabled, isTrusted: true });
const preReadOnly = makeTextarea("blocked", "");
preReadOnly.readOnly = true;
fireDoc("input", { target: preReadOnly, isTrusted: true });
seen.preLockedIgnored = posted.length === countBeforeLocked;

const trackedInput = makeInput("text");
trackedInput.value = "saving";
fireDoc("input", { target: trackedInput, isTrusted: true });
trackedInput.disabled = true;
fireDoc("focusout", { target: trackedInput, isTrusted: true });
seen.disabledTrackedStaysDirty = posted[posted.length - 1];
trackedInput.disabled = false;
trackedInput.readOnly = true;
tell("${PageMediaDocument.REFRESH}");
seen.readOnlyTrackedStaysDirty = posted[posted.length - 1];
trackedInput.readOnly = false;
tell("${PageMediaDocument.REFRESH}");
seen.reenabledTrackedStaysDirty = posted[posted.length - 1];
trackedInput.value = "";
fireDoc("input", { target: trackedInput, isTrusted: true });
seen.reenabledRevertedClears = posted[posted.length - 1];

const lockedEditable = makeEditable("Base");
fireDoc("focusin", { target: lockedEditable, isTrusted: true });
lockedEditable.textContent = "Base modified";
fireDoc("input", { target: lockedEditable, isTrusted: true });
lockedEditable.isContentEditable = false;
fireDoc("focusout", { target: lockedEditable, isTrusted: true });
seen.lockedEditableStaysDirty = posted[posted.length - 1];
lockedEditable.textContent = "Base";
fireDoc("focusout", { target: lockedEditable, isTrusted: true });
seen.lockedEditableRevertedClears = posted[posted.length - 1];

const disabledGroup = { nodeType: 1, tagName: "OPTGROUP", disabled: true };
const optGroupDisabled = { selected: false, defaultSelected: false, disabled: false, parentElement: disabledGroup };
const optDisabled = { selected: false, defaultSelected: false, disabled: true };
const optImplicitDefault = { selected: true, defaultSelected: false, disabled: false };
const optOther = { selected: false, defaultSelected: false, disabled: false };
const implicitForm = makeForm();
const implicitSelect = implicitForm.add({
  nodeType: 1, tagName: "SELECT", disabled: false, multiple: false, size: 1, isConnected: true,
  options: [optGroupDisabled, optDisabled, optImplicitDefault, optOther],
});
optImplicitDefault.selected = false;
optOther.selected = true;
fireDoc("change", { target: implicitSelect, isTrusted: true });
seen.implicitSelectDirty = posted[posted.length - 1];
optOther.selected = false;
optImplicitDefault.selected = true;
fireDoc("change", { target: implicitSelect, isTrusted: true });
seen.implicitSelectReverted = posted[posted.length - 1];
optImplicitDefault.selected = false;
optOther.selected = true;
fireDoc("change", { target: implicitSelect, isTrusted: true });
fireDoc("reset", { target: implicitForm, isTrusted: true, defaultPrevented: false });
optOther.selected = false;
optImplicitDefault.selected = true;
flushTimers();
seen.implicitSelectReset = posted[posted.length - 1];

const optStableA = { selected: true, defaultSelected: false, disabled: false };
const optStableB = { selected: false, defaultSelected: false, disabled: false };
const stableSelect = {
  nodeType: 1, tagName: "SELECT", disabled: false, multiple: false, size: 1, isConnected: true,
  options: [optStableA, optStableB],
};
fireDoc("focusin", { target: stableSelect, isTrusted: true });
optStableA.selected = false;
optStableB.selected = true;
fireDoc("change", { target: stableSelect, isTrusted: true });
optStableA.disabled = true;
fireDoc("focusout", { target: stableSelect, isTrusted: true });
seen.implicitSelectStaysDirtyAfterBaselineDisabled = posted[posted.length - 1];
optStableA.disabled = false;
optStableB.selected = false;
optStableA.selected = true;
fireDoc("change", { target: stableSelect, isTrusted: true });
seen.implicitSelectRevertedAfterReenable = posted[posted.length - 1];

const chat = makeTextarea();
chat.value = "sending via enter";
fireDoc("input", { target: chat, isTrusted: true });
tell("${PageMediaDocument.REFRESH}");
seen.refreshReasserts = posted[posted.length - 1];
const timersBeforeRepeat = timers.length;
fireDoc("keydown", { target: chat, key: "Enter", isTrusted: true, repeat: true });
seen.repeatEnterIgnored = timers.length === timersBeforeRepeat;
chat.value = "";
fireDoc("keydown", { target: chat, key: "Enter", isTrusted: true, repeat: false });
flushTimers();
seen.enterClearReevaluated = posted[posted.length - 1];

const pendingClearField = makeInput("text");
pendingClearField.value = "draft before nav";
fireDoc("input", { target: pendingClearField, isTrusted: true });
pendingClearField.value = "";
fireDoc("input", { target: pendingClearField, isTrusted: true });
const postedBeforeCleanRefresh = posted.length;
tell("${PageMediaDocument.REFRESH}");
seen.refreshPostsCleanWhenAlreadySaidFalse = posted.length === postedBeforeCleanRefresh + 1 && posted[posted.length - 1] === "typedText:0";

const cached = makeInput("text");
cached.value = "bfcache draft";
fireDoc("input", { target: cached, isTrusted: true });
fireWin("pagehide", { persisted: true });
seen.pagehidePersistedClears = posted[posted.length - 1];
fireWin("pageshow", { persisted: true });
seen.pageshowPersistedRestores = posted[posted.length - 1];
fireWin("pagehide", { persisted: false });
seen.pagehideNonPersistedClears = posted[posted.length - 1];

const overflowFields = [];
for (let i = 0; i < 257; i++) {
  const f = makeInput("text", "v" + i, "");
  overflowFields.push(f);
  fireDoc("input", { target: f, isTrusted: true });
}
for (let i = 0; i < 256; i++) {
  overflowFields[i].value = "";
  fireDoc("input", { target: overflowFields[i], isTrusted: true });
}
seen.overflowStaysDirtyAfterFirst256Clear = posted[posted.length - 1];
fireWin("pagehide", { persisted: false });
seen.overflowClearedByNonPersistedPagehide = posted[posted.length - 1];
fireWin("pageshow", { persisted: true });
seen.overflowDoesNotReassertAfterUnload = posted[posted.length - 1];

const stableForm = makeForm();
const stableInput = stableForm.add(makeInput("text", "Initial", "Initial"));
fireDoc("focusin", { target: stableInput, isTrusted: true });
stableInput.value = "Initial edited";
fireDoc("input", { target: stableInput, isTrusted: true });
stableInput.defaultValue = stableInput.value;
fireDoc("focusout", { target: stableInput, isTrusted: true });
fireDoc("focusin", { target: stableInput, isTrusted: true });
fireDoc("focusout", { target: stableInput, isTrusted: true });
seen.stableTextStaysDirtyAfterDefaultSync = posted[posted.length - 1];
stableInput.value = "Initial";
fireDoc("input", { target: stableInput, isTrusted: true });
seen.stableTextClearsOnRevert = posted[posted.length - 1];

const stableResetForm = makeForm();
const stableResetField = stableResetForm.add(makeInput("text", "Seed", "Seed"));
fireDoc("focusin", { target: stableResetField, isTrusted: true });
stableResetField.value = "Seed changed";
fireDoc("input", { target: stableResetField, isTrusted: true });
fireDoc("reset", { target: stableResetForm, isTrusted: true, defaultPrevented: false });
stableResetField.value = stableResetField.defaultValue;
flushTimers();
seen.stableResetClears = posted[posted.length - 1];

const stableCheck = makeInput("checkbox");
stableCheck.checked = true;
stableCheck.defaultChecked = false;
fireDoc("pointerdown", { target: stableCheck, isTrusted: true });
stableCheck.checked = false;
fireDoc("change", { target: stableCheck, isTrusted: true });
seen.precheckedUncheckDirty = posted[posted.length - 1];
stableCheck.defaultChecked = stableCheck.checked;
fireDoc("pointerdown", { target: stableCheck, isTrusted: true });
fireDoc("focusout", { target: stableCheck, isTrusted: true });
seen.stableCheckStaysDirtyAfterDefaultSync = posted[posted.length - 1];
stableCheck.checked = true;
fireDoc("change", { target: stableCheck, isTrusted: true });
seen.stableCheckClearsOnRevert = posted[posted.length - 1];

const syntheticText = makeInput("text");
syntheticText.value = "typed without focus";
fireDoc("input", { target: syntheticText, isTrusted: true });
syntheticText.defaultValue = syntheticText.value;
fireDoc("focusout", { target: syntheticText, isTrusted: true });
seen.syntheticTextStaysDirty = posted[posted.length - 1];
syntheticText.value = "";
fireDoc("input", { target: syntheticText, isTrusted: true });
seen.syntheticTextClears = posted[posted.length - 1];

const syntheticCheck = makeInput("checkbox");
syntheticCheck.checked = true;
fireDoc("change", { target: syntheticCheck, isTrusted: true });
syntheticCheck.defaultChecked = true;
fireDoc("focusout", { target: syntheticCheck, isTrusted: true });
seen.syntheticCheckStaysDirty = posted[posted.length - 1];
syntheticCheck.checked = false;
fireDoc("change", { target: syntheticCheck, isTrusted: true });
seen.syntheticCheckClears = posted[posted.length - 1];

const wsWord = makeEditable("Hello");
fireDoc("focusin", { target: wsWord, isTrusted: true });
wsWord.textContent = " Hello";
fireDoc("input", { target: wsWord, isTrusted: true });
seen.editableLeadingSpaceDirty = posted[posted.length - 1];
wsWord.textContent = "Hello";
fireDoc("input", { target: wsWord, isTrusted: true });
seen.editableLeadingSpaceReverted = posted[posted.length - 1];
wsWord.textContent = "Hello ";
fireDoc("input", { target: wsWord, isTrusted: true });
seen.editableTrailingSpaceDirty = posted[posted.length - 1];
wsWord.textContent = "Hello";
fireDoc("input", { target: wsWord, isTrusted: true });
seen.editableTrailingSpaceReverted = posted[posted.length - 1];

const wsPhrase = makeEditable("Hello world");
fireDoc("focusin", { target: wsPhrase, isTrusted: true });
wsPhrase.textContent = "Hello\u00a0world";
fireDoc("input", { target: wsPhrase, isTrusted: true });
seen.editableNbspEditDirty = posted[posted.length - 1];
wsPhrase.textContent = "Hello world";
fireDoc("input", { target: wsPhrase, isTrusted: true });
seen.editableNbspEditReverted = posted[posted.length - 1];

const wsEmpty = makeEditable("");
fireDoc("focusin", { target: wsEmpty, isTrusted: true });
wsEmpty.textContent = "Draft";
fireDoc("input", { target: wsEmpty, isTrusted: true });
wsEmpty.textContent = "\n";
fireDoc("input", { target: wsEmpty, isTrusted: true });
seen.editableClearedToBreakClean = posted[posted.length - 1];
wsEmpty.textContent = "Draft";
fireDoc("input", { target: wsEmpty, isTrusted: true });
wsEmpty.textContent = "\u00a0";
fireDoc("input", { target: wsEmpty, isTrusted: true });
seen.editableClearedToNbspClean = posted[posted.length - 1];
wsEmpty.textContent = "Draft";
fireDoc("input", { target: wsEmpty, isTrusted: true });
wsEmpty.textContent = "\u200b";
fireDoc("input", { target: wsEmpty, isTrusted: true });
seen.editableClearedToZwspClean = posted[posted.length - 1];

seen.onlyBooleansPosted = posted.every((entry) => entry === "typedText:1" || entry === "typedText:0");
console.log(JSON.stringify(seen));
""".trimIndent()

        @BeforeClass
        @JvmStatic
        fun runScript() {
            val folder = kotlin.io.path.createTempDirectory("page-typed-text-script").toFile()
            try {
                val script = File(folder, "script.js").apply { writeText(PageTypedText.script) }
                val drive = File(folder, "drive.js").apply { writeText(driver) }
                val process = ProcessBuilder("node", drive.absolutePath, script.absolutePath).redirectErrorStream(true).start()
                val output = AtomicReference("")
                val reader = Thread {
                    runCatching {
                        process.inputStream.bufferedReader().use { output.set(it.readText()) }
                    }
                }.apply {
                    isDaemon = true
                    start()
                }
                val finished = process.waitFor(30, TimeUnit.SECONDS)
                if (!finished) process.destroyForcibly()
                reader.join(2_000)
                val text = output.get()
                assertTrue("node finished: $text", finished)
                assertEquals(text, 0, process.exitValue())
                seen = JSONObject(text.trim().lines().last())
            } finally {
                folder.deleteRecursively()
            }
        }
    }

    @Test
    fun untrustedAndExcludedInputsNeverMarkThePageDirty() {
        assertEquals(0, seen.getInt("untrustedIgnored"))
        assertEquals(0, seen.getInt("excludedIgnored"))
    }

    @Test
    fun typingAndClearingFormFieldsTogglesDirtyStateOnce() {
        assertEquals("[\"typedText:1\"]", seen.getJSONArray("afterTyping").toString())
        assertEquals(1, seen.getInt("dedupedCount"))
        assertEquals("[\"typedText:1\",\"typedText:0\"]", seen.getJSONArray("afterClearing").toString())
        assertEquals("typedText:1", seen.getString("textareaDirty"))
        assertEquals("typedText:0", seen.getString("textareaCleared"))
        assertEquals("typedText:1", seen.getString("selectDirty"))
        assertEquals("typedText:0", seen.getString("selectCleared"))
        assertEquals("typedText:1", seen.getString("checkboxDirty"))
        assertEquals("typedText:0", seen.getString("checkboxCleared"))
    }

    @Test
    fun contentEditableDraftSurvivesBlurAndClearsWhenEmptied() {
        assertEquals("typedText:1", seen.getString("editableDirty"))
        assertEquals("typedText:1", seen.getString("editableStaysDirtyOnBlur"))
        assertEquals("typedText:0", seen.getString("editableCleared"))
    }

    @Test
    fun submitResetAndEnterClearReevaluateRemainingDirtyFields() {
        assertEquals("typedText:1", seen.getString("unpreventedSubmitKeepsPopulatedField"))
        assertEquals("typedText:0", seen.getString("submitClearedFieldMarksClean"))
        assertEquals("typedText:1", seen.getString("preventedSubmitKeepsText"))
        assertEquals("typedText:0", seen.getString("preventedSubmitClearedField"))
        assertEquals("typedText:0", seen.getString("preventedSubmitRemovedField"))
        assertEquals("typedText:0", seen.getString("resetCleared"))
        assertEquals("typedText:1", seen.getString("allowedResetKeepsUntouchedEditable"))
        assertEquals("typedText:0", seen.getString("allowedResetRestoredEditableClears"))
        assertEquals("typedText:1", seen.getString("preventedResetKeepsEditable"))
        assertEquals("typedText:1", seen.getString("refreshReasserts"))
        assertTrue(seen.getBoolean("repeatEnterIgnored"))
        assertEquals("typedText:0", seen.getString("enterClearReevaluated"))
        assertTrue(seen.getBoolean("refreshPostsCleanWhenAlreadySaidFalse"))
    }

    @Test
    fun disabledReadOnlyImplicitSelectAndTrackedFieldOverflowPreserveProtection() {
        assertTrue(seen.getBoolean("preLockedIgnored"))
        assertEquals("typedText:1", seen.getString("disabledTrackedStaysDirty"))
        assertEquals("typedText:1", seen.getString("readOnlyTrackedStaysDirty"))
        assertEquals("typedText:1", seen.getString("reenabledTrackedStaysDirty"))
        assertEquals("typedText:0", seen.getString("reenabledRevertedClears"))
        assertEquals("typedText:1", seen.getString("lockedEditableStaysDirty"))
        assertEquals("typedText:0", seen.getString("lockedEditableRevertedClears"))
        assertEquals("typedText:1", seen.getString("implicitSelectDirty"))
        assertEquals("typedText:0", seen.getString("implicitSelectReverted"))
        assertEquals("typedText:0", seen.getString("implicitSelectReset"))
        assertEquals("typedText:1", seen.getString("implicitSelectStaysDirtyAfterBaselineDisabled"))
        assertEquals("typedText:0", seen.getString("implicitSelectRevertedAfterReenable"))
        assertEquals("typedText:1", seen.getString("overflowStaysDirtyAfterFirst256Clear"))
        assertEquals("typedText:0", seen.getString("overflowClearedByNonPersistedPagehide"))
        assertEquals("typedText:0", seen.getString("overflowDoesNotReassertAfterUnload"))
    }

    @Test
    fun pagehideClearsAndBfcachePageshowRestoresWithBooleanMessagesOnly() {
        assertEquals("typedText:0", seen.getString("pagehidePersistedClears"))
        assertEquals("typedText:1", seen.getString("pageshowPersistedRestores"))
        assertEquals("typedText:0", seen.getString("pagehideNonPersistedClears"))
        assertTrue(seen.getBoolean("onlyBooleansPosted"))
    }

    @Test
    fun formControlBaselinesStayStableAcrossDefaultMutationsAndRefocus() {
        assertEquals("typedText:1", seen.getString("stableTextStaysDirtyAfterDefaultSync"))
        assertEquals("typedText:0", seen.getString("stableTextClearsOnRevert"))
        assertEquals("typedText:0", seen.getString("stableResetClears"))
        assertEquals("typedText:1", seen.getString("precheckedUncheckDirty"))
        assertEquals("typedText:1", seen.getString("stableCheckStaysDirtyAfterDefaultSync"))
        assertEquals("typedText:0", seen.getString("stableCheckClearsOnRevert"))
        assertEquals("typedText:1", seen.getString("syntheticTextStaysDirty"))
        assertEquals("typedText:0", seen.getString("syntheticTextClears"))
        assertEquals("typedText:1", seen.getString("syntheticCheckStaysDirty"))
        assertEquals("typedText:0", seen.getString("syntheticCheckClears"))
    }

    @Test
    fun contentEditablePreservesMeaningfulWhitespaceEditsWhileTreatingEmptyFillersAsClean() {
        assertEquals("typedText:1", seen.getString("editableLeadingSpaceDirty"))
        assertEquals("typedText:0", seen.getString("editableLeadingSpaceReverted"))
        assertEquals("typedText:1", seen.getString("editableTrailingSpaceDirty"))
        assertEquals("typedText:0", seen.getString("editableTrailingSpaceReverted"))
        assertEquals("typedText:1", seen.getString("editableNbspEditDirty"))
        assertEquals("typedText:0", seen.getString("editableNbspEditReverted"))
        assertEquals("typedText:0", seen.getString("editableClearedToBreakClean"))
        assertEquals("typedText:0", seen.getString("editableClearedToNbspClean"))
        assertEquals("typedText:0", seen.getString("editableClearedToZwspClean"))
    }
}
