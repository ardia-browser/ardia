package com.ardia.browser

import android.content.Context
import android.content.pm.PackageInfo
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewStartUpConfig
import androidx.webkit.WebViewStartUpResult
import java.util.concurrent.Executors

internal fun webViewProviderDetails(provider: PackageInfo?): String {
    val version = provider?.versionName?.takeIf { it.isNotBlank() } ?: "Version unavailable"
    return listOfNotNull(version, provider?.packageName?.takeIf { it.isNotBlank() }).joinToString("\n")
}

@androidx.annotation.OptIn(WebViewCompat.ExperimentalAsyncStartUp::class)
internal fun warmUpProvider(appContext: Context) {
    val executor = Executors.newSingleThreadExecutor()
    runCatching {
        WebViewCompat.startUpWebView(
            appContext,
            WebViewStartUpConfig.Builder(executor).build(),
            object : WebViewCompat.WebViewStartUpCallback {
                override fun onSuccess(result: WebViewStartUpResult) {
                    executor.shutdown()
                }
            },
        )
    }.onFailure { executor.shutdown() }
}
