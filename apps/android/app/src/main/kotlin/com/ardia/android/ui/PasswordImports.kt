package com.ardia.android.ui

import android.content.Context
import android.net.Uri
import com.ardia.logins.PasswordCsv
import com.ardia.logins.PasswordCsvRead
import com.ardia.sync.LoginImport
import com.ardia.sync.SyncController
import java.io.ByteArrayOutputStream
import kotlin.coroutines.resume
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext

internal sealed interface PasswordImportOutcome {
    data class Done(val result: LoginImport, val skipped: Int) : PasswordImportOutcome

    data object NotPasswords : PasswordImportOutcome

    data object TooLarge : PasswordImportOutcome

    data object Unreadable : PasswordImportOutcome

    data object SyncNotReady : PasswordImportOutcome
}

internal object PasswordImports {
    val types = arrayOf("text/csv", "text/comma-separated-values", "application/csv", "text/plain")

    suspend fun run(context: Context, file: Uri): PasswordImportOutcome = withContext(Dispatchers.IO) {
        val bytes = try {
            read(context, file)
        } catch (error: Exception) {
            return@withContext PasswordImportOutcome.Unreadable
        } ?: return@withContext PasswordImportOutcome.TooLarge
        val text = try {
            bytes.toString(Charsets.UTF_8)
        } finally {
            bytes.fill(0)
        }
        when (val read = PasswordCsv.read(text)) {
            PasswordCsvRead.NotPasswords -> PasswordImportOutcome.NotPasswords
            is PasswordCsvRead.Logins -> save(read)
        }
    }

    private suspend fun save(read: PasswordCsvRead.Logins): PasswordImportOutcome {
        if (read.logins.isEmpty()) return PasswordImportOutcome.Done(LoginImport(0, 0, 0), read.skipped)
        val sync = SyncController.active?.takeIf { it.savesLogins }
        if (sync == null) {
            read.logins.forEach { it.password.fill('\u0000') }
            return PasswordImportOutcome.SyncNotReady
        }
        val result = suspendCancellableCoroutine { done -> sync.importLogins(read.logins) { done.resume(it) } }
        return if (result == null) PasswordImportOutcome.SyncNotReady else PasswordImportOutcome.Done(result, read.skipped)
    }

    private fun read(context: Context, file: Uri): ByteArray? {
        val stream = context.contentResolver.openInputStream(file) ?: throw IllegalStateException()
        return stream.use { input ->
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(64 * 1024)
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                out.write(buffer, 0, count)
                if (out.size() > PasswordCsv.LARGEST_FILE_BYTES) return null
            }
            out.toByteArray()
        }
    }
}
