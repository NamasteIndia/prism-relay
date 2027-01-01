package io.github.namasteindia.prismrelay

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper

data class Visited(val url: String, val title: String, val at: Long)

/** The pages visited, only on this phone and only while "Keep history" is on. */
class History(c: Context) : SQLiteOpenHelper(c, "history.db", null, 1) {
    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL("CREATE TABLE visits (url TEXT PRIMARY KEY, title TEXT NOT NULL, at INTEGER NOT NULL)")
    }

    override fun onUpgrade(db: SQLiteDatabase, before: Int, now: Int) = Unit

    /** Notes a visit, or the title of the last one. */
    fun add(url: String, title: String) {
        val v = ContentValues().apply {
            put("url", url)
            put("title", title)
            put("at", System.currentTimeMillis())
        }
        writableDatabase.run {
            insertWithOnConflict("visits", null, v, SQLiteDatabase.CONFLICT_REPLACE)
            execSQL("DELETE FROM visits WHERE url NOT IN (SELECT url FROM visits ORDER BY at DESC LIMIT 5000)")
        }
    }

    fun find(words: String, most: Int): List<Visited> {
        val like = "%" + words.trim().replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_") + "%"
        return readableDatabase.rawQuery(
            "SELECT url, title, at FROM visits WHERE url LIKE ?1 ESCAPE '\\' OR title LIKE ?1 ESCAPE '\\' ORDER BY at DESC LIMIT $most", arrayOf(like),
        ).use { c -> buildList { while (c.moveToNext()) add(Visited(c.getString(0), c.getString(1), c.getLong(2))) } }
    }

    fun remove(url: String) {
        writableDatabase.delete("visits", "url = ?", arrayOf(url))
    }

    fun clear() {
        writableDatabase.delete("visits", null, null)
    }
}
