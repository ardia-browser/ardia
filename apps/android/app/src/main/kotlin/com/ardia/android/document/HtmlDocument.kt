package com.ardia.android.document

import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.util.Locale

internal object HtmlDocument {
    const val MIME_TYPE = "text/html"
    const val MAX_BYTES = 4 * 1024 * 1024

    fun canRead(action: String?, scheme: String?, authority: String?, hasReadGrant: Boolean): Boolean =
        action == "android.intent.action.VIEW" && scheme == "content" &&
            !authority.isNullOrEmpty() && '@' !in authority && hasReadGrant

    fun isHtmlMimeType(providerType: String?, intentType: String?): Boolean {
        val candidate = providerType?.takeIf { it.isNotBlank() } ?: intentType ?: return false
        return candidate.substringBefore(';').trim().lowercase(Locale.ROOT) == MIME_TYPE
    }

    fun read(input: InputStream, checkActive: () -> Unit = {}): ByteArray? {
        val content = ByteArrayOutputStream()
        val buffer = ByteArray(16 * 1024)
        while (true) {
            checkActive()
            val count = input.read(buffer, 0, minOf(buffer.size, MAX_BYTES + 1 - content.size()))
            if (count < 0) return content.toByteArray()
            if (count > MAX_BYTES - content.size()) return null
            content.write(buffer, 0, count)
        }
    }
}
