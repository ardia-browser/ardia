package com.ardia.android.media

import com.ardia.android.browse.Surface
import com.ardia.browser.PageMediaSessionItem

object FloatRules {
    fun pageId(surface: Surface, selectedId: String?): String? = if (surface == Surface.Browsing) selectedId else null

    fun departure(previousBrowsing: String?, current: String?): String? =
        if (current != null && previousBrowsing != null && previousBrowsing != current) previousBrowsing else null

    fun allowsAutomaticVideo(media: PageMediaSessionItem?, miniPlayer: Boolean, automatic: Boolean): Boolean =
        miniPlayer && automatic && media?.hasVideo == true

    fun admits(ownerIsPrivate: Boolean, everySpace: Boolean, spaceHeld: Boolean): Boolean =
        ownerIsPrivate || everySpace || spaceHeld

    fun shouldFloat(
        previousId: String?,
        currentId: String?,
        media: PageMediaSessionItem?,
        miniPlayer: Boolean,
        automatic: Boolean,
        previousIsPrivate: Boolean,
        viewingPrivate: Boolean,
        dismissed: Boolean,
        admits: Boolean,
    ): Boolean =
        previousId != null &&
            currentId != null &&
            previousId != currentId &&
            media?.playing == true &&
            allowsAutomaticVideo(media, miniPlayer, automatic) &&
            previousIsPrivate == viewingPrivate &&
            !dismissed &&
            admits

    fun stillFloats(
        floatingId: String?,
        currentId: String?,
        media: PageMediaSessionItem?,
        miniPlayer: Boolean,
        automatic: Boolean,
        floatingIsPrivate: Boolean,
        viewingPrivate: Boolean,
        dismissed: Boolean,
        admits: Boolean,
        fullscreen: Boolean,
    ): Boolean =
        floatingId != null &&
            floatingId != currentId &&
            media?.hasVideo == true &&
            allowsAutomaticVideo(media, miniPlayer, automatic) &&
            floatingIsPrivate == viewingPrivate &&
            !dismissed &&
            admits &&
            !fullscreen
}
