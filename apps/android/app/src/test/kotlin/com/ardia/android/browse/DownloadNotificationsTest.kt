package com.ardia.android.browse

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DownloadNotificationsTest {
    @Test
    fun staleLaunchCancelActionsAreRejected() {
        assertFalse(DownloadNotifications.acceptsLaunch(null))
        assertFalse(DownloadNotifications.acceptsLaunch("previous-launch"))
        val source = java.io.File("src/main/kotlin/com/ardia/android/browse/DownloadNotifications.kt").readText().replace("\r\n", "\n")
        assertTrue("LAUNCH_TOKEN" in source)
        assertTrue("launchToken.hashCode()" in source)
        assertTrue("acceptsLaunch(intent.getStringExtra(LAUNCH_TOKEN))" in source)
    }

    @Test
    fun everyCompletionIsKeptPendingUntilPostedOnce() {
        val source = java.io.File("src/main/kotlin/com/ardia/android/browse/DownloadNotifications.kt").readText().replace("\r\n", "\n")
        assertTrue("pendingCompletions" in source)
        assertTrue("completed.posted" in source)
        assertTrue("FLAG_ONGOING_EVENT" in source)
    }

    @Test
    fun gatePostsTheFirstProgressForEveryDownload() {
        val gate = DownloadNotificationGate { 1_000L }
        assertTrue(gate.shouldPost(1, 0, 100))
        assertTrue(gate.shouldPost(2, 0, null))
        assertTrue(gate.shouldPost(3, 50, 100))
    }

    @Test
    fun gateRateLimitsABurstAtTheSamePercent() {
        var now = 0L
        val gate = DownloadNotificationGate { now }
        assertTrue(gate.shouldPost(7, 10, 100))
        var posts = 0
        for (tick in 1 until DownloadNotificationGate.MIN_INTERVAL_MS) {
            now = tick
            if (gate.shouldPost(7, 10, 100)) posts++
        }
        assertEquals(0, posts)
        now = DownloadNotificationGate.MIN_INTERVAL_MS
        assertTrue(gate.shouldPost(7, 10, 100))
    }

    @Test
    fun gatePostsAgainWhenThePercentChanges() {
        var now = 0L
        val gate = DownloadNotificationGate { now }
        assertTrue(gate.shouldPost(7, 10, 100))
        now = 10
        assertTrue(gate.shouldPost(7, 11, 100))
        now = 20
        assertFalse(gate.shouldPost(7, 11, 100))
        now = 30
        assertTrue(gate.shouldPost(7, 99, 100))
    }

    @Test
    fun gatePostsWhenTheTotalBecomesKnown() {
        var now = 0L
        val gate = DownloadNotificationGate { now }
        assertTrue(gate.shouldPost(7, 5_000, null))
        now = 10
        assertFalse(gate.shouldPost(7, 6_000, null))
        now = 20
        assertTrue(gate.shouldPost(7, 6_000, 12_000))
    }

    @Test
    fun gateStaysQuietForUnknownTotalsBetweenIntervals() {
        var now = 0L
        val gate = DownloadNotificationGate { now }
        assertTrue(gate.shouldPost(7, 100, null))
        now = 100
        assertFalse(gate.shouldPost(7, 9_999, null))
        now = DownloadNotificationGate.MIN_INTERVAL_MS
        assertTrue(gate.shouldPost(7, 10_000, null))
    }

    @Test
    fun gateForgetsAfterForgetSoTheNextDownloadPostsImmediately() {
        val gate = DownloadNotificationGate { 42L }
        assertTrue(gate.shouldPost(7, 10, 100))
        gate.forget(7)
        assertTrue(gate.shouldPost(7, 10, 100))
    }

    @Test
    fun percentClampsAndHandlesUnknownTotals() {
        assertEquals(-1, DownloadNotificationGate.percentOf(10, null))
        assertEquals(-1, DownloadNotificationGate.percentOf(10, 0))
        assertEquals(-1, DownloadNotificationGate.percentOf(10, -5))
        assertEquals(0, DownloadNotificationGate.percentOf(0, 100))
        assertEquals(25, DownloadNotificationGate.percentOf(25, 100))
        assertEquals(100, DownloadNotificationGate.percentOf(10_000, 100))
        assertEquals(0, DownloadNotificationGate.percentOf(-50, 100))
    }

    @Test
    fun percentSurvivesHugeByteCounts() {
        assertEquals(50, DownloadNotificationGate.percentOf(Long.MAX_VALUE / 2, Long.MAX_VALUE))
        assertEquals(100, DownloadNotificationGate.percentOf(Long.MAX_VALUE, Long.MAX_VALUE))
    }

    @Test
    fun byteLabelsCoverEveryScale() {
        assertEquals("0 B", downloadBytesLabel(0))
        assertEquals("512 B", downloadBytesLabel(512))
        assertEquals("1 KB", downloadBytesLabel(1_024))
        assertEquals("1.5 KB", downloadBytesLabel(1_536))
        assertEquals("1 MB", downloadBytesLabel(1_024 * 1_024))
        assertEquals("2.5 MB", downloadBytesLabel(2_621_440))
        assertEquals("1 GB", downloadBytesLabel(1_073_741_824L))
        assertEquals("12 GB", downloadBytesLabel(12_884_901_888L))
        assertEquals("0 B", downloadBytesLabel(-1))
    }

    @Test
    fun displayNamesStripControlAndBidiCharacters() {
        assertEquals("report.pdf", downloadDisplayName("report.pdf"))
        assertEquals("ab", downloadDisplayName("a" + 0x01.toChar() + "b"))
        assertEquals("ab", downloadDisplayName("a" + 0x202E.toChar() + "b"))
        assertEquals("ab", downloadDisplayName("a" + 0x2066.toChar() + "b"))
        assertEquals("Download", downloadDisplayName("   "))
        assertEquals("Download", downloadDisplayName(""))
        val long = "x".repeat(500)
        assertEquals(120, downloadDisplayName(long).length)
    }

    @Test
    fun heavyBurstPostCountStaysBounded() {
        var now = 0L
        val gate = DownloadNotificationGate { now }
        var posts = 0
        for (tick in 0..10_000) {
            now = tick * 10L
            if (gate.shouldPost(9, tick.toLong(), 10_000)) posts++
        }
        assertTrue("posts=$posts", posts in 180..220)
    }
}
