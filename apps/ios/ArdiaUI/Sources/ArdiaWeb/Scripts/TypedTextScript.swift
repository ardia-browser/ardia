import Foundation

nonisolated public enum TypedTextScript {
  public static let handler = "ardiaTypedText"

  public static let source = #"""
  (() => {
    if (window.__ardiaTypedText) { return; }
    Object.defineProperty(window, '__ardiaTypedText', { value: true });
    const frame = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, '0')).join('');
    const post = (dirty) => {
      try { window.webkit.messageHandlers.ardiaTypedText.postMessage({ frame, dirty: !!dirty }); } catch (error) {}
    };
    const postPrune = () => {
      try { window.webkit.messageHandlers.ardiaTypedText.postMessage({ frame, prune: true }); } catch (error) {}
    };
    const EXCLUDED = new Set(['hidden', 'password', 'submit', 'button', 'reset', 'image', 'file']);
    const MAX_TRACKED = 256;
    const tracked = new Set();
    const baselines = new WeakMap();
    const controlBaselines = new WeakMap();
    const selectBaselines = new WeakMap();
    let overflowed = false;
    let said = false;
    const isElement = (node) => !!node && node.nodeType === 1;
    const tagOf = (el) => String(el.tagName || '').toUpperCase();
    const isCheckable = (el) => {
      if (tagOf(el) !== 'INPUT') { return false; }
      const type = String(el.type || 'text').toLowerCase();
      return type === 'checkbox' || type === 'radio';
    };
    const isEligibleFormControl = (el) => {
      if (!isElement(el)) { return false; }
      const tag = tagOf(el);
      if (tag === 'TEXTAREA' || tag === 'SELECT') { return true; }
      if (tag !== 'INPUT') { return false; }
      const type = String(el.type || 'text').toLowerCase();
      return !EXCLUDED.has(type);
    };
    const isEditableFormField = (el) => {
      if (!isEligibleFormControl(el) || el.disabled) { return false; }
      const tag = tagOf(el);
      if (tag === 'TEXTAREA') { return !el.readOnly; }
      if (tag === 'INPUT' && !isCheckable(el) && el.readOnly) { return false; }
      return true;
    };
    const editableRoot = (node) => {
      let cur = node;
      if (cur && cur.nodeType === 3) { cur = cur.parentElement; }
      if (!isElement(cur) || !cur.isContentEditable) { return null; }
      while (cur.parentElement && cur.parentElement.isContentEditable) { cur = cur.parentElement; }
      return cur;
    };
    const resolveTarget = (node) => {
      if (!node) { return null; }
      if (isEditableFormField(node)) { return node; }
      return editableRoot(node);
    };
    const checkableOf = (node) => {
      const direct = resolveTarget(node);
      if (direct && isCheckable(direct)) { return direct; }
      const el = node && node.nodeType === 3 ? node.parentElement : node;
      if (isElement(el) && typeof el.closest === 'function') {
        const label = el.closest('label');
        const control = label && label.control ? resolveTarget(label.control) : null;
        if (control && isCheckable(control)) { return control; }
      }
      return null;
    };
    const targetOf = (event) => {
      const path = typeof event.composedPath === 'function' ? event.composedPath() : null;
      return (path && path.length > 0 ? path[0] : event.target) || null;
    };
    const editableText = (el) => {
      const raw = String(el.textContent || '').replace(/\u200b/g, '');
      return raw.replace(/[\u00a0\s]/g, '').length === 0 ? '' : raw;
    };
    const rememberControlBaseline = (target) => {
      if (isCheckable(target)) {
        if (!controlBaselines.has(target)) {
          controlBaselines.set(target, Boolean(target.checked));
        }
        if (String(target.type || '').toLowerCase() === 'radio' && target.name) {
          const root = target.form || (typeof target.getRootNode === 'function' ? target.getRootNode() : document);
          if (root && typeof root.querySelectorAll === 'function') {
            for (const mate of root.querySelectorAll('input[type="radio"]')) {
              if (mate.name === target.name && (mate.form || null) === (target.form || null) && !controlBaselines.has(mate)) {
                controlBaselines.set(mate, Boolean(mate.checked));
              }
            }
          }
        }
        return;
      }
      if (!controlBaselines.has(target)) {
        controlBaselines.set(target, String(target.value || ''));
      }
    };
    const isOptionDisabled = (opt) => {
      if (!opt || opt.disabled) { return true; }
      const parent = opt.parentElement || opt.parentNode;
      return isElement(parent) && tagOf(parent) === 'OPTGROUP' && Boolean(parent.disabled);
    };
    const ensureSelectBaseline = (el) => {
      if (selectBaselines.has(el)) { return selectBaselines.get(el); }
      const options = Array.from(el.options || []);
      if (options.length === 0 || el.multiple || Number(el.size || 0) > 1 || options.some((opt) => Boolean(opt.defaultSelected))) {
        return null;
      }
      const baseline = options.find((opt) => !isOptionDisabled(opt)) || null;
      selectBaselines.set(el, baseline);
      return baseline;
    };
    const isSelectDirty = (el) => {
      const options = Array.from(el.options || []);
      if (options.length === 0) { return false; }
      if (el.multiple || Number(el.size || 0) > 1 || options.some((opt) => Boolean(opt.defaultSelected))) {
        return options.some((opt) => Boolean(opt.selected) !== Boolean(opt.defaultSelected));
      }
      const baseline = ensureSelectBaseline(el);
      return options.some((opt) => Boolean(opt.selected) !== (opt === baseline));
    };
    const isDirty = (el) => {
      if (!el || el.isConnected === false) { return false; }
      if (isEligibleFormControl(el)) {
        const tag = tagOf(el);
        if (tag === 'SELECT') { return isSelectDirty(el); }
        if (isCheckable(el)) {
          if (!controlBaselines.has(el)) { controlBaselines.set(el, Boolean(el.defaultChecked)); }
          return Boolean(el.checked) !== controlBaselines.get(el);
        }
        if (!controlBaselines.has(el)) { controlBaselines.set(el, String(el.defaultValue || '')); }
        return String(el.value || '') !== controlBaselines.get(el);
      }
      if (el.isContentEditable || baselines.has(el)) {
        const initial = baselines.has(el) ? baselines.get(el) : '';
        return editableText(el) !== initial;
      }
      return false;
    };
    const evaluate = () => {
      for (const el of Array.from(tracked)) {
        if (!isDirty(el)) { tracked.delete(el); }
      }
      return tracked.size > 0 || overflowed;
    };
    const report = (force) => {
      const dirty = evaluate();
      if (dirty === said && force !== true) { return; }
      said = dirty;
      post(dirty);
    };
    const rememberBaseline = (event, requireTrusted, checkableOnly) => {
      if (requireTrusted && !event.isTrusted) { return; }
      const node = targetOf(event);
      const target = checkableOnly ? checkableOf(node) : resolveTarget(node);
      if (!target) { return; }
      if (tagOf(target) === 'SELECT') {
        ensureSelectBaseline(target);
        return;
      }
      if (isEligibleFormControl(target)) {
        rememberControlBaseline(target);
        return;
      }
      if (target.isContentEditable && !baselines.has(target)) {
        baselines.set(target, editableText(target));
      }
    };
    const edited = (event) => {
      if (!event.isTrusted) { return; }
      const target = resolveTarget(targetOf(event));
      if (!target) { return; }
      if (isDirty(target)) {
        if (!tracked.has(target)) {
          if (tracked.size >= MAX_TRACKED) { evaluate(); }
          if (tracked.size < MAX_TRACKED) { tracked.add(target); }
          else { overflowed = true; }
        }
      } else {
        tracked.delete(target);
      }
      report();
    };
    document.addEventListener('focusin', (event) => rememberBaseline(event, false, false), true);
    document.addEventListener('beforeinput', (event) => rememberBaseline(event, true, false), true);
    document.addEventListener('pointerdown', (event) => rememberBaseline(event, true, true), true);
    document.addEventListener('input', edited, true);
    document.addEventListener('change', edited, true);
    document.addEventListener('focusout', () => { if (tracked.size > 0 || overflowed) { report(); } }, true);
    document.addEventListener('visibilitychange', () => { if (tracked.size > 0 || overflowed) { report(); } }, true);
    document.addEventListener('keydown', (event) => {
      if (event.isTrusted && !event.repeat && event.key === 'Enter' && (tracked.size > 0 || overflowed) && typeof setTimeout === 'function') {
        setTimeout(() => report(), 50);
      }
    }, true);
    document.addEventListener('submit', () => {
      if (typeof setTimeout === 'function') { setTimeout(() => report(), 0); } else { report(); }
    }, true);
    document.addEventListener('reset', () => {
      if (typeof setTimeout === 'function') { setTimeout(() => report(), 0); } else { report(); }
    }, true);
    const hasIframe = (node) => isElement(node) && (tagOf(node) === 'IFRAME' || (typeof node.querySelector === 'function' && !!node.querySelector('iframe')));
    if (window === window.top && typeof MutationObserver === 'function') {
      let pruneTimer = null;
      const schedulePrune = () => {
        if (pruneTimer !== null) { return; }
        if (typeof setTimeout === 'function') {
          pruneTimer = setTimeout(() => {
            pruneTimer = null;
            postPrune();
          }, 0);
        } else {
          postPrune();
        }
      };
      new MutationObserver((records) => {
        for (const record of records) {
          if (!record.removedNodes || record.removedNodes.length === 0) { continue; }
          for (const node of record.removedNodes) {
            if (hasIframe(node)) {
              schedulePrune();
              return;
            }
          }
        }
      }).observe(document, { subtree: true, childList: true });
    }
    window.addEventListener('pagehide', (event) => {
      if (!event || !event.persisted) {
        tracked.clear();
        overflowed = false;
      }
      if (said) {
        said = false;
        post(false);
      }
    }, true);
    window.addEventListener('pageshow', (event) => {
      if (event && event.persisted) { report(true); }
    }, true);
  })();
  """#
}

nonisolated public enum TypedTextReport: Hashable, Sendable {
  case state(frame: String, isDirty: Bool)
  case prune(frame: String)

  public static func parse(_ body: Any) -> TypedTextReport? {
    guard let fields = body as? [String: Any], fields.count == 2 else { return nil }
    guard let frame = fields["frame"] as? String, isFrameToken(frame) else { return nil }
    if let dirty = strictBool(fields["dirty"]) {
      return .state(frame: frame, isDirty: dirty)
    }
    if strictBool(fields["prune"]) == true {
      return .prune(frame: frame)
    }
    return nil
  }

  private static func isFrameToken(_ value: String) -> Bool {
    guard value.utf8.count == 32 else { return false }
    return value.utf8.allSatisfy { ($0 >= 48 && $0 <= 57) || ($0 >= 97 && $0 <= 102) }
  }

  private static func strictBool(_ value: Any?) -> Bool? {
    guard let number = value as? NSNumber, CFGetTypeID(number) == CFBooleanGetTypeID() else { return nil }
    return number.boolValue
  }
}

nonisolated public struct TypedTextTracker: Sendable {
  public static let maxFrames = 64

  private var mainFrameDirty = false
  private var dirtySubframes: Set<String> = []
  private var overflowedSubframes = false

  public init() {}

  public var hasTypedText: Bool { mainFrameDirty || !dirtySubframes.isEmpty || overflowedSubframes }
  public var dirtyFrameCount: Int { (mainFrameDirty ? 1 : 0) + dirtySubframes.count }
  public var dirtySubframeCount: Int { dirtySubframes.count }

  @discardableResult
  public mutating func apply(_ report: TypedTextReport, isMainFrame: Bool) -> Bool {
    let before = hasTypedText
    switch report {
    case .state(let frame, let isDirty):
      if isMainFrame {
        mainFrameDirty = isDirty
      } else if isDirty {
        if !dirtySubframes.contains(frame) {
          if dirtySubframes.count < Self.maxFrames {
            dirtySubframes.insert(frame)
          } else {
            overflowedSubframes = true
          }
        }
      } else {
        dirtySubframes.remove(frame)
      }
    case .prune:
      break
    }
    return hasTypedText != before
  }

  @discardableResult
  public mutating func removeSubframe(_ frame: String) -> Bool {
    let before = hasTypedText
    dirtySubframes.remove(frame)
    return hasTypedText != before
  }

  public func containsSubframe(_ frame: String) -> Bool {
    dirtySubframes.contains(frame)
  }

  @discardableResult
  public mutating func reset() -> Bool {
    guard hasTypedText else { return false }
    mainFrameDirty = false
    dirtySubframes.removeAll()
    overflowedSubframes = false
    return true
  }
}
