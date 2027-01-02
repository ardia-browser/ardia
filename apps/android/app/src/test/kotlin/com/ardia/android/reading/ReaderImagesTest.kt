package com.ardia.android.reading

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ReaderImagesTest {
    @Test
    fun tallLeadImageSamplesDownWithinPixelBudget() {
        val sample = ReaderImages.sampleSize(1000, 40_000, 1080)
        assertTrue(sample > 1)
        assertEquals(0, sample and (sample - 1))
        assertTrue(ReaderImages.decodedPixels(1000, 40_000, sample) <= ReaderImages.MAX_DECODED_PIXELS)
    }

    @Test
    fun wideLeadImageSamplesDownCleanly() {
        val sample = ReaderImages.sampleSize(40_000, 1000, 1080)
        assertTrue(sample > 1)
        assertEquals(0, sample and (sample - 1))
        assertTrue(ReaderImages.decodedPixels(40_000, 1000, sample) <= ReaderImages.MAX_DECODED_PIXELS)
    }

    @Test
    fun normalLeadImagesStayAtFullResolution() {
        assertEquals(1, ReaderImages.sampleSize(1200, 800, 1080))
        assertEquals(1, ReaderImages.sampleSize(1600, 900, 1080))
        assertEquals(1, ReaderImages.sampleSize(1080, 1080, 1080))
    }

    @Test
    fun largePhotoSamplesDownByTwo() {
        assertEquals(2, ReaderImages.sampleSize(3000, 2000, 1080))
        assertTrue(ReaderImages.decodedPixels(3000, 2000, 2) <= ReaderImages.MAX_DECODED_PIXELS)
    }

    @Test
    fun handlesEdgeCasesAndOverflowSafely() {
        assertEquals(1, ReaderImages.sampleSize(0, 1000, 1080))
        assertEquals(1, ReaderImages.sampleSize(1000, -5, 1080))
        assertTrue(ReaderImages.sampleSize(2000, 2000, 0) > 1)
        assertTrue(ReaderImages.sampleSize(2000, 2000, -100) > 1)

        val maxSample = ReaderImages.sampleSize(Int.MAX_VALUE, Int.MAX_VALUE, 1080)
        assertTrue(maxSample > 1)
        assertEquals(0, maxSample and (maxSample - 1))
        assertTrue(ReaderImages.decodedPixels(Int.MAX_VALUE, Int.MAX_VALUE, maxSample) <= ReaderImages.MAX_DECODED_PIXELS)

        assertFalse(ReaderImages.canDecode(0, 1000))
        assertFalse(ReaderImages.canDecode(-1, 1000))
        assertFalse(ReaderImages.canDecode(1, 400))
        assertFalse(ReaderImages.canDecode(100_000, 1000))
        assertFalse(ReaderImages.canDecode(1000, 100_000))
        assertTrue(ReaderImages.canDecode(1000, 40_000))
        assertTrue(ReaderImages.canDecode(1200, 800))
    }
}
