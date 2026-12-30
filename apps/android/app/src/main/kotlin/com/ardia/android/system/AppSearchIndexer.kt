package com.ardia.android.system

import android.content.Context
import android.util.Log
import androidx.appsearch.app.AppSearchSchema
import androidx.appsearch.app.AppSearchSession
import androidx.appsearch.app.GenericDocument
import androidx.appsearch.app.PutDocumentsRequest
import androidx.appsearch.app.RemoveByDocumentIdRequest
import androidx.appsearch.app.SearchSpec
import androidx.appsearch.app.SetSchemaRequest
import androidx.appsearch.localstorage.LocalStorage
import androidx.appsearch.platformstorage.PlatformStorage
import com.ardia.android.ui.shownHost
import com.ardia.browser.BrowserUrl
import com.ardia.mobile.Bookmark
import com.ardia.mobile.Tab
import com.google.common.util.concurrent.ListenableFuture
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import java.security.MessageDigest
import java.util.concurrent.Executor
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

internal data class SystemIndexChange(val indexed: List<String>, val removed: List<String>, val resetsIndex: Boolean) {
    val isEmpty: Boolean get() = indexed.isEmpty() && removed.isEmpty() && !resetsIndex
}

internal object SystemIndexDiff {
    const val LIMIT = 1000

    fun change(previous: Map<String, String>?, current: Map<String, String>): SystemIndexChange {
        if (previous == null) return SystemIndexChange(current.keys.sorted(), emptyList(), resetsIndex = true)
        val indexed = current.filter { (id, hash) -> previous[id] != hash }.keys.sorted()
        val removed = previous.keys.filter { it !in current }.sorted()
        return SystemIndexChange(indexed, removed, resetsIndex = false)
    }

    fun fingerprints(entries: List<Pair<String, List<String>>>): Map<String, String> {
        val values = LinkedHashMap<String, String>()
        for ((id, parts) in entries) {
            if (values.size >= LIMIT) break
            if (id !in values) values[id] = fingerprint(parts)
        }
        return values
    }

    fun fingerprint(parts: List<String>): String {
        val digest = MessageDigest.getInstance("SHA-256")
        for (part in parts) {
            digest.update(part.toByteArray(Charsets.UTF_8))
            digest.update(0)
        }
        return digest.digest().joinToString("") { "%02x".format(it) }.take(16)
    }

    fun savedFingerprints(
        previous: Map<String, String>?,
        current: Map<String, String>,
        indexed: Collection<String>,
        putSucceeded: Set<String>,
        removeFailed: Collection<String>,
    ): Map<String, String> {
        val saved = LinkedHashMap<String, String>()
        for ((id, value) in current) {
            if (id !in indexed || id in putSucceeded) {
                saved[id] = value
            } else {
                previous?.get(id)?.let { saved[id] = it }
            }
        }
        if (previous != null) {
            for (id in removeFailed) previous[id]?.let { saved[id] = it }
        }
        return saved
    }

    fun encode(values: Map<String, String>): String =
        values.entries.sortedBy { it.key }.joinToString(";") { "${it.key}=${it.value}" }

    fun decode(text: String?): Map<String, String>? {
        if (text.isNullOrEmpty()) return null
        val values = text.split(";").mapNotNull { entry ->
            val at = entry.indexOf('=')
            if (at <= 0) null else entry.substring(0, at) to entry.substring(at + 1)
        }.toMap()
        return values.takeIf { it.size <= LIMIT }
    }
}

private suspend fun <T> ListenableFuture<T>.awaitResult(): T = suspendCancellableCoroutine { continuation ->
    addListener(
        Runnable {
            runCatching { get() }.fold(
                onSuccess = { continuation.resume(it) },
                onFailure = { continuation.resumeWithException(it) },
            )
        },
        Executor { command -> command.run() },
    )
    continuation.invokeOnCancellation { cancel(false) }
}

class SystemSearchIndexer(context: Context, private val scope: CoroutineScope) {
    private val appContext = context.applicationContext
    private val prefs by lazy { appContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE) }
    @Volatile private var session: AppSearchSession? = null
    private var tabsJob: Job? = null
    private var bookmarksJob: Job? = null
    private val lock = Any()
    private val sessionLock = Mutex()
    private val mutationLock = Mutex()
    @Volatile private var sessionBackend: String? = null

    fun scheduleTabs(tabs: List<Tab>) {
        tabsJob?.cancel()
        tabsJob = scope.launch {
            delay(TABS_DEBOUNCE_MS)
            reindexTabs(tabs)
        }
    }

    fun scheduleBookmarks(bookmarks: List<Bookmark>) {
        bookmarksJob?.cancel()
        bookmarksJob = scope.launch {
            delay(BOOKMARKS_DEBOUNCE_MS)
            reindexBookmarks(bookmarks)
        }
    }

    suspend fun forgetTabs(): Boolean {
        tabsJob?.cancel()
        tabsJob = null
        return withTimeoutOrNull(FORGET_TIMEOUT_MS) {
            runCatching {
                mutationLock.withLock {
                    val recorded = withContext(Dispatchers.IO) {
                        synchronized(lock) {
                            !prefs.getString(KEY_TABS, null).isNullOrEmpty() ||
                                !prefs.getString(backendKeyFor(KEY_TABS), null).isNullOrEmpty() ||
                                !prefs.getString(BACKEND_KEY, null).isNullOrEmpty()
                        }
                    }
                    if (!recorded) {
                        true
                    } else {
                        if (!deleteFromEveryBackend(listOf(KEY_TABS), listOf(TAB_TYPE))) return@withLock false
                        withContext(Dispatchers.IO) {
                            synchronized(lock) {
                                prefs.edit().remove(KEY_TABS).remove(backendKeyFor(KEY_TABS)).remove(backendHistoryKeyFor(KEY_TABS)).remove(BACKEND_KEY).apply()
                            }
                        }
                        true
                    }
                }
            }.getOrDefault(false)
        } ?: false
    }

    suspend fun forgetAll(): Boolean {
        tabsJob?.cancel()
        bookmarksJob?.cancel()
        tabsJob = null
        bookmarksJob = null
        return withTimeoutOrNull(FORGET_TIMEOUT_MS) {
            runCatching {
                mutationLock.withLock {
                    val recorded = withContext(Dispatchers.IO) {
                        synchronized(lock) {
                            !prefs.getString(KEY_TABS, null).isNullOrEmpty() || !prefs.getString(KEY_BOOKMARKS, null).isNullOrEmpty() ||
                                !prefs.getString(backendKeyFor(KEY_TABS), null).isNullOrEmpty() ||
                                !prefs.getString(backendKeyFor(KEY_BOOKMARKS), null).isNullOrEmpty() ||
                                !prefs.getString(BACKEND_KEY, null).isNullOrEmpty()
                        }
                    }
                    if (!recorded) {
                        true
                    } else {
                        if (!deleteFromEveryBackend(listOf(KEY_TABS, KEY_BOOKMARKS), listOf(TAB_TYPE, BOOKMARK_TYPE))) return@withLock false
                        withContext(Dispatchers.IO) {
                            synchronized(lock) {
                                prefs.edit().remove(KEY_TABS).remove(KEY_BOOKMARKS)
                                    .remove(backendKeyFor(KEY_TABS)).remove(backendKeyFor(KEY_BOOKMARKS))
                                    .remove(backendHistoryKeyFor(KEY_TABS)).remove(backendHistoryKeyFor(KEY_BOOKMARKS)).remove(BACKEND_KEY).apply()
                            }
                        }
                        true
                    }
                }
            }.getOrDefault(false)
        } ?: false
    }

    private suspend fun reindexTabs(tabs: List<Tab>) {
        val (indexable, fingerprints) = withContext(Dispatchers.Default) {
            val prepared = tabs
                .filter { !it.isPrivate && IncomingLinks.isCleanId(it.id) && BrowserUrl.isWeb(it.url) && IncomingLinks.fits(it.url) }
                .distinctBy { it.id }
                .sortedByDescending { it.lastActiveMs }
                .take(SystemIndexDiff.LIMIT)
            prepared to SystemIndexDiff.fingerprints(prepared.map { it.id to listOf(displayTitle(it.title, it.url), it.url) })
        }
        applyChange(
            schemaType = TAB_TYPE,
            namespace = TAB_NAMESPACE,
            key = KEY_TABS,
            fingerprints = fingerprints,
            document = { id ->
                val tab = indexable.first { it.id == id }
                document(TAB_NAMESPACE, TAB_TYPE, id, displayTitle(tab.title, tab.url), tab.url)
            },
        )
    }

    private suspend fun reindexBookmarks(bookmarks: List<Bookmark>) {
        val (indexable, fingerprints) = withContext(Dispatchers.Default) {
            val prepared = bookmarks
                .mapNotNull { bookmark ->
                    val url = bookmark.url ?: return@mapNotNull null
                    if (IncomingLinks.isCleanId(bookmark.id) && BrowserUrl.isWeb(url) && IncomingLinks.fits(url)) bookmark else null
                }
                .distinctBy { it.id }
                .take(SystemIndexDiff.LIMIT)
            prepared to SystemIndexDiff.fingerprints(prepared.map { it.id to listOf(it.title, it.url.orEmpty()) })
        }
        applyChange(
            schemaType = BOOKMARK_TYPE,
            namespace = BOOKMARK_NAMESPACE,
            key = KEY_BOOKMARKS,
            fingerprints = fingerprints,
            document = { id ->
                val bookmark = indexable.first { it.id == id }
                document(BOOKMARK_NAMESPACE, BOOKMARK_TYPE, id, bookmark.title, bookmark.url.orEmpty())
            },
        )
    }

    private fun backendKeyFor(key: String): String = "$BACKEND_KEY.$key"

    private fun backendHistoryKeyFor(key: String): String = "${backendKeyFor(key)}.history"

    private fun saveFingerprints(key: String, values: Map<String, String>, backend: String) {
        synchronized(lock) {
            val known = LinkedHashSet<String>()
            prefs.getString(backendHistoryKeyFor(key), null)?.split(",")?.filter { it.isNotEmpty() }?.let { known.addAll(it) }
            prefs.getString(backendKeyFor(key), null)?.let { known.add(it) }
            prefs.getString(BACKEND_KEY, null)?.let { known.add(it) }
            known.add(backend)
            prefs.edit()
                .putString(key, SystemIndexDiff.encode(values))
                .putString(backendKeyFor(key), backend)
                .putString(backendHistoryKeyFor(key), known.joinToString(","))
                .remove(BACKEND_KEY)
                .apply()
        }
    }

    private fun backendName(): String =
        sessionBackend ?: if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S) BACKEND_PLATFORM else BACKEND_LOCAL

    private suspend fun createSessionFor(backend: String, rememberBackend: Boolean): AppSearchSession? {
        val created = when (backend) {
            BACKEND_PLATFORM -> {
                if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.S) return null
                withTimeoutOrNull(SESSION_TIMEOUT_MS) {
                    runCatching {
                        PlatformStorage.createSearchSessionAsync(
                            PlatformStorage.SearchContext.Builder(appContext, DATABASE).build(),
                        ).awaitResult()
                    }.getOrNull()
                }
            }
            else -> withTimeoutOrNull(SESSION_TIMEOUT_MS) {
                runCatching {
                    LocalStorage.createSearchSessionAsync(
                        LocalStorage.SearchContext.Builder(appContext, DATABASE).build(),
                    ).awaitResult()
                }.getOrNull()
            }
        } ?: return null
        val ready = withTimeoutOrNull(SESSION_TIMEOUT_MS) {
            runCatching {
                created.setSchemaAsync(schemaRequest(displayedBySystem = backend == BACKEND_PLATFORM)).awaitResult()
                created
            }.getOrNull()
        } ?: return null
        if (rememberBackend) sessionBackend = backend
        return ready
    }

    private suspend fun createBackendSession(): AppSearchSession? {
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S) {
            createSessionFor(BACKEND_PLATFORM, rememberBackend = true)?.let { return it }
        }
        return createSessionFor(BACKEND_LOCAL, rememberBackend = true)
    }

    private suspend fun deleteFromEveryBackend(keys: List<String>, schemaTypes: List<String>): Boolean {
        val backends = withContext(Dispatchers.IO) {
            synchronized(lock) {
                buildSet {
                    sessionBackend?.let { add(it) }
                    for (key in keys) {
                        prefs.getString(backendKeyFor(key), null)?.let { add(it) }
                        prefs.getString(backendHistoryKeyFor(key), null)?.split(",")?.filter { it.isNotEmpty() }?.let { addAll(it) }
                    }
                    prefs.getString(BACKEND_KEY, null)?.let { add(it) }
                }
            }
        }
        for (backend in backends.ifEmpty { setOf(backendName()) }) {
            if (backend != BACKEND_PLATFORM && backend != BACKEND_LOCAL) return false
            if (backend == BACKEND_PLATFORM && android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.S) return false
            val current = if (backend == sessionBackend) searchSession() else createSessionFor(backend, rememberBackend = false)
            if (current == null) return false
            try {
                for (schemaType in schemaTypes) removeSchemaType(current, schemaType)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                return false
            }
        }
        return true
    }

    private suspend fun applyChange(
        schemaType: String,
        namespace: String,
        key: String,
        fingerprints: Map<String, String>,
        document: (String) -> GenericDocument,
    ) {
        val current = searchSession() ?: return
        try {
            mutationLock.withLock {
                withContext(NonCancellable) {
                    val backend = backendName()
                    val previous = withContext(Dispatchers.IO) {
                        synchronized(lock) {
                            if (prefs.getString(backendKeyFor(key), null) != backend) null else SystemIndexDiff.decode(prefs.getString(key, null))
                        }
                    }
                    val change = SystemIndexDiff.change(previous, fingerprints)
                    if (!change.isEmpty) {
                        if (change.resetsIndex) {
                            removeSchemaType(current, schemaType)
                            synchronized(lock) { prefs.edit().remove(key).apply() }
                        }
                        val putSucceeded = if (change.indexed.isNotEmpty()) {
                            current.putAsync(PutDocumentsRequest.Builder().addGenericDocuments(change.indexed.map(document)).build()).awaitResult().successes.keys
                        } else {
                            emptySet()
                        }
                        saveFingerprints(key, SystemIndexDiff.savedFingerprints(previous, fingerprints, change.indexed, putSucceeded, emptyList()), backend)
                        val removeFailed = if (change.removed.isNotEmpty()) {
                            current.removeAsync(RemoveByDocumentIdRequest.Builder(namespace).addIds(change.removed).build()).awaitResult().failures.keys
                        } else {
                            emptySet()
                        }
                        val saved = SystemIndexDiff.savedFingerprints(previous, fingerprints, change.indexed, putSucceeded, removeFailed)
                        saveFingerprints(key, saved, backend)
                    }
                }
            }
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            Log.w(TAG, "index update failed: ${error.javaClass.simpleName}")
        }
    }

    private fun document(namespace: String, schemaType: String, id: String, title: String, url: String): GenericDocument {
        val builder = GenericDocument.Builder<GenericDocument.Builder<*>>(namespace, id, schemaType)
        return builder
            .setCreationTimestampMillis(System.currentTimeMillis())
            .setScore(1)
            .setPropertyString("title", title.take(MAX_TITLE))
            .setPropertyString("url", url.take(MAX_URL))
            .setPropertyString("host", shownHost(url))
            .build()
    }

    private fun displayTitle(title: String, url: String): String =
        title.trim().ifBlank { shownHost(url) }.ifBlank { url }

    private suspend fun searchSession(): AppSearchSession? {
        session?.let { return it }
        return sessionLock.withLock {
            session?.let { return@withLock it }
            withContext(Dispatchers.IO) {
                runCatching {
                    val created = createBackendSession() ?: return@runCatching null
                    session = created
                    created
                }.getOrNull()
            }
        }
    }

    private fun schemaRequest(displayedBySystem: Boolean): SetSchemaRequest {
        val builder = SetSchemaRequest.Builder().addSchemas(schemaOf(TAB_TYPE), schemaOf(BOOKMARK_TYPE))
        if (displayedBySystem) {
            builder.setSchemaTypeDisplayedBySystem(TAB_TYPE, true)
            builder.setSchemaTypeDisplayedBySystem(BOOKMARK_TYPE, true)
        }
        return builder.build()
    }

    private suspend fun removeSchemaType(current: AppSearchSession, schemaType: String) {
        current.removeAsync("", SearchSpec.Builder().addFilterSchemas(schemaType).build()).awaitResult()
    }

    private fun schemaOf(type: String): AppSearchSchema = AppSearchSchema.Builder(type)
        .addProperty(propertyOf("title"))
        .addProperty(propertyOf("url"))
        .addProperty(propertyOf("host"))
        .build()

    private fun propertyOf(name: String): AppSearchSchema.PropertyConfig =
        AppSearchSchema.StringPropertyConfig.Builder(name)
            .setCardinality(AppSearchSchema.PropertyConfig.CARDINALITY_OPTIONAL)
            .setIndexingType(AppSearchSchema.StringPropertyConfig.INDEXING_TYPE_PREFIXES)
            .setTokenizerType(AppSearchSchema.StringPropertyConfig.TOKENIZER_TYPE_PLAIN)
            .build()

    companion object {
        private const val TAG = "AppSearchIndex"
        private const val PREFS = "ardia_system_index"
        private const val DATABASE = "ardia"
        private const val KEY_TABS = "system.spotlight.tabs"
        private const val KEY_BOOKMARKS = "system.spotlight.bookmarks"
        private const val BACKEND_KEY = "system.spotlight.backend"
        private const val BACKEND_PLATFORM = "platform"
        private const val BACKEND_LOCAL = "local"
        private const val TAB_TYPE = "Tab"
        private const val BOOKMARK_TYPE = "Bookmark"
        private const val TAB_NAMESPACE = "ardia.tab"
        private const val BOOKMARK_NAMESPACE = "ardia.bookmark"
        private const val TABS_DEBOUNCE_MS = 1_500L
        private const val BOOKMARKS_DEBOUNCE_MS = 2_000L
        private const val SESSION_TIMEOUT_MS = 5_000L
        private const val FORGET_TIMEOUT_MS = 5_000L
        private const val MAX_TITLE = 500
        private const val MAX_URL = 2_048
    }
}
