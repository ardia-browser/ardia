package com.ardia.browser

import java.util.concurrent.TimeUnit
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PageMediaDocumentTest {
    private class Browser {
        private data class Wake(val due: Long, val run: () -> Unit)

        private var now = 0L
        val posted = mutableListOf<Pair<Any, String>>()
        val scripts = mutableListOf<String>()
        val evaluations = mutableListOf<String>()
        val batches = mutableListOf<Pair<Long, Int>>()
        private val wakes = ArrayDeque<Wake>()
        var mostPendingWakes = 0
            private set
        var shownFrame: String? = null
        var shownTitle: String? = null
        val sound = PageSound<Any>({ _, _ -> }, { now }, {})
        val typedText = PageTypedText<Any>()
        private var awaitingCommit = false
        val media = PageMediaPublisher<Any>(
            pageId = "page",
            isPrivate = false,
            clock = { now },
            wallClock = { now.toDouble() },
            timers = { _, _ -> },
            post = { reply, message -> posted += reply to message; true },
            heardBy = { _, report ->
                shownFrame = report.frame?.report?.token
                shownTitle = report.frame?.report?.title
            },
            emit = {},
            documentStarting = {
                sound.reset()
            },
        )
        val document = PageMediaDocument<Any>(
            clock = { now },
            evaluate = { script ->
                scripts += script
                val commands = script.lines()
                batches += now to commands.size
                evaluations += commands.map { it.substringBefore("')").substringAfterLast("'") }
            },
            post = { reply, message -> posted += reply to message },
            later = { delay, run ->
                wakes.addLast(Wake(now + delay, run))
                mostPendingWakes = maxOf(mostPendingWakes, wakes.size)
            },
            changed = media::documentChanged,
            retire = {
                media.forget(it)
                sound.forget(it)
                typedText.forget(it)
            },
            receive = { reply, isMain, data ->
                if (!media.heard(data, reply, media.currentGeneration, isMain) && !sound.heard(data, reply)) typedText.heard(data, reply, isMain)
            },
        )

        fun start() {
            awaitingCommit = true
            document.started()
            advance(1_001)
        }

        fun stop() {
            if (!awaitingCommit) return
            awaitingCommit = false
            document.stopped()
        }

        fun advance(millis: Long = PageMediaDocument.BATCH_MILLIS) {
            val end = now + millis
            while (wakes.firstOrNull()?.due?.let { it <= end } == true) {
                val wake = wakes.removeFirst()
                now = wake.due
                wake.run()
            }
            now = end
        }

        fun commit(top: Any) {
            if (awaitingCommit) {
                awaitingCommit = false
                typedText.reset()
            }
            document.committed()
            val nonce = evaluations.last()
            document.heard(top, true, "ardiaMediaDocument:main:$nonce")
        }

        fun sameDocumentHistoryUpdated() {
            if (awaitingCommit) {
                awaitingCommit = false
                typedText.reset()
            }
            document.committed()
        }

        fun join(frame: Any, id: String) {
            document.heard(frame, false, "ardiaMediaDocument:join:$id")
        }

        fun proveFrame(frame: Any, nonce: String = evaluations.last()) {
            document.heard(frame, false, "ardiaMediaDocument:frame:$nonce")
        }

        fun admitFrame(frame: Any) {
            join(frame, "a".repeat(32))
            advance()
            proveFrame(frame)
        }

        fun report(sender: Any, token: String, top: Boolean = true, prove: Boolean = true) {
            val before = evaluations.size
            document.heard(sender, top, PageMediaScript.PREFIX + """{"type":"media","token":"$token","state":"playing","plays":1,"hasVideo":true}""")
            if (!top && prove && document.admits(sender)) {
                advance()
                if (evaluations.size > before) proveFrame(sender)
            }
        }
    }

    @Test
    fun aRedirectCannotAcceptThePreviousDocumentsFirstReport() {
        val browser = Browser()
        val previous = Any()
        val current = Any()
        browser.start()
        browser.commit(previous)
        browser.start()
        browser.report(previous, "previous")
        assertNull(browser.shownFrame)
        browser.commit(current)
        browser.report(previous, "previous")
        assertNull(browser.shownFrame)
        browser.report(current, "current1")
        assertEquals("current1", browser.shownFrame)
    }

    @Test
    fun aSubframeThatAlreadySaidGoneCannotReportFromThePreviousPage() {
        val browser = Browser()
        val previous = Any()
        val player = Any()
        val current = Any()
        browser.start()
        browser.commit(previous)
        browser.report(player, "subframe", top = false)
        browser.admitFrame(player)
        browser.report(player, "subframe", top = false)
        assertEquals("subframe", browser.shownFrame)
        browser.document.heard(player, false, PageMediaScript.PREFIX + """{"type":"gone","token":"subframe"}""")

        browser.start()
        browser.document.committed()
        val abandonedProof = browser.evaluations.last()
        browser.start()
        browser.document.committed()
        browser.document.heard(previous, true, "ardiaMediaDocument:main:$abandonedProof")
        browser.report(player, "subframe", top = false)
        assertNull(browser.shownFrame)
        browser.document.heard(player, false, "ardiaMediaDocument:main:" + browser.evaluations.last())
        browser.commit(current)
        browser.posted.clear()
        browser.document.heard(player, false, "ardiaMediaDocument:frame:$abandonedProof")
        browser.report(player, "subframe", top = false)
        assertNull(browser.shownFrame)
        assertTrue(browser.posted.none { it.first === player })
    }

    @Test
    fun aPreviousDocumentStaysRefusedPastTheOldRetirementLimit() {
        val browser = Browser()
        val oldest = Any()
        browser.start()
        browser.commit(oldest)
        browser.report(oldest, "oldframe")
        for (index in 0..64) {
            val current = Any()
            browser.start()
            browser.commit(current)
            browser.report(current, "frame" + index.toString().padStart(3, '0'))
        }
        browser.start()
        browser.commit(Any())
        browser.report(oldest, "oldframe")
        assertNull(browser.shownFrame)
        assertFalse(browser.media.command("pause", null))
    }

    @Test
    fun aLateSoundReportCannotClaimAnErrorPageOrItsReplacement() {
        val browser = Browser()
        val previous = Any()
        browser.start()
        browser.commit(previous)
        browser.document.heard(previous, true, "sound:1")
        assertTrue(browser.sound.isSounding)

        browser.start()
        browser.document.heard(previous, true, "sound:1")
        assertFalse(browser.sound.isSounding)
        val replacement = Any()
        browser.start()
        browser.commit(replacement)
        browser.document.heard(previous, true, "sound:1")
        assertFalse(browser.sound.isSounding)
        browser.document.heard(replacement, true, "sound:1")
        assertTrue(browser.sound.isSounding)
    }

    @Test
    fun typedTextReportsFlowOnlyFromAdmittedFramesAndClearOnNavigationOrRetirement() {
        val browser = Browser()
        val top = Any()
        val iframe = Any()
        val stranger = Any()
        browser.start()
        browser.commit(top)
        browser.document.heard(stranger, false, "typedText:1")
        assertFalse(browser.typedText.hasTypedText)
        browser.document.heard(top, true, "typedText:1")
        assertTrue(browser.typedText.hasTypedText)
        browser.document.heard(top, true, "typedText:0")
        assertFalse(browser.typedText.hasTypedText)
        browser.admitFrame(iframe)
        browser.document.heard(iframe, false, "typedText:1")
        browser.advance()
        browser.proveFrame(iframe)
        assertTrue(browser.typedText.hasTypedText)
        browser.document.heard(iframe, false, "ardiaMediaDocument:leave:" + "a".repeat(32))
        assertFalse(browser.typedText.hasTypedText)
        browser.document.heard(top, true, "typedText:1")
        assertTrue(browser.typedText.hasTypedText)
        browser.start()
        assertTrue(browser.typedText.hasTypedText)
        browser.commit(Any())
        assertFalse(browser.typedText.hasTypedText)
    }

    @Test
    fun stopBeforeCommitPreservesTypedTextAndRestoresMainAndIframeAdmission() {
        val browser = Browser()
        val top = Any()
        val iframe = Any()
        browser.start()
        browser.commit(top)
        browser.admitFrame(iframe)
        browser.document.heard(top, true, "typedText:1")
        browser.document.heard(iframe, false, "typedText:1")
        browser.advance()
        browser.proveFrame(iframe)
        assertTrue(browser.typedText.hasTypedText)

        browser.posted.clear()
        browser.start()
        assertTrue(browser.typedText.hasTypedText)
        assertFalse(browser.document.admits(top))
        assertFalse(browser.document.admits(iframe))

        browser.start()
        assertTrue(browser.typedText.hasTypedText)

        browser.stop()
        assertTrue(browser.typedText.hasTypedText)
        assertTrue(browser.document.admits(top))
        assertTrue(browser.document.admits(iframe))
        assertTrue(browser.posted.contains(top to PageMediaDocument.REFRESH))
        assertTrue(browser.posted.contains(iframe to PageMediaDocument.REFRESH))

        browser.document.heard(top, true, "typedText:0")
        assertTrue(browser.typedText.hasTypedText)
        browser.document.heard(iframe, false, "typedText:0")
        browser.advance()
        browser.proveFrame(iframe)
        assertFalse(browser.typedText.hasTypedText)

        browser.document.heard(top, true, "typedText:1")
        assertTrue(browser.typedText.hasTypedText)
    }

    @Test
    fun crossDocumentCommitClearsDraftsAndDropsStashedFramesWhileSameDocumentPreservesThem() {
        val browser = Browser()
        val top = Any()
        val iframe = Any()
        val next = Any()
        browser.start()
        browser.commit(top)
        browser.admitFrame(iframe)
        browser.document.heard(top, true, "typedText:1")
        assertTrue(browser.typedText.hasTypedText)

        browser.sameDocumentHistoryUpdated()
        assertTrue(browser.typedText.hasTypedText)
        assertTrue(browser.document.admits(top))
        assertTrue(browser.document.admits(iframe))

        browser.start()
        assertTrue(browser.typedText.hasTypedText)
        browser.commit(next)
        assertFalse(browser.typedText.hasTypedText)
        assertFalse(browser.document.admits(top))
        assertFalse(browser.document.admits(iframe))
        browser.document.stopped()
        assertFalse(browser.document.admits(top))
        assertFalse(browser.document.admits(iframe))
        browser.document.heard(top, true, "typedText:1")
        assertFalse(browser.typedText.hasTypedText)
    }

    @Test
    fun stopBeforeCommitReprobesMainWhenPreviousDocumentHadNotAnsweredYet() {
        val browser = Browser()
        val top = Any()
        browser.start()
        browser.document.committed()
        val beforeStopEvaluations = browser.evaluations.size
        browser.start()
        browser.stop()
        assertTrue(browser.evaluations.size > beforeStopEvaluations)
        val nonce = browser.evaluations.last()
        browser.document.heard(top, true, "ardiaMediaDocument:main:$nonce")
        assertTrue(browser.document.admits(top))
    }

    @Test
    fun iframeJoiningDuringPendingNavigationIsProbedAfterStopAndDiscardedOnCommit() {
        val browser = Browser()
        val top = Any()
        val pendingFrame = Any()
        val leavingFrame = Any()
        val committedAwayFrame = Any()
        val nextTop = Any()
        val pendingDoc = "b".repeat(32)
        val leavingDoc = "c".repeat(32)
        val discardedDoc = "d".repeat(32)

        browser.start()
        browser.commit(top)
        browser.start()
        browser.join(pendingFrame, pendingDoc)
        browser.join(leavingFrame, leavingDoc)
        browser.document.heard(leavingFrame, false, "ardiaMediaDocument:leave:$leavingDoc")
        assertFalse(browser.document.admits(pendingFrame))
        assertFalse(browser.document.admits(leavingFrame))

        browser.start()
        browser.stop()
        assertFalse(browser.document.admits(pendingFrame))
        assertFalse(browser.document.admits(leavingFrame))
        browser.advance()
        assertTrue(browser.scripts.last().contains("__ardiaRelayMediaDocument?.('$pendingDoc',"))
        assertFalse(browser.scripts.any { it.contains("__ardiaRelayMediaDocument?.('$leavingDoc',") })
        browser.proveFrame(pendingFrame)
        assertTrue(browser.document.admits(pendingFrame))
        browser.document.heard(pendingFrame, false, "typedText:1")
        browser.advance()
        browser.proveFrame(pendingFrame)
        assertTrue(browser.typedText.hasTypedText)

        browser.start()
        browser.join(committedAwayFrame, discardedDoc)
        val scriptsBeforeCommit = browser.scripts.size
        browser.commit(nextTop)
        browser.advance(400)
        assertFalse(browser.document.admits(committedAwayFrame))
        assertFalse(browser.scripts.drop(scriptsBeforeCommit).any { it.contains("__ardiaRelayMediaDocument?.('$discardedDoc',") })
        browser.document.heard(committedAwayFrame, false, "typedText:1")
        assertFalse(browser.typedText.hasTypedText)
    }

    @Test
    fun dirtyAdmittedIframeRemovedDuringPendingNavigationRetiresAfterStop() {
        val browser = Browser()
        val top = Any()
        val expiredFrame = Any()
        val goneFrame = Any()
        val goneDoc = "e".repeat(32)

        browser.start()
        browser.commit(top)
        browser.admitFrame(expiredFrame)
        browser.document.heard(expiredFrame, false, "typedText:1")
        browser.advance()
        browser.proveFrame(expiredFrame)
        assertTrue(browser.typedText.hasTypedText)

        browser.start()
        browser.stop()
        assertTrue(browser.typedText.hasTypedText)
        assertTrue(browser.document.admits(expiredFrame))
        browser.advance(400)
        assertFalse(browser.document.admits(expiredFrame))
        assertFalse(browser.typedText.hasTypedText)

        browser.join(goneFrame, goneDoc)
        browser.advance()
        browser.proveFrame(goneFrame)
        browser.document.heard(goneFrame, false, "typedText:1")
        browser.advance()
        browser.proveFrame(goneFrame)
        assertTrue(browser.typedText.hasTypedText)

        browser.start()
        browser.stop()
        assertTrue(browser.typedText.hasTypedText)
        browser.document.heard(top, true, "ardiaMediaDocument:gone:$goneDoc")
        assertFalse(browser.document.admits(goneFrame))
        assertFalse(browser.typedText.hasTypedText)
    }

    @Test
    fun clearingDraftWhilePendingClearsNativeStateAfterStopRefresh() {
        val browser = Browser()
        val top = Any()
        browser.start()
        browser.commit(top)
        browser.document.heard(top, true, "typedText:1")
        assertTrue(browser.typedText.hasTypedText)

        browser.start()
        browser.document.heard(top, true, "typedText:0")
        assertTrue(browser.typedText.hasTypedText)

        browser.posted.clear()
        browser.stop()
        assertTrue(browser.posted.contains(top to PageMediaDocument.REFRESH))
        browser.document.heard(top, true, "typedText:0")
        assertFalse(browser.typedText.hasTypedText)
    }

    @Test
    fun capacityBlockedPendingJoinsStayQueuedUntilRestoredFramesRetire() {
        val browser = Browser()
        val top = Any()
        fun docId(number: Int) = number.toString(16).padStart(32, '0')
        val relayPattern = Regex("""__ardiaRelayMediaDocument\?\.\('([a-f0-9]{32})', '([^']*)'\)""")

        fun latestNonces(): Map<String, String> {
            val found = LinkedHashMap<String, String>()
            for (script in browser.scripts) {
                for (match in relayPattern.findAll(script)) {
                    val nonce = match.groupValues[2]
                    if (nonce.isNotEmpty()) found[match.groupValues[1]] = nonce
                }
            }
            return found
        }

        browser.start()
        browser.commit(top)

        val restoredFrames = List(PageMediaDocument.MAX_FRAMES) { Any() }
        val docToFrame = LinkedHashMap<String, Any>()
        restoredFrames.forEachIndexed { index, frame ->
            val id = docId(index + 1)
            docToFrame[id] = frame
            browser.join(frame, id)
        }
        repeat(PageMediaDocument.MAX_FRAMES / PageMediaDocument.BATCH_SIZE + 2) {
            browser.advance()
            for ((doc, nonce) in latestNonces()) {
                val frame = docToFrame[doc] ?: continue
                if (!browser.document.admits(frame)) browser.proveFrame(frame, nonce)
            }
        }
        assertTrue(restoredFrames.all { browser.document.admits(it) })

        val pendingFirst = Any()
        val pendingLeaving = Any()
        val pendingGone = Any()
        val pendingSecond = Any()
        val pendingDoc1 = docId(1_001)
        val pendingDoc2 = docId(1_002)
        val pendingDoc3 = docId(1_003)
        val pendingDoc4 = docId(1_004)

        browser.start()
        browser.join(pendingFirst, pendingDoc1)
        browser.join(pendingLeaving, pendingDoc2)
        browser.join(pendingGone, pendingDoc3)
        browser.join(pendingSecond, pendingDoc4)

        browser.stop()
        assertFalse(browser.document.admits(pendingFirst))
        assertFalse(browser.document.admits(pendingLeaving))
        assertFalse(browser.document.admits(pendingGone))
        assertFalse(browser.document.admits(pendingSecond))
        assertFalse(latestNonces().containsKey(pendingDoc1))

        browser.document.heard(pendingLeaving, false, "ardiaMediaDocument:leave:$pendingDoc2")
        browser.document.heard(top, true, "ardiaMediaDocument:gone:$pendingDoc3")

        val staleFrame = restoredFrames[0]
        val staleDoc = docId(1)
        var inspectedScripts = browser.scripts.size
        repeat(40) {
            if (!browser.document.admits(staleFrame)) return@repeat
            browser.advance()
            val newScripts = browser.scripts.subList(inspectedScripts, browser.scripts.size)
            inspectedScripts = browser.scripts.size
            for (script in newScripts) {
                for (match in relayPattern.findAll(script)) {
                    val doc = match.groupValues[1]
                    val nonce = match.groupValues[2]
                    if (doc != staleDoc && nonce.isNotEmpty()) {
                        docToFrame[doc]?.let { browser.proveFrame(it, nonce) }
                    }
                }
            }
        }

        assertFalse(browser.document.admits(staleFrame))
        assertFalse(browser.posted.contains(pendingFirst to "ardiaMediaDocument:rejoin"))
        assertFalse(latestNonces().containsKey(pendingDoc1))
        assertFalse(browser.document.admits(pendingFirst))

        val scriptsBeforeGone1 = browser.scripts.size
        browser.document.heard(top, true, "ardiaMediaDocument:gone:$staleDoc")
        assertTrue(browser.posted.contains(pendingFirst to "ardiaMediaDocument:rejoin"))
        assertFalse(browser.scripts.drop(scriptsBeforeGone1).any { it.contains("__ardiaRelayMediaDocument?.('$pendingDoc1',") })
        var promotedNonce1: String? = null
        repeat(20) {
            if (promotedNonce1 != null) return@repeat
            browser.advance()
            val newScripts = browser.scripts.subList(inspectedScripts, browser.scripts.size)
            inspectedScripts = browser.scripts.size
            for (script in newScripts) {
                for (match in relayPattern.findAll(script)) {
                    val doc = match.groupValues[1]
                    val nonce = match.groupValues[2]
                    if (doc == pendingDoc1 && nonce.isNotEmpty()) {
                        promotedNonce1 = nonce
                    } else if (doc != staleDoc && nonce.isNotEmpty()) {
                        docToFrame[doc]?.let { browser.proveFrame(it, nonce) }
                    }
                }
            }
        }

        assertTrue(promotedNonce1 != null)
        browser.proveFrame(pendingFirst, checkNotNull(promotedNonce1))
        assertTrue(browser.document.admits(pendingFirst))
        browser.document.heard(pendingFirst, false, "typedText:1")
        var typedTextNonce: String? = null
        repeat(20) {
            if (typedTextNonce != null) return@repeat
            browser.advance()
            val newScripts = browser.scripts.subList(inspectedScripts, browser.scripts.size)
            inspectedScripts = browser.scripts.size
            for (script in newScripts) {
                for (match in relayPattern.findAll(script)) {
                    val doc = match.groupValues[1]
                    val nonce = match.groupValues[2]
                    if (doc == pendingDoc1 && nonce.isNotEmpty()) {
                        typedTextNonce = nonce
                    } else if (doc != staleDoc && nonce.isNotEmpty()) {
                        docToFrame[doc]?.let { browser.proveFrame(it, nonce) }
                    }
                }
            }
        }
        browser.proveFrame(pendingFirst, checkNotNull(typedTextNonce))
        assertTrue(browser.typedText.hasTypedText)

        assertFalse(latestNonces().containsKey(pendingDoc2))
        assertFalse(latestNonces().containsKey(pendingDoc3))
        assertFalse(browser.document.admits(pendingSecond))

        browser.posted.clear()
        val scriptsBeforeGone2 = browser.scripts.size
        browser.document.heard(top, true, "ardiaMediaDocument:gone:${docId(2)}")
        assertFalse(browser.document.admits(restoredFrames[1]))
        assertTrue(browser.posted.contains(pendingSecond to "ardiaMediaDocument:rejoin"))
        assertFalse(browser.scripts.drop(scriptsBeforeGone2).any { it.contains("__ardiaRelayMediaDocument?.('$pendingDoc4',") })
        var promotedNonce4: String? = null
        repeat(20) {
            if (promotedNonce4 != null) return@repeat
            browser.advance()
            val newScripts = browser.scripts.subList(inspectedScripts, browser.scripts.size)
            inspectedScripts = browser.scripts.size
            for (script in newScripts) {
                for (match in relayPattern.findAll(script)) {
                    val doc = match.groupValues[1]
                    val nonce = match.groupValues[2]
                    if (doc == pendingDoc4 && nonce.isNotEmpty()) {
                        promotedNonce4 = nonce
                    } else if (doc != staleDoc && nonce.isNotEmpty()) {
                        docToFrame[doc]?.let { browser.proveFrame(it, nonce) }
                    }
                }
            }
        }
        assertTrue(promotedNonce4 != null)
        browser.proveFrame(pendingSecond, checkNotNull(promotedNonce4))
        assertTrue(browser.document.admits(pendingSecond))
        assertFalse(browser.document.admits(pendingLeaving))
        assertFalse(browser.document.admits(pendingGone))
        assertEquals(1, browser.mostPendingWakes)
    }

    @Test
    fun aRestoredDocumentCanUseItsOriginalProxyAndFrameToken() {
        val browser = Browser()
        val restored = Any()
        browser.start()
        browser.commit(restored)
        browser.report(restored, "restored")
        assertEquals("restored", browser.shownFrame)

        browser.start()
        browser.commit(Any())
        browser.report(restored, "restored")
        assertNull(browser.shownFrame)

        browser.start()
        browser.commit(restored)
        browser.report(restored, "restored")
        assertEquals("restored", browser.shownFrame)
        assertTrue(browser.media.command("pause", null))
        assertTrue(browser.posted.last().first === restored)
    }

    @Test
    fun aReloadedIframeCannotPublishAfterItRetires() {
        val browser = Browser()
        val previous = Any()
        browser.start()
        browser.commit(Any())
        browser.admitFrame(previous)
        browser.report(previous, "oldframe", top = false)
        val before = browser.evaluations.size
        browser.document.heard(previous, false, "sound:1")
        browser.advance()
        assertTrue(browser.evaluations.size > before)
        val delayed = browser.evaluations.last()
        browser.document.heard(previous, false, "ardiaMediaDocument:leave:" + "a".repeat(32))
        browser.proveFrame(previous, delayed)
        browser.document.heard(previous, false, "sound:1")
        browser.report(previous, "oldframe", top = false)
        assertFalse(browser.sound.isSounding)
        assertNull(browser.shownFrame)

        val replacement = Any()
        browser.join(replacement, "b".repeat(32))
        browser.advance()
        browser.proveFrame(replacement, delayed)
        assertFalse(browser.document.admits(replacement))
        browser.proveFrame(replacement)
        browser.report(replacement, "newframe", top = false)
        assertEquals("newframe", browser.shownFrame)
    }

    @Test
    fun aRemovedIframeCannotUseAPendingProofAfterARetry() {
        val browser = Browser()
        val top = Any()
        val previous = Any()
        val document = "a".repeat(32)
        browser.start()
        browser.commit(top)
        browser.join(previous, document)
        browser.advance()
        val first = browser.evaluations.last()
        val before = browser.evaluations.size
        browser.advance(240)
        assertEquals(before + 2, browser.evaluations.size)
        assertEquals(first, browser.evaluations.last())
        browser.document.heard(top, true, "ardiaMediaDocument:gone:$document")
        browser.proveFrame(previous, first)
        browser.document.heard(previous, false, "sound:1")
        assertFalse(browser.document.admits(previous))
        assertFalse(browser.sound.isSounding)
        browser.advance(1_000)
        assertEquals(first, browser.evaluations.last())
    }

    @Test
    fun iframeJoinFloodsAreBoundedPerProxyAndPerPage() {
        val browser = Browser()
        val sender = Any()
        fun id(number: Int) = number.toString(16).padStart(32, '0')
        browser.start()
        browser.commit(Any())
        val evaluations = browser.evaluations.size

        browser.join(sender, id(0))
        browser.advance()
        browser.document.heard(sender, false, "ardiaMediaDocument:leave:${id(0)}")
        browser.join(sender, id(1))
        browser.advance()
        browser.proveFrame(sender)
        repeat(128) { browser.join(sender, id(it + 2)) }
        browser.advance()
        assertEquals(evaluations + 2, browser.evaluations.size)
        assertTrue(browser.document.admits(sender))

        repeat(78) {
            val other = Any()
            val document = id(it + 256)
            browser.document.heard(other, false, "ardiaMediaDocument:join:$document")
            browser.document.heard(other, false, "ardiaMediaDocument:leave:$document")
        }
        val before = browser.evaluations.size
        browser.join(Any(), id(511))
        browser.advance()
        assertEquals(before, browser.evaluations.size)

        browser.advance(PageMediaBudget.WINDOW_MS)
        browser.join(sender, id(512))
        assertEquals(before + 1, browser.evaluations.size)
        browser.proveFrame(sender)
        browser.report(sender, "recovered", top = false)
        assertEquals("recovered", browser.shownFrame)
    }

    @Test
    fun documentChallengesShareBoundedBatchesAndOneWake() {
        val browser = Browser()
        val sender = Any()
        browser.start()
        browser.commit(Any())
        browser.admitFrame(sender)
        val previousProof = browser.evaluations.last()
        val initialBatches = browser.batches.size
        repeat(32) {
            browser.document.heard(sender, false, "sound:1")
            browser.proveFrame(sender)
        }
        assertEquals(initialBatches, browser.batches.size)
        assertFalse(browser.sound.isSounding)
        browser.advance()
        assertEquals(initialBatches + 1, browser.batches.size)
        browser.proveFrame(sender, previousProof)
        assertFalse(browser.sound.isSounding)
        browser.proveFrame(sender)
        assertTrue(browser.sound.isSounding)

        val arrivals = List(PageMediaDocument.BATCH_SIZE + 2) { Any() }
        fun id(index: Int) = (index + 1).toString(16).padStart(32, '0')
        arrivals.forEachIndexed { index, reply -> browser.join(reply, id(index)) }
        browser.advance()
        assertEquals(PageMediaDocument.BATCH_SIZE, browser.batches.last().second)
        browser.document.heard(arrivals.last(), false, "ardiaMediaDocument:leave:${id(arrivals.lastIndex)}")
        browser.advance()
        assertEquals(1, browser.batches.last().second)
        arrivals.forEachIndexed { index, reply ->
            browser.document.heard(reply, false, "ardiaMediaDocument:leave:${id(index)}")
        }

        browser.advance(1_000)
        val idleBatches = browser.batches.size
        browser.document.heard(sender, false, "sound:0")
        assertEquals(idleBatches + 1, browser.batches.size)
        browser.proveFrame(sender)
        assertFalse(browser.sound.isSounding)
        assertEquals(1, browser.mostPendingWakes)
        assertTrue(browser.batches.zipWithNext().all { (before, after) ->
            after.first - before.first >= PageMediaDocument.BATCH_MILLIS
        })
    }

    @Test
    fun hostileMediaAndSoundInputsReachOnlyTheAdmittedSink() {
        val strings = SharedHostileInputs.strings()
        val values = SharedHostileInputs.jsonValues()
        val documentId = "a".repeat(32)
        assertTrue(strings.size > 50)
        for ((id, value) in strings + values) {
            val browser = Browser()
            val top = Any()
            val admitted = Any()
            val stranger = Any()
            browser.start()
            browser.commit(top)
            val scriptsBeforeJoin = browser.scripts.size
            browser.join(stranger, value)
            browser.advance()
            assertEquals(id, scriptsBeforeJoin, browser.scripts.size)
            browser.join(admitted, documentId)
            browser.advance()
            assertEquals(id, scriptsBeforeJoin + 1, browser.scripts.size)
            assertTrue(id, browser.scripts.last().contains("__ardiaRelayMediaDocument?.('$documentId',"))
            browser.proveFrame(admitted)
            val data = PageMediaScript.PREFIX + JSONObject()
                .put("type", "media")
                .put("state", "playing")
                .put("token", "testframe")
                .put("title", value)
                .toString()
            browser.document.heard(stranger, false, data)
            browser.document.heard(stranger, false, PageSound.PREFIX + value)
            assertNull(id, browser.shownFrame)
            assertFalse(id, browser.sound.isSounding)
            browser.document.heard(admitted, false, data)
            browser.document.heard(admitted, false, PageSound.PREFIX + value)
            browser.advance()
            browser.proveFrame(admitted)
            val report = (PageMediaMessage.parse(data) as? PageMediaMessage.Report)?.report
            assertEquals(id, report?.token, browser.shownFrame)
            assertEquals(id, report?.title, browser.shownTitle)
            assertEquals(id, value == "1", browser.sound.isSounding)
        }
    }

    @Test
    fun theDocumentScriptChallengesOnlyTheCurrentIframe() {
        val driver = """
            const vm = require("node:vm");
            const { webcrypto } = require("node:crypto");
            const script = process.argv[1];
            const prefix = "ardiaMediaDocument:";
            const messages = [];
            const root = {};
            root.top = root;
            const frame = { top: root, closed: false };
            class Target {
              addEventListener(name, listener) {
                (this.events ??= {})[name] = listener;
              }
            }
            class Observer {
              observe() {}
            }
            function run(window, label) {
              const bridge = new Target();
              bridge.postMessage = (data) => messages.push({ label, data });
              vm.runInNewContext(script, {
                window, ardiaPage: bridge, EventTarget: Target, MutationObserver: Observer,
                document: {}, crypto: webcrypto, setTimeout: () => 1, clearTimeout: () => {}
              });
              return messages.find(({label: from, data}) => from === label && data.startsWith(prefix + "join:"))
                ?.data.slice((prefix + "join:").length);
            }
            function attach(label) {
              const parent = {
                postMessage(data) {
                  root.events.message({ data, source: frame, isTrusted: true });
                }
              };
              const child = { top: parent };
              frame.postMessage = (data) => child.events.message({ data, source: parent, isTrusted: true });
              return { child, id: run(child, label) };
            }
            run(root, "top");
            root.__ardiaProbeMediaDocument("top-nonce");
            const previous = attach("old");
            root.__ardiaRelayMediaDocument(previous.id, "old-nonce");
            previous.child.events.pagehide();
            const current = attach("new");
            root.__ardiaRelayMediaDocument(previous.id, "abandoned-nonce");
            root.__ardiaRelayMediaDocument(current.id, "new-nonce");
            frame.closed = true;
            root.__ardiaRelayMediaDocument(current.id, "removed-nonce");
            console.log(JSON.stringify({ messages, oldId: previous.id, newId: current.id }));
        """.trimIndent()
        val process = ProcessBuilder("node", "-e", driver, PageMediaDocument.script)
            .redirectErrorStream(true).start()
        val exited = process.waitFor(15, TimeUnit.SECONDS)
        if (!exited) process.destroyForcibly()
        assertTrue("document script finished", exited)
        val output = process.inputStream.bufferedReader().use { it.readText() }
        assertEquals(output, 0, process.exitValue())
        val result = JSONObject(output)
        val old = result.getString("oldId")
        val fresh = result.getString("newId")
        val events = result.getJSONArray("messages")
        val posted = List(events.length()) { index ->
            val row = events.getJSONObject(index)
            row.getString("label") to row.getString("data")
        }
        assertEquals(listOf(
            "top" to "ardiaMediaDocument:main:top-nonce",
            "old" to "ardiaMediaDocument:join:$old",
            "old" to "ardiaMediaDocument:frame:old-nonce",
            "old" to "ardiaMediaDocument:leave:$old",
            "top" to "ardiaMediaDocument:gone:$old",
            "new" to "ardiaMediaDocument:join:$fresh",
            "new" to "ardiaMediaDocument:frame:new-nonce",
            "top" to "ardiaMediaDocument:gone:$fresh",
        ), posted)
    }

    @Test
    fun capacityOverflowIframeRejoinsTopAndAnswersProbeAfterRejoinMessage() {
        val driver = """
            const vm = require("node:vm");
            const { webcrypto } = require("node:crypto");
            const script = process.argv[1];
            const maxFrames = Number(process.argv[2]);
            const prefix = "ardiaMediaDocument:";
            const messages = [];
            const root = {};
            root.top = root;
            class Target {
              addEventListener(name, listener) {
                (this.events ??= {})[name] = listener;
              }
            }
            class Observer {
              observe() {}
            }
            function run(window, label) {
              const bridge = new Target();
              bridge.postMessage = (data) => messages.push({ label, data });
              vm.runInNewContext(script, {
                window, ardiaPage: bridge, EventTarget: Target, MutationObserver: Observer,
                document: {}, crypto: webcrypto, setTimeout: () => 1, clearTimeout: () => {}
              });
              const join = messages.find(({ label: from, data }) => from === label && data.startsWith(prefix + "join:"));
              return { bridge, id: join ? join.data.slice((prefix + "join:").length) : null };
            }
            function attach(label) {
              const frame = { top: root, closed: false };
              const parent = {
                postMessage(data) {
                  root.events.message({ data, source: frame, isTrusted: true });
                }
              };
              const child = { top: parent };
              frame.postMessage = (data) => child.events.message({ data, source: parent, isTrusted: true });
              const started = run(child, label);
              return { frame, child, bridge: started.bridge, id: started.id };
            }
            run(root, "top");
            const initial = [];
            for (let i = 0; i < maxFrames; i++) {
              initial.push(attach("f" + i));
            }
            const overflow = attach("overflow");
            root.__ardiaRelayMediaDocument(overflow.id, "blocked-nonce");
            const answeredWhileBlocked = messages.some(
              ({ label, data }) => label === "overflow" && data === prefix + "frame:blocked-nonce"
            );
            initial[0].child.events.pagehide();
            overflow.bridge.events.message({ data: prefix + "rejoin" });
            root.__ardiaRelayMediaDocument(overflow.id, "promoted-nonce");
            const answeredAfterRejoin = messages.some(
              ({ label, data }) => label === "overflow" && data === prefix + "frame:promoted-nonce"
            );
            overflow.bridge.events.message({ data: prefix + "refresh" });
            let extraRequests = 0;
            const origMessage = root.events.message;
            root.events.message = (event) => {
              if (typeof event.data === "string" && event.data.startsWith(prefix + "request:")) extraRequests++;
              origMessage(event);
            };
            overflow.bridge.events.message({ data: prefix + "rejoin" });
            console.log(JSON.stringify({
              answeredWhileBlocked,
              answeredAfterRejoin,
              extraRequestsAfterRefresh: extraRequests,
            }));
        """.trimIndent()
        val process = ProcessBuilder("node", "-e", driver, PageMediaDocument.script, PageMediaDocument.MAX_FRAMES.toString())
            .redirectErrorStream(true).start()
        val exited = process.waitFor(15, TimeUnit.SECONDS)
        if (!exited) process.destroyForcibly()
        assertTrue("rejoin document script finished", exited)
        val output = process.inputStream.bufferedReader().use { it.readText() }
        assertEquals(output, 0, process.exitValue())
        val result = JSONObject(output.trim().lines().last())
        assertFalse(result.getBoolean("answeredWhileBlocked"))
        assertTrue(result.getBoolean("answeredAfterRejoin"))
        assertEquals(0, result.getInt("extraRequestsAfterRefresh"))
    }

    @Test
    fun fullRegistryLiveExpiredFrameAndQueuedCandidateBothAdmitWhenRoomOpens() {
        val driver = """
            const vm = require("node:vm");
            const readline = require("node:readline");
            const { webcrypto } = require("node:crypto");
            const script = process.argv[1];
            const messages = [];
            const root = {};
            root.top = root;
            const bridges = new Map();
            const children = new Map();
            class Target {
              addEventListener(name, listener) {
                (this.events ??= {})[name] = listener;
              }
            }
            class Observer {
              observe() {}
            }
            function run(win, label) {
              const bridge = new Target();
              bridge.postMessage = (data) => messages.push({ label, isMain: label === "top", data });
              bridges.set(label, bridge);
              const ctx = vm.createContext({
                window: win, ardiaPage: bridge, EventTarget: Target, MutationObserver: Observer,
                document: {}, crypto: webcrypto, setTimeout: () => 1, clearTimeout: () => {}
              });
              vm.runInContext(script, ctx);
              return ctx;
            }
            const topCtx = run(root, "top");
            function attach(label) {
              const frame = { top: root, closed: false };
              const parent = {
                postMessage(data) {
                  root.events.message({ data, source: frame, isTrusted: true });
                }
              };
              const child = { top: parent };
              frame.postMessage = (data) => child.events.message({ data, source: parent, isTrusted: true });
              run(child, label);
              children.set(label, child);
            }
            const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
            rl.on("line", (line) => {
              const cmd = JSON.parse(line);
              if (cmd.op === "quit") {
                rl.close();
                process.exit(0);
              }
              if (cmd.op === "attach") {
                attach(cmd.label);
              } else if (cmd.op === "eval") {
                vm.runInContext(cmd.code, topCtx);
              } else if (cmd.op === "bridge") {
                bridges.get(cmd.label)?.events?.message?.({ data: cmd.data });
              } else if (cmd.op === "pagehide") {
                children.get(cmd.label)?.events?.pagehide?.();
              }
              const batch = messages.splice(0, messages.length);
              process.stdout.write(JSON.stringify(batch) + "\n");
            });
        """.trimIndent()
        val process = ProcessBuilder("node", "-e", driver, PageMediaDocument.script)
            .redirectErrorStream(true).start()
        try {
            val writer = process.outputStream.bufferedWriter()
            val reader = process.inputStream.bufferedReader()
            val browser = Browser()
            val replies = HashMap<String, Any>()
            val replyLabels = java.util.IdentityHashMap<Any, String>()
            fun replyOf(label: String): Any = replies.getOrPut(label) {
                Any().also { replyLabels[it] = label }
            }
            var evalCursor = 0
            var postCursor = 0
            var dropF0Answers = false
            var sawReplaced = false
            val seenGone = mutableListOf<String>()

            fun rpc(payload: JSONObject): List<Triple<String, Boolean, String>> {
                writer.write(payload.toString())
                writer.newLine()
                writer.flush()
                val line = reader.readLine() ?: error("node driver terminated unexpectedly")
                val arr = org.json.JSONArray(line)
                return List(arr.length()) { index ->
                    val row = arr.getJSONObject(index)
                    Triple(row.getString("label"), row.getBoolean("isMain"), row.getString("data"))
                }
            }

            fun deliver(events: List<Triple<String, Boolean, String>>) {
                for ((label, isMain, data) in events) {
                    if (isMain && data.startsWith("ardiaMediaDocument:replaced:")) sawReplaced = true
                    if (isMain && data.startsWith("ardiaMediaDocument:gone:")) seenGone += data
                    if (dropF0Answers && label == "f0" && data.startsWith("ardiaMediaDocument:frame:")) continue
                    browser.document.heard(replyOf(label), isMain, data)
                }
            }

            fun drainSideEffects() {
                var guard = 0
                while (evalCursor < browser.scripts.size || postCursor < browser.posted.size) {
                    check(guard++ < 200) { "excessive side-effect rounds" }
                    while (postCursor < browser.posted.size) {
                        val (target, msg) = browser.posted[postCursor++]
                        val label = checkNotNull(replyLabels[target])
                        deliver(rpc(JSONObject().put("op", "bridge").put("label", label).put("data", msg)))
                    }
                    while (evalCursor < browser.scripts.size) {
                        val code = browser.scripts[evalCursor++]
                        deliver(rpc(JSONObject().put("op", "eval").put("code", code)))
                    }
                }
            }

            browser.start()
            browser.document.committed()
            drainSideEffects()
            assertTrue(browser.document.admits(replyOf("top")))

            val initialLabels = List(PageMediaDocument.MAX_FRAMES) { "f$it" }
            for (label in initialLabels) {
                deliver(rpc(JSONObject().put("op", "attach").put("label", label)))
                drainSideEffects()
            }
            repeat(PageMediaDocument.MAX_FRAMES / PageMediaDocument.BATCH_SIZE + 10) {
                if (initialLabels.all { browser.document.admits(replyOf(it)) }) return@repeat
                browser.advance()
                drainSideEffects()
            }
            assertTrue(initialLabels.all { browser.document.admits(replyOf(it)) })

            browser.start()
            deliver(rpc(JSONObject().put("op", "attach").put("label", "overflow")))
            drainSideEffects()
            dropF0Answers = true
            browser.stop()
            drainSideEffects()
            assertFalse(browser.document.admits(replyOf("overflow")))

            repeat(60) {
                if (!browser.document.admits(replyOf("f0"))) return@repeat
                browser.advance()
                drainSideEffects()
            }
            assertFalse(browser.document.admits(replyOf("f0")))
            assertTrue(sawReplaced)
            assertTrue(seenGone.isEmpty())
            assertFalse(browser.document.admits(replyOf("overflow")))

            dropF0Answers = false
            repeat(30) {
                if (browser.document.admits(replyOf("f0"))) return@repeat
                browser.advance()
                drainSideEffects()
            }
            assertTrue(browser.document.admits(replyOf("f0")))
            assertFalse(browser.document.admits(replyOf("overflow")))

            browser.document.heard(replyOf("f0"), false, "typedText:1")
            repeat(10) {
                if (browser.typedText.hasTypedText) return@repeat
                browser.advance()
                drainSideEffects()
            }
            assertTrue(browser.typedText.hasTypedText)
            browser.document.heard(replyOf("f0"), false, "typedText:0")
            repeat(10) {
                if (!browser.typedText.hasTypedText) return@repeat
                browser.advance()
                drainSideEffects()
            }
            assertFalse(browser.typedText.hasTypedText)

            deliver(rpc(JSONObject().put("op", "pagehide").put("label", "f1")))
            drainSideEffects()
            assertFalse(browser.document.admits(replyOf("f1")))
            assertEquals(1, seenGone.size)
            repeat(30) {
                if (browser.document.admits(replyOf("overflow"))) return@repeat
                browser.advance()
                drainSideEffects()
            }
            assertTrue(browser.document.admits(replyOf("f0")))
            assertTrue(browser.document.admits(replyOf("overflow")))

            browser.document.heard(replyOf("overflow"), false, "typedText:1")
            repeat(10) {
                if (browser.typedText.hasTypedText) return@repeat
                browser.advance()
                drainSideEffects()
            }
            assertTrue(browser.typedText.hasTypedText)

            writer.write(JSONObject().put("op", "quit").toString())
            writer.newLine()
            writer.flush()
            assertTrue("node driver exited cleanly", process.waitFor(10, TimeUnit.SECONDS))
            assertEquals(0, process.exitValue())
        } finally {
            process.destroyForcibly()
        }
    }
}
