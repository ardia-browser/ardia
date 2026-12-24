package com.ardia.browser

class PagesInUse internal constructor(
    private val sounding: () -> List<PageMediaSoundingPage>,
    private val typedText: () -> Set<String> = { emptySet() },
) {
    private val capturing = HashSet<String>()

    val ids: Set<String> get() = capturing + sounding().map { it.pageId } + typedText()

    internal fun captureGranted(pageId: String) {
        capturing += pageId
    }

    internal fun captureEnded(pageId: String) {
        capturing -= pageId
    }

    internal fun renamed(pageId: String, newId: String) {
        if (capturing.remove(pageId)) capturing += newId
    }
}
