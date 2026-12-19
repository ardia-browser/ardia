package com.ardia.logins

class CsvLogin(val origin: String, val username: String, val password: CharArray)

sealed interface PasswordCsvRead {
    class Logins(val logins: List<CsvLogin>, val skipped: Int) : PasswordCsvRead

    data object NotPasswords : PasswordCsvRead
}

object PasswordCsv {
    const val LARGEST_FILE_BYTES = 8 * 1024 * 1024
    const val MOST_LOGINS = 10_000
    private val URL_KEYS = listOf("url", "login_uri", "website", "web site", "origin", "hostname", "login url")
    private val USER_KEYS = listOf("username", "login_username", "login", "user", "email", "user name")
    private val PASSWORD_KEYS = listOf("password", "login_password", "pass")

    fun read(text: String): PasswordCsvRead {
        val rows = rows(text)
        val header = rows.firstOrNull()?.map { it.trim().lowercase() } ?: return PasswordCsvRead.NotPasswords
        fun column(keys: List<String>) = keys.firstNotNullOfOrNull { key -> header.indexOf(key).takeIf { it >= 0 } }
        val url = column(URL_KEYS) ?: return PasswordCsvRead.NotPasswords
        val password = column(PASSWORD_KEYS) ?: return PasswordCsvRead.NotPasswords
        val user = column(USER_KEYS)
        val logins = ArrayList<CsvLogin>()
        var skipped = 0
        for (row in rows.drop(1)) {
            val login = login(row.getOrNull(url), user?.let(row::getOrNull).orEmpty(), row.getOrNull(password))
            if (login == null || logins.size >= MOST_LOGINS) skipped += 1 else logins += login
        }
        return PasswordCsvRead.Logins(logins, skipped)
    }

    private fun login(url: String?, username: String, password: String?): CsvLogin? {
        if (url == null || password.isNullOrEmpty()) return null
        if (password.toByteArray(Charsets.UTF_8).size > LoginSubmits.LONGEST_PASSWORD_BYTES) return null
        if (!LoginSubmits.usernameFits(username)) return null
        val origin = PageOrigin.ofUrl(lowercaseOrigin(url.trim())) ?: return null
        return CsvLogin(LoginOrigin(origin.host, origin.port).serialized, username, password.toCharArray())
    }

    private fun lowercaseOrigin(url: String): String {
        val pathAt = url.indexOfAny(charArrayOf('/', '?', '#'), "https://".length.coerceAtMost(url.length))
        return if (pathAt < 0) url.lowercase() else url.substring(0, pathAt).lowercase() + url.substring(pathAt)
    }

    internal fun rows(text: String): List<List<String>> {
        val rows = ArrayList<List<String>>()
        var row = ArrayList<String>()
        val field = StringBuilder()
        var quoted = false
        fun endRow() {
            row += field.toString()
            field.clear()
            if (!(row.size == 1 && row[0].isEmpty())) rows += row
            row = ArrayList()
        }
        val body = text.removePrefix("\uFEFF")
        var at = 0
        while (at < body.length) {
            val char = body[at++]
            if (quoted) {
                when {
                    char != '"' -> field.append(char)
                    body.getOrNull(at) == '"' -> {
                        field.append('"')
                        at += 1
                    }
                    else -> quoted = false
                }
                continue
            }
            when (char) {
                '"' -> if (field.isEmpty()) quoted = true else field.append(char)
                ',' -> {
                    row += field.toString()
                    field.clear()
                }
                '\r' -> {
                    if (body.getOrNull(at) == '\n') at += 1
                    endRow()
                }
                '\n' -> endRow()
                else -> field.append(char)
            }
        }
        if (field.isNotEmpty() || row.isNotEmpty()) endRow()
        return rows
    }
}
