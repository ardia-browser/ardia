package com.ardia.android.browse

internal inline fun releaseClosedPage(id: String, ended: List<String>?, release: () -> Unit): Boolean {
    if (ended == null || id !in ended) return false
    release()
    return true
}

internal fun closeGroupMembers(requested: List<String>, current: Set<String>, close: (String) -> Boolean): Int {
    if (!current.containsAll(requested)) return requested.size
    return requested.count { !close(it) }
}

internal fun acceptsGroupDestination(id: String, profiles: List<String>, known: List<String>): Boolean =
    id.isNotBlank() && id in profiles && (known.isEmpty() || id in known)

internal enum class GroupMove { Failed, Moved, DetachFailed }

internal fun moveGroupMember(move: () -> Boolean, detach: () -> Boolean?): GroupMove {
    if (!move()) return GroupMove.Failed
    return if (detach() == null) GroupMove.DetachFailed else GroupMove.Moved
}
