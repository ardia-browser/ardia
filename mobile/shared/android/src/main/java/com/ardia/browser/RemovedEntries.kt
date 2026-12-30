package com.ardia.browser

internal class RemovedEntries {
    data class Listed(val urls: List<String>, val current: Int)

    private var listed = Listed(emptyList(), -1)
    private var removed = emptySet<Int>()

    fun isEmpty() = removed.isEmpty()

    fun isNotEmpty() = removed.isNotEmpty()

    operator fun contains(index: Int) = index in removed

    fun clear() {
        removed = emptySet()
    }

    fun remove(now: Listed, covers: (String) -> Boolean) {
        follow(now)
        removed = removed + now.urls.indices.filter { it != now.current && covers(now.urls[it]) }
    }

    fun step(now: Listed, direction: Int): Int? {
        follow(now)
        var index = now.current + direction
        while (index in now.urls.indices) {
            if (index !in removed) return index - now.current
            index += direction
        }
        return null
    }

    fun follow(now: Listed) {
        val before = listed
        listed = now
        if (removed.isEmpty() || now == before) return
        val isSameList = now.urls.size == before.urls.size &&
            now.urls.indices.all { it == now.current || now.urls[it] == before.urls[it] }
        val kept = mutableSetOf<Int>()
        if (isSameList) {
            kept += removed
        } else {
            var old = before.current
            for (index in now.current - 1 downTo 0) {
                val same = (old downTo 0).firstOrNull { before.urls[it] == now.urls[index] } ?: continue
                if (same in removed) kept += index
                old = same - 1
            }
        }
        removed = kept - now.current
    }
}
