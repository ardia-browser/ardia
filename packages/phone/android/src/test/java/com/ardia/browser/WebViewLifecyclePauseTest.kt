package com.ardia.browser

import org.junit.Assert.assertEquals
import org.junit.Test

class WebViewLifecyclePauseTest {
    @Test
    fun pausesAndResumesLiveViewsAndTimersOncePerTransition() {
        val views = mutableListOf("a", "b")
        val events = mutableListOf<String>()
        val lifecycle = WebViewLifecyclePause(
            live = { views.toList() },
            pauseView = { events += "pause:$it" },
            resumeView = { events += "resume:$it" },
            pauseTimers = { events += "pauseTimers:$it" },
            resumeTimers = { events += "resumeTimers:$it" },
        )

        lifecycle.leaveFront()
        lifecycle.leaveFront()
        assertEquals(listOf("pause:a", "pause:b", "pauseTimers:a"), events)

        events.clear()
        lifecycle.enterFront()
        lifecycle.enterFront()
        assertEquals(listOf("resumeTimers:a", "resume:a", "resume:b"), events)
    }

    @Test
    fun resumesTimersOnNextViewWhenAllViewsClosedWhilePaused() {
        val views = mutableListOf("a")
        val events = mutableListOf<String>()
        val lifecycle = WebViewLifecyclePause(
            live = { views.toList() },
            pauseView = { events += "pause:$it" },
            resumeView = { events += "resume:$it" },
            pauseTimers = { events += "pauseTimers:$it" },
            resumeTimers = { events += "resumeTimers:$it" },
        )

        lifecycle.leaveFront()
        views.clear()
        lifecycle.enterFront()
        events.clear()

        lifecycle.viewReady("c")
        assertEquals(listOf("resumeTimers:c"), events)
    }

    @Test
    fun pausesAViewCreatedWhileInBackground() {
        val views = mutableListOf<String>()
        val events = mutableListOf<String>()
        val lifecycle = WebViewLifecyclePause(
            live = { views.toList() },
            pauseView = { events += "pause:$it" },
            resumeView = { events += "resume:$it" },
            pauseTimers = { events += "pauseTimers:$it" },
            resumeTimers = { events += "resumeTimers:$it" },
        )

        lifecycle.leaveFront()
        assertEquals(emptyList<String>(), events)

        views += "a"
        lifecycle.viewReady("a")
        assertEquals(listOf("pause:a", "pauseTimers:a"), events)

        events.clear()
        lifecycle.enterFront()
        assertEquals(listOf("resumeTimers:a", "resume:a"), events)
    }

    @Test
    fun resumesTimersBeforeLastLiveViewIsDestroyedWhilePaused() {
        val views = mutableListOf("a", "b")
        val events = mutableListOf<String>()
        val lifecycle = WebViewLifecyclePause(
            live = { views.toList() },
            pauseView = { events += "pause:$it" },
            resumeView = { events += "resume:$it" },
            pauseTimers = { events += "pauseTimers:$it" },
            resumeTimers = { events += "resumeTimers:$it" },
        )

        lifecycle.leaveFront()
        events.clear()

        lifecycle.beforeDestroy("a")
        views.remove("a")
        assertEquals(emptyList<String>(), events)

        lifecycle.beforeDestroy("b")
        views.remove("b")
        assertEquals(listOf("resumeTimers:b"), events)

        events.clear()
        lifecycle.enterFront()
        assertEquals(emptyList<String>(), events)
    }
}
