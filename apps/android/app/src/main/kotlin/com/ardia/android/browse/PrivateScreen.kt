package com.ardia.android.browse

import android.app.Activity
import android.os.Build
import android.os.Looper
import android.os.MessageQueue
import android.view.View
import android.view.WindowManager
import android.view.inspector.WindowInspector
import androidx.annotation.RequiresApi
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.transformLatest

@OptIn(ExperimentalCoroutinesApi::class)
internal object PrivateScreen {
    const val CLOSING_MILLIS = 500L

    fun isShown(surface: Surface, selectedIsPrivate: Boolean, incognito: Boolean, searching: Boolean, answersPrivately: Boolean): Boolean = when (surface) {
        Surface.Browsing -> selectedIsPrivate || answersPrivately || (incognito && searching)
        Surface.Start, Surface.Deck -> incognito || answersPrivately
    }

    fun shown(browser: Browser): Flow<Boolean> =
        combine(browser.surface, browser.selectedTab, browser.incognito, browser.search, browser.reading.research) { surface, selected, incognito, search, research ->
            isShown(surface, selected?.isPrivate == true, incognito, search != null, research?.isPrivate == true)
        }.untilClosed()

    fun Flow<Boolean>.untilClosed(): Flow<Boolean> = distinctUntilChanged().transformLatest { shown ->
        if (!shown) delay(CLOSING_MILLIS)
        emit(shown)
    }

    fun leaveOutOfLongScreenshots(activity: Activity, hidden: Boolean) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return
        activity.window.decorView.scrollCaptureHint =
            if (hidden) View.SCROLL_CAPTURE_HINT_EXCLUDE or View.SCROLL_CAPTURE_HINT_EXCLUDE_DESCENDANTS else View.SCROLL_CAPTURE_HINT_AUTO
        matchOpenWindows(activity)
        val queue = Looper.myQueue()
        whenIdle?.let(queue::removeIdleHandler)
        whenIdle = null
        if (!hidden) return
        whenIdle = MessageQueue.IdleHandler {
            if (activity.isDestroyed) whenIdle = null else matchOpenWindows(activity)
            whenIdle != null
        }.also(queue::addIdleHandler)
    }

    private var whenIdle: MessageQueue.IdleHandler? = null

    @RequiresApi(Build.VERSION_CODES.S)
    private fun matchOpenWindows(activity: Activity) {
        val hint = activity.window.decorView.scrollCaptureHint
        WindowInspector.getGlobalWindowViews().forEach { it.scrollCaptureHint = hint }
    }

    fun hideFromRecents(activity: Activity, hidden: Boolean) {
        when {
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU -> activity.setRecentsScreenshotEnabled(!hidden)
            hidden -> activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
            else -> activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
    }
}
