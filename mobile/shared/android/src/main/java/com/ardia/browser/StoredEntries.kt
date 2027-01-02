package com.ardia.browser

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive

internal fun storedEntries(text: String?): List<String> {
    if (text.isNullOrBlank()) return emptyList()
    val entries = runCatching { Json.parseToJsonElement(text) }.getOrNull() as? JsonArray ?: listOf(JsonPrimitive(text))
    return entries.map { it.toString() }
}
