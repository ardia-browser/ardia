package com.ardia.android.system

import android.content.Context
import android.content.SharedPreferences
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import com.ardia.android.R
import java.util.UUID
import java.util.WeakHashMap
import kotlin.math.abs
import kotlin.math.roundToInt
import org.json.JSONObject

enum class SearchWidgetIconStyle(val key: String, @param:StringRes val label: Int) {
    Minimal("minimal", R.string.widget_icon_minimal),
    Paint("paint", R.string.widget_icon_paint),
    ;

    companion object {
        fun fromKey(key: String?): SearchWidgetIconStyle = entries.firstOrNull { it.key == key } ?: Minimal
    }
}

enum class SearchWidgetIcon(
    val key: String,
    @param:StringRes val label: Int,
    @param:DrawableRes private val minimalGlyph: Int,
    @param:DrawableRes private val paintGlyph: Int,
) {
    Monochrome(
        "monochrome",
        R.string.widget_icon_monochrome,
        R.drawable.ic_launcher_minimal_monochrome,
        R.drawable.ic_launcher_minimal_monochrome,
    ),
    Default(
        "default",
        R.string.widget_icon_default,
        R.drawable.ic_launcher_foreground,
        R.drawable.ic_launcher_default_flat_foreground,
    ),
    Midnight(
        "midnight",
        R.string.widget_icon_midnight,
        R.drawable.ic_launcher_midnight_foreground,
        R.drawable.ic_launcher_midnight_flat_foreground,
    ),
    Daylight(
        "daylight",
        R.string.widget_icon_daylight,
        R.drawable.ic_launcher_daylight_foreground,
        R.drawable.ic_launcher_daylight_flat_foreground,
    ),
    Plum(
        "plum",
        R.string.widget_icon_plum,
        R.drawable.ic_launcher_plum_foreground,
        R.drawable.ic_launcher_plum_flat_foreground,
    ),
    Ocean(
        "ocean",
        R.string.widget_icon_ocean,
        R.drawable.ic_launcher_ocean_foreground,
        R.drawable.ic_launcher_ocean_flat_foreground,
    ),
    Mono(
        "mono",
        R.string.widget_icon_mono,
        R.drawable.ic_launcher_mono_foreground,
        R.drawable.ic_launcher_mono_flat_foreground,
    ),
    Noir(
        "noir",
        R.string.widget_icon_noir,
        R.drawable.ic_launcher_noir_foreground,
        R.drawable.ic_launcher_noir_flat_foreground,
    ),
    ;

    fun glyph(style: SearchWidgetIconStyle): Int = if (style == SearchWidgetIconStyle.Minimal) minimalGlyph else paintGlyph

    companion object {
        fun fromKey(key: String?): SearchWidgetIcon = entries.firstOrNull { it.key == key } ?: Default
    }
}

enum class SearchWidgetTheme(val key: String, @param:StringRes val label: Int) {
    System("system", R.string.widget_theme_system),
    Light("light", R.string.widget_theme_light),
    Dark("dark", R.string.widget_theme_dark),
    Custom("custom", R.string.widget_theme_custom),
    ;

    companion object {
        fun fromKey(key: String?): SearchWidgetTheme = entries.firstOrNull { it.key == key } ?: System
    }
}

internal const val CUSTOM_SATURATION = 0.85f

data class WidgetHsl(val hue: Float, val lightness: Float)

private fun rgbToHsl(color: Int): WidgetHsl {
    val r = ((color shr 16) and 0xFF) / 255f
    val g = ((color shr 8) and 0xFF) / 255f
    val b = (color and 0xFF) / 255f
    val max = maxOf(r, g, b)
    val min = minOf(r, g, b)
    val delta = max - min
    val lightness = (max + min) / 2f
    val hue = when {
        delta == 0f -> 0f
        max == r -> 60f * (((g - b) / delta) % 6f)
        max == g -> 60f * (((b - r) / delta) + 2f)
        else -> 60f * (((r - g) / delta) + 4f)
    }
    return WidgetHsl(if (hue < 0f) hue + 360f else hue, lightness)
}

private fun hslToColor(hue: Float, saturation: Float, lightness: Float): Int {
    val h = ((hue % 360f) + 360f) % 360f
    val c = (1f - abs(2f * lightness - 1f)) * saturation
    val x = c * (1f - abs((h / 60f) % 2f - 1f))
    val m = lightness - c / 2f
    val (r1, g1, b1) = when {
        h < 60f -> Triple(c, x, 0f)
        h < 120f -> Triple(x, c, 0f)
        h < 180f -> Triple(0f, c, x)
        h < 240f -> Triple(0f, x, c)
        h < 300f -> Triple(x, 0f, c)
        else -> Triple(c, 0f, x)
    }
    val r = ((r1 + m) * 255f).roundToInt().coerceIn(0, 255)
    val g = ((g1 + m) * 255f).roundToInt().coerceIn(0, 255)
    val b = ((b1 + m) * 255f).roundToInt().coerceIn(0, 255)
    return SearchWidgetStyle.OPAQUE or (r shl 16) or (g shl 8) or b
}

data class SearchWidgetStyle(
    val icon: SearchWidgetIcon = SearchWidgetIcon.Monochrome,
    val iconStyle: SearchWidgetIconStyle = SearchWidgetIconStyle.Minimal,
    val theme: SearchWidgetTheme = SearchWidgetTheme.System,
    val customColor: Int = DEFAULT_CUSTOM_COLOR,
    val transparency: Int = 0,
    val sliders: WidgetHsl = rgbToHsl(customColor),
) {
    fun withSliders(hue: Float = sliders.hue, lightness: Float = sliders.lightness): SearchWidgetStyle =
        copy(customColor = hslToColor(hue, CUSTOM_SATURATION, lightness), sliders = WidgetHsl(hue, lightness))

    val normalized: SearchWidgetStyle
        get() = copy(customColor = customColor or OPAQUE, transparency = transparency.coerceIn(0, 100))

    fun toJson(): String = JSONObject()
        .put("icon", icon.key)
        .put("iconStyle", iconStyle.key)
        .put("theme", theme.key)
        .put("color", customColor or OPAQUE)
        .put("hue", sliders.hue.toDouble())
        .put("lightness", sliders.lightness.toDouble())
        .put("transparency", transparency.coerceIn(0, 100))
        .toString()

    companion object {
        const val DEFAULT_CUSTOM_COLOR = 0xFF3B82F6.toInt()
        const val OPAQUE = 0xFF000000.toInt()

        fun fromJson(text: String?): SearchWidgetStyle = runCatching {
            val json = JSONObject(text ?: return@runCatching SearchWidgetStyle())
            val color = json.optInt("color", DEFAULT_CUSTOM_COLOR) or OPAQUE
            val fallback = rgbToHsl(color)
            SearchWidgetStyle(
                icon = SearchWidgetIcon.fromKey(json.optString("icon")),
                iconStyle = SearchWidgetIconStyle.fromKey(json.optString("iconStyle")),
                theme = SearchWidgetTheme.fromKey(json.optString("theme")),
                customColor = color,
                sliders = WidgetHsl(
                    json.optDouble("hue").toFloat().takeIf { it in 0f..360f } ?: fallback.hue,
                    json.optDouble("lightness").toFloat().takeIf { it in 0f..1f } ?: fallback.lightness,
                ),
                transparency = json.optInt("transparency", 0).coerceIn(0, 100),
            )
        }.getOrDefault(SearchWidgetStyle())
    }
}

object SearchWidgetStyleStore {
    private const val PREFERENCES = "ardia-search-widget"

    private fun preferences(context: Context): SharedPreferences =
        (context.applicationContext ?: context).getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)

    private fun key(appWidgetId: Int): String = "widget_$appWidgetId"

    fun contains(context: Context, appWidgetId: Int): Boolean =
        preferences(context).contains(key(appWidgetId))

    fun read(context: Context, appWidgetId: Int): SearchWidgetStyle =
        SearchWidgetStyle.fromJson(preferences(context).getString(key(appWidgetId), null))

    private const val PENDING = "pending_"

    private const val FALLBACK = "fallback_"
    private const val NORMAL = "normal_"
    private val uncommitted = WeakHashMap<SharedPreferences, MutableSet<Int>>()

    fun recover(context: Context) {
        for (id in recoveryIds(preferences(context))) SearchWidgetRetry.enqueue(context, id)
    }

    internal fun recoveryIds(prefs: SharedPreferences): Set<Int> =
        prefs.all.keys.mapNotNullTo(mutableSetOf()) { key ->
            when {
                key.startsWith(PENDING) -> key.removePrefix(PENDING).toIntOrNull()
                key.startsWith(FALLBACK) -> key.removePrefix(FALLBACK).toIntOrNull()
                else -> null
            }
        }

    fun recordFallback(context: Context, id: Int, token: String) =
        recordFallback(preferences(context), id, token) { ArdiaWidgets.isSearchWidget(context, id) }

    @Synchronized
    internal fun recordFallback(prefs: SharedPreferences, id: Int, token: String, isBound: () -> Boolean): Boolean =
        isBound() && prefs.edit().putString(FALLBACK + id, token).remove(NORMAL + id).commit()

    fun submitFallback(context: Context, id: Int, token: String): Boolean =
        submitFallback(preferences(context), id, token) { ArdiaWidgets.publishInitialSearch(context, id) }

    @Synchronized
    internal fun submitFallback(prefs: SharedPreferences, id: Int, token: String, publish: () -> Boolean): Boolean {
        val active = prefs.getString(FALLBACK + id, null)
        if (active != null && active != token) return false
        if (prefs.getString(NORMAL + id, null) == token) return true
        return active == token && publish()
    }

    @Synchronized
    fun update(context: Context, appWidgetId: Int, change: (SearchWidgetStyle) -> SearchWidgetStyle): SearchWidgetSaveResult {
        val prefs = preferences(context)
        val result = update(prefs, appWidgetId, { ArdiaWidgets.isSearchWidget(context, appWidgetId) }, change)
        if (result == SearchWidgetSaveResult.Saved) SearchWidgetRetry.enqueue(context, appWidgetId, replace = true)
        return result
    }

    @Synchronized
    fun ensureSaved(context: Context, appWidgetId: Int): Boolean {
        val prefs = preferences(context)
        return ensureSaved(prefs, appWidgetId) { ArdiaWidgets.isSearchWidget(context, appWidgetId) }
    }

    @Synchronized
    internal fun ensureSaved(prefs: SharedPreferences, appWidgetId: Int, isBound: () -> Boolean): Boolean {
        if (uncommitted[prefs]?.contains(appWidgetId) != true) return true
        return update(prefs, appWidgetId, isBound) { it } != SearchWidgetSaveResult.Failed
    }

    @Synchronized
    internal fun update(
        prefs: SharedPreferences,
        appWidgetId: Int,
        isBound: () -> Boolean,
        change: (SearchWidgetStyle) -> SearchWidgetStyle,
    ): SearchWidgetSaveResult {
        if (!isBound()) return SearchWidgetSaveResult.Unchanged
        val key = key(appWidgetId)
        val latest = SearchWidgetStyle.fromJson(prefs.getString(key, null))
        val next = change(latest).normalized
        val retryNeeded = uncommitted[prefs]?.contains(appWidgetId) == true
        if (next == latest && !retryNeeded) return SearchWidgetSaveResult.Unchanged
        val committed = prefs.edit()
            .putString(key, next.toJson())
            .putString(PENDING + appWidgetId, UUID.randomUUID().toString())
            .commit()
        if (committed) {
            uncommitted[prefs]?.remove(appWidgetId)
            return SearchWidgetSaveResult.Saved
        }
        uncommitted.getOrPut(prefs) { mutableSetOf() }.add(appWidgetId)
        return SearchWidgetSaveResult.Failed
    }

    internal data class Snapshot(val style: SearchWidgetStyle, val version: String?, val fallback: String?)

    internal fun snapshot(context: Context, id: Int) = snapshot(preferences(context), id)

    @Synchronized
    internal fun snapshot(prefs: SharedPreferences, id: Int): Snapshot {
        val values = prefs.all
        return Snapshot(
            SearchWidgetStyle.fromJson(values[key(id)] as? String),
            values[PENDING + id]?.toString(),
            values[FALLBACK + id] as? String,
        )
    }

    internal fun submit(context: Context, id: Int, snapshot: Snapshot, publish: () -> Unit): Boolean =
        submit(preferences(context), id, snapshot, publish)

    @Synchronized
    internal fun submit(prefs: SharedPreferences, id: Int, expected: Snapshot, publish: () -> Unit): Boolean {
        if (snapshot(prefs, id) != expected) return false
        publish()
        if (expected.version != null || expected.fallback != null) {
            val edit = prefs.edit().remove(PENDING + id).remove(FALLBACK + id)
            if (expected.fallback != null) edit.putString(NORMAL + id, expected.fallback)
            edit.apply()
        }
        return true
    }

    fun observe(context: Context, appWidgetId: Int, onChange: (SearchWidgetStyle) -> Unit): () -> Unit {
        val prefs = preferences(context)
        val listener = SharedPreferences.OnSharedPreferenceChangeListener { _, changed ->
            if (changed == key(appWidgetId)) onChange(read(context, appWidgetId))
        }
        prefs.registerOnSharedPreferenceChangeListener(listener)
        onChange(read(context, appWidgetId))
        return { prefs.unregisterOnSharedPreferenceChangeListener(listener) }
    }

    fun initialize(context: Context, appWidgetId: Int) = initialize(preferences(context), appWidgetId)

    @Synchronized
    internal fun initialize(prefs: SharedPreferences, appWidgetId: Int) {
        val key = key(appWidgetId)
        if (!prefs.contains(key)) prefs.edit().putString(key, SearchWidgetStyle().toJson()).apply()
    }

    @Synchronized
    fun remove(context: Context, appWidgetId: Int) {
        val prefs = preferences(context)
        uncommitted[prefs]?.remove(appWidgetId)
        prefs.edit().remove(key(appWidgetId)).remove(PENDING + appWidgetId).remove(FALLBACK + appWidgetId).remove(NORMAL + appWidgetId).commit()
    }
}

enum class SearchWidgetSaveResult { Unchanged, Saved, Failed }
