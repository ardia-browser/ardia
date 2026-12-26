package com.ardia.logins

class CsvLogin(val origin: String, val username: String, val password: CharArray)

sealed interface PasswordCsvRead {
    class Logins(val logins: List<CsvLogin>, val skipped: Int, val overflow: Int) : PasswordCsvRead

    data object NotPasswords : PasswordCsvRead
}

object PasswordCsv {
    const val LARGEST_FILE_MB = 8
    const val LARGEST_FILE_BYTES = LARGEST_FILE_MB * 1024 * 1024
    private const val HTTPS = "https://"
    private const val HTTP_REALM = "httprealm"
    private val URL_KEYS = listOf("url", "login_uri", "website", "web site", "origin", "hostname", "login url")
    private val USER_KEYS = listOf("username", "login_username", "login", "user", "email", "user name")
    private val PASSWORD_KEYS = listOf("password", "login_password", "pass")

    fun read(text: String): PasswordCsvRead {
        val rows = rows(text).iterator()
        val header = if (rows.hasNext()) rows.next().map { it.trim().lowercase() } else return PasswordCsvRead.NotPasswords
        fun column(keys: List<String>) = keys.firstNotNullOfOrNull { key -> header.indexOf(key).takeIf { it >= 0 } }
        val url = column(URL_KEYS) ?: return PasswordCsvRead.NotPasswords
        val password = column(PASSWORD_KEYS) ?: return PasswordCsvRead.NotPasswords
        val user = column(USER_KEYS)
        val realm = header.indexOf(HTTP_REALM).takeIf { it >= 0 }
        val logins = ArrayList<CsvLogin>()
        val seen = HashSet<Pair<String, String>>()
        var skipped = 0
        var overflow = 0
        for (row in rows) {
            val formLogin = realm?.let(row::getOrNull).isNullOrEmpty()
            val login = if (formLogin) login(row.getOrNull(url), user?.let(row::getOrNull).orEmpty(), row.getOrNull(password)) else null
            if (login == null) {
                skipped += 1
                continue
            }
            val key = login.origin to login.username
            when {
                key in seen -> skipped += 1
                logins.size < LoginRows.MOST_LOGINS -> {
                    seen += key
                    logins += login
                    continue
                }
                else -> overflow += 1
            }
            login.password.fill('\u0000')
        }
        return PasswordCsvRead.Logins(logins, skipped, overflow)
    }

    private fun login(url: String?, username: String, password: String?): CsvLogin? {
        if (url == null || password.isNullOrEmpty()) return null
        if (password.toByteArray(Charsets.UTF_8).size > LoginSubmits.LONGEST_PASSWORD_BYTES) return null
        if (!LoginSubmits.usernameFits(username)) return null
        val origin = PageOrigin.ofUrl(lowercaseOrigin(url.trim())) ?: return null
        return CsvLogin(LoginOrigin(origin.host, origin.port).serialized, username, password.toCharArray())
    }

    private fun lowercaseOrigin(url: String): String {
        val pathAt = url.indexOfAny(charArrayOf('/', '?', '#'), HTTPS.length.coerceAtMost(url.length))
        return if (pathAt < 0) url.lowercase() else url.substring(0, pathAt).lowercase() + url.substring(pathAt)
    }

    private fun rows(text: String): Sequence<List<String>> = sequence {
        var row = ArrayList<String>()
        val field = StringBuilder()
        var quoted = false
        suspend fun SequenceScope<List<String>>.endRow() {
            row += field.toString()
            field.clear()
            if (!(row.size == 1 && row[0].isEmpty())) yield(row)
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
    }
}
