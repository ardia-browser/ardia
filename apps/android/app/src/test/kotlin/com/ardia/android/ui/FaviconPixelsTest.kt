package com.ardia.android.ui

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import com.ardia.design.FaviconPixels
import java.io.ByteArrayOutputStream
import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class FaviconPixelsTest {
    private val ink = Color.rgb(234, 51, 35)

    private fun icon(side: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
        Canvas(bitmap).drawCircle(side / 2f, side / 2f, side / 3f, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = ink })
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    @Test
    fun softEdgesKeepTheirColorWhenAnIconShrinks() {
        var checked = 0
        for (side in listOf(72, 96, 128, 180, 192, 256, 512, 1024)) for (shown in listOf(32, 64)) {
            val image = FaviconPixels.decode(icon(side), shown)!!
            assertEquals("$side to $shown", shown, image.width)
            val pixels = IntArray(image.width * image.height).also { image.getPixels(it, 0, image.width, 0, 0, image.width, image.height) }
            val soft = pixels.filter { Color.alpha(it) in 16..254 }
            checked += soft.size
            for (pixel in soft) {
                val steps = listOf(Color.red(pixel) - 234, Color.green(pixel) - 51, Color.blue(pixel) - 35).maxOf { abs(it) } * Color.alpha(pixel) / 255f
                assertTrue("$side to $shown: a dark fringe crept in: ${Integer.toHexString(pixel)}", steps <= 2)
            }
        }
        assertTrue("no soft edge to check", checked > 0)
    }
}
