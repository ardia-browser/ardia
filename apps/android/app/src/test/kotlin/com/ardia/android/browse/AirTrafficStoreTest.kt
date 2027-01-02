package com.ardia.android.browse

import com.ardia.android.testing.MemorySharedPreferences
import com.ardia.android.ui.AirTrafficWords
import com.ardia.android.ui.RuleDraft
import com.ardia.mobile.LinkRuleCondition
import org.json.JSONArray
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

    private fun site(id: String) = """{"id":"$id","enabled":true,"kind":"site","text":"$id.example","spaceId":null,"incognito":true}"""

    private fun seed(vararg entries: String) = preferences.edit().putString(AirTrafficStore.KEY, entries.joinToString(",", "[", "]")).apply()

    private fun saved() = checkNotNull(preferences.getString(AirTrafficStore.KEY, null))

    private fun storedOrder() = JSONArray(saved()).let { list -> (0 until list.length()).map { list.optJSONObject(it)?.optString("id") ?: list.get(it).toString() } }

    @Test
    fun anUnreadableRuleHidesOnlyItselfAndKeepsItsPlaceThroughEveryEdit() {
        val future = """{ "id" : "future", "kind" : "header", "text" : "X-Team", "ratio" : 0.10, "big" : 1e999 }"""
        seed(site("a"), future, site("b"), "7")
        val store = store()
        assertEquals(listOf("a", "b"), store.rules.value.map { it.id })
        assertEquals(AirTrafficRoute.Incognito, store.route("https://b.example/"))
        assertNotNull(store.add(LinkRuleCondition.Any, spaceId = "home", incognito = false))
        assertTrue(store.update(store.rules.value[1].copy(condition = LinkRuleCondition.Site("gitlab.com"))))
        store.setEnabled("a", false)
        assertEquals(listOf("a", "future", "b", "7", "rule-1"), storedOrder())
        store.delete("a")
        assertEquals(listOf("future", "b", "7", "rule-1"), storedOrder())
        assertEquals(store.rules.value, store().rules.value)
        store.delete("b")
        store.delete("rule-1")
        assertTrue(store.rules.value.isEmpty())
        assertEquals("[$future,7]", saved())
    }

    @Test
    fun aRuleWithAFieldOfAnotherTypeIsUnreadable() {
        val odd = listOf(
            """{"id":1,"kind":"any","incognito":true}""",
            """{"id":"a","kind":["any"],"incognito":true}""",
            """{"id":"b","kind":"site","text":["a.com"],"incognito":true}""",
            """{"id":"c","kind":"any","spaceId":{"id":"work"}}""",
            """{"id":"d","kind":"any","enabled":"no","incognito":true}""",
            """{"id":"e","kind":"any","incognito":"yes"}""",
        )
        seed(*odd.toTypedArray(), """{"id":"ok","kind":"any","text":null,"enabled":null,"incognito":true}""")
        val store = store()
        assertEquals(listOf("ok"), store.rules.value.map { it.id })
        store.delete("ok")
        assertEquals(odd.joinToString(",", "[", "]"), saved())
    }

    @Test
    fun textThatIsNotAListIsKeptWhenARuleIsAdded() {
        for (raw in listOf("nope", "{broken", """{"id":"a"}""", "\"text\"")) {
            preferences.edit().putString(AirTrafficStore.KEY, raw).apply()
            val store = store()
            assertTrue(store.rules.value.isEmpty())
            val rule = checkNotNull(store.add(LinkRuleCondition.Any, spaceId = null, incognito = true))
            store.setEnabled(rule.id, false)
            assertEquals(listOf(raw, rule.id), storedOrder())
            assertEquals(store.rules.value, store().rules.value)
        }
    }

    @Test
    fun rulesPastTheLimitStayStoredAndRepeatedIdsDoNot() {
        val count = AirTrafficRules.MOST_RULES + 2
        seed(*Array(count) { site("r$it") }, site("r1"))
        val store = store()
        assertEquals(AirTrafficRules.MOST_RULES, store.rules.value.size)
        store.delete("r0")
        assertTrue(store.isFull)
        assertEquals("r100", store.rules.value.last().id)
        assertEquals((1 until count).map { "r$it" }, storedOrder())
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
}
