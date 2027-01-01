package com.ardia.android.core

import android.content.SharedPreferences
import com.ardia.mobile.TabSpaces
import com.ardia.mobile.Tabs
import com.ardia.mobile.TabsSnapshot

internal class LaunchSpaces(private val preferences: SharedPreferences) {
    fun restore(tabs: Tabs) {
        val known = preferences.getString(KNOWN, null)?.split(SEPARATOR).orEmpty().filter { it.isNotEmpty() }
        if (known.isEmpty()) return
        runCatching { tabs.setSpaces(tabs.snapshot().spacesShowing(known, preferences.getString(DEFAULT, null))) }
    }

    fun keep(known: List<String>, defaultId: String?) {
        preferences.edit().putString(KNOWN, known.joinToString(SEPARATOR)).putString(DEFAULT, defaultId).apply()
    }

    companion object {
        const val PREFERENCES = "ardia_launch_spaces"
        private const val KNOWN = "known"
        private const val DEFAULT = "default"
        private const val SEPARATOR = "\n"
    }
}

internal fun TabsSnapshot.spacesShowing(known: List<String>, defaultId: String?): TabSpaces {
    val selected = open.firstOrNull { it.id == selectedId }?.spaceId
    val current = spaces.current?.takeIf { it in known } ?: selected?.takeIf { it in known } ?: defaultId
    return TabSpaces(current = current, defaultId = defaultId, known = known)
}
