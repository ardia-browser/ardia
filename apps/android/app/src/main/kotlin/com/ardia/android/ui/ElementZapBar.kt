package com.ardia.android.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import com.ardia.design.LocalReduceMotion
import com.ardia.design.Corners
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.ardia.android.R
import com.ardia.android.ArdiaRustApp
import com.ardia.android.Launch
import com.ardia.android.browse.ElementZapController
import com.ardia.android.theme.ArdiaRustTheme
import com.ardia.android.theme.appearanceOf
import com.ardia.android.browse.ZapState
import com.ardia.android.browse.zapNoticeMode
import com.ardia.android.browse.zapPageVisible
import com.ardia.design.ArdiaSymbols
import com.ardia.design.ArdiaType
import com.ardia.design.Spacing

@Composable
fun ElementZapLayer(app: ArdiaRustApp) {
    val launch by app.launch.collectAsState()
    val browser = (launch as? Launch.Ready)?.browser ?: return
    val controller = remember(browser) { ElementZapController.of(browser) }
    val state by controller.state.collectAsState()
    val interrupted by controller.interruptedRestore.collectAsState()
    if (state == null && interrupted == null) return
    val values by browser.store.settingValues.collectAsState()
    val incognito by browser.incognito.collectAsState()
    val surface by browser.surface.collectAsState()
    val selected by browser.selectedTab.collectAsState()
    val shown by browser.shownPage.collectAsState()
    val mode = zapNoticeMode(surface, selected?.isPrivate, incognito)
    ArdiaRustTheme(remember(values) { appearanceOf(values) }, incognito = mode == true) {
        val target = shown
        if (target != null && zapPageVisible(surface, selected?.id, target.id) && controller.ownsVisiblePage(target)) {
            key(target) { ElementZapOverlay(controller) }
        }
        interrupted?.takeIf { it.privateMode == mode }?.let { edit ->
            val notices = remember(edit) { SnackbarHostState() }
            LaunchedEffect(edit) {
                val result = notices.showSnackbar(
                    message = edit.message,
                    actionLabel = if (edit.atCapacity) "Retry" else "Undo",
                    withDismissAction = edit.atCapacity,
                    duration = if (edit.atCapacity) SnackbarDuration.Indefinite else SnackbarDuration.Long,
                )
                controller.finishRestoreNotice(edit, result == SnackbarResult.ActionPerformed)
            }
            Box(Modifier.fillMaxSize().statusBarsPadding().padding(Spacing.small), contentAlignment = Alignment.TopCenter) {
                SnackbarHost(notices)
            }
        }
    }
}

@Composable
fun ElementZapOverlay(controller: ElementZapController) {
    val current by controller.state.collectAsState()
    val state = current ?: return
    val reduceMotion = LocalReduceMotion.current
    val expanded = state.reviewing
    if (state.confirmClear) {
        AlertDialog(
            onDismissRequest = controller::cancelClear,
            title = { Text("Clear all hidden items?") },
            text = { Text("This will also cancel pending Undo and Retry actions for ${state.host} in this browsing mode.") },
            confirmButton = { TextButton(onClick = controller::confirmClear) { Text("Clear all") } },
            dismissButton = { TextButton(onClick = controller::cancelClear) { Text("Cancel") } },
        )
    }
    BackHandler {
        if (state.busy) return@BackHandler
        when {
            state.selector != null -> controller.cancelSelection()
            expanded -> controller.reviewHidden(false)
            else -> controller.done()
        }
    }
    DisposableEffect(controller) {
        onDispose { controller.noteOverlayHeight(0) }
    }
    BoxWithConstraints(Modifier.fillMaxSize().navigationBarsPadding(), contentAlignment = Alignment.BottomCenter) {
        val visible = remember { MutableTransitionState(reduceMotion).apply { targetState = true } }
        AnimatedVisibility(
            visibleState = visible,
            modifier = Modifier
                .heightIn(max = maxHeight * 0.8f)
                .onSizeChanged { controller.noteOverlayHeight(it.height) }
                .padding(Spacing.tight),
            enter = slideInVertically(tween(240, easing = FastOutSlowInEasing)) { it } + fadeIn(tween(160)),
        ) {
            Surface(
                shape = Corners.of(Spacing.large),
                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                modifier = Modifier.widthIn(max = 480.dp).fillMaxWidth(),
            ) {
                AnimatedContent(
                    targetState = state,
                    contentKey = { it.selector != null },
                    contentAlignment = Alignment.BottomCenter,
                    transitionSpec = {
                        val duration = if (reduceMotion) 0 else 220
                        (fadeIn(tween(duration * 2 / 3, delayMillis = duration / 4)) togetherWith
                            fadeOut(tween(duration / 3))).using(
                            SizeTransform { _, _ -> tween(duration, easing = FastOutSlowInEasing) },
                        )
                    },
                    label = "Hide distractions card",
                ) { model ->
                    Column(Modifier.fillMaxWidth().padding(horizontal = Spacing.small, vertical = Spacing.tight)) {
                        if (model.selector != null) {
                            SelectionCard(model, controller)
                        } else {
                            BrowsingCard(model, controller)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SelectionCard(state: ZapState, controller: ElementZapController) {
    val node = state.selectedNode ?: return
    val haptics = LocalHapticFeedback.current
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(start = Spacing.hairline).semantics { liveRegion = LiveRegionMode.Polite }) {
            val kind = selectedItemKind(node.tag)
            Text(node.label.ifBlank { kind }, style = ArdiaType.headline, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(selectionCount(state.matches), style = ArdiaType.footnote, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        IconButton(onClick = controller::cancelSelection, enabled = !state.busy, modifier = Modifier.semantics { contentDescription = "Cancel selection" }) {
            Symbol(ArdiaSymbols.xmark, size = 20.dp)
        }
    }
    Spacer(Modifier.height(Spacing.hairline))
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        ResizeButton(Modifier.weight(1f), false, state.canNarrower && !state.busy, controller::narrower)
        Spacer(Modifier.width(Spacing.micro))
        ResizeButton(Modifier.weight(1f), true, state.canWider && !state.busy, controller::wider)
        Spacer(Modifier.width(Spacing.tight))
        Button(
            enabled = state.matches > 0 && !state.busy,
            contentPadding = ButtonDefaults.ButtonWithIconContentPadding,
            onClick = {
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                controller.hide()
            },
        ) {
            Symbol(ArdiaSymbols.eraserFill, size = ButtonDefaults.IconSize)
            Spacer(Modifier.width(ButtonDefaults.IconSpacing))
            Text("Hide")
        }
    }
}

internal fun selectionCount(matches: Int): String = when (matches) {
    0 -> "No matching items"
    1 -> "1 item selected"
    else -> "$matches matching items"
}

@Composable
private fun ResizeButton(modifier: Modifier, expand: Boolean, enabled: Boolean, click: () -> Unit) {
    val outer = Spacing.large
    val inner = Spacing.tight
    FilledTonalButton(
        onClick = click,
        enabled = enabled,
        modifier = modifier,
        shape = if (expand) Corners.leading(inner, outer) else Corners.leading(outer, inner),
        contentPadding = PaddingValues(horizontal = Spacing.hairline),
    ) {
        Icon(painterResource(if (expand) R.drawable.zap_expand else R.drawable.zap_shrink), null, Modifier.size(18.dp))
        Spacer(Modifier.width(Spacing.hairline))
        Text(if (expand) "Expand" else "Shrink", style = ArdiaType.footnote)
    }
}

internal fun selectedItemKind(tag: String): String = when (tag) {
    "button" -> "Button"
    "a" -> "Link"
    "img", "picture", "svg" -> "Image"
    "p", "span" -> "Text"
    "h1", "h2", "h3", "h4", "h5", "h6" -> "Heading"
    "div", "section" -> "Section"
    "li" -> "List item"
    "iframe" -> "Embedded content"
    else -> tag.take(32).replaceFirstChar { it.uppercase() }
}

internal fun browsingHint(state: ZapState): String = when {
    !state.reviewing -> "Tap an item on the page to select it."
    state.reviewUnavailable -> "Couldn’t load items. Clear all restores this site’s items."
    state.hidden.isEmpty() -> "No hidden items on this site."
    else -> "Tap to highlight. Tap × to restore."
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ColumnScope.BrowsingCard(state: ZapState, controller: ElementZapController) {
    val scheme = MaterialTheme.colorScheme
    val reviewing = state.reviewing
    val reduced = LocalReduceMotion.current
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text("Hide distractions", Modifier.weight(1f).alignByBaseline().padding(start = Spacing.hairline), style = ArdiaType.headline)
        if (state.canClear) {
            TextButton(onClick = controller::clearAll, enabled = !state.busy, modifier = Modifier.alignByBaseline()) {
                Text("Clear all")
            }
        }
    }
    Text(browsingHint(state), Modifier.padding(start = Spacing.hairline), style = ArdiaType.footnote, color = scheme.onSurfaceVariant)
    AnimatedVisibility(
        visible = reviewing && state.hidden.isNotEmpty(),
        modifier = Modifier.weight(1f, fill = false),
        enter = if (reduced) fadeIn(tween(0)) else fadeIn(tween(180)) + expandVertically(tween(220, easing = FastOutSlowInEasing)),
        exit = if (reduced) fadeOut(tween(0)) else fadeOut(tween(120)) + shrinkVertically(tween(180, easing = FastOutSlowInEasing)),
    ) {
        val listColors = ListItemDefaults.segmentedColors(
            containerColor = scheme.surfaceContainerLow,
            selectedContainerColor = scheme.primaryContainer,
            selectedContentColor = scheme.onPrimaryContainer,
        )
        LazyColumn(
            modifier = Modifier.fillMaxWidth().padding(top = Spacing.tight).heightIn(max = 220.dp)
                .animateContentSize(tween(if (reduced) 0 else 180, easing = FastOutSlowInEasing)),
            verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap),
        ) {
            itemsIndexed(state.hidden, key = { _, selector -> selector }) { index, selector ->
                SegmentedListItem(
                    selected = selector in state.highlighted,
                    enabled = !state.busy,
                    onClick = { controller.highlight(selector, reduced) },
                    modifier = if (reduced) Modifier else Modifier.animateItem(
                        fadeInSpec = tween(120),
                        placementSpec = tween(180, easing = FastOutSlowInEasing),
                        fadeOutSpec = tween(100),
                    ),
                    shapes = ListItemDefaults.segmentedShapes(index = index, count = state.hidden.size),
                    colors = listColors,
                    content = {
                        Text(
                            "Hidden item ${index + 1}",
                            style = ArdiaType.footnote,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    },
                    trailingContent = {
                        IconButton(
                            onClick = { controller.restore(selector) },
                            enabled = !state.busy,
                            modifier = Modifier.semantics { contentDescription = "Restore hidden item ${index + 1}" },
                        ) {
                            Symbol(ArdiaSymbols.xmark, size = 16.dp)
                        }
                    },
                )
            }
        }
    }
    Spacer(Modifier.height(Spacing.tight))
    Row(
        Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Spacing.tight),
    ) {
        FilledIconButton(
            onClick = controller::undo,
            enabled = !state.busy && state.history.isNotEmpty(),
            modifier = Modifier.size(48.dp).semantics { contentDescription = "Undo" },
        ) {
            Icon(painterResource(R.drawable.zap_undo), null, Modifier.size(20.dp))
        }
        FilledTonalButton(
            onClick = { controller.reviewHidden(!reviewing) },
            enabled = !state.busy && state.canReview,
            modifier = Modifier.weight(1f).heightIn(min = 48.dp).semantics { selected = reviewing },
            colors = if (reviewing) ButtonDefaults.buttonColors() else ButtonDefaults.filledTonalButtonColors(),
            contentPadding = PaddingValues(horizontal = Spacing.tight),
        ) {
            Text(if (state.reviewUnavailable) "Hidden items" else "Hidden items (${state.hidden.size})", Modifier.weight(1f, fill = false), maxLines = 1, overflow = TextOverflow.Ellipsis)
            Spacer(Modifier.width(Spacing.hairline))
            Symbol(if (reviewing) ArdiaSymbols.chevronDown else ArdiaSymbols.chevronUp, size = 18.dp)
        }
        FilledIconButton(
            onClick = controller::done,
            enabled = !state.busy,
            modifier = Modifier.size(48.dp).semantics { contentDescription = "Done" },
        ) {
            Symbol(ArdiaSymbols.checkmark, size = 20.dp)
        }
    }
}
