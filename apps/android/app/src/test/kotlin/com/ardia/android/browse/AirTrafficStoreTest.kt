package com.ardia.android.browse

import com.ardia.android.testing.MemorySharedPreferences
import com.ardia.android.ui.AirTrafficWords
import com.ardia.android.ui.RuleDraft
import com.ardia.mobile.LinkRuleCondition
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AirTrafficStoreTest {
    private val preferences = MemorySharedPreferences()
    private var serial = 0

    private fun store() = AirTrafficStore(preferences) { "rule-${++serial}" }

    @Test
    fun aSiteRuleSendsMatchingLinksToItsSpaceAndLeavesOthersAlone() {
        val store = store()
        assertNotNull(store.add(LinkRuleCondition.Site("github.com"), spaceId = "work", incognito = false))
        assertEquals(AirTrafficRoute.Space("work"), store.route("https://github.com/ardia/ardia/pull/1"))
        assertEquals(AirTrafficRoute.Space("work"), store.route("https://gist.github.com/someone"))
        assertNull(store.route("https://example.com/"))
    }

    @Test
    fun theFirstMatchingEnabledRuleWins() {
        val store = store()
        val incognito = checkNotNull(store.add(LinkRuleCondition.Contains("bank"), spaceId = null, incognito = true))
        store.add(LinkRuleCondition.Any, spaceId = "home", incognito = false)
        assertEquals(AirTrafficRoute.Incognito, store.route("https://mybank.example/login"))
        assertEquals(AirTrafficRoute.Space("home"), store.route("https://news.example/"))
        store.setEnabled(incognito.id, false)
        assertEquals(AirTrafficRoute.Space("home"), store.route("https://mybank.example/login"))
    }

    @Test
    fun patternAndEqualsRulesMatchThroughTheSharedCore() {
        val store = store()
        store.add(LinkRuleCondition.Pattern("*://*.figma.com/*"), spaceId = "design", incognito = false)
        store.add(LinkRuleCondition.Equals("https://example.com/secret"), spaceId = null, incognito = true)
        assertEquals(AirTrafficRoute.Space("design"), store.route("https://www.figma.com/file/abc"))
        assertEquals(AirTrafficRoute.Incognito, store.route("https://example.com/secret"))
        assertNull(store.route("https://example.com/secret/more"))
    }

    @Test
    fun nonWebLinksNeverRoute() {
        val store = store()
        store.add(LinkRuleCondition.Any, spaceId = null, incognito = true)
        assertNull(store.route("javascript:alert(1)"))
        assertNull(store.route("file:///sdcard/secret.txt"))
        assertEquals(AirTrafficRoute.Incognito, store.route("https://example.com/"))
    }

    @Test
    fun invalidConditionsAndMissingTargetsAreRejected() {
        val store = store()
        assertNotNull(AirTrafficRules.problem(LinkRuleCondition.Site("")))
        assertNotNull(AirTrafficRules.problem(LinkRuleCondition.Pattern("not a pattern")))
        assertNull(AirTrafficRules.problem(LinkRuleCondition.Site("example.com")))
        assertNull(store.add(LinkRuleCondition.Site(""), spaceId = null, incognito = true))
        assertNull(store.add(LinkRuleCondition.Site("example.com"), spaceId = null, incognito = false))
        assertTrue(store.rules.value.isEmpty())
        val draft = RuleDraft.blank().copy(text = "example.com", incognito = false, spaceId = null)
        assertEquals(AirTrafficRules.TARGET_MISSING, draft.problem())
        assertNull(draft.copy(incognito = true).problem())
    }

    @Test
    fun rulesSurviveReopeningAndCorruptStorageIsIgnored() {
        val first = store()
        first.add(LinkRuleCondition.Site("github.com"), spaceId = "work", incognito = false)
        val kept = checkNotNull(first.add(LinkRuleCondition.Contains("bank"), spaceId = "ignored", incognito = true))
        assertNull(kept.spaceId)
        first.setEnabled("rule-1", false)
        val reopened = store()
        assertEquals(first.rules.value, reopened.rules.value)
        assertFalse(reopened.rules.value.first().enabled)
        preferences.edit().putString(AirTrafficStore.KEY, "{not json").apply()
        assertTrue(store().rules.value.isEmpty())
        preferences.edit().putString(AirTrafficStore.KEY, """[{"id":"a","kind":"site","text":"a.com","incognito":true},{"id":"a","kind":"any","incognito":true},{"kind":"any"},{"id":"b","kind":"teleport"}]""").apply()
        assertEquals(listOf("a"), store().rules.value.map { it.id })
    }

    @Test
    fun editingAndDeletingRulesPersist() {
        val store = store()
        val rule = checkNotNull(store.add(LinkRuleCondition.Site("github.com"), spaceId = "work", incognito = false))
        assertTrue(store.update(rule.copy(condition = LinkRuleCondition.Site("gitlab.com"))))
        assertFalse(store.update(rule.copy(id = "missing")))
        assertFalse(store.update(rule.copy(condition = LinkRuleCondition.Site(""))))
        assertEquals(AirTrafficRoute.Space("work"), store().route("https://gitlab.com/x"))
        store.delete(rule.id)
        assertTrue(store().rules.value.isEmpty())
    }

    @Test
    fun noMoreThanOneHundredRulesAreKept() {
        val store = store()
        repeat(AirTrafficRules.MOST_RULES) { store.add(LinkRuleCondition.Site("site$it.example"), spaceId = null, incognito = true) }
        assertTrue(store.isFull)
        assertNull(store.add(LinkRuleCondition.Any, spaceId = null, incognito = true))
        assertEquals(AirTrafficRules.MOST_RULES, store().rules.value.size)
    }

    @Test
    fun draftsRoundTripAndDescribeTheirRule() {
        val rule = AirTrafficRule("r", enabled = true, condition = LinkRuleCondition.Site("github.com"), spaceId = "work", incognito = false)
        assertEquals(rule, RuleDraft.of(rule).rule())
        assertEquals("Links on github.com", AirTrafficWords.condition(rule))
        assertEquals("Opens in Work", AirTrafficWords.target(rule, mapOf("work" to "Work")))
        assertEquals("Opens in ${AirTrafficWords.MISSING_SPACE}", AirTrafficWords.target(rule, emptyMap()))
        assertEquals("Opens in Incognito", AirTrafficWords.target(rule.copy(incognito = true, spaceId = null), emptyMap()))
        assertEquals(LinkConditionKind.Any, LinkConditionKind.of(LinkRuleCondition.Any))
    }

    @Test
    fun unreadableRulesStayOutOfTheWayAndSurviveEdits() {
        val future = JSONObject()
            .put("id", "future-1")
            .put("enabled", true)
            .put("kind", "header")
            .put("text", "X-Team: core")
            .put("caseSensitive", false)
            .put("priority", 7)
            .put("meta", JSONObject().put("nested", true))
        val initial = JSONArray()
            .put(JSONObject().put("id", "a").put("enabled", true).put("kind", "site").put("text", "github.com").put("spaceId", "work").put("incognito", false))
            .put(future)
            .put(JSONObject().put("id", "b").put("enabled", true).put("kind", "contains").put("text", "bank").put("spaceId", JSONObject.NULL).put("incognito", true))
        preferences.edit().putString(AirTrafficStore.KEY, initial.toString()).apply()

        val store = store()
        assertEquals(listOf("a", "b"), store.rules.value.map { it.id })
        assertEquals(AirTrafficRoute.Space("work"), store.route("https://github.com/ardia/ardia"))
        assertEquals(AirTrafficRoute.Incognito, store.route("https://mybank.example/login"))

        val added = checkNotNull(store.add(LinkRuleCondition.Any, spaceId = "home", incognito = false))
        assertTrue(store.update(store.rules.value.first().copy(condition = LinkRuleCondition.Site("gitlab.com"))))
        store.setEnabled("b", false)
        store.delete("b")

        val stored = JSONArray(checkNotNull(preferences.getString(AirTrafficStore.KEY, null)))
        assertEquals(3, stored.length())
        val preserved = (0 until stored.length()).mapNotNull { stored.optJSONObject(it) }.firstOrNull { it.optString("id") == "future-1" }
        assertNotNull(preserved)
        assertEquals("header", preserved?.getString("kind"))
        assertEquals("X-Team: core", preserved?.getString("text"))
        assertEquals(false, preserved?.getBoolean("caseSensitive"))
        assertEquals(7, preserved?.getInt("priority"))
        assertEquals(true, preserved?.getJSONObject("meta")?.getBoolean("nested"))

        val reopened = store()
        assertEquals(listOf("a", added.id), reopened.rules.value.map { it.id })
        assertEquals(AirTrafficRoute.Space("work"), reopened.route("https://gitlab.com/org/repo"))

        reopened.delete("a")
        reopened.delete(added.id)
        assertTrue(reopened.rules.value.isEmpty())
        val afterClear = JSONArray(checkNotNull(preferences.getString(AirTrafficStore.KEY, null)))
        assertEquals(1, afterClear.length())
        assertEquals("future-1", afterClear.getJSONObject(0).getString("id"))
        assertEquals("header", afterClear.getJSONObject(0).getString("kind"))
    }

    @Test
    fun nullTextDecodesEmptyAndWrongFieldTypesStayInKept() {
        val nullTextRule = JSONObject()
            .put("id", "null-text")
            .put("enabled", JSONObject.NULL)
            .put("kind", "contains")
            .put("text", JSONObject.NULL)
            .put("spaceId", "work")
            .put("incognito", JSONObject.NULL)
        val numericId = JSONObject()
            .put("id", 123)
            .put("kind", "site")
            .put("text", "example.com")
            .put("incognito", true)
        val arrayText = JSONObject()
            .put("id", "multi-text")
            .put("kind", "site")
            .put("text", JSONArray().put("a.com").put("b.com"))
            .put("incognito", true)
        val numericSpaceId = JSONObject()
            .put("id", "bad-space")
            .put("kind", "site")
            .put("text", "example.com")
            .put("spaceId", 99)
            .put("incognito", false)
        val stringEnabled = JSONObject()
            .put("id", "bad-enabled")
            .put("enabled", "yes")
            .put("kind", "site")
            .put("text", "example.com")
            .put("incognito", true)
        val stringIncognito = JSONObject()
            .put("id", "bad-incognito")
            .put("enabled", true)
            .put("kind", "site")
            .put("text", "example.com")
            .put("incognito", "true")
        val initial = JSONArray()
            .put(nullTextRule)
            .put(numericId)
            .put(arrayText)
            .put(numericSpaceId)
            .put(stringEnabled)
            .put(stringIncognito)
        preferences.edit().putString(AirTrafficStore.KEY, initial.toString()).apply()

        val store = store()
        assertEquals(1, store.rules.value.size)
        val decoded = store.rules.value.single()
        assertEquals("null-text", decoded.id)
        assertEquals(LinkRuleCondition.Contains(""), decoded.condition)
        assertTrue(decoded.enabled)
        assertFalse(decoded.incognito)
        assertEquals("work", decoded.spaceId)

        store.delete("null-text")
        assertTrue(store.rules.value.isEmpty())
        val stored = JSONArray(checkNotNull(preferences.getString(AirTrafficStore.KEY, null)))
        assertEquals(5, stored.length())
        assertEquals(123, stored.getJSONObject(0).getInt("id"))
        assertEquals("a.com", stored.getJSONObject(1).getJSONArray("text").getString(0))
        assertEquals("b.com", stored.getJSONObject(1).getJSONArray("text").getString(1))
        assertEquals(99, stored.getJSONObject(2).getInt("spaceId"))
        assertEquals("yes", stored.getJSONObject(3).getString("enabled"))
        assertEquals("true", stored.getJSONObject(4).getString("incognito"))
    }

    @Test
    fun unreadableRuleWithSameIdDoesNotBlockLaterReadableRule() {
        val raw = JSONArray()
            .put(JSONObject().put("id", "shared").put("kind", "header").put("text", "X-Env"))
            .put(JSONObject().put("id", "shared").put("enabled", true).put("kind", "site").put("text", "example.com").put("incognito", true))
        preferences.edit().putString(AirTrafficStore.KEY, raw.toString()).apply()

        val store = store()
        assertEquals(listOf("shared"), store.rules.value.map { it.id })
        assertEquals(AirTrafficRoute.Incognito, store.route("https://example.com/path"))
    }

    @Test
    fun nonObjectElementsAndOverflowRulesArePreserved() {
        val raw = JSONArray()
            .put(JSONObject.NULL)
            .put(42)
            .put("bad")
        repeat(AirTrafficRules.MOST_RULES + 2) { index ->
            raw.put(
                JSONObject()
                    .put("id", "r$index")
                    .put("enabled", true)
                    .put("kind", "site")
                    .put("text", "site$index.example")
                    .put("incognito", true),
            )
        }
        preferences.edit().putString(AirTrafficStore.KEY, raw.toString()).apply()

        val store = store()
        assertEquals(AirTrafficRules.MOST_RULES, store.rules.value.size)
        assertTrue(store.isFull)
        store.delete("r0")

        val stored = JSONArray(checkNotNull(preferences.getString(AirTrafficStore.KEY, null)))
        assertEquals(AirTrafficRules.MOST_RULES - 1 + 3 + 2, stored.length())
        val reopened = store()
        assertEquals(AirTrafficRules.MOST_RULES, reopened.rules.value.size)
        assertEquals("r100", reopened.rules.value.last().id)
    }
}
