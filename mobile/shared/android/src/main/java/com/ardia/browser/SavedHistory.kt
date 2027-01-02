package com.ardia.browser

import android.os.Bundle
import java.nio.ByteBuffer
import java.nio.ByteOrder

object SavedHistory {
    private const val KEY = "WEBVIEW_CHROMIUM_STATE"

    fun removing(bytes: ByteArray, covers: (String) -> Boolean): ByteArray {
        val bundle = PageStateBundles.read(bytes) ?: return byteArrayOf()
        return runCatching {
            if (filter(bundle) { _, url -> covers(url) }) PageStateBundles.write(bundle) else bytes
        }.getOrDefault(byteArrayOf())
    }

    internal fun filter(bundle: Bundle, removed: (Int, String) -> Boolean): Boolean {
        val raw = bundle.getByteArray(KEY) ?: return false
        val result = trim(raw, removed)
        if (result === raw) return false
        if (result == null) bundle.remove(KEY) else bundle.putByteArray(KEY, result)
        return true
    }

    internal fun trim(raw: ByteArray, removed: (Int, String) -> Boolean): ByteArray? = runCatching {
        val data = ByteBuffer.wrap(raw).order(ByteOrder.LITTLE_ENDIAN)
        require(data.int == data.remaining())
        val version = data.int
        require(version in setOf(20130814, 20151204, 20250213, 20260226))
        val reverse = version >= 20250213
        val count = if (reverse) null else data.int
        val current = if (reverse) null else data.int
        val result = ByteBuffer.allocate(raw.size).order(ByteOrder.LITTLE_ENDIAN)
        result.put(raw, 0, data.position())
        fun skip(n: Int) {
            require(n in 0..data.remaining())
            data.position(data.position() + n)
        }
        fun field(unit: Int = 1): IntRange {
            val size = data.int
            require(size in 0..data.remaining() / unit)
            val start = data.position()
            skip((size * unit + 3) and -4)
            return start until start + size * unit
        }
        val entries = mutableListOf<Pair<IntRange, String>>()
        var shown = -1
        while (data.hasRemaining()) {
            val start = data.position()
            val selected = if (reverse) data.int.also { require(it == 0 || it == 1) } == 1 else current == entries.size
            val url = field()
            field()
            field()
            skip(4)
            field(2)
            field()
            skip(4)
            field()
            field()
            if (version >= 20151204) field()
            skip(16)
            if (version >= 20260226) field()
            if (selected) {
                require(shown == -1)
                shown = entries.size
            }
            entries += (start until data.position()) to raw.decodeToString(url.first, url.last + 1)
        }
        require(shown >= 0 && (reverse || entries.size == count))
        var kept = 0
        entries.forEachIndexed { index, (range, url) ->
            val offset = if (reverse) shown - index else index - shown
            if (offset == 0 && !reverse) result.putInt(12, kept)
            if (offset == 0 || !removed(offset, url)) {
                result.put(raw, range.first, range.last - range.first + 1)
                kept++
            }
        }
        if (kept == entries.size) return raw
        if (!reverse) result.putInt(8, kept)
        result.putInt(0, result.position() - 4)
        result.array().copyOf(result.position())
    }.getOrNull()
}
