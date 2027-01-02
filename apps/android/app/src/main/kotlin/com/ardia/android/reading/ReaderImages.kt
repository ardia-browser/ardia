package com.ardia.android.reading

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapRegionDecoder
import android.graphics.Rect
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import com.ardia.research.ResearchFetch
import java.util.Locale
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.ceil
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.Request
import okhttp3.Response

object ReaderImages {
    private const val TIMEOUT_MS = 10_000L
    private const val LARGEST_BYTES = 8L * 1024 * 1024
    private const val MOST_DECODED_BYTES = 192L * 1024 * 1024
    private const val PNG_INTERLACE_AT = 28
    private const val WEBP_KIND_AT = 15
    private val JPEG_TABLES = setOf(0xC4, 0xC8, 0xCC)
    private val WEB_IMAGE = Regex("^https?://", RegexOption.IGNORE_CASE)
    private val fetch: ResearchFetch by lazy { ResearchFetch() }

    fun isWebImage(url: String?): Boolean = url != null && WEB_IMAGE.containsMatchIn(url)

    suspend fun load(url: String, widestPixels: Int): ImageBitmap? {
        if (!isWebImage(url)) return null
        val fetched = try {
            fetchBytes(url)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            null
        }
        val bytes = fetched ?: return null
        return withContext(Dispatchers.Default) { decode(bytes, widestPixels) }
    }

    private suspend fun fetchBytes(url: String): ByteArray? {
        val request = Request.Builder().url(url).header("Accept", "image/*").build()
        return fetch.exchange(request, TIMEOUT_MS) { response -> imageBytes(response) }
    }

    private fun imageBytes(response: Response): ByteArray? {
        val type = response.header("Content-Type").orEmpty().lowercase(Locale.ROOT)
        if (!response.isSuccessful || !type.startsWith("image/")) return null
        val source = response.body?.source() ?: return null
        if (source.request(LARGEST_BYTES + 1)) return null
        return source.buffer.readByteArray()
    }

    internal fun decode(bytes: ByteArray, widestPixels: Int): ImageBitmap? = runCatching {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        val (width, height) = bounds.outWidth to bounds.outHeight
        if (ReaderLook.leadAspect(width, height) == null || !fits(bytes, bounds)) return@runCatching null
        val widest = widestPixels.coerceAtLeast(1)
        val options = BitmapFactory.Options().apply { inSampleSize = sampleSize(width, widest) }
        val shown = shownPart(width, height)
        if (shown.height() == height) return@runCatching BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
        val part = runCatching { region(bytes, shown, options) }.getOrNull()
        if (part != null) return@runCatching part.asImageBitmap()
        while (pixels(width, height, options.inSampleSize) > mostShownPixels(widest)) options.inSampleSize *= 2
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
    }.getOrNull()

    private fun region(bytes: ByteArray, shown: Rect, options: BitmapFactory.Options): Bitmap? {
        @Suppress("DEPRECATION")
        val decoder = BitmapRegionDecoder.newInstance(bytes, 0, bytes.size, false) ?: return null
        return try {
            decoder.decodeRegion(shown, options)
        } finally {
            decoder.recycle()
        }
    }

    private fun sampleSize(width: Int, widest: Int): Int {
        var sample = 1
        while (width / (sample * 2) >= widest) sample *= 2
        return sample
    }

    private fun shownPart(width: Int, height: Int): Rect {
        val tallest = ceil(width / ReaderLook.TALLEST_LEAD.toDouble()).toInt()
        if (height <= tallest) return Rect(0, 0, width, height)
        val top = (height - tallest) / 2
        return Rect(0, top, width, top + tallest)
    }

    internal fun fits(bytes: ByteArray, bounds: BitmapFactory.Options): Boolean {
        val bytesPerPixel = if (bounds.outConfig == Bitmap.Config.RGBA_F16) 8 else 4
        return isReadInPieces(bytes, bounds.outMimeType) || pixels(bounds.outWidth, bounds.outHeight) <= MOST_DECODED_BYTES / bytesPerPixel
    }

    private fun isReadInPieces(bytes: ByteArray, type: String?): Boolean = when (type) {
        "image/png" -> bytes.getOrNull(PNG_INTERLACE_AT)?.toInt() == 0
        "image/jpeg" -> !isProgressive(bytes)
        "image/webp" -> bytes.getOrNull(WEBP_KIND_AT)?.toInt() == ' '.code
        else -> false
    }

    private fun isProgressive(jpeg: ByteArray): Boolean {
        var at = 2
        while (at + 3 < jpeg.size && jpeg[at] == 0xFF.toByte()) {
            val marker = jpeg[at + 1].toInt() and 0xFF
            if (marker == 0xFF) {
                at += 1
                continue
            }
            if (marker in 0xC0..0xCF && marker !in JPEG_TABLES) return marker and 3 == 2
            at += 2 + ((jpeg[at + 2].toInt() and 0xFF) shl 8 or (jpeg[at + 3].toInt() and 0xFF))
        }
        return true
    }

    private fun mostShownPixels(widest: Int): Long = 4L * widest * ceil(widest / ReaderLook.TALLEST_LEAD.toDouble()).toLong()

    private fun pixels(width: Int, height: Int, sample: Int = 1): Long = (width / sample).toLong() * (height / sample)
}
