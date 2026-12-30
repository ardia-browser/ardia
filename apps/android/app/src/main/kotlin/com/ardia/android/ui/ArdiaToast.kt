package com.ardia.android.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.LocalMinimumInteractiveComponentSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.ardia.android.theme.MaterialType
import com.ardia.design.ArdiaSpring
import com.ardia.design.ArdiaSymbols
import com.ardia.design.Corners
import com.ardia.design.LocalArdiaDarkTheme
import com.ardia.design.LocalReduceMotion
import com.ardia.design.SwiftEasing
import com.ardia.design.ToastTokens
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

enum class ToastTone {
    Neutral,
    Warning,
}

enum class ToastLength(val durationMillis: Long) {
    Standard(2400L),
    Long(3200L),
}

enum class ToastOutcome {
    Success,
    Warning,
    Error,
}

@Immutable
data class ToastAction(
    val title: String,
    val perform: () -> Unit,
)

enum class ToastHoldReason {
    Drag,
    Lifecycle,
    WindowOccluded,
}

@Immutable
data class ArdiaToast(
    val key: String,
    val title: String,
    val detail: String? = null,
    val icon: ImageVector = ArdiaSymbols.checkmark,
    val tone: ToastTone = ToastTone.Neutral,
    val length: ToastLength = ToastLength.Standard,
    val action: ToastAction? = null,
    val outcome: ToastOutcome? = null,
) {
    val shownIcon: ImageVector
        get() = if (tone == ToastTone.Warning) ArdiaSymbols.exclamationmarkTriangleFill else icon

    val durationMillis: Long
        get() = if (action != null) ACTION_DURATION_MILLIS else length.durationMillis

    val announcement: String
        get() = if (detail.isNullOrBlank()) title else "$title, $detail"

    companion object {
        const val ACTION_DURATION_MILLIS = 5000L
    }
}

@Stable
class ToastCenter(
    private val scope: CoroutineScope,
    private val sleep: suspend (Long) -> Unit = { delay(it) },
    private val resolveTimeout: (Long, Boolean) -> Long = { base, _ -> base },
    private val onHaptic: (ToastOutcome) -> Unit = {},
) {
    var current by mutableStateOf<ArdiaToast?>(null)
        private set

    var isHeld by mutableStateOf(false)
        private set

    var generation by mutableIntStateOf(0)
        private set

    internal var sheetOwner by mutableStateOf<Any?>(null)

    private val queue = ArrayDeque<ArdiaToast>()
    private val holds = mutableSetOf<ToastHoldReason>()
    private var timer: Job? = null

    fun show(toast: ArdiaToast) {
        val active = current
        if (active == null) {
            present(toast, isUpdate = false)
            return
        }
        if (active.key == toast.key) {
            present(toast, isUpdate = true)
            return
        }
        if (toast.action != null && active.action == null) {
            queue.removeAll { it.key == toast.key }
            queue.addFirst(active)
            present(toast, isUpdate = false)
            return
        }
        val queuedIndex = queue.indexOfFirst { it.key == toast.key }
        if (queuedIndex >= 0) {
            if ((queue[queuedIndex].action == null) == (toast.action == null)) {
                queue[queuedIndex] = toast
                return
            }
            queue.removeAt(queuedIndex)
        }
        if (toast.action != null) {
            val insertAt = queue.indexOfFirst { it.action == null }
            if (insertAt >= 0) queue.add(insertAt, toast) else queue.addLast(toast)
        } else {
            queue.addLast(toast)
        }
    }

    fun dismiss(expectedGeneration: Int? = null) {
        if (expectedGeneration != null && generation != expectedGeneration) return
        timer?.cancel()
        timer = null
        holds.remove(ToastHoldReason.Drag)
        isHeld = holds.isNotEmpty()
        advance()
    }

    fun dismiss(key: String) {
        if (current?.key == key) {
            dismiss()
            return
        }
        queue.removeAll { it.key == key }
    }

    fun hold(reason: ToastHoldReason = ToastHoldReason.Drag) {
        holds.add(reason)
        isHeld = true
        timer?.cancel()
        timer = null
    }

    fun release(reason: ToastHoldReason = ToastHoldReason.Drag) {
        if (!holds.remove(reason)) return
        isHeld = holds.isNotEmpty()
        if (!isHeld && current != null) startTimer()
    }

    fun runAction(expectedGeneration: Int? = null) {
        if (expectedGeneration != null && generation != expectedGeneration) return
        val action = current?.action ?: return
        dismiss()
        action.perform()
    }

    private fun present(toast: ArdiaToast, isUpdate: Boolean) {
        current = toast
        generation += 1
        val outcome = toast.outcome
        if (outcome != null && !isUpdate) onHaptic(outcome)
        if (!isHeld) startTimer()
    }

    private fun advance() {
        val next = queue.removeFirstOrNull()
        if (next != null) {
            present(next, isUpdate = false)
        } else {
            current = null
        }
    }

    private fun startTimer() {
        timer?.cancel()
        val toast = current ?: return
        val expected = generation
        val timeout = resolveTimeout(toast.durationMillis, toast.action != null)
        timer = scope.launch {
            sleep(timeout)
            if (generation != expected || isHeld) return@launch
            timer = null
            advance()
        }
    }
}

val LocalToastCenter = staticCompositionLocalOf<ToastCenter?> { null }

internal fun toastShouldDismiss(
    translationPx: Float,
    projectedPx: Float,
    distancePx: Float,
    projectionPx: Float,
): Boolean = translationPx > distancePx || projectedPx > projectionPx

internal fun toastDragOffset(rawTranslationPx: Float): Float =
    if (rawTranslationPx < 0f) rawTranslationPx * ToastTokens.upwardResistance else rawTranslationPx

internal fun noticeToToast(text: String): ArdiaToast {
    val lower = text.lowercase()
    val warning = lower.contains("couldn’t") ||
        lower.contains("couldn't") ||
        lower.contains("can’t") ||
        lower.contains("can't") ||
        lower.contains("unavailable") ||
        lower.contains("no app") ||
        lower.contains("isn’t") ||
        lower.contains("isn't") ||
        lower.contains("failed")
    if (warning) {
        return ArdiaToast(
            key = "notice:$text",
            title = text,
            tone = ToastTone.Warning,
            length = if (text.length > 44) ToastLength.Long else ToastLength.Standard,
            outcome = ToastOutcome.Warning,
        )
    }
    val icon = when {
        lower.contains("copied") -> ArdiaSymbols.link
        lower.contains("downloaded") -> ArdiaSymbols.arrowDownCircleFill
        lower.contains("no open tabs") -> ArdiaSymbols.squareOnSquare
        lower.contains("new tab") -> ArdiaSymbols.plus
        lower.contains("cleared") || lower.contains("removed") -> ArdiaSymbols.trash
        lower.contains("queued for") || lower.contains("tab from") || lower.contains("tabs from") -> ArdiaSymbols.arrowUpForwardSquare
        else -> ArdiaSymbols.checkmark
    }
    return ArdiaToast(
        key = "notice:$text",
        title = text,
        icon = icon,
        tone = ToastTone.Neutral,
        length = if (text.length > 44) ToastLength.Long else ToastLength.Standard,
        outcome = ToastOutcome.Success,
    )
}

private val ToastLayoutSpring = ArdiaSpring(response = 0.26f, dampingFraction = 1f)
private val ToastHandoffSpring = ArdiaSpring(response = 0.3f, dampingFraction = 1f)

@Composable
fun rememberToastCenter(): ToastCenter {
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val accessibility = LocalAccessibilityManager.current
    val latestHaptics by rememberUpdatedState(haptics)
    val latestAccessibility by rememberUpdatedState(accessibility)
    return remember(scope) {
        ToastCenter(
            scope = scope,
            resolveTimeout = { base, hasAction ->
                latestAccessibility?.calculateRecommendedTimeoutMillis(
                    originalTimeoutMillis = base,
                    containsIcons = true,
                    containsText = true,
                    containsControls = hasAction,
                ) ?: base
            },
            onHaptic = { outcome ->
                val type = when (outcome) {
                    ToastOutcome.Success -> HapticFeedbackType.TextHandleMove
                    ToastOutcome.Warning, ToastOutcome.Error -> HapticFeedbackType.LongPress
                }
                latestHaptics.performHapticFeedback(type)
            },
        )
    }
}

@Composable
fun ArdiaToastHost(
    center: ToastCenter,
    bottomAnchor: Dp,
    modifier: Modifier = Modifier,
) {
    val density = LocalDensity.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val windowFocused = LocalWindowInfo.current.isWindowFocused || center.sheetOwner != null
    val imeBottomPx = WindowInsets.ime.getBottom(density)
    val navBottomPx = WindowInsets.navigationBars.getBottom(density)
    val statusTopPx = WindowInsets.statusBars.getTop(density)
    val keyboardHeightDp = with(density) { (imeBottomPx - navBottomPx).coerceAtLeast(0).toDp() }
    val statusTopDp = with(density) { statusTopPx.toDp() }
    val navBottomDp = with(density) { navBottomPx.toDp() }
    var keyboardWasUpOnArrival by remember { mutableStateOf(false) }
    LaunchedEffect(center.generation) {
        keyboardWasUpOnArrival = keyboardHeightDp > 0.dp
    }

    LaunchedEffect(center, windowFocused) {
        if (windowFocused) {
            center.release(ToastHoldReason.WindowOccluded)
        } else {
            center.hold(ToastHoldReason.WindowOccluded)
        }
    }

    DisposableEffect(lifecycleOwner, center) {
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_RESUME -> center.release(ToastHoldReason.Lifecycle)
                Lifecycle.Event.ON_PAUSE -> center.hold(ToastHoldReason.Lifecycle)
                else -> Unit
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
            center.release(ToastHoldReason.Lifecycle)
            center.release(ToastHoldReason.WindowOccluded)
        }
    }

    if (center.sheetOwner != null) return

    val placeAtTop = keyboardWasUpOnArrival && keyboardHeightDp > 0.dp
    val bottomPadding = if (keyboardHeightDp > 0.dp) {
        maxOf(navBottomDp + bottomAnchor, navBottomDp + keyboardHeightDp + ToastTokens.barGap)
    } else {
        navBottomDp + bottomAnchor
    }

    Box(
        modifier = modifier.fillMaxSize(),
        contentAlignment = if (placeAtTop) Alignment.TopCenter else Alignment.BottomCenter,
    ) {
        AnimatedToast(
            center = center,
            visibility = rememberToastVisibility(center),
            placeAtTop = placeAtTop,
            modifier = Modifier
                .widthIn(max = 640.dp)
                .fillMaxWidth()
                .padding(horizontal = Bar.edge)
                .padding(
                    top = if (placeAtTop) statusTopDp + ToastTokens.keyboardTopGap else 0.dp,
                    bottom = if (placeAtTop) 0.dp else bottomPadding,
                ),
        )
    }
}

@Composable
internal fun rememberToastVisibility(center: ToastCenter): MutableTransitionState<Boolean> =
    remember(center) { MutableTransitionState(false) }.apply { targetState = center.current != null }

@Composable
internal fun AnimatedToast(
    center: ToastCenter,
    visibility: MutableTransitionState<Boolean>,
    placeAtTop: Boolean,
    modifier: Modifier,
) {
    val density = LocalDensity.current
    val reduceMotion = LocalReduceMotion.current
    var displayed by remember(center) { mutableStateOf<Pair<ArdiaToast, Int>?>(null) }
    val current = center.current
    if (current != null) displayed = current to center.generation
    val enterOffsetPx = with(density) { ToastTokens.enterOffset.toPx().roundToInt() }
    val exitDropPx = with(density) { ToastTokens.exitDrop.toPx().roundToInt() }
    val enterTransition = if (reduceMotion) {
        fadeIn(tween(150, easing = SwiftEasing.easeOut))
    } else {
        slideInVertically(ToastLayoutSpring.spec()) { if (placeAtTop) -enterOffsetPx else enterOffsetPx } +
            scaleIn(
                animationSpec = ToastLayoutSpring.spec(),
                initialScale = ToastTokens.enterScale,
                transformOrigin = TransformOrigin(0.5f, if (placeAtTop) 0f else 1f),
            ) +
            fadeIn(tween(150, easing = SwiftEasing.easeOut))
    }
    val exitTransition = if (reduceMotion) {
        fadeOut(tween(150, easing = SwiftEasing.easeOut))
    } else {
        slideOutVertically(ToastLayoutSpring.spec()) { if (placeAtTop) -exitDropPx else exitDropPx } +
            fadeOut(tween(140, easing = SwiftEasing.easeOut))
    }

    AnimatedVisibility(
        visibleState = visibility,
        enter = enterTransition,
        exit = exitTransition,
        modifier = modifier,
    ) {
        displayed?.let { (toast, generation) -> HostedToast(center, toast, generation) }
    }
}

@Composable
fun ArdiaToastCard(
    toast: ArdiaToast,
    modifier: Modifier = Modifier,
    generation: Int = 0,
    corner: Dp = ToastTokens.defaultCorner,
    onAction: ((Int) -> Unit)? = null,
    onDismiss: ((Int) -> Unit)? = null,
    onHold: (() -> Unit)? = null,
    onRelease: (() -> Unit)? = null,
) {
    val dark = LocalArdiaDarkTheme.current
    val scheme = MaterialTheme.colorScheme
    val reduceMotion = LocalReduceMotion.current
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val dragOffset = remember(toast.key) { Animatable(0f) }
    val outerShape = Corners.of(corner)
    val plateColor = scheme.surfaceContainerHigh
    val textColor = scheme.onSurface
    val detailColor = scheme.onSurfaceVariant
    val distancePx = with(density) { ToastTokens.dismissDistance.toPx() }
    val projectionPx = with(density) { ToastTokens.dismissProjection.toPx() }
    val latestGeneration by rememberUpdatedState(generation)
    val latestOnDismiss by rememberUpdatedState(onDismiss)
    val latestOnHold by rememberUpdatedState(onHold)
    val latestOnRelease by rememberUpdatedState(onRelease)

    val dragModifier = if (onDismiss != null) {
        Modifier.pointerInput(toast.key, distancePx, projectionPx) {
            var totalY = 0f
            var dragging = false
            val tracker = VelocityTracker()
            try {
                detectVerticalDragGestures(
                    onDragStart = {
                        totalY = 0f
                        dragging = true
                        tracker.resetTracking()
                        latestOnHold?.invoke()
                    },
                    onDragEnd = {
                        dragging = false
                        val velocity = tracker.calculateVelocity().y
                        val projected = velocity * ToastTokens.projectionFactor
                        if (toastShouldDismiss(totalY, projected, distancePx, projectionPx)) {
                            latestOnDismiss?.invoke(latestGeneration)
                        } else {
                            scope.launch {
                                val spec = if (reduceMotion) tween<Float>(150, easing = SwiftEasing.easeOut) else ToastHandoffSpring.spec<Float>()
                                dragOffset.animateTo(0f, spec)
                            }
                            latestOnRelease?.invoke()
                        }
                        totalY = 0f
                    },
                    onDragCancel = {
                        dragging = false
                        totalY = 0f
                        scope.launch {
                            val spec = if (reduceMotion) tween<Float>(150, easing = SwiftEasing.easeOut) else ToastHandoffSpring.spec<Float>()
                            dragOffset.animateTo(0f, spec)
                        }
                        latestOnRelease?.invoke()
                    },
                ) { change, dragAmount ->
                    change.consume()
                    totalY += dragAmount
                    tracker.addPosition(change.uptimeMillis, Offset(0f, totalY))
                    scope.launch { dragOffset.snapTo(toastDragOffset(totalY)) }
                }
            } finally {
                if (dragging) latestOnRelease?.invoke()
            }
        }
    } else {
        Modifier
    }

    Box(
        modifier = modifier
            .graphicsLayer { translationY = dragOffset.value }
            .lifted(ToastTokens.shadowElevation, outerShape)
            .clip(outerShape)
            .background(plateColor, outerShape)
            .then(dragModifier)
            .heightIn(min = ToastTokens.minHeight),
        contentAlignment = Alignment.CenterStart,
    ) {
        AnimatedContent(
            targetState = toast to generation,
            contentKey = { (item, gen) -> if (item.action != null) "${item.key}#$gen" else item.key },
            transitionSpec = {
                fadeIn(tween(150, easing = SwiftEasing.easeInOut)) togetherWith fadeOut(tween(150, easing = SwiftEasing.easeInOut))
            },
            label = "toastCardContent",
        ) { (item, itemGeneration) ->
            val iconTint = if (item.tone == ToastTone.Warning) scheme.error else scheme.onSurfaceVariant
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(
                        start = ToastTokens.horizontalPadding + 2.dp,
                        end = if (item.action != null) ToastTokens.padding else ToastTokens.horizontalPadding + 2.dp,
                        top = ToastTokens.padding,
                        bottom = ToastTokens.padding,
                    )
                    .semantics(mergeDescendants = true) {
                        liveRegion = LiveRegionMode.Polite
                        contentDescription = item.announcement
                        val actions = buildList {
                            val toastAction = item.action
                            if (toastAction != null && onAction != null) {
                                add(CustomAccessibilityAction(toastAction.title) { onAction(itemGeneration); true })
                            }
                            if (onDismiss != null) {
                                add(CustomAccessibilityAction("Dismiss") { onDismiss(itemGeneration); true })
                            }
                        }
                        if (actions.isNotEmpty()) customActions = actions
                    },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(ToastTokens.spacing),
            ) {
                Symbol(item.shownIcon, size = ToastTokens.iconSize, tint = iconTint)
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(ToastTokens.textSpacing),
                ) {
                    Text(
                        text = item.title,
                        style = MaterialType.titleSmall,
                        color = textColor,
                        maxLines = 3,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (!item.detail.isNullOrBlank()) {
                        Text(
                            text = item.detail,
                            style = MaterialType.bodySmall,
                            color = detailColor,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                val action = item.action
                if (action != null) {
                    CompositionLocalProvider(LocalMinimumInteractiveComponentSize provides Dp.Unspecified) {
                        FilledTonalButton(
                            onClick = { onAction?.invoke(itemGeneration) ?: action.perform() },
                            contentPadding = PaddingValues(
                                horizontal = ToastTokens.actionHorizontalPadding,
                                vertical = ToastTokens.actionVerticalPadding,
                            ),
                            modifier = Modifier.defaultMinSize(minWidth = 1.dp, minHeight = ToastTokens.actionMinHeight),
                        ) {
                            Text(
                                text = action.title,
                                style = MaterialType.labelMedium,
                                maxLines = 1,
                            )
                        }
                    }
                }
            }
        }
    }
}
