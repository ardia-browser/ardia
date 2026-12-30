package com.ardia.browser

import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SavedHistoryTest {
    private fun saved(version: Int, entries: List<Int>, shown: Int): ByteArray {
        val bytes = ByteBuffer.allocate(2048).order(ByteOrder.LITTLE_ENDIAN)
        bytes.putInt(0).putInt(version)
        val reverse = version >= 20250213
        if (!reverse) bytes.putInt(entries.size).putInt(entries.indexOf(shown))
        for (entry in if (reverse) entries.reversed() else entries) {
            if (reverse) bytes.putInt(if (entry == shown) 1 else 0)
            val url = "https://host/$entry".toByteArray()
            repeat(2) { bytes.putInt(url.size).put(url).putShort(0) }
            bytes.putInt(0).putInt(0).putInt(1).putInt(65).putInt(0).putInt(0).putInt(0).putInt(0)
            if (version >= 20151204) bytes.putInt(0)
            bytes.putInt(0).putLong(123).putInt(200)
            if (version >= 20260226) bytes.putInt(0)
        }
        bytes.putInt(0, bytes.position() - 4)
        return bytes.array().copyOf(bytes.position())
    }

    @Test
    fun everySubsetOfBackAndForwardKeepsCurrentAndOriginalOrder() {
        val pages = (0..4).toList()
        for (version in listOf(20130814, 20151204, 20250213, 20260226)) {
            for (shown in pages) {
                val state = saved(version, pages, shown)
                for (mask in 0..31) {
                    fun gone(i: Int) = (mask and (1 shl i)) != 0
                    val kept = pages.filter { it == shown || !gone(it) }
                    val actual = SavedHistory.trim(state) { offset, url ->
                        val page = shown + offset
                        require(url == "https://host/$page")
                        gone(page)
                    }
                    assertArrayEquals(saved(version, kept, shown), actual)
                }
                for (end in state.indices) assertNull(SavedHistory.trim(state.copyOf(end)) { _, _ -> false })
            }
        }
    }
}
