package com.ardia.android.browse

import org.junit.Assert.assertEquals
import org.junit.Test

class BrowsingBackActionTest {
    @Test
    fun goesBackInPageHistoryWhenPageCanGoBack() {
        assertEquals(BrowsingBackAction.GoBack, browsingBackAction(wentBack = true, isOpenedFromApp = false))
        assertEquals(BrowsingBackAction.GoBack, browsingBackAction(wentBack = true, isOpenedFromApp = true))
    }

    @Test
    fun closesTabAndLeavesWhenOpenedFromAnotherAppAtHistoryRoot() {
        assertEquals(BrowsingBackAction.CloseAndLeave, browsingBackAction(wentBack = false, isOpenedFromApp = true))
    }

    @Test
    fun leavesAppInsteadOfOpeningDeckAtHistoryRoot() {
        assertEquals(BrowsingBackAction.Leave, browsingBackAction(wentBack = false, isOpenedFromApp = false))
    }
}
