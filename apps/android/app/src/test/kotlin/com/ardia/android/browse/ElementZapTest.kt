package com.ardia.android.browse

import com.ardia.browser.PageState
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.single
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
    fun captureWaitsForTheCurrentCleanupFrame() = runBlocking {
        val gate = ZapCaptureGate<String>()
        val old = gate.begin("tab")
        val first = async(start = CoroutineStart.UNDISPATCHED) { gate.awaitFrame("tab") }
        assertFalse(first.isCompleted)
        val current = gate.begin("tab")
        assertFalse(first.await())
        old(true)
        val second = async(start = CoroutineStart.UNDISPATCHED) { gate.awaitFrame("tab") }
        assertFalse(second.isCompleted)
        assertTrue(gate.awaitFrame("other"))
        current(true)
        assertTrue(second.await())
    }

    @Test
    fun failedCleanupRequiresAConfirmedFrameEvenAfterLoading() = runBlocking {
        val gate = ZapCaptureGate<String>()
        gate.begin("tab")(false)
        assertFalse(gate.awaitFrame("tab"))
        val epoch = gate.epoch("tab")
        assertFalse(gate.awaitFrame("tab"))
        gate.begin("tab")(true)
        assertTrue(gate.awaitFrame("tab"))
        assertFalse(epoch == gate.epoch("tab"))
    }

    @Test
    fun loadCompletionKeepsCleanupPendingUntilAReplacementDocumentCommits() = runBlocking {
        val gate = ZapCaptureGate<String>()
        val original = PageState(visibleCommits = 3, loadCompletions = 8)
        val complete = gate.begin("tab", original.visibleCommits)
        val finished = original.copy(loadCompletions = 9)
        val waiting = async(start = CoroutineStart.UNDISPATCHED) { gate.awaitFrame("tab", finished.visibleCommits) }
        assertFalse(waiting.isCompleted)
        val replacement = finished.copy(visibleCommits = 4)
        assertTrue(gate.awaitFrame("tab", replacement.visibleCommits))
        assertFalse(waiting.await())
        val next = gate.begin("tab", replacement.visibleCommits)
        complete(true)
        assertTrue(gate.needsCleanup("tab"))
        next(true)
        assertTrue(gate.awaitFrame("tab", replacement.visibleCommits))
    }

    @Test
    fun cleanupWaitsForTheFinalHideRulesAndTheirFrame() = runBlocking {
        val writes = ZapWrites()
        val gate = ZapCaptureGate<String>()
        assertTrue(writes.begin("example.org"))
        val complete = gate.begin("tab")
        val capture = async(start = CoroutineStart.UNDISPATCHED) { gate.awaitFrame("tab") }
        val read = async(start = CoroutineStart.UNDISPATCHED) { writes.readRules("example.org") { listOf(".ad") } }
        assertFalse(read.isCompleted)
        writes.commit("example.org", listOf(".ad"))
        writes.finish("example.org")
        assertEquals(listOf(".ad"), read.await())
        assertFalse(capture.isCompleted)
        complete(true)
        assertTrue(capture.await())
    }

    @Test
    fun pickerOpenedAndClosedDuringSnapshotInvalidatesTheResult() = runBlocking {
        val gate = ZapCaptureGate<String>()
        assertTrue(gate.awaitFrame("tab"))
        val started = gate.epoch("tab")
        gate.begin("tab")(false)
        assertFalse(gate.awaitFrame("tab"))
        gate.begin("tab")(true)
        assertTrue(gate.awaitFrame("tab"))
        assertTrue(started != gate.epoch("tab"))
        assertEquals(0L, gate.epoch("other"))
    }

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
    fun firstPassiveReadProvidesReloadFallbackUntilRulesChange() = runBlocking {
        val writes = ZapWrites()
        val host = "a.example"
        val saved = listOf("#ad")
        assertEquals(saved, writes.readRules(host) { saved })
        assertEquals(saved, writes.readRules(host) { error("reload failed") })
        writes.rememberRules(host, emptyList())
        assertTrue(writes.readRules(host) { error("reload failed") }.isEmpty())
        assertEquals(saved, writes.readRules(host) { saved })
        assertTrue(writes.readRules(host) { emptyList() }.isEmpty())
        assertTrue(writes.readRules(host) { error("reload failed") }.isEmpty())
    }

    @Test
    fun exitClearingRejectsQueuedAndLateRecoveryInBothModes() {
        for (mode in listOf(false, true)) {
            val writes = ZapWrites()
            val host = "a.example"
            val before = writes.generation(mode)
            val edit = InterruptedRestore(host, listOf("#item"), 0L, privateMode = mode)
            writes.showNoticesFor(mode)
            writes.offer(edit)
            assertTrue(writes.hasRecovery(host, mode))
            writes.endAllSessions()
            writes.offer(edit, before)
            writes.deferUndo(host, ZapChange.Cleared(edit.selectors), 100uL, mode, before)
            assertNull(writes.interruptedRestore.value)
            assertFalse(writes.hasRecovery(host, mode))
            writes.offer(edit)
            assertTrue(writes.hasRecovery(host, mode))
        }
    }

    @Test
    fun endingIncognitoRevokesPendingAndLateRecoveryOnlyForThatSession() {
        val writes = ZapWrites()
        val host = "a.example"
        val generation = writes.privateSession
        val change = ZapChange.Cleared(listOf("#old"))
        writes.deferUndo(host, change, 100uL, true, generation)
        assertTrue(writes.hasRecovery(host, true))
        assertFalse(writes.hasRecovery(host, false))
        writes.offer(InterruptedRestore(host, listOf("#regular"), 0L))
        writes.endPrivateSession()
        writes.showNoticesFor(true)
        writes.deferUndo(host, change, 100uL, true, generation)
        writes.offer(InterruptedRestore(host, listOf("#late"), 0L, privateMode = true), generation)
        assertNull(writes.interruptedRestore.value)
        assertFalse(writes.hasRecovery(host, true))
        assertTrue(writes.hasRecovery(host, false))
        writes.deferUndo(host, change, 100uL, true)
        assertTrue(writes.hasRecovery(host, true))
    }

    @Test
    fun clearAllPreservesIndependentRecoveryInTheOtherMode() {
        for (mode in listOf(false, true)) {
            val writes = ZapWrites()
            val host = "a.example"
            writes.showNoticesFor(mode)
            writes.offer(InterruptedRestore(host, listOf("#old"), 0L, privateMode = mode))
            writes.deferUndo(host, ZapChange.Cleared(listOf("#other", "#shared")), 5000uL, !mode)
            assertTrue(writes.begin(host))
            val next = writes.commit(host, listOf("#shared"), clearedMode = mode)
            writes.finish(host)
            assertNull(writes.interruptedRestore.value)
            writes.showNoticesFor(!mode)
            val retry = requireNotNull(writes.interruptedRestore.value)
            assertEquals(listOf("#other"), retry.selectors)
            assertEquals(next, retry.sequence)
            assertTrue(retry.atCapacity)
            assertTrue(writes.begin(host, retry.sequence))
            writes.finish(host)
        }
    }

    @Test
    fun clearAllSupersedesOlderRecoveryOnlyForItsSite() {
        val writes = ZapWrites()
        val host = "a.example"
        writes.offer(InterruptedRestore(host, listOf("#old"), 0L))
        writes.deferUndo(host, ZapChange.Cleared(listOf("#blocked")), 5000uL)
        writes.offer(InterruptedRestore("b.example", listOf("#other"), 0L))
        assertTrue(writes.begin(host))
        val next = writes.commit(host, listOf("#new"), clearedMode = false)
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
    fun deferredUndoKeepsItsBrowsingModeThroughRetriesAndUnrelatedEdits() {
        val writes = ZapWrites()
        val host = "a.example"
        writes.deferUndo(host, ZapChange.Cleared(listOf("#old")), 5000uL, privateMode = true)
        assertNull(writes.interruptedRestore.value)
        writes.showNoticesFor(true)
        val edit = requireNotNull(writes.interruptedRestore.value)
        assertTrue(writes.begin(host))
        writes.retry(edit, limit = 5000uL)
        writes.finish(host)
        assertTrue(writes.begin(host))
        writes.commit(host, listOf("#other"))
        writes.finish(host)
        assertTrue(writes.interruptedRestore.value?.privateMode == true)
    }

    @Test
    fun retryGuidanceFollowsTheStoreLimitAcrossAttempts() {
        val writes = ZapWrites()
        val host = "a.example"
        writes.deferUndo(host, ZapChange.Cleared(listOf("#a")), 100uL)
        val edit = requireNotNull(writes.interruptedRestore.value)
        assertTrue(edit.message.contains(host))
        assertTrue(writes.begin(host))
        writes.retry(edit, 5000uL)
        writes.finish(host)
        assertTrue(requireNotNull(writes.interruptedRestore.value).message.contains("any site"))
    }

    @Test
    fun leavingBrowsingEmitsAnExplicitPickerDismissal() = runBlocking {
        assertNull(zapPageUpdates(null).single())
    }

    @Test
    fun retainedPageReceivesRecoveryOnlyAfterReturningToBrowsing() {
        assertFalse(zapPageVisible(Surface.Deck, "a", "a"))
        assertFalse(zapPageVisible(Surface.Start, "a", "a"))
        assertFalse(zapPageVisible(Surface.Browsing, "b", "a"))
        assertTrue(zapPageVisible(Surface.Browsing, "a", "a"))
    }

    @Test
    fun deckModeOverridesTheLastSelectedTabWithoutLosingPrivateRecovery() {
        val writes = ZapWrites()
        val edit = InterruptedRestore("private.example", listOf("#a"), 0L, privateMode = true)
        writes.offer(edit)
        writes.showNoticesFor(zapNoticeMode(Surface.Browsing, true, false))
        assertEquals(edit, writes.interruptedRestore.value)
        writes.showNoticesFor(zapNoticeMode(Surface.Deck, true, false))
        assertNull(writes.interruptedRestore.value)
        writes.showNoticesFor(zapNoticeMode(Surface.Deck, true, true))
        assertEquals(edit, writes.interruptedRestore.value)
        assertNull(zapNoticeMode(Surface.Browsing, null, true))
        assertEquals(false, zapNoticeMode(Surface.Start, true, false))
    }

    @Test
    fun promptsIdentifyTheirSiteAndStayInTheOriginatingMode() {
        val writes = ZapWrites()
        writes.offer(InterruptedRestore("private.example", listOf("#a"), 0L, privateMode = true))
        writes.offer(InterruptedRestore("regular.example", listOf("#b"), 0L))
        assertTrue(requireNotNull(writes.interruptedRestore.value).message.contains("regular.example"))
        writes.showNoticesFor(null)
        assertNull(writes.interruptedRestore.value)
        writes.showNoticesFor(true)
        assertTrue(requireNotNull(writes.interruptedRestore.value).message.contains("private.example"))
        writes.showNoticesFor(false)
        assertEquals("regular.example", writes.interruptedRestore.value?.host)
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
    fun privateCompensationInvalidatesPendingReadsAndPreservesRegularUndo() = runBlocking {
        val writes = ZapWrites()
        val host = "a.example"
        val before = writes.version(host)
        writes.offer(InterruptedRestore(host, listOf("#other"), before))
        assertTrue(writes.begin(host))
        writes.endPrivateSession()
        writes.compensate(host, listOf("#item"))
        writes.finish(host)
        assertFalse(writes.canApplyRead(host, before))
        assertEquals(writes.version(host), writes.interruptedRestore.value?.sequence)
        assertEquals(listOf("#item"), writes.readRules(host) { error("offline") })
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
    fun dissolveUsesOnlyTheReceivingDocumentsSelection() {
        assertTrue(ZapScripts.picker.contains("takeSelection: function"))
        assertTrue(ZapScripts.dissolve.contains("picker.takeSelection()"))
        assertFalse(ZapScripts.dissolve.contains("querySelector"))
    }

    @Test
    fun cleanupOutcomeSeparatesPickerRemovalFromIneffectiveRules() {
        assertEquals(ZapCleanupResult.Failed, parseZapCleanupResult(null))
        assertEquals(ZapCleanupResult.Failed, parseZapCleanupResult("null"))
        assertEquals(ZapCleanupResult.Failed, parseZapCleanupResult("false"))
        assertEquals(ZapCleanupResult.Cleaned, parseZapCleanupResult("0"))
        assertEquals(ZapCleanupResult.Cleaned, parseZapCleanupResult("3"))
        assertEquals(ZapCleanupResult.CleanedWithIneffectiveRules, parseZapCleanupResult("-1"))
    }

    @Test
    fun hideScriptSkipsDescendantsUnderDisplayNoneAncestors() {
        val hide = ZapScripts.hide(listOf("#ad"))
        assertTrue(hide.contains("matches[i].children"))
        assertTrue(hide.contains("if (child.display === \"none\") continue;"))
        assertFalse(hide.contains("matches[i].querySelectorAll"))
    }

    @Test
    fun pickerClearResetsPendingChainAndPickedElement() {
        assertTrue(ZapScripts.picker.contains("clear: function ()"))
        assertTrue(ZapScripts.CLEAR.contains(".clear()"))
    }

    @Test
    fun scriptsEmbedSelectorsAsSafeJavaScriptStrings() {
        assertEquals("\"a[title=\\\"x\\\"]\"", ZapScripts.jsString("a[title=\"x\"]"))
        assertEquals("\"\\u003c/script>\\\\\"", ZapScripts.jsString("</script>\\"))
        assertEquals("[\"div.ad\",\"#x\"]", ZapScripts.jsArray(listOf("div.ad", "#x")))
        val hide = ZapScripts.hide(listOf("div.ad"))
        assertTrue(hide.contains("ardia-hidden-elements"))
        assertTrue(hide.contains("document.adoptedStyleSheets"))
        assertFalse(hide.contains("style.setProperty"))
        assertTrue(hide.endsWith("([\"div.ad\"])"))
        assertTrue(ZapScripts.mark(null).contains("mark(\"\")"))
        listOf(hide, ZapScripts.picker, ZapScripts.POLL, ZapScripts.CLEAR, ZapScripts.STOP).forEach { script ->
            assertFalse(script.contains("//"))
            assertFalse(script.contains("/*"))
        }
    }
}
