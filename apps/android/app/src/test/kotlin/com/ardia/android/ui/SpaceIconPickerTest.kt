package com.ardia.android.ui

import com.ardia.design.ArdiaSymbols
import com.ardia.mobile.IconFace
import com.ardia.mobile.iconFace
import com.ardia.mobile.spaceIconChoices
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Test

class SpaceIconPickerTest {
    @Test
    fun aSaveFinishesOnceWhetherOrNotTheSheetIsStillOpen() {
        for (dismiss in listOf(false, true)) {
            for (saved in listOf(false, true)) {
                val picker = SpaceIconPickerState()
                val notices = mutableListOf<String>()
                lateinit var finish: (Boolean) -> Unit
                picker.open = true
                picker.pick({ notices.add(it) }) { finish = it }
                if (dismiss) picker.dismiss()
                assertEquals(true, picker.saving)
                picker.pick({ notices.add(it) }) { error("started a second save") }
                finish(saved)
                assertEquals(false, picker.saving)
                assertEquals(!saved && !dismiss, picker.open)
                assertEquals(!saved && !dismiss, picker.failed)
                assertEquals(if (!saved && dismiss) 1 else 0, notices.size)
            }
        }
    }

    @Test
    fun everyDesktopIconHasAUniqueKeyAndRenders() {
        val choices = spaceIconChoices("")
        assertEquals(choices.size, choices.distinctBy { it.icon }.size)
        for (choice in choices) {
            val face = iconFace(choice.icon)
            assertNotNull(choice.icon, face)
            if (face is IconFace.Symbol) assertNotNull(face.name, ArdiaSymbols.named(face.name))
        }
    }
}
