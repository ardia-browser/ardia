package com.ardia.browser

internal class WebViewLifecyclePause<W>(
    private val live: () -> List<W>,
    private val pauseView: (W) -> Unit,
    private val resumeView: (W) -> Unit,
    private val pauseTimers: (W) -> Unit,
    private val resumeTimers: (W) -> Unit,
) {
    private var paused = false
    private var timersPaused = false

    fun leaveFront() {
        if (paused) return
        paused = true
        val views = live()
        if (views.isEmpty()) return
        for (view in views) pauseView(view)
        pauseTimers(views.first())
        timersPaused = true
    }

    fun enterFront() {
        if (!paused) return
        paused = false
        val views = live()
        if (views.isEmpty()) return
        if (timersPaused) {
            resumeTimers(views.first())
            timersPaused = false
        }
        for (view in views) resumeView(view)
    }

    fun viewReady(view: W) {
        if (paused) {
            pauseView(view)
            if (!timersPaused) {
                pauseTimers(view)
                timersPaused = true
            }
        } else if (timersPaused) {
            resumeTimers(view)
            timersPaused = false
        }
    }

    fun beforeDestroy(view: W) {
        if (!timersPaused) return
        if (live().none { it !== view }) {
            resumeTimers(view)
            timersPaused = false
        }
    }
}
