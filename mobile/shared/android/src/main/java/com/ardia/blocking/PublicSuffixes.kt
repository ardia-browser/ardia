package com.ardia.blocking

import android.util.Log
import java.io.InputStream
import java.net.IDN

internal class PublicSuffixes private constructor(
    private val rules: LongHashSet,
    private val wildcards: LongHashSet,
    private val exceptions: LongHashSet,
) {
    val isLoaded: Boolean = rules.size > 0 || wildcards.size > 0

    fun registrableStart(chars: CharArray, start: Int, end: Int, labels: IntArray): Int {
        if (!isLoaded || isAddress(chars, start, end)) return start
        var count = 0
        labels[count++] = start
        for (index in start until end) {
            if (chars[index] == '.' && index + 1 < end) {
                if (count == labels.size) {
                    System.arraycopy(labels, 1, labels, 0, labels.size - 1)
                    count--
                }
                labels[count++] = index + 1
            }
        }
        var suffixLabel = count - 1
        for (label in 0 until count) {
            val from = labels[label]
            val hash = HostHash.of(chars, from, end)
            if (exceptions.contains(hash)) {
                suffixLabel = label + 1
                break
            }
            if (rules.contains(hash)) {
                suffixLabel = label
                break
            }
            if (label + 1 < count && wildcards.contains(HostHash.of(chars, labels[label + 1], end))) {
                suffixLabel = label
                break
            }
        }
        if (suffixLabel <= 0) return start
        return labels[suffixLabel - 1]
    }

    fun isSuffix(hashes: LongArray, index: Int, count: Int): Boolean =
        !isLoaded || index == count - 1 || rules.contains(hashes[index]) || wildcards.contains(hashes[index]) ||
            (wildcards.contains(hashes[index + 1]) && !exceptions.contains(hashes[index]))

    fun registrableDomain(host: String): String {
        val chars = host.lowercase().toCharArray()
        val start = registrableStart(chars, 0, chars.size, IntArray(RequestContext.MAX_LABELS))
        return String(chars, start, chars.size - start)
    }

    private fun isAddress(chars: CharArray, start: Int, end: Int): Boolean {
        if (start < end && chars[start] == '[') return true
        for (index in start until end) {
            val char = chars[index]
            if (char != '.' && char !in '0'..'9') return false
        }
        return true
    }

    companion object {
        private const val TAG = "PublicSuffixes"
        private const val RESOURCE_PATH = "/com/ardia/blocking/public_suffix_list.dat"

        val shared: PublicSuffixes by lazy {
            load(PublicSuffixes::class.java.getResourceAsStream(RESOURCE_PATH)) { reason ->
                runCatching { Log.e(TAG, "Public suffix list unavailable; failing safe: $reason") }
            }
        }

        private fun empty(): PublicSuffixes = PublicSuffixes(LongHashSet(0), LongHashSet(0), LongHashSet(0))

        internal fun load(stream: InputStream?, onFailure: (String) -> Unit = {}): PublicSuffixes {
            if (stream == null) {
                onFailure("bundled public_suffix_list.dat is missing")
                return empty()
            }
            val rules = LongHashSet(16384)
            val wildcards = LongHashSet(512)
            val exceptions = LongHashSet(32)
            val error = runCatching {
                stream.bufferedReader(Charsets.UTF_8).useLines { lines ->
                    for (raw in lines) {
                        val line = raw.trim()
                        if (line.isEmpty() || line.startsWith("//")) continue
                        when {
                            line.startsWith("!") -> exceptions.add(HostHash.of(ascii(line.substring(1))))
                            line.startsWith("*.") -> wildcards.add(HostHash.of(ascii(line.substring(2))))
                            else -> rules.add(HostHash.of(ascii(line)))
                        }
                    }
                }
            }.exceptionOrNull()
            if (error != null) {
                onFailure("could not read public_suffix_list.dat: ${error.message ?: error.javaClass.simpleName}")
                return empty()
            }
            if (rules.size == 0 && wildcards.size == 0) {
                onFailure("public_suffix_list.dat contained no rules")
                return empty()
            }
            return PublicSuffixes(rules, wildcards, exceptions)
        }

        private fun ascii(rule: String): String {
            if (rule.all { it.code < 0x80 }) return rule.lowercase()
            return runCatching { IDN.toASCII(rule, IDN.ALLOW_UNASSIGNED).lowercase() }.getOrDefault(rule.lowercase())
        }
    }
}
