package com.ardia.browser.android.document

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class HtmlDocumentTest {
    @Test
    fun acceptsOnlyReadGrantedContentViewIntents() {
        val view = "android.intent.action.VIEW"
        assertTrue(HtmlDocument.canRead(view, "content", "documents", true))
        assertFalse(HtmlDocument.canRead(view, "content", "documents", false))
        assertFalse(HtmlDocument.canRead(view, "content", "10@documents", true))
        assertFalse(HtmlDocument.canRead(view, "file", "documents", true))
        assertFalse(HtmlDocument.canRead(view, "https", "documents", true))
        assertFalse(HtmlDocument.canRead(view, "content", null, true))
        assertFalse(HtmlDocument.canRead("android.intent.action.SEND", "content", "documents", true))
    }

    @Test
    fun preservesBytesThroughTheExactLimitAndRejectsOverLimitRatherThanTruncating() {
        val html = "<!doctype html><p>Café #1</p>".toByteArray()
        assertArrayEquals(html, HtmlDocument.read(html.inputStream()))
        val limit = ByteArray(HtmlDocument.MAX_BYTES) { (it % 251).toByte() }
        assertArrayEquals(limit, HtmlDocument.read(limit.inputStream()))
        assertNull(HtmlDocument.read((limit + 1.toByte()).inputStream()))
    }
}
