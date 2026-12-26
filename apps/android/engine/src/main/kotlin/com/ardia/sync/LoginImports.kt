package com.ardia.sync

import com.ardia.logins.CsvLogin
import com.ardia.logins.LoginRows

data class LoginImport(val imported: Int, val existing: Int, val noRoom: Int, val failed: Int) {
    companion object {
        val NONE = LoginImport(0, 0, 0, 0)
    }
}

data class LoginRoom(val count: Int, val bytes: Long, val truncated: Boolean) {
    fun fits(login: SyncedLogin) = !truncated && count < LoginRows.MOST_LOGINS && bytes + charge(login) <= LoginRows.MOST_LOGIN_BYTES

    operator fun plus(login: SyncedLogin) = copy(count = count + 1, bytes = bytes + charge(login))

    companion object {
        private fun charge(login: SyncedLogin) = LoginRows.charge(login.origin, login.username, login.sealed)

        fun of(listed: List<SyncedLogin>, truncated: Boolean) = LoginRoom(listed.size, listed.sumOf { charge(it).toLong() }, truncated)
    }
}

class LoginsShown(val saved: Set<Pair<String, String>>, val room: LoginRoom)

interface LoginImportSink {
    fun live(): Boolean

    fun shown(): LoginsShown?

    fun seal(login: CsvLogin): SyncedLogin?

    suspend fun queue(login: SyncedLogin): Boolean

    suspend fun publish(batch: List<SyncedLogin>): Int
}

object LoginImports {
    private val CsvLogin.key get() = origin to username

    suspend fun run(logins: List<CsvLogin>, sink: LoginImportSink, progress: (LoginImport) -> Unit = {}): LoginImport {
        var saved = emptySet<Pair<String, String>>()
        var next = 0
        var imported = 0
        var existing = 0
        var full = false
        fun tally(): LoginImport {
            val rest = logins.subList(next, logins.size)
            val restSaved = rest.count { it.key in saved }
            val noRoom = if (full) rest.size - restSaved else 0
            val known = existing + restSaved
            return LoginImport(imported, known, noRoom, logins.size - imported - known - noRoom)
        }
        while (next < logins.size && !full && sink.live()) {
            val shown = sink.shown() ?: break
            saved = shown.saved
            var room = shown.room
            val batch = ArrayList<SyncedLogin>()
            while (next < logins.size) {
                if (logins[next].key in saved) {
                    existing += 1
                    next += 1
                    continue
                }
                val login = sink.seal(logins[next])
                if (login != null) {
                    if (!room.fits(login)) {
                        full = true
                        break
                    }
                    if (!sink.queue(login)) break
                    batch += login
                    room += login
                }
                next += 1
            }
            if (batch.isEmpty()) break
            val published = sink.publish(batch)
            imported += published
            progress(tally())
            if (published < batch.size) break
        }
        return tally().also(progress)
    }
}
