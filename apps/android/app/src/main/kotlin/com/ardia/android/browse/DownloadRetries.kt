package com.ardia.android.browse

import com.ardia.browser.DataUrls
import com.ardia.browser.PageDownload
import com.ardia.browser.PageMadeDownloads
import com.ardia.mobile.DownloadRecord

internal class DownloadRetries(private val asks: (PageDownload) -> Boolean, private val closeEmptyTab: (String) -> Unit) {
    private val failed = HashMap<String, String>()

    fun opened(tabId: String, downloadId: String) {
        failed[tabId] = downloadId
    }

    fun tabFor(downloadId: String): String? = failed.entries.firstOrNull { it.value == downloadId }?.key

    fun forget(tabId: String) {
        failed.remove(tabId)
    }

    fun ask(tabId: String, download: PageDownload) {
        val retryOf = failed.remove(tabId)
        asks(download.copy(retryOf = retryOf))
        if (retryOf != null) closeEmptyTab(tabId)
    }

    companion object {
        fun canOpen(sourceUrl: String): Boolean = sourceUrl.isNotEmpty() && !PageMadeDownloads.isBlob(sourceUrl)

        fun withoutATab(failed: DownloadRecord): PageDownload? {
            if (!DataUrls.isData(failed.sourceUrl)) return null
            return PageDownload(
                url = failed.sourceUrl,
                fileName = failed.fileName,
                mimeType = failed.mimeType,
                contentLength = failed.expectedBytes ?: -1,
                userAgent = null,
                contentDisposition = PageMadeDownloads.dispositionFor(failed.fileName),
                referer = null,
                isPrivate = false,
                retryOf = failed.id,
            )
        }
    }
}
