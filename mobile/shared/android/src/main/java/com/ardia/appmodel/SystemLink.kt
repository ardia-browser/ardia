package com.ardia.appmodel

import android.net.Uri
import com.ardia.browser.BrowserUrl

sealed interface SystemLink {
    data class Search(val query: String?) : SystemLink

    data object VoiceSearch : SystemLink

    data object Incognito : SystemLink

    data class Open(val url: String) : SystemLink

    data class Tab(val id: String) : SystemLink

    data object MacTabs : SystemLink

    data object Downloads : SystemLink

    data class Space(val id: String) : SystemLink

    val uri: String
        get() = when (this) {
            is Search -> if (query.isNullOrEmpty()) "$SCHEME://search" else "$SCHEME://search?q=" + Uri.encode(query)
            VoiceSearch -> "$SCHEME://voice"
            Incognito -> "$SCHEME://incognito"
            is Open -> "$SCHEME://open?url=" + Uri.encode(url)
            is Tab -> "$SCHEME://tab/$id"
            MacTabs -> "$SCHEME://mac-tabs"
            Downloads -> "$SCHEME://downloads"
            is Space -> "$SCHEME://space/$id"
        }

    companion object {
        const val SCHEME = BrowserUrl.BROWSE_SCHEME

        fun parse(uri: String): SystemLink? {
            val parsed = runCatching { Uri.parse(uri) }.getOrNull() ?: return null
            if (parsed.scheme?.lowercase() != SCHEME) return null
            return when (parsed.host?.lowercase()) {
                "search" -> Search(parsed.getQueryParameter("q")?.trim()?.ifEmpty { null })
                "voice" -> VoiceSearch
                "incognito" -> Incognito
                "mac-tabs" -> MacTabs
                "downloads" -> Downloads
                "space" -> parsed.path?.trim('/')?.ifEmpty { null }?.let(::Space)
                "open" -> parsed.getQueryParameter("url")?.takeIf(BrowserUrl::isWeb)?.let(::Open)
                "tab" -> parsed.path?.trim('/')?.ifEmpty { null }?.let(::Tab)
                else -> null
            }
        }
    }
}
