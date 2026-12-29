import ArdiaShell
import Foundation
import Testing
@testable import ArdiaWeb
#if canImport(JavaScriptCore)
import JavaScriptCore
#endif
#if canImport(UIKit) && canImport(WebKit)
import Observation
import Synchronization
import UIKit
import WebKit
#endif

@Suite struct TypedTextModelTests {
  private static let frameA = String(repeating: "a", count: 32)
  private static let frameB = String(repeating: "b", count: 32)

  @Test func `well formed typed text reports parse and hostile payloads are rejected`() {
    #expect(TypedTextReport.parse(["frame": Self.frameA, "dirty": true]) == .state(frame: Self.frameA, isDirty: true))
    #expect(TypedTextReport.parse(["frame": Self.frameA, "dirty": false]) == .state(frame: Self.frameA, isDirty: false))
    #expect(TypedTextReport.parse(["frame": Self.frameA, "prune": true]) == .prune(frame: Self.frameA))
    #expect(TypedTextReport.parse(["frame": Self.frameA, "prune": false]) == nil)
    #expect(TypedTextReport.parse(["frame": Self.frameA, "prune": 1]) == nil)
    #expect(TypedTextReport.parse(["frame": Self.frameA, "prune": "true"]) == nil)
    #expect(TypedTextReport.parse(["frame": Self.frameA, "prune": true, "extra": true]) == nil)
    #expect(TypedTextReport.parse(["frame": Self.frameA, "dirty": true, "prune": true]) == nil)
    #expect(TypedTextReport.parse(["frame": "short", "prune": true]) == nil)
    #expect(TypedTextReport.parse("dirty") == nil)
    #expect(TypedTextReport.parse(["frame": Self.frameA, "dirty": true, "text": "secret"]) == nil)
    #expect(TypedTextReport.parse(["frame": "short", "dirty": true]) == nil)
    #expect(TypedTextReport.parse(["frame": String(repeating: "A", count: 32), "dirty": true]) == nil)
    #expect(TypedTextReport.parse(["frame": String(repeating: "z", count: 32), "dirty": true]) == nil)
    #expect(TypedTextReport.parse(["frame": Self.frameA, "dirty": 1]) == nil)
    #expect(TypedTextReport.parse(["frame": Self.frameA, "dirty": 0]) == nil)
    #expect(TypedTextReport.parse(["frame": Self.frameA, "dirty": "true"]) == nil)
  }

  @Test func `tracker tracks multiple frames enforces frame cap and resets cleanly`() {
    var tracker = TypedTextTracker()
    #expect(!tracker.hasTypedText)
    let firstOn = tracker.apply(.state(frame: Self.frameA, isDirty: true), isMainFrame: true)
    #expect(firstOn)
    #expect(tracker.hasTypedText)
    let repeatOn = tracker.apply(.state(frame: Self.frameA, isDirty: true), isMainFrame: true)
    #expect(!repeatOn)
    let secondOn = tracker.apply(.state(frame: Self.frameB, isDirty: true), isMainFrame: false)
    #expect(!secondOn)
    #expect(tracker.dirtyFrameCount == 2)
    let firstOff = tracker.apply(.state(frame: Self.frameA, isDirty: false), isMainFrame: true)
    #expect(!firstOff)
    #expect(tracker.hasTypedText)
    let secondOff = tracker.apply(.state(frame: Self.frameB, isDirty: false), isMainFrame: false)
    #expect(secondOff)
    #expect(!tracker.hasTypedText)
    let emptyReset = tracker.reset()
    #expect(!emptyReset)

    for index in 0..<(TypedTextTracker.maxFrames + 10) {
      let token = String(format: "%032x", index)
      _ = tracker.apply(.state(frame: token, isDirty: true), isMainFrame: false)
    }
    #expect(tracker.dirtySubframeCount == TypedTextTracker.maxFrames)
    let filledReset = tracker.reset()
    #expect(filledReset)
    #expect(!tracker.hasTypedText)
    #expect(tracker.dirtyFrameCount == 0)
  }

  @Test func `main frame dirty lane is never blocked or displaced by subframe cap`() {
    var tracker = TypedTextTracker()
    for index in 0..<TypedTextTracker.maxFrames {
      let token = String(format: "%032x", index)
      _ = tracker.apply(.state(frame: token, isDirty: true), isMainFrame: false)
    }
    #expect(tracker.dirtySubframeCount == TypedTextTracker.maxFrames)
    let mainOn = tracker.apply(.state(frame: Self.frameA, isDirty: true), isMainFrame: true)
    #expect(!mainOn)
    #expect(tracker.dirtyFrameCount == TypedTextTracker.maxFrames + 1)

    for index in 0..<TypedTextTracker.maxFrames {
      let token = String(format: "%032x", index)
      let subOff = tracker.apply(.state(frame: token, isDirty: false), isMainFrame: false)
      #expect(!subOff)
    }
    #expect(tracker.dirtySubframeCount == 0)
    #expect(tracker.hasTypedText)
    let mainOff = tracker.apply(.state(frame: Self.frameA, isDirty: false), isMainFrame: true)
    #expect(mainOff)
    #expect(!tracker.hasTypedText)
  }

  @Test func `subframe cap overflow stays protected after tracked subframes clear until reset`() {
    var tracker = TypedTextTracker()
    for index in 0..<(TypedTextTracker.maxFrames + 1) {
      let token = String(format: "%032x", index)
      _ = tracker.apply(.state(frame: token, isDirty: true), isMainFrame: false)
    }
    #expect(tracker.dirtySubframeCount == TypedTextTracker.maxFrames)
    for index in 0..<TypedTextTracker.maxFrames {
      let token = String(format: "%032x", index)
      let subOff = tracker.apply(.state(frame: token, isDirty: false), isMainFrame: false)
      #expect(!subOff)
    }
    #expect(tracker.dirtySubframeCount == 0)
    #expect(tracker.hasTypedText)
    let cleared = tracker.reset()
    #expect(cleared)
    #expect(!tracker.hasTypedText)
  }
}

#if canImport(JavaScriptCore)
@Suite struct TypedTextScriptTests {
  private static let harness = """
    var posted = [];
    var docListeners = {};
    var winListeners = {};
    var nextTimerId = 1;
    var timers = [];
    var observers = [];
    var docRadios = [];
    var crypto = {
      getRandomValues: function (arr) {
        for (var i = 0; i < arr.length; i++) { arr[i] = (i * 17 + 3) & 255; }
        return arr;
      }
    };
    function MutationObserver(cb) {
      this.cb = cb;
      this.active = false;
      this.observeCount = 0;
      this.disconnectCount = 0;
      observers.push(this);
    }
    MutationObserver.prototype.observe = function () { this.active = true; this.observeCount += 1; };
    MutationObserver.prototype.disconnect = function () { this.active = false; this.disconnectCount += 1; };
    function emitMutation(records) {
      observers.slice().forEach(function (obs) { if (obs.active) { obs.cb(records); } });
    }
    var document = {
      addEventListener: function (type, fn) {
        (docListeners[type] = docListeners[type] || []).push(fn);
      },
      querySelectorAll: function (sel) {
        if (sel !== 'input[type="radio"]') { return []; }
        return docRadios.filter(function (el) { return el.isConnected !== false; });
      }
    };
    var window = {
      webkit: {
        messageHandlers: {
          ardiaTypedText: {
            postMessage: function (body) { posted.push(body); }
          }
        }
      },
      addEventListener: function (type, fn) {
        (winListeners[type] = winListeners[type] || []).push(fn);
      }
    };
    function setTimeout(fn) {
      var id = nextTimerId++;
      timers.push({ id: id, fn: fn, cleared: false });
      return id;
    }
    function clearTimeout(id) {
      for (var i = 0; i < timers.length; i++) {
        if (timers[i].id === id) { timers[i].cleared = true; }
      }
    }
    function flushTimers() {
      while (timers.length) {
        var entry = timers.shift();
        if (!entry.cleared) { entry.fn(); }
      }
    }
    function fireDoc(type, event) { (docListeners[type] || []).forEach(function (fn) { fn(event); }); }
    function fireWin(type, event) { (winListeners[type] || []).forEach(function (fn) { fn(event); }); }
    function makeForm() {
      var fields = [];
      var elements = [];
      return {
        nodeType: 1, tagName: 'FORM', fields: fields, elements: elements,
        contains: function (el) { return fields.indexOf(el) >= 0; },
        querySelectorAll: function (sel) {
          if (sel !== 'input[type="radio"]') { return []; }
          return fields.filter(function (el) { return el.tagName === 'INPUT' && el.type === 'radio' && el.isConnected !== false; });
        },
        add: function (el) { el.form = this; fields.push(el); elements.push(el); return el; },
        attachExternal: function (el) { el.form = this; elements.push(el); return el; }
      };
    }
    function makeInput(type, value, defaultValue) {
      return {
        nodeType: 1, tagName: 'INPUT', type: type,
        value: value || '', defaultValue: defaultValue || '',
        checked: false, defaultChecked: false, disabled: false, readOnly: false, isConnected: true
      };
    }
    function makeRadio(name, checked, defaultChecked, root) {
      var el = makeInput('radio', '', '');
      el.name = name;
      el.checked = !!checked;
      el.defaultChecked = !!defaultChecked;
      el.getRootNode = function () { return root || document; };
      if (!root) { docRadios.push(el); }
      return el;
    }
    function makeTextarea(value, defaultValue) {
      return {
        nodeType: 1, tagName: 'TEXTAREA',
        value: value || '', defaultValue: defaultValue || '',
        disabled: false, readOnly: false, isConnected: true
      };
    }
    function makeSelect() {
      return {
        nodeType: 1, tagName: 'SELECT', disabled: false, isConnected: true,
        options: [{ selected: true, defaultSelected: true }, { selected: false, defaultSelected: false }]
      };
    }
    function makeEditable(text) {
      return { nodeType: 1, tagName: 'DIV', isContentEditable: true, textContent: text || '', isConnected: true };
    }
    """

  private func context() throws -> JSContext {
    let context = try #require(JSContext())
    context.evaluateScript(Self.harness)
    context.evaluateScript(TypedTextScript.source)
    #expect(context.exception == nil)
    return context
  }

  @Test func `programmatic mutations and excluded input types never report dirty`() throws {
    let context = try context()
    context.evaluateScript("""
      var text = makeInput('text', 'filled', '');
      fireDoc('input', { target: text, isTrusted: false });
      ['hidden', 'password', 'submit', 'button', 'reset', 'image', 'file'].forEach(function (type) {
        var el = makeInput(type, 'secret', '');
        fireDoc('input', { target: el, isTrusted: true });
      });
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("posted.length").toInt32() == 0)
  }

  @Test func `form controls report dirty when typed and clean when reverted to default`() throws {
    let context = try context()
    context.evaluateScript("""
      var input = makeInput('text', '', '');
      input.value = 'Draft';
      fireDoc('input', { target: input, isTrusted: true });
      input.value = 'Draft more';
      fireDoc('input', { target: input, isTrusted: true });
      input.value = '';
      fireDoc('input', { target: input, isTrusted: true });

      var area = makeTextarea('', '');
      area.value = 'Paragraph';
      fireDoc('input', { target: area, isTrusted: true });
      area.value = '';
      fireDoc('input', { target: area, isTrusted: true });

      var select = makeSelect();
      select.options[0].selected = false;
      select.options[1].selected = true;
      fireDoc('change', { target: select, isTrusted: true });
      select.options[0].selected = true;
      select.options[1].selected = false;
      fireDoc('change', { target: select, isTrusted: true });

      var check = makeInput('checkbox', '', '');
      check.checked = true;
      fireDoc('change', { target: check, isTrusted: true });
      check.checked = false;
      fireDoc('change', { target: check, isTrusted: true });
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("posted.map(function (m) { return m.dirty; }).join(',')").toString() == "true,false,true,false,true,false,true,false")
    #expect(context.evaluateScript("posted.every(function (m) { return Object.keys(m).length === 2 && /^[a-f0-9]{32}$/.test(m.frame) && typeof m.dirty === 'boolean'; })").toBool())
  }

  @Test func `contentEditable drafts stay dirty across blur and clear when emptied`() throws {
    let context = try context()
    context.evaluateScript("""
      var root = makeEditable('Template');
      var child = { nodeType: 1, tagName: 'P', isContentEditable: true, parentElement: root, isConnected: true };
      fireDoc('focusin', { target: child, isTrusted: true });
      root.textContent = 'Template edited';
      fireDoc('input', { target: child, isTrusted: true });
      fireDoc('focusout', { target: child, isTrusted: true });
      fireDoc('visibilitychange', { target: document, isTrusted: true });
      var afterBlur = posted[posted.length - 1].dirty;
      fireDoc('focusin', { target: child, isTrusted: true });
      root.textContent = 'Template';
      fireDoc('input', { target: child, isTrusted: true });
      var afterRevert = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("afterBlur").toBool())
    #expect(!context.evaluateScript("afterRevert").toBool())
  }

  @Test func `form submit reset and pagehide handle dirty state cleanly`() throws {
    let context = try context()
    context.evaluateScript("""
      var formA = makeForm();
      var fieldA = formA.add(makeInput('search', '', ''));
      fieldA.value = 'query';
      fireDoc('input', { target: fieldA, isTrusted: true });
      fireDoc('submit', { target: formA, isTrusted: true, defaultPrevented: false });
      flushTimers();
      var afterUnpreventedPopulatedSubmit = posted[posted.length - 1].dirty;
      fieldA.value = '';
      fireDoc('submit', { target: formA, isTrusted: true, defaultPrevented: false });
      flushTimers();
      var afterSubmitClearedField = posted[posted.length - 1].dirty;

      var formC = makeForm();
      var fieldC = formC.add(makeInput('text', '', ''));
      fieldC.value = 'typed';
      fireDoc('input', { target: fieldC, isTrusted: true });
      fireDoc('reset', { target: formC, isTrusted: true, defaultPrevented: false });
      fieldC.value = '';
      flushTimers();
      var afterReset = posted[posted.length - 1].dirty;

      var formD = makeForm();
      var editableD = formD.add(makeEditable('Original'));
      fireDoc('focusin', { target: editableD, isTrusted: true });
      editableD.textContent = 'kept draft';
      fireDoc('input', { target: editableD, isTrusted: true });
      fireDoc('reset', { target: formD, isTrusted: true, defaultPrevented: false });
      flushTimers();
      var afterAllowedResetUntouchedEditable = posted[posted.length - 1].dirty;
      fireDoc('reset', { target: formD, isTrusted: true, defaultPrevented: false });
      editableD.textContent = 'Original';
      flushTimers();
      var afterAllowedResetRestoredEditable = posted[posted.length - 1].dirty;

      var formE = makeForm();
      var editableE = formE.add(makeEditable(''));
      fireDoc('focusin', { target: editableE, isTrusted: true });
      editableE.textContent = 'kept on prevented reset';
      fireDoc('input', { target: editableE, isTrusted: true });
      fireDoc('reset', { target: formE, isTrusted: true, defaultPrevented: true });
      flushTimers();
      var afterPreventedReset = posted[posted.length - 1].dirty;
      editableE.textContent = '';
      fireDoc('input', { target: editableE, isTrusted: true });

      var repeatField = makeInput('text', '', '');
      repeatField.value = 'chat';
      fireDoc('input', { target: repeatField, isTrusted: true });
      var timersBeforeRepeat = timers.length;
      fireDoc('keydown', { target: repeatField, key: 'Enter', isTrusted: true, repeat: true });
      var timersAfterRepeat = timers.length;
      repeatField.value = '';
      fireDoc('input', { target: repeatField, isTrusted: true });

      var fieldD = makeInput('text', '', '');
      fieldD.value = 'cached';
      fireDoc('input', { target: fieldD, isTrusted: true });
      fireWin('pagehide', { persisted: true });
      var afterHide = posted[posted.length - 1].dirty;
      fireWin('pageshow', { persisted: true });
      var afterRestore = posted[posted.length - 1].dirty;
      fireWin('pagehide', { persisted: false });
      var afterUnload = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("afterUnpreventedPopulatedSubmit").toBool())
    #expect(!context.evaluateScript("afterSubmitClearedField").toBool())
    #expect(!context.evaluateScript("afterReset").toBool())
    #expect(context.evaluateScript("afterAllowedResetUntouchedEditable").toBool())
    #expect(!context.evaluateScript("afterAllowedResetRestoredEditable").toBool())
    #expect(context.evaluateScript("afterPreventedReset").toBool())
    #expect(context.evaluateScript("timersBeforeRepeat === timersAfterRepeat").toBool())
    #expect(!context.evaluateScript("afterHide").toBool())
    #expect(context.evaluateScript("afterRestore").toBool())
    #expect(!context.evaluateScript("afterUnload").toBool())
  }

  @Test func `deferred submit keeps populated drafts and clears when fields clear remove or pagehide`() throws {
    let context = try context()
    context.evaluateScript("""
      var form = makeForm();
      var field = form.add(makeInput('text', '', ''));
      field.value = 'invalid draft';
      fireDoc('input', { target: field, isTrusted: true });
      var preventedKeep = { target: form, isTrusted: true, defaultPrevented: false };
      fireDoc('submit', preventedKeep);
      preventedKeep.defaultPrevented = true;
      flushTimers();
      var afterPreventedKeep = posted[posted.length - 1].dirty;

      var preventedClear = { target: form, isTrusted: true, defaultPrevented: false };
      fireDoc('submit', preventedClear);
      preventedClear.defaultPrevented = true;
      field.value = '';
      flushTimers();
      var afterPreventedClear = posted[posted.length - 1].dirty;

      var formRemoved = makeForm();
      var removedField = formRemoved.add(makeTextarea('', ''));
      removedField.value = 'spa comment';
      fireDoc('input', { target: removedField, isTrusted: true });
      var preventedRemove = { target: formRemoved, isTrusted: true, defaultPrevented: false };
      fireDoc('submit', preventedRemove);
      preventedRemove.defaultPrevented = true;
      removedField.isConnected = false;
      flushTimers();
      var afterPreventedRemove = posted[posted.length - 1].dirty;

      var targetBlankForm = makeForm();
      var targetBlankField = targetBlankForm.add(makeInput('text', '', ''));
      targetBlankField.value = 'submitted elsewhere';
      fireDoc('input', { target: targetBlankField, isTrusted: true });
      fireDoc('submit', { target: targetBlankForm, isTrusted: true, defaultPrevented: false });
      flushTimers();
      var afterUnpreventedSubmit = posted[posted.length - 1].dirty;
      fireWin('pagehide', { persisted: false });
      var afterSubmitPagehide = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("afterPreventedKeep").toBool())
    #expect(!context.evaluateScript("afterPreventedClear").toBool())
    #expect(!context.evaluateScript("afterPreventedRemove").toBool())
    #expect(context.evaluateScript("afterUnpreventedSubmit").toBool())
    #expect(!context.evaluateScript("afterSubmitPagehide").toBool())
  }

  @Test func `disabling or setting readOnly on tracked drafts preserves protection until reverted`() throws {
    let context = try context()
    context.evaluateScript("""
      var preDisabled = makeInput('text', 'ignored', '');
      preDisabled.disabled = true;
      fireDoc('input', { target: preDisabled, isTrusted: true });
      var preReadOnly = makeTextarea('ignored', '');
      preReadOnly.readOnly = true;
      fireDoc('input', { target: preReadOnly, isTrusted: true });
      var ignoredCount = posted.length;

      var input = makeInput('text', '', '');
      input.value = 'saving draft';
      fireDoc('input', { target: input, isTrusted: true });
      input.disabled = true;
      fireDoc('focusout', { target: input, isTrusted: true });
      var afterDisabled = posted[posted.length - 1].dirty;
      input.disabled = false;
      input.readOnly = true;
      fireDoc('visibilitychange', { target: document, isTrusted: true });
      var afterReadOnly = posted[posted.length - 1].dirty;
      input.readOnly = false;
      fireDoc('focusout', { target: input, isTrusted: true });
      var afterReenabled = posted[posted.length - 1].dirty;
      input.value = '';
      fireDoc('input', { target: input, isTrusted: true });
      var afterReverted = posted[posted.length - 1].dirty;

      var editable = makeEditable('Base');
      fireDoc('focusin', { target: editable, isTrusted: true });
      editable.textContent = 'Base draft';
      fireDoc('input', { target: editable, isTrusted: true });
      editable.isContentEditable = false;
      fireDoc('focusout', { target: editable, isTrusted: true });
      var afterEditableLocked = posted[posted.length - 1].dirty;
      editable.textContent = 'Base';
      fireDoc('focusout', { target: editable, isTrusted: true });
      var afterEditableReverted = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("ignoredCount").toInt32() == 0)
    #expect(context.evaluateScript("afterDisabled").toBool())
    #expect(context.evaluateScript("afterReadOnly").toBool())
    #expect(context.evaluateScript("afterReenabled").toBool())
    #expect(!context.evaluateScript("afterReverted").toBool())
    #expect(context.evaluateScript("afterEditableLocked").toBool())
    #expect(!context.evaluateScript("afterEditableReverted").toBool())
  }

  @Test func `implicit default select compares against first enabled option across revert and reset`() throws {
    let context = try context()
    context.evaluateScript("""
      var disabledGroup = { nodeType: 1, tagName: 'OPTGROUP', disabled: true };
      var optGroupDisabled = { selected: false, defaultSelected: false, disabled: false, parentElement: disabledGroup };
      var optDisabled = { selected: false, defaultSelected: false, disabled: true };
      var optDefault = { selected: true, defaultSelected: false, disabled: false };
      var optSecond = { selected: false, defaultSelected: false, disabled: false };
      var form = makeForm();
      var select = form.add({
        nodeType: 1, tagName: 'SELECT', disabled: false, multiple: false, size: 1, isConnected: true,
        options: [optGroupDisabled, optDisabled, optDefault, optSecond]
      });

      optDefault.selected = false;
      optSecond.selected = true;
      fireDoc('change', { target: select, isTrusted: true });
      var afterChange = posted[posted.length - 1].dirty;

      optSecond.selected = false;
      optDefault.selected = true;
      fireDoc('change', { target: select, isTrusted: true });
      var afterRevert = posted[posted.length - 1].dirty;

      optDefault.selected = false;
      optSecond.selected = true;
      fireDoc('change', { target: select, isTrusted: true });
      var beforeReset = posted[posted.length - 1].dirty;
      fireDoc('reset', { target: form, isTrusted: true, defaultPrevented: false });
      optSecond.selected = false;
      optDefault.selected = true;
      flushTimers();
      var afterReset = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("afterChange").toBool())
    #expect(!context.evaluateScript("afterRevert").toBool())
    #expect(context.evaluateScript("beforeReset").toBool())
    #expect(!context.evaluateScript("afterReset").toBool())
  }

  @Test func `implicit default select keeps initial baseline when original option becomes disabled`() throws {
    let context = try context()
    context.evaluateScript("""
      var optA = { selected: true, defaultSelected: false, disabled: false };
      var optB = { selected: false, defaultSelected: false, disabled: false };
      var select = {
        nodeType: 1, tagName: 'SELECT', disabled: false, multiple: false, size: 1, isConnected: true,
        options: [optA, optB]
      };
      fireDoc('focusin', { target: select, isTrusted: true });
      optA.selected = false;
      optB.selected = true;
      fireDoc('change', { target: select, isTrusted: true });
      var afterSelectB = posted[posted.length - 1].dirty;

      optA.disabled = true;
      fireDoc('focusout', { target: select, isTrusted: true });
      var afterDisableABlur = posted[posted.length - 1].dirty;

      optA.disabled = false;
      optB.selected = false;
      optA.selected = true;
      fireDoc('change', { target: select, isTrusted: true });
      var afterRevertA = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("afterSelectB").toBool())
    #expect(context.evaluateScript("afterDisableABlur").toBool())
    #expect(!context.evaluateScript("afterRevertA").toBool())
  }

  @Test func `tracked field overflow past 256 stays dirty until non persisted pagehide`() throws {
    let context = try context()
    context.evaluateScript("""
      var fields = [];
      for (var i = 0; i < 257; i++) {
        var f = makeInput('text', 'v' + i, '');
        fields.push(f);
        fireDoc('input', { target: f, isTrusted: true });
      }
      for (var j = 0; j < 256; j++) {
        fields[j].value = '';
        fireDoc('input', { target: fields[j], isTrusted: true });
      }
      var afterClearingFirst256 = posted[posted.length - 1].dirty;
      fireWin('pagehide', { persisted: false });
      var afterUnload = posted[posted.length - 1].dirty;
      fireWin('pageshow', { persisted: true });
      var afterPageshow = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("afterClearingFirst256").toBool())
    #expect(!context.evaluateScript("afterUnload").toBool())
    #expect(!context.evaluateScript("afterPageshow").toBool())
  }

  @Test func `form control baselines stay stable across defaultValue defaultChecked mutations and refocus`() throws {
    let context = try context()
    context.evaluateScript("""
      var form = makeForm();
      var input = form.add(makeInput('text', 'Initial', 'Initial'));
      fireDoc('focusin', { target: input, isTrusted: true });
      input.value = 'Initial edited';
      fireDoc('input', { target: input, isTrusted: true });
      input.defaultValue = input.value;
      fireDoc('focusout', { target: input, isTrusted: true });
      fireDoc('focusin', { target: input, isTrusted: true });
      fireDoc('focusout', { target: input, isTrusted: true });
      var textStaysDirtyAfterDefaultSync = posted[posted.length - 1].dirty;
      input.value = 'Initial';
      fireDoc('input', { target: input, isTrusted: true });
      var textClearsOnRevert = posted[posted.length - 1].dirty;

      var resetForm = makeForm();
      var resetField = resetForm.add(makeInput('text', 'Seed', 'Seed'));
      fireDoc('focusin', { target: resetField, isTrusted: true });
      resetField.value = 'Seed changed';
      fireDoc('input', { target: resetField, isTrusted: true });
      fireDoc('reset', { target: resetForm, isTrusted: true, defaultPrevented: false });
      resetField.value = resetField.defaultValue;
      flushTimers();
      var resetClearsStableField = posted[posted.length - 1].dirty;

      var check = makeInput('checkbox', '', '');
      check.checked = true;
      check.defaultChecked = false;
      fireDoc('pointerdown', { target: check, isTrusted: true });
      check.checked = false;
      fireDoc('change', { target: check, isTrusted: true });
      var precheckedUncheckDirty = posted[posted.length - 1].dirty;
      check.defaultChecked = check.checked;
      fireDoc('pointerdown', { target: check, isTrusted: true });
      fireDoc('focusout', { target: check, isTrusted: true });
      var checkboxStaysDirtyAfterDefaultSync = posted[posted.length - 1].dirty;
      check.checked = true;
      fireDoc('change', { target: check, isTrusted: true });
      var checkboxClearsOnRevert = posted[posted.length - 1].dirty;

      var syntheticText = makeInput('text', '', '');
      syntheticText.value = 'typed without focus';
      fireDoc('input', { target: syntheticText, isTrusted: true });
      syntheticText.defaultValue = syntheticText.value;
      fireDoc('focusout', { target: syntheticText, isTrusted: true });
      var syntheticTextStaysDirty = posted[posted.length - 1].dirty;
      syntheticText.value = '';
      fireDoc('input', { target: syntheticText, isTrusted: true });
      var syntheticTextClears = posted[posted.length - 1].dirty;

      var syntheticCheck = makeInput('checkbox', '', '');
      syntheticCheck.checked = true;
      fireDoc('change', { target: syntheticCheck, isTrusted: true });
      syntheticCheck.defaultChecked = true;
      fireDoc('focusout', { target: syntheticCheck, isTrusted: true });
      var syntheticCheckStaysDirty = posted[posted.length - 1].dirty;
      syntheticCheck.checked = false;
      fireDoc('change', { target: syntheticCheck, isTrusted: true });
      var syntheticCheckClears = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("textStaysDirtyAfterDefaultSync").toBool())
    #expect(!context.evaluateScript("textClearsOnRevert").toBool())
    #expect(!context.evaluateScript("resetClearsStableField").toBool())
    #expect(context.evaluateScript("precheckedUncheckDirty").toBool())
    #expect(context.evaluateScript("checkboxStaysDirtyAfterDefaultSync").toBool())
    #expect(!context.evaluateScript("checkboxClearsOnRevert").toBool())
    #expect(context.evaluateScript("syntheticTextStaysDirty").toBool())
    #expect(!context.evaluateScript("syntheticTextClears").toBool())
    #expect(context.evaluateScript("syntheticCheckStaysDirty").toBool())
    #expect(!context.evaluateScript("syntheticCheckClears").toBool())
  }

  @Test func `contentEditable preserves meaningful whitespace edits while treating empty fillers as clean`() throws {
    let context = try context()
    context.evaluateScript("""
      var word = makeEditable('Hello');
      fireDoc('focusin', { target: word, isTrusted: true });
      word.textContent = ' Hello';
      fireDoc('input', { target: word, isTrusted: true });
      var leadingSpaceDirty = posted[posted.length - 1].dirty;
      word.textContent = 'Hello';
      fireDoc('input', { target: word, isTrusted: true });
      var leadingSpaceReverted = posted[posted.length - 1].dirty;
      word.textContent = 'Hello ';
      fireDoc('input', { target: word, isTrusted: true });
      var trailingSpaceDirty = posted[posted.length - 1].dirty;
      word.textContent = 'Hello';
      fireDoc('input', { target: word, isTrusted: true });
      var trailingSpaceReverted = posted[posted.length - 1].dirty;

      var phrase = makeEditable('Hello world');
      fireDoc('focusin', { target: phrase, isTrusted: true });
      phrase.textContent = 'Hello\\u00a0world';
      fireDoc('input', { target: phrase, isTrusted: true });
      var nbspEditDirty = posted[posted.length - 1].dirty;
      phrase.textContent = 'Hello world';
      fireDoc('input', { target: phrase, isTrusted: true });
      var nbspEditReverted = posted[posted.length - 1].dirty;

      var emptyEditor = makeEditable('');
      fireDoc('focusin', { target: emptyEditor, isTrusted: true });
      emptyEditor.textContent = 'Draft';
      fireDoc('input', { target: emptyEditor, isTrusted: true });
      emptyEditor.textContent = '\\n';
      fireDoc('input', { target: emptyEditor, isTrusted: true });
      var clearedToBreakClean = posted[posted.length - 1].dirty;
      emptyEditor.textContent = 'Draft';
      fireDoc('input', { target: emptyEditor, isTrusted: true });
      emptyEditor.textContent = '\\u00a0';
      fireDoc('input', { target: emptyEditor, isTrusted: true });
      var clearedToNbspClean = posted[posted.length - 1].dirty;
      emptyEditor.textContent = 'Draft';
      fireDoc('input', { target: emptyEditor, isTrusted: true });
      emptyEditor.textContent = '\\u200b';
      fireDoc('input', { target: emptyEditor, isTrusted: true });
      var clearedToZwspClean = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("leadingSpaceDirty").toBool())
    #expect(!context.evaluateScript("leadingSpaceReverted").toBool())
    #expect(context.evaluateScript("trailingSpaceDirty").toBool())
    #expect(!context.evaluateScript("trailingSpaceReverted").toBool())
    #expect(context.evaluateScript("nbspEditDirty").toBool())
    #expect(!context.evaluateScript("nbspEditReverted").toBool())
    #expect(!context.evaluateScript("clearedToBreakClean").toBool())
    #expect(!context.evaluateScript("clearedToNbspClean").toBool())
    #expect(!context.evaluateScript("clearedToZwspClean").toBool())
  }

  @Test func `radio groups spanning external form controls and shadow roots revert cleanly`() throws {
    let context = try context()
    context.evaluateScript("""
      var mixedForm = makeForm();
      var mixedA = mixedForm.add(makeRadio('mixed', true, true));
      var mixedB = mixedForm.attachExternal(makeRadio('mixed', false, false));
      fireDoc('pointerdown', { target: mixedB, isTrusted: true });
      mixedA.checked = false;
      mixedB.checked = true;
      fireDoc('change', { target: mixedB, isTrusted: true });
      var mixedAfterSelectB = posted[posted.length - 1].dirty;
      fireDoc('pointerdown', { target: mixedA, isTrusted: true });
      mixedB.checked = false;
      mixedA.checked = true;
      fireDoc('change', { target: mixedA, isTrusted: true });
      var mixedAfterRevertA = posted[posted.length - 1].dirty;

      var extForm = makeForm();
      var extA = extForm.attachExternal(makeRadio('ext', true, false));
      var extB = extForm.attachExternal(makeRadio('ext', false, false));
      fireDoc('pointerdown', { target: extB, isTrusted: true });
      extA.checked = false;
      extB.checked = true;
      fireDoc('change', { target: extB, isTrusted: true });
      var extAfterSelectB = posted[posted.length - 1].dirty;
      fireDoc('pointerdown', { target: extA, isTrusted: true });
      extB.checked = false;
      extA.checked = true;
      fireDoc('change', { target: extA, isTrusted: true });
      var extAfterRevertA = posted[posted.length - 1].dirty;

      var shadowRadios = [];
      var shadowRoot = {
        querySelectorAll: function (sel) {
          if (sel !== 'input[type="radio"]') { return []; }
          return shadowRadios.filter(function (el) { return el.isConnected !== false; });
        }
      };
      var shadowA = makeRadio('shadow', true, true, shadowRoot);
      var shadowB = makeRadio('shadow', false, false, shadowRoot);
      shadowRadios.push(shadowA, shadowB);
      fireDoc('pointerdown', { target: shadowB, isTrusted: true });
      shadowA.checked = false;
      shadowB.checked = true;
      fireDoc('change', { target: shadowB, isTrusted: true });
      var shadowAfterSelectB = posted[posted.length - 1].dirty;
      fireDoc('pointerdown', { target: shadowA, isTrusted: true });
      shadowB.checked = false;
      shadowA.checked = true;
      fireDoc('change', { target: shadowA, isTrusted: true });
      var shadowAfterRevertA = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("mixedAfterSelectB").toBool())
    #expect(!context.evaluateScript("mixedAfterRevertA").toBool())
    #expect(context.evaluateScript("extAfterSelectB").toBool())
    #expect(!context.evaluateScript("extAfterRevertA").toBool())
    #expect(context.evaluateScript("shadowAfterSelectB").toBool())
    #expect(!context.evaluateScript("shadowAfterRevertA").toBool())
  }

  @Test func `allowed form reset rebases prefilled and external controls while prevented reset and contentEditable stay dirty`() throws {
    let context = try context()
    context.evaluateScript("""
      var form = makeForm();
      var prefilled = form.add(makeInput('text', 'Prefill', ''));
      var external = form.attachExternal(makeInput('text', 'ExtPrefill', ''));
      fireDoc('focusin', { target: prefilled, isTrusted: true });
      prefilled.value = 'Prefill edited';
      fireDoc('input', { target: prefilled, isTrusted: true });
      fireDoc('focusin', { target: external, isTrusted: true });
      external.value = 'ExtPrefill edited';
      fireDoc('input', { target: external, isTrusted: true });

      var preventedReset = { target: form, isTrusted: true, defaultPrevented: false };
      fireDoc('reset', preventedReset);
      preventedReset.defaultPrevented = true;
      flushTimers();
      var afterPreventedReset = posted[posted.length - 1].dirty;

      fireDoc('reset', { target: form, isTrusted: true, defaultPrevented: false });
      prefilled.value = '';
      external.value = '';
      flushTimers();
      var afterAllowedReset = posted[posted.length - 1].dirty;

      fireDoc('focusin', { target: prefilled, isTrusted: true });
      prefilled.value = 'Prefill';
      fireDoc('input', { target: prefilled, isTrusted: true });
      var afterRetypeOldPrefill = posted[posted.length - 1].dirty;
      prefilled.value = '';
      fireDoc('input', { target: prefilled, isTrusted: true });

      var formEditable = makeForm();
      var inputInForm = formEditable.add(makeInput('text', 'Seed', ''));
      var editableInForm = formEditable.add(makeEditable('Note'));
      fireDoc('focusin', { target: inputInForm, isTrusted: true });
      inputInForm.value = 'Seed edited';
      fireDoc('input', { target: inputInForm, isTrusted: true });
      fireDoc('focusin', { target: editableInForm, isTrusted: true });
      editableInForm.textContent = 'Note edited';
      fireDoc('input', { target: editableInForm, isTrusted: true });
      fireDoc('reset', { target: formEditable, isTrusted: true, defaultPrevented: false });
      inputInForm.value = '';
      flushTimers();
      var editableStaysDirtyOnAllowedReset = posted[posted.length - 1].dirty;
      editableInForm.textContent = 'Note';
      fireDoc('input', { target: editableInForm, isTrusted: true });
      var editableClearsAfterRestore = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("afterPreventedReset").toBool())
    #expect(!context.evaluateScript("afterAllowedReset").toBool())
    #expect(context.evaluateScript("afterRetypeOldPrefill").toBool())
    #expect(context.evaluateScript("editableStaysDirtyOnAllowedReset").toBool())
    #expect(!context.evaluateScript("editableClearsAfterRestore").toBool())
  }

  @Test func `clean cycle refreshes baselines across controls while detach and reattach preserve dirty drafts`() throws {
    let context = try context()
    context.evaluateScript("""
      var txt = makeInput('text', 'A', 'A');
      fireDoc('focusin', { target: txt, isTrusted: true });
      txt.value = 'B';
      fireDoc('input', { target: txt, isTrusted: true });
      txt.value = 'A';
      fireDoc('input', { target: txt, isTrusted: true });
      txt.value = 'C';
      txt.defaultValue = 'C';
      fireDoc('focusin', { target: txt, isTrusted: true });
      txt.value = 'A';
      fireDoc('input', { target: txt, isTrusted: true });
      var textCleanCycleDirty = posted[posted.length - 1].dirty;
      txt.value = 'C';
      fireDoc('input', { target: txt, isTrusted: true });

      var chk = makeInput('checkbox', '', '');
      chk.checked = false;
      chk.defaultChecked = false;
      fireDoc('pointerdown', { target: chk, isTrusted: true });
      chk.checked = true;
      fireDoc('change', { target: chk, isTrusted: true });
      chk.checked = false;
      fireDoc('change', { target: chk, isTrusted: true });
      chk.checked = true;
      chk.defaultChecked = true;
      fireDoc('pointerdown', { target: chk, isTrusted: true });
      chk.checked = false;
      fireDoc('change', { target: chk, isTrusted: true });
      var checkboxCleanCycleDirty = posted[posted.length - 1].dirty;
      chk.checked = true;
      fireDoc('change', { target: chk, isTrusted: true });

      var radA = makeRadio('cycle', true, true);
      var radB = makeRadio('cycle', false, false);
      fireDoc('pointerdown', { target: radB, isTrusted: true });
      radA.checked = false;
      radB.checked = true;
      fireDoc('change', { target: radB, isTrusted: true });
      fireDoc('pointerdown', { target: radA, isTrusted: true });
      radB.checked = false;
      radA.checked = true;
      fireDoc('change', { target: radA, isTrusted: true });
      radA.checked = false;
      radA.defaultChecked = false;
      radB.checked = true;
      radB.defaultChecked = true;
      fireDoc('pointerdown', { target: radA, isTrusted: true });
      radB.checked = false;
      radA.checked = true;
      fireDoc('change', { target: radA, isTrusted: true });
      var radioCleanCycleDirty = posted[posted.length - 1].dirty;
      radA.checked = false;
      radB.checked = true;
      fireDoc('change', { target: radB, isTrusted: true });

      var sel = makeSelect();
      fireDoc('pointerdown', { target: sel, isTrusted: true });
      sel.options[0].selected = false;
      sel.options[1].selected = true;
      fireDoc('change', { target: sel, isTrusted: true });
      sel.options[1].selected = false;
      sel.options[0].selected = true;
      fireDoc('change', { target: sel, isTrusted: true });
      sel.options[0].selected = false;
      sel.options[0].defaultSelected = false;
      sel.options[1].selected = true;
      sel.options[1].defaultSelected = true;
      fireDoc('pointerdown', { target: sel, isTrusted: true });
      sel.options[1].selected = false;
      sel.options[0].selected = true;
      fireDoc('change', { target: sel, isTrusted: true });
      var selectCleanCycleDirty = posted[posted.length - 1].dirty;
      sel.options[0].selected = false;
      sel.options[1].selected = true;
      fireDoc('change', { target: sel, isTrusted: true });

      var ed = makeEditable('A');
      fireDoc('focusin', { target: ed, isTrusted: true });
      ed.textContent = 'B';
      fireDoc('input', { target: ed, isTrusted: true });
      ed.textContent = 'A';
      fireDoc('input', { target: ed, isTrusted: true });
      ed.textContent = 'C';
      fireDoc('focusin', { target: ed, isTrusted: true });
      ed.textContent = 'A';
      fireDoc('input', { target: ed, isTrusted: true });
      var editableCleanCycleDirty = posted[posted.length - 1].dirty;
      ed.textContent = 'C';
      fireDoc('input', { target: ed, isTrusted: true });

      var detached = makeInput('text', 'Original', 'Original');
      fireDoc('focusin', { target: detached, isTrusted: true });
      detached.value = 'Draft';
      fireDoc('input', { target: detached, isTrusted: true });
      detached.isConnected = false;
      fireDoc('focusout', { target: detached, isTrusted: true });
      var whileDetached = posted[posted.length - 1].dirty;
      detached.defaultValue = 'Draft';
      detached.isConnected = true;
      fireDoc('focusin', { target: detached, isTrusted: true });
      var afterReattachFocus = posted[posted.length - 1].dirty;
      detached.value = 'Original';
      fireDoc('input', { target: detached, isTrusted: true });
      var afterReattachRevert = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("textCleanCycleDirty").toBool())
    #expect(context.evaluateScript("checkboxCleanCycleDirty").toBool())
    #expect(context.evaluateScript("radioCleanCycleDirty").toBool())
    #expect(context.evaluateScript("selectCleanCycleDirty").toBool())
    #expect(context.evaluateScript("editableCleanCycleDirty").toBool())
    #expect(!context.evaluateScript("whileDetached").toBool())
    #expect(context.evaluateScript("afterReattachFocus").toBool())
    #expect(!context.evaluateScript("afterReattachRevert").toBool())
  }

  @Test func `select option snapshots stay dirty across defaultSelected mutations and clear on allowed reset`() throws {
    let context = try context()
    context.evaluateScript("""
      var singleForm = makeForm();
      var singleOptA = { selected: true, defaultSelected: true, disabled: false };
      var singleOptB = { selected: false, defaultSelected: false, disabled: false };
      var singleSelect = singleForm.add({
        nodeType: 1, tagName: 'SELECT', disabled: false, multiple: false, size: 1, isConnected: true,
        options: [singleOptA, singleOptB]
      });
      fireDoc('pointerdown', { target: singleSelect, isTrusted: true });
      singleOptA.selected = false;
      singleOptB.selected = true;
      fireDoc('change', { target: singleSelect, isTrusted: true });
      singleOptA.defaultSelected = false;
      singleOptB.defaultSelected = true;
      fireDoc('focusout', { target: singleSelect, isTrusted: true });
      var singleStaysDirtyAfterDefaultSync = posted[posted.length - 1].dirty;
      fireDoc('reset', { target: singleForm, isTrusted: true, defaultPrevented: false });
      flushTimers();
      var singleClearsOnReset = posted[posted.length - 1].dirty;

      var multiForm = makeForm();
      var multiOptA = { nodeType: 1, tagName: 'OPTION', selected: true, defaultSelected: true, disabled: false };
      var multiOptB = { nodeType: 1, tagName: 'OPTION', selected: false, defaultSelected: false, disabled: false };
      var multiSelect = multiForm.add({
        nodeType: 1, tagName: 'SELECT', disabled: false, multiple: true, size: 2, isConnected: true,
        options: [multiOptA, multiOptB]
      });
      multiOptA.parentElement = multiSelect;
      multiOptB.parentElement = multiSelect;
      fireDoc('pointerdown', { target: multiOptB, isTrusted: true });
      multiOptB.selected = true;
      fireDoc('change', { target: multiSelect, isTrusted: true });
      multiOptB.defaultSelected = true;
      fireDoc('focusout', { target: multiSelect, isTrusted: true });
      var multiStaysDirtyAfterDefaultSync = posted[posted.length - 1].dirty;
      fireDoc('reset', { target: multiForm, isTrusted: true, defaultPrevented: false });
      flushTimers();
      var multiClearsOnReset = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("singleStaysDirtyAfterDefaultSync").toBool())
    #expect(!context.evaluateScript("singleClearsOnReset").toBool())
    #expect(context.evaluateScript("multiStaysDirtyAfterDefaultSync").toBool())
    #expect(!context.evaluateScript("multiClearsOnReset").toBool())
  }

  @Test func `cross form nested control stays dirty when enclosing form resets`() throws {
    let context = try context()
    context.evaluateScript("""
      var formA = makeForm();
      var formB = makeForm();
      var nested = makeInput('text', 'Original', 'Original');
      formA.fields.push(nested);
      formB.attachExternal(nested);
      fireDoc('focusin', { target: nested, isTrusted: true });
      nested.value = 'Draft in B';
      fireDoc('input', { target: nested, isTrusted: true });
      nested.defaultValue = 'Draft in B';
      fireDoc('reset', { target: formA, isTrusted: true, defaultPrevented: false });
      flushTimers();
      var afterResetFormA = posted[posted.length - 1].dirty;
      nested.value = 'Original';
      fireDoc('input', { target: nested, isTrusted: true });
      var afterRevert = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("afterResetFormA").toBool())
    #expect(!context.evaluateScript("afterRevert").toBool())
  }

  @Test func `reconnecting dirty textarea without focus restores protection via observer and evaluation`() throws {
    let context = try context()
    context.evaluateScript("""
      var area = makeTextarea('', '');
      fireDoc('focusin', { target: area, isTrusted: true });
      area.value = 'Unfocused draft';
      fireDoc('input', { target: area, isTrusted: true });
      area.isConnected = false;
      fireDoc('focusout', { target: area, isTrusted: true });
      var whileDetached = posted[posted.length - 1].dirty;
      var observerActiveWhileDetached = observers.some(function (obs) { return obs.active; });

      area.isConnected = true;
      emitMutation([{ addedNodes: [area] }]);
      flushTimers();
      var afterObserverReconnect = posted[posted.length - 1].dirty;
      var observerActiveAfterReconnect = observers.some(function (obs) { return obs.active; });

      area.isConnected = false;
      fireDoc('visibilitychange', { target: document, isTrusted: true });
      var whileDetachedAgain = posted[posted.length - 1].dirty;
      area.isConnected = true;
      fireDoc('visibilitychange', { target: document, isTrusted: true });
      var afterVisibilityReconnect = posted[posted.length - 1].dirty;

      area.value = '';
      fireDoc('input', { target: area, isTrusted: true });
      var afterRevert = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(!context.evaluateScript("whileDetached").toBool())
    #expect(context.evaluateScript("observerActiveWhileDetached").toBool())
    #expect(context.evaluateScript("afterObserverReconnect").toBool())
    #expect(!context.evaluateScript("observerActiveAfterReconnect").toBool())
    #expect(!context.evaluateScript("whileDetachedAgain").toBool())
    #expect(context.evaluateScript("afterVisibilityReconnect").toBool())
    #expect(!context.evaluateScript("afterRevert").toBool())
  }

  @Test func `synthetic untrusted reset keeps draft while real untrusted reset clears and rebases`() throws {
    let context = try context()
    context.evaluateScript("""
      var form = makeForm();
      var field = form.add(makeInput('text', 'Prefill', ''));
      fireDoc('focusin', { target: field, isTrusted: true });
      field.value = 'Draft';
      fireDoc('input', { target: field, isTrusted: true });

      fireDoc('reset', { target: form, isTrusted: false, cancelable: false, defaultPrevented: false });
      flushTimers();
      var afterNonCancelableSynthetic = posted[posted.length - 1].dirty;

      fireDoc('reset', { target: form, isTrusted: false, cancelable: true, defaultPrevented: false });
      flushTimers();
      var afterUnchangedSynthetic = posted[posted.length - 1].dirty;

      fireDoc('reset', { target: form, isTrusted: false, cancelable: true, defaultPrevented: false });
      field.value = '';
      flushTimers();
      var afterRealUntrustedReset = posted[posted.length - 1].dirty;

      fireDoc('focusin', { target: field, isTrusted: true });
      field.value = 'Prefill';
      fireDoc('input', { target: field, isTrusted: true });
      var afterRetypePrefill = posted[posted.length - 1].dirty;
      field.value = '';
      fireDoc('input', { target: field, isTrusted: true });
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("afterNonCancelableSynthetic").toBool())
    #expect(context.evaluateScript("afterUnchangedSynthetic").toBool())
    #expect(!context.evaluateScript("afterRealUntrustedReset").toBool())
    #expect(context.evaluateScript("afterRetypePrefill").toBool())
  }

  @Test func `deferred reset binds dispatch time controls and preserves post reset edits`() throws {
    let context = try context()
    context.evaluateScript("""
      var formA = makeForm();
      var formB = makeForm();
      var moved = formB.add(makeTextarea('Initial', 'Initial'));
      fireDoc('focusin', { target: moved, isTrusted: true });
      moved.value = 'Moved draft';
      fireDoc('input', { target: moved, isTrusted: true });
      moved.defaultValue = 'Moved draft';

      fireDoc('reset', { target: formA, isTrusted: true, defaultPrevented: false });
      formA.add(moved);
      flushTimers();
      var movedStaysDirty = posted[posted.length - 1].dirty;
      moved.value = 'Initial';
      fireDoc('input', { target: moved, isTrusted: true });

      var editForm = makeForm();
      var editedField = editForm.add(makeInput('text', 'Seed', 'Seed'));
      fireDoc('focusin', { target: editedField, isTrusted: true });
      editedField.value = 'Before reset';
      fireDoc('input', { target: editedField, isTrusted: true });
      fireDoc('reset', { target: editForm, isTrusted: true, defaultPrevented: false });
      editedField.value = 'Seed';
      editedField.value = 'Post reset draft';
      fireDoc('input', { target: editedField, isTrusted: true });
      editedField.defaultValue = 'Post reset draft';
      flushTimers();
      var postResetEditStaysDirty = posted[posted.length - 1].dirty;
      editedField.value = 'Seed';
      fireDoc('input', { target: editedField, isTrusted: true });
      var postResetEditClearsOnRevert = posted[posted.length - 1].dirty;
      """)
    #expect(context.exception == nil)
    #expect(context.evaluateScript("movedStaysDirty").toBool())
    #expect(context.evaluateScript("postResetEditStaysDirty").toBool())
    #expect(!context.evaluateScript("postResetEditClearsOnRevert").toBool())
  }
}
#endif

#if canImport(UIKit) && canImport(WebKit)
@Suite(.serialized) struct TypedTextSessionTests {
  private static let frameA = String(repeating: "a", count: 32)
  private static let frameB = String(repeating: "b", count: 32)

  private func makeSession() -> WebSession {
    WebSession(
      snapshots: TabSnapshotStore(directory: nil),
      downloads: DownloadCenter(directory: nil),
      sessions: SessionStateStore(directory: nil)
    )
  }

  private func coreTab(_ id: String, url: String = "https://example.test/") -> CoreTab {
    CoreTab(id: id, url: url, title: id, isPrivate: true, lastActiveMs: 1)
  }

  private func host(_ webView: WKWebView) throws -> UIWindow {
    let window = try #require((UIWindow.self as NSObject.Type).init() as? UIWindow)
    window.frame = CGRect(x: 0, y: 0, width: 390, height: 844)
    webView.frame = window.bounds
    window.addSubview(webView)
    window.isHidden = false
    try #require(webView.window != nil)
    return window
  }

  @Test func `typed text keeps background tab loaded past loadedLimit and across memory warnings`() {
    let session = makeSession()
    defer { session.closeAllPages() }

    let draftCore = coreTab("draft")
    let draftTab = session.show(draftCore)
    #expect(!session.tabIDsInUse.contains("draft"))

    let observed = Mutex(false)
    _ = withObservationTracking {
      session.tabIDsInUse
    } onChange: {
      observed.withLock { $0 = true }
    }
    draftTab.applyTypedTextReport(.state(frame: Self.frameA, isDirty: true), isMainFrame: true)
    #expect(observed.withLock { $0 })
    #expect(draftTab.hasTypedText)
    #expect(session.tabIDsInUse.contains("draft"))

    var cleanTabs: [WebTab] = []
    for index in 1...(WebSession.loadedLimit + 2) {
      cleanTabs.append(session.show(coreTab("clean-\(index)")))
    }
    #expect(draftTab.webView != nil)
    #expect(draftTab.hasTypedText)
    #expect(cleanTabs[0].webView == nil)
    #expect(cleanTabs[1].webView == nil)

    session.didReceiveMemoryWarning()
    #expect(draftTab.webView != nil)
    #expect(cleanTabs.dropLast().allSatisfy { $0.webView == nil })
    #expect(cleanTabs.last?.webView != nil)

    draftTab.applyTypedTextReport(.state(frame: Self.frameA, isDirty: false), isMainFrame: true)
    #expect(!draftTab.hasTypedText)
    #expect(!session.tabIDsInUse.contains("draft"))
    session.didReceiveMemoryWarning()
    #expect(draftTab.webView == nil)
  }

  @Test func `explicit close removes a tab with typed text and navigation resets dirty state`() throws {
    let session = makeSession()
    defer { session.closeAllPages() }

    let core = coreTab("draft")
    let tab = session.show(core)
    let view = try #require(tab.webView)
    tab.applyTypedTextReport(.state(frame: Self.frameA, isDirty: true), isMainFrame: true)
    #expect(session.tabIDsInUse.contains("draft"))

    tab.webView(view, didCommit: nil)
    #expect(!tab.hasTypedText)
    #expect(!session.tabIDsInUse.contains("draft"))

    tab.applyTypedTextReport(.state(frame: Self.frameA, isDirty: true), isMainFrame: true)
    tab.webViewWebContentProcessDidTerminate(view)
    #expect(!tab.hasTypedText)

    tab.applyTypedTextReport(.state(frame: Self.frameA, isDirty: true), isMainFrame: true)
    #expect(session.tabIDsInUse.contains("draft"))
    session.sync(with: CoreTabsSnapshot(revision: 1, tabs: [], selectedId: nil))
    #expect(session.existingTab("draft") == nil)
    #expect(!session.tabIDsInUse.contains("draft"))
  }

  @Test func `adopted peek with typed text stays in tabIDsInUse`() {
    let session = makeSession()
    defer { session.closeAllPages() }

    let peekTab = WebTab(id: "peek-1", isPrivate: true, url: nil, title: "", session: session, isPeek: true)
    peekTab.makeLive()
    peekTab.applyTypedTextReport(.state(frame: Self.frameB, isDirty: true), isMainFrame: true)
    #expect(peekTab.hasTypedText)
    session.adoptPeek(peekTab, as: "adopted")
    #expect(session.tabIDsInUse.contains("adopted"))
  }

  @Test func `real WKWebView isolates handler in defaultClient and updates tab via script message`() async throws {
    let session = makeSession()
    defer { session.closeAllPages() }

    let tab = session.show(coreTab("live", url: ""))
    let webView = try #require(tab.webView)
    let window = try host(webView)
    defer {
      webView.removeFromSuperview()
      window.isHidden = true
    }
    let html = """
    <!doctype html>
    <html><body>
      <form id="f"><textarea id="draft"></textarea><input id="secret" type="password"></form>
    </body></html>
    """
    webView.loadHTMLString(html, baseURL: URL(string: "https://draft.example/"))
    for _ in 0..<250 where !tab.state.hasPainted {
      try await Task.sleep(for: .milliseconds(20))
    }
    #expect(tab.state.hasPainted)

    let pageCanSeeHandler = try await webView.callAsyncJavaScript(
      "return Boolean(window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.ardiaTypedText);",
      arguments: [:],
      in: nil,
      contentWorld: .page
    ) as? Bool
    #expect(pageCanSeeHandler == false)

    let clientInstalled = try await webView.callAsyncJavaScript(
      "return Boolean(window.__ardiaTypedText && window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.ardiaTypedText);",
      arguments: [:],
      in: nil,
      contentWorld: .defaultClient
    ) as? Bool
    #expect(clientInstalled == true)

    _ = try await webView.callAsyncJavaScript(
      "window.webkit.messageHandlers.ardiaTypedText.postMessage({ frame: frame, dirty: true });",
      arguments: ["frame": Self.frameA],
      in: nil,
      contentWorld: .defaultClient
    )
    for _ in 0..<50 where !tab.hasTypedText {
      try await Task.sleep(for: .milliseconds(10))
    }
    #expect(tab.hasTypedText)
    #expect(session.tabIDsInUse.contains("live"))

    _ = try await webView.callAsyncJavaScript(
      "window.webkit.messageHandlers.ardiaTypedText.postMessage({ frame: frame, dirty: false });",
      arguments: ["frame": Self.frameA],
      in: nil,
      contentWorld: .defaultClient
    )
    for _ in 0..<50 where tab.hasTypedText {
      try await Task.sleep(for: .milliseconds(10))
    }
    #expect(!tab.hasTypedText)
    #expect(!session.tabIDsInUse.contains("live"))
  }

  @Test func `removing a dirty iframe from the DOM clears tab hasTypedText`() async throws {
    let session = makeSession()
    defer { session.closeAllPages() }

    let tab = session.show(coreTab("iframe-prune", url: ""))
    let webView = try #require(tab.webView)
    let window = try host(webView)
    defer {
      webView.removeFromSuperview()
      window.isHidden = true
    }
    let subframeScript = """
      if (window !== window.top && window.__ardiaTypedText) {
        window.webkit.messageHandlers.ardiaTypedText.postMessage({ frame: '\(Self.frameB)', dirty: true });
      }
      """
    webView.configuration.userContentController.addUserScript(
      WKUserScript(source: subframeScript, injectionTime: .atDocumentEnd, forMainFrameOnly: false, in: .defaultClient)
    )

    let html = """
    <!doctype html>
    <html><body>
      <div id="noise">noise</div>
      <div id="wrapper"><iframe id="child" srcdoc="<!doctype html><html><body><textarea id='draft'></textarea></body></html>"></iframe></div>
    </body></html>
    """
    webView.loadHTMLString(html, baseURL: URL(string: "https://iframe-prune.example/"))
    for _ in 0..<400 where !tab.hasTypedText {
      try await Task.sleep(for: .milliseconds(20))
    }
    #expect(tab.hasTypedText)
    #expect(session.tabIDsInUse.contains("iframe-prune"))

    _ = try await webView.callAsyncJavaScript(
      "document.getElementById('noise').remove();",
      arguments: [:],
      in: nil,
      contentWorld: .page
    )
    try await Task.sleep(for: .milliseconds(80))
    #expect(tab.hasTypedText)

    _ = try await webView.callAsyncJavaScript(
      "document.getElementById('wrapper').remove();",
      arguments: [:],
      in: nil,
      contentWorld: .page
    )
    for _ in 0..<150 where tab.hasTypedText {
      try await Task.sleep(for: .milliseconds(20))
    }
    #expect(!tab.hasTypedText)
    #expect(!session.tabIDsInUse.contains("iframe-prune"))
  }
}
#endif
