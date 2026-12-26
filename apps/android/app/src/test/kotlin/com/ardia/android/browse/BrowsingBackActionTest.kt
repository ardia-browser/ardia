package com.ardia.android.browse

import org.junit.Assert.assertEquals
import org.junit.Test

class BrowsingBackActionTest {
    @Test
    fun goesBackInPageHistoryWhenPageCanGoBack() {
        assertEquals(BrowsingBackAction.GoBack, browsingBackAction(wentBack = true, awaitingRestore = false, isOpenedFromApp = false))
        assertEquals(BrowsingBackAction.GoBack, browsingBackAction(wentBack = true, awaitingRestore = false, isOpenedFromApp = true))
    }

    @Test
    fun consumesBackWhileHistoryRestorationIsPending() {
        assertEquals(BrowsingBackAction.WaitForRestore, browsingBackAction(wentBack = false, awaitingRestore = true, isOpenedFromApp = false))
        assertEquals(BrowsingBackAction.WaitForRestore, browsingBackAction(wentBack = false, awaitingRestore = true, isOpenedFromApp = true))
    }

    @Test
    fun closesTabAndLeavesWhenOpenedFromAnotherAppAtHistoryRoot() {
        assertEquals(BrowsingBackAction.CloseAndLeave, browsingBackAction(wentBack = false, awaitingRestore = false, isOpenedFromApp = true))
    }

    @Test
    fun leavesAppInsteadOfOpeningDeckAtHistoryRoot() {
        assertEquals(BrowsingBackAction.Leave, browsingBackAction(wentBack = false, awaitingRestore = false, isOpenedFromApp = false))
    }
}
