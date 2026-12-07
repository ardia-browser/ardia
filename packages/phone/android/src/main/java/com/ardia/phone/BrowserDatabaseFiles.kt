package com.ardia.phone

import java.io.File

object BrowserDatabaseFiles {
    private val sidecars = listOf("-journal", "-wal", "-shm")
    private val plain = Regex("[A-Za-z0-9._-]{1,128}")

    fun setAside(folder: File, name: String, stamp: String): Boolean {
        if (!plain.matches(name) || !plain.matches(stamp) || name.startsWith(".")) return false
        val database = File(folder, name)
        if (!database.isFile) return false
        for (suffix in sidecars) {
            val sidecar = File(folder, name + suffix)
            if (sidecar.exists() && !sidecar.renameTo(File(folder, "$name.corrupt-$stamp$suffix"))) return false
        }
        return database.renameTo(File(folder, "$name.corrupt-$stamp"))
    }
}
