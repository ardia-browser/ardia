package com.ardia.phone

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LaunchSplashTest {
    @Test
    fun holdsUntilInterfaceDrawn() {
        LaunchSplash.begin(nowMillis = 1_000L)
        assertTrue(LaunchSplash.shouldKeepOnScreen(nowMillis = 1_000L))
        assertTrue(LaunchSplash.shouldKeepOnScreen(nowMillis = 3_500L))
        LaunchSplash.interfaceDrawn()
        assertFalse(LaunchSplash.shouldKeepOnScreen(nowMillis = 3_500L))
    }

    @Test
    fun releasesAfterMaximumHoldDuration() {
        LaunchSplash.begin(nowMillis = 1_000L)
        assertTrue(LaunchSplash.shouldKeepOnScreen(nowMillis = 1_000L + LaunchSplash.MAX_HOLD_MILLIS - 1L))
        assertFalse(LaunchSplash.shouldKeepOnScreen(nowMillis = 1_000L + LaunchSplash.MAX_HOLD_MILLIS))
    }

    @Test
    fun beginResetsReadyStateForNextLaunch() {
        LaunchSplash.begin(nowMillis = 1_000L)
        LaunchSplash.interfaceDrawn()
        assertFalse(LaunchSplash.shouldKeepOnScreen(nowMillis = 1_500L))
        LaunchSplash.begin(nowMillis = 2_000L)
        assertTrue(LaunchSplash.shouldKeepOnScreen(nowMillis = 2_100L))
    }
}
