package com.ardia.android.ui

import androidx.compose.ui.unit.dp
import com.ardia.design.ArdiaSymbols
import com.ardia.design.ToastTokens
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ArdiaToastTest {
    @Test
    fun queuedUpdateGainingUndoMovesAheadOfNoticesWithoutDuplicating() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        try {
            val center = ToastCenter(scope)
            center.hold(ToastHoldReason.Lifecycle)
            val undo = ToastAction("Undo") {}
            center.show(ArdiaToast("active", "Closed tab", action = undo))
            center.show(ArdiaToast("first", "Closed duplicates", action = undo))
            center.show(ArdiaToast("info", "Copied"))
            center.show(ArdiaToast("tidy", "Nothing to tidy"))
            center.show(ArdiaToast("tidy", "Grouped tabs", action = undo))
            center.dismiss()
            assertEquals("first", center.current?.key)
            center.dismiss()
            assertEquals(undo, center.current?.action)
            assertEquals("tidy", center.current?.key)
            center.dismiss()
            assertEquals("info", center.current?.key)
            center.dismiss()
            assertNull(center.current)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun toastTokensMatchIosConcentricCornerMath() {
        assertEquals(24.dp, ToastTokens.corner(displayCorner = 62.dp, sideInset = 38.dp))
        assertEquals(16.dp, ToastTokens.corner(displayCorner = 0.dp, sideInset = 16.dp))
        assertEquals(24.dp, ToastTokens.corner(displayCorner = 80.dp, sideInset = 16.dp))
        assertEquals(15.dp, ToastTokens.innerCorner(22.dp))
        assertEquals(31.dp, ToastTokens.tileSide)
    }

    @Test
    fun toastDurationAndWarningIconRulesMatchIos() {
        val standard = ArdiaToast(key = "a", title = "Copied Link", icon = ArdiaSymbols.link)
        assertEquals(2400L, standard.durationMillis)
        assertEquals(ArdiaSymbols.link, standard.shownIcon)

        val longToast = ArdiaToast(key = "b", title = "Long message", length = ToastLength.Long)
        assertEquals(3200L, longToast.durationMillis)

        val warning = ArdiaToast(key = "c", title = "Failed", icon = ArdiaSymbols.link, tone = ToastTone.Warning)
        assertEquals(ArdiaSymbols.exclamationmarkTriangleFill, warning.shownIcon)

        val withAction = ArdiaToast(key = "d", title = "Closed 3 tabs", action = ToastAction("Undo") {})
        assertEquals(5000L, withAction.durationMillis)
    }

    @Test
    fun toastCenterHoldsReleasesUpdatesAndRunsAction() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        try {
            val gates = ArrayDeque<CompletableDeferred<Unit>>()
            val slept = mutableListOf<Long>()
            val haptics = mutableListOf<ToastOutcome>()
            val center = ToastCenter(
                scope = scope,
                sleep = { ms ->
                    slept += ms
                    val gate = CompletableDeferred<Unit>()
                    gates.addLast(gate)
                    gate.await()
                },
                onHaptic = { haptics += it },
            )

            var undone = false
            val first = ArdiaToast(
                key = "undo",
                title = "Closed 2 duplicate tabs",
                action = ToastAction("Undo") { undone = true },
                outcome = ToastOutcome.Success,
            )
            center.show(first)
            assertEquals(first, center.current)
            assertEquals(listOf(ToastOutcome.Success), haptics)
            assertEquals(listOf(5000L), slept)

            center.show(first.copy(title = "Closed 3 duplicate tabs"))
            assertEquals(1, haptics.size)

            center.hold()
            assertTrue(center.isHeld)
            gates.forEach { it.complete(Unit) }
            gates.clear()
            assertEquals("Closed 3 duplicate tabs", center.current?.title)

            center.release()
            assertFalse(center.isHeld)
            assertEquals(1, gates.size)

            center.runAction()
            assertTrue(undone)
            assertNull(center.current)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun dragThresholdsAndUpwardResistanceMatchIos() {
        assertTrue(toastShouldDismiss(translationPx = 25f, projectedPx = 0f, distancePx = 24f, projectionPx = 40f))
        assertTrue(toastShouldDismiss(translationPx = 10f, projectedPx = 41f, distancePx = 24f, projectionPx = 40f))
        assertFalse(toastShouldDismiss(translationPx = 24f, projectedPx = 40f, distancePx = 24f, projectionPx = 40f))
        assertEquals(-5f, toastDragOffset(-20f), 0.001f)
        assertEquals(20f, toastDragOffset(20f), 0.001f)
    }

    @Test
    fun noticeMapperAssignsWarningToneAndSmartIcons() {
        val copied = noticeToToast("Link Copied")
        assertEquals(ToastTone.Neutral, copied.tone)
        assertEquals(ArdiaSymbols.link, copied.shownIcon)

        val failed = noticeToToast("Couldn’t start the download")
        assertEquals(ToastTone.Warning, failed.tone)
        assertEquals(ArdiaSymbols.exclamationmarkTriangleFill, failed.shownIcon)
    }

    @Test
    fun sameKeyActionUpdateReplacesCallbackEvenWithIdenticalTitleAndLabel() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        try {
            val gates = ArrayDeque<CompletableDeferred<Unit>>()
            val center = ToastCenter(
                scope = scope,
                sleep = {
                    val gate = CompletableDeferred<Unit>()
                    gates.addLast(gate)
                    gate.await()
                },
            )
            var called = ""
            center.show(ArdiaToast(key = "tidy", title = "Grouped 2 tabs", action = ToastAction("Undo") { called = "first" }))
            center.show(ArdiaToast(key = "tidy", title = "Grouped 2 tabs", action = ToastAction("Undo") { called = "second" }))

            center.runAction()
            assertEquals("second", called)
            assertNull(center.current)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun distinctToastsQueueFifoAndPreserveActionableUndo() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        try {
            val gates = ArrayDeque<CompletableDeferred<Unit>>()
            val center = ToastCenter(
                scope = scope,
                sleep = {
                    val gate = CompletableDeferred<Unit>()
                    gates.addLast(gate)
                    gate.await()
                },
            )
            var undone = false
            val undo = ArdiaToast(key = "tidy", title = "Grouped 3 tabs", action = ToastAction("Undo") { undone = true })
            val notice = noticeToToast("Link Copied")
            val download = ArdiaToast(key = "download:file.pdf", title = "Downloaded file.pdf", icon = ArdiaSymbols.arrowDownCircleFill)

            center.show(undo)
            center.show(notice)
            center.show(download)

            assertEquals("tidy", center.current?.key)
            center.runAction()
            assertTrue(undone)
            assertEquals(notice.key, center.current?.key)

            gates.removeLast().complete(Unit)
            assertEquals(download.key, center.current?.key)

            gates.removeLast().complete(Unit)
            assertNull(center.current)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun accessibilityTimeoutResolverExtendsToastDuration() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        try {
            val slept = mutableListOf<Long>()
            val resolvedFlags = mutableListOf<Pair<Long, Boolean>>()
            val gates = ArrayDeque<CompletableDeferred<Unit>>()
            val center = ToastCenter(
                scope = scope,
                sleep = { ms ->
                    slept += ms
                    val gate = CompletableDeferred<Unit>()
                    gates.addLast(gate)
                    gate.await()
                },
                resolveTimeout = { base, hasAction ->
                    resolvedFlags += base to hasAction
                    if (hasAction) base * 3 else base * 2
                },
            )

            center.show(ArdiaToast(key = "plain", title = "Copied Link"))
            gates.removeLast().complete(Unit)
            center.show(ArdiaToast(key = "undo", title = "Closed 2 tabs", action = ToastAction("Undo") {}))

            assertEquals(listOf(2400L to false, 5000L to true), resolvedFlags)
            assertEquals(listOf(4800L, 15000L), slept)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun dragAndLifecycleHoldsAreTrackedIndependently() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        try {
            val gates = ArrayDeque<CompletableDeferred<Unit>>()
            val center = ToastCenter(
                scope = scope,
                sleep = {
                    val gate = CompletableDeferred<Unit>()
                    gates.addLast(gate)
                    gate.await()
                },
            )

            center.hold(ToastHoldReason.Lifecycle)
            center.show(ArdiaToast(key = "paused", title = "Downloaded file.pdf"))
            assertTrue(center.isHeld)
            assertEquals(0, gates.size)

            center.hold(ToastHoldReason.Drag)
            center.release(ToastHoldReason.Drag)
            assertTrue(center.isHeld)
            assertEquals(0, gates.size)

            center.release(ToastHoldReason.Lifecycle)
            assertFalse(center.isHeld)
            assertEquals(1, gates.size)

            gates.removeLast().complete(Unit)
            assertNull(center.current)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun actionableToastPreemptsInformationalToastAndPreservesItInQueue() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        try {
            val gates = ArrayDeque<CompletableDeferred<Unit>>()
            val center = ToastCenter(
                scope = scope,
                sleep = {
                    val gate = CompletableDeferred<Unit>()
                    gates.addLast(gate)
                    gate.await()
                },
            )
            var undone = false
            val notice = noticeToToast("Link Copied")
            val download = ArdiaToast(key = "download:file.pdf", title = "Downloaded file.pdf")
            val undo = ArdiaToast(key = "tidy", title = "Grouped 3 tabs", action = ToastAction("Undo") { undone = true })

            center.show(notice)
            center.show(download)
            center.show(undo)

            assertEquals("tidy", center.current?.key)
            center.runAction()
            assertTrue(undone)
            assertEquals(notice.key, center.current?.key)

            gates.removeLast().complete(Unit)
            assertEquals(download.key, center.current?.key)

            gates.removeLast().complete(Unit)
            assertNull(center.current)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun staleGenerationActionAndDismissAreIgnored() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        try {
            val gates = ArrayDeque<CompletableDeferred<Unit>>()
            val center = ToastCenter(
                scope = scope,
                sleep = {
                    val gate = CompletableDeferred<Unit>()
                    gates.addLast(gate)
                    gate.await()
                },
            )
            var firstCalled = false
            var secondCalled = false
            center.show(ArdiaToast(key = "tidy", title = "Grouped 2 tabs", action = ToastAction("Undo") { firstCalled = true }))
            val firstGen = center.generation
            center.show(ArdiaToast(key = "close-duplicates", title = "Closed 2 duplicate tabs", action = ToastAction("Undo") { secondCalled = true }))

            gates.removeLast().complete(Unit)
            assertEquals("close-duplicates", center.current?.key)
            val secondGen = center.generation

            center.runAction(firstGen)
            center.dismiss(firstGen)
            assertFalse(firstCalled)
            assertFalse(secondCalled)
            assertEquals("close-duplicates", center.current?.key)

            center.runAction(secondGen)
            assertTrue(secondCalled)
            assertNull(center.current)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun windowOccludedHoldPausesExpiryAndDismissByKeyClearsQueuedUndo() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        try {
            val gates = ArrayDeque<CompletableDeferred<Unit>>()
            val center = ToastCenter(
                scope = scope,
                sleep = {
                    val gate = CompletableDeferred<Unit>()
                    gates.addLast(gate)
                    gate.await()
                },
            )

            center.hold(ToastHoldReason.WindowOccluded)
            center.show(ArdiaToast(key = "tidy", title = "Grouped 2 tabs", action = ToastAction("Undo") {}))
            center.show(ArdiaToast(key = "close-duplicates", title = "Closed 2 duplicate tabs", action = ToastAction("Undo") {}))
            assertTrue(center.isHeld)
            assertEquals(0, gates.size)

            center.dismiss("close-duplicates")
            center.dismiss("tidy")
            assertNull(center.current)

            center.release(ToastHoldReason.WindowOccluded)
            assertFalse(center.isHeld)
        } finally {
            scope.cancel()
        }
    }
}
