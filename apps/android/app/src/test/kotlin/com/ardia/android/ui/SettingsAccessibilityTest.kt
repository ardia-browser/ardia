package com.ardia.android.ui

import java.io.File
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SettingsAccessibilityTest {
    private fun function(file: String, name: String): String {
        val source = File("src/main/kotlin/com/ardia/android/ui/$file.kt").readText()
        return source.substringAfter("fun $name(", "").substringBefore("\n}")
    }

    @Test
    fun searchKeepsItsLabelWhenPopulated() {
        val search = function("SettingsHome", "SettingsSearch")
        assertTrue(search.contains("label = { Text(label) }"))
    }

    @Test
    fun informationalRowsHaveNoClickAction() {
        val row = function("SettingsKit", "SettingsSegmentedRow")
        val passive = row.substringAfter("if (onClick == null) {", "").substringBefore("} else {")
        assertTrue(passive.contains("SegmentedListItem("))
        assertFalse(passive.contains("onClick"))
        assertFalse(passive.contains("enabled = false"))
    }

    @Test
    fun onlyChoiceRowsUseRadioButtons() {
        val row = function("SettingsKit", "SettingsSegmentedRow")
        assertTrue(row.contains("actionRole: Role = Role.Button"))
        assertTrue(row.contains("role = actionRole"))
        assertFalse(Regex("""(?m)^\s*selected\s*=""").containsMatchIn(row))
        assertTrue(function("SettingsKit", "SettingsCheckRow").contains("actionRole = Role.RadioButton"))
        val toggle = function("SettingsKit", "SettingsToggleRow")
        assertTrue(toggle.contains("actionRole = Role.Switch"))
        assertTrue(toggle.contains("toggleableState = ToggleableState(on)"))
    }
}
