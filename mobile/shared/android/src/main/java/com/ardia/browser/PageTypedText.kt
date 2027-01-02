package com.ardia.browser

internal class PageTypedText<F : Any>(private val changed: () -> Unit = {}) {
    private var mainDirty = false
    private var mainFrame: F? = null
    private val dirtySubframes = LinkedHashSet<F>()
    private var overflowedSubframes = false

    val hasTypedText: Boolean get() = mainDirty || dirtySubframes.isNotEmpty() || overflowedSubframes

    fun heard(data: String?, frame: F, isMainFrame: Boolean = false): Boolean {
        if (data == null || !data.startsWith(PREFIX)) return false
        val before = hasTypedText
        when (data.removePrefix(PREFIX)) {
            DIRTY -> if (isMainFrame) {
                mainDirty = true
                mainFrame = frame
            } else if (frame !in dirtySubframes) {
                if (dirtySubframes.size < MOST_FRAMES) dirtySubframes += frame
                else overflowedSubframes = true
            }
            CLEAN -> if (isMainFrame) {
                mainDirty = false
                mainFrame = null
            } else {
                dirtySubframes.remove(frame)
            }
        }
        if (hasTypedText != before) changed()
        return true
    }

    fun forget(frame: F) {
        val before = hasTypedText
        if (mainFrame == frame) {
            mainDirty = false
            mainFrame = null
        }
        dirtySubframes.remove(frame)
        if (hasTypedText != before) changed()
    }

    fun reset() {
        if (!hasTypedText) return
        mainDirty = false
        mainFrame = null
        dirtySubframes.clear()
        overflowedSubframes = false
        changed()
    }

    companion object {
        const val PREFIX = "typedText:"
        const val MOST_FRAMES = 64
        private const val DIRTY = "1"
        private const val CLEAN = "0"

        val script: String = """
(() => {
  if (window.__ardiaTypedText || typeof ardiaPage === "undefined") return;
  Object.defineProperty(window, "__ardiaTypedText", { value: true });
  const bridge = ardiaPage;
  const post = bridge.postMessage.bind(bridge);
  const listenToBridge = bridge.addEventListener.bind(bridge);
  const listen = EventTarget.prototype.addEventListener;
  const prefix = "$PREFIX";
  const EXCLUDED = new Set(["hidden", "password", "submit", "button", "reset", "image", "file"]);
  const MAX_TRACKED = 256;
  const tracked = new Set();
  const detached = new Set();
  const baselines = new WeakMap();
  const touched = new WeakSet();
  const lastEdited = new WeakMap();
  let editVersion = 0;
  let overflowed = false;
  let said = false;
  let reconnectObserver = null;
  let reconnectObserving = false;
  let reconnectTimer = null;
  const send = (dirty) => {
    try { post(prefix + (dirty ? "$DIRTY" : "$CLEAN")); } catch (error) {}
  };
  const isElement = (node) => !!node && node.nodeType === 1;
  const tagOf = (el) => String(el.tagName || "").toUpperCase();
  const isCheckable = (el) => {
    if (tagOf(el) !== "INPUT") return false;
    const type = String(el.type || "text").toLowerCase();
    return type === "checkbox" || type === "radio";
  };
  const isRadio = (el) => tagOf(el) === "INPUT" && String(el.type || "").toLowerCase() === "radio";
  const isPointerControl = (el) => isCheckable(el) || tagOf(el) === "SELECT";
  const isEligibleFormControl = (el) => {
    if (!isElement(el)) return false;
    const tag = tagOf(el);
    if (tag === "TEXTAREA" || tag === "SELECT") return true;
    if (tag !== "INPUT") return false;
    const type = String(el.type || "text").toLowerCase();
    return !EXCLUDED.has(type);
  };
  const isEditableFormField = (el) => {
    if (!isEligibleFormControl(el) || el.disabled) return false;
    const tag = tagOf(el);
    if (tag === "TEXTAREA") return !el.readOnly;
    if (tag === "INPUT" && !isCheckable(el) && el.readOnly) return false;
    return true;
  };
  const editableRoot = (node) => {
    let cur = node;
    if (cur && cur.nodeType === 3) cur = cur.parentElement;
    if (!isElement(cur) || !cur.isContentEditable) return null;
    while (cur.parentElement && cur.parentElement.isContentEditable) cur = cur.parentElement;
    return cur;
  };
  const resolveTarget = (node) => {
    if (!node) return null;
    if (isEditableFormField(node)) return node;
    return editableRoot(node);
  };
  const pointerControlOf = (node) => {
    const direct = resolveTarget(node);
    if (direct && isPointerControl(direct)) return direct;
    const el = node && node.nodeType === 3 ? node.parentElement : node;
    if (!isElement(el)) return null;
    let cur = el;
    while (isElement(cur) && (tagOf(cur) === "OPTION" || tagOf(cur) === "OPTGROUP")) {
      cur = cur.parentElement || cur.parentNode;
    }
    if (isElement(cur) && tagOf(cur) === "SELECT") {
      const select = resolveTarget(cur);
      if (select) return select;
    }
    if (typeof el.closest === "function") {
      const select = el.closest("select");
      const resolvedSelect = select ? resolveTarget(select) : null;
      if (resolvedSelect) return resolvedSelect;
      const label = el.closest("label");
      const control = label && label.control ? resolveTarget(label.control) : null;
      if (control && isPointerControl(control)) return control;
    }
    return null;
  };
  const targetOf = (event) => {
    const path = typeof event.composedPath === "function" ? event.composedPath() : null;
    return (path && path.length > 0 ? path[0] : event.target) || null;
  };
  const editableText = (el) => {
    const raw = String(el.textContent || "").replace(/\u200b/g, "");
    return raw.replace(/[\u00a0\s]/g, "").length === 0 ? "" : raw;
  };
  const isOptionDisabled = (opt) => {
    if (!opt || opt.disabled) return true;
    const parent = opt.parentElement || opt.parentNode;
    return isElement(parent) && tagOf(parent) === "OPTGROUP" && Boolean(parent.disabled);
  };
  const currentSelectSnapshot = (el) => new Set(Array.from(el.options || []).filter((opt) => Boolean(opt.selected)));
  const defaultSelectSnapshot = (el) => {
    const options = Array.from(el.options || []);
    if (options.length === 0) return new Set();
    if (el.multiple || Number(el.size || 0) > 1 || options.some((opt) => Boolean(opt.defaultSelected))) {
      return new Set(options.filter((opt) => Boolean(opt.defaultSelected)));
    }
    const first = options.find((opt) => !isOptionDisabled(opt));
    return first ? new Set([first]) : new Set();
  };
  const currentSnapshot = (el) => {
    if (isEligibleFormControl(el)) {
      const tag = tagOf(el);
      if (tag === "SELECT") return currentSelectSnapshot(el);
      if (isCheckable(el)) return Boolean(el.checked);
      return String(el.value || "");
    }
    return editableText(el);
  };
  const defaultSnapshot = (el) => {
    if (isEligibleFormControl(el)) {
      const tag = tagOf(el);
      if (tag === "SELECT") return defaultSelectSnapshot(el);
      if (isCheckable(el)) return Boolean(el.defaultChecked);
      return String(el.defaultValue || "");
    }
    return "";
  };
  const radioGroup = (el) => {
    if (!isRadio(el) || !el.name) return [el];
    let root = typeof el.getRootNode === "function" ? el.getRootNode() : document;
    if (!root || typeof root.querySelectorAll !== "function") root = document;
    const group = [];
    if (root && typeof root.querySelectorAll === "function") {
      for (const mate of root.querySelectorAll('input[type="radio"]')) {
        if (mate.name === el.name && (mate.form || null) === (el.form || null)) {
          group.push(mate);
        }
      }
    }
    if (group.indexOf(el) < 0) group.push(el);
    return group;
  };
  const isSelectDirty = (el) => {
    const options = Array.from(el.options || []);
    if (options.length === 0) return false;
    if (!baselines.has(el)) baselines.set(el, defaultSelectSnapshot(el));
    const snapshot = baselines.get(el);
    return options.some((opt) => Boolean(opt.selected) !== snapshot.has(opt));
  };
  const snapshotsEqual = (a, b) => {
    if (a instanceof Set && b instanceof Set) {
      if (a.size !== b.size) return false;
      for (const item of a) {
        if (!b.has(item)) return false;
      }
      return true;
    }
    return a === b;
  };
  const isDirtyValue = (el) => {
    if (!el) return false;
    if (isEligibleFormControl(el)) {
      const tag = tagOf(el);
      if (tag === "SELECT") return isSelectDirty(el);
      if (isCheckable(el)) {
        if (!baselines.has(el)) baselines.set(el, Boolean(el.defaultChecked));
        return Boolean(el.checked) !== baselines.get(el);
      }
      if (!baselines.has(el)) baselines.set(el, String(el.defaultValue || ""));
      return String(el.value || "") !== baselines.get(el);
    }
    if (el.isContentEditable || baselines.has(el)) {
      const initial = baselines.has(el) ? baselines.get(el) : "";
      return editableText(el) !== initial;
    }
    return false;
  };
  const isDirty = (el) => !!el && el.isConnected !== false && isDirtyValue(el);
  const clearReconnectTimer = () => {
    if (reconnectTimer !== null) {
      if (typeof clearTimeout === "function") clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
  };
  const scheduleReconnectReport = () => {
    if (reconnectTimer !== null) return;
    if (typeof setTimeout === "function") {
      reconnectTimer = setTimeout(() => {
        reconnectTimer = null;
        report();
      }, 0);
    } else {
      report();
    }
  };
  const syncReconnectObserver = () => {
    if (typeof MutationObserver !== "function") return;
    if (detached.size > 0) {
      if (!reconnectObserver) {
        reconnectObserver = new MutationObserver((records) => {
          if (detached.size === 0) return;
          for (const record of records) {
            if (record.addedNodes && record.addedNodes.length > 0) {
              scheduleReconnectReport();
              return;
            }
          }
        });
      }
      if (!reconnectObserving) {
        reconnectObserver.observe(document, { subtree: true, childList: true });
        reconnectObserving = true;
      }
    } else if (reconnectObserving && reconnectObserver) {
      reconnectObserver.disconnect();
      reconnectObserving = false;
    }
  };
  const rememberDetached = (el) => {
    if (detached.has(el)) return;
    if (detached.size >= MAX_TRACKED) {
      for (const candidate of Array.from(detached)) {
        if (!isDirtyValue(candidate)) detached.delete(candidate);
      }
      if (detached.size >= MAX_TRACKED) {
        const oldest = detached.values().next().value;
        if (oldest !== undefined) detached.delete(oldest);
      }
    }
    detached.add(el);
    syncReconnectObserver();
  };
  const clearCleanElement = (el) => {
    if (isRadio(el) && el.name) {
      const group = radioGroup(el);
      if (group.every((mate) => mate.isConnected !== false && !detached.has(mate) && !isDirty(mate))) {
        for (const mate of group) {
          tracked.delete(mate);
          detached.delete(mate);
          touched.delete(mate);
        }
      }
    } else {
      touched.delete(el);
    }
  };
  const evaluate = () => {
    for (const el of Array.from(detached)) {
      if (!detached.has(el) || el.isConnected === false) continue;
      detached.delete(el);
      if (isDirty(el)) trackElement(el);
      else clearCleanElement(el);
    }
    syncReconnectObserver();
    for (const el of Array.from(tracked)) {
      if (!tracked.has(el)) continue;
      if (el.isConnected === false) {
        tracked.delete(el);
        if (isDirtyValue(el)) rememberDetached(el);
        continue;
      }
      if (!isDirty(el)) {
        tracked.delete(el);
        clearCleanElement(el);
      }
    }
    syncReconnectObserver();
    return tracked.size > 0 || overflowed;
  };
  const trackElement = (el) => {
    if (!tracked.has(el)) {
      if (tracked.size >= MAX_TRACKED) evaluate();
      if (tracked.size < MAX_TRACKED) tracked.add(el);
      else overflowed = true;
    }
  };
  const report = (force) => {
    const dirty = evaluate();
    if (dirty === said && force !== true) return;
    said = dirty;
    send(dirty);
  };
  const rememberBaseline = (event, requireTrusted, pointerOnly) => {
    if (requireTrusted && !event.isTrusted) return;
    const node = targetOf(event);
    const target = pointerOnly ? pointerControlOf(node) : resolveTarget(node);
    if (!target) return;
    if (isRadio(target) && target.name) {
      const group = radioGroup(target);
      if (group.some((mate) => touched.has(mate))) {
        let retracked = false;
        for (const mate of group) {
          detached.delete(mate);
          if (!baselines.has(mate)) baselines.set(mate, Boolean(mate.checked));
          if (mate.isConnected !== false && isDirty(mate) && !tracked.has(mate)) {
            trackElement(mate);
            retracked = true;
          }
        }
        syncReconnectObserver();
        if (retracked) report();
        return;
      }
      for (const mate of group) {
        baselines.set(mate, Boolean(mate.checked));
      }
      return;
    }
    if (touched.has(target)) {
      detached.delete(target);
      syncReconnectObserver();
      if (target.isConnected !== false && isDirty(target) && !tracked.has(target)) {
        trackElement(target);
        report();
      }
      return;
    }
    baselines.set(target, currentSnapshot(target));
  };
  const edited = (event) => {
    if (!event.isTrusted) return;
    const target = resolveTarget(targetOf(event));
    if (!target) return;
    if (isRadio(target) && target.name) {
      const group = radioGroup(target);
      editVersion += 1;
      let anyDirty = false;
      for (const mate of group) {
        lastEdited.set(mate, editVersion);
        detached.delete(mate);
        if (!baselines.has(mate)) baselines.set(mate, Boolean(mate.defaultChecked));
        if (isDirty(mate)) anyDirty = true;
      }
      syncReconnectObserver();
      if (anyDirty) {
        for (const mate of group) {
          touched.add(mate);
          if (isDirty(mate)) trackElement(mate);
          else tracked.delete(mate);
        }
      } else {
        for (const mate of group) {
          tracked.delete(mate);
          touched.delete(mate);
        }
      }
      report();
      return;
    }
    editVersion += 1;
    lastEdited.set(target, editVersion);
    detached.delete(target);
    syncReconnectObserver();
    if (!baselines.has(target)) baselines.set(target, defaultSnapshot(target));
    if (isDirty(target)) {
      trackElement(target);
      touched.add(target);
    } else {
      tracked.delete(target);
      touched.delete(target);
    }
    report();
  };
  const onReset = (event) => {
    const form = targetOf(event);
    const snapshot = [];
    if (isElement(form) && tagOf(form) === "FORM") {
      const seen = new Set();
      const consider = (el) => {
        if (!isEligibleFormControl(el) || el.form !== form || seen.has(el)) return;
        seen.add(el);
        snapshot.push({ el, before: currentSnapshot(el), version: lastEdited.get(el) || 0 });
      };
      const collect = (el) => {
        if (!isEligibleFormControl(el)) return;
        if (isRadio(el) && el.name) {
          for (const mate of radioGroup(el)) consider(mate);
        } else {
          consider(el);
        }
      };
      for (const el of tracked) collect(el);
      for (const el of detached) collect(el);
      if (form.elements) {
        for (const el of Array.from(form.elements)) collect(el);
      }
    }
    const finish = () => {
      const canApply = !event.defaultPrevented && snapshot.length > 0 && (
        event.isTrusted === true ||
        (event.cancelable !== false && snapshot.some((entry) =>
          (lastEdited.get(entry.el) || 0) === entry.version &&
          !snapshotsEqual(entry.before, currentSnapshot(entry.el)) &&
          snapshotsEqual(currentSnapshot(entry.el), defaultSnapshot(entry.el))
        ))
      );
      if (canApply) {
        for (const entry of snapshot) {
          if ((lastEdited.get(entry.el) || 0) !== entry.version) continue;
          if (!snapshotsEqual(currentSnapshot(entry.el), defaultSnapshot(entry.el))) continue;
          tracked.delete(entry.el);
          detached.delete(entry.el);
          touched.delete(entry.el);
          baselines.delete(entry.el);
        }
        syncReconnectObserver();
      }
      report();
    };
    if (typeof setTimeout === "function") setTimeout(finish, 0);
    else finish();
  };
  listen.call(document, "focusin", (event) => rememberBaseline(event, false, false), true);
  listen.call(document, "beforeinput", (event) => rememberBaseline(event, true, false), true);
  listen.call(document, "pointerdown", (event) => rememberBaseline(event, true, true), true);
  listen.call(document, "input", edited, true);
  listen.call(document, "change", edited, true);
  listen.call(document, "focusout", () => { if (tracked.size > 0 || detached.size > 0 || overflowed) report(); }, true);
  listen.call(document, "visibilitychange", () => { if (tracked.size > 0 || detached.size > 0 || overflowed) report(); }, true);
  listen.call(document, "keydown", (event) => {
    if (event.isTrusted && !event.repeat && event.key === "Enter" && (tracked.size > 0 || detached.size > 0 || overflowed) && typeof setTimeout === "function") {
      setTimeout(() => report(), 50);
    }
  }, true);
  listen.call(document, "submit", () => {
    if (typeof setTimeout === "function") setTimeout(() => report(), 0);
    else report();
  }, true);
  listen.call(document, "reset", onReset, true);
  listenToBridge("message", (event) => {
    if (event.data !== "${PageMediaDocument.REFRESH}") return;
    report(true);
  });
  listen.call(window, "pagehide", (event) => {
    if (!event || !event.persisted) {
      tracked.clear();
      detached.clear();
      overflowed = false;
      clearReconnectTimer();
      syncReconnectObserver();
    }
    if (said) {
      said = false;
      send(false);
    }
  }, true);
  listen.call(window, "pageshow", (event) => {
    if (event && event.persisted) report(true);
  }, true);
})();
""".trim()
    }
}
