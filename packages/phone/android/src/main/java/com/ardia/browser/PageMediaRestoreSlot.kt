package com.ardia.browser

import android.os.Bundle

class PageMediaRestoreSlot {
    private var kept: PageMediaRestore? = null
    private var applied = false

    val wantsScript: Boolean get() = kept != null && !applied

    fun answer(origin: String?, fromTop: Boolean, pageUrl: String?): String? =
        kept?.takeIf { !applied && it.matchesOrigin(origin, fromTop, pageUrl) }?.message()

    fun applied(origin: String?, fromTop: Boolean, pageUrl: String?): Boolean {
        if (applied || kept?.matchesOrigin(origin, fromTop, pageUrl) != true) return false
        applied = true
        return true
    }

    fun latest(snapshot: PageMediaRestore?, playedSince: Boolean, url: String?): PageMediaRestore? =
        snapshot ?: kept?.takeIf { !playedSince && it.matchesUrl(url) }

    fun capture(snapshot: PageMediaRestore?, playedSince: Boolean, url: String?) {
        kept = latest(snapshot, playedSince, url)
        applied = false
    }

    fun restoreFrom(bundle: Bundle?, pendingUrl: String?, fallbackUrl: String?) {
        val target = pendingUrl ?: fallbackUrl
        if (bundle != null) {
            kept = PageMediaRestore.readFrom(bundle)?.takeIf { target == null || it.matchesUrl(target) }
            applied = false
        } else if (pendingUrl != null && kept?.matchesUrl(pendingUrl) == false) {
            forget()
        }
    }

    fun navigatingTo(url: String?): Boolean {
        if (kept?.matchesUrl(url) != false) return false
        forget()
        return true
    }

    fun forget() {
        kept = null
        applied = false
    }
}
