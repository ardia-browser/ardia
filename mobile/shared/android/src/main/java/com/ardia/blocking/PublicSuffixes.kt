package com.ardia.blocking

import android.util.Log
import java.io.EOFException
import java.io.FileNotFoundException
import java.io.InputStream
import java.io.InputStreamReader
import java.net.IDN

internal class PublicSuffixes private constructor(
    private val rules: LongHashSet,
    private val wildcards: LongHashSet,
    private val exceptions: LongHashSet,
    private val isRead: Boolean = true,
) {
    fun registrableStart(chars: CharArray, start: Int, end: Int, labels: IntArray): Int {
        if (!isRead || isAddress(chars, start, end)) return start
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
        !isRead || index == count - 1 || rules.contains(hashes[index]) || wildcards.contains(hashes[index]) ||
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
        const val RULE_COUNT = 10_419
        private const val TAG = "ArdiaBlocking"
        private const val LIST = "/com/ardia/blocking/public_suffix_list.dat"

        val shared: PublicSuffixes by lazy {
            read(PublicSuffixes::class.java.getResourceAsStream(LIST)) { error ->
                Log.e(TAG, "the public suffix list can't be read, so a site covers only itself", error)
            }
        }

        fun read(list: InputStream?, onFailure: (Exception) -> Unit): PublicSuffixes = try {
            parse(list ?: throw FileNotFoundException(LIST))
        } catch (error: Exception) {
            onFailure(error)
            PublicSuffixes(LongHashSet(0), LongHashSet(0), LongHashSet(0), isRead = false)
        }

        private fun parse(list: InputStream): PublicSuffixes {
            val text = InputStreamReader(list, Charsets.UTF_8.newDecoder()).use { it.readText() }
            val rules = LongHashSet(16384)
            val wildcards = LongHashSet(512)
            val exceptions = LongHashSet(32)
            var count = 0
            for (raw in text.lineSequence()) {
                val line = raw.trim()
                if (line.isEmpty() || line.startsWith("//")) continue
                count++
                when {
                    line.startsWith("!") -> exceptions.add(HostHash.of(ascii(line.substring(1))))
                    line.startsWith("*.") -> wildcards.add(HostHash.of(ascii(line.substring(2))))
                    else -> rules.add(HostHash.of(ascii(line)))
                }
            }
            if (count != RULE_COUNT) throw EOFException("$count of $RULE_COUNT rules")
            if (!text.endsWith('\n')) throw EOFException("no newline after the last rule")
            return PublicSuffixes(rules, wildcards, exceptions)
        }

        private fun ascii(rule: String): String {
            if (rule.all { it.code < 0x80 }) return rule.lowercase()
            return runCatching { IDN.toASCII(rule, IDN.ALLOW_UNASSIGNED).lowercase() }.getOrDefault(rule.lowercase())
        }
    }
}
