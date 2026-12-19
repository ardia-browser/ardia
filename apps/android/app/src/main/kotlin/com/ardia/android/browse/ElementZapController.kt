package com.ardia.android.browse

import android.webkit.WebView
import com.ardia.browser.BrowserUrl
import com.ardia.browser.Page
import com.ardia.mobile.HiddenElements
import java.util.WeakHashMap
import kotlin.coroutines.resume
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONObject

sealed interface ZapChange {
    data class Hidden(val selector: String) : ZapChange
    data class Cleared(val selectors: List<String>) : ZapChange
}

data class ZapState(
    val host: String,
    val selector: String? = null,
    val matches: Int = 0,
    val selectedNode: ZapNode? = null,
    val canWider: Boolean = false,
    val canNarrower: Boolean = false,
    val hidden: List<String> = emptyList(),
    val rulesLoaded: Boolean = false,
    val busy: Boolean = false,
    val reviewUnavailable: Boolean = false,
    val reviewing: Boolean = false,
    val highlighted: Set<String> = emptySet(),
    val history: List<ZapChange> = emptyList(),
) {
    val canReview get() = hidden.isNotEmpty() || reviewUnavailable
    val canClear get() = reviewing && canReview
    val concealed get() = hidden.filterNot { it in highlighted }

    fun toggleHighlight(item: String): ZapState {
        if (!reviewing || busy || selector != null || item !in hidden) return this
        return copy(highlighted = if (item in highlighted) highlighted - item else highlighted + item)
    }

    fun onReadFailure(knownCount: Int): ZapState =
        if (rulesLoaded) this else copy(reviewUnavailable = knownCount > 0 || history.lastOrNull() is ZapChange.Hidden)

    fun withHidden(items: List<String>) = copy(
        rulesLoaded = true,
        hidden = items,
        reviewUnavailable = false,
        reviewing = reviewing && items.isNotEmpty(),
        highlighted = highlighted.intersect(items.toSet()),
    )

    fun record(change: ZapChange): ZapState {
        val items = when (change) {
            is ZapChange.Hidden -> (hidden + change.selector).distinct()
            is ZapChange.Cleared -> hidden - change.selectors.toSet()
        }
        return (if (rulesLoaded) withHidden(items) else this).copy(history = history + change)
    }

    fun afterUndo(): ZapState {
        val items = when (val change = history.lastOrNull() ?: return this) {
            is ZapChange.Hidden -> hidden - change.selector
            is ZapChange.Cleared -> (hidden + change.selectors).distinct()
        }
        return (if (rulesLoaded) withHidden(items) else this).copy(history = history.dropLast(1))
    }
}

internal class InterruptedRestore(val host: String, val selectors: List<String>, val sequence: Long)

class ElementZapController(private val browser: Browser, private val scope: CoroutineScope) {
    private val elements: HiddenElements by lazy { browser.store.core.hiddenElements() }
    private val stateFlow = MutableStateFlow<ZapState?>(null)
    val state: StateFlow<ZapState?> = stateFlow.asStateFlow()
    private val countsFlow = MutableStateFlow<Map<String, Int>>(emptyMap())
    val hiddenCounts: StateFlow<Map<String, Int>> = countsFlow.asStateFlow()

    private val interrupted = MutableStateFlow<InterruptedRestore?>(null)
    internal val interruptedRestore = interrupted.asStateFlow()

    private var session: ZapSession? = null
    private var page: Page? = null
    private var polling: Job? = null
    private var revision = 0
    private var selectionEpoch = 0L
    private val writeSequences = mutableMapOf<String, Long>()

    private fun committedWrite(host: String) {
        if (interrupted.value?.host == host) interrupted.value = null
        writeSequences[host] = (writeSequences[host] ?: 0L) + 1
    }

    private fun showing(target: Page, host: String): Boolean =
        browser.shownPage.value === target && hostOf(target.state.value.url) == host

    @OptIn(ExperimentalCoroutinesApi::class)
    fun watch() {
        scope.launch {
            browser.shownPage
                .flatMapLatest { shown -> shown?.state?.map { Triple(shown, it.url, it.loadCompletions) } ?: emptyFlow() }
                .distinctUntilChanged()
                .collect { (shown, url, _) ->
                    val zapping = page
                    if (zapping != null && (shown !== zapping || hostOf(url) != session?.host)) done()
                    if (page === shown && browser.shownPage.value === shown && session?.host == hostOf(shown.state.value.url)) {
                        selectionEpoch++
                        session?.let { it.pick(emptyList()); publish(it, 0) }
                        revision++
                        evaluate(shown, ZapScripts.picker) {}
                        clearHighlights()
                    }
                    applyStored(shown)
                }
        }
    }

    fun hostOf(url: String?): String? = url?.takeIf(BrowserUrl::isWeb)?.let(BrowserUrl::host)?.let(NightShadeController::siteOf)

    suspend fun refreshCount(host: String?): Int {
        val site = host?.let(NightShadeController::siteOf) ?: return 0
        val sequence = writeSequences[site]
        val count = try {
            elements.list(site).size
        } catch (error: kotlinx.coroutines.CancellationException) {
            throw error
        } catch (_: Exception) {
            return countsFlow.value[site] ?: 0
        }
        if (sequence != writeSequences[site]) return countsFlow.value[site] ?: 0
        countsFlow.value = countsFlow.value + (site to count)
        return count
    }

    fun start(target: Page, host: String, review: Boolean = false) {
        if (!showing(target, host)) return
        done()
        page = target
        session = ZapSession(host)
        stateFlow.value = ZapState(host, reviewing = review)
        scope.launch { applyStored(target) }
        evaluate(target, ZapScripts.picker) {}
        polling = scope.launch {
            while (isActive && page === target) {
                delay(POLL_MILLIS)
                val epoch = selectionEpoch
                val raw = evaluateNow(target, ZapScripts.POLL) ?: continue
                if (isActive && page === target && epoch == selectionEpoch && showing(target, host)) picked(target, raw)
            }
        }
    }

    fun wider() = remark { it.wider() }

    fun narrower() = remark { it.narrower() }

    fun cancelSelection() {
        if (state.value?.busy == true) return
        val current = session ?: return
        selectionEpoch++
        revision++
        current.pick(emptyList())
        page?.let { evaluate(it, ZapScripts.mark(null)) {} }
        publish(current, 0)
    }

    fun hide() {
        val current = session ?: return
        val target = page ?: return
        val selector = current.selector ?: return
        if (state.value?.selector != selector) return
        mutate(current, target) {
            selectionEpoch++
            elements.add(current.host, selector)
            committedWrite(current.host)
            if (session !== current || hostOf(target.state.value.url) != current.host) return@mutate emptyList()
            stateFlow.value = state.value?.let { if (selector in it.hidden) it else it.record(ZapChange.Hidden(selector)) }
            current.pick(emptyList())
            revision++
            evaluate(target, ZapScripts.mark(null)) {}
            publish(current, 0)
            val particles = withTimeoutOrNull(500L) { evaluateNow(target, ZapScripts.dissolve(selector)) }
            if ((particles?.toIntOrNull() ?: 0) > 0) delay(95L)
            emptyList()
        }
    }

    fun undo() {
        val current = session ?: return
        val target = page ?: return
        val change = state.value?.history?.lastOrNull() ?: return
        mutate(current, target) {
            when (change) {
                is ZapChange.Hidden -> elements.remove(current.host, change.selector)
                is ZapChange.Cleared -> elements.restoreForHost(current.host, change.selectors)
            }
            committedWrite(current.host)
            if (session === current) stateFlow.value = state.value?.afterUndo()
            emptyList()
        }
    }

    fun restore(selector: String) {
        val current = session ?: return
        val target = page ?: return
        if (state.value?.hidden?.contains(selector) != true) return
        mutate(current, target) {
            val removed = elements.remove(current.host, selector)
            committedWrite(current.host)
            if (removed) listOf(selector) else emptyList()
        }
    }

    fun clearAll() {
        val current = session ?: return
        val target = page ?: return
        val model = state.value ?: return
        if (!model.canClear) return
        mutate(current, target) {
            val deleted = elements.takeForHost(current.host)
            committedWrite(current.host)
            if (session === current) stateFlow.value = state.value?.withHidden(emptyList())
            deleted
        }
    }

    private fun mutate(current: ZapSession, target: Page, action: suspend () -> List<String>) {
        val before = state.value ?: return
        if (before.busy) return
        stateFlow.value = before.copy(busy = true)
        scope.launch {
            try {
                if (session !== current || page !== target || !showing(target, current.host)) return@launch
                val removed = action()
                val sequence = writeSequences.getValue(current.host)
                if (removed.isNotEmpty() && session === current) {
                    stateFlow.value = state.value?.record(ZapChange.Cleared(removed))
                }
                reconcile(current.host, current)
                if (removed.isNotEmpty() && (session !== current || !showing(target, current.host)) &&
                    sequence == writeSequences[current.host]
                ) {
                    interrupted.value = InterruptedRestore(current.host, removed, sequence)
                }
            } catch (error: kotlinx.coroutines.CancellationException) {
                throw error
            } catch (_: Exception) {
                browser.notice("Couldn't update hidden items")
            } finally {
                if (session === current) stateFlow.value = state.value?.copy(busy = false)
            }
        }
    }

    private suspend fun reconcile(host: String, committed: ZapSession? = null) {
        val shown = browser.shownPage.value
        if (shown != null && showing(shown, host)) applyStored(shown, committed)
        else refreshCount(host)
    }

    internal fun finishRestoreNotice(edit: InterruptedRestore, undo: Boolean) {
        if (!interrupted.compareAndSet(edit, null) || !undo) return
        scope.launch {
            if (writeSequences[edit.host] != edit.sequence) return@launch
            try {
                elements.restoreForHost(edit.host, edit.selectors)
                committedWrite(edit.host)
                reconcile(edit.host)
            } catch (error: kotlinx.coroutines.CancellationException) {
                throw error
            } catch (_: Exception) {
                browser.notice("Couldn't undo the restore")
            }
        }
    }

    fun done() {
        revision++
        polling?.cancel()
        polling = null
        clearHighlights()
        page?.let { evaluate(it, ZapScripts.STOP) {} }
        page = null
        session = null
        stateFlow.value = null
    }

    fun reviewHidden(review: Boolean) {
        val model = state.value ?: return
        if (model.busy || model.reviewing == review || model.selector != null || (review && !model.canReview)) return
        stateFlow.value = model.copy(reviewing = review)
        if (!review) clearHighlights()
    }

    fun highlight(selector: String, reduced: Boolean) {
        val target = page ?: return
        val model = state.value ?: return
        val next = model.toggleHighlight(selector)
        if (next === model || hostOf(target.state.value.url) != model.host) return
        stateFlow.value = next
        render(target, next, selector.takeIf { it in next.highlighted }, reduced)
    }

    private fun clearHighlights() {
        val model = state.value ?: return
        val target = page ?: return
        if (model.highlighted.isEmpty()) return
        val next = model.copy(highlighted = emptySet())
        stateFlow.value = next
        if (hostOf(target.state.value.url) == model.host) render(target, next)
    }

    private fun render(target: Page, model: ZapState, focus: String? = null, reduced: Boolean = false) {
        val script = buildString {
            append(ZapScripts.hide(model.concealed))
            append(";").append(ZapScripts.mark(model.highlighted.joinToString(",")))
            if (focus != null) append(";").append(ZapScripts.focus(focus, reduced))
        }
        evaluate(target, script) {
            if (focus != null && it == "0" && state.value === model) browser.notice("Item not on this page")
        }
    }

    private suspend fun applyStored(target: Page, committed: ZapSession? = null) {
        val host = hostOf(target.state.value.url) ?: return
        val sequence = writeSequences[host]
        val selectors = try {
            elements.list(host).map { it.selector }.filter(ZapSelector::isClean)
        } catch (error: kotlinx.coroutines.CancellationException) {
            throw error
        } catch (_: Exception) {
            if (sequence != writeSequences[host] || !showing(target, host) || page !== target || session?.host != host) return
            val model = state.value ?: return
            stateFlow.value = model.onReadFailure(countsFlow.value[host] ?: 0)
            if (committed == null || session !== committed) return
            browser.notice("Changes saved. Couldn't reload hidden items")
            if (!model.rulesLoaded) return
            model.hidden.filter(ZapSelector::isClean)
        }
        if (sequence != writeSequences[host] || !showing(target, host)) return
        countsFlow.value = countsFlow.value + (host to selectors.size)
        val model = state.value
        if (page === target && model?.host == host) {
            val next = model.withHidden(selectors)
            stateFlow.value = next
            if (model.highlighted.isNotEmpty() || (committed != null && session === committed && model.selector == null)) return render(target, next)
        }
        evaluate(target, ZapScripts.hide(selectors)) {}
    }

    private fun picked(target: Page, raw: String) {
        val current = session ?: return
        val json = runCatching { JSONObject(raw) }.getOrNull() ?: return
        val chain = json.optJSONArray("chain") ?: return
        if (state.value?.busy == true) return
        val nodes = (0 until chain.length()).mapNotNull { index ->
            val node = chain.optJSONObject(index) ?: return@mapNotNull null
            val classes = node.optJSONArray("classes")
            ZapNode(
                tag = node.optString("tag"),
                id = node.optString("id"),
                classes = if (classes == null) emptyList() else (0 until classes.length()).map(classes::optString),
                label = node.optString("label").take(100),
                nth = node.optInt("nth", 1),
            )
        }
        clearHighlights()
        current.pick(nodes)
        mark(target, current)
    }

    private fun remark(change: (ZapSession) -> String?) {
        val current = session ?: return
        val target = page ?: return
        change(current)
        mark(target, current)
    }

    private fun mark(target: Page, current: ZapSession) {
        val request = ++revision
        val selector = current.selector
        val script = if (selector == null) ZapScripts.mark(null) else ZapScripts.markSelection(selector, current.depth)
        evaluate(target, script) { result ->
            if (revision == request) publish(current, result?.toIntOrNull() ?: 0)
        }
    }

    private fun publish(current: ZapSession, matches: Int) {
        if (session !== current) return
        stateFlow.value = state.value?.copy(
            selector = current.selector,
            matches = matches,
            selectedNode = current.selectedNode,
            canWider = current.canWider,
            canNarrower = current.canNarrower,
        )
    }

    private fun evaluate(target: Page, script: String, then: (String?) -> Unit) {
        val web = target.view.value as? WebView ?: return then(null)
        web.evaluateJavascript(script) { then(it?.takeIf { value -> value != "null" }) }
    }

    private suspend fun evaluateNow(target: Page, script: String): String? = suspendCancellableCoroutine { continuation ->
        evaluate(target, script) { if (continuation.isActive) continuation.resume(it) }
    }

    companion object {
        private const val POLL_MILLIS = 200L
        private val controllers = WeakHashMap<Browser, ElementZapController>()

        fun of(browser: Browser): ElementZapController = synchronized(controllers) {
            controllers.getOrPut(browser) {
                ElementZapController(browser, CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)).also { it.watch() }
            }
        }
    }
}
