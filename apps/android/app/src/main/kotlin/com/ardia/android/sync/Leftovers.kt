package com.ardia.android.sync

import java.io.File
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

class Leftovers(private val file: File?) {
    data class Entry(val tree: String, val parent: String, val id: String, val name: String)

    private val entries = LinkedHashSet<Entry>()
    private var loaded = file == null
    private var unsaved = false
    private val left = HashSet<String>()
    private val leftUnread = HashSet<String>()
    private val refusedAt = HashMap<Pair<String, String>, Long>()

    @Synchronized
    fun use(tree: String) {
        left.remove(tree)
    }

    @Synchronized
    fun mayRemove(tree: String, parent: String, now: Long): Boolean {
        val refused = refusedAt[tree to parent] ?: return true
        return now < refused || now - refused >= REMOVE_AGAIN_MS
    }

    @Synchronized
    fun waitToRemove(tree: String, parent: String, now: Long) {
        refusedAt[tree to parent] = now
    }

    @Synchronized
    fun of(tree: String, parent: String): List<Entry> = current().filter { it.tree == tree && it.parent == parent }

    @Synchronized
    fun add(entry: Entry) {
        if (entry.tree in left || !current().add(entry)) return
        dropOldest()
        save()
    }

    @Synchronized
    fun forget(gone: Collection<Entry>) {
        if (current().removeAll(gone.toSet())) save()
    }

    @Synchronized
    fun leave(tree: String) {
        left += tree
        refusedAt.keys.removeAll { it.first == tree }
        forget(current().filter { it.tree == tree })
        if (!loaded) leftUnread += tree
    }

    @Synchronized
    fun tryLast(entry: Entry) {
        if (!current().remove(entry)) return
        entries.add(entry)
        save()
    }

    private fun dropOldest() {
        while (entries.size > MOST) entries.remove(entries.first())
    }

    private fun current(): LinkedHashSet<Entry> {
        val source = file
        if (!loaded && source != null) {
            val read = DurableFile.read(source, LARGEST)
            if (read != FileRead.Failed) {
                val added = entries.toList()
                entries.clear()
                entries += parse(read.bytes).filter { it.tree !in leftUnread }
                entries += added
                dropOldest()
                loaded = true
                unsaved = added.isNotEmpty() || leftUnread.isNotEmpty()
                leftUnread.clear()
            }
        }
        if (unsaved) save()
        return entries
    }

    private fun save() {
        val target = file ?: return
        unsaved = true
        if (!loaded) return
        if (entries.isEmpty()) {
            unsaved = !DurableFile.remove(target)
            return
        }
        val array = JSONArray()
        for (entry in entries) array.put(JSONObject().put("tree", entry.tree).put("parent", entry.parent).put("id", entry.id).put("name", entry.name))
        unsaved = !DurableFile.write(target, JSONObject().put("v", 1).put("files", array).toString().toByteArray(Charsets.UTF_8))
    }

    private fun parse(bytes: ByteArray?): List<Entry> = try {
        val array = JSONObject(String(bytes ?: return emptyList(), Charsets.UTF_8)).getJSONArray("files")
        (0 until minOf(array.length(), MOST)).map { at ->
            val entry = array.getJSONObject(at)
            Entry(entry.getString("tree"), entry.getString("parent"), entry.getString("id"), entry.getString("name"))
        }
    } catch (damaged: JSONException) {
        emptyList()
    }

    companion object {
        const val MOST = 64
        const val REMOVE_AGAIN_MS = 60_000L
        private const val LARGEST = 1024 * 1024
    }
}
