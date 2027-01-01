package com.ardia.android.browse

import android.webkit.WebView
import com.ardia.browser.BrowserUrl
import com.ardia.browser.Page
import com.ardia.mobile.CoreException
import com.ardia.mobile.HiddenElements
import java.util.WeakHashMap
import kotlin.coroutines.resume
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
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
    val confirmClear: Boolean = false,
    val reviewUnavailable: Boolean = false,
    val reviewing: Boolean = false,
    val highlighted: Set<String> = emptySet(),
    val history: List<ZapChange> = emptyList(),
) {
    val canReview get() = hidden.isNotEmpty() || reviewUnavailable
    val canClear get() = reviewing && canReview
    val concealed get() = hidden.filter { it !in highlighted && ZapSelector.isClean(it) }

    fun toggleHighlight(item: String): ZapState {
        if (!reviewing || busy || selector != null || item !in hidden || !ZapSelector.isClean(item)) return this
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

    fun dropUndo() = copy(history = history.dropLast(1))

    fun afterUndo(): ZapState {
        val items = when (val change = history.lastOrNull() ?: return this) {
            is ZapChange.Hidden -> hidden - change.selector
            is ZapChange.Cleared -> (hidden + change.selectors).distinct()
        }
        return (if (rulesLoaded) withHidden(items) else this).dropUndo()
    }
}

internal class InterruptedRestore(
    val host: String,
    val selectors: List<String>,
    val sequence: Long,
    val limit: ULong? = null,
    val privateMode: Boolean = false,
) {
    val atCapacity get() = limit != null
    val message get() = when (limit) {
        null -> "Hidden items restored on $host"
        100uL -> "Limit reached on $host. Restore individual items there, then retry."
        else -> "To undo on $host, restore items on any site, then retry."
    }

    fun renewed(
        items: List<String> = selectors,
        version: Long = sequence,
        blocked: ULong? = limit,
    ) = InterruptedRestore(host, items, version, blocked, privateMode)
}

private data class SavedRules(
    val selectors: List<String>,
    val affected: List<String>,
    val removed: List<String> = emptyList(),
    val clearedSite: Boolean = false,
)

internal enum class ZapCleanupResult {
    Failed,
    Cleaned,
    CleanedWithIneffectiveRules,
}

internal fun parseZapCleanupResult(raw: String?): ZapCleanupResult = when (val applied = raw?.toIntOrNull()) {
    null -> ZapCleanupResult.Failed
    else -> if (applied < 0) ZapCleanupResult.CleanedWithIneffectiveRules else ZapCleanupResult.Cleaned
}

internal fun zapPageUpdates(shown: Page?): Flow<Triple<Page, String?, Long>?> =
    shown?.state?.map { Triple(shown, it.url, it.loadCompletions) }?.distinctUntilChanged() ?: flowOf(null)

internal fun zapPageVisible(surface: Surface, selectedId: String?, pageId: String): Boolean =
    surface == Surface.Browsing && selectedId == pageId

internal fun zapNoticeMode(surface: Surface, selectedPrivate: Boolean?, incognito: Boolean): Boolean? =
    if (surface == Surface.Browsing) selectedPrivate else incognito

internal class ZapCaptureGate<T : Any> {
    private class Pending(val document: Long, val ready: CompletableDeferred<Boolean> = CompletableDeferred())
    private val pending = WeakHashMap<T, Pending>()
    private val epochs = WeakHashMap<T, Long>()

    fun epoch(target: T) = epochs[target] ?: 0L

    fun begin(target: T, document: Long = 0L): (Boolean) -> Unit {
        epochs[target] = epoch(target) + 1
        val entry = Pending(document)
        pending.put(target, entry)?.ready?.complete(false)
        return { success ->
            if (success && pending[target] === entry) pending.remove(target)
            entry.ready.complete(success)
        }
    }

    fun needsCleanup(target: T) = target in pending

    suspend fun awaitFrame(target: T, document: Long = 0L): Boolean {
        val entry = pending[target] ?: return true
        if (entry.document != document) {
            pending.remove(target)
            entry.ready.complete(false)
            return true
        }
        return withTimeoutOrNull(500L) { entry.ready.await() } == true && !needsCleanup(target)
    }
}

internal class ZapWrites {
    private val active = mutableMapOf<String, CompletableDeferred<Unit>>()
    private val versions = mutableMapOf<String, Long>()

    fun version(host: String) = versions[host] ?: 0L

    private var noticeMode: Boolean? = false
    private val pending = mutableListOf<InterruptedRestore>()

    var privateSession = 0L
        private set

    private var regularSession = 0L

    fun generation(privateMode: Boolean) = if (privateMode) privateSession else regularSession

    fun endAllSessions() {
        regularSession++
        privateSession++
        pending.clear()
        lastSaved.clear()
        updateNotice()
    }

    fun endPrivateSession() {
        privateSession++
        pending.removeAll { it.privateMode }
        updateNotice()
    }

    fun hasRecovery(host: String, privateMode: Boolean) =
        pending.any { it.host == host && it.privateMode == privateMode }

    fun showNoticesFor(privateMode: Boolean?) {
        noticeMode = privateMode
        updateNotice()
    }

    private val notice = MutableStateFlow<InterruptedRestore?>(null)
    val interruptedRestore = notice.asStateFlow()

    fun canApplyRead(host: String, sequence: Long) = host !in active && version(host) == sequence

    suspend fun <T> readStable(host: String, read: suspend () -> T): T {
        while (true) {
            val writing = active[host]
            if (writing != null) {
                writing.await()
                continue
            }
            val sequence = version(host)
            val result = try {
                read()
            } catch (error: kotlinx.coroutines.CancellationException) {
                throw error
            } catch (error: Exception) {
                if (canApplyRead(host, sequence)) throw error
                continue
            }
            if (canApplyRead(host, sequence)) return result
        }
    }

    private val lastSaved = mutableMapOf<String, List<String>>()

    fun rememberRules(host: String, selectors: List<String>) {
        lastSaved[host] = selectors
    }

    suspend fun readRules(host: String, read: suspend () -> List<String>): List<String> = try {
        readStable(host, read).also { rememberRules(host, it) }
    } catch (error: kotlinx.coroutines.CancellationException) {
        throw error
    } catch (error: Exception) {
        lastSaved[host] ?: throw error
    }

    fun begin(host: String, expected: Long = version(host)): Boolean {
        if (expected != version(host) || host in active) return false
        active[host] = CompletableDeferred()
        updateNotice()
        return true
    }

    fun commit(host: String, affected: List<String>, clearedMode: Boolean? = null): Long {
        if (clearedMode == null && affected.isEmpty()) return version(host)
        return advanceVersion(host, affected, clearedMode)
    }

    fun compensate(host: String, selectors: List<String>) {
        advanceVersion(host, emptyList(), null)
        rememberRules(host, selectors)
    }

    private fun advanceVersion(host: String, affected: List<String>, clearedMode: Boolean?): Long {
        val next = version(host) + 1
        versions[host] = next
        val conflicts = affected.toSet()
        val iterator = pending.listIterator()
        while (iterator.hasNext()) {
            val edit = iterator.next()
            if (edit.host != host) continue
            val remaining = if (clearedMode == edit.privateMode) emptyList() else edit.selectors - conflicts
            if (remaining.isEmpty()) iterator.remove()
            else iterator.set(edit.renewed(remaining, next))
        }
        return next
    }

    fun deferUndo(host: String, change: ZapChange.Cleared, limit: ULong, privateMode: Boolean = false, session: Long = generation(privateMode)) {
        offer(InterruptedRestore(host, change.selectors, version(host), limit = limit, privateMode = privateMode), session)
    }

    fun offer(edit: InterruptedRestore, session: Long = generation(edit.privateMode)) {
        if (session != generation(edit.privateMode)) return
        if (edit.sequence != version(edit.host)) return
        pending.add(edit)
        updateNotice()
    }

    fun retry(edit: InterruptedRestore, limit: ULong?) {
        val index = pending.indexOf(edit)
        if (index >= 0) pending[index] = edit.renewed(blocked = limit ?: edit.limit)
    }

    fun dismiss(edit: InterruptedRestore) {
        if (notice.value !== edit) return
        pending.remove(edit)
        updateNotice()
    }

    fun finish(host: String) {
        val completed = active.remove(host)
        pending.replaceAll {
            if (it.host == host) it.renewed() else it
        }
        updateNotice()
        completed?.complete(Unit)
    }

    private fun updateNotice() {
        val available = pending.filter { it.privateMode == noticeMode && it.host !in active }
        notice.value = available.firstOrNull { !it.atCapacity } ?: available.firstOrNull()
    }
}

class ElementZapController(private val browser: Browser, private val scope: CoroutineScope) {
    private val elements: HiddenElements by lazy { browser.store.core.hiddenElements() }
    private val stateFlow = MutableStateFlow<ZapState?>(null)
    val state: StateFlow<ZapState?> = stateFlow.asStateFlow()
    private val countsFlow = MutableStateFlow<Map<String, Int>>(emptyMap())
    val hiddenCounts: StateFlow<Map<String, Int>> = countsFlow.asStateFlow()
    private val overlayHeightFlow = MutableStateFlow(0)
    val overlayHeight: StateFlow<Int> = overlayHeightFlow.asStateFlow()

    fun noteOverlayHeight(heightPx: Int) {
        overlayHeightFlow.value = heightPx.coerceAtLeast(0)
    }

    private val writes = ZapWrites()
    internal val interruptedRestore = writes.interruptedRestore

    private var session: ZapSession? = null
    private var page: Page? = null
    private val cleanup = ZapCaptureGate<Page>()
    private var polling: Job? = null
    private var revision = 0
    private var selectionEpoch = 0L

    internal fun ownsVisiblePage(target: Page?): Boolean =
        target != null && page === target && session?.host?.let { showing(target, it) } == true

    private fun showing(target: Page, host: String): Boolean =
        zapPageVisible(browser.surface.value, browser.snapshot.value.selectedId, target.id) &&
            browser.shownPage.value === target && hostOf(target.state.value.url) == host

    @OptIn(ExperimentalCoroutinesApi::class)
    fun watch() {
        scope.launch {
            combine(browser.surface, browser.selectedTab, browser.incognito) { surface, selected, incognito ->
                zapNoticeMode(surface, selected?.isPrivate, incognito)
            }.distinctUntilChanged().collect { writes.showNoticesFor(it) }
        }
        scope.launch {
            combine(browser.surface, browser.shownPage, browser.selectedTab) { surface, shown, selected ->
                shown?.takeIf { zapPageVisible(surface, selected?.id, it.id) }
            }.distinctUntilChanged()
                .flatMapLatest { zapPageUpdates(it) }
                .collectLatest { visible ->
                    if (visible == null) {
                        if (page != null) done()
                        return@collectLatest
                    }
                    val (shown, url, _) = visible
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
        val count = try {
            writes.readRules(site) { elements.list(site).map { it.selector } }.size
        } catch (error: kotlinx.coroutines.CancellationException) {
            throw error
        } catch (_: Exception) {
            return countsFlow.value[site] ?: 0
        }
        countsFlow.value = countsFlow.value + (site to count)
        return count
    }

    fun start(target: Page, host: String, review: Boolean = false) {
        if (!showing(target, host)) return
        if (target.view.value !is WebView) {
            browser.notice("Hide distractions isn’t available on this page.")
            return
        }
        done()
        cleanup.begin(target, target.state.value.visibleCommits)(false)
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
        page?.let { evaluate(it, ZapScripts.CLEAR) {} }
        publish(current, 0)
    }

    fun hide() {
        val current = session ?: return
        val target = page ?: return
        val selector = current.selector ?: return
        val url = target.state.value.url ?: return
        if (hostOf(url) != current.host || state.value?.selector != selector) return
        mutate(current, target) {
            selectionEpoch++
            val model = state.value ?: return@mutate null
            val previous = if (model.rulesLoaded) model.concealed else elements.list(current.host).map { it.selector }.filter(ZapSelector::isClean)
            if (session !== current || !showing(target, current.host)) return@mutate null
            val particles = withTimeoutOrNull(500L) { evaluateNow(target, ZapScripts.forDocument(url, ZapScripts.dissolve)) }
            if ((particles?.toIntOrNull() ?: 0) > 0) delay(95L)
            val rules = (previous + selector).distinct()
            var committed = false
            val result = try {
                val script = ZapScripts.forDocument(url, ZapScripts.hideSelection(selector, rules))
                val applied = withTimeoutOrNull(500L) { evaluateNow(target, script) }
                if ((applied?.toIntOrNull() ?: -1) < 1) {
                    if (session === current && showing(target, current.host)) browser.notice("Couldn’t hide this item on this page.")
                    return@mutate null
                }
                elements.restoreForHost(current.host, listOf(selector)).also { committed = true }
            } finally {
                if (!committed) evaluate(target, ZapScripts.forDocument(url, ZapScripts.hide(previous))) {}
                if (session === current && current.selector == selector) {
                    selectionEpoch++
                    current.pick(emptyList())
                    revision++
                    evaluate(target, ZapScripts.forDocument(url, ZapScripts.CLEAR)) {}
                    publish(current, 0)
                }
            }
            val saved = SavedRules(result.selectors, if (result.inserted) listOf(selector) else emptyList())
            if (session !== current || !showing(target, current.host)) return@mutate saved
            stateFlow.value = state.value?.let { if (!result.inserted) it else it.record(ZapChange.Hidden(selector)) }
            saved
        }
    }

    fun undo() {
        val current = session ?: return
        val target = page ?: return
        val change = state.value?.history?.lastOrNull() ?: return
        val generation = writes.generation(target.isPrivate)
        mutate(current, target) {
            val saved = when (change) {
                is ZapChange.Hidden -> elements.removeAndList(current.host, change.selector).let {
                    SavedRules(it.remaining, listOf(change.selector))
                }
                is ZapChange.Cleared -> try {
                    val result = elements.restoreForHost(current.host, change.selectors)
                    SavedRules(result.selectors, change.selectors)
                } catch (error: CoreException.TooLarge) {
                    writes.deferUndo(current.host, change, error.limit, target.isPrivate, generation)
                    if (session === current) stateFlow.value = state.value?.dropUndo()
                    return@mutate null
                }
            }
            if (session === current) stateFlow.value = state.value?.afterUndo()
            saved
        }
    }

    fun restore(selector: String) {
        val current = session ?: return
        val target = page ?: return
        if (state.value?.hidden?.contains(selector) != true) return
        mutate(current, target) {
            val result = elements.removeAndList(current.host, selector)
            SavedRules(result.remaining, listOf(selector), if (result.removed) listOf(selector) else emptyList())
        }
    }

    fun cancelClear() {
        stateFlow.value = state.value?.copy(confirmClear = false)
    }

    fun clearAll() {
        val current = session ?: return
        val target = page ?: return
        val model = state.value ?: return
        if (!model.canClear || model.busy) return
        if (writes.hasRecovery(current.host, target.isPrivate)) {
            stateFlow.value = model.copy(confirmClear = true)
            return
        }
        clearSaved(current, target)
    }

    fun confirmClear() {
        val current = session ?: return
        val target = page ?: return
        val model = state.value ?: return
        if (!model.confirmClear || !model.canClear || model.busy) return
        cancelClear()
        clearSaved(current, target)
    }

    private fun clearSaved(current: ZapSession, target: Page) {
        mutate(current, target) {
            val removed = elements.takeForHost(current.host)
            SavedRules(emptyList(), removed, removed, clearedSite = true)
        }
    }

    private fun mutate(current: ZapSession, target: Page, action: suspend () -> SavedRules?) {
        val before = state.value ?: return
        val generation = writes.generation(target.isPrivate)
        val exitGeneration = writes.generation(false)
        val host = current.host
        if (before.busy || !writes.begin(host)) {
            browser.notice("Saving hidden items. Try again in a moment.")
            return
        }
        stateFlow.value = before.copy(busy = true)
        scope.launch {
            try {
                if (session !== current || page !== target || !showing(target, host)) return@launch
                val saved = action() ?: return@launch
                if (generation != writes.generation(target.isPrivate)) {
                    if (target.isPrivate && exitGeneration == writes.generation(false) && saved.removed.isNotEmpty()) {
                        val restored = elements.restoreForHost(host, saved.removed)
                        if (exitGeneration == writes.generation(false)) writes.compensate(host, restored.selectors)
                    }
                    return@launch
                }
                val sequence = writes.commit(host, saved.affected, if (saved.clearedSite) target.isPrivate else null)
                if (saved.removed.isNotEmpty()) {
                    if (session === current && showing(target, host)) {
                        stateFlow.value = state.value?.record(ZapChange.Cleared(saved.removed))
                    } else {
                        writes.offer(InterruptedRestore(host, saved.removed, sequence, privateMode = target.isPrivate), generation)
                    }
                }
                applyRules(host, saved.selectors, privateMode = target.isPrivate)
            } catch (error: kotlinx.coroutines.CancellationException) {
                throw error
            } catch (_: Exception) {
                if (generation == writes.generation(target.isPrivate) && noticeMode() == target.isPrivate) browser.notice("Couldn't update hidden items")
            } finally {
                writes.finish(host)
                if (session === current) stateFlow.value = state.value?.copy(busy = false)
            }
        }
    }

    private fun noticeMode() = zapNoticeMode(browser.surface.value, browser.selectedTab.value?.isPrivate, browser.incognito.value)

    internal fun finishRestoreNotice(edit: InterruptedRestore, undo: Boolean) {
        if (noticeMode() != edit.privateMode) return
        if (!undo) return writes.dismiss(edit)
        if (writes.interruptedRestore.value !== edit || !writes.begin(edit.host, edit.sequence)) {
            browser.notice("Undo unavailable while hidden items are changing.")
            return
        }
        val generation = writes.generation(edit.privateMode)
        scope.launch {
            try {
                if (generation != writes.generation(edit.privateMode)) return@launch
                val saved = elements.restoreForHost(edit.host, edit.selectors)
                if (generation != writes.generation(edit.privateMode)) return@launch
                writes.commit(edit.host, edit.selectors)
                applyRules(edit.host, saved.selectors, privateMode = edit.privateMode)
            } catch (error: kotlinx.coroutines.CancellationException) {
                throw error
            } catch (error: Exception) {
                if (generation != writes.generation(edit.privateMode)) return@launch
                writes.retry(edit, (error as? CoreException.TooLarge)?.limit)
                if (error !is CoreException.TooLarge && noticeMode() == edit.privateMode) browser.notice("Couldn't undo the restore. Try again.")
            } finally {
                writes.finish(edit.host)
            }
        }
    }

    fun done() {
        revision++
        polling?.cancel()
        polling = null
        page?.let { finishPicker(it, state.value) }
        page = null
        session = null
        overlayHeightFlow.value = 0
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
        if (selector in model.hidden && !ZapSelector.isClean(selector)) {
            browser.notice("Preview unavailable. Tap × to restore this item.")
            return
        }
        val next = model.toggleHighlight(selector)
        if (next === model || hostOf(target.state.value.url) != model.host) return
        stateFlow.value = next
        render(target, next, selector.takeIf { it in next.highlighted }, reduced)
    }

    private fun finishPicker(target: Page, model: ZapState?) {
        val web = target.view.value as? WebView ?: return
        val document = target.state.value
        val url = document.url ?: return
        if (model == null || hostOf(url) != model.host) return
        val complete = cleanup.begin(target, document.visibleCommits)
        val epoch = cleanup.epoch(target)
        scope.launch {
            val saved = if (model.busy || !model.rulesLoaded) {
                web.evaluateJavascript(ZapScripts.forDocument(url, ZapScripts.STOP), null)
                try {
                    writes.readRules(model.host) { elements.list(model.host).map { it.selector } }
                } catch (error: kotlinx.coroutines.CancellationException) {
                    throw error
                } catch (_: Exception) {
                    complete(false)
                    return@launch
                }
            } else model.hidden
            if (epoch != cleanup.epoch(target) || target.view.value !== web || target.state.value.url != url) {
                complete(false)
                return@launch
            }
            val rules = saved.filter(ZapSelector::isClean)
            val script = ZapScripts.forDocument(url, "${ZapScripts.STOP}; ${ZapScripts.hide(rules)}")
            web.evaluateJavascript(script) { result ->
                val outcome = parseZapCleanupResult(result)
                if (outcome == ZapCleanupResult.Failed || target.view.value !== web) {
                    complete(false)
                } else {
                    if (outcome == ZapCleanupResult.CleanedWithIneffectiveRules && showing(target, model.host)) {
                        browser.notice("Some saved items are still visible on this page.")
                    }
                    web.postVisualStateCallback(0L, object : WebView.VisualStateCallback() {
                        override fun onComplete(requestId: Long) {
                            complete(target.view.value === web && target.state.value.url == url)
                        }
                    })
                }
            }
        }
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
            append("(function () { var applied = ").append(ZapScripts.hide(model.concealed))
            append("; var result = ").append(ZapScripts.mark(model.highlighted.joinToString(",")))
            if (focus != null) append("; result = ").append(ZapScripts.focus(focus, reduced))
            append("; return applied < 0 ? -1 : result; })()")
        }
        evaluateRules(target, model.host, script) {
            if (page === target && showing(target, model.host) && it == "-1") browser.notice("Some saved items are still visible on this page.")
            if (focus != null && it == "0" && state.value === model) browser.notice("Item not on this page")
        }
    }

    private suspend fun applyStored(target: Page) {
        val host = hostOf(target.state.value.url) ?: return
        val selectors = try {
            writes.readRules(host) { elements.list(host).map { it.selector } }
        } catch (error: kotlinx.coroutines.CancellationException) {
            throw error
        } catch (_: Exception) {
            if (!showing(target, host)) return
            if (page !== target || session?.host != host) return
            val model = state.value ?: return
            stateFlow.value = model.onReadFailure(countsFlow.value[host] ?: 0)
            return
        }
        if (!showing(target, host)) return
        applyRules(host, selectors)
    }

    private fun applyRules(host: String, saved: List<String>, privateMode: Boolean? = null) {
        val selectors = saved.filter(ZapSelector::isClean)
        countsFlow.value = countsFlow.value + (host to saved.size)
        val target = browser.shownPage.value
        if (privateMode != null) writes.rememberRules(host, saved)
        if (privateMode != null && target?.isPrivate != privateMode) return
        if (target == null || !showing(target, host)) return
        val model = state.value
        if (page === target && model?.host == host) {
            val next = model.withHidden(saved)
            stateFlow.value = next
            if (model.highlighted.isNotEmpty() || (privateMode != null && model.selector == null)) return render(target, next)
        }
        if (page !== target && cleanup.needsCleanup(target)) {
            return finishPicker(target, ZapState(host).withHidden(saved))
        }
        evaluateRules(target, host, ZapScripts.hide(selectors)) {
            if (it == "-1" && showing(target, host)) browser.notice("Some saved items are still visible on this page.")
        }
    }

    private fun evaluateRules(target: Page, host: String, script: String, then: (String?) -> Unit) {
        val url = target.state.value.url ?: return
        if (!showing(target, host)) return
        evaluate(target, ZapScripts.forDocument(url, script), then)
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
        evaluateRules(target, current.host, script) { result ->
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

        internal fun captureEpoch(browser: Browser, target: Page): Long =
            synchronized(controllers) { controllers[browser] }?.cleanup?.epoch(target) ?: 0L

        internal suspend fun readyForCapture(browser: Browser, target: Page): Boolean {
            val controller = synchronized(controllers) { controllers[browser] } ?: return true
            return controller.cleanup.awaitFrame(target, target.state.value.visibleCommits) && controller.page !== target
        }

        internal fun closePicker(browser: Browser) {
            val controller = synchronized(controllers) { controllers[browser] } ?: return
            if (controller.page != null) controller.done()
        }

        internal fun endAllSessions(browser: Browser) {
            val controller = synchronized(controllers) { controllers[browser] } ?: return
            controller.writes.endAllSessions()
            controller.done()
        }

        internal fun endPrivateSession(browser: Browser) {
            val controller = synchronized(controllers) { controllers[browser] } ?: return
            controller.writes.endPrivateSession()
            if (controller.page?.isPrivate == true) controller.done()
        }

        fun of(browser: Browser): ElementZapController = synchronized(controllers) {
            controllers.getOrPut(browser) {
                ElementZapController(browser, CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)).also { it.watch() }
            }
        }
    }
}
