package com.ardia.browser

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PageTypedTextTest {
    private var changes = 0
    private val typedText = PageTypedText<String> { changes++ }

    @Test
    fun aPageHasTypedTextWhileAnyOfItsFramesIsDirty() {
        assertTrue(typedText.heard("typedText:1", "top", isMainFrame = true))
        assertTrue(typedText.heard("typedText:1", "frame", isMainFrame = false))
        assertTrue(typedText.hasTypedText)
        assertTrue(typedText.heard("typedText:0", "top", isMainFrame = true))
        assertTrue(typedText.hasTypedText)
        assertTrue(typedText.heard("typedText:0", "frame", isMainFrame = false))
        assertFalse(typedText.hasTypedText)
        assertEquals(2, changes)
    }

    @Test
    fun forgettingAFrameClearsOnlyThatFrame() {
        typedText.heard("typedText:1", "top", isMainFrame = true)
        typedText.heard("typedText:1", "frame", isMainFrame = false)
        typedText.forget("frame")
        assertTrue(typedText.hasTypedText)
        typedText.forget("top")
        assertFalse(typedText.hasTypedText)
        assertEquals(2, changes)
    }

    @Test
    fun aFrameCannotClaimAnythingButOneOrZero() {
        assertTrue(typedText.heard("typedText:true", "top", isMainFrame = true))
        assertTrue(typedText.heard("typedText:yes", "top", isMainFrame = true))
        assertTrue(typedText.heard("typedText:11", "top", isMainFrame = true))
        assertTrue(typedText.heard("typedText:", "top", isMainFrame = true))
        assertFalse(typedText.hasTypedText)
        assertEquals(0, changes)
    }

    @Test
    fun framesBeyondTheCapAreNotKept() {
        for (index in 0 until PageTypedText.MOST_FRAMES + 10) typedText.heard("typedText:1", "frame$index", isMainFrame = false)
        for (index in 0 until PageTypedText.MOST_FRAMES) typedText.heard("typedText:0", "frame$index", isMainFrame = false)
        assertFalse(typedText.hasTypedText)
        typedText.heard("typedText:1", "frame${PageTypedText.MOST_FRAMES + 3}", isMainFrame = false)
        assertTrue(typedText.hasTypedText)
    }

    @Test
    fun mainFrameDirtyStateIsNeverBlockedOrDisplacedBySubframeCap() {
        for (index in 0 until PageTypedText.MOST_FRAMES + 5) typedText.heard("typedText:1", "frame$index", isMainFrame = false)
        typedText.heard("typedText:1", "top", isMainFrame = true)
        for (index in 0 until PageTypedText.MOST_FRAMES) typedText.heard("typedText:0", "frame$index", isMainFrame = false)
        assertTrue(typedText.hasTypedText)
        typedText.heard("typedText:0", "top", isMainFrame = true)
        assertFalse(typedText.hasTypedText)
    }

    @Test
    fun resetForgetsEveryFrameAndNotifiesOnce() {
        typedText.heard("typedText:1", "top", isMainFrame = true)
        typedText.heard("typedText:1", "frame", isMainFrame = false)
        typedText.reset()
        typedText.reset()
        assertFalse(typedText.hasTypedText)
        assertEquals(2, changes)
    }

    @Test
    fun everySharedHostileValueLeavesThePageClean() {
        val hostile = SharedHostileInputs.strings()
        assertTrue("the shared list loaded", hostile.size > 50)
        for ((id, value) in hostile) {
            typedText.heard(value, id)
            typedText.heard("typedText:$value", id)
            typedText.heard("typedText:1$value", id)
        }
        assertFalse(typedText.hasTypedText)
        assertEquals(0, changes)
        assertFalse(typedText.heard("sound:1", "top"))
        assertFalse(typedText.heard(null, "top"))
    }
}
