package com.ardia.android.browse

import com.ardia.mobile.TabAction
import com.ardia.mobile.TabSort
import com.ardia.mobile.TabSortKey

object TabSortWords {
    const val sortTabs = "Sort Tabs"
    const val bySite = "By Site"
    const val byTitle = "By Title"
    const val alreadySorted = "Already sorted"

    fun sorted(count: Int): String = if (count == 1) "Sorted 1 tab" else "Sorted $count tabs"
}

fun Browser.sortTabs(tabIds: List<String>, by: TabSortKey): TabSort? =
    store.tabs.sortPlan(tabIds, by)?.takeIf { store.apply(TabAction.Arrange(it.stored)) != null }

fun Browser.undoSort(sort: TabSort) {
    store.tabs.sortUndo(sort)?.let { store.apply(TabAction.Arrange(it)) }
}
