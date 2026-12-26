package com.ardia.android.system

import android.appwidget.AppWidgetManager
import android.content.Intent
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
import androidx.compose.runtime.DisposableEffect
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
import java.util.UUID
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class SearchWidgetConfigureActivity : ComponentActivity() {
    companion object {
        private val editLock = Any()
        private val pendingUpdates = mutableMapOf<Int, Job>()
        private val pendingRefreshes = mutableMapOf<Int, Job>()

        private fun enqueueUpdate(
            app: ArdiaRustApp,
            appWidgetId: Int,
            change: (SearchWidgetStyle) -> SearchWidgetStyle,
        ) {
            lateinit var job: Job
            synchronized(editLock) {
                val previous = pendingUpdates[appWidgetId]
                job = app.scope.launch {
                    previous?.join()
                    val result = withContext(Dispatchers.IO) {
                        SearchWidgetStyleStore.update(app, appWidgetId, change)
                    }
                    when (result) {
                        SearchWidgetSaveResult.Saved -> scheduleRefresh(app, appWidgetId)
                        SearchWidgetSaveResult.Failed -> cancelRefresh(appWidgetId)
                        SearchWidgetSaveResult.Unchanged -> Unit
                    }
                }
                pendingUpdates[appWidgetId] = job
            }
            job.invokeOnCompletion {
                synchronized(editLock) {
                    if (pendingUpdates[appWidgetId] === job) pendingUpdates.remove(appWidgetId)
                }
            }
        }

        private fun scheduleRefresh(app: ArdiaRustApp, appWidgetId: Int) {
            lateinit var job: Job
            synchronized(editLock) {
                pendingRefreshes.remove(appWidgetId)?.cancel()
                job = app.scope.launch {
                    delay(150)
                    ArdiaWidgets.publishSearch(app, appWidgetId)
                }
                pendingRefreshes[appWidgetId] = job
            }
            job.invokeOnCompletion {
                synchronized(editLock) {
                    if (pendingRefreshes[appWidgetId] === job) pendingRefreshes.remove(appWidgetId)
                }
            }
        }

        private fun cancelRefresh(appWidgetId: Int) {
            synchronized(editLock) { pendingRefreshes.remove(appWidgetId) }?.cancel()
        }

        private suspend fun awaitEdits(appWidgetId: Int) {
            while (true) {
                val pending = synchronized(editLock) { pendingUpdates[appWidgetId] } ?: break
                pending.join()
            }
            synchronized(editLock) { pendingRefreshes.remove(appWidgetId) }?.cancelAndJoin()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setResult(RESULT_CANCELED)
        val appWidgetId = intent?.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID) ?: AppWidgetManager.INVALID_APPWIDGET_ID
        if (!ArdiaWidgets.isSearchWidget(this, appWidgetId)) {
            finish()
            return
        }
        val app = application as ArdiaRustApp
        setContent {
            ArdiaRustTheme(WidgetColors.systemTheme) {
                val legacyHost = Build.VERSION.SDK_INT < Build.VERSION_CODES.S
                val firstPlacement = rememberSaveable(appWidgetId) {
                    legacyHost && !SearchWidgetStyleStore.contains(app, appWidgetId)
                }
                var phase by rememberSaveable {
                    mutableStateOf(if (firstPlacement) WidgetPhase.Submitting else WidgetPhase.Editing)
                }
                val closeEditor = { phase = WidgetPhase.Submitting }
                BackHandler { if (phase == WidgetPhase.Editing) closeEditor() }
                when (phase) {
                    WidgetPhase.Editing -> SearchWidgetCustomizeScreen(appWidgetId, closeEditor) { change ->
                        enqueueUpdate(app, appWidgetId, change)
                    }
                    WidgetPhase.Submitting, WidgetPhase.Deferring, WidgetPhase.Basic -> {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                            CircularProgressIndicator()
                        }
                        LaunchedEffect(appWidgetId, phase) {
                            awaitEdits(appWidgetId)
                            val durable = withContext(Dispatchers.IO) {
                                SearchWidgetStyleStore.ensureSaved(app, appWidgetId)
                            }
                            val submitted = durable && when (phase) {
                                WidgetPhase.Deferring, WidgetPhase.Basic -> {
                                    val token = UUID.randomUUID().toString()
                                    deferWidgetPlacement(
                                        record = {
                                            withContext(Dispatchers.IO) {
                                                SearchWidgetStyleStore.recordFallback(app, appWidgetId, token)
                                            }
                                        },
                                        schedule = { SearchWidgetRetry.scheduleRecovery(app, appWidgetId) },
                                        submit = {
                                            phase == WidgetPhase.Deferring || withContext(Dispatchers.IO) {
                                                SearchWidgetStyleStore.submitFallback(app, appWidgetId, token)
                                            }
                                        },
                                    )
                                }
                                else -> submitWidgetUpdate { ArdiaWidgets.publishSearch(app, appWidgetId) }
                            }
                            when {
                                !ArdiaWidgets.isSearchWidget(app, appWidgetId) -> finish()
                                !submitted -> {
                                    if (phase == WidgetPhase.Submitting) SearchWidgetRetry.enqueue(app, appWidgetId)
                                    phase = WidgetPhase.Retry
                                }
                                else -> {
                                    if (firstPlacement) SearchWidgetStyleStore.initialize(app, appWidgetId)
                                    setResult(RESULT_OK, Intent().putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, appWidgetId))
                                    finish()
                                }
                            }
                        }
                    }
                    WidgetPhase.Retry -> AlertDialog(
                        onDismissRequest = { finish() },
                        text = {
                            Column {
                                Text(stringResource(if (legacyHost) R.string.widget_placement_failed else R.string.widget_update_failed))
                                if (legacyHost) {
                                    Text(stringResource(R.string.widget_basic_warning))
                                    TextButton(onClick = { phase = WidgetPhase.Basic }) {
                                        Text(stringResource(R.string.widget_use_basic))
                                    }
                                }
                            }
                        },
                        confirmButton = {
                            TextButton(onClick = closeEditor) { Text(stringResource(R.string.widget_retry)) }
                        },
                        dismissButton = {
                            if (legacyHost) {
                                TextButton(onClick = { phase = WidgetPhase.Deferring }) {
                                    Text(stringResource(R.string.widget_keep))
                                }
                            }
                            TextButton(onClick = { finish() }) { Text(stringResource(android.R.string.cancel)) }
                        },
                    )
                }
            }
        }
    }
}

private enum class WidgetPhase { Editing, Submitting, Deferring, Basic, Retry }

internal suspend fun deferWidgetPlacement(
    record: suspend () -> Boolean,
    schedule: suspend () -> Boolean,
    submit: suspend () -> Boolean = { true },
): Boolean = record() && schedule() && submit()

internal suspend fun submitWidgetUpdate(publish: suspend () -> Boolean): Boolean {
    if (publish()) return true
    delay(1000)
    return publish()
}

@Composable
private fun SearchWidgetCustomizeScreen(
    appWidgetId: Int,
    onBack: () -> Unit,
    update: ((SearchWidgetStyle) -> SearchWidgetStyle) -> Unit,
) {
    val context = LocalContext.current
    var style by remember(appWidgetId) { mutableStateOf(SearchWidgetStyleStore.read(context, appWidgetId)) }
    var resetCount by rememberSaveable { mutableIntStateOf(0) }
    DisposableEffect(context, appWidgetId) {
        val unsubscribe = SearchWidgetStyleStore.observe(context, appWidgetId) { style = it }
        onDispose { unsubscribe() }
    }
    fun reset() {
        resetCount++
        update { SearchWidgetStyle() }
    }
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
                                update { it.copy(icon = icon, iconStyle = variant) }
                            }
                        }
                        CustomizeSection(stringResource(R.string.widget_customize_theme)) {
                            ThemeChooser(style, look, dark) { theme -> update { it.copy(theme = theme) } }
                        }
                    }
                    if (style.theme == SearchWidgetTheme.Custom) {
                        CustomColorSliders(
                            style.sliders.hue,
                            style.sliders.lightness,
                            onHue = { hue -> update { it.withSliders(hue = hue) } },
                            onLightness = { lightness -> update { it.withSliders(lightness = lightness) } },
                        )
                    }
                    TransparencyChooser(style.transparency) { alpha -> update { it.copy(transparency = alpha) } }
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
private fun CustomColorSliders(hue: Float, lightness: Float, onHue: (Float) -> Unit, onLightness: (Float) -> Unit) {
    val colorLabel = stringResource(R.string.widget_customize_color)
    val brightnessLabel = stringResource(R.string.widget_customize_brightness)
    val spectrum = remember { (0..6).map { Color.hsl(it * 60f, CUSTOM_SATURATION, 0.5f) } }
    val brightness = listOf(Color.Black, Color.hsl(hue, CUSTOM_SATURATION, 0.5f), Color.White)
    Column(verticalArrangement = Arrangement.spacedBy(20.dp), modifier = Modifier.padding(horizontal = 16.dp)) {
        ColorSlider(colorLabel, hue, 0f..360f, "${hue.roundToInt()}°", spectrum, onHue)
        ColorSlider(brightnessLabel, lightness, 0f..1f, "${(lightness * 100).roundToInt()}%", brightness, onLightness)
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
