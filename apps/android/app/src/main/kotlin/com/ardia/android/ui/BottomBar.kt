package com.ardia.android.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MenuDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import androidx.compose.ui.zIndex
import com.ardia.android.browse.SearchOrigin
import com.ardia.android.theme.LocalBarLook
import com.ardia.android.theme.LocalMaterialDesign
import com.ardia.android.theme.MaterialType
import com.ardia.design.ArdiaSymbols
import com.ardia.design.Corners
import com.ardia.design.LocalReduceMotion
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt

val Emphasized = CubicBezierEasing(0.2f, 0f, 0f, 1f)
val EmphasizedDecelerate = CubicBezierEasing(0.05f, 0.7f, 0.1f, 1f)
val EmphasizedAccelerate = CubicBezierEasing(0.3f, 0f, 0.8f, 0.15f)

fun tabCountLabel(count: Int): String = if (count > 99) "99+" else count.toString()

fun deckTabCountLabel(count: Int): String = when (count) {
    0 -> "Tabs"
    1 -> "1 Tab"
    else -> "$count Tabs"
}

enum class DeckSegment { Incognito, Normal, Groups }

@Composable
fun BoxScope.BarPlace(modifier: Modifier = Modifier, content: @Composable BoxScope.() -> Unit) {
    Box(
        modifier = modifier
            .align(Alignment.BottomCenter)
            .windowInsetsPadding(WindowInsets.navigationBars)
            .padding(start = Bar.edge, end = Bar.edge, bottom = Bar.inset)
            .widthIn(max = 640.dp)
            .fillMaxWidth(),
        contentAlignment = Alignment.BottomCenter,
        content = content,
    )
}

@Composable
fun BarSurface(modifier: Modifier = Modifier, plain: Boolean = false, content: @Composable RowScope.() -> Unit) {
    if (!LocalMaterialDesign.current) {
        Row(
            modifier = modifier.fillMaxWidth().height(Bar.height).padding(horizontal = Bar.pieceEdge),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Bar.pieceGap),
            content = content,
        )
        return
    }
    Surface(
        modifier = modifier.fillMaxWidth().height(Bar.height),
        shape = CircleShape,
        color = if (plain) Color.Transparent else barFill(),
        shadowElevation = if (plain) 0.dp else liftOf(2.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxHeight().padding(horizontal = Bar.pad),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Bar.gap),
            content = content,
        )
    }
}

@Composable
fun barFill(): Color = MaterialTheme.colorScheme.surfaceContainer.let { fill -> LocalBarLook.current.tint?.compositeOver(fill) ?: fill }

@Composable
fun barPiece(): Modifier =
    if (LocalMaterialDesign.current) {
        Modifier
    } else {
        Modifier
            .lifted(2.dp, CircleShape)
            .clip(CircleShape)
            .background(barFill())
    }

@Composable
fun barFieldFill(): Color = if (LocalMaterialDesign.current) MaterialTheme.colorScheme.surfaceContainerHigh else barFill()

@Composable
fun barFieldHeight(): Dp = if (LocalMaterialDesign.current) Bar.field else Bar.touchTarget

@Composable
fun barIconInk(): Color = MaterialTheme.colorScheme.onSurfaceVariant

@Composable
fun newTabPlate(): Modifier = LocalBarLook.current.plusTint?.let { Modifier.background(it, CircleShape) } ?: Modifier

@Composable
fun PageBarTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = LocalBarLook.current.scheme ?: MaterialTheme.colorScheme, content = content)
}

@Composable
fun plusMenuFill(): Color = MenuDefaults.groupStandardContainerColor.let { fill -> LocalBarLook.current.menuTint?.compositeOver(fill) ?: fill }

@Composable
fun LoadWash(progress: Float, loading: Boolean, modifier: Modifier = Modifier) {
    val shown by animateFloatAsState(if (loading) progress.coerceIn(0.08f, 1f) else 0f, tween(if (loading) 250 else 350, easing = Emphasized), label = "wash")
    val tint = MaterialTheme.colorScheme.primary.copy(alpha = 0.14f)
    Box(modifier.drawBehind { if (shown > 0f) drawRect(tint, size = Size(size.width * shown, size.height)) })
}

data class PageBarModel(
    val host: String,
    val iconUrl: String?,
    val pageUrl: String?,
    val isPrivate: Boolean,
    val insecure: Boolean,
    val tabCount: Int,
    val progress: Float,
    val loading: Boolean,
    val tabGroupName: String? = null,
)

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun PageBar(
    model: PageBarModel,
    recentTabs: List<Pair<String, String>>,
    onTabs: () -> Unit,
    onPickTab: (String) -> Unit,
    onNewTab: () -> Unit,
    onCloseTab: () -> Unit,
    onAddress: () -> Unit,
    onMenu: () -> Unit,
    onStep: (Int) -> Unit,
    pull: DeckPull? = null,
    pager: TabSwipeController? = null,
    modifier: Modifier = Modifier,
    sharedBackground: Boolean = false,
) {
    val haptics = LocalHapticFeedback.current
    val scheme = MaterialTheme.colorScheme
    val density = LocalDensity.current
    var tabsMenu by remember { mutableStateOf(false) }
    val swipeAt = with(density) { 72.dp.toPx() }
    BarSurface(
        plain = sharedBackground,
        modifier = modifier.pointerInput(pull) {
            detectVerticalDragGestures(
                onDragStart = { pull?.begin() },
                onVerticalDrag = { _, amount -> pull?.by(-amount) },
                onDragEnd = { pull?.end() },
                onDragCancel = { pull?.cancel() },
            )
        },
    ) {
        Box {
            Box(
                modifier = Modifier
                    .size(Bar.touchTarget)
                    .then(barPiece())
                    .clip(CircleShape)
                    .combinedClickable(
                        onClick = {
                            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                            onTabs()
                        },
                        onLongClick = {
                            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                            tabsMenu = true
                        },
                        interactionSource = remember { MutableInteractionSource() },
                        indication = ripple(bounded = false, radius = 20.dp),
                    )
                    .semantics {
                        val unit = if (model.tabCount == 1) "tab" else "tabs"
                        contentDescription = if (model.tabGroupName != null) {
                            "Tab Group, ${model.tabGroupName}, ${model.tabCount} $unit"
                        } else {
                            "Tabs, ${model.tabCount} $unit"
                        }
                    },
                contentAlignment = Alignment.Center,
            ) {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(1.5.dp),
                ) {
                    if (model.tabGroupName != null) {
                        Box(Modifier.width(10.dp).height(1.5.dp).clip(CircleShape).background(scheme.onSurfaceVariant))
                        Box(Modifier.width(15.dp).height(1.5.dp).clip(CircleShape).background(scheme.onSurfaceVariant))
                    }
                    Box(
                        modifier = Modifier
                            .defaultMinSize(minWidth = 20.dp, minHeight = 20.dp)
                            .height(20.dp)
                            .border(2.dp, scheme.onSurfaceVariant, Corners.control)
                            .padding(horizontal = 2.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(tabCountLabel(model.tabCount), style = MaterialType.labelSmall, color = scheme.onSurfaceVariant)
                    }
                }
            }
            ExpressiveMenu(expanded = tabsMenu, onDismissRequest = { tabsMenu = false }) {
                recentTabs.forEach { (id, title) ->
                    menuItem(text = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) }, onClick = {
                        tabsMenu = false
                        onPickTab(id)
                    })
                }
                if (recentTabs.isNotEmpty()) nextGroup()
                menuItem(text = { Text(if (model.isPrivate) "New Incognito Tab" else "New Tab") }, leadingIcon = { Symbol(ArdiaSymbols.plus) }, onClick = {
                    tabsMenu = false
                    onNewTab()
                })
                menuItem(text = { Text("Close Tab") }, leadingIcon = { Symbol(ArdiaSymbols.xmark) }, onClick = {
                    tabsMenu = false
                    onCloseTab()
                })
            }
        }
        Box(
            modifier = Modifier
                .weight(1f)
                .height(barFieldHeight())
                .searchAnchor(SearchOrigin.Page)
                .then(barPiece())
                .clip(CircleShape)
                .background(barFieldFill())
                .then(
                    if (pager != null) {
                        Modifier.tabSwipeGesture(pager, onStep, pull)
                    } else {
                        Modifier.pointerInput(Unit) {
                            var travelled = 0f
                            detectHorizontalDragGestures(
                                onDragStart = { travelled = 0f },
                                onDragEnd = {
                                    if (abs(travelled) > swipeAt) {
                                        onStep(if (travelled < 0) 1 else -1)
                                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                    }
                                    travelled = 0f
                                },
                                onDragCancel = { travelled = 0f },
                                onHorizontalDrag = { change, amount ->
                                    change.consume()
                                    travelled += amount
                                },
                            )
                        }
                    },
                )
                .combinedClickable(
                    onClick = onAddress,
                    onLongClick = {
                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                        onMenu()
                    },
                )
                .semantics { contentDescription = "Address, ${model.host}" },
        ) {
            LoadWash(model.progress, model.loading, Modifier.matchParentSize())
            if (!LocalMaterialDesign.current) {
                CenteredAddress(model, onMenu)
                return@Box
            }
            Row(
                modifier = Modifier.fillMaxHeight().padding(start = 12.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                AddressGlyph(model)
                Text(
                    model.host,
                    modifier = Modifier.weight(1f),
                    style = MaterialType.bodyLarge,
                    color = scheme.onSurface,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                BarIconButton(ArdiaSymbols.ellipsis, "Page Menu", onMenu, size = Bar.fieldIcon, modifier = Modifier.rotate(90f), width = 40.dp)
            }
        }
        BarIconButton(
            ArdiaSymbols.plus,
            if (model.isPrivate) "New Incognito Tab" else "New Tab",
            onNewTab,
            modifier = barPiece().then(newTabPlate()),
        )
    }
}

@Composable
private fun CenteredAddress(model: PageBarModel, onMenu: () -> Unit) {
    Row(Modifier.fillMaxHeight(), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(Bar.touchTarget), contentAlignment = Alignment.Center) {
            Symbol(ArdiaSymbols.magnifyingglass, size = Bar.fieldIcon, tint = barIconInk())
        }
        Row(
            modifier = Modifier.weight(1f),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
        ) {
            if (model.isPrivate || model.insecure) AddressGlyph(model)
            Text(
                model.host,
                modifier = Modifier.weight(1f, fill = false),
                style = MaterialType.bodyLarge,
                color = MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        BarIconButton(ArdiaSymbols.ellipsis, "Page Menu", onMenu, size = Bar.fieldIcon)
    }
}

@Composable
fun AddressGlyph(model: PageBarModel, size: androidx.compose.ui.unit.Dp = Bar.fieldIcon) {
    val scheme = MaterialTheme.colorScheme
    when {
        model.isPrivate -> IncognitoMark(size + 4.dp, scheme.onSurfaceVariant)
        model.insecure -> Symbol(ArdiaSymbols.lockOpenFill, size = size, tint = scheme.error)
        model.pageUrl != null -> Favicon(model.iconUrl, model.pageUrl, size, isPrivate = model.isPrivate)
        else -> Symbol(ArdiaSymbols.magnifyingglass, tint = scheme.onSurfaceVariant)
    }
}

@Composable
fun BarPill(
    model: PageBarModel,
    onExpand: () -> Unit,
    onMenu: () -> Unit,
    modifier: Modifier = Modifier,
    onStep: ((Int) -> Unit)? = null,
    pager: TabSwipeController? = null,
) {
    val scheme = MaterialTheme.colorScheme
    val haptics = LocalHapticFeedback.current
    Surface(
        modifier = modifier.height(Bar.pillHeight).widthIn(max = Bar.pillMaxWidth),
        shape = CircleShape,
        color = barFill(),
        shadowElevation = liftOf(2.dp),
        border = flatEdge(),
    ) {
        Box(
            Modifier
                .then(if (pager != null && onStep != null) Modifier.tabSwipeGesture(pager, onStep) else Modifier)
                .combinedClickableCompat(onClick = onExpand, onLongClick = {
                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                    onMenu()
                })
                .semantics { contentDescription = "Show Toolbar, ${model.host}" },
        ) {
            LoadWash(model.progress, model.loading, Modifier.matchParentSize())
            Row(
                modifier = Modifier.fillMaxHeight().padding(horizontal = Bar.pillSideInset),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                AddressGlyph(model, Bar.pillIcon)
                Text(model.host, style = MaterialType.labelLarge, color = scheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
fun Modifier.combinedClickableCompat(onClick: () -> Unit, onLongClick: (() -> Unit)? = null): Modifier =
    this.combinedClickable(onClick = onClick, onLongClick = onLongClick)

internal fun foldingBarHeight(expanded: Int, folded: Int, progress: Float): Int =
    lerp(expanded, folded, progress.coerceIn(0f, 1f))

@Composable
fun FoldingPageBar(
    playerRoom: Dp,
    collapsed: Boolean,
    model: PageBarModel,
    bar: @Composable (Modifier) -> Unit,
    onExpand: () -> Unit,
    onMenu: () -> Unit,
    beside: @Composable () -> Unit = {},
    onStep: ((Int) -> Unit)? = null,
    pager: TabSwipeController? = null,
) {
    val reduceMotion = LocalReduceMotion.current
    val motion = if (reduceMotion) BrowserMotion.fade else BrowserMotion.reveal
    val fold = animateFloatAsState(if (collapsed) 1f else 0f, motion.spec(), label = "fold")
    val showBar by remember(fold) { derivedStateOf { fold.value < 1f } }
    val showPill by remember(fold) { derivedStateOf { fold.value > 0f } }
    val pillInFront by remember(fold) { derivedStateOf { fold.value >= 0.5f } }
    val foreground = Modifier.zIndex(1f)
    val background = Modifier.clearAndSetSemantics {}
    val pillScale = Bar.pillHeight / Bar.height
    Box(
        modifier = Modifier.layout { measurable, constraints ->
            val child = measurable.measure(constraints)
            val height = constraints.constrainHeight(
                foldingBarHeight(Bar.height.roundToPx() + playerRoom.roundToPx(), Bar.pillHeight.roundToPx(), fold.value),
            )
            layout(child.width, height) { child.place(0, height - child.height) }
        },
        contentAlignment = Alignment.BottomCenter,
    ) {
        if (showBar) {
            bar(
                (if (pillInFront) background else foreground).graphicsLayer {
                    val scale = if (reduceMotion) 1f else lerp(1f, pillScale, fold.value)
                    scaleX = scale
                    scaleY = scale
                    alpha = 1f - fold.value
                    transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0.5f, 1f)
                },
            )
        }
        if (showPill) {
            Row(
                modifier = (if (pillInFront) foreground else background).graphicsLayer {
                    val scale = if (reduceMotion) 1f else lerp(1f / pillScale, 1f, fold.value)
                    scaleX = scale
                    scaleY = scale
                    alpha = fold.value
                    transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0.5f, 1f)
                },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                BarPill(model, onExpand, onMenu, Modifier.weight(1f, fill = false), onStep = onStep, pager = pager)
                beside()
            }
        }
    }
}

@Composable
fun DeckBar(
    segment: DeckSegment,
    hasGroups: Boolean,
    normalCount: Int,
    query: String,
    onQuery: (String) -> Unit,
    privateCount: Int,
    canReopen: Boolean,
    onSelectSegment: (DeckSegment) -> Unit,
    onCloseIncognito: () -> Unit,
    onNewTab: () -> Unit,
    onNewRegularTab: () -> Unit,
    onNewIncognitoTab: () -> Unit,
    onReopen: () -> Unit,
    onCloseAll: () -> Unit,
    modifier: Modifier = Modifier,
    switcherModifier: Modifier = Modifier,
    sharedBackground: Boolean = false,
) {
    val incognito = segment == DeckSegment.Incognito
    val scheme = MaterialTheme.colorScheme
    val haptics = LocalHapticFeedback.current
    val reduceMotion = LocalReduceMotion.current
    var searching by remember { mutableStateOf(false) }
    var plusMenu by remember { mutableStateOf(false) }
    val focusRequester = remember { FocusRequester() }
    val barLook = LocalBarLook.current
    LaunchedEffect(segment) {
        if (searching) {
            onQuery("")
            searching = false
        }
    }
    LaunchedEffect(searching) {
        if (searching) focusRequester.requestFocus()
    }
    Row(
        modifier = modifier.fillMaxWidth().height(Bar.height),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Bar.gap),
    ) {
        if (searching) {
            Surface(
                modifier = Modifier.weight(1f).height(Bar.height),
                shape = CircleShape,
                color = barFill(),
                shadowElevation = 2.dp,
            ) {
                Spacer(Modifier.size(Bar.touchTarget))
                Spacer(Modifier.weight(1f))
                DeckSegmentedPill(
                    modifier = switcherModifier,
                    segment = segment,
                    hasGroups = hasGroups,
                    normalCount = normalCount,
                    privateCount = privateCount,
                    reduceMotion = reduceMotion,
                    sharedBackground = sharedBackground,
                    onSelect = onSelectSegment,
                    onCloseIncognito = onCloseIncognito,
                )
                Spacer(Modifier.weight(1f))
                Box {
                    Surface(
                        modifier = Modifier.size(Bar.touchTarget),
                        shape = CircleShape,
                        color = if (sharedBackground) Color.Transparent else (barLook.plusTint ?: barFill()),
                        shadowElevation = if (sharedBackground) 0.dp else 2.dp,
                    ) {
                        Box(
                            Modifier
                                .fillMaxSize()
                                .searchAnchor(SearchOrigin.Deck)
                                .clip(CircleShape)
                                .combinedClickable(onClick = onNewTab, onLongClick = {
                                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                    plusMenu = true
                                })
                                .semantics { contentDescription = if (incognito) "New Incognito Tab" else "New Tab" },
                            contentAlignment = Alignment.Center,
                        ) {
                            Symbol(ArdiaSymbols.plus, size = 20.dp, tint = scheme.onSurfaceVariant)
                        }
                    }
                    ExpressiveMenu(
                        expanded = plusMenu,
                        onDismissRequest = { plusMenu = false },
                        containerColor = plusMenuFill(),
                    ) {
                        if (incognito) {
                            menuItem(text = { Text("New Tab") }, leadingIcon = { Symbol(ArdiaSymbols.plus) }, onClick = { plusMenu = false; onNewRegularTab() })
                        } else {
                            menuItem(text = { Text("New Incognito Tab") }, leadingIcon = { Symbol(ArdiaSymbols.eyes) }, onClick = { plusMenu = false; onNewIncognitoTab() })
                        }
                        if (canReopen && !incognito) menuItem(text = { Text("Reopen Closed Tab") }, leadingIcon = { Symbol(ArdiaSymbols.arrowUturnBackward) }, onClick = { plusMenu = false; onReopen() })
                        menuItem(text = { Text(if (incognito) "Close All Incognito Tabs" else "Close All Tabs", color = scheme.error) }, leadingIcon = { Symbol(ArdiaSymbols.xmark, tint = scheme.error) }, onClick = { plusMenu = false; onCloseAll() })
                    }
                    if (query.isNotEmpty()) BarIconButton(ArdiaSymbols.xmark, "Clear Text", { onQuery("") }, width = 40.dp)
                }
            }
            Surface(
                modifier = Modifier.size(Bar.touchTarget),
                shape = CircleShape,
                color = barFill(),
                shadowElevation = 2.dp,
            ) {
                Box(
                    Modifier
                        .fillMaxSize()
                        .clip(CircleShape)
                        .clickable {
                            onQuery("")
                            searching = false
                        }
                        .semantics { contentDescription = "Close Search" },
                    contentAlignment = Alignment.Center,
                ) {
                    Symbol(ArdiaSymbols.xmark, size = 20.dp, tint = scheme.onSurfaceVariant)
                }
            }
        } else {
            Surface(
                modifier = Modifier.size(Bar.touchTarget),
                shape = CircleShape,
                color = if (sharedBackground) Color.Transparent else barFill(),
                shadowElevation = if (sharedBackground) 0.dp else 2.dp,
            ) {
                Box(
                    Modifier
                        .fillMaxSize()
                        .clip(CircleShape)
                        .clickable { searching = true }
                        .semantics { contentDescription = "Search Tabs" },
                    contentAlignment = Alignment.Center,
                ) {
                    Symbol(ArdiaSymbols.magnifyingglass, size = 20.dp, tint = scheme.onSurfaceVariant)
                }
            }
            Spacer(Modifier.weight(1f))
            DeckSegmentedPill(
                modifier = switcherModifier,
                segment = segment,
                hasGroups = hasGroups,
                normalCount = normalCount,
                privateCount = privateCount,
                reduceMotion = reduceMotion,
                sharedBackground = sharedBackground,
                onSelect = onSelectSegment,
                onCloseIncognito = onCloseIncognito,
            )
            Spacer(Modifier.weight(1f))
            Box {
                Surface(
                    modifier = Modifier.size(Bar.touchTarget),
                    shape = CircleShape,
                    color = if (sharedBackground) Color.Transparent else (barLook.plusTint ?: barFill()),
                    shadowElevation = if (sharedBackground) 0.dp else 2.dp,
                ) {
                    Box(
                        Modifier
                            .fillMaxSize()
                            .searchAnchor(SearchOrigin.Deck)
                            .clip(CircleShape)
                            .combinedClickable(onClick = onNewTab, onLongClick = {
                                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                plusMenu = true
                            })
                            .semantics { contentDescription = if (incognito) "New Incognito Tab" else "New Tab" },
                        contentAlignment = Alignment.Center,
                    ) {
                        Symbol(ArdiaSymbols.plus, size = 20.dp, tint = scheme.onSurfaceVariant)
                    }
                }
                ExpressiveMenu(
                    expanded = plusMenu,
                    onDismissRequest = { plusMenu = false },
                    containerColor = plusMenuFill(),
                ) {
                    if (incognito) {
                        menuItem(text = { Text("New Tab") }, leadingIcon = { Symbol(ArdiaSymbols.plus) }, onClick = { plusMenu = false; onNewTab() })
                    } else {
                        menuItem(text = { Text("New Incognito Tab") }, leadingIcon = { Symbol(ArdiaSymbols.eyes) }, onClick = { plusMenu = false; onNewIncognitoTab() })
                    }
                    if (canReopen && !incognito) menuItem(text = { Text("Reopen Closed Tab") }, leadingIcon = { Symbol(ArdiaSymbols.arrowUturnBackward) }, onClick = { plusMenu = false; onReopen() })
                    menuItem(text = { Text(if (incognito) "Close All Incognito Tabs" else "Close All Tabs", color = scheme.error) }, leadingIcon = { Symbol(ArdiaSymbols.xmark, tint = scheme.error) }, onClick = { plusMenu = false; onCloseAll() })
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun DeckSegmentedPill(
    modifier: Modifier,
    segment: DeckSegment,
    hasGroups: Boolean,
    normalCount: Int,
    privateCount: Int,
    reduceMotion: Boolean,
    sharedBackground: Boolean = false,
    onSelect: (DeckSegment) -> Unit,
    onCloseIncognito: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val haptics = LocalHapticFeedback.current
    val density = LocalDensity.current
    var incognitoMenu by remember { mutableStateOf(false) }
    val segments = if (hasGroups) {
        listOf(DeckSegment.Incognito, DeckSegment.Normal, DeckSegment.Groups)
    } else {
        listOf(DeckSegment.Incognito, DeckSegment.Normal)
    }
    val segmentBounds = remember { mutableStateMapOf<DeckSegment, Pair<Float, Float>>() }
    var scrubbing by remember { mutableStateOf(false) }
    var scrubCenterPx by remember { mutableFloatStateOf(0f) }
    var hasPlaced by remember { mutableStateOf(false) }
    val indicatorLeft = remember { Animatable(0f) }
    val indicatorWidth = remember { Animatable(0f) }

    val activeBounds = segmentBounds[segment]
    val minLeft = segments.firstOrNull()?.let { segmentBounds[it]?.first } ?: 0f
    val maxRight = segments.lastOrNull()?.let { segmentBounds[it]?.let { (l, w) -> l + w } } ?: 0f
    val targetWidth = activeBounds?.second ?: 0f
    val targetLeft = if (scrubbing && targetWidth > 0f && maxRight > minLeft) {
        (scrubCenterPx - targetWidth / 2f).coerceIn(minLeft, (maxRight - targetWidth).coerceAtLeast(minLeft))
    } else {
        activeBounds?.first ?: 0f
    }

    LaunchedEffect(targetLeft, targetWidth, scrubbing, reduceMotion) {
        if (targetWidth <= 0f) return@LaunchedEffect
        if (!hasPlaced) {
            indicatorLeft.snapTo(targetLeft)
            indicatorWidth.snapTo(targetWidth)
            hasPlaced = true
        } else if (scrubbing) {
            indicatorLeft.snapTo(targetLeft)
            launch { indicatorWidth.animateTo(targetWidth, spring(dampingRatio = 0.9f, stiffness = Spring.StiffnessHigh)) }
        } else if (reduceMotion) {
            indicatorLeft.snapTo(targetLeft)
            indicatorWidth.snapTo(targetWidth)
        } else {
            val spec = spring<Float>(dampingRatio = 0.85f, stiffness = Spring.StiffnessMedium)
            launch { indicatorLeft.animateTo(targetLeft, spec) }
            launch { indicatorWidth.animateTo(targetWidth, spec) }
        }
    }

    val currentSegments by rememberUpdatedState(segments)
    val currentSegment by rememberUpdatedState(segment)
    val currentOnSelect by rememberUpdatedState(onSelect)
    val currentHaptics by rememberUpdatedState(haptics)

    fun selectAt(x: Float) {
        scrubCenterPx = x
        val list = currentSegments
        if (list.isEmpty()) return
        val hit = list.firstOrNull { item ->
            val bounds = segmentBounds[item] ?: return@firstOrNull false
            x >= bounds.first && x <= bounds.first + bounds.second
        } ?: list.minByOrNull { item ->
            val bounds = segmentBounds[item] ?: return@minByOrNull Float.MAX_VALUE
            abs(x - (bounds.first + bounds.second / 2f))
        } ?: return
        if (hit != currentSegment) {
            currentHaptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
            currentOnSelect(hit)
        }
    }

    val resizeSpec = if (reduceMotion) tween<androidx.compose.ui.unit.IntSize>(150) else spring(dampingRatio = 0.85f, stiffness = Spring.StiffnessMediumLow)
    Box {
        Surface(
            modifier = modifier.height(Bar.touchTarget),
            shape = CircleShape,
            color = if (sharedBackground) Color.Transparent else barFill(),
            shadowElevation = if (sharedBackground) 0.dp else 2.dp,
        ) {
            Box(
                modifier = Modifier
                    .fillMaxHeight()
                    .padding(3.dp)
                    .pointerInput(Unit) {
                        detectHorizontalDragGestures(
                            onDragStart = { offset ->
                                scrubbing = true
                                selectAt(offset.x)
                            },
                            onHorizontalDrag = { change, _ ->
                                change.consume()
                                selectAt(change.position.x)
                            },
                            onDragEnd = { scrubbing = false },
                            onDragCancel = { scrubbing = false },
                        )
                    },
            ) {
                if (hasPlaced && indicatorWidth.value > 0f) {
                    Box(
                        modifier = Modifier
                            .fillMaxHeight()
                            .offset { IntOffset(indicatorLeft.value.roundToInt(), 0) }
                            .width(with(density) { indicatorWidth.value.toDp() })
                            .background(scheme.secondaryContainer, CircleShape),
                    )
                }
                Row(
                    modifier = Modifier
                        .fillMaxHeight()
                        .animateContentSize(animationSpec = resizeSpec),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    segments.forEach { item ->
                        val isSelected = segment == item
                        val showLabel = !hasGroups
                        val label = when (item) {
                            DeckSegment.Normal -> deckTabCountLabel(normalCount)
                            DeckSegment.Groups -> "Groups"
                            DeckSegment.Incognito -> "Incognito"
                        }
                        val spokenLabel = when (item) {
                            DeckSegment.Normal -> deckTabCountLabel(normalCount)
                            DeckSegment.Groups -> "Tab Groups"
                            DeckSegment.Incognito -> "Incognito"
                        }
                        val contentColor = if (isSelected) scheme.onSecondaryContainer else scheme.onSurfaceVariant
                        Row(
                            modifier = Modifier
                                .fillMaxHeight()
                                .defaultMinSize(minWidth = if (showLabel) 88.dp else 52.dp)
                                .onPlaced { coords ->
                                    segmentBounds[item] = coords.positionInParent().x to coords.size.width.toFloat()
                                }
                                .clip(CircleShape)
                                .combinedClickable(
                                    interactionSource = remember { MutableInteractionSource() },
                                    indication = null,
                                    onClick = {
                                        if (item != segment) {
                                            haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                            onSelect(item)
                                        }
                                    },
                                    onLongClick = if (item == DeckSegment.Incognito && privateCount > 0) ({
                                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                        incognitoMenu = true
                                    }) else null,
                                )
                                .padding(horizontal = if (showLabel) 18.dp else 16.dp)
                                .semantics {
                                    contentDescription = spokenLabel
                                    selected = isSelected
                                },
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.Center,
                        ) {
                            if (showLabel) {
                                Text(
                                    text = label,
                                    style = MaterialType.labelLarge.copy(fontWeight = FontWeight.SemiBold),
                                    color = contentColor,
                                    maxLines = 1,
                                )
                            } else {
                                when (item) {
                                    DeckSegment.Normal -> {
                                        Box(
                                            modifier = Modifier
                                                .defaultMinSize(minWidth = 20.dp, minHeight = 20.dp)
                                                .height(20.dp)
                                                .border(2.dp, contentColor, Corners.control)
                                                .padding(horizontal = 2.dp),
                                            contentAlignment = Alignment.Center,
                                        ) {
                                            Text(tabCountLabel(normalCount), style = MaterialType.labelSmall, color = contentColor)
                                        }
                                    }
                                    DeckSegment.Groups -> {
                                        Symbol(ArdiaSymbols.squareStack, size = 20.dp, tint = contentColor)
                                    }
                                    DeckSegment.Incognito -> {
                                        IncognitoMark(20.dp, contentColor)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        ExpressiveMenu(expanded = incognitoMenu, onDismissRequest = { incognitoMenu = false }) {
            menuItem(
                text = { Text("Close Incognito Tabs", color = scheme.error) },
                leadingIcon = { Symbol(ArdiaSymbols.xmark, tint = scheme.error) },
                onClick = {
                    incognitoMenu = false
                    onCloseIncognito()
                },
            )
        }
    }
}
