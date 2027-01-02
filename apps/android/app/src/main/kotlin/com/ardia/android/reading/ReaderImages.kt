package com.ardia.android.reading

import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import com.ardia.research.ResearchFetch
import java.util.Locale
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.Request
import okhttp3.Response

object ReaderImages {
    private const val TIMEOUT_MS = 10_000L
    private const val LARGEST_BYTES = 8L * 1024 * 1024
    internal const val MAX_DECODED_PIXELS = 4_000_000L
    internal const val MAX_SOURCE_SIDE = 65_536
    private const val MAX_SAMPLE_SIZE = 1L shl 30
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

    internal fun canDecode(width: Int, height: Int): Boolean =
        ReaderLook.leadAspect(width, height) != null && width <= MAX_SOURCE_SIDE && height <= MAX_SOURCE_SIDE

    internal fun decodedPixels(width: Int, height: Int, sample: Int): Long {
        if (width <= 0 || height <= 0 || sample <= 0) return 0L
        return decodedPixels(width, height, sample.toLong())
    }

    private fun decodedPixels(width: Int, height: Int, sample: Long): Long {
        val sampledWidth = (width.toLong() + sample - 1L) / sample
        val sampledHeight = (height.toLong() + sample - 1L) / sample
        return sampledWidth * sampledHeight
    }

    internal fun sampleSize(width: Int, height: Int, widestPixels: Int): Int {
        if (width <= 0 || height <= 0) return 1
        val targetWidth = widestPixels.coerceAtLeast(1).toLong()
        val targetHeight = (targetWidth * 4L + 2L) / 3L
        var sample = 1L
        while (sample < MAX_SAMPLE_SIZE) {
            val next = sample * 2L
            val fitsDisplay = width.toLong() / next >= targetWidth || height.toLong() / next >= targetHeight
            val overBudget = decodedPixels(width, height, sample) > MAX_DECODED_PIXELS
            if (!fitsDisplay && !overBudget) break
            sample = next
        }
        return sample.toInt()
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

    private fun decode(bytes: ByteArray, widestPixels: Int): ImageBitmap? = runCatching {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (!canDecode(bounds.outWidth, bounds.outHeight)) return@runCatching null
        val sample = sampleSize(bounds.outWidth, bounds.outHeight, widestPixels)
        if (decodedPixels(bounds.outWidth, bounds.outHeight, sample) > MAX_DECODED_PIXELS) return@runCatching null
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })?.asImageBitmap()
    }.getOrNull()
}
