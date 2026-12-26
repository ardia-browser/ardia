package com.ardia.android.ui

import android.app.Application
import android.os.Looper
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.time.Duration
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class KeyboardRoomTest {
    @get:Rule
    val frames = ComposeFrames()

    private object Host : SearchPullHost {
        override val density = 1f
        override val height = 874f
        override val keyboardRoom = 0
        override fun hideKeyboard() = Unit
        override fun showKeyboard() = Unit
        override fun dismiss() = Unit
        override suspend fun glide(from: Float, to: Float, move: (Float) -> Unit) = move(to)
        override suspend fun keyboardBack(room: Int) = awaitCancellation()
    }

    private val controller = Robolectric.buildActivity(ComponentActivity::class.java).setup()
    private val rooms = KeyboardRoom()
    private var serial by mutableLongStateOf(0)
    private var pull = SearchPull(CoroutineScope(Dispatchers.Unconfined), Host)

    init {
        controller.get().setContent { if (serial > 0) OpensWithItsKeyboard(serial, pull, reduceMotion = false, rooms) }
        settle(20)
    }

    @After
    fun closeTheActivity() {
        controller.pause().stop().destroy()
        shadowOf(Looper.getMainLooper()).idle()
    }

    private fun settle(millis: Long) = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(millis))

    private fun keyboard(height: Int) {
        val insets = WindowInsetsCompat.Builder().setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, height)).setVisible(WindowInsetsCompat.Type.ime(), height > 0).build()
        ViewCompat.dispatchApplyWindowInsets(controller.get().findViewById<ViewGroup>(android.R.id.content).getChildAt(0), insets)
        settle(20)
    }

    private fun open(keyboardAfter: Long?, height: Int = 900): Int {
        pull = SearchPull(CoroutineScope(Dispatchers.Unconfined), Host)
        Snapshot.withMutableSnapshot { serial += 1 }
        settle(20)
        val rose = pull.heldRoom
        settle(keyboardAfter ?: 2_000)
        if (keyboardAfter != null) keyboard(height)
        settle(1_000)
        keyboard(0)
        settle(100)
        return rose
    }

    @Test
    fun everyOpeningAfterTheFirstRisesHoweverSlowTheKeyboardIs() {
        assertEquals(0, open(keyboardAfter = 300))
        for (wait in listOf(300L, 650L, 900L, 300L, 1_500L)) {
            open(keyboardAfter = wait)
            assertEquals("after a keyboard that took $wait ms", 900, open(keyboardAfter = 300))
        }
    }

    @Test
    fun aNewHeightIsUsedNextTimeAndNoKeyboardMeansNoRise() {
        open(keyboardAfter = 300)
        assertEquals(900, open(keyboardAfter = 300, height = 700))
        assertEquals(700, open(keyboardAfter = null))
        assertEquals(0, open(keyboardAfter = null))
    }
}
