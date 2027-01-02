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

data class SiteGrant(
    val origin: String,
    val host: String,
    val permissions: Set<SiteCapability>,
    val grantedAt: Long,
    val otherPermissions: List<String> = emptyList(),
)

class SitePermissionStore(
    private val preferences: SharedPreferences,
    private val held: (SitePermission) -> Boolean = { true },
    private val now: () -> Long = System::currentTimeMillis,
) : RememberedSitePermissions {
    private class Entry(val text: String, val grant: SiteGrant?)

    private var entries = load()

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
        val index = next.indexOfFirst { it.grant?.origin == site && it.grant.permissions.isNotEmpty() }.takeIf { it >= 0 } ?: next.indexOfFirst { it.grant?.origin == site }
        val current = next.getOrNull(index)?.grant ?: SiteGrant(site, host.ifBlank { BrowserUrl.rawHost(site) ?: site }, emptySet(), now())
        val grant = current.copy(permissions = current.permissions + granted, grantedAt = now())
        val entry = Entry(encode(grant), grant)
        if (index >= 0) next[index] = entry else next += entry
        val readable = shown(next)
        if (readable.size > maxOf(LIMIT, grants.size)) {
            readable.filter { it.origin != site }.minByOrNull { it.grantedAt }?.let { oldest -> next.removeAll { it.grant == oldest } }
        }
        save(next)
    }

    @Synchronized
    fun revoke(origin: String, permission: SiteCapability?): Set<SiteCapability> {
        val site = SiteOrigin.of(origin) ?: origin
        val grant = grants.firstOrNull { it.origin == site } ?: return emptySet()
        val revoked = if (permission == null) grant.permissions else setOf(permission).intersect(grant.permissions)
        if (revoked.isEmpty()) return emptySet()
        val left = grant.permissions - revoked
        val kept = grant.copy(permissions = left)
        save(if (left.isEmpty()) entries.filter { it.grant?.origin != site } else entries.map { if (it.grant == grant) Entry(encode(kept), kept) else it })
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
        return (runCatching { Json.parseToJsonElement(stored) }.getOrNull() as? JsonArray ?: listOf(JsonPrimitive(stored)))
            .map { it.toString() }
            .map { Entry(it, decode(it)) }
            .filter { it.grant == null || it.grant.permissions.isEmpty() || seen.add(it.grant.origin) }
    }

    companion object {
        const val KEY = "browsing.sitePermissions"
        const val LIMIT = 200

        private fun encode(grant: SiteGrant): String = JSONObject()
            .put("origin", grant.origin)
            .put("host", grant.host)
            .put("permissions", JSONArray(grant.permissions.sortedBy { it.ordinal }.map { it.raw } + grant.otherPermissions))
            .put("grantedAt", grant.grantedAt)
            .toString()

        private fun decode(text: String): SiteGrant? = runCatching {
            val item = JSONObject(text)
            val origin = item.get("origin") as String
            val host = if (item.isNull("host")) "" else item.get("host") as String
            val names = item.getJSONArray("permissions").let { list -> List(list.length()) { list.get(it) as String } }
            val (known, others) = names.partition { SiteCapability.of(it) != null }
            SiteGrant(origin, host.ifEmpty { origin }, known.mapNotNull(SiteCapability::of).toSet(), item.optLong("grantedAt"), others)
        }.getOrNull()?.takeIf { it.origin.isNotEmpty() }

        private fun shown(entries: List<Entry>): List<SiteGrant> = sorted(entries.mapNotNull { it.grant }.filter { it.permissions.isNotEmpty() })

        private fun sorted(list: List<SiteGrant>): List<SiteGrant> = list.sortedWith(compareBy<SiteGrant> { it.host }.thenBy { it.origin })
    }
}
