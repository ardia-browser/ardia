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

    private fun read(context: Context, file: Uri): FileRead = try {
        context.contentResolver.openInputStream(file)?.use { input ->
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(READ_CHUNK_BYTES)
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                out.write(buffer, 0, count)
                if (out.size() > PasswordCsv.LARGEST_FILE_BYTES) return FileRead.TooLarge
            }
            FileRead.Read(out.toByteArray())
        } ?: FileRead.Unreadable
    } catch (error: Exception) {
        FileRead.Unreadable
    }

    private suspend fun save(read: PasswordCsvRead.Logins): PasswordImportOutcome {
        if (read.logins.isEmpty()) return PasswordImportOutcome.Done(LoginImport.NONE, read.skipped)
        val sync = SyncController.active?.takeIf { it.savesLogins }
        if (sync == null) {
            read.logins.forEach { it.password.fill('\u0000') }
            return PasswordImportOutcome.SyncNotReady
        }
        val result = sync.importLogins(read.logins) ?: return PasswordImportOutcome.SyncNotReady
        return PasswordImportOutcome.Done(result, read.skipped)
    }

    suspend fun run(context: Context, file: Uri): PasswordImportOutcome = withContext(Dispatchers.IO) {
        when (val file = read(context, file)) {
            FileRead.TooLarge -> PasswordImportOutcome.TooLarge
            FileRead.Unreadable -> PasswordImportOutcome.Unreadable
            is FileRead.Read -> when (val read = PasswordCsv.read(file.bytes.toString(Charsets.UTF_8))) {
                PasswordCsvRead.NotPasswords -> PasswordImportOutcome.NotPasswords
                is PasswordCsvRead.Logins -> save(read)
            }
        }
    }
}
