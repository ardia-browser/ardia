package com.ardia.android.browse

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PageIconStoreTest {
    @Test
    fun remembersForgetsAndBoundsLivePageIcons() {
        val store = PageIconStore<String>(capacity = 2)
        store.put("router", "icon-router")
        store.put("nas", "icon-nas")
        assertEquals("icon-router", store.get("router"))
        assertEquals(mapOf("router" to "icon-router", "nas" to "icon-nas"), store.icons.value)

        store.put("printer", "icon-printer")
        assertNull(store.get("nas"))
        assertEquals(mapOf("router" to "icon-router", "printer" to "icon-printer"), store.icons.value)

        store.forget("router")
        assertNull(store.get("router"))
        assertEquals(mapOf("printer" to "icon-printer"), store.icons.value)

        store.clear()
        assertEquals(emptyMap<String, String>(), store.icons.value)
    }
}
