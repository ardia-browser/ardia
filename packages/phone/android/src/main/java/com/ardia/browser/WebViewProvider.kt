package com.ardia.browser

import android.content.pm.PackageInfo

internal fun webViewProviderDetails(provider: PackageInfo?): String {
    val version = provider?.versionName?.takeIf { it.isNotBlank() } ?: "Version unavailable"
    return listOfNotNull(version, provider?.packageName?.takeIf { it.isNotBlank() }).joinToString("\n")
}
