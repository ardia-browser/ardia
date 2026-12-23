package com.ardia.android.ui

import java.io.File
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SettingsTouchTargetTest {
    private fun source(name: String) = File("src/main/kotlin/com/ardia/android/ui/$name.kt").readText()

    private fun String.function(name: String) = substringAfter("fun $name(", "").substringBefore("\n}")

    private fun assertMinimum(source: String, prefix: String) {
        val size = Regex(Regex.escape(prefix) + """(\d+)\.dp""").find(source)?.groupValues?.get(1)?.toInt()
        assertTrue("Expected at least 48 dp after $prefix, found $size", size != null && size >= 48)
    }

    private val kit = source("SettingsKit")
    private val home = source("SettingsHome")
    private val search = home.function("SettingsSearch")
    private val shrinkingModifier = Regex("""\.(?:scale|(?:required)?(?:Size|Width|Height)(?:In)?|graphicsLayer)\(""", RegexOption.IGNORE_CASE)

    @Test
    fun bothRowTypesUseTheMinimumHeight() {
        assertMinimum(kit, "val rowMinHeight = ")
        for (row in listOf(kit.function("SettingsSegmentedRow"), home.function("SettingsHomeRow"))) {
            assertTrue(row.contains(".heightIn(min = SettingsLayout.rowMinHeight)"))
        }
    }

    @Test
    fun backKeepsTheMaterialTouchTarget() {
        val back = kit.function("SettingsBarBackButton")
        assertTrue(back.contains("IconButton("))
        assertFalse(shrinkingModifier.containsMatchIn(back))
    }

    @Test
    fun switchesKeepTheirNativeSize() {
        val toggle = kit.function("SettingsSwitch")
        assertTrue(toggle.contains("Switch("))
        assertFalse(shrinkingModifier.containsMatchIn(toggle))
    }

    @Test
    fun searchFieldHasMinimumHeight() {
        assertMinimum(search, ".heightIn(min = ")
    }

    @Test
    fun clearSearchUsesTheFullButtonTarget() {
        val pieces = source("Pieces")
        assertMinimum(pieces, "val touchTarget = ")
        val button = pieces.function("BarIconButton")
        assertTrue(button.contains("width: Dp = Bar.touchTarget"))
        assertTrue(button.contains(".size(width, Bar.touchTarget)"))
        val clear = search.substringAfter("BarIconButton(", "")
        assertTrue(clear.contains("\"Clear Search\""))
        assertFalse(Regex("""\bwidth\s*=""").containsMatchIn(clear))
    }
}
