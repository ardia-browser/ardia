package com.ardia.android.browse

import com.ardia.browser.Page
import com.ardia.browser.PageState
import java.lang.reflect.Proxy
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ElementZapTest {
    private val ad = ZapNode("div", classes = listOf("ad-slot", "sticky", "third"))
    private val aside = ZapNode("aside", nth = 2)
    private val main = ZapNode("main", id = "content")
    private val body = ZapNode("body")
    private val chain = listOf(ad, aside, main, body)

    @Test
    fun segmentsPreferIdsThenCleanClassesThenPosition() {
        assertEquals("#content", ZapSelector.segment(main))
        assertEquals("div.ad-slot.sticky", ZapSelector.segment(ad))
        assertEquals("aside:nth-of-type(2)", ZapSelector.segment(aside))
        assertEquals("p", ZapSelector.segment(ZapNode("P")))
        assertEquals("span.ok", ZapSelector.segment(ZapNode("span", id = "1bad", classes = listOf("a:b", "ok", "{x}"))))
        assertNull(ZapSelector.segment(body))
        assertNull(ZapSelector.segment(ZapNode("svg:rect")))
    }

    @Test
    fun selectorsWalkUpToTheNearestIdWithoutChildCombinators() {
        assertEquals("#content aside:nth-of-type(2) div.ad-slot.sticky", ZapSelector.build(chain, 0))
        assertEquals("#content aside:nth-of-type(2)", ZapSelector.build(chain, 1))
        assertEquals("#content", ZapSelector.build(chain, 2))
        assertNull(ZapSelector.build(chain, 3))
        assertNull(ZapSelector.build(chain, -1))
    }

    @Test
    fun selectorsStopAtFourSegments() {
        val deep = (1..8).map { ZapNode("div", classes = listOf("level$it")) }
        assertEquals("div.level4 div.level3 div.level2 div.level1", ZapSelector.build(deep, 0))
    }

    @Test
    fun everyBuiltSelectorPassesTheStoreRules() {
        val messy = listOf(
            ZapNode("div", id = "a".repeat(200), classes = listOf("x".repeat(70), "ok_1", "-fine", "--custom", "9no")),
            ZapNode("section", classes = listOf("\u00e9t\u00e9", "\u043a\u043b\u0430\u0441\u0441")),
            ZapNode("article", nth = 7),
        )
        for (depth in messy.indices) {
            val selector = ZapSelector.build(messy, depth) ?: continue
            assertTrue(selector, ZapSelector.isClean(selector))
            assertTrue(selector.all { it.code < 128 })
            assertTrue(selector.toByteArray().size <= ZapSelector.LONGEST)
            listOf('{', '}', ';', '<', '>').forEach { assertFalse(selector, it in selector) }
        }
        assertEquals("article:nth-of-type(7) section div.ok_1.-fine", ZapSelector.build(messy, 0))
    }

    @Test
    fun cleanSelectorsMirrorTheRustValidation() {
        assertTrue(ZapSelector.isClean("div.ad"))
        assertTrue(ZapSelector.isClean("a[href=\"x]y\"]"))
        assertTrue(ZapSelector.isClean("li:nth-of-type(2)"))
        assertFalse(ZapSelector.isClean(""))
        assertFalse(ZapSelector.isClean(" div"))
        assertFalse(ZapSelector.isClean("div{display:block}"))
        assertFalse(ZapSelector.isClean("div;"))
        assertFalse(ZapSelector.isClean("<script>"))
        assertFalse(ZapSelector.isClean("ul > li"))
        assertFalse(ZapSelector.isClean("div\\31"))
        assertFalse(ZapSelector.isClean("@media"))
        assertFalse(ZapSelector.isClean("div/* x */"))
        assertFalse(ZapSelector.isClean("div:not(.a"))
        assertFalse(ZapSelector.isClean("div]"))
        assertFalse(ZapSelector.isClean("a[title='x]"))
        assertFalse(ZapSelector.isClean("div\u00a0p"))
        assertFalse(ZapSelector.isClean("div\tp"))
        assertTrue(ZapSelector.isClean("d".repeat(512)))
        assertFalse(ZapSelector.isClean("d".repeat(513)))
    }

    @Test
    fun widerAndNarrowerMoveThroughUsableAncestors() {
        val session = ZapSession("example.com")
        assertNull(session.selector)
        assertFalse(session.canWider)
        assertEquals("#content aside:nth-of-type(2) div.ad-slot.sticky", session.pick(chain))
        assertFalse(session.canNarrower)
        assertTrue(session.canWider)
        assertEquals("#content aside:nth-of-type(2)", session.wider())
        assertEquals("#content", session.wider())
        assertFalse(session.canWider)
        assertEquals("#content", session.wider())
        assertEquals("#content aside:nth-of-type(2)", session.narrower())
        assertEquals("#content aside:nth-of-type(2) div.ad-slot.sticky", session.narrower())
        assertEquals("#content aside:nth-of-type(2) div.ad-slot.sticky", session.narrower())
    }

    @Test
    fun aReadOverlappingFailedUndoRetriesAfterTheWriteFinishes() = runBlocking {
        val writes = ZapWrites()
        val host = "a.example"
        val first = CompletableDeferred<Unit>()
        val retried = CompletableDeferred<Unit>()
        var calls = 0
        val result = async(start = CoroutineStart.UNDISPATCHED) {
            writes.readStable(host) {
                if (++calls == 1) {
                    first.await()
                    retried.complete(Unit)
                    emptyList()
                } else listOf("#saved")
            }
        }
        assertTrue(writes.begin(host))
        first.complete(Unit)
        retried.await()
        assertFalse(result.isCompleted)
        writes.finish(host)
        assertEquals(listOf("#saved"), result.await())
        assertEquals(2, calls)
    }

    @Test
    fun undoingAnAlreadyClearedHideExcludesItFromRetry() {
        val writes = ZapWrites()
        val host = "a.example"
        val clear = ZapChange.Cleared(listOf("#a", "#b"))
        val picker = ZapState(host, rulesLoaded = true).record(ZapChange.Hidden("#a")).record(clear)
        writes.deferUndo(host, clear, 5000uL)
        val stale = requireNotNull(writes.interruptedRestore.value)
        val earlier = picker.dropUndo().history.single() as ZapChange.Hidden
        assertTrue(writes.begin(host))
        writes.commit(host, listOf(earlier.selector))
        writes.finish(host)
        assertFalse(writes.begin(host, stale.sequence))
        val retry = requireNotNull(writes.interruptedRestore.value)
        assertTrue(retry.atCapacity)
        assertEquals(listOf("#b"), retry.selectors)
        assertTrue(writes.begin(host))
        writes.commit(host, listOf("#b"))
        writes.finish(host)
        assertNull(writes.interruptedRestore.value)
    }

    @Test
    fun unrelatedSameSiteEditsKeepEachInterruptedUndoAvailable() {
        val writes = ZapWrites()
        val host = "a.example"
        writes.offer(InterruptedRestore(host, listOf("#first"), 0L))
        assertTrue(writes.begin(host))
        val version = writes.commit(host, listOf("#other"))
        writes.offer(InterruptedRestore(host, listOf("#second"), version))
        writes.finish(host)
        val first = requireNotNull(writes.interruptedRestore.value)
        assertEquals(listOf("#first"), first.selectors)
        assertTrue(writes.begin(host, first.sequence))
        writes.commit(host, first.selectors)
        writes.finish(host)
        val second = requireNotNull(writes.interruptedRestore.value)
        assertEquals(listOf("#second"), second.selectors)
        assertEquals(writes.version(host), second.sequence)
    }

    @Test
    fun unsupportedStoredRulesRemainRemovableWithoutReachingTheRenderer() {
        val selector = "ul > li"
        val review = ZapState("a.example", reviewing = true).withHidden(listOf(selector))
        assertTrue(review.canClear)
        assertEquals(listOf(selector), review.hidden)
        assertTrue(review.concealed.isEmpty())
        assertEquals(review, review.toggleHighlight(selector))
        val cleared = review.record(ZapChange.Cleared(review.hidden))
        assertFalse(cleared.canReview)
        assertTrue(cleared.afterUndo().concealed.isEmpty())
    }

    @Test
    fun clearAllSupersedesOlderRecoveryOnlyForItsSite() {
        val writes = ZapWrites()
        val host = "a.example"
        writes.offer(InterruptedRestore(host, listOf("#old"), 0L))
        writes.deferUndo(host, ZapChange.Cleared(listOf("#blocked")), 5000uL)
        writes.offer(InterruptedRestore("b.example", listOf("#other"), 0L))
        assertTrue(writes.begin(host))
        val next = writes.commit(host, listOf("#new"), clearedSite = true)
        writes.offer(InterruptedRestore(host, listOf("#new"), next))
        writes.finish(host)
        val other = requireNotNull(writes.interruptedRestore.value)
        assertEquals("b.example", other.host)
        writes.dismiss(other)
        val latest = requireNotNull(writes.interruptedRestore.value)
        assertEquals(listOf("#new"), latest.selectors)
        writes.dismiss(latest)
        assertNull(writes.interruptedRestore.value)
    }

    @Test
    fun deferredUndoKeepsItsOriginThroughRetriesAndUnrelatedEdits() {
        val type = Page::class.java
        val page = Proxy.newProxyInstance(type.classLoader, arrayOf(type)) { _, method, _ -> method.name == "isPrivate" } as Page
        val writes = ZapWrites()
        val host = "a.example"
        writes.deferUndo(host, ZapChange.Cleared(listOf("#old")), 5000uL, page)
        val edit = requireNotNull(writes.interruptedRestore.value)
        assertTrue(writes.begin(host))
        writes.retry(edit, limit = 5000uL)
        writes.finish(host)
        assertTrue(writes.begin(host))
        writes.commit(host, listOf("#other"))
        writes.finish(host)
        assertTrue(writes.interruptedRestore.value?.origin === page)
        assertTrue(writes.interruptedRestore.value?.privateMode == true)
    }

    @Test
    fun retryGuidanceFollowsTheStoreLimitAcrossAttempts() {
        val writes = ZapWrites()
        val host = "a.example"
        writes.deferUndo(host, ZapChange.Cleared(listOf("#a")), 100uL)
        val edit = requireNotNull(writes.interruptedRestore.value)
        assertTrue(edit.message.contains("affected site"))
        assertTrue(writes.begin(host))
        writes.retry(edit, 5000uL)
        writes.finish(host)
        assertTrue(requireNotNull(writes.interruptedRestore.value).message.contains("any site"))
    }

    @Test
    fun commitsReachOtherLiveTabsOnTheSiteOnce() {
        fun tab(id: String, host: String, live: Boolean = true, privateMode: Boolean = false): Page {
            val type = Page::class.java
            val state = MutableStateFlow(PageState(url = host, isLive = live))
            return Proxy.newProxyInstance(type.classLoader, arrayOf(type)) { _, method, _ ->
                when (method.name) {
                    "isPrivate" -> privateMode
                    "getId" -> id
                    "getState" -> state
                    else -> error(method.name)
                }
            } as Page
        }
        val host = "a.example"
        val shown = tab("shown", host)
        val origin = tab("origin", host)
        val pages = sequenceOf(
            origin, shown, tab("third", host), origin, tab("other", "b.example"),
            tab("closed", host, false), tab("private", host, privateMode = true),
        )
        assertEquals(listOf("origin", "third"), matchingBackgroundPages(pages, shown, false, host) { it }.map { it.id }.toList())
        assertEquals(listOf("private"), matchingBackgroundPages(pages, shown, true, host) { it }.map { it.id }.toList())
    }

    @Test
    fun duplicateHidePreservesInterruptedUndo() {
        val writes = ZapWrites()
        val host = "a.example"
        writes.offer(InterruptedRestore(host, listOf("#previous"), 0L))
        assertTrue(writes.begin(host))
        assertEquals(0L, writes.commit(host, emptyList()))
        writes.finish(host)
        assertEquals(listOf("#previous"), writes.interruptedRestore.value?.selectors)
    }

    @Test
    fun pickerUndoAtCapacitySurvivesFreeingSpaceOnAnotherSite() {
        val writes = ZapWrites()
        val host = "a.example"
        val change = ZapChange.Cleared(listOf("#a", "#b"))
        val picker = ZapState(host, rulesLoaded = true).record(change)
        assertTrue(writes.begin(host))
        writes.deferUndo(host, change, 5000uL)
        assertTrue(picker.dropUndo().history.isEmpty())
        writes.finish(host)
        assertTrue(writes.begin("b.example"))
        writes.commit("b.example", listOf("#other"))
        writes.finish("b.example")
        val retry = requireNotNull(writes.interruptedRestore.value)
        assertTrue(retry.atCapacity)
        assertEquals(change.selectors, retry.selectors)
        assertTrue(writes.begin(host, retry.sequence))
        writes.commit(host, retry.selectors)
        writes.finish(host)
        assertNull(writes.interruptedRestore.value)
    }

    @Test
    fun interruptedRestoresSurviveOtherSitesAndFailedWrites() {
        val writes = ZapWrites()
        val first = InterruptedRestore("a.example", listOf("#a"), 0L)
        val second = InterruptedRestore("b.example", listOf("#b"), 0L)
        writes.offer(first)
        writes.offer(second)
        assertEquals(first, writes.interruptedRestore.value)
        assertTrue(writes.begin(first.host))
        assertFalse(writes.begin(first.host, first.sequence))
        assertEquals(second, writes.interruptedRestore.value)
        writes.finish(first.host)
        writes.dismiss(first)
        assertEquals(first.selectors, writes.interruptedRestore.value?.selectors)
        assertTrue(writes.begin(first.host))
        writes.commit(first.host, first.selectors)
        writes.finish(first.host)
        assertEquals(second, writes.interruptedRestore.value)
    }

    @Test
    fun capacityRetryRemainsAvailableAfterAnotherSitesUndo() {
        val writes = ZapWrites()
        val retry = InterruptedRestore("a.example", listOf("#a"), 0L, limit = 5000uL)
        val other = InterruptedRestore("b.example", listOf("#b"), 0L)
        writes.offer(retry)
        writes.offer(other)
        assertEquals(other, writes.interruptedRestore.value)
        writes.dismiss(other)
        assertEquals(retry, writes.interruptedRestore.value)
        writes.dismiss(retry)
        assertEquals(null, writes.interruptedRestore.value)
    }

    @Test
    fun passiveSnapshotsCannotOverwriteActiveOrCommittedWrites() {
        val writes = ZapWrites()
        val host = "a.example"
        val sequence = writes.version(host)
        assertTrue(writes.begin(host))
        assertFalse(writes.canApplyRead(host, sequence))
        assertTrue(writes.canApplyRead("b.example", 0L))
        val committed = writes.commit(host, listOf("#item"))
        writes.finish(host)
        assertFalse(writes.canApplyRead(host, sequence))
        assertTrue(writes.canApplyRead(host, committed))
    }

    @Test
    fun interruptedUndoCannotRaceANewerClearAndCanRetryFailedWrites() {
        val writes = ZapWrites()
        val host = "example.com"
        val edit = writes.version(host)
        assertTrue(writes.begin(host, edit))
        assertFalse(writes.begin(host))
        writes.finish(host)
        assertTrue(writes.begin(host, edit))
        writes.finish(host)
        assertTrue(writes.begin(host))
        assertFalse(writes.begin(host, edit))
        assertTrue(writes.begin("other.example"))
        writes.commit(host, listOf("#item"))
        writes.finish(host)
        assertFalse(writes.begin(host, edit))
        assertTrue(writes.begin(host))
    }

    @Test
    fun undoTracksOnlySessionChangesAndGroupsClearAll() {
        val saved = ZapState("example.com", rulesLoaded = true, hidden = listOf("#promo", "footer"))
        assertEquals(true, saved.history.isEmpty())
        val hide = ZapChange.Hidden(".banner")
        val changed = saved.record(hide)
        val clear = ZapChange.Cleared(changed.hidden)
        val cleared = changed.copy(reviewing = true).record(clear)
        assertTrue(cleared.hidden.isEmpty())
        assertFalse(cleared.reviewing)
        assertEquals(changed, cleared.afterUndo())
        assertEquals(saved, cleared.afterUndo().afterUndo())
        assertEquals(listOf(hide, clear), cleared.copy(reviewing = false).history)
        assertEquals(listOf("#promo", "footer", ".banner"), clear.selectors)
        assertEquals(true, ZapState(saved.host, hidden = changed.hidden).history.isEmpty())
    }

    @Test
    fun ruleDeliveryChecksTheDocumentBeforeRunningAnyPageCode() {
        val url = "https://a.example/page?name=\"test\""
        val script = ZapScripts.forDocument(url, "applyRules()")
        assertEquals("if (window.location.href === ${ZapScripts.jsString(url)}) {\napplyRules()\n}", script)
    }

    @Test
    fun scriptsEmbedSelectorsAsSafeJavaScriptStrings() {
        assertEquals("\"a[title=\\\"x\\\"]\"", ZapScripts.jsString("a[title=\"x\"]"))
        assertEquals("\"\\u003c/script>\\\\\"", ZapScripts.jsString("</script>\\"))
        assertEquals("[\"div.ad\",\"#x\"]", ZapScripts.jsArray(listOf("div.ad", "#x")))
        val hide = ZapScripts.hide(listOf("div.ad"))
        assertTrue(hide.contains("ardia-hidden-elements"))
        assertTrue(hide.contains("setProperty(\"display\", \"none\", \"important\")"))
        assertTrue(hide.endsWith("([\"div.ad\"])"))
        assertTrue(ZapScripts.mark(null).contains("mark(\"\")"))
        listOf(hide, ZapScripts.picker, ZapScripts.POLL, ZapScripts.STOP).forEach { script ->
            assertFalse(script.contains("//"))
            assertFalse(script.contains("/*"))
        }
    }
}
