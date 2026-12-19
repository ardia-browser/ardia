package com.ardia.android.ui

import com.ardia.logins.CsvLogin
import com.ardia.logins.PasswordCsv
import com.ardia.logins.PasswordCsvRead
import com.ardia.sync.LoginImport
import com.ardia.sync.LoginImportSink
import com.ardia.sync.LoginImports
import com.ardia.sync.SyncedLogin
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

class PasswordImportTest {
    private fun logins(text: String) = PasswordCsv.read(text) as PasswordCsvRead.Logins

    private fun csvLogins(count: Int) = (1..count).map { CsvLogin("https://site$it.example", "u", "p$it".toCharArray()) }

    private class FakeSink(val publishes: (List<SyncedLogin>) -> Int = { it.size }, val alive: () -> Boolean = { true }) : LoginImportSink {
        val batches = ArrayList<Int>()

        override fun live() = alive()

        override fun seal(login: CsvLogin) = "sealed:${String(login.password)}"

        override suspend fun queue(login: SyncedLogin) = true

        override suspend fun publish(batch: List<SyncedLogin>): Int {
            batches += batch.size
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
                "huge,https://huge.example/,a,${"x".repeat(4_097)},\n" +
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
    fun capsLoginsPerFile() {
        val rows = (0..PasswordCsv.MOST_LOGINS).joinToString("") { "https://site$it.example/,u,p\n" }
        val read = logins("url,username,password\n$rows")
        assertEquals(PasswordCsv.MOST_LOGINS, read.logins.size)
        assertEquals(1, read.skipped)
    }

    @Test
    fun queuesInBatchesTheSyncQueueAccepts() = runTest {
        val sink = FakeSink()
        val result = LoginImports.run(csvLogins(150), emptySet(), sink)
        assertEquals(listOf(LoginImports.MOST_QUEUED, LoginImports.MOST_QUEUED, 150 - 2 * LoginImports.MOST_QUEUED), sink.batches)
        assertEquals(LoginImport(150, 0, 0), result)
    }

    @Test
    fun leavesLoginsTheDesktopAlreadyHas() = runTest {
        val sink = FakeSink()
        val result = LoginImports.run(csvLogins(3), setOf("https://site2.example" to "u"), sink)
        assertEquals(listOf(2), sink.batches)
        assertEquals(LoginImport(2, 1, 0), result)
    }

    @Test
    fun stopsWhenABatchIsNotConfirmed() = runTest {
        val sink = FakeSink(publishes = { it.size - 1 })
        val result = LoginImports.run(csvLogins(100), emptySet(), sink)
        assertEquals(listOf(LoginImports.MOST_QUEUED), sink.batches)
        assertEquals(LoginImport(LoginImports.MOST_QUEUED - 1, 0, 100 - LoginImports.MOST_QUEUED + 1), result)
    }

    @Test
    fun countsTheRestAsFailedWhenSyncDisconnects() = runTest {
        var live = true
        val sink = FakeSink(publishes = { batch -> batch.size.also { live = false } }, alive = { live })
        val result = LoginImports.run(csvLogins(100), emptySet(), sink)
        assertEquals(LoginImport(LoginImports.MOST_QUEUED, 0, 100 - LoginImports.MOST_QUEUED), result)
    }

    @Test
    fun describesEachImportOutcome() {
        assertEquals(
            "Imported 1,204 passwords. 3 were already saved. Skipped 1 row that repeats or that Ardia can’t use.",
            passwordImportLine(PasswordImportOutcome.Done(LoginImport(1_204, 3, 0), 1)),
        )
        assertEquals(
            "Imported 1 password. 2 couldn’t be saved. Import the file again to retry.",
            passwordImportLine(PasswordImportOutcome.Done(LoginImport(1, 0, 2), 0)),
        )
        assertEquals(PasswordsWords.importNone, passwordImportLine(PasswordImportOutcome.Done(LoginImport(0, 0, 0), 0)))
    }
}
