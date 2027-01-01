package com.ardia.android.browse

import android.app.Activity
import android.os.Build
import android.view.View
import android.view.WindowManager
import android.view.inspector.WindowInspector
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
    }

    fun matchOpenWindows(activity: Activity) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return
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
