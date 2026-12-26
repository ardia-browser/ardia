package com.ardia.browser

import android.app.Activity

interface BundledTabs {
    val version: String
    val liveIds: List<String>
    fun attach(activity: Activity)
    fun detach()
    fun open(id: String, setup: PageSetup): Page
    fun existing(id: String): Page?
    fun show(id: String?)
    fun close(id: String)
}

internal fun PageSetup.canUseBundledChromium() =
    !isPrivate && savedState == null && BrowserUrl.isWeb(url)
