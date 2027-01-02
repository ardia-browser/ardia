package com.ardia.android.reading

import android.app.Application
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import androidx.compose.ui.graphics.asAndroidBitmap
import java.io.ByteArrayOutputStream
import java.io.DataOutputStream
import java.util.zip.CRC32
import java.util.zip.DeflaterOutputStream
import kotlin.math.abs
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ReaderImagesTest {
    private val ink = Color.rgb(234, 51, 35)

    private fun drawn(width: Int, height: Int): Bitmap {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = ink }
        for (row in 0..height / width) Canvas(bitmap).drawCircle(width / 2f, width * (row + 0.5f), width * (row % 5 + 1) / 12f, paint)
        return bitmap
    }

    private fun Bitmap.encoded(format: Bitmap.CompressFormat = Bitmap.CompressFormat.PNG): ByteArray =
        ByteArrayOutputStream().also { compress(format, 100, it) }.toByteArray()

    private fun Bitmap.pixels(top: Int = 0, rows: Int = height): IntArray = IntArray(width * rows).also { getPixels(it, 0, width, 0, top, width, rows) }

    private fun decoded(bytes: ByteArray, widest: Int): Bitmap = ReaderImages.decode(bytes, widest)!!.asAndroidBitmap()

    private fun grayPng(width: Int, height: Int): ByteArray {
        val file = ByteArrayOutputStream()
        val out = DataOutputStream(file)
        fun chunk(type: String, body: ByteArray) {
            val named = type.toByteArray() + body
            out.writeInt(body.size)
            out.write(named)
            out.writeInt(CRC32().apply { update(named) }.value.toInt())
        }
        out.write(byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A))
        chunk("IHDR", ByteArrayOutputStream().also { DataOutputStream(it).run { writeInt(width); writeInt(height); write(byteArrayOf(8, 0, 0, 0, 0)) } }.toByteArray())
        chunk("IDAT", ByteArrayOutputStream().also { body -> DeflaterOutputStream(body).use { deflated -> repeat(height) { deflated.write(ByteArray(width + 1)) } } }.toByteArray())
        chunk("IEND", ByteArray(0))
        return file.toByteArray()
    }

    private fun gif(width: Int, height: Int): ByteArray {
        val file = ByteArrayOutputStream()
        fun sides() = listOf(width, height).forEach { file.write(it and 0xFF); file.write(it shr 8) }
        file.write("GIF89a".toByteArray())
        sides()
        file.write(byteArrayOf(0xF6.toByte(), 0, 0) + ByteArray(128 * 3) { 90 })
        file.write(byteArrayOf(0x2C, 0, 0, 0, 0))
        sides()
        file.write(byteArrayOf(0, 7))
        var left = width * height
        while (left > 0) {
            val run = minOf(left, 120)
            file.write(run + 1)
            file.write(0x80)
            file.write(ByteArray(run))
            left -= run
        }
        file.write(byteArrayOf(1, 0x81.toByte(), 0, 0x3B))
        return file.toByteArray()
    }

    @Test
    fun aTallPictureThatCannotBeReadInPartIsSampledToWhatTheScreenShows() {
        val shown = decoded(gif(300, 12_000), 320)
        assertEquals(75 to 3000, shown.width to shown.height)
        assertEquals(Color.rgb(90, 90, 90), shown.getPixel(37, 1500))
    }

    @Test
    fun aTallLeadImageDecodesOnlyThePartItShowsAtFullWidth() {
        val source = drawn(300, 4000)
        val shown = decoded(source.encoded(), 320)
        assertEquals(300 to 400, shown.width to shown.height)
        assertArrayEquals(source.pixels(top = 1800, rows = 400), shown.pixels())
    }

    @Test
    fun aHugeTallLeadImageStaysSmallInMemory() {
        val shown = decoded(grayPng(1000, 40_000), 1080)
        assertEquals(1000 to 1334, shown.width to shown.height)
        assertTrue("${shown.allocationByteCount} bytes", shown.allocationByteCount <= 6_000_000)
    }

    @Test
    fun aTallLeadImageWiderThanTheScreenIsSampledByItsWidthOnly() {
        val shown = decoded(grayPng(2400, 20_000), 1080)
        assertEquals(1200 to 1600, shown.width to shown.height)
    }

    @Test
    fun aLeadImageShownWholeKeepsItsPixels() {
        for ((width, height) in listOf(1200 to 800, 1080 to 1080, 900 to 1200, 400 to 10)) {
            val source = drawn(width, height)
            val shown = decoded(source.encoded(), 1080)
            assertEquals(width to height, shown.width to shown.height)
            assertArrayEquals(source.pixels(), shown.pixels())
        }
    }

    @Test
    fun aTransparentTallLeadImageKeepsCleanEdges() {
        val soft = decoded(drawn(1200, 9000).encoded(), 320).pixels().filter { Color.alpha(it) in 16..254 }
        assertTrue("no soft edge to check", soft.isNotEmpty())
        for (pixel in soft) {
            val steps = listOf(Color.red(pixel) - 234, Color.green(pixel) - 51, Color.blue(pixel) - 35).maxOf { abs(it) } * Color.alpha(pixel) / 255f
            assertTrue("a dark fringe crept in: ${Integer.toHexString(pixel)}", steps <= 2)
        }
    }

    private fun fits(type: String, width: Int, height: Int, config: Bitmap.Config = Bitmap.Config.ARGB_8888, file: ByteArray = ByteArray(64)): Boolean =
        ReaderImages.fits(file, BitmapFactory.Options().apply { outMimeType = type; outWidth = width; outHeight = height; outConfig = config })

    private fun jpeg(frame: Int): ByteArray =
        intArrayOf(0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0, 0, 0xFF, 0xC4, 0, 3, 0, 0xFF, 0xFF, frame, 0, 17, 8, 0, 0).map(Int::toByte).toByteArray()

    @Test
    fun theMemoryLimitFollowsHowAFormatIsRead() {
        val interlaced = ByteArray(64).also { it[28] = 1 }
        assertTrue(fits("image/png", 20_000, 20_000))
        assertTrue(!fits("image/png", 8000, 8000, file = interlaced))
        assertTrue(fits("image/jpeg", 20_000, 20_000, file = jpeg(0xC0)))
        assertTrue(!fits("image/jpeg", 8000, 8000, file = jpeg(0xC2)))
        assertTrue(!fits("image/jpeg", 8000, 8000, file = ByteArray(0)))
        val webp = { kind: String -> "RIFF0000WEBP$kind".toByteArray() }
        assertTrue(fits("image/webp", 8000, 8000, file = webp("VP8 ")))
        for (kind in listOf("VP8L", "VP8X")) assertTrue(kind, !fits("image/webp", 8000, 8000, file = webp(kind)))
        for (type in listOf("image/gif", "image/webp", "image/heif", "image/avif")) {
            assertTrue(type, fits(type, 6000, 4000))
            assertTrue(type, !fits(type, 8000, 8000))
            assertTrue(type, !fits(type, Int.MAX_VALUE, Int.MAX_VALUE))
        }
        assertTrue(!fits("image/webp", 6000, 5000, Bitmap.Config.RGBA_F16))
    }

    @Test
    fun aRealLosslessWebpKeepsTheMemoryLimit() {
        val bytes = drawn(64, 64).encoded(Bitmap.CompressFormat.WEBP_LOSSLESS)
        assertNotNull(ReaderImages.decode(bytes, 64))
        assertTrue(fits("image/webp", 6000, 4000, file = bytes))
        assertTrue(!fits("image/webp", 8000, 8000, file = bytes))
    }

    @Test
    fun aRealJpegIsReadInPieces() {
        val bytes = drawn(64, 64).encoded(Bitmap.CompressFormat.JPEG)
        assertNotNull(ReaderImages.decode(bytes, 64))
        assertTrue(fits("image/jpeg", 20_000, 20_000, file = bytes))
    }
}
