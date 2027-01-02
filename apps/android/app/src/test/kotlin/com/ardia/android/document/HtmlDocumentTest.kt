package com.ardia.android.document

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element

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
    fun normalizesAndPrioritizesProviderMimeType() {
        assertTrue(HtmlDocument.isHtmlMimeType("text/html", null))
        assertTrue(HtmlDocument.isHtmlMimeType("TEXT/HTML; charset=utf-8", null))
        assertTrue(HtmlDocument.isHtmlMimeType(null, "text/html; charset=UTF-8"))
        assertTrue(HtmlDocument.isHtmlMimeType("   ", "text/html"))
        assertFalse(HtmlDocument.isHtmlMimeType("text/plain", "text/html"))
        assertFalse(HtmlDocument.isHtmlMimeType("application/octet-stream", "text/html"))
        assertFalse(HtmlDocument.isHtmlMimeType("application/xhtml+xml", "text/html"))
        assertFalse(HtmlDocument.isHtmlMimeType(null, "text/plain"))
        assertFalse(HtmlDocument.isHtmlMimeType(null, null))
    }

    @Test
    fun preservesBytesThroughTheExactLimitAndRejectsOverLimitRatherThanTruncating() {
        val html = "<!doctype html><p>Café #1</p>".toByteArray()
        assertArrayEquals(html, HtmlDocument.read(html.inputStream()))
        val limit = ByteArray(HtmlDocument.MAX_BYTES) { (it % 251).toByte() }
        assertArrayEquals(limit, HtmlDocument.read(limit.inputStream()))
        assertNull(HtmlDocument.read((limit + 1.toByte()).inputStream()))
    }

    @Test
    fun definesASeparateNarrowHtmlViewerInTheManifest() {
        val android = "http://schemas.android.com/apk/res/android"
        val manifest = DocumentBuilderFactory.newInstance().apply { isNamespaceAware = true }.newDocumentBuilder().parse(File("src/main/AndroidManifest.xml")).documentElement
        fun Element.all(tag: String): List<Element> = getElementsByTagName(tag).let { found -> (0 until found.length).map { found.item(it) as Element } }
        fun Element.values(tag: String, name: String): Set<String> = all(tag).map { it.getAttributeNS(android, name) }.filter { it.isNotEmpty() }.toSet()

        val activity = manifest.all("activity").single { it.getAttributeNS(android, "name") == ".document.HtmlDocumentActivity" }
        assertEquals("true", activity.getAttributeNS(android, "exported"))
        assertEquals("true", activity.getAttributeNS(android, "excludeFromRecents"))
        assertTrue(activity.hasAttributeNS(android, "taskAffinity"))
        assertEquals("", activity.getAttributeNS(android, "taskAffinity"))

        val filters = activity.all("intent-filter")
        assertEquals(1, filters.size)
        val filter = filters.single()
        assertEquals(setOf("android.intent.action.VIEW"), filter.values("action", "name"))
        assertEquals(setOf("android.intent.category.DEFAULT"), filter.values("category", "name"))
        val data = filter.all("data")
        assertEquals(1, data.size)
        assertEquals("content", data.single().getAttributeNS(android, "scheme"))
        assertEquals("text/html", data.single().getAttributeNS(android, "mimeType"))
    }

    @Test
    fun htmlPreviewIsOfflineAndDoesNotGetTheBrowsersPageBridge() {
        val viewer = File("src/main/kotlin/com/ardia/android/document/HtmlDocumentActivity.kt").readText()
        assertTrue(Regex("""checkUriPermission\(.*FLAG_GRANT_READ_URI_PERMISSION\)""").containsMatchIn(viewer))
        assertTrue(viewer.contains("HtmlDocument.isHtmlMimeType(contentResolver.getType(uri), request.type)"))
        for (setting in listOf(
            "settings.javaScriptEnabled = false",
            "settings.javaScriptCanOpenWindowsAutomatically = false",
            "settings.allowFileAccess = false",
            "settings.allowContentAccess = false",
            "settings.domStorageEnabled = false",
            "settings.setGeolocationEnabled(false)",
            "settings.blockNetworkLoads = true",
            "settings.cacheMode = WebSettings.LOAD_NO_CACHE",
        )) {
            assertTrue(setting, viewer.contains(setting))
        }
        assertTrue(Regex("""shouldOverrideUrlLoading\(.*\) = true""").containsMatchIn(viewer))
        assertTrue(viewer.contains("override fun shouldInterceptRequest("))
        assertTrue(viewer.contains("if (request.url.scheme == \"data\") return null"))
        assertTrue(viewer.contains("loadDataWithBaseURL(\"about:blank\""))
        assertFalse(Regex("""addJavascriptInterface|addWebMessageListener|PageEngine""").containsMatchIn(viewer))
    }
}
