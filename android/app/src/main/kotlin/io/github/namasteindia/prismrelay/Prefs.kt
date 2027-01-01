package io.github.namasteindia.prismrelay

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlin.reflect.KProperty
import org.json.JSONArray
import org.json.JSONObject

data class Bookmark(val title: String, val url: String)

/** What only the Kotlin side needs to keep: the look, the tutorial and the browser. Screens follow every change. */
object Prefs {
    private lateinit var file: SharedPreferences

    fun load(c: Context) {
        file = c.getSharedPreferences("app", Context.MODE_PRIVATE)
    }

    private class Kept<T : Any>(val read: (SharedPreferences) -> T, val write: (SharedPreferences.Editor, T) -> Unit) {
        private var now by mutableStateOf<T?>(null)
        operator fun getValue(o: Any?, p: KProperty<*>): T = now ?: read(file)
        operator fun setValue(o: Any?, p: KProperty<*>, value: T) {
            now = value
            file.edit().also { write(it, value) }.apply()
        }
    }

    private fun flag(name: String, standard: Boolean) =
        Kept({ it.getBoolean(name, standard) }, { e, v -> e.putBoolean(name, v) })

    private fun text(name: String, standard: String) =
        Kept({ it.getString(name, null) ?: standard }, { e, v -> e.putString(name, v) })

    var tutorialSeen by flag("tutorialSeen", false)

    /** "system", "dark" or "light". */
    var theme by text("theme", "system")
    var accent by Kept({ it.getInt("accent", 0) }, { e, v -> e.putInt("accent", v) })

    var blockAds by flag("blockAds", true)
    var blockTrackers by flag("blockTrackers", true)
    var blockCookies by flag("blockCookies", true)
    var cleanLinks by flag("cleanLinks", true)
    var blockPopups by flag("blockPopups", true)
    var forget by flag("forget", false)
    var keepHistory by flag("keepHistory", true)
    var autoUpdate by flag("autoUpdate", true)
    var updateChecked by Kept({ it.getLong("updateChecked", 0) }, { e, v -> e.putLong("updateChecked", v) })
    var saveLogins by flag("saveLogins", true)
    var blocked by Kept({ it.getLong("blocked", 0) }, { e, v -> e.putLong("blocked", v) })

    /** Hosts on which the user turned blocking off. */
    var unshielded by Kept<Set<String>>({ it.getStringSet("unshielded", null)?.toSet() ?: emptySet() }, { e, v -> e.putStringSet("unshielded", v) })

    /** Apps that stay outside the whole phone's tunnel. */
    var outside by Kept<Set<String>>({ it.getStringSet("outside", null)?.toSet() ?: emptySet() }, { e, v -> e.putStringSet("outside", v) })

    var bookmarks by Kept<List<Bookmark>>(
        { f ->
            val all = JSONArray(f.getString("bookmarks", null) ?: "[]")
            List(all.length()) { n -> all.getJSONObject(n).let { Bookmark(it.getString("title"), it.getString("url")) } }
        },
        { e, v -> e.putString("bookmarks", JSONArray(v.map { JSONObject().put("title", it.title).put("url", it.url) }).toString()) },
    )
}
