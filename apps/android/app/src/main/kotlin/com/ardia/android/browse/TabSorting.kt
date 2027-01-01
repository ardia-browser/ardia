package com.ardia.android.browse

import com.ardia.mobile.TabAction
import com.ardia.mobile.TabSort
import com.ardia.mobile.TabSortKey

object TabSortWords {
    const val sortTabs = "Sort Tabs"
    const val bySite = "By Site"
    const val byTitle = "By Title"
    const val alreadySorted = "Already sorted"
    const val sortFailed = "Couldn’t sort tabs"
    const val back = "Back, Sort Tabs"
    const val submenu = "Submenu"

    fun sorted(count: Int): String = if (count == 1) "Sorted 1 tab" else "Sorted $count tabs"
}

fun Browser.sortPlan(tabIds: List<String>, by: TabSortKey): TabSort? = store.tabs.sortPlan(tabIds, by)

fun Browser.sortTabs(sort: TabSort): Boolean = store.apply(TabAction.Arrange(sort.stored)) != null

fun Browser.undoSort(sort: TabSort) {
    store.tabs.sortUndo(sort)?.let { store.apply(TabAction.Arrange(it)) }
}
