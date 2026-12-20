package com.ardia.android.ui

import com.ardia.phone.AppIconChoices
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Test
import org.w3c.dom.Element

class AppIconPaneTest {
    @Test
    fun `flat suffix maps to paint style and base ids map to minimal style`() {
        assertEquals(AppIconStyle.Minimal, styleOf("default"))
        assertEquals(AppIconStyle.Minimal, styleOf("midnight"))
        assertEquals(AppIconStyle.Paint, styleOf("default-flat"))
        assertEquals(AppIconStyle.Paint, styleOf("midnight-flat"))
    }

    @Test
    fun `launcher aliases point to the matching paint and minimal resources`() {
        val manifest = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(File("src/main/AndroidManifest.xml"))
        val metadata = manifest.getElementsByTagName("meta-data")
        val styles = mutableSetOf<AppIconStyle>()
        for (index in 0 until metadata.length) {
            val entry = metadata.item(index) as Element
            if (entry.getAttribute("android:name") != AppIconChoices.META_DATA) continue
            val id = entry.getAttribute("android:value")
            val alias = entry.parentNode as Element
            val icon = "@mipmap/ic_launcher_${id.replace('-', '_')}"
            assertEquals(id, icon, alias.getAttribute("android:icon"))
            assertEquals(id, icon, alias.getAttribute("android:roundIcon"))
            styles += styleOf(id)
        }
        assertEquals(AppIconStyle.entries.toSet(), styles)
    }

    @Test
    fun `summaries and spoken names distinguish paint icons from minimal icons`() {
        assertEquals("Default", appIconSummary("default"))
        assertEquals("Default, Paint", appIconSummary("default-flat"))
        assertEquals("Midnight", appIconSpokenName("midnight"))
        assertEquals("Midnight, paint", appIconSpokenName("midnight-flat"))
    }
}
