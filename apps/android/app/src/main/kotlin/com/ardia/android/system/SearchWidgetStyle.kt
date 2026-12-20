package com.ardia.android.system

import android.content.Context
import android.content.SharedPreferences
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import com.ardia.android.R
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

data class SearchWidgetStyle(
    val icon: SearchWidgetIcon = SearchWidgetIcon.Monochrome,
    val iconStyle: SearchWidgetIconStyle = SearchWidgetIconStyle.Minimal,
    val theme: SearchWidgetTheme = SearchWidgetTheme.System,
    val customColor: Int = DEFAULT_CUSTOM_COLOR,
    val transparency: Int = 0,
) {
    val normalized: SearchWidgetStyle
        get() = copy(customColor = customColor or OPAQUE, transparency = transparency.coerceIn(0, 100))

    fun toJson(): String = JSONObject()
        .put("icon", icon.key)
        .put("iconStyle", iconStyle.key)
        .put("theme", theme.key)
        .put("color", customColor or OPAQUE)
        .put("transparency", transparency.coerceIn(0, 100))
        .toString()

    companion object {
        const val DEFAULT_CUSTOM_COLOR = 0xFF3B82F6.toInt()
        const val OPAQUE = 0xFF000000.toInt()

        fun fromJson(text: String?): SearchWidgetStyle = runCatching {
            val json = JSONObject(text ?: return@runCatching SearchWidgetStyle())
            SearchWidgetStyle(
                icon = SearchWidgetIcon.fromKey(json.optString("icon")),
                iconStyle = SearchWidgetIconStyle.fromKey(json.optString("iconStyle")),
                theme = SearchWidgetTheme.fromKey(json.optString("theme")),
                customColor = json.optInt("color", DEFAULT_CUSTOM_COLOR) or OPAQUE,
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

    fun update(context: Context, appWidgetId: Int, change: (SearchWidgetStyle) -> SearchWidgetStyle): Boolean =
        update(preferences(context), appWidgetId, change)

    @Synchronized
    internal fun update(prefs: SharedPreferences, appWidgetId: Int, change: (SearchWidgetStyle) -> SearchWidgetStyle): Boolean {
        val key = key(appWidgetId)
        val latest = SearchWidgetStyle.fromJson(prefs.getString(key, null))
        val next = change(latest).normalized
        if (next == latest) return false
        prefs.edit().putString(key, next.toJson()).apply()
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
        preferences(context).edit().remove(key(appWidgetId)).commit()
    }
}
