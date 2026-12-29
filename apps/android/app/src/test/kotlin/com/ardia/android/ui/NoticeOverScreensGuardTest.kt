package com.ardia.android.ui

import java.io.File
import org.junit.Assert.assertTrue
import org.junit.Test

class NoticeOverScreensGuardTest {
    @Test
    fun aMessageIsDrawnAboveTheOpenLibraryArchiveOrSettings() {
        val root = File("src/main/kotlin/com/ardia/android/ui/AppRoot.kt").readText()
        val lastScreen = root.lastIndexOf("BrowserOverlay(visible = ")
        val onboarding = root.lastIndexOf("NativeOnboarding(")
        val host = root.indexOf("ArdiaToastHost(")
        assertTrue(
            "Draw the message after every BrowserOverlay, or the open screen hides it.",
            lastScreen > 0 && onboarding > lastScreen && host > onboarding && host == root.lastIndexOf("ArdiaToastHost("),
        )
    }
}
