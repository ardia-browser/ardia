package com.ardia.android.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import com.ardia.android.filtering.AndroidBlocking
import com.ardia.design.ArdiaSymbols
import java.text.NumberFormat

internal object TrustedSitesWords {
    const val title = "Trusted Sites"
    const val blockAgain = "Block Again"
    const val empty = "No Trusted Sites"
    const val emptyHelp = "Turn off content blockers in a site’s page menu."

    fun value(count: Int): String = if (count == 0) "None" else NumberFormat.getIntegerInstance().format(count)
}

@Composable
internal fun TrustedSitesPane(blocking: AndroidBlocking) {
    val overview by blocking.overview.collectAsState()
    if (overview.trustedSites.isEmpty()) {
        EmptyState(ArdiaSymbols.checkmarkShieldFill, TrustedSitesWords.empty, TrustedSitesWords.emptyHelp)
        return
    }
    SettingsGroup {
        overview.trustedSites.forEach { host ->
            item {
                SettingsNavRow(host, value = TrustedSitesWords.blockAgain, valueActs = true) { blocking.blockOnSiteAgain(host) }
            }
        }
    }
}
