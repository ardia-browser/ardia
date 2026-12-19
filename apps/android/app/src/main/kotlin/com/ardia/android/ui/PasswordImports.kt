package com.ardia.android.ui

import android.content.Context
import android.net.Uri
import com.ardia.logins.PasswordCsv
import com.ardia.logins.PasswordCsvRead
import com.ardia.sync.LoginImport
import com.ardia.sync.SyncController
import java.io.ByteArrayOutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal sealed interface PasswordImportOutcome {
    data class Done(val result: LoginImport, val skipped: Int) : PasswordImportOutcome

    data object NotPasswords : PasswordImportOutcome

    data object TooLarge : PasswordImportOutcome

    data object Unreadable : PasswordImportOutcome

    data object SyncNotReady : PasswordImportOutcome
}

internal object PasswordImports {
    private const val READ_CHUNK_BYTES = 64 * 1024
    val types = arrayOf("text/csv", "text/comma-separated-values", "application/csv", "text/plain")

    private sealed interface FileRead {
        class Read(val bytes: ByteArray) : FileRead

        data object TooLarge : FileRead

        data object Unreadable : FileRead
    }

    private fun read(context: Context, file: Uri): FileRead {
        val buffer = ByteArray(READ_CHUNK_BYTES)
        return try {
            val stream = context.contentResolver.openInputStream(file) ?: return FileRead.Unreadable
            stream.use { input ->
                val out = ByteArrayOutputStream()
                while (true) {
                    val count = input.read(buffer)
                    if (count < 0) break
                    out.write(buffer, 0, count)
                    if (out.size() > PasswordCsv.LARGEST_FILE_BYTES) return FileRead.TooLarge
                }
                FileRead.Read(out.toByteArray())
            }
        } catch (error: Exception) {
            FileRead.Unreadable
        } finally {
            buffer.fill(0)
        }
    }

    private suspend fun save(read: PasswordCsvRead.Logins): PasswordImportOutcome {
        val sync = SyncController.active?.takeIf { it.savesLogins }
        if (read.logins.isNotEmpty() && sync != null) {
            val result = sync.importLogins(read.logins) ?: return PasswordImportOutcome.SyncNotReady
            return PasswordImportOutcome.Done(result, read.skipped)
        }
        read.logins.forEach { it.password.fill('\u0000') }
        return if (read.logins.isEmpty()) PasswordImportOutcome.Done(LoginImport(0, 0, 0, 0), read.skipped) else PasswordImportOutcome.SyncNotReady
    }

    suspend fun run(context: Context, file: Uri): PasswordImportOutcome = withContext(Dispatchers.IO) {
        when (val file = read(context, file)) {
            FileRead.TooLarge -> PasswordImportOutcome.TooLarge
            FileRead.Unreadable -> PasswordImportOutcome.Unreadable
            is FileRead.Read -> {
                val text = try {
                    file.bytes.toString(Charsets.UTF_8)
                } finally {
                    file.bytes.fill(0)
                }
                when (val read = PasswordCsv.read(text)) {
                    PasswordCsvRead.NotPasswords -> PasswordImportOutcome.NotPasswords
                    is PasswordCsvRead.Logins -> save(read)
                }
            }
        }
    }
}
