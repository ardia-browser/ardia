package com.ardia.android.browse

import org.junit.Assert.assertEquals
import org.junit.Test

class DeckGroupActionsTest {
    @Test
    fun removedDestinationsAreRejectedBeforeMovingOrDetaching() {
        assertEquals(false, acceptsGroupDestination("work", emptyList(), listOf("work")))
        assertEquals(false, acceptsGroupDestination("work", listOf("work"), listOf("home")))
        assertEquals(true, acceptsGroupDestination("work", listOf("work"), listOf("work")))
        assertEquals(true, acceptsGroupDestination("work", listOf("work"), emptyList()))
    }

    @Test
    fun onlyAnExplicitlyEndedPageCanLoseItsLiveState() {
        for (ended in listOf(null, emptyList(), listOf("b"), listOf("a"), listOf("b", "a"))) {
            var releases = 0
            val closed = releaseClosedPage("a", ended) { releases++ }
            assertEquals(ended?.contains("a") == true, closed)
            assertEquals(if (closed) 1 else 0, releases)
        }
    }

    @Test
    fun failedMovesLeaveMembershipIntactAndDetachErrorsAreDistinctFromNoOps() {
        for (moved in listOf(false, true)) {
            for (removed in listOf(null, false, true)) {
                val calls = mutableListOf<String>()
                val result = moveGroupMember(
                    move = { calls.add("move"); moved },
                    detach = { calls.add("detach"); removed },
                )
                assertEquals(if (moved) listOf("move", "detach") else listOf("move"), calls)
                assertEquals(when {
                    !moved -> GroupMove.Failed
                    removed == null -> GroupMove.DetachFailed
                    else -> GroupMove.Moved
                }, result)
            }
        }
    }

    @Test
    fun staleGroupsCloseNothingAndPartialClosesReportExactlyTheUnconfirmedMembers() {
        val ids = listOf("a", "b", "c")
        for (members in 0..7) {
            for (confirmed in 0..7) {
                val current = ids.filterIndexed { index, _ -> members and (1 shl index) != 0 }.toSet() + "new"
                val ended = ids.filterIndexed { index, _ -> confirmed and (1 shl index) != 0 }
                val attempts = mutableListOf<String>()
                val remaining = closeGroupMembers(ids, current) { id ->
                    attempts.add(id)
                    id in ended
                }
                assertEquals(if (members == 7) ids else emptyList(), attempts)
                assertEquals(if (members == 7) ids.size - ended.size else ids.size, remaining)
            }
        }
    }
}
