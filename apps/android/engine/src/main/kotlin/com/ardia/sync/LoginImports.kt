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

interface LoginImportSink {
    fun live(): Boolean

    fun seal(login: CsvLogin): SyncedLogin?

    suspend fun queue(login: SyncedLogin): Boolean

    suspend fun publish(batch: List<SyncedLogin>): Int
}

object LoginImports {
    suspend fun run(
        logins: List<CsvLogin>,
        saved: Set<Pair<String, String>>,
        room: LoginRoom,
        sink: LoginImportSink,
        progress: (LoginImport) -> Unit = {},
    ): LoginImport {
        val fresh = logins.filter { (it.origin to it.username) !in saved }
        var left = room
        var next = 0
        var imported = 0
        var full = false
        fun tally(): LoginImport {
            val noRoom = if (full) fresh.size - next else 0
            return LoginImport(imported, logins.size - fresh.size, noRoom, fresh.size - imported - noRoom)
        }
        progress(tally())
        while (next < fresh.size && !full && sink.live()) {
            val batch = ArrayList<SyncedLogin>()
            while (next < fresh.size) {
                val login = sink.seal(fresh[next])
                if (login != null && !left.fits(login)) {
                    full = true
                    break
                }
                if (login != null && !sink.queue(login)) break
                login?.let {
                    batch += it
                    left += it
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
