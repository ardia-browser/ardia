package com.ardia.android.ui

import com.ardia.android.browse.ZapChange
import com.ardia.android.browse.ZapNode
import com.ardia.android.browse.ZapSession
import com.ardia.android.browse.ZapState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ElementZapBarTest {
    @Test
    fun browsingHintFollowsHiddenItemReview() {
        val browsing = ZapState("example.com", rulesLoaded = true, hidden = listOf("#promo"))
        val review = browsing.copy(reviewing = true)
        assertEquals("Tap an item on the page to select it.", browsingHint(browsing))
        assertEquals("Tap to highlight. Tap × to restore.", browsingHint(review))
        assertEquals("No hidden items on this site.", browsingHint(review.copy(hidden = emptyList())))
    }

    @Test
    fun failedInitialReadPreservesTheUnknownRulesAcrossHideAndUndo() {
        val initial = ZapState("example.com").onReadFailure(3)
        assertEquals(true, initial.canReview)
        assertEquals(true, initial.copy(reviewing = true).canClear)
        val changed = initial.record(ZapChange.Hidden("#new")).onReadFailure(3)
        assertEquals(false, changed.rulesLoaded)
        assertEquals(emptyList<String>(), changed.hidden)
        assertEquals(listOf(ZapChange.Hidden("#new")), changed.history)
        assertEquals(initial, changed.afterUndo())
        val loaded = changed.withHidden(listOf("#old", "#new"))
        assertEquals(true, loaded.rulesLoaded)
        assertEquals(listOf("#old"), loaded.afterUndo().hidden)
    }

    @Test
    fun failedReviewReadStillAllowsClearingKnownSiteRules() {
        val unavailable = ZapState("example.com", reviewing = true, reviewUnavailable = true)
        assertEquals(true, unavailable.canClear)
        assertEquals(false, unavailable.copy(reviewing = false).canClear)
        val cleared = unavailable.withHidden(emptyList()).record(ZapChange.Cleared(listOf("#promo")))
        assertEquals(false, cleared.canClear)
        assertEquals(false, cleared.reviewUnavailable)
        assertEquals(listOf("#promo"), cleared.afterUndo().hidden)
    }

    @Test
    fun highlightingRowsDoesNotClearRulesOrCreateUndoHistory() {
        val rules = listOf("#a", "#b", "#c")
        val review = ZapState("example.com", rulesLoaded = true, hidden = rules, reviewing = true)
        val both = review.toggleHighlight("#c").toggleHighlight("#a")
        assertEquals(rules, both.hidden)
        assertEquals(listOf("#b"), both.concealed)
        assertEquals(true, both.history.isEmpty())
        assertEquals(review, both.toggleHighlight("#a").toggleHighlight("#c"))
        assertEquals(setOf("#a"), both.withHidden(listOf("#a", "#b")).highlighted)
        assertEquals(true, both.withHidden(emptyList()).highlighted.isEmpty())
        assertEquals(review, review.toggleHighlight("#missing"))
    }

    @Test
    fun removingLastItemCollapsesListAndKeepsUndoAvailable() {
        val review = ZapState("example.com", rulesLoaded = true, hidden = listOf("#a", "#b"), reviewing = true)
        val remaining = review.withHidden(listOf("#b"))
        assertEquals(true, remaining.reviewing)
        val cleared = remaining.record(ZapChange.Cleared(remaining.hidden)).withHidden(emptyList())
        assertEquals(false, cleared.reviewing)
        assertEquals(1, cleared.history.size)
        assertEquals(false, cleared.withHidden(remaining.hidden).reviewing)
    }

    @Test
    fun selectedItemFollowsExpandAndShrink() {
        val session = ZapSession("example.com")
        session.pick(listOf(ZapNode("button", label = "Join"), ZapNode("div", label = "Travel club")))
        assertEquals("Join", session.selectedNode?.label)
        session.wider()
        assertEquals("Travel club", session.selectedNode?.label)
        session.narrower()
        assertEquals("Button", selectedItemKind(requireNotNull(session.selectedNode).tag))
        session.pick(emptyList())
        assertNull(session.selectedNode)
    }

    @Test
    fun selectionCountDistinguishesOneItemFromRepeatedMatches() {
        assertEquals("No matching items", selectionCount(0))
        assertEquals("1 item selected", selectionCount(1))
        assertEquals("3 matching items", selectionCount(3))
    }
}
