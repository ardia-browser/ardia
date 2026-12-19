package com.ardia.android.ui

import com.ardia.logins.CsvLogin
import com.ardia.logins.LoginRows
import com.ardia.logins.LoginSubmits
import com.ardia.logins.PasswordCsv
import com.ardia.logins.PasswordCsvRead
import com.ardia.sync.LoginImport
import com.ardia.sync.LoginImportSink
import com.ardia.sync.LoginImports
import com.ardia.sync.LoginRoom
import com.ardia.sync.SyncedLogin
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

class PasswordImportTest {
    private fun logins(text: String) = PasswordCsv.read(text) as PasswordCsvRead.Logins

    private fun csvLogins(count: Int) = (1..count).map { CsvLogin("https://site$it.example", "u", "p$it".toCharArray()) }

    private val empty = LoginRoom(0, 0, false)

    private class FakeSink(
        val capacity: Int = 64,
        val publishes: (List<SyncedLogin>) -> Int = { it.size },
        val alive: () -> Boolean = { true },
    ) : LoginImportSink {
        val batches = ArrayList<Int>()
        private var queued = 0

        override fun live() = alive()

        override fun seal(login: CsvLogin) = SyncedLogin(login.origin, login.username, "sealed:${String(login.password)}")

        override suspend fun queue(login: SyncedLogin): Boolean {
            if (queued == capacity) return false
            queued += 1
            return true
        }

        override suspend fun publish(batch: List<SyncedLogin>): Int {
            batches += batch.size
            queued = 0
            return publishes(batch)
        }
    }

    @Test
    fun readsGooglePasswordManagerExport() {
        val read = logins(
            "\uFEFFname,url,username,password,note\r\n" +
                "accounts.example.com,https://accounts.example.com/login?next=/,alex@example.com,correct horse,\r\n" +
                "shop.example,https://Shop.Example:8443/cart,alex,\"with \"\"quotes\"\", commas\",\"gift\ncard\"\r\n",
        )
        assertEquals(listOf("https://accounts.example.com", "https://shop.example:8443"), read.logins.map { it.origin })
        assertEquals(listOf("alex@example.com", "alex"), read.logins.map { it.username })
        assertEquals(listOf("correct horse", "with \"quotes\", commas"), read.logins.map { String(it.password) })
        assertEquals(0, read.skipped)
    }

    @Test
    fun skipsRowsPhonesCannotFill() {
        val read = logins(
            "name,url,username,password,note\n" +
                "plain,http://plain.example/,a,secret,\n" +
                "app,android://hash@com.example.app/,a,secret,\n" +
                "empty,https://empty.example/,a,,\n" +
                "huge,https://huge.example/,a,${"x".repeat(LoginSubmits.LONGEST_PASSWORD_BYTES + 1)},\n" +
                "ok,https://ok.example/,,secret,\n",
        )
        assertEquals(listOf("https://ok.example"), read.logins.map { it.origin })
        assertEquals("", read.logins.single().username)
        assertEquals(4, read.skipped)
    }

    @Test
    fun keepsTheFirstRowForEachOriginAndUsername() {
        val read = logins("url,username,password\nhttps://site.example/login,a,first\nhttps://site.example/signup,a,second\n")
        assertEquals(listOf("first"), read.logins.map { String(it.password) })
        assertEquals(1, read.skipped)
    }

    @Test
    fun skipsFirefoxHttpAuthRows() {
        val read = logins(
            "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\"\n" +
                "\"https://form.example\",\"a\",\"p\",,\"https://form.example\"\n" +
                "\"https://basic.example\",\"a\",\"p\",\"Staff\",\n",
        )
        assertEquals(listOf("https://form.example"), read.logins.map { it.origin })
        assertEquals(1, read.skipped)
    }

    @Test
    fun readsOtherPasswordManagerHeaders() {
        val read = logins("folder,login_uri,login_username,login_password\nwork,https://vault.example/,me,pw\n")
        assertEquals("https://vault.example", read.logins.single().origin)
    }

    @Test
    fun refusesFilesWithoutUrlAndPasswordColumns() {
        assertSame(PasswordCsvRead.NotPasswords, PasswordCsv.read("name,note\nx,y\n"))
        assertSame(PasswordCsvRead.NotPasswords, PasswordCsv.read(""))
    }

    @Test
    fun publishesWheneverTheSyncQueueIsFull() = runTest {
        val sink = FakeSink(capacity = 64)
        val result = LoginImports.run(csvLogins(150), emptySet(), empty, sink)
        assertEquals(listOf(64, 64, 22), sink.batches)
        assertEquals(LoginImport(150, 0, 0, 0), result)
    }

    @Test
    fun leavesLoginsTheDesktopAlreadyHas() = runTest {
        val sink = FakeSink()
        val result = LoginImports.run(csvLogins(3), setOf("https://site2.example" to "u"), empty, sink)
        assertEquals(listOf(2), sink.batches)
        assertEquals(LoginImport(2, 1, 0, 0), result)
    }

    @Test
    fun stopsAtTheSyncedViewsRoom() = runTest {
        val sink = FakeSink(capacity = 4)
        val room = LoginRoom(LoginRows.MOST_LOGINS - 10, 0, false)
        assertEquals(LoginImport(10, 0, 20, 0), LoginImports.run(csvLogins(30), emptySet(), room, sink))
    }

    @Test
    fun stopsAtTheSyncedViewsByteRoom() = runTest {
        val twoLogins = csvLogins(2).sumOf { LoginRows.charge(it.origin, it.username, "sealed:${String(it.password)}") }
        val room = LoginRoom(0, LoginRows.MOST_LOGIN_BYTES.toLong() - twoLogins, false)
        assertEquals(LoginImport(2, 0, 3, 0), LoginImports.run(csvLogins(5), emptySet(), room, FakeSink()))
    }

    @Test
    fun importsNothingIntoATruncatedView() = runTest {
        val sink = FakeSink()
        assertEquals(LoginImport(0, 0, 5, 0), LoginImports.run(csvLogins(5), emptySet(), LoginRoom(0, 0, true), sink))
        assertEquals(emptyList<Int>(), sink.batches)
    }

    @Test
    fun stopsWhenABatchIsNotConfirmed() = runTest {
        val sink = FakeSink(publishes = { it.size - 1 })
        val result = LoginImports.run(csvLogins(100), emptySet(), empty, sink)
        assertEquals(listOf(64), sink.batches)
        assertEquals(LoginImport(63, 0, 0, 37), result)
    }

    @Test
    fun keepsTheConfirmedCountWhenSyncClosesMidImport() = runTest {
        val reached = ArrayList<LoginImport>()
        val sink = FakeSink(publishes = { batch -> if (reached.size > 1) throw CancellationException() else batch.size })
        runCatching { LoginImports.run(csvLogins(100), emptySet(), empty, sink, reached::add) }
        assertEquals(LoginImport(64, 0, 0, 36), reached.last())
    }

    @Test
    fun stopsWhenTheQueueRefusesEverything() = runTest {
        val sink = FakeSink(capacity = 0)
        assertEquals(LoginImport(0, 0, 0, 5), LoginImports.run(csvLogins(5), emptySet(), empty, sink))
        assertEquals(emptyList<Int>(), sink.batches)
    }

    @Test
    fun describesEachImportOutcome() {
        assertEquals(
            "Imported 1,204 passwords. 3 were already saved. Skipped 1 row that repeats or that Ardia can’t use.",
            passwordImportLine(PasswordImportOutcome.Done(LoginImport(1_204, 3, 0, 0), 1)),
        )
        assertEquals(
            "Imported 1 password. 2 haven’t synced yet. Import the file again to finish.",
            passwordImportLine(PasswordImportOutcome.Done(LoginImport(1, 0, 0, 2), 0)),
        )
        assertEquals(
            "Imported 10 passwords. 20 didn’t fit. This phone holds up to 5,000 passwords, so import the rest on your desktop.",
            passwordImportLine(PasswordImportOutcome.Done(LoginImport(10, 0, 20, 0), 0)),
        )
        assertEquals(PasswordsWords.importNone, passwordImportLine(PasswordImportOutcome.Done(LoginImport.NONE, 0)))
    }
}
