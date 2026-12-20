package com.ardia.android.system

import android.appwidget.AppWidgetManager
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color as AndroidColor
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberSliderState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import com.ardia.android.ArdiaRustApp
import com.ardia.android.R
import com.ardia.android.theme.ArdiaRustTheme
import com.ardia.android.theme.MaterialType
import com.ardia.android.ui.Symbol
import com.ardia.android.theme.WidgetWallpaper
import com.ardia.design.ArdiaSymbols
import com.ardia.design.Corners
import com.ardia.design.ProfileLook
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class SearchWidgetConfigureActivity : ComponentActivity() {
    private var pendingRefresh: Job? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setResult(RESULT_CANCELED)
        val appWidgetId = intent?.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID) ?: AppWidgetManager.INVALID_APPWIDGET_ID
        val home = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME)
        val launcher = packageManager.resolveActivity(home, PackageManager.MATCH_DEFAULT_ONLY)?.activityInfo?.packageName
        val caller = callingPackage
        val canBind = caller != null && packageManager.checkPermission(
            android.Manifest.permission.BIND_APPWIDGET,
            caller,
        ) == PackageManager.PERMISSION_GRANTED
        if (!isWidgetHost(caller, launcher, canBind) || !ArdiaWidgets.isSearchWidget(this, appWidgetId)) {
            finish()
            return
        }
        val app = application as ArdiaRustApp
        val initial = SearchWidgetStyleStore.read(app, appWidgetId)
        val firstPlacement = Build.VERSION.SDK_INT < Build.VERSION_CODES.S && !SearchWidgetStyleStore.contains(app, appWidgetId)
        setContent {
            ArdiaRustTheme(WidgetColors.systemTheme) {
                var phase by rememberSaveable {
                    mutableStateOf(if (firstPlacement) WidgetPhase.Submitting else WidgetPhase.Editing)
                }
                val closeEditor = { phase = WidgetPhase.Submitting }
                BackHandler { closeEditor() }
                when (phase) {
                    WidgetPhase.Editing -> SearchWidgetCustomizeScreen(initial, closeEditor) { style ->
                        if (ArdiaWidgets.isSearchWidget(app, appWidgetId)) {
                            SearchWidgetStyleStore.write(app, appWidgetId, style)
                            pendingRefresh?.cancel()
                            pendingRefresh = app.scope.launch {
                                delay(150)
                                ArdiaWidgets.publishSearch(app, appWidgetId)
                            }
                        }
                    }
                    WidgetPhase.Submitting -> {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                            CircularProgressIndicator()
                        }
                        LaunchedEffect(appWidgetId) {
                            pendingRefresh?.cancelAndJoin()
                            val submitted = submitWidgetUpdate(
                                fallback = { firstPlacement && ArdiaWidgets.publishInitialSearch(app, appWidgetId) },
                                publish = { ArdiaWidgets.publishSearch(app, appWidgetId) },
                            )
                            when {
                                !ArdiaWidgets.isSearchWidget(app, appWidgetId) -> finish()
                                !submitted -> phase = WidgetPhase.Retry
                                else -> {
                                    if (firstPlacement) SearchWidgetStyleStore.write(app, appWidgetId, initial)
                                    setResult(RESULT_OK, Intent().putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, appWidgetId))
                                    finish()
                                }
                            }
                        }
                    }
                    WidgetPhase.Retry -> AlertDialog(
                        onDismissRequest = { finish() },
                        text = { Text(stringResource(R.string.widget_update_failed)) },
                        confirmButton = {
                            TextButton(onClick = closeEditor) { Text(stringResource(R.string.widget_retry)) }
                        },
                        dismissButton = {
                            TextButton(onClick = { finish() }) { Text(stringResource(android.R.string.cancel)) }
                        },
                    )
                }
            }
        }
    }
}

internal fun isWidgetHost(caller: String?, launcher: String?, canBind: Boolean): Boolean =
    caller != null && (caller == launcher || canBind)

private enum class WidgetPhase { Editing, Submitting, Retry }

internal suspend fun submitWidgetUpdate(
    fallback: suspend () -> Boolean = { false },
    publish: suspend () -> Boolean,
): Boolean {
    if (publish()) return true
    delay(1000)
    return publish() || fallback()
}

private const val CUSTOM_SATURATION = 0.85f

private data class Hsl(val hue: Float, val lightness: Float)

private fun rgbToHsl(color: Int): Hsl {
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
    return Hsl(if (hue < 0f) hue + 360f else hue, lightness)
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
    return AndroidColor.rgb(r, g, b) or SearchWidgetStyle.OPAQUE
}

@Composable
private fun SearchWidgetCustomizeScreen(initial: SearchWidgetStyle, onBack: () -> Unit, onSave: (SearchWidgetStyle) -> Unit) {
    var style by remember { mutableStateOf(initial) }
    var resetCount by rememberSaveable { mutableIntStateOf(0) }
    val initialHsl = remember { rgbToHsl(initial.customColor) }
    var hue by rememberSaveable { mutableStateOf(initialHsl.hue) }
    var lightness by rememberSaveable { mutableStateOf(initialHsl.lightness) }
    fun update(next: SearchWidgetStyle) {
        if (next == style) return
        style = next
        onSave(next)
    }
    fun reset() {
        val defaults = SearchWidgetStyle()
        val hsl = rgbToHsl(defaults.customColor)
        hue = hsl.hue
        lightness = hsl.lightness
        resetCount++
        update(defaults)
    }
    val context = LocalContext.current
    val dark = isSystemInDarkTheme()
    val look = remember(context) { SystemStore.shared(context).loadSnapshot().look }
    val colors = remember(context, look, style, dark) { WidgetColors.search(context, look, style).resolve(dark) }
    val scheme = MaterialTheme.colorScheme
    val backLabel = stringResource(R.string.widget_customize_back)
    Surface(color = scheme.surface, contentColor = scheme.onSurface) {
        BoxWithConstraints(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
            val previewHeight = if (maxHeight < 500.dp) 80.dp else 166.dp
            Column(Modifier.fillMaxSize()) {
                Row(
                    Modifier.fillMaxWidth().padding(vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    IconButton(onClick = onBack, modifier = Modifier.semantics { contentDescription = backLabel }) {
                        Symbol(ArdiaSymbols.arrowRight, size = 24.dp, flipped = true)
                    }
                    Text(
                        stringResource(R.string.widget_customize_title),
                        modifier = Modifier.weight(1f),
                        style = MaterialType.titleLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    TextButton(onClick = ::reset) {
                        Text(stringResource(R.string.widget_customize_reset), style = MaterialType.labelLarge)
                    }
                }
                Box(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp).height(previewHeight).clip(Corners.panel),
                    contentAlignment = Alignment.Center,
                ) {
                    WidgetWallpaper(Modifier.fillMaxSize())
                    SearchWidgetPreview(style, colors)
                }
                Column(
                    Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(vertical = 20.dp),
                    verticalArrangement = Arrangement.spacedBy(20.dp),
                ) {
                    key(resetCount) {
                        CustomizeSection(stringResource(R.string.widget_customize_icon)) {
                            IconChooser(style.icon, style.iconStyle) { icon, variant ->
                                update(style.copy(icon = icon, iconStyle = variant))
                            }
                        }
                        CustomizeSection(stringResource(R.string.widget_customize_theme)) {
                            ThemeChooser(style, look, dark) { update(style.copy(theme = it)) }
                        }
                    }
                    if (style.theme == SearchWidgetTheme.Custom) {
                        CustomColorSliders(hue, lightness) { nextHue, nextLightness ->
                            hue = nextHue
                            lightness = nextLightness
                            update(style.copy(customColor = hslToColor(hue, CUSTOM_SATURATION, lightness)))
                        }
                    }
                    TransparencyChooser(style.transparency) { update(style.copy(transparency = it)) }
                }
            }
        }
    }
}

@Composable
private fun CustomizeSection(title: String, value: String? = null, content: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
            Text(title, style = MaterialType.titleMedium, color = MaterialTheme.colorScheme.onSurface)
            if (value != null) Text(value, style = MaterialType.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        content()
    }
}

@Composable
private fun WidgetIcon(icon: SearchWidgetIcon, style: SearchWidgetIconStyle, tint: Color, size: Dp) {
    val context = LocalContext.current
    val side = with(LocalDensity.current) { size.roundToPx() }
    val bitmap by produceState<ImageBitmap?>(null, icon, style, side) {
        value = withContext(Dispatchers.IO) {
            SearchWidgetIconRenderer.glyphBitmap(context, icon, style, side).asImageBitmap()
        }
    }
    Box(Modifier.size(size), contentAlignment = Alignment.Center) {
        bitmap?.let {
            Image(
                bitmap = it,
                contentDescription = null,
                modifier = Modifier.size(size),
                colorFilter = if (icon == SearchWidgetIcon.Monochrome) ColorFilter.tint(tint) else null,
            )
        }
    }
}

@Composable
private fun SearchWidgetPreview(style: SearchWidgetStyle, colors: WidgetColors) {
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp)
            .height(48.dp)
            .clip(Corners.pill)
            .background(colors.capsule)
            .padding(start = 14.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        WidgetIcon(style.icon, style.iconStyle, colors.ink, 32.dp)
        Spacer(Modifier.width(8.dp))
        Text(
            stringResource(R.string.widget_search),
            maxLines = 1,
            style = MaterialType.bodyLarge.copy(fontWeight = FontWeight.Medium),
            color = colors.ink,
        )
        Spacer(Modifier.weight(1f))
        Box(Modifier.size(48.dp).clip(CircleShape), contentAlignment = Alignment.Center) {
            Image(
                painter = painterResource(R.drawable.ic_shortcut_voice),
                contentDescription = null,
                modifier = Modifier.size(24.dp),
                colorFilter = ColorFilter.tint(colors.ink),
            )
        }
    }
}

private val iconChoices = SearchWidgetIcon.entries.flatMap { icon ->
    if (icon == SearchWidgetIcon.Monochrome) listOf(icon to SearchWidgetIconStyle.Minimal)
    else SearchWidgetIconStyle.entries.map { icon to it }
}

@Composable
private fun IconChooser(
    selected: SearchWidgetIcon,
    variant: SearchWidgetIconStyle,
    onPick: (SearchWidgetIcon, SearchWidgetIconStyle) -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val listState = rememberLazyListState(initialFirstVisibleItemIndex = iconChoices.indexOf(selected to variant).coerceAtLeast(0))
    LazyRow(
        state = listState,
        modifier = Modifier.fillMaxWidth().selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        contentPadding = PaddingValues(horizontal = 16.dp),
    ) {
        items(iconChoices) { (icon, style) ->
            val active = selected == icon && variant == style
            val name = stringResource(icon.label)
            val label = if (icon == SearchWidgetIcon.Monochrome) name else "$name ${stringResource(style.label)}"
            val ink = if (active) scheme.onSecondaryContainer else scheme.onSurface
            val shape = CircleShape
            Box(
                Modifier
                    .size(48.dp)
                    .clip(shape)
                    .background(scheme.surfaceContainer)
                    .then(if (active) Modifier.border(2.dp, scheme.primary, shape) else Modifier)
                    .selectable(active, role = Role.RadioButton) { onPick(icon, style) }
                    .semantics { contentDescription = label },
                contentAlignment = Alignment.Center,
            ) {
                WidgetIcon(icon, style, ink, 38.dp)
            }
        }
    }
}

@Composable
private fun ThemeChooser(style: SearchWidgetStyle, look: ProfileLook, dark: Boolean, onPick: (SearchWidgetTheme) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val context = LocalContext.current
    LazyRow(
        state = rememberLazyListState(initialFirstVisibleItemIndex = style.theme.ordinal),
        modifier = Modifier.fillMaxWidth().selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        contentPadding = PaddingValues(horizontal = 16.dp),
    ) {
        items(SearchWidgetTheme.entries) { theme ->
            val active = style.theme == theme
            val sample = remember(context, look, dark, theme, style.customColor) {
                WidgetColors.search(context, look, style.copy(theme = theme, transparency = 0)).resolve(dark)
            }
            Column(
                Modifier
                    .clip(Corners.tile)
                    .selectable(
                        selected = active,
                        role = Role.RadioButton,
                        onClick = { onPick(theme) },
                    ),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Row(
                    Modifier
                        .size(80.dp, 40.dp)
                        .then(if (active) Modifier.border(2.dp, scheme.primary, CircleShape) else Modifier)
                        .padding(5.dp)
                        .clip(CircleShape)
                        .background(sample.capsule)
                        .border(1.dp, scheme.outlineVariant, CircleShape)
                        .padding(horizontal = 7.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    WidgetIcon(SearchWidgetIcon.Monochrome, SearchWidgetIconStyle.Minimal, sample.ink, 22.dp)
                    Image(
                        painter = painterResource(R.drawable.ic_shortcut_voice),
                        contentDescription = null,
                        modifier = Modifier.size(14.dp),
                        colorFilter = ColorFilter.tint(sample.ink),
                    )
                }
                Text(
                    stringResource(theme.label),
                    style = MaterialType.labelLarge,
                    color = if (active) scheme.primary else scheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun CustomColorSliders(hue: Float, lightness: Float, onChange: (Float, Float) -> Unit) {
    val colorLabel = stringResource(R.string.widget_customize_color)
    val brightnessLabel = stringResource(R.string.widget_customize_brightness)
    val spectrum = remember { (0..6).map { Color.hsl(it * 60f, CUSTOM_SATURATION, 0.5f) } }
    val brightness = listOf(Color.Black, Color.hsl(hue, CUSTOM_SATURATION, 0.5f), Color.White)
    Column(verticalArrangement = Arrangement.spacedBy(20.dp), modifier = Modifier.padding(horizontal = 16.dp)) {
        ColorSlider(colorLabel, hue, 0f..360f, "${hue.roundToInt()}°", spectrum) { onChange(it, lightness) }
        ColorSlider(brightnessLabel, lightness, 0f..1f, "${(lightness * 100).roundToInt()}%", brightness) { onChange(hue, it) }
    }
}

@Composable
private fun ColorSlider(
    label: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    valueText: String,
    colors: List<Color>,
    onChange: (Float) -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val reversed = LocalLayoutDirection.current == LayoutDirection.Rtl
    val gradient = Brush.horizontalGradient(if (reversed) colors.reversed() else colors)
    Column {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(label, modifier = Modifier.weight(1f), style = MaterialType.titleMedium)
            Text(valueText, style = MaterialType.bodyMedium, color = scheme.onSurfaceVariant)
        }
        val state = rememberSliderState(value = value, trackRange = range)
        LaunchedEffect(value) { state.value = value }
        Slider(
            state = state,
            onValueChange = {
                state.value = it
                onChange(it)
            },
            modifier = Modifier.fillMaxWidth().semantics {
                contentDescription = label
                stateDescription = valueText
            },
            track = {
                Box(
                    Modifier.fillMaxWidth().height(16.dp)
                        .background(gradient, CircleShape)
                        .border(1.dp, scheme.outlineVariant, CircleShape),
                )
            },
        )
    }
}

@Composable
private fun StyledSlider(
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    label: String,
    stateText: String,
    onChange: (Float) -> Unit,
    modifier: Modifier = Modifier,
) {
    val state = rememberSliderState(value = value, trackRange = range)
    LaunchedEffect(value) { state.value = value }
    Slider(
        state = state,
        onValueChange = {
            state.value = it
            onChange(it)
        },
        modifier = modifier.semantics {
            contentDescription = label
            stateDescription = stateText
        },
    )
}

@Composable
private fun TransparencyChooser(value: Int, onChange: (Int) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val label = stringResource(R.string.widget_customize_transparency)
    val percent = "$value%"
    Column(modifier = Modifier.padding(horizontal = 16.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(label, modifier = Modifier.weight(1f), style = MaterialType.titleMedium, color = scheme.onSurface)
            Text(percent, style = MaterialType.bodyMedium, color = scheme.onSurfaceVariant)
        }
        StyledSlider(
            value = value.toFloat(),
            range = 0f..100f,
            label = label,
            stateText = percent,
            modifier = Modifier.fillMaxWidth(),
            onChange = { onChange(it.roundToInt().coerceIn(0, 100)) },
        )
    }
}
