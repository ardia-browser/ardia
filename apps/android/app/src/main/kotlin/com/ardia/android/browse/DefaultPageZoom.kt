package com.ardia.android.browse

import com.ardia.android.core.CoreStore
import com.ardia.browser.PageZoom
import com.ardia.mobile.SettingKey

object DefaultPageZoom {
    val choices: List<Pair<String, String>> = PageZoom.levels.map { PageZoom.percent(it).toString() }.map { it to "$it%" }

    fun of(stored: String?): Double = stored?.toIntOrNull()?.let { PageZoom.clamp(it / 100.0) } ?: PageZoom.STANDARD

    fun of(store: CoreStore): Double = of(store.text(SettingKey.DEFAULT_PAGE_ZOOM))
}
