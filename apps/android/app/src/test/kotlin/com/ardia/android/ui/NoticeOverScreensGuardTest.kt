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
        val between = if (onboarding > 0 && host > onboarding) root.substring(onboarding, host) else ""
        val gated = Regex("""\b(if|when)\s*\(""").containsMatchIn(between)
        assertTrue(
            "Draw the message unconditionally after every BrowserOverlay, or the open screen hides it.",
            lastScreen > 0 && onboarding > lastScreen && host > onboarding && host == root.lastIndexOf("ArdiaToastHost(") && !gated,
        )
    }

    @Test
    fun eachModalSheetHostsFeedbackInItsOwnWindow() {
        val ui = File("src/main/kotlin/com/ardia/android/ui")
        val sheets = ui.listFiles().orEmpty().flatMap { it.readText().split("ModalBottomSheet(").drop(1) }
        assertTrue(sheets.isNotEmpty())
        for (sheet in sheets) {
            assertTrue(sheet.substringAfter(") {").trimStart().startsWith("SheetToastHost()"))
        }
    }

    @Test
    fun sheetKeepsThePopupUntilTheSharedToastExitFinishes() {
        val ui = File("src/main/kotlin/com/ardia/android/ui")
        val sheet = ui.resolve("SheetToastHost.kt").readText().substringBefore("fun HostedToast(")
        assertTrue(
            "The sheet must use transition state alone to retain the popup through exit.",
            !Regex("""\bcenter\s*\.\s*current\b""").containsMatchIn(sheet),
        )
        assertTrue("if (!keepSheetToast(visibility.isIdle, visibility.currentState, visibility.targetState)) return" in sheet.substringBefore("Popup("))
        assertTrue(keepSheetToast(isIdle = false, current = true, target = false))
        assertTrue(keepSheetToast(isIdle = false, current = false, target = false))
        assertTrue(keepSheetToast(isIdle = true, current = false, target = true))
        assertTrue(!keepSheetToast(isIdle = true, current = false, target = false))
        assertTrue("AnimatedToast(center, visibility" in sheet.substringAfter("Popup(", ""))
        assertTrue("visibility = rememberToastVisibility(center)" in ui.resolve("ArdiaToast.kt").readText())
    }
}
