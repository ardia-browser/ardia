#!/usr/bin/env python3
import argparse
import pathlib


LINUX_EDITS = (
    (r'''
  const regExpExec = RegExp.prototype.exec;
''', r'''
      value: (event) => wallNow() - (apply(clockNow, clock, []) - apply(eventTime, event, [])),
    });
  }
''', ''),
    (r'''
    const stickyState = activationProto && Object.getOwnPropertyDescriptor(activationProto, "hasBeenActive");
    const hasBeenActive = stickyState && stickyState.get;
    const neverActivated = () =>
      !!activation && !!isActive && !apply(isActive, activation, []) && !(hasBeenActive && apply(hasBeenActive, activation, []));
''', '', ''),
    (r'''
      if (neverActivated())
        return Promise.reject(new DOMException("getDisplayMedia() requires a user gesture.", "InvalidStateError"));
''', '', r'''
      if (activation && isActive && !apply(isActive, activation, []))
        return Promise.reject(new DOMException("getDisplayMedia() requires transient activation (user gesture).", "InvalidStateError"));
'''),
    (r'''
        send("displayMedia", { id, audio: !!options.audio, systemAudio: options.systemAudio !== "exclude", windowAudio, controller: controller !== undefined, clicked: !!activation && !!isActive && apply(isActive, activation, []) === true });
''', '', r'''
        send("displayMedia", { id, audio: !!options.audio, systemAudio: options.systemAudio !== "exclude", windowAudio, controller: controller !== undefined });
'''),
    (r'''
      (heardBefore && heardBefore === reportedMedia && heardBefore.paused && !heardBefore.ended && !all.some(playingUnmuted) ? heardBefore : null) ||
''', '', ''),
    (r'''
  const isSizeGap = (c) => c === " " || c === "\t" || c === "\n" || c === "\r" || c === "\f";
''', r'''
    return typeof level === "number" && isFinite(level) && level >= 0 && level <= 1 ? ((level * 100 + 0.5) | 0) / 100 : null;
''', r'''
  const artworkOf = (metadata) => {
    const art = metadata && metadata.artwork;
    if (!art || !art.length) return null;
    const size = (a) => Math.max(0, ...String(a.sizes || "0x0").split(/\s+/).map((s) => parseInt(s, 10) || 0));
    return absolute([...art].sort((a, b) => size(b) - size(a))[0].src);
'''),
    (r'''
        artwork: artworkFor(md, el),
''', r'''
        endless: (timeline || el)?.duration === Infinity,
''', r'''
        artwork: artworkOf(md),
        playbackState: sessionState !== "none" ? sessionState : el ? (el.paused || el.ended ? "paused" : "playing") : "none",
        position: onTimeline ? onTimeline.position : (el?.currentTime ?? 0),
        duration: Number.isFinite(duration) ? duration : null,
'''),
    (r'''
        volume: volumeOf(el),
''', '', ''),
    (r'''
      if (!cleared) {
        const age = now() - embedStartedAt;
        schedule(poll, Math.max(INHERITED_ACTIVATION_POLL_MS, Math.min(INHERITED_ACTIVATION_WINDOW_MS, INHERITED_ACTIVATION_WINDOW_MS - age)));
      }
''', '', r'''
      if (!cleared) schedule(poll, INHERITED_ACTIVATION_POLL_MS);
'''),
    (r'''
  const frameActivated = (() => {
''', '', r'''
  const frameActivated = (() => {
    if (isTop) return () => false;
'''),
    (r'''
    if (isTop) {
      const eventTargetGet = Object.getOwnPropertyDescriptor(Event.prototype, "target")?.get;
''', r'''
      };
    }
''', ''),
    (r'''
    noteHeard(m);
    reportNowPlaying();
''', '', r'''
    noteHeard(m);
    if (e.type !== "volumechange") reportNowPlaying();
'''),
    (r'''
    const onRemoved = (e) => {
''', r'''
  const mediaEvents = ["play", "playing", "pause", "ended", "volumechange", "emptied", "seeked", "ratechange", "loadedmetadata", "durationchange"];
''', r'''
    m.addEventListener("pause", () => {
      if (m.isConnected || tracked.has(m)) return;
      reportNowPlaying();
    });
  };
  const mediaEvents = ["play", "playing", "pause", "ended", "volumechange", "emptied", "seeked", "ratechange", "loadedmetadata"];
'''),
    (r'''
  const mediaCommandTarget = (action, inPictureInPicture, pick, timeline) => {
    if (action !== "seekPictureInPictureBy") return { action, el: pick() };
    if (!inPictureInPicture || (timeline || inPictureInPicture).duration === Infinity) return null;
''', '', r'''
  const mediaCommandTarget = (action, inPictureInPicture, pick) => {
    if (action !== "seekPictureInPictureBy") return { action, el: pick() };
    if (!inPictureInPicture) return null;
'''),
    (r'''
    if ((timeline || el)?.duration === Infinity) return null;
''', '', ''),
    (r'''
  const refreshNowPlaying = () => {
''', r'''
    const target = mediaCommandTarget(asked, pictureInPictureMedia(document), () => pickMedia() || playableMedia([...document.querySelectorAll("video,audio")]), timeline);
''', r'''
  handlers.media = ({ action: asked, seconds }) => {
    const target = mediaCommandTarget(asked, pictureInPictureMedia(document), () => pickMedia() || playableMedia([...document.querySelectorAll("video,audio")]));
'''),
    (r'''
      case "volume":
''', r'''
    refreshNowPlaying();
''', r'''
    }
    lastNowPlaying = null;
    reportNowPlaying();
'''),
    (r'''
      return;
    }
    if (eyeField !== el && getFieldProviders().hasOwnToggle(el)) return hideEye();
''', '', r'''
      syncEyeInput();
      return;
    }
    if (eyeField !== el && getFieldProviders().hasOwnToggle(el)) {
      hideEye();
      syncEyeInput();
      return;
    }
'''),
    (r'''
  });
  let eyeListening = false;
''', r'''
      if (!(el instanceof HTMLInputElement) || el !== document.activeElement) syncEyeInput();
''', r'''
    syncEyeInput();
  });
  let eyeListening = false;
  const onEyeInput = guard((e) => {
    const el = e.target;
    if (!(el instanceof HTMLInputElement) || !isPassword(el)) {
      if (!(el instanceof HTMLInputElement)) syncEyeInput();
'''),
    (r'''
      updateEye();
      syncEyeInput();
''', '', r'''
      updateEye();
'''),
    (r'''
    const method = on ? listen : unlisten;
''', '', r'''
    const method = on ? listen : unlisten;
    apply(method, document, ["focusout", onEyeFocusOut, true]);
'''),
    (r'''
  if (typeof HTMLInputElement === "function") syncEyeInput();
''', r'''
      if (eyeListening) onEyeFocusOut(e);
''', r'''
  let eyeInputListening = false;
  let eyeTyping = false;
  const activeIsInput = () => {
    const active = document.activeElement;
    return !!active && (typeof HTMLInputElement === "function" ? active instanceof HTMLInputElement : active.localName === "input");
  };
  let typeWatch = null;
  let typeWatched = null;
  const watchType = (el) => {
    if (el === typeWatched) return true;
    if (typeWatch) {
      try {
        typeWatch.disconnect();
      } catch {
        typeWatch = null;
      }
    }
    typeWatched = null;
    if (!el) return true;
    try {
      const observer = typeWatch || new nativeMutationObserver(updateEye);
      observer.observe(el, { attributes: true, attributeFilter: ["type"] });
      typeWatch = observer;
      typeWatched = el;
      return true;
    } catch {
      return false;
    }
  };
  const syncEyeInput = () => {
    if (revealedField && revealedField.isConnected === false) conceal();
    if (eyeField && eyeField.isConnected === false) hideEye();
    const active = document.activeElement;
    const onInput = activeIsInput();
    const onPassword = onInput && isPassword(active);
    if (!eyeField && !revealedField && !onPassword) setEyeListeners(false);
    const watched = watchType(onInput ? active : null);
    if (!onInput && !eyeField && !revealedField) setEyeInput(false, false);
    else if (eyeInputListening) setEyeInput(true, onPassword || !!eyeField || !!revealedField || !watched);
  };
  const onEyeInputFocusOut = guard(syncEyeInput);
  const setEyeInput = (on, typing) => {
    if (typing !== eyeTyping) {
      eyeTyping = typing;
      const inputMethod = typing ? listen : unlisten;
      apply(inputMethod, document, ["input", onEyeInput, true]);
    }
    if (on === eyeInputListening) return;
    eyeInputListening = on;
    const method = on ? listen : unlisten;
    apply(method, document, ["focusout", onEyeInputFocusOut, true]);
  };
  setEyeInput(activeIsInput(), false);
  syncEyeInput();
  addEventListener("submit", conceal, true);
  addEventListener("pagehide", conceal, true);
  document.addEventListener(
    "focusin",
    guard((e) => {
      const el = e.target instanceof HTMLInputElement ? e.target : document.activeElement;
      if (el instanceof HTMLInputElement) setEyeInput(true, eyeTyping);
      if (el instanceof HTMLInputElement && isPassword(el)) {
        setEyeListeners(true);
        updateEye();
      } else if (eyeListening) {
        updateEye();
      }
'''),
    (r'''
    const getAttributeNS = Element.prototype.getAttributeNS;
    const test = matchesPattern;
''', '', r'''
    const getAttributeNS = Element.prototype.getAttributeNS;
    const test = RegExp.prototype.test;
'''),
    (r'''
    const clickCountGet = window.UIEvent && Object.getOwnPropertyDescriptor(UIEvent.prototype, "detail")?.get;
    const clickCount = (e) => (clickCountGet ? apply(clickCountGet, e, []) : 0);
''', '', ''),
    (r'''
    const urlHref = getter(URL.prototype, "href");
''', r'''
    const svgHref = (el) => apply(getAttribute, el, ["href"]) ?? apply(getAttributeNS, el, ["http://www.w3.org/1999/xlink", "href"]);
''', r'''
    const querySelector = Document.prototype.querySelector;
    const selectionOf = Document.prototype.getSelection;
    const collapsed = getter(Selection.prototype, "isCollapsed");
    const now = () => apply(dateNow, Date, []);
'''),
    (r'''
        const raw = svgHref(el);
        return raw === null ? "" : urlHref(new URLCtor(raw, baseURI(el)));
''', '', r'''
        const raw = apply(getAttribute, el, ["href"]) ?? apply(getAttributeNS, el, ["http://www.w3.org/1999/xlink", "href"]);
        return raw === null ? "" : new URLCtor(raw, baseURI(el)).href;
'''),
    (r'''
    let linkFocused = false;
''', r'''
    addEventListener("pagehide", reportLinkFocus, true);
''', ''),
    (r'''
    const plainAttribute = (el, name) => apply(getAttributeNS, el, [null, name]);
''', r'''
      return own !== null ? own : baseTarget();
''', r'''
    const targetOf = (link) => {
      const own = apply(getAttribute, link, ["target"]);
      if (own !== null) return own;
      const base = apply(querySelector, document, ["base[target]"]);
      return base ? apply(getAttribute, base, ["target"]) || "" : "";
'''),
    (r'''
    const noteOpening = (url, blankWindow, mouse) => {
      openingsNoted++;
      send("newTabLink", blankWindow ? { url, blankWindow: true } : mouse ? { url, mouse: true } : { url });
''', '', r'''
    const noteOpening = (url, blankWindow) => {
      openingsNoted++;
      send("newTabLink", blankWindow ? { url, blankWindow: true } : { url });
'''),
    (r'''
    const matches = (pattern, text) => apply(regExpExec, pattern, [text]) !== null;
''', r'''
      ]);
    };
''', ''),
    (r'''
      if (url && apply(test, /^https?:/i, [url])) {
        const mouse = !cancelled && clickCount(e) > 0 && matches(/^_blank$/i, targetOf(link));
        noteOpening(url, cancelled, mouse);
      }
''', '', r'''
      if (url && apply(test, /^https?:/i, [url])) noteOpening(url, cancelled);
'''),
    (r'''
      noteAppLinkTab(e, hit);
      if (!peekable(hit)) return;
      const path = hit.path;
''', '', r'''
      if (!peekable(hit)) return;
      const path = apply(composedPath, e, []);
'''),
    (r'''
        const url = urlHref(new URLCtor(raw, baseURI(document)));
''', '', r'''
        const url = new URLCtor(raw, baseURI(document)).href;
'''),
    (r'''
      const test = matchesPattern;
      const then = Promise.prototype.then;
      const { defineProperty, getOwnPropertyDescriptor, getPrototypeOf } = Object;
''', '', r'''
      const { test } = RegExp.prototype;
      const then = Promise.prototype.then;
'''),
    (r'''
      let refusedAddress = "";
''', '', ''),
    (r'''
      const SHADOW_DEPTH = 8;
''', r'''
          if (refused && stalled(m) && keysHoldItBack(refusedStage)) needsProtectedPlayback(refused, refusedStage);
''', r'''
      const anyProgressed = () => [...attempted, ...document.querySelectorAll("video, audio")].some(progressed);
      const after = (ms, fn) => setTimeout(guard(fn), ms);
      const stalled = (m) => !m.paused && !m.ended && !progressed(m);
      const judgeAttempt = (m) =>
        after(GRACE_MS, () => {
          if (refused && stalled(m)) needsProtectedPlayback(refused, refusedStage);
'''),
    (r'''
        else if (e.type === "playing") cancelOffer();
''', r'''
      const drmMediaEvents = ["play", "playing", "encrypted", "waitingforkey", "error"];
''', r'''
        else if (e.type === "encrypted" || e.type === "waitingforkey") onNeedsKey(m);
        else if (e.type === "error") onMediaError(m);
      };
      const drmMediaEvents = ["play", "encrypted", "waitingforkey", "error"];
'''),
    (r'''
      addEventListener("pagehide", guard(cancelOffer));
''', r'''
        if (stage === "createMediaKeys" ? (isTop || activated) && showsPlayer() : activated) armOffer(keySystem, stage);
''', r'''
      const onRefused = (keySystem, activated, stage) => {
        if (drmSent) return;
        if (!refused || (refusedStage === "access" && stage !== "access")) {
          refused = keySystem;
          refusedStage = stage;
        }
        for (const m of attempted) if (stalled(m)) judgeAttempt(m);
        if (activated)
          after(GRACE_MS, () => {
            if (!anyProgressed()) needsProtectedPlayback(refused || keySystem, refusedStage || stage);
          });
'''),
    (r'''
          const remember = guard((access) => {
            watchKeys(access);
            if (activated) grantedOnActivation.add(access);
          });
''', '', r'''
          const remember = guard((access) => activated && access && typeof access === "object" && grantedOnActivation.add(access));
'''),
    (r'''
      let watchingKeys = false;
''', r'''
        const keySystemOf = getOwnPropertyDescriptor(accessProto, "keySystem");
''', r'''
      const AccessType = window.MediaKeySystemAccess;
      const createKeys = AccessType && AccessType.prototype.createMediaKeys;
      const keySystemOf = AccessType && Object.getOwnPropertyDescriptor(AccessType.prototype, "keySystem");
      if (typeof createKeys === "function" && keySystemOf && typeof keySystemOf.get === "function") {
'''),
    (r'''
        defineProperty(accessProto, "createMediaKeys", {
          ...getOwnPropertyDescriptor(accessProto, "createMediaKeys"),
''', '', r'''
        Object.defineProperty(AccessType.prototype, "createMediaKeys", {
          ...Object.getOwnPropertyDescriptor(AccessType.prototype, "createMediaKeys"),
'''),
    (r'''
        const keyStatusesOf = SessionType && getOwnPropertyDescriptor(SessionType.prototype, "keyStatuses");
''', '', r'''
        const keyStatusesOf = SessionType && Object.getOwnPropertyDescriptor(SessionType.prototype, "keyStatuses");
'''),
    (r'''
          defineProperty(KeysType.prototype, "createSession", {
''', r'''
          });
        }
      });
''', r'''
          Object.defineProperty(KeysType.prototype, "createSession", {
            ...Object.getOwnPropertyDescriptor(KeysType.prototype, "createSession"),
            value: wrappedSession,
          });
          Object.defineProperty(SessionType.prototype, "update", {
            ...Object.getOwnPropertyDescriptor(SessionType.prototype, "update"),
            value: wrappedUpdate,
          });
        }
      }
'''),
    (r'''
    const withControl = getterOf(MouseEvent.prototype, "ctrlKey");
''', '', ''),
    (r'''
    let controlHeld = false;
    const isPinch = (e) => withControl(e) && !controlHeld;
''', '', ''),
    (r'''
      if (isPinch(e)) return;
''', r'''
      controlHeld = !!message.control;
''', r'''
      const handled = prevented(e) || !cancelable(e);
      if (!handled) apply(cancel, e, []);
      send("commandWheel", { handled, dy: deltaY(e) });
    });
    handlers.commandWheel = (message) => {
      if (!(message && message.armed)) return disarm();
'''),
    (r'''
  const documentGetter = (name) => {
''', r'''
    send("exclusive", { held, pointerLock });
''', r'''
  let hadExclusive = false;
  const tellExclusive = guard(() => {
    const held = !!(document.pointerLockElement || document.fullscreenElement);
    hadExclusive ||= held;
    send("exclusive", { held });
'''),
    (r'''
  const documentHasFocus = Document.prototype.hasFocus;
''', r'''
    })
  );
''', ''),
    (r'''
    typeof idleCallback === "function" ? apply(idleCallback, window, [fn, { timeout: THEME_IDLE_WAIT_MS }]) : fn();
''', '', r'''
    typeof idleCallback === "function" ? apply(idleCallback, window, [fn, { timeout: THEME_IDLE_WAIT_MS }]) : fn();
  const clock = window.performance;
'''),
    (r'''
    }, PAGE_THEME_GAP_MS);
  };
''', '', r'''
    }, PAGE_THEME_GAP_MS);
  };
  handlers.resampleTheme = () => {
    lastTheme = undefined;
    queuePageTheme();
  };
'''),
    (r'''
  const THEME_FIRST_PAINT_WAIT_MS = 100;
''', r'''
  onReady(startThemeAfterFirstPaint);
''', r'''
  onReady(startTheme);
'''),
    (r'''
  const startedVideos = new WeakSet();
''', r'''
  for (const type of ["load", "loadeddata", "playing"]) document.addEventListener(type, pictureReady, true);
''', ''),
    (r'''
    const height = getter(window, "innerHeight");
    const test = matchesPattern;
''', '', r'''
    const height = getter(window, "innerHeight");
    const test = RegExp.prototype.test;
'''),
    (r'''
  if (web && isTop && typeof ToggleEvent === "function" && typeof CSSStyleDeclaration === "function") {
''', r'''
    }
  }

''', ''),
)


def linux_script(shared):
    parts, at = [], 0
    for edit in LINUX_EDITS:
        first, last, replacement = (text.removeprefix('\n') for text in edit)
        for anchor in filter(None, (first, last)):
            if shared.count(anchor) != 1:
                raise ValueError(f'the shared page script no longer has exactly one {anchor.strip()!r}: update LINUX_EDITS')
        start = shared.index(first)
        end = start + len(first)
        if last:
            end = shared.index(last) + len(last)
        if start < at or end < start + len(first):
            raise ValueError(f'the shared page script moved {first.strip()!r}: put LINUX_EDITS in its order')
        parts += [shared[at:start], replacement]
        at = end
    return ''.join(parts) + shared[at:]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--input', type=pathlib.Path, required=True)
    parser.add_argument('--output', type=pathlib.Path, required=True)
    args = parser.parse_args()
    try:
        source = linux_script(args.input.read_text())
    except ValueError as error:
        parser.error(str(error))
    delimiter = 'ardia_page'
    if f'){delimiter}"' in source:
        parser.error('page script contains the C++ literal delimiter')
    text = ('#ifndef ARDIA_LINUX_PAGE_SCRIPT_H_\n'
            '#define ARDIA_LINUX_PAGE_SCRIPT_H_\n'
            'namespace ardia {\n'
            f'inline constexpr char kArdiaLinuxPageScript[] = R"{delimiter}({source}){delimiter}";\n'
            '}\n'
            '#endif\n')
    args.output.parent.mkdir(parents=True, exist_ok=True)
    if not args.output.exists() or args.output.read_text() != text:
        args.output.write_text(text)


if __name__ == '__main__':
    main()
