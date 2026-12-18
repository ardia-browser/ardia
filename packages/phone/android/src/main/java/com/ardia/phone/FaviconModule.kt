package com.ardia.phone

import com.ardia.browser.BrowserUrl
import com.ardia.design.EncodedFavicon
import com.ardia.design.FaviconPixels
import com.ardia.design.HttpFaviconFetcher
import expo.modules.kotlin.functions.Coroutine
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

class FaviconModule : Module() {
    private val fetcher = HttpFaviconFetcher()

    override fun definition() = ModuleDefinition {
        Name("ArdiaPhoneFavicons")

        AsyncFunction("look") Coroutine { url: String, dark: Boolean ->
            val seen = seen(url) ?: return@Coroutine null
            FaviconPayloads.look(seen.tone, dark, seen.image)
        }
    }

    private suspend fun seen(url: String): EncodedFavicon? {
        if (!BrowserUrl.isWeb(url)) return null
        synchronized(known) { known[url] }?.let { return it }
        val seen = withContext(Dispatchers.IO) {
            val bytes = fetcher.fetch(url) ?: return@withContext null
            val bitmap = FaviconPixels.decode(bytes, FaviconPixels.PREPARED_SIDE) ?: return@withContext null
            try {
                FaviconPixels.encodePng(bitmap, FaviconPixels.PREPARED_SIDE)
            } finally {
                bitmap.recycle()
            }
        } ?: return null
        synchronized(known) { known[url] = seen }
        return seen
    }

    private companion object {
        const val REMEMBERED = 300

        val known = object : LinkedHashMap<String, EncodedFavicon>(64, 0.75f, true) {
            override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, EncodedFavicon>?): Boolean = size > REMEMBERED
        }
    }
}
