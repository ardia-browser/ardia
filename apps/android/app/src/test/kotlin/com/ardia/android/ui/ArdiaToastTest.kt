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
}
