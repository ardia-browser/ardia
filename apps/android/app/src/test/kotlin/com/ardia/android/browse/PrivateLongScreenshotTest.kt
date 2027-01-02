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
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import com.ardia.android.ui.ComposeFrames
import com.ardia.android.ui.solidNavigationStrip
import java.time.Duration
import java.util.function.Consumer
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowDialog

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = android.app.Application::class)
class PrivateLongScreenshotTest {
    @get:Rule
    val frames = ComposeFrames()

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

    @Test
    fun aListThatOpensWhileSomethingElseHasTheFocusIsLeftOutWithoutATimer() {
        val controller = Robolectric.buildActivity(Activity::class.java).setup()
        val activity = controller.get()
        val looper = org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper())
        fun open() = android.app.AlertDialog.Builder(activity).setItems(Array(60) { "Option $it" }, null).show().window!!.decorView.also { looper.idleFor(Duration.ofSeconds(1)) }
        val excluded = View.SCROLL_CAPTURE_HINT_EXCLUDE or View.SCROLL_CAPTURE_HINT_EXCLUDE_DESCENDANTS
        val earlier = open()
        assertEquals(View.SCROLL_CAPTURE_HINT_AUTO, earlier.scrollCaptureHint)
        PrivateScreen.leaveOutOfLongScreenshots(activity, true)
        PrivateScreen.leaveOutOfLongScreenshots(activity, true)
        assertEquals(excluded, earlier.scrollCaptureHint)
        controller.windowFocusChanged(false)
        looper.idleFor(Duration.ofMinutes(1))
        assertEquals("nothing is scheduled while the phone sits there", Duration.ZERO, looper.nextScheduledTaskTime)
        val behind = open()
        assertEquals(excluded, behind.scrollCaptureHint)
        assertEquals("a window over another one", excluded, open().scrollCaptureHint)
        PrivateScreen.leaveOutOfLongScreenshots(activity, false)
        assertEquals(View.SCROLL_CAPTURE_HINT_AUTO, behind.scrollCaptureHint)
        assertEquals(View.SCROLL_CAPTURE_HINT_AUTO, open().scrollCaptureHint)
    }

    @OptIn(ExperimentalMaterial3Api::class)
    @Test
    fun aSheetOverAnythingIncognitoIsLeftOutTooAlthoughItIsItsOwnWindow() {
        for (hidden in listOf(true, false)) {
            val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
            if (hidden) activity.window.decorView.scrollCaptureHint = View.SCROLL_CAPTURE_HINT_EXCLUDE or View.SCROLL_CAPTURE_HINT_EXCLUDE_DESCENDANTS
            activity.setContent { ModalBottomSheet(onDismissRequest = {}) { Box(Modifier.solidNavigationStrip(Color.Blue).size(40.dp)) } }
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idleFor(Duration.ofMillis(200))
            val sheet = ShadowDialog.getLatestDialog().window!!.decorView
            assertEquals(hidden, sheet !== activity.window.decorView && sheet.scrollCaptureHint == activity.window.decorView.scrollCaptureHint && sheet.scrollCaptureHint != View.SCROLL_CAPTURE_HINT_AUTO)
        }
    }
}
