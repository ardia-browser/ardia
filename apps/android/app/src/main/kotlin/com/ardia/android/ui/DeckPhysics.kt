package com.ardia.android.ui

import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.tween
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Constraints
import com.ardia.design.ArdiaSpring
import com.ardia.design.SwiftEasing
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt

fun Modifier.layoutWidth(width: () -> Float): Modifier = layout { measurable, constraints ->
    val shown = width().roundToInt().coerceIn(0, constraints.maxWidth)
    val placeable = measurable.measure(Constraints(minWidth = shown, maxWidth = shown, minHeight = constraints.minHeight, maxHeight = constraints.maxHeight))
    layout(shown, placeable.height) { placeable.place(0, 0) }
}

object DeckPhysics {
    const val PROJECTION = 0.48f
    const val MAX_CARDS = 8f
    const val MOUNT_REACH = 9
    const val EDGE_EXPONENT = 0.7f
    const val EDGE_SHARE = 0.35f
    const val REDUCED_SETTLE_MILLIS = 150

    val settleSpring = ArdiaSpring(response = 0.26f, dampingFraction = 1f)

    fun rubberBand(scroll: Float, count: Int): Float {
        val upper = max(count - 1, 0).toFloat()
        return when {
            scroll < 0f -> -(-scroll).pow(EDGE_EXPONENT) * EDGE_SHARE
            scroll > upper -> upper + (scroll - upper).pow(EDGE_EXPONENT) * EDGE_SHARE
            else -> scroll
        }
    }

    fun scrollDuringDrag(start: Float, dx: Float, spacing: Float, count: Int): Float =
        rubberBand(start - dx / max(spacing, 1f), count)

    fun settleTarget(scroll: Float, velocity: Float, spacing: Float, count: Int): Int {
        if (count <= 0) return 0
        val travel = (velocity / max(spacing, 1f) * PROJECTION).coerceIn(-MAX_CARDS, MAX_CARDS)
        return min(max((scroll - travel).roundToInt(), 0), count - 1)
    }

    fun settleVelocity(velocity: Float, spacing: Float, remaining: Float): Float =
        BrowserMotion.landingVelocity(-velocity / max(spacing, 1f), remaining, settleSpring.stiffness)

    fun mounted(relative: Float, leading: Float, width: Float): Boolean = relative > -MOUNT_REACH && leading < width

    fun settleSpec(reduceMotion: Boolean): AnimationSpec<Float> =
        if (reduceMotion) tween(REDUCED_SETTLE_MILLIS, easing = SwiftEasing.easeOut) else settleSpring.spec(visibilityThreshold = 0.0005f)
}

data class DeckMove(val id: String, val before: String?)

object DeckReorder {
    fun move(id: String, over: String, order: List<String>): DeckMove? {
        if (id == over) return null
        val from = order.indexOf(id)
        val to = order.indexOf(over)
        if (from < 0 || to < 0) return null
        return if (to > from) {
            DeckMove(id, order.getOrNull(to + 1))
        } else {
            DeckMove(id, over)
        }
    }

    fun groupedMove(
        id: String,
        over: String,
        display: List<String>,
        backing: List<String>,
        groupOf: (String) -> String?,
    ): DeckMove? {
        if (id == over) return null
        val from = display.indexOf(id)
        val to = display.indexOf(over)
        if (from < 0 || to < 0) return null
        val desired = display.filter { it != id }.toMutableList().apply { add(to, id) }
        if (display.toSet() != backing.toSet()) {
            return DeckMove(id, desired.getOrNull(desired.indexOf(id) + 1))
        }
        if (project(backing, groupOf) == desired) return null
        val without = backing.filter { it != id }
        val current = backing.indexOf(id)
        val candidates = (0..without.size).sortedBy { kotlin.math.abs(it - current) }
        for (k in candidates) {
            val candidate = without.toMutableList().apply { add(k, id) }
            if (project(candidate, groupOf) == desired) return DeckMove(id, without.getOrNull(k))
        }
        val desiredIndex = desired.indexOf(id)
        var best: Int? = null
        var bestScore: Triple<Int, Int, Int>? = null
        for (k in candidates) {
            val projected = project(without.toMutableList().apply { add(k, id) }, groupOf)
            val afterTarget = if (projected.indexOf(id) == projected.indexOf(over) + 1) 0 else 1
            val score = Triple(afterTarget, kotlin.math.abs(projected.indexOf(id) - desiredIndex), kotlin.math.abs(k - current))
            val incumbent = bestScore
            if (incumbent == null || score.first < incumbent.first ||
                (score.first == incumbent.first && (score.second < incumbent.second ||
                    (score.second == incumbent.second && score.third < incumbent.third)))
            ) {
                best = k
                bestScore = score
            }
        }
        return DeckMove(id, without.getOrNull(best ?: return null))
    }

    private fun project(order: List<String>, groupOf: (String) -> String?): List<String> {
        val out = ArrayList<String>(order.size)
        val seen = HashSet<String>()
        for (tabId in order) {
            val group = groupOf(tabId)
            if (group == null) {
                out.add(tabId)
            } else if (seen.add(group)) {
                for (member in order) {
                    if (groupOf(member) == group) out.add(member)
                }
            }
        }
        return out
    }

    fun restore(id: String, order: List<String>, original: List<String>): DeckMove? {
        val at = original.indexOf(id)
        if (at < 0 || id !in order) return null
        val later = original.subList(at + 1, original.size).firstOrNull { it != id && it in order }
        val current = order.indexOf(id)
        val currentNext = order.getOrNull(current + 1)
        if (later == currentNext) return null
        return DeckMove(id, later)
    }
}

class SelectionHapticGate(private val nowMs: () -> Long) {
    private var lastFiredAt = Long.MIN_VALUE

    fun tryFire(): Boolean {
        val now = nowMs()
        if (lastFiredAt != Long.MIN_VALUE && now - lastFiredAt < SELECTION_MIN_INTERVAL_MS) return false
        lastFiredAt = now
        return true
    }

    companion object {
        const val SELECTION_MIN_INTERVAL_MS = 35L
    }
}
