package com.ardia.phone

import android.os.SystemClock

object LaunchSplash {
    const val MAX_HOLD_MILLIS = 5_000L

    @Volatile
    private var ready = false

    @Volatile
    private var startedAt = 0L

    fun begin(nowMillis: Long = SystemClock.uptimeMillis()) {
        ready = false
        startedAt = nowMillis
    }

    fun interfaceDrawn() {
        ready = true
    }

    fun shouldKeepOnScreen(nowMillis: Long = SystemClock.uptimeMillis()): Boolean =
        !ready && (nowMillis - startedAt) < MAX_HOLD_MILLIS
}
