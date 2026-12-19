package com.ardia.sync

import com.ardia.logins.CsvLogin

data class LoginImport(val imported: Int, val existing: Int, val noRoom: Int, val failed: Int)

interface LoginImportSink {
    fun live(): Boolean

    fun seal(login: CsvLogin): SyncedLogin?

    fun fits(login: SyncedLogin): Boolean

    suspend fun queue(login: SyncedLogin): Boolean

    suspend fun publish(batch: List<SyncedLogin>): Int
}

object LoginImports {
    suspend fun run(logins: List<CsvLogin>, saved: Set<Pair<String, String>>, sink: LoginImportSink): LoginImport {
        val fresh = logins.filter { (it.origin to it.username) !in saved }
        var next = 0
        var imported = 0
        var full = false
        while (next < fresh.size && !full && sink.live()) {
            val batch = ArrayList<SyncedLogin>()
            while (next < fresh.size) {
                val login = sink.seal(fresh[next])
                if (login != null && !sink.fits(login)) {
                    full = true
                    break
                }
                if (login != null && !sink.queue(login)) break
                login?.let(batch::add)
                next += 1
            }
            if (batch.isEmpty()) break
            val published = sink.publish(batch)
            imported += published
            if (published < batch.size) break
        }
        val noRoom = if (full) fresh.size - next else 0
        return LoginImport(imported, logins.size - fresh.size, noRoom, fresh.size - imported - noRoom)
    }
}
