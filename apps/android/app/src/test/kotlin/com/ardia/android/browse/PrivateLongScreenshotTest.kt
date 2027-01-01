package com.ardia.android.browse

import android.app.Activity
import android.graphics.Point
import android.graphics.Rect
import android.os.CancellationSignal
import android.view.ScrollCaptureCallback
import android.view.ScrollCaptureSession
import android.view.ScrollCaptureTarget
import android.view.View
import android.widget.FrameLayout
import java.util.function.Consumer
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = android.app.Application::class)
class PrivateLongScreenshotTest {
    private object Scrolls : ScrollCaptureCallback {
        override fun onScrollCaptureSearch(signal: CancellationSignal, onReady: Consumer<Rect>) = onReady.accept(Rect())

        override fun onScrollCaptureStart(session: ScrollCaptureSession, signal: CancellationSignal, onReady: Runnable) = onReady.run()

        override fun onScrollCaptureImageRequest(session: ScrollCaptureSession, signal: CancellationSignal, captureArea: Rect, onComplete: Consumer<Rect>) = onComplete.accept(Rect())

        override fun onScrollCaptureEnd(onReady: Runnable) = onReady.run()
    }

    @Test
    fun nothingInTheWindowCanBeCapturedWhileAnythingIncognitoIsShown() {
        val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
        val scroller = View(activity).apply { setScrollCaptureCallback(Scrolls) }
        activity.setContentView(FrameLayout(activity).apply { addView(scroller) })
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        val window = activity.window.decorView
        fun targets(): List<View> {
            val found = mutableListOf<ScrollCaptureTarget>()
            window.dispatchScrollCaptureSearch(Rect(0, 0, window.width, window.height), Point()) { found += it }
            return found.map { it.containingView }
        }
        assertEquals(listOf(scroller), targets())
        PrivateScreen.leaveOutOfLongScreenshots(activity, true)
        assertEquals(emptyList<View>(), targets())
        PrivateScreen.leaveOutOfLongScreenshots(activity, false)
        assertEquals(listOf(scroller), targets())
    }
}
