package com.ardia.phone

import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import org.junit.Assert.assertEquals
import org.junit.Test

class HostVisibilityTest {
    private class Host : LifecycleOwner {
        val registry = LifecycleRegistry.createUnsafe(this)
        override val lifecycle: Lifecycle get() = registry

        fun reach(vararg events: Lifecycle.Event) {
            for (event in events) registry.handleLifecycleEvent(event)
        }
    }

    private val seen = mutableListOf<String>()
    private val visibility = HostVisibility(shown = { seen += "shown" }, hidden = { seen += "hidden" })

    @Test
    fun aPauseAloneNeverHidesTheHost() {
        val host = Host()
        visibility.watch(host)
        host.reach(Lifecycle.Event.ON_CREATE, Lifecycle.Event.ON_START, Lifecycle.Event.ON_RESUME)
        assertEquals(listOf("shown"), seen)

        host.reach(Lifecycle.Event.ON_PAUSE)
        assertEquals("a permission prompt or a share sheet pauses the host and leaves it on screen", listOf("shown"), seen)

        host.reach(Lifecycle.Event.ON_RESUME, Lifecycle.Event.ON_PAUSE, Lifecycle.Event.ON_STOP)
        assertEquals(listOf("shown", "hidden"), seen)

        host.reach(Lifecycle.Event.ON_START)
        assertEquals(listOf("shown", "hidden", "shown"), seen)
    }

    @Test
    fun aHostAlreadyOnScreenIsReportedShownWhenWatched() {
        val host = Host()
        host.reach(Lifecycle.Event.ON_CREATE, Lifecycle.Event.ON_START, Lifecycle.Event.ON_RESUME)
        visibility.watch(host)
        visibility.watch(host)
        assertEquals(listOf("shown"), seen)

        host.reach(Lifecycle.Event.ON_PAUSE, Lifecycle.Event.ON_STOP)
        assertEquals(listOf("shown", "hidden"), seen)
    }

    @Test
    fun aReplacedHostNoLongerReports() {
        val old = Host()
        old.reach(Lifecycle.Event.ON_CREATE, Lifecycle.Event.ON_START, Lifecycle.Event.ON_RESUME)
        visibility.watch(old)
        val next = Host()
        next.reach(Lifecycle.Event.ON_CREATE)
        visibility.watch(next)
        seen.clear()

        old.reach(Lifecycle.Event.ON_PAUSE, Lifecycle.Event.ON_STOP, Lifecycle.Event.ON_DESTROY)
        assertEquals(emptyList<String>(), seen)

        next.reach(Lifecycle.Event.ON_START)
        assertEquals(listOf("shown"), seen)

        visibility.watch(null)
        next.reach(Lifecycle.Event.ON_STOP)
        assertEquals(listOf("shown"), seen)
    }
}
