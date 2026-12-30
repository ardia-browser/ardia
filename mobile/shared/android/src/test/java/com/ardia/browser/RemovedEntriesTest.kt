package com.ardia.browser

import org.junit.Assert.assertEquals
import org.junit.Test

class RemovedEntriesTest {
    private class Entry(val url: String, var isRemoved: Boolean = false)

    private class Model(val limit: Int) {
        val entries = mutableListOf(Entry("a"))
        var current = 0
        val tracked = RemovedEntries()

        fun listed() = RemovedEntries.Listed(entries.map { it.url }, current)

        fun visit(url: String) {
            if (entries[current].url == url) return
            while (entries.size > current + 1) entries.removeAt(entries.size - 1)
            if (entries.size == limit) entries.removeAt(0)
            entries += Entry(url)
            current = entries.size - 1
            tracked.follow(listed())
        }

        fun step(direction: Int) {
            var expected: Int? = null
            var index = current + direction
            while (index in entries.indices && expected == null) {
                if (!entries[index].isRemoved) expected = index - current
                index += direction
            }
            assertEquals(expected, tracked.step(listed(), direction))
            current += expected ?: return
            tracked.follow(listed())
        }

        fun delete(url: String) {
            entries.forEachIndexed { index, entry -> if (index != current && entry.url == url) entry.isRemoved = true }
            tracked.remove(listed()) { it == url }
        }
    }

    @Test
    fun deletedPagesStaySkippedThroughEveryOrderOfVisitsStepsAndDeletions() {
        val acts = listOf<(Model) -> Unit>(
            { it.visit("a") },
            { it.visit("b") },
            { it.visit("c") },
            { it.step(-1) },
            { it.step(1) },
            { it.delete("a") },
            { it.delete("b") },
        )
        val length = 6
        var orders = 1
        repeat(length) { orders *= acts.size }
        for (order in 0 until orders) {
            val model = Model(limit = 3)
            var rest = order
            repeat(length) {
                acts[rest % acts.size](model)
                rest /= acts.size
                assertEquals(
                    "order $order",
                    model.entries.indices.filter { model.entries[it].isRemoved && it != model.current },
                    model.entries.indices.filter { it in model.tracked },
                )
            }
        }
    }

    @Test
    fun aFullListThatDropsItsOldestEntryKeepsTheDeletedPageSkipped() {
        val urls = (0 until 50).map { "https://example.com/$it" }
        val removed = RemovedEntries()
        removed.remove(RemovedEntries.Listed(urls, 49)) { it.endsWith("/48") }
        val next = RemovedEntries.Listed(urls.drop(1) + "https://example.com/new", 49)
        removed.follow(next)
        assertEquals(listOf(47), next.urls.indices.filter { it in removed })
        assertEquals(-1, removed.step(next, -1))
        val beyond = next.copy(current = 48)
        assertEquals(-2, removed.step(beyond, -1))
    }

    @Test
    fun aPageDroppedFromTheMiddleMovesOnlyWhatFollowsIt() {
        val removed = RemovedEntries()
        removed.remove(RemovedEntries.Listed(listOf("a", "ad", "b", "x", "c"), 4)) { it == "a" || it == "x" }
        val next = RemovedEntries.Listed(listOf("a", "b", "x", "c", "d"), 4)
        removed.follow(next)
        assertEquals(listOf(0, 2), next.urls.indices.filter { it in removed })
    }
}
