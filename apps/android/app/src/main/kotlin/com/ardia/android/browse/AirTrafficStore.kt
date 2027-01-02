package com.ardia.android.browse

import android.content.Context
import android.content.SharedPreferences
import com.ardia.mobile.LinkRule
import com.ardia.mobile.LinkRuleCondition
import com.ardia.mobile.linkRuleProblem
import com.ardia.mobile.matchAirTrafficRule
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

enum class LinkConditionKind(val wire: String, val label: String) {
    Any("any", "Any Link"),
    Site("site", "Site"),
    Pattern("pattern", "Pattern"),
    Contains("contains", "Contains"),
    Equals("equals", "Equals"),
    ;

    val needsText: Boolean get() = this != Any

    fun condition(text: String): LinkRuleCondition = when (this) {
        Any -> LinkRuleCondition.Any
        Site -> LinkRuleCondition.Site(text.trim())
        Pattern -> LinkRuleCondition.Pattern(text.trim())
        Contains -> LinkRuleCondition.Contains(text)
        Equals -> LinkRuleCondition.Equals(text.trim())
    }

    companion object {
        fun of(wire: String?): LinkConditionKind? = entries.firstOrNull { it.wire == wire }

        fun of(condition: LinkRuleCondition): LinkConditionKind = when (condition) {
            is LinkRuleCondition.Site -> Site
            is LinkRuleCondition.Pattern -> Pattern
            is LinkRuleCondition.Contains -> Contains
            is LinkRuleCondition.Equals -> Equals
            else -> Any
        }

        fun textOf(condition: LinkRuleCondition): String = when (condition) {
            is LinkRuleCondition.Site -> condition.host
            is LinkRuleCondition.Pattern -> condition.pattern
            is LinkRuleCondition.Contains -> condition.text
            is LinkRuleCondition.Equals -> condition.text
            else -> ""
        }
    }
}

data class AirTrafficRule(
    val id: String,
    val enabled: Boolean,
    val condition: LinkRuleCondition,
    val spaceId: String?,
    val incognito: Boolean,
) {
    val hasTarget: Boolean get() = incognito || !spaceId.isNullOrBlank()

    val route: AirTrafficRoute? get() = when {
        incognito -> AirTrafficRoute.Incognito
        !spaceId.isNullOrBlank() -> AirTrafficRoute.Space(spaceId)
        else -> null
    }

    fun linkRule(): LinkRule = LinkRule(id = id, enabled = enabled && hasTarget, condition = condition)
}

sealed interface AirTrafficRoute {
    data object Incognito : AirTrafficRoute
    data class Space(val spaceId: String) : AirTrafficRoute
}

internal data class LoadedAirTrafficRules(
    val rules: List<AirTrafficRule>,
    val kept: List<Any>,
)

object AirTrafficRules {
    const val MOST_RULES = 100
    const val TARGET_MISSING = "Choose where matching links open."

    fun problem(condition: LinkRuleCondition): String? = linkRuleProblem(condition)

    fun problem(rule: AirTrafficRule): String? = problem(rule.condition) ?: TARGET_MISSING.takeUnless { rule.hasTarget }

    fun route(rules: List<AirTrafficRule>, href: String): AirTrafficRoute? {
        val usable = rules.take(MOST_RULES)
        if (usable.none { it.enabled && it.hasTarget }) return null
        val id = runCatching { matchAirTrafficRule(usable.map(AirTrafficRule::linkRule), href) }.getOrNull() ?: return null
        return usable.firstOrNull { it.id == id }?.route
    }

    fun encode(rules: List<AirTrafficRule>): String = encode(rules, emptyList())

    internal fun encode(rules: List<AirTrafficRule>, kept: List<Any>): String = JSONArray().apply {
        rules.take(MOST_RULES).forEach { rule ->
            put(
                JSONObject()
                    .put("id", rule.id)
                    .put("enabled", rule.enabled)
                    .put("kind", LinkConditionKind.of(rule.condition).wire)
                    .put("text", LinkConditionKind.textOf(rule.condition))
                    .put("spaceId", rule.spaceId ?: JSONObject.NULL)
                    .put("incognito", rule.incognito),
            )
        }
        kept.forEach { put(it) }
    }.toString()

    fun decode(text: String?): List<AirTrafficRule> = decodeWithKept(text).rules

    internal fun decodeWithKept(text: String?): LoadedAirTrafficRules {
        if (text.isNullOrBlank()) return LoadedAirTrafficRules(emptyList(), emptyList())
        val array = runCatching { JSONArray(text) }.getOrNull() ?: return LoadedAirTrafficRules(emptyList(), emptyList())
        val rules = ArrayList<AirTrafficRule>()
        val kept = ArrayList<Any>()
        val seen = HashSet<String>()
        for (index in 0 until array.length()) {
            val raw = array.opt(index) ?: JSONObject.NULL
            val item = raw as? JSONObject
            if (item == null) {
                kept.add(raw)
                continue
            }
            val id = (item.opt("id") as? String)?.takeIf { it.isNotBlank() }
            val kind = LinkConditionKind.of(item.opt("kind") as? String)
            val rawText = item.opt("text")
            val textValue = when {
                rawText == null || rawText === JSONObject.NULL -> ""
                rawText is String -> rawText
                else -> null
            }
            val rawSpaceId = item.opt("spaceId")
            val spaceIdValid = rawSpaceId == null || rawSpaceId === JSONObject.NULL || rawSpaceId is String
            val rawEnabled = item.opt("enabled")
            val enabled = when {
                rawEnabled == null || rawEnabled === JSONObject.NULL -> true
                rawEnabled is Boolean -> rawEnabled
                else -> null
            }
            val rawIncognito = item.opt("incognito")
            val incognito = when {
                rawIncognito == null || rawIncognito === JSONObject.NULL -> false
                rawIncognito is Boolean -> rawIncognito
                else -> null
            }
            if (id == null || kind == null || textValue == null || !spaceIdValid || enabled == null || incognito == null) {
                kept.add(raw)
                continue
            }
            if (!seen.add(id)) continue
            if (rules.size >= MOST_RULES) {
                kept.add(raw)
                continue
            }
            rules.add(
                AirTrafficRule(
                    id = id,
                    enabled = enabled,
                    condition = kind.condition(textValue),
                    spaceId = (rawSpaceId as? String)?.takeIf { it.isNotBlank() },
                    incognito = incognito,
                ),
            )
        }
        return LoadedAirTrafficRules(rules, kept)
    }
}

class AirTrafficStore(
    private val preferences: SharedPreferences,
    private val newId: () -> String = { UUID.randomUUID().toString() },
) {
    private val kept: List<Any>
    private val rulesState: MutableStateFlow<List<AirTrafficRule>>
    val rules: StateFlow<List<AirTrafficRule>>

    init {
        val loaded = AirTrafficRules.decodeWithKept(preferences.getString(KEY, null))
        kept = loaded.kept
        rulesState = MutableStateFlow(loaded.rules)
        rules = rulesState.asStateFlow()
    }

    val isFull: Boolean get() = rulesState.value.size >= AirTrafficRules.MOST_RULES

    fun route(href: String): AirTrafficRoute? = AirTrafficRules.route(rulesState.value, href)

    fun add(condition: LinkRuleCondition, spaceId: String?, incognito: Boolean): AirTrafficRule? {
        if (isFull) return null
        val rule = AirTrafficRule(newId(), enabled = true, condition = condition, spaceId = spaceId.takeUnless { incognito }, incognito = incognito)
        if (AirTrafficRules.problem(rule) != null) return null
        save(rulesState.value + rule)
        return rule
    }

    fun update(rule: AirTrafficRule): Boolean {
        val current = rulesState.value
        if (current.none { it.id == rule.id } || AirTrafficRules.problem(rule) != null) return false
        save(current.map { if (it.id == rule.id) rule.copy(spaceId = rule.spaceId.takeUnless { rule.incognito }) else it })
        return true
    }

    fun setEnabled(id: String, enabled: Boolean) {
        save(rulesState.value.map { if (it.id == id) it.copy(enabled = enabled) else it })
    }

    fun delete(id: String) {
        save(rulesState.value.filterNot { it.id == id })
    }

    private fun save(rules: List<AirTrafficRule>) {
        val visible = rules.take(AirTrafficRules.MOST_RULES)
        rulesState.value = visible
        preferences.edit().putString(KEY, AirTrafficRules.encode(visible, kept)).apply()
    }

    companion object {
        const val PREFERENCES = "ardia-air-traffic"
        const val KEY = "rules"

        fun live(context: Context): AirTrafficStore =
            AirTrafficStore((context.applicationContext ?: context).getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE))
    }
}
