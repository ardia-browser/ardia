package com.ardia.browser

internal class PageTypedText<F : Any>(private val changed: () -> Unit = {}) {
    private var mainDirty = false
    private var mainFrame: F? = null
    private val dirtySubframes = LinkedHashSet<F>()

    val hasTypedText: Boolean get() = mainDirty || dirtySubframes.isNotEmpty()

    fun heard(data: String?, frame: F, isMainFrame: Boolean = false): Boolean {
        if (data == null || !data.startsWith(PREFIX)) return false
        val before = hasTypedText
        when (data.removePrefix(PREFIX)) {
            DIRTY -> if (isMainFrame) {
                mainDirty = true
                mainFrame = frame
            } else if (frame in dirtySubframes || dirtySubframes.size < MOST_FRAMES) {
                dirtySubframes += frame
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
  const baselines = new WeakMap();
  let said = false;
  const send = (dirty) => {
    try { post(prefix + (dirty ? "$DIRTY" : "$CLEAN")); } catch (error) {}
  };
  const isElement = (node) => !!node && node.nodeType === 1;
  const tagOf = (el) => String(el.tagName || "").toUpperCase();
  const isFormField = (el) => {
    if (!isElement(el) || el.disabled) return false;
    const tag = tagOf(el);
    if (tag === "TEXTAREA") return !el.readOnly;
    if (tag === "SELECT") return true;
    if (tag !== "INPUT") return false;
    const type = String(el.type || "text").toLowerCase();
    if (EXCLUDED.has(type)) return false;
    if (type !== "checkbox" && type !== "radio" && el.readOnly) return false;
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
    if (isFormField(node)) return node;
    return editableRoot(node);
  };
  const targetOf = (event) => {
    const path = typeof event.composedPath === "function" ? event.composedPath() : null;
    return (path && path.length > 0 ? path[0] : event.target) || null;
  };
  const normalizedText = (el) => String(el.textContent || "").replace(/[\u00a0\u200b]/g, " ").trim();
  const isDirty = (el) => {
    if (!el || el.isConnected === false) return false;
    if (isFormField(el)) {
      const tag = tagOf(el);
      if (tag === "SELECT") {
        return Array.from(el.options || []).some((opt) => Boolean(opt.selected) !== Boolean(opt.defaultSelected));
      }
      if (tag === "INPUT") {
        const type = String(el.type || "text").toLowerCase();
        if (type === "checkbox" || type === "radio") return Boolean(el.checked) !== Boolean(el.defaultChecked);
      }
      return String(el.value || "") !== String(el.defaultValue || "");
    }
    if (el.isContentEditable) {
      const initial = baselines.has(el) ? baselines.get(el) : "";
      return normalizedText(el) !== initial;
    }
    return false;
  };
  const evaluate = () => {
    for (const el of Array.from(tracked)) {
      if (!isDirty(el)) tracked.delete(el);
    }
    return tracked.size > 0;
  };
  const report = (force) => {
    const dirty = evaluate();
    if (dirty === said && force !== true) return;
    said = dirty;
    send(dirty);
  };
  const rememberBaseline = (event, requireTrusted) => {
    if (requireTrusted && !event.isTrusted) return;
    const target = resolveTarget(targetOf(event));
    if (target && target.isContentEditable && !baselines.has(target)) {
      baselines.set(target, normalizedText(target));
    }
  };
  const edited = (event) => {
    if (!event.isTrusted) return;
    const target = resolveTarget(targetOf(event));
    if (!target) return;
    if (isDirty(target)) {
      if (!tracked.has(target)) {
        if (tracked.size >= MAX_TRACKED) evaluate();
        if (tracked.size < MAX_TRACKED) tracked.add(target);
      }
    } else {
      tracked.delete(target);
    }
    report();
  };
  const clearForm = (form) => {
    if (!isElement(form)) return;
    for (const el of Array.from(tracked)) {
      if (el.form === form || (typeof form.contains === "function" && form.contains(el))) {
        tracked.delete(el);
      }
    }
  };
  listen.call(document, "focusin", (event) => rememberBaseline(event, false), true);
  listen.call(document, "beforeinput", (event) => rememberBaseline(event, true), true);
  listen.call(document, "input", edited, true);
  listen.call(document, "change", edited, true);
  listen.call(document, "focusout", () => { if (tracked.size > 0) report(); }, true);
  listen.call(document, "visibilitychange", () => { if (tracked.size > 0) report(); }, true);
  listen.call(document, "keydown", (event) => {
    if (event.isTrusted && !event.repeat && event.key === "Enter" && tracked.size > 0 && typeof setTimeout === "function") {
      setTimeout(() => report(), 50);
    }
  }, true);
  listen.call(document, "submit", (event) => {
    const form = targetOf(event);
    const finish = () => {
      if (!event.defaultPrevented) clearForm(form);
      report();
    };
    if (typeof setTimeout === "function") setTimeout(finish, 0);
    else finish();
  }, true);
  listen.call(document, "reset", (event) => {
    const form = targetOf(event);
    const recheck = () => {
      if (!event.defaultPrevented && isElement(form)) {
        for (const el of Array.from(tracked)) {
          if (el.isContentEditable && typeof form.contains === "function" && form.contains(el)) {
            baselines.set(el, normalizedText(el));
          }
        }
      }
      report();
    };
    if (typeof setTimeout === "function") setTimeout(recheck, 0);
    else recheck();
  }, true);
  listenToBridge("message", (event) => {
    if (event.data !== "${PageMediaDocument.REFRESH}") return;
    if (evaluate()) {
      said = true;
      send(true);
    } else if (said) {
      said = false;
      send(false);
    }
  });
  listen.call(window, "pagehide", (event) => {
    if (!event || !event.persisted) tracked.clear();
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
