package com.ardia.sync

import com.ardia.logins.CsvLogin

data class LoginImport(val imported: Int, val existing: Int, val failed: Int)

interface LoginImportSink {
    fun live(): Boolean

    fun seal(login: CsvLogin): String?

    suspend fun queue(login: SyncedLogin): Boolean

    suspend fun publish(batch: List<SyncedLogin>): Int
}

object LoginImports {
    const val MOST_QUEUED = 64

    suspend fun run(logins: List<CsvLogin>, saved: Set<Pair<String, String>>, sink: LoginImportSink): LoginImport {
        val fresh = logins.filter { (it.origin to it.username) !in saved }
        var imported = 0
        for (batch in fresh.chunked(MOST_QUEUED)) {
            if (!sink.live()) break
            val queued = batch.mapNotNull { login ->
                sink.seal(login)?.let { SyncedLogin(login.origin, login.username, it) }?.takeIf { sink.queue(it) }
            }
            val published = if (queued.isEmpty()) 0 else sink.publish(queued)
            imported += published
            if (published < queued.size) break
        }
        return LoginImport(imported, logins.size - fresh.size, fresh.size - imported)
    }
}
