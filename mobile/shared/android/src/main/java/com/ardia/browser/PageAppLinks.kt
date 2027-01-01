package com.ardia.browser

internal class PageAppLinks(
    private val clock: () -> Long,
    private val clientRedirectWindowMillis: Long = DEFAULT_CLIENT_REDIRECT_WINDOW_MILLIS,
) {
    private enum class Phase {
        Idle,
        Pending,
        Committed,
    }

    private var phase = Phase.Idle
    private var originHost: String? = null
    private var fromNewTab = false
    private var committedAt = 0L

    fun startedFromPopup(openerHost: String?) {
        phase = Phase.Pending
        originHost = openerHost
        fromNewTab = true
        committedAt = 0L
    }

    fun canTryApp(url: String, currentHost: String?, isRedirect: Boolean, hasGesture: Boolean): Boolean {
        if (hasGesture && !isRedirect) {
            return ExternalLinks.triesAppFirst(url, currentHost)
        }
        if (!isActiveChain()) return false
        if (fromNewTab && ExternalLinks.isSameSite(url, originHost)) return false
        return ExternalLinks.triesAppFirst(url, originHost) && ExternalLinks.triesAppFirst(url, currentHost)
    }

    fun navigationAllowed(currentHost: String?, isRedirect: Boolean, hasGesture: Boolean) {
        if (hasGesture && !isRedirect) {
            phase = Phase.Pending
            originHost = currentHost
            fromNewTab = false
            committedAt = 0L
            return
        }
        if (isActiveChain()) {
            phase = Phase.Pending
            committedAt = 0L
        } else {
            reset()
        }
    }

    fun committed(url: String, isReload: Boolean = false) {
        if (isReload) {
            reset()
            return
        }
        if (!BrowserUrl.isWeb(url)) return
        when (phase) {
            Phase.Idle -> Unit
            Phase.Pending -> {
                phase = Phase.Committed
                committedAt = clock()
            }
            Phase.Committed -> {
                if (clock() - committedAt !in 0 until clientRedirectWindowMillis) reset()
            }
        }
    }

    fun opened() = reset()

    fun reset() {
        phase = Phase.Idle
        originHost = null
        fromNewTab = false
        committedAt = 0L
    }

    private fun isActiveChain(): Boolean = when (phase) {
        Phase.Idle -> false
        Phase.Pending -> true
        Phase.Committed -> clock() - committedAt in 0 until clientRedirectWindowMillis
    }

    companion object {
        const val DEFAULT_CLIENT_REDIRECT_WINDOW_MILLIS = 1500L
    }
}
