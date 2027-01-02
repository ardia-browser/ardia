package com.ardia.phone

import android.content.SharedPreferences
import com.ardia.browser.BrowserUrl
import com.ardia.browser.RememberedSitePermissions
import com.ardia.browser.SiteOrigin
import com.ardia.browser.SitePermission
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive
import org.json.JSONArray
import org.json.JSONObject

enum class SiteCapability(val raw: String, val permission: SitePermission) {
    Camera("camera", SitePermission.Camera),
    Microphone("microphone", SitePermission.Microphone),
    Location("location", SitePermission.Location),
    ;

    companion object {
        fun of(raw: String): SiteCapability? = entries.firstOrNull { it.raw == raw }

        fun of(permission: SitePermission): Set<SiteCapability> = when (permission) {
            SitePermission.Camera -> setOf(Camera)
            SitePermission.Microphone -> setOf(Microphone)
            SitePermission.CameraAndMicrophone -> setOf(Camera, Microphone)
            SitePermission.Location -> setOf(Location)
        }
    }
}

data class SiteGrant(val origin: String, val host: String, val permissions: Set<SiteCapability>, val grantedAt: Long)

class SitePermissionStore(
    private val preferences: SharedPreferences,
    private val held: (SitePermission) -> Boolean = { true },
    private val now: () -> Long = System::currentTimeMillis,
) : RememberedSitePermissions {
    private class Entry(
        val text: String,
        val grant: SiteGrant?,
        val futureOrigin: String? = null,
        val unknownPermissions: List<String> = emptyList(),
    )

    private var entries: List<Entry> = load()

    @Volatile
    var grants: List<SiteGrant> = shown(entries)
        private set

    @Synchronized
    override fun allows(origin: String, permission: SitePermission): Boolean {
        val site = SiteOrigin.of(origin) ?: return false
        val grant = grants.firstOrNull { it.origin == site } ?: return false
        return grant.permissions.containsAll(SiteCapability.of(permission)) && held(permission)
    }

    @Synchronized
    override fun remember(origin: String, host: String, permission: SitePermission) {
        val site = SiteOrigin.of(origin) ?: return
        val granted = SiteCapability.of(permission)
        val next = entries.toMutableList()
        val visible = next.indices.filter { next[it].grant != null }.take(LIMIT)
        val existing = next.indexOfFirst { it.grant?.origin == site }
        if (existing >= 0) {
            val current = next[existing]
            val updated = current.grant!!.copy(permissions = current.grant.permissions + granted, grantedAt = now())
            val entry = Entry(encodeGrant(updated, current.unknownPermissions), updated, null, current.unknownPermissions)
            if (existing in visible) {
                next[existing] = entry
            } else {
                next.removeAt(existing)
                val oldest = visible.minByOrNull { next[it].grant!!.grantedAt }
                if (oldest != null) next[oldest] = entry else next += entry
            }
        } else {
            val unknown = LinkedHashSet<String>()
            for (item in next) {
                if (item.grant == null && item.futureOrigin == site) {
                    unknown.addAll(item.unknownPermissions)
                }
            }
            val unknownList = unknown.toList()
            val created = SiteGrant(site, host.ifBlank { BrowserUrl.rawHost(site) ?: site }, granted, now())
            val entry = Entry(encodeGrant(created, unknownList), created, null, unknownList)
            next.removeAll { it.grant == null && it.futureOrigin == site }
            val remainingVisible = next.indices.filter { next[it].grant != null }.take(LIMIT)
            val oldest = if (remainingVisible.size >= LIMIT) remainingVisible.minByOrNull { next[it].grant!!.grantedAt } else null
            if (oldest != null) next[oldest] = entry else next += entry
        }
        save(next)
    }

    @Synchronized
    fun revoke(origin: String, permission: SiteCapability?): Set<SiteCapability> {
        val site = SiteOrigin.of(origin) ?: origin
        val index = entries.indices.filter { entries[it].grant != null }.take(LIMIT).firstOrNull { entries[it].grant!!.origin == site }
            ?: return emptySet()
        val entry = entries[index]
        val grant = entry.grant!!
        val revoked = if (permission == null) grant.permissions else setOf(permission).intersect(grant.permissions)
        if (revoked.isEmpty()) return emptySet()
        val left = grant.permissions - revoked
        val next = entries.toMutableList()
        if (left.isEmpty()) {
            if (entry.unknownPermissions.isNotEmpty()) {
                next[index] = Entry(encodeGrant(grant.copy(permissions = emptySet()), entry.unknownPermissions), null, grant.origin, entry.unknownPermissions)
            } else {
                next.removeAt(index)
            }
        } else {
            val updated = grant.copy(permissions = left)
            next[index] = Entry(encodeGrant(updated, entry.unknownPermissions), updated, null, entry.unknownPermissions)
        }
        save(next)
        return revoked
    }

    private fun save(next: List<Entry>) {
        entries = next
        grants = shown(next)
        preferences.edit().putString(KEY, next.joinToString(",", "[", "]") { it.text }).apply()
    }

    private fun load(): List<Entry> {
        val stored = preferences.getString(KEY, null)
        if (stored.isNullOrBlank()) return emptyList()
        val seen = HashSet<String>()
        return splitStoredEntries(stored).mapNotNull { text ->
            val entry = decodeEntry(text)
            val grant = entry.grant
            if (grant != null && !seen.add(grant.origin)) return@mapNotNull null
            entry
        }
    }

    companion object {
        const val KEY = "browsing.sitePermissions"
        const val LIMIT = 200

        private fun shown(entries: List<Entry>): List<SiteGrant> = sorted(entries.mapNotNull { it.grant }.take(LIMIT))

        private fun sorted(list: List<SiteGrant>): List<SiteGrant> = list.sortedWith(compareBy<SiteGrant> { it.host }.thenBy { it.origin })

        private fun splitStoredEntries(text: String): List<String> {
            if (text.isBlank()) return emptyList()
            val array = runCatching { Json.parseToJsonElement(text) }.getOrNull() as? JsonArray
            return array?.map { it.toString() } ?: listOf(JsonPrimitive(text).toString())
        }

        private fun encodeGrant(grant: SiteGrant, unknownPermissions: List<String>): String = JSONObject()
            .put("origin", grant.origin)
            .put("host", grant.host)
            .put("permissions", JSONArray(grant.permissions.sortedBy { it.ordinal }.map { it.raw } + unknownPermissions))
            .put("grantedAt", grant.grantedAt)
            .toString()

        private fun decodeEntry(text: String): Entry = runCatching {
            val item = JSONObject(text)
            val origin = (item.opt("origin") as? String)?.takeIf { it.isNotBlank() } ?: return Entry(text, null)
            val host = when (val raw = item.opt("host")) {
                null, JSONObject.NULL -> origin
                is String -> raw.ifEmpty { origin }
                else -> return Entry(text, null)
            }
            val names = item.opt("permissions") as? JSONArray ?: return Entry(text, null)
            val rawNames = ArrayList<String>(names.length())
            for (index in 0 until names.length()) {
                val name = names.opt(index) as? String ?: return Entry(text, null)
                rawNames += name
            }
            val grantedAt = when (val raw = item.opt("grantedAt")) {
                null, JSONObject.NULL -> 0L
                is Int -> raw.toLong()
                is Long -> raw
                else -> return Entry(text, null)
            }
            val permissions = rawNames.mapNotNull(SiteCapability::of).toSet()
            val unknown = rawNames.filter { SiteCapability.of(it) == null }
            if (permissions.isEmpty()) {
                if (unknown.isNotEmpty()) return Entry(text, null, origin, unknown)
                return Entry(text, null)
            }
            Entry(text, SiteGrant(origin, host, permissions, grantedAt), null, unknown)
        }.getOrElse { Entry(text, null) }
    }
}
