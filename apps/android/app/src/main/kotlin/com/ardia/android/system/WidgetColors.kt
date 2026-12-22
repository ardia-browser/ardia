package com.ardia.android.system

import android.content.Context
import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.Color
import com.ardia.design.ColorMath
import com.ardia.android.theme.ThemeChoice
import com.ardia.android.theme.schemeFor
import com.ardia.design.ProfileLook
import com.ardia.design.WidgetPalette

data class WidgetColors(
    val backdrop: List<Color>,
    val panelTop: Color,
    val panelBottom: Color,
    val panelDiagonal: Boolean,
    val ink: Color,
    val capsule: Color,
    val label: Color,
    val secondaryLabel: Color,
    val accent: Color,
    val monogramFill: Color,
) {
    data class DayNight(val day: WidgetColors, val night: WidgetColors) {
        fun resolve(dark: Boolean): WidgetColors = if (dark) night else day
    }

    enum class Resolver { Launcher, App }

    companion object {
        internal val systemTheme = ThemeChoice(color = null, wallpaperColors = true, scheme = "system")
        const val CAPSULE_SHARE = 0.08f
        const val LIGHT_SOFTENING = 0.72f
        const val DARK_SOFTENING = 0.55f
        const val LAUNCHER_RESOLVES_FROM_SDK = 31
        val INK_ON_LIGHT = WidgetPalette.inkOnLight

        fun resolver(sdkInt: Int): Resolver = if (sdkInt >= LAUNCHER_RESOLVES_FROM_SDK) Resolver.Launcher else Resolver.App

        fun usesSystemInk(style: SearchWidgetStyle, sdkInt: Int): Boolean =
            style.theme == SearchWidgetTheme.System && sdkInt >= LAUNCHER_RESOLVES_FROM_SDK

        fun usesSystemCapsule(style: SearchWidgetStyle, sdkInt: Int): Boolean =
            usesSystemInk(style, sdkInt) && style.transparency.coerceIn(0, 100) == 0

        fun dayNight(look: ProfileLook, themed: Boolean, softened: Boolean = false): DayNight =
            DayNight(of(look, dark = false, themed = themed, softened = softened), of(look, dark = true, themed = themed, softened = softened))

        fun search(context: Context, look: ProfileLook, style: SearchWidgetStyle): DayNight {
            val base = when (style.theme) {
                SearchWidgetTheme.System -> DayNight(
                    fromScheme(schemeFor(context, systemTheme, dark = false)),
                    fromScheme(schemeFor(context, systemTheme, dark = true)),
                )
                SearchWidgetTheme.Light -> of(look, dark = false, themed = true).let { DayNight(it, it) }
                SearchWidgetTheme.Dark -> of(look, dark = true, themed = true).let { DayNight(it, it) }
                SearchWidgetTheme.Custom -> custom(style.customColor)
            }
            return base.withCapsuleAlpha(1f - style.transparency.coerceIn(0, 100) / 100f)
        }

        private fun fromScheme(scheme: ColorScheme): WidgetColors = WidgetColors(
            backdrop = listOf(scheme.surfaceContainer, scheme.surfaceContainerLow),
            panelTop = scheme.surfaceContainerHigh,
            panelBottom = scheme.surfaceContainer,
            panelDiagonal = false,
            ink = scheme.onSurface,
            capsule = scheme.secondaryContainer,
            label = scheme.onSurface,
            secondaryLabel = scheme.onSurfaceVariant,
            accent = scheme.primary,
            monogramFill = scheme.surfaceContainerHighest,
        )

        internal fun custom(color: Int): DayNight {
            val capsule = Color(color or SearchWidgetStyle.OPAQUE)
            val dark = INK_ON_LIGHT.copy(alpha = 1f)
            val darkContrast = ColorMath.contrast(capsule, dark)
            val whiteContrast = ColorMath.contrast(capsule, Color.White)
            val ink = when {
                maxOf(darkContrast, whiteContrast) < 4.5 -> Color.Black
                darkContrast > whiteContrast -> dark
                else -> Color.White
            }
            val same = WidgetColors(
                backdrop = listOf(capsule),
                panelTop = capsule,
                panelBottom = capsule,
                panelDiagonal = false,
                ink = ink,
                capsule = capsule,
                label = ink,
                secondaryLabel = ink.copy(alpha = 0.72f),
                accent = ink,
                monogramFill = capsule,
            )
            return DayNight(same, same)
        }

        private fun DayNight.withCapsuleAlpha(alpha: Float): DayNight {
            val clamped = alpha.coerceIn(0f, 1f)
            return DayNight(
                day.copy(capsule = day.capsule.copy(alpha = clamped)),
                night.copy(capsule = night.capsule.copy(alpha = clamped)),
            )
        }

        fun of(look: ProfileLook, dark: Boolean, themed: Boolean, softened: Boolean = false): WidgetColors {
            val backdrop = look.backdropColors(dark, themed)
            val ink = if (look.inkIsLight(dark, themed)) Color.White else INK_ON_LIGHT
            val fallback = if (dark) Color.Black else Color.White
            val soften = { color: Color -> if (!softened) color else if (dark) blend(color, Color.Black, DARK_SOFTENING) else blend(color, Color.White, LIGHT_SOFTENING) }
            val under = backdrop.lastOrNull() ?: fallback
            return WidgetColors(
                backdrop = backdrop,
                panelTop = soften(backdrop.firstOrNull() ?: fallback),
                panelBottom = soften(under),
                panelDiagonal = look.showsTheme(dark, themed),
                ink = ink,
                capsule = blend(under, ink, CAPSULE_SHARE),
                label = if (dark) Color.White else Color.Black,
                secondaryLabel = WidgetPalette.secondaryLabel.resolve(dark),
                accent = WidgetPalette.accent.resolve(dark),
                monogramFill = WidgetPalette.monogramFill.resolve(dark),
            )
        }

        private fun blend(under: Color, over: Color, share: Float): Color = Color(
            red = under.red + (over.red - under.red) * share,
            green = under.green + (over.green - under.green) * share,
            blue = under.blue + (over.blue - under.blue) * share,
        )
    }
}
