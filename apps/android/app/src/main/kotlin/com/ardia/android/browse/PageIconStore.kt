package com.ardia.android.browse

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

internal class PageIconStore<T>(private val capacity: Int = 128) {
    private val entries = LinkedHashMap<String, T>(16, 0.75f, true)
    private val state = MutableStateFlow<Map<String, T>>(emptyMap())

    val icons: StateFlow<Map<String, T>> = state.asStateFlow()

    fun get(tabId: String): T? = synchronized(entries) { entries[tabId] }

    fun put(tabId: String, icon: T) {
        val snapshot = synchronized(entries) {
            if (entries[tabId] === icon) return
            entries[tabId] = icon
            while (entries.size > capacity) {
                val oldest = entries.entries.iterator().next().key
                entries.remove(oldest)
            }
            LinkedHashMap(entries)
        }
        state.value = snapshot
    }

    fun forget(tabId: String) {
        val snapshot = synchronized(entries) {
            if (entries.remove(tabId) == null) return
            LinkedHashMap(entries)
        }
        state.value = snapshot
    }

    fun clear() {
        synchronized(entries) {
            if (entries.isEmpty()) return
            entries.clear()
        }
        state.value = emptyMap()
    }
}
