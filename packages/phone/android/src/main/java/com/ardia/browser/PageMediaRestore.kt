package com.ardia.browser

import android.os.Bundle
import org.json.JSONObject
import java.net.URI

data class PageMediaRestore(
    val url: String,
    val position: Double,
    val duration: Double,
    val playing: Boolean,
    val title: String,
    val artist: String,
    val hasVideo: Boolean,
    val frameOrigin: String?,
) {
    fun matchesUrl(candidate: String?): Boolean {
        val clean = cleanWebUrl(candidate) ?: return false
        return clean == url
    }

    fun matchesOrigin(origin: String?, isMainFrame: Boolean, pageUrl: String?): Boolean {
        if (!matchesUrl(pageUrl)) return false
        val actual = origin?.let(::originOf) ?: return false
        if (isMainFrame) return actual == originOf(url)
        return frameOrigin != null && actual == frameOrigin
    }

    fun writeTo(bundle: Bundle) {
        bundle.putString(KEY_URL, url)
        bundle.putDouble(KEY_POSITION, position)
        bundle.putDouble(KEY_DURATION, duration)
        bundle.putBoolean(KEY_PLAYING, playing)
        bundle.putString(KEY_TITLE, title)
        bundle.putString(KEY_ARTIST, artist)
        bundle.putBoolean(KEY_HAS_VIDEO, hasVideo)
        if (frameOrigin != null) bundle.putString(KEY_ORIGIN, frameOrigin) else bundle.remove(KEY_ORIGIN)
    }

    fun message(): String = PREFIX + JSONObject()
        .put("url", url)
        .put("position", position)
        .put("duration", duration)
        .put("hasVideo", hasVideo)
        .toString()

    companion object {
        const val PREFIX = "ardiaMediaRestore:"
        const val HELLO = "${PREFIX}hello"
        const val DONE = "${PREFIX}done"
        const val CANCEL = "${PREFIX}cancel"
        private const val KEY_URL = "ardia.media.url"
        private const val KEY_POSITION = "ardia.media.pos"
        private const val KEY_DURATION = "ardia.media.dur"
        private const val KEY_PLAYING = "ardia.media.playing"
        private const val KEY_TITLE = "ardia.media.title"
        private const val KEY_ARTIST = "ardia.media.artist"
        private const val KEY_HAS_VIDEO = "ardia.media.video"
        private const val KEY_ORIGIN = "ardia.media.origin"
        private const val LONGEST_URL = 4096
        private const val END_MARGIN_SECONDS = 0.25

        fun played(report: PageMediaReport): Boolean = report.plays > 0 || report.playback > 0 || report.state == PageMediaState.Playing

        fun from(url: String?, report: PageMediaReport, position: Double, frameOrigin: String?): PageMediaRestore? {
            if (report.state == PageMediaState.None || report.ended) return null
            if (!played(report)) return null
            val duration = report.duration?.takeIf { it.isFinite() && it > 0.0 && it <= PageMediaMessage.LONGEST_DURATION } ?: return null
            if (!position.isFinite() || position <= 0.0 || position >= duration - END_MARGIN_SECONDS) return null
            val cleanUrl = cleanWebUrl(url) ?: return null
            return PageMediaRestore(
                url = cleanUrl,
                position = position,
                duration = duration,
                playing = report.state == PageMediaState.Playing,
                title = PageMediaMessage.cleanText(report.title),
                artist = PageMediaMessage.cleanText(report.artist),
                hasVideo = report.hasVideo,
                frameOrigin = frameOrigin?.let(::originOf),
            )
        }

        fun readFrom(bundle: Bundle?): PageMediaRestore? {
            bundle ?: return null
            val url = cleanWebUrl(bundle.getString(KEY_URL)) ?: return null
            if (!bundle.containsKey(KEY_POSITION) || !bundle.containsKey(KEY_DURATION)) return null
            val duration = bundle.getDouble(KEY_DURATION).takeIf { it.isFinite() && it > 0.0 && it <= PageMediaMessage.LONGEST_DURATION } ?: return null
            val position = bundle.getDouble(KEY_POSITION).takeIf { it.isFinite() && it > 0.0 && it < duration - END_MARGIN_SECONDS } ?: return null
            return PageMediaRestore(
                url = url,
                position = position,
                duration = duration,
                playing = bundle.getBoolean(KEY_PLAYING, false),
                title = PageMediaMessage.cleanText(bundle.getString(KEY_TITLE)),
                artist = PageMediaMessage.cleanText(bundle.getString(KEY_ARTIST)),
                hasVideo = bundle.getBoolean(KEY_HAS_VIDEO, false),
                frameOrigin = bundle.getString(KEY_ORIGIN)?.let(::originOf),
            )
        }

        fun cleanWebUrl(url: String?): String? {
            val raw = url?.takeIf { it.length <= LONGEST_URL && BrowserUrl.isWeb(it) } ?: return null
            val withoutFragment = BrowserUrl.withoutFragment(raw).takeIf { it.length <= LONGEST_URL } ?: return null
            return if (originOf(withoutFragment) != null) withoutFragment else null
        }

        fun originOf(url: String?): String? {
            val raw = url?.takeIf { it.length <= LONGEST_URL && BrowserUrl.isWeb(it) } ?: return null
            val uri = runCatching { URI(raw) }.getOrNull() ?: return null
            val scheme = uri.scheme?.lowercase() ?: return null
            val host = uri.host?.takeIf { it.isNotEmpty() } ?: return null
            if (uri.rawUserInfo != null) return null
            val port = uri.port
            return if (port > 0) "$scheme://$host:$port" else "$scheme://$host"
        }

        val script: String = """
(() => {
  if (typeof ardiaPage === "undefined" || !ardiaPage || typeof ardiaPage.postMessage !== "function" || typeof ardiaPage.addEventListener !== "function") return;
  if (window.__ardiaMediaRestoreInstalled) return;
  window.__ardiaMediaRestoreInstalled = true;
  const prefix = "$PREFIX";
  let target = null;
  let done = false;
  let seeks = 0;
  const roots = [];
  const keep = (root) => {
    if (!done) roots.push(typeof WeakRef === "function" ? new WeakRef(root) : root);
  };
  const finish = () => {
    done = true;
    target = null;
    roots.length = 0;
  };
  const pageUrl = () => {
    try { return String(window.top.location.href).split("#")[0]; } catch (_) { return null; }
  };
  const stillOnPage = () => {
    const here = typeof target.url === "string" ? pageUrl() : null;
    if (here === null || here === target.url) return true;
    finish();
    return false;
  };
  const matches = (el) => {
    if (!target || !(el instanceof HTMLMediaElement)) return false;
    if (target.hasVideo && !(el instanceof HTMLVideoElement)) return false;
    const dur = Number(el.duration);
    if (!isFinite(dur) || dur <= 0 || target.position >= dur - 0.25) return false;
    if (target.duration > 0 && Math.abs(dur - target.duration) > Math.max(5, target.duration * 0.05)) return false;
    return true;
  };
  const seekableCovers = (el, pos) => {
    const ranges = el.seekable;
    if (!ranges || ranges.length === 0) return false;
    for (let i = 0; i < ranges.length; i += 1) {
      if (ranges.start(i) <= pos && pos <= ranges.end(i)) return true;
    }
    return false;
  };
  const reached = (el) => {
    if (done || !matches(el) || Math.abs((Number(el.currentTime) || 0) - target.position) > Math.min(1.0, target.position / 4)) return false;
    finish();
    try { ardiaPage.postMessage("${DONE}"); } catch (_) {}
    return true;
  };
  const attempt = (el) => {
    if (done || !matches(el) || !stillOnPage() || reached(el)) return;
    if (seeks >= 8 || !seekableCovers(el, target.position)) return;
    seeks += 1;
    try { el.currentTime = target.position; } catch (_) {}
    reached(el);
  };
  const scan = () => {
    if (done || !target) return;
    for (let r = 0; r < roots.length; r += 1) {
      const root = typeof WeakRef === "function" && roots[r] instanceof WeakRef ? roots[r].deref() : roots[r];
      if (!root || typeof root.querySelectorAll !== "function") continue;
      const list = root.querySelectorAll("video, audio");
      for (let i = 0; i < list.length; i += 1) {
        if (list[i].readyState >= 1) attempt(list[i]);
        if (done) return;
      }
    }
  };
  ardiaPage.addEventListener("message", (event) => {
    const data = event && typeof event.data === "string" ? event.data : "";
    if (data === "${PageMediaDocument.REFRESH}") {
      if (!done && !target) {
        try { ardiaPage.postMessage("${HELLO}"); } catch (_) {}
      }
      return;
    }
    if (data === "${CANCEL}") {
      finish();
      return;
    }
    if (!data.startsWith(prefix) || done) return;
    try {
      const parsed = JSON.parse(data.slice(prefix.length));
      if (!parsed || typeof parsed !== "object" || typeof parsed.position !== "number") return;
      if (parsed.url !== undefined && typeof parsed.url !== "string") return;
      target = parsed;
      scan();
    } catch (_) {}
  });
  const wire = (root) => {
    if (!root || typeof root.addEventListener !== "function") return;
    keep(root);
    for (const type of ["loadedmetadata", "progress", "canplay", "seeked"]) {
      root.addEventListener(type, (event) => attempt(event.target), { capture: true, passive: true });
    }
  };
  wire(document);
  if (typeof Element !== "undefined" && Element.prototype && Element.prototype.attachShadow) {
    const rawShadow = Element.prototype.attachShadow;
    Element.prototype.attachShadow = function (init) {
      const root = rawShadow.call(this, init);
      wire(root);
      return root;
    };
  }
  try { ardiaPage.postMessage("${HELLO}"); } catch (_) {}
})();
""".trim()
    }
}
