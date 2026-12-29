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
let nextTimerId = 1;
const timers = [];
const observers = [];
const docRadios = [];
class EventTarget {
  addEventListener(type, listener) { this.listeners = this.listeners || {}; (this.listeners[type] = this.listeners[type] || []).push(listener); }
}
class MutationObserver {
  constructor(cb) {
    this.cb = cb;
    this.active = false;
    this.observeCount = 0;
    this.disconnectCount = 0;
    observers.push(this);
  }
  observe() { this.active = true; this.observeCount += 1; }
  disconnect() { this.active = false; this.disconnectCount += 1; }
}
const emitMutation = (records) => {
  for (const obs of observers.slice()) {
    if (obs.active) obs.cb(records);
  }
};
const document = Object.assign(new EventTarget(), {
  set listeners(value) {},
  get listeners() { return documentListeners; },
  querySelectorAll(sel) {
    if (sel !== 'input[type="radio"]') return [];
    return docRadios.filter((el) => el.isConnected !== false);
  },
});
const context = {
  ardiaPage: { postMessage: (text) => posted.push(text), addEventListener: (type, listener) => bridgeListeners.push(listener) },
  EventTarget,
  MutationObserver,
  document,
  setTimeout: (run) => {
    const id = nextTimerId++;
    timers.push({ id, run, cleared: false });
    return id;
  },
  clearTimeout: (id) => {
    for (const entry of timers) {
      if (entry.id === id) entry.cleared = true;
    }
  },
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
const flushTimers = () => {
  while (timers.length) {
    const entry = timers.shift();
    if (!entry.cleared) entry.run();
  }
};
const makeForm = () => {
  const fields = [];
  const elements = [];
  return {
    nodeType: 1,
    tagName: "FORM",
    fields,
    elements,
    contains(el) { return fields.includes(el); },
    querySelectorAll(sel) {
      if (sel !== 'input[type="radio"]') return [];
      return fields.filter((el) => el.tagName === "INPUT" && el.type === "radio" && el.isConnected !== false);
    },
    add(el) { el.form = this; fields.push(el); elements.push(el); return el; },
    attachExternal(el) { el.form = this; elements.push(el); return el; },
  };
};
const makeInput = (type, value = "", defaultValue = "") => ({
  nodeType: 1, tagName: "INPUT", type, value, defaultValue,
  checked: false, defaultChecked: false, disabled: false, readOnly: false, isConnected: true,
});
const makeRadio = (name, checked = false, defaultChecked = false, root = null) => {
  const el = makeInput("radio");
  el.name = name;
  el.checked = checked;
  el.defaultChecked = defaultChecked;
  el.getRootNode = () => root || document;
  if (!root) docRadios.push(el);
  return el;
};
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

const mixedForm = makeForm();
const mixedA = mixedForm.add(makeRadio("mixed", true, true));
const mixedB = mixedForm.attachExternal(makeRadio("mixed", false, false));
fireDoc("pointerdown", { target: mixedB, isTrusted: true });
mixedA.checked = false;
mixedB.checked = true;
fireDoc("change", { target: mixedB, isTrusted: true });
seen.mixedRadioDirty = posted[posted.length - 1];
fireDoc("pointerdown", { target: mixedA, isTrusted: true });
mixedB.checked = false;
mixedA.checked = true;
fireDoc("change", { target: mixedA, isTrusted: true });
seen.mixedRadioReverted = posted[posted.length - 1];

const extForm = makeForm();
const extA = extForm.attachExternal(makeRadio("ext", true, false));
const extB = extForm.attachExternal(makeRadio("ext", false, false));
fireDoc("pointerdown", { target: extB, isTrusted: true });
extA.checked = false;
extB.checked = true;
fireDoc("change", { target: extB, isTrusted: true });
seen.externalRadioDirty = posted[posted.length - 1];
fireDoc("pointerdown", { target: extA, isTrusted: true });
extB.checked = false;
extA.checked = true;
fireDoc("change", { target: extA, isTrusted: true });
seen.externalRadioReverted = posted[posted.length - 1];

const shadowRadios = [];
const shadowRoot = {
  querySelectorAll(sel) {
    if (sel !== 'input[type="radio"]') return [];
    return shadowRadios.filter((el) => el.isConnected !== false);
  },
};
const shadowA = makeRadio("shadow", true, true, shadowRoot);
const shadowB = makeRadio("shadow", false, false, shadowRoot);
shadowRadios.push(shadowA, shadowB);
fireDoc("pointerdown", { target: shadowB, isTrusted: true });
shadowA.checked = false;
shadowB.checked = true;
fireDoc("change", { target: shadowB, isTrusted: true });
seen.shadowRadioDirty = posted[posted.length - 1];
fireDoc("pointerdown", { target: shadowA, isTrusted: true });
shadowB.checked = false;
shadowA.checked = true;
fireDoc("change", { target: shadowA, isTrusted: true });
seen.shadowRadioReverted = posted[posted.length - 1];

const prefillResetForm = makeForm();
const prefillInput = prefillResetForm.add(makeInput("text", "Prefill", ""));
const externalResetInput = prefillResetForm.attachExternal(makeInput("text", "ExtPrefill", ""));
fireDoc("focusin", { target: prefillInput, isTrusted: true });
prefillInput.value = "Prefill edited";
fireDoc("input", { target: prefillInput, isTrusted: true });
fireDoc("focusin", { target: externalResetInput, isTrusted: true });
externalResetInput.value = "ExtPrefill edited";
fireDoc("input", { target: externalResetInput, isTrusted: true });
const preventedPrefillReset = { target: prefillResetForm, isTrusted: true, defaultPrevented: false };
fireDoc("reset", preventedPrefillReset);
preventedPrefillReset.defaultPrevented = true;
flushTimers();
seen.prefillPreventedResetStaysDirty = posted[posted.length - 1];
fireDoc("reset", { target: prefillResetForm, isTrusted: true, defaultPrevented: false });
prefillInput.value = "";
externalResetInput.value = "";
flushTimers();
seen.prefillAllowedResetClears = posted[posted.length - 1];
fireDoc("focusin", { target: prefillInput, isTrusted: true });
prefillInput.value = "Prefill";
fireDoc("input", { target: prefillInput, isTrusted: true });
seen.prefillRetypeAfterResetDirty = posted[posted.length - 1];
prefillInput.value = "";
fireDoc("input", { target: prefillInput, isTrusted: true });

const formWithEditableReset = makeForm();
const formInputReset = formWithEditableReset.add(makeInput("text", "Seed", ""));
const formEditableKeep = formWithEditableReset.add(makeEditable("Note"));
fireDoc("focusin", { target: formInputReset, isTrusted: true });
formInputReset.value = "Seed edited";
fireDoc("input", { target: formInputReset, isTrusted: true });
fireDoc("focusin", { target: formEditableKeep, isTrusted: true });
formEditableKeep.textContent = "Note edited";
fireDoc("input", { target: formEditableKeep, isTrusted: true });
fireDoc("reset", { target: formWithEditableReset, isTrusted: true, defaultPrevented: false });
formInputReset.value = "";
flushTimers();
seen.editableStaysDirtyOnAllowedReset = posted[posted.length - 1];
formEditableKeep.textContent = "Note";
fireDoc("input", { target: formEditableKeep, isTrusted: true });
seen.editableClearsAfterManualRestore = posted[posted.length - 1];

const cycleTxt = makeInput("text", "A", "A");
fireDoc("focusin", { target: cycleTxt, isTrusted: true });
cycleTxt.value = "B";
fireDoc("input", { target: cycleTxt, isTrusted: true });
cycleTxt.value = "A";
fireDoc("input", { target: cycleTxt, isTrusted: true });
cycleTxt.value = "C";
cycleTxt.defaultValue = "C";
fireDoc("focusin", { target: cycleTxt, isTrusted: true });
cycleTxt.value = "A";
fireDoc("input", { target: cycleTxt, isTrusted: true });
seen.cleanCycleTextDirty = posted[posted.length - 1];
cycleTxt.value = "C";
fireDoc("input", { target: cycleTxt, isTrusted: true });

const cycleChk = makeInput("checkbox");
fireDoc("pointerdown", { target: cycleChk, isTrusted: true });
cycleChk.checked = true;
fireDoc("change", { target: cycleChk, isTrusted: true });
cycleChk.checked = false;
fireDoc("change", { target: cycleChk, isTrusted: true });
cycleChk.checked = true;
cycleChk.defaultChecked = true;
fireDoc("pointerdown", { target: cycleChk, isTrusted: true });
cycleChk.checked = false;
fireDoc("change", { target: cycleChk, isTrusted: true });
seen.cleanCycleCheckboxDirty = posted[posted.length - 1];
cycleChk.checked = true;
fireDoc("change", { target: cycleChk, isTrusted: true });

const cycleRadA = makeRadio("cycleGroup", true, true);
const cycleRadB = makeRadio("cycleGroup", false, false);
fireDoc("pointerdown", { target: cycleRadB, isTrusted: true });
cycleRadA.checked = false;
cycleRadB.checked = true;
fireDoc("change", { target: cycleRadB, isTrusted: true });
fireDoc("pointerdown", { target: cycleRadA, isTrusted: true });
cycleRadB.checked = false;
cycleRadA.checked = true;
fireDoc("change", { target: cycleRadA, isTrusted: true });
cycleRadA.checked = false;
cycleRadA.defaultChecked = false;
cycleRadB.checked = true;
cycleRadB.defaultChecked = true;
fireDoc("pointerdown", { target: cycleRadA, isTrusted: true });
cycleRadB.checked = false;
cycleRadA.checked = true;
fireDoc("change", { target: cycleRadA, isTrusted: true });
seen.cleanCycleRadioDirty = posted[posted.length - 1];
cycleRadA.checked = false;
cycleRadB.checked = true;
fireDoc("change", { target: cycleRadB, isTrusted: true });

const cycleSel = makeSelect();
fireDoc("pointerdown", { target: cycleSel, isTrusted: true });
cycleSel.options[0].selected = false;
cycleSel.options[1].selected = true;
fireDoc("change", { target: cycleSel, isTrusted: true });
cycleSel.options[1].selected = false;
cycleSel.options[0].selected = true;
fireDoc("change", { target: cycleSel, isTrusted: true });
cycleSel.options[0].selected = false;
cycleSel.options[0].defaultSelected = false;
cycleSel.options[1].selected = true;
cycleSel.options[1].defaultSelected = true;
fireDoc("pointerdown", { target: cycleSel, isTrusted: true });
cycleSel.options[1].selected = false;
cycleSel.options[0].selected = true;
fireDoc("change", { target: cycleSel, isTrusted: true });
seen.cleanCycleSelectDirty = posted[posted.length - 1];
cycleSel.options[0].selected = false;
cycleSel.options[1].selected = true;
fireDoc("change", { target: cycleSel, isTrusted: true });

const cycleEd = makeEditable("A");
fireDoc("focusin", { target: cycleEd, isTrusted: true });
cycleEd.textContent = "B";
fireDoc("input", { target: cycleEd, isTrusted: true });
cycleEd.textContent = "A";
fireDoc("input", { target: cycleEd, isTrusted: true });
cycleEd.textContent = "C";
fireDoc("focusin", { target: cycleEd, isTrusted: true });
cycleEd.textContent = "A";
fireDoc("input", { target: cycleEd, isTrusted: true });
seen.cleanCycleEditableDirty = posted[posted.length - 1];
cycleEd.textContent = "C";
fireDoc("input", { target: cycleEd, isTrusted: true });

const detachedField = makeInput("text", "Original", "Original");
fireDoc("focusin", { target: detachedField, isTrusted: true });
detachedField.value = "Draft";
fireDoc("input", { target: detachedField, isTrusted: true });
detachedField.isConnected = false;
fireDoc("focusout", { target: detachedField, isTrusted: true });
seen.detachedClearsWhileRemoved = posted[posted.length - 1];
detachedField.defaultValue = "Draft";
detachedField.isConnected = true;
fireDoc("focusin", { target: detachedField, isTrusted: true });
seen.reattachedRestoresDirty = posted[posted.length - 1];
detachedField.value = "Original";
fireDoc("input", { target: detachedField, isTrusted: true });
seen.reattachedClearsOnOriginalRevert = posted[posted.length - 1];

const snapSingleForm = makeForm();
const snapSingleOptA = { selected: true, defaultSelected: true, disabled: false };
const snapSingleOptB = { selected: false, defaultSelected: false, disabled: false };
const snapSingleSelect = snapSingleForm.add({
  nodeType: 1, tagName: "SELECT", disabled: false, multiple: false, size: 1, isConnected: true,
  options: [snapSingleOptA, snapSingleOptB],
});
fireDoc("pointerdown", { target: snapSingleSelect, isTrusted: true });
snapSingleOptA.selected = false;
snapSingleOptB.selected = true;
fireDoc("change", { target: snapSingleSelect, isTrusted: true });
snapSingleOptA.defaultSelected = false;
snapSingleOptB.defaultSelected = true;
fireDoc("focusout", { target: snapSingleSelect, isTrusted: true });
seen.selectSingleStaysDirtyAfterDefaultSync = posted[posted.length - 1];
fireDoc("reset", { target: snapSingleForm, isTrusted: true, defaultPrevented: false });
flushTimers();
seen.selectSingleClearsOnReset = posted[posted.length - 1];

const snapMultiForm = makeForm();
const snapMultiOptA = { nodeType: 1, tagName: "OPTION", selected: true, defaultSelected: true, disabled: false };
const snapMultiOptB = { nodeType: 1, tagName: "OPTION", selected: false, defaultSelected: false, disabled: false };
const snapMultiSelect = snapMultiForm.add({
  nodeType: 1, tagName: "SELECT", disabled: false, multiple: true, size: 2, isConnected: true,
  options: [snapMultiOptA, snapMultiOptB],
});
snapMultiOptA.parentElement = snapMultiSelect;
snapMultiOptB.parentElement = snapMultiSelect;
fireDoc("pointerdown", { target: snapMultiOptB, isTrusted: true });
snapMultiOptB.selected = true;
fireDoc("change", { target: snapMultiSelect, isTrusted: true });
snapMultiOptB.defaultSelected = true;
fireDoc("focusout", { target: snapMultiSelect, isTrusted: true });
seen.selectMultiStaysDirtyAfterDefaultSync = posted[posted.length - 1];
fireDoc("reset", { target: snapMultiForm, isTrusted: true, defaultPrevented: false });
flushTimers();
seen.selectMultiClearsOnReset = posted[posted.length - 1];

const crossFormA = makeForm();
const crossFormB = makeForm();
const crossNested = makeInput("text", "Original", "Original");
crossFormA.fields.push(crossNested);
crossFormB.attachExternal(crossNested);
fireDoc("focusin", { target: crossNested, isTrusted: true });
crossNested.value = "Draft in B";
fireDoc("input", { target: crossNested, isTrusted: true });
crossNested.defaultValue = "Draft in B";
fireDoc("reset", { target: crossFormA, isTrusted: true, defaultPrevented: false });
flushTimers();
seen.crossFormResetKeepsNestedDirty = posted[posted.length - 1];
crossNested.value = "Original";
fireDoc("input", { target: crossNested, isTrusted: true });
seen.crossFormNestedClearsOnRevert = posted[posted.length - 1];

const reconnectArea = makeTextarea("", "");
fireDoc("focusin", { target: reconnectArea, isTrusted: true });
reconnectArea.value = "Unfocused draft";
fireDoc("input", { target: reconnectArea, isTrusted: true });
reconnectArea.isConnected = false;
fireDoc("focusout", { target: reconnectArea, isTrusted: true });
seen.reconnectWhileDetached = posted[posted.length - 1];
seen.reconnectObserverActiveWhileDetached = observers.some((obs) => obs.active);
reconnectArea.isConnected = true;
emitMutation([{ addedNodes: [reconnectArea] }]);
flushTimers();
seen.reconnectViaObserver = posted[posted.length - 1];
seen.reconnectObserverActiveAfterReconnect = observers.some((obs) => obs.active);
reconnectArea.isConnected = false;
fireDoc("visibilitychange", { target: document, isTrusted: true });
seen.reconnectWhileDetachedSecond = posted[posted.length - 1];
reconnectArea.isConnected = true;
fireDoc("visibilitychange", { target: document, isTrusted: true });
seen.reconnectViaVisibility = posted[posted.length - 1];
reconnectArea.isConnected = false;
tell("${PageMediaDocument.REFRESH}");
seen.reconnectWhileDetachedThird = posted[posted.length - 1];
reconnectArea.isConnected = true;
tell("${PageMediaDocument.REFRESH}");
seen.reconnectViaRefresh = posted[posted.length - 1];
reconnectArea.value = "";
fireDoc("input", { target: reconnectArea, isTrusted: true });
seen.reconnectClearsOnRevert = posted[posted.length - 1];

const synthForm = makeForm();
const synthField = synthForm.add(makeInput("text", "Prefill", ""));
fireDoc("focusin", { target: synthField, isTrusted: true });
synthField.value = "Draft";
fireDoc("input", { target: synthField, isTrusted: true });
fireDoc("reset", { target: synthForm, isTrusted: false, cancelable: false, defaultPrevented: false });
flushTimers();
seen.syntheticNonCancelableKeepsDirty = posted[posted.length - 1];
fireDoc("reset", { target: synthForm, isTrusted: false, cancelable: true, defaultPrevented: false });
flushTimers();
seen.syntheticUnchangedKeepsDirty = posted[posted.length - 1];
fireDoc("reset", { target: synthForm, isTrusted: false, cancelable: true, defaultPrevented: false });
synthField.value = "";
flushTimers();
seen.realUntrustedResetClears = posted[posted.length - 1];
fireDoc("focusin", { target: synthField, isTrusted: true });
synthField.value = "Prefill";
fireDoc("input", { target: synthField, isTrusted: true });
seen.realUntrustedResetRebases = posted[posted.length - 1];
synthField.value = "";
fireDoc("input", { target: synthField, isTrusted: true });

const movedFormA = makeForm();
const movedFormB = makeForm();
const movedArea = movedFormB.add(makeTextarea("Initial", "Initial"));
fireDoc("focusin", { target: movedArea, isTrusted: true });
movedArea.value = "Moved draft";
fireDoc("input", { target: movedArea, isTrusted: true });
movedArea.defaultValue = "Moved draft";
fireDoc("reset", { target: movedFormA, isTrusted: true, defaultPrevented: false });
movedFormA.add(movedArea);
flushTimers();
seen.deferredResetIgnoresMovedControl = posted[posted.length - 1];
movedArea.value = "Initial";
fireDoc("input", { target: movedArea, isTrusted: true });

const postResetForm = makeForm();
const postResetField = postResetForm.add(makeInput("text", "Seed", "Seed"));
fireDoc("focusin", { target: postResetField, isTrusted: true });
postResetField.value = "Before reset";
fireDoc("input", { target: postResetField, isTrusted: true });
fireDoc("reset", { target: postResetForm, isTrusted: true, defaultPrevented: false });
postResetField.value = "Seed";
postResetField.value = "Post reset draft";
fireDoc("input", { target: postResetField, isTrusted: true });
postResetField.defaultValue = "Post reset draft";
flushTimers();
seen.deferredResetPreservesPostResetEdit = posted[posted.length - 1];
postResetField.value = "Seed";
fireDoc("input", { target: postResetField, isTrusted: true });
seen.deferredResetPostEditClearsOnRevert = posted[posted.length - 1];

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

    @Test
    fun externalAndShadowRadioGroupsRevertCleanly() {
        assertEquals("typedText:1", seen.getString("mixedRadioDirty"))
        assertEquals("typedText:0", seen.getString("mixedRadioReverted"))
        assertEquals("typedText:1", seen.getString("externalRadioDirty"))
        assertEquals("typedText:0", seen.getString("externalRadioReverted"))
        assertEquals("typedText:1", seen.getString("shadowRadioDirty"))
        assertEquals("typedText:0", seen.getString("shadowRadioReverted"))
    }

    @Test
    fun allowedFormResetRebasesPrefilledAndExternalControlsWithoutRebasingEditable() {
        assertEquals("typedText:1", seen.getString("prefillPreventedResetStaysDirty"))
        assertEquals("typedText:0", seen.getString("prefillAllowedResetClears"))
        assertEquals("typedText:1", seen.getString("prefillRetypeAfterResetDirty"))
        assertEquals("typedText:1", seen.getString("editableStaysDirtyOnAllowedReset"))
        assertEquals("typedText:0", seen.getString("editableClearsAfterManualRestore"))
    }

    @Test
    fun cleanCycleRefreshesBaselinesWhileDetachAndReattachPreserveDirtyDrafts() {
        assertEquals("typedText:1", seen.getString("cleanCycleTextDirty"))
        assertEquals("typedText:1", seen.getString("cleanCycleCheckboxDirty"))
        assertEquals("typedText:1", seen.getString("cleanCycleRadioDirty"))
        assertEquals("typedText:1", seen.getString("cleanCycleSelectDirty"))
        assertEquals("typedText:1", seen.getString("cleanCycleEditableDirty"))
        assertEquals("typedText:0", seen.getString("detachedClearsWhileRemoved"))
        assertEquals("typedText:1", seen.getString("reattachedRestoresDirty"))
        assertEquals("typedText:0", seen.getString("reattachedClearsOnOriginalRevert"))
    }

    @Test
    fun selectSnapshotsStayDirtyAcrossDefaultSelectedMutationsAndClearOnReset() {
        assertEquals("typedText:1", seen.getString("selectSingleStaysDirtyAfterDefaultSync"))
        assertEquals("typedText:0", seen.getString("selectSingleClearsOnReset"))
        assertEquals("typedText:1", seen.getString("selectMultiStaysDirtyAfterDefaultSync"))
        assertEquals("typedText:0", seen.getString("selectMultiClearsOnReset"))
    }

    @Test
    fun crossFormResetAndReconnectWithoutFocusPreserveProtection() {
        assertEquals("typedText:1", seen.getString("crossFormResetKeepsNestedDirty"))
        assertEquals("typedText:0", seen.getString("crossFormNestedClearsOnRevert"))
        assertEquals("typedText:0", seen.getString("reconnectWhileDetached"))
        assertTrue(seen.getBoolean("reconnectObserverActiveWhileDetached"))
        assertEquals("typedText:1", seen.getString("reconnectViaObserver"))
        assertFalse(seen.getBoolean("reconnectObserverActiveAfterReconnect"))
        assertEquals("typedText:0", seen.getString("reconnectWhileDetachedSecond"))
        assertEquals("typedText:1", seen.getString("reconnectViaVisibility"))
        assertEquals("typedText:0", seen.getString("reconnectWhileDetachedThird"))
        assertEquals("typedText:1", seen.getString("reconnectViaRefresh"))
        assertEquals("typedText:0", seen.getString("reconnectClearsOnRevert"))
    }

    @Test
    fun syntheticAndDeferredResetsHonorOwnershipAndPostResetEdits() {
        assertEquals("typedText:1", seen.getString("syntheticNonCancelableKeepsDirty"))
        assertEquals("typedText:1", seen.getString("syntheticUnchangedKeepsDirty"))
        assertEquals("typedText:0", seen.getString("realUntrustedResetClears"))
        assertEquals("typedText:1", seen.getString("realUntrustedResetRebases"))
        assertEquals("typedText:1", seen.getString("deferredResetIgnoresMovedControl"))
        assertEquals("typedText:1", seen.getString("deferredResetPreservesPostResetEdit"))
        assertEquals("typedText:0", seen.getString("deferredResetPostEditClearsOnRevert"))
    }
}
