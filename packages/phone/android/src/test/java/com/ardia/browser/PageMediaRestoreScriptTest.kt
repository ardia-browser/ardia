package com.ardia.browser

import java.io.File
import java.util.concurrent.TimeUnit
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.BeforeClass
import org.junit.Test

class PageMediaRestoreScriptTest {
    companion object {
        private lateinit var seen: JSONObject

        private val driver = """
const vm = require("vm");
const fs = require("fs");
const source = fs.readFileSync(process.argv[2], "utf8");
const page = "https://video.example/watch?v=1";
const target = (position, duration, extra) => "ardiaMediaRestore:" + JSON.stringify(Object.assign({ url: page, position, duration, hasVideo: true }, extra || {}));
class EventTarget {
  constructor() { this.listeners = {}; }
  addEventListener(type, listener) { (this.listeners[type] = this.listeners[type] || []).push(listener); }
  dispatch(type, target) { for (const listener of this.listeners[type] || []) listener({ type, target }); }
}
class Root extends EventTarget {
  constructor() { super(); this.media = []; }
  querySelectorAll() { return this.media.slice(); }
}
class Element extends EventTarget {
  attachShadow() { return new Root(); }
}
class HTMLMediaElement extends Element {
  constructor(root, duration) { super(); this.root = root; root.media.push(this); this.duration = duration; this.readyState = 0; this.ranges = []; this.time = 0; this.seeks = 0; }
  get seekable() { const ranges = this.ranges; return { length: ranges.length, start: (i) => ranges[i][0], end: (i) => ranges[i][1] }; }
  get currentTime() { return this.time; }
  set currentTime(value) {
    this.seeks += 1;
    let best = 0;
    for (const [start, end] of this.ranges) {
      const clamped = Math.min(Math.max(value, start), end);
      if (Math.abs(clamped - value) < Math.abs(best - value)) best = clamped;
    }
    this.time = best;
  }
  fire(type) { this.root.dispatch(type, this); }
}
class HTMLVideoElement extends HTMLMediaElement {}
const open = (href) => {
  const posted = [];
  const bridge = [];
  const document = new Root();
  const context = {
    ardiaPage: { postMessage: (text) => posted.push(text), addEventListener: (type, listener) => bridge.push(listener) },
    Element,
    HTMLMediaElement,
    HTMLVideoElement,
    document,
    location: { href },
  };
  context.window = context;
  context.top = context;
  vm.createContext(context);
  vm.runInContext(source, context);
  const tell = (text) => bridge.forEach((listener) => listener({ data: text }));
  const video = (root, duration) => {
    const el = new HTMLVideoElement(root || document, duration);
    el.readyState = 4;
    el.ranges = [[0, duration]];
    return el;
  };
  const done = () => posted.filter((text) => text === "ardiaMediaRestore:done").length;
  return { context, document, tell, video, done };
};
const seen = {};

{
  const tab = open(page);
  tab.tell(target(120, 600));
  tab.context.location.href = "https://video.example/watch?v=2";
  const el = tab.video(null, 600);
  el.fire("canplay");
  seen.movedAwaySeeks = el.seeks;
  seen.movedAwayTime = el.currentTime;
  seen.movedAwayDone = tab.done();
}
{
  const tab = open(page);
  tab.tell(target(120, 600));
  tab.tell("ardiaMediaRestore:cancel");
  const el = tab.video(null, 600);
  el.fire("canplay");
  seen.cancelledSeeks = el.seeks;
  seen.cancelledDone = tab.done();
}
{
  const tab = open(page + "#chapter-2");
  tab.tell(target(120, 600));
  const el = tab.video(null, 600);
  el.fire("canplay");
  seen.samePageTime = el.currentTime;
  seen.samePageDone = tab.done();
}
{
  const tab = open(page);
  tab.tell(target(1, 3));
  const el = tab.video(null, 3);
  el.fire("canplay");
  seen.shortTime = el.currentTime;
  seen.shortDone = tab.done();
}
{
  const tab = open(page);
  tab.tell(target(2.9, 3));
  const el = tab.video(null, 3);
  el.fire("canplay");
  seen.shortNearEndSeeks = el.seeks;
  seen.shortNearEndDone = tab.done();
}
{
  const tab = open(page);
  tab.tell(target(120, 600));
  const el = tab.video(null, 600);
  el.ranges = [[0, 10]];
  el.fire("canplay");
  el.fire("progress");
  seen.partialTime = el.currentTime;
  seen.partialDone = tab.done();
  el.ranges = [[0, 600]];
  el.fire("progress");
  seen.coveredTime = el.currentTime;
  seen.coveredDone = tab.done();
}
{
  const tab = open(page);
  const host = new tab.context.Element();
  const shadow = host.attachShadow({ mode: "closed" });
  const el = tab.video(shadow, 600);
  el.fire("loadedmetadata");
  el.fire("canplay");
  tab.tell(target(120, 600));
  seen.shadowTime = el.currentTime;
  seen.shadowDone = tab.done();
}
console.log(JSON.stringify(seen));
""".trimIndent()

        @BeforeClass
        @JvmStatic
        fun runScript() {
            val folder = kotlin.io.path.createTempDirectory("page-media-restore-script").toFile()
            try {
                val script = File(folder, "script.js").apply { writeText(PageMediaRestore.script) }
                val drive = File(folder, "drive.js").apply { writeText(driver) }
                val process = ProcessBuilder("node", drive.absolutePath, script.absolutePath).redirectErrorStream(true).start()
                val output = process.inputStream.bufferedReader().readText()
                assertTrue("node finished", process.waitFor(30, TimeUnit.SECONDS))
                assertEquals(output, 0, process.exitValue())
                seen = JSONObject(output.trim().lines().last())
            } finally {
                folder.deleteRecursively()
            }
        }
    }

    @Test
    fun aSameDocumentMoveToAnotherUrlCancelsAPendingRestore() {
        assertEquals(0, seen.getInt("movedAwaySeeks"))
        assertEquals(0.0, seen.getDouble("movedAwayTime"), 0.0)
        assertEquals(0, seen.getInt("movedAwayDone"))
        assertEquals(0, seen.getInt("cancelledSeeks"))
        assertEquals(0, seen.getInt("cancelledDone"))
        assertEquals(120.0, seen.getDouble("samePageTime"), 0.001)
        assertEquals(1, seen.getInt("samePageDone"))
    }

    @Test
    fun aShortCapturedVideoRestoresButNotWithinTheEndMargin() {
        assertEquals(1.0, seen.getDouble("shortTime"), 0.001)
        assertEquals(1, seen.getInt("shortDone"))
        assertEquals(0, seen.getInt("shortNearEndSeeks"))
        assertEquals(0, seen.getInt("shortNearEndDone"))
    }

    @Test
    fun aPartlyBufferedVideoWaitsUntilTheTargetIsSeekableAndReached() {
        assertEquals(0.0, seen.getDouble("partialTime"), 0.0)
        assertEquals(0, seen.getInt("partialDone"))
        assertEquals(120.0, seen.getDouble("coveredTime"), 0.001)
        assertEquals(1, seen.getInt("coveredDone"))
    }

    @Test
    fun aShadowRootVideoLoadedBeforeTheTargetStillRestores() {
        assertEquals(120.0, seen.getDouble("shadowTime"), 0.001)
        assertEquals(1, seen.getInt("shadowDone"))
    }

    @Test
    fun theTargetCarriesTheKeptPageUrl() {
        val restore = PageMediaRestore("https://video.example/watch?v=1", 120.0, 600.0, false, "", "", true, null)
        val sent = JSONObject(restore.message().removePrefix(PageMediaRestore.PREFIX))
        assertEquals("https://video.example/watch?v=1", sent.getString("url"))
    }
}
