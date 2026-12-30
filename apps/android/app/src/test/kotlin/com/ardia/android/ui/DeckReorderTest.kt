package com.ardia.android.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DeckReorderTest {
    private val order = listOf("a", "b", "c", "d", "e")

    private fun applied(move: DeckMove, inOrder: List<String>): List<String> {
        val next = inOrder.filterNot { it == move.id }.toMutableList()
        val at = move.before?.let { next.indexOf(it) } ?: next.size
        next.add(if (at < 0) next.size else at, move.id)
        return next
    }

    @Test
    fun groupedDragMovesWithinTheGroupInBackingOrder() {
        val groupOf = { id: String -> if (id == "a" || id == "c") "g1" else null }
        val move = DeckReorder.groupedMove("a", over = "c", display = listOf("a", "c", "b"), backing = listOf("a", "b", "c"), groupOf)
        assertEquals(DeckMove("a", null), move)
        assertEquals(listOf("b", "c", "a"), applied(requireNotNull(move), listOf("a", "b", "c")))
    }

    @Test
    fun groupedDragBackToTheGroupFront() {
        val groupOf = { id: String -> if (id == "a" || id == "c") "g1" else null }
        val move = DeckReorder.groupedMove("a", over = "c", display = listOf("c", "a", "b"), backing = listOf("b", "c", "a"), groupOf)
        assertEquals(DeckMove("a", "b"), move)
        assertEquals(listOf("a", "b", "c"), applied(requireNotNull(move), listOf("b", "c", "a")))
    }

    @Test
    fun ungroupedDragKeepsThePlainMove() {
        val move = DeckReorder.groupedMove("b", over = "a", display = listOf("a", "c", "b"), backing = listOf("a", "b", "c")) { null }
        assertEquals(DeckMove("b", "a"), move)
    }

    @Test
    fun filteredDisplayFallsBackToThePlainMove() {
        val move = DeckReorder.groupedMove("a", over = "c", display = listOf("a", "c"), backing = listOf("a", "b", "c")) { id -> if (id == "a" || id == "c") "g1" else null }
        assertEquals(DeckMove("a", null), move)
    }

    @Test
    fun tileDisposalEndsTheParentDrag() {
        val source = java.io.File("src/main/kotlin/com/ardia/android/ui/TabDeck.kt").readText().replace("\r\n", "\n")
        val loop = source.substringAfter("var dragEnded = false")
        assertTrue("finally {" in loop.substringBefore("TabFace(tab, title"))
        assertTrue(loop.contains("if (dragging && !dragEnded)"))
    }

    @Test
    fun movingForwardLandsAfterTheTarget() {
        val move = DeckReorder.move("a", over = "c", order = order)
        assertEquals(DeckMove("a", "d"), move)
        assertEquals(listOf("b", "c", "a", "d", "e"), applied(requireNotNull(move), order))
    }

    @Test
    fun movingForwardPastTheEndLandsLast() {
        val move = DeckReorder.move("b", over = "e", order = order)
        assertEquals(DeckMove("b", null), move)
        assertEquals(listOf("a", "c", "d", "e", "b"), applied(requireNotNull(move), order))
    }

    @Test
    fun movingBackwardLandsBeforeTheTarget() {
        val move = DeckReorder.move("d", over = "b", order = order)
        assertEquals(DeckMove("d", "b"), move)
        assertEquals(listOf("a", "d", "b", "c", "e"), applied(requireNotNull(move), order))
    }

    @Test
    fun sameUnknownOrMissingTabsNeverMove() {
        assertNull(DeckReorder.move("a", over = "a", order = order))
        assertNull(DeckReorder.move("missing", over = "b", order = order))
        assertNull(DeckReorder.move("a", over = "missing", order = order))
        assertNull(DeckReorder.move("a", over = "b", order = emptyList()))
    }

    @Test
    fun adjacentForwardAndBackwardMovesAreStable() {
        assertEquals(listOf("b", "a", "c", "d", "e"), applied(requireNotNull(DeckReorder.move("a", over = "b", order = order)), order))
        assertEquals(listOf("a", "c", "b", "d", "e"), applied(requireNotNull(DeckReorder.move("c", over = "b", order = order)), order))
    }

    @Test
    fun restoreReturnsToTheOriginalSuccessor() {
        val dragged = applied(requireNotNull(DeckReorder.move("a", over = "c", order = order)), order)
        val back = DeckReorder.restore("a", order = dragged, original = order)
        assertEquals(DeckMove("a", "b"), back)
        assertEquals(order, applied(requireNotNull(back), dragged))
    }

    @Test
    fun restoreAfterMovingToTheEndReturnsBeforeTheOriginalNeighbour() {
        val dragged = applied(requireNotNull(DeckReorder.move("c", over = "e", order = order)), order)
        val back = DeckReorder.restore("c", order = dragged, original = order)
        assertEquals(DeckMove("c", "d"), back)
        assertEquals(order, applied(requireNotNull(back), dragged))
    }

    @Test
    fun restoreIsSilentWhenAlreadyHomeOrGone() {
        assertNull(DeckReorder.restore("b", order = order, original = order))
        assertNull(DeckReorder.restore("b", order = listOf("a", "c"), original = order))
        assertNull(DeckReorder.restore("missing", order = order, original = order))
    }

    @Test
    fun restoreSkipsTabsDeletedDuringTheDrag() {
        val current = listOf("d", "a", "e")
        val back = DeckReorder.restore("a", order = current, original = order)
        assertEquals(DeckMove("a", "d"), back)
        assertEquals(listOf("a", "d", "e"), applied(requireNotNull(back), current))
    }

    @Test
    fun selectionGateAllowsTheFirstPassAndRateLimitsTheRest() {
        var now = 1_000L
        val gate = SelectionHapticGate { now }
        assertTrue(gate.tryFire())
        now += SelectionHapticGate.SELECTION_MIN_INTERVAL_MS - 1
        assertFalse(gate.tryFire())
        now += 1
        assertTrue(gate.tryFire())
        now += 10_000
        assertTrue(gate.tryFire())
    }

    @Test
    fun everySingleStepDragSequenceRestoresExactly() {
        for (from in order.indices) {
            for (to in order.indices) {
                if (from == to) continue
                val id = order[from]
                val target = order[to]
                val moved = applied(requireNotNull(DeckReorder.move(id, over = target, order = order)), order)
                assertEquals("from=$from to=$to moved", to, moved.indexOf(id))
                val back = DeckReorder.restore(id, order = moved, original = order)
                if (back != null) {
                    assertEquals("from=$from to=$to restored", order, applied(back, moved))
                } else {
                    assertEquals("from=$from to=$to already original", order, moved)
                }
            }
        }
    }
}
