package com.ardia.android.ui

import com.ardia.logins.PasswordCsv
import com.ardia.logins.PasswordCsvRead
import com.ardia.sync.LoginImport
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

class PasswordImportTest {
    private fun logins(text: String) = PasswordCsv.read(text) as PasswordCsvRead.Logins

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
    fun describesEachImportOutcome() {
        assertEquals(
            "Imported 1,204 passwords. 3 were already saved. Skipped 1 row Ardia can’t use.",
            passwordImportLine(PasswordImportOutcome.Done(LoginImport(1_204, 3, 0), 1)),
        )
        assertEquals(
            "Imported 1 password. 2 couldn’t be saved. Import the file again to retry.",
            passwordImportLine(PasswordImportOutcome.Done(LoginImport(1, 0, 2), 0)),
        )
        assertEquals(PasswordsWords.importNone, passwordImportLine(PasswordImportOutcome.Done(LoginImport(0, 0, 0), 0)))
        assertEquals(PasswordsWords.importNotPasswords, passwordImportLine(PasswordImportOutcome.NotPasswords))
    }
}
