package io.github.namasteindia.prismrelay

import org.json.JSONObject

/** One download, as the Rust side reports it. */
data class Item(
    val id: String,
    val url: String,
    val name: String,
    val status: String,
    val downloaded: Long,
    val total: Long?,
    val path: String?,
    val error: String?,
    val relayed: Boolean,
    val colo: String?,
    val speed: Long,
    val connections: Int,
    val secondsLeft: Long?,
) {
    val active get() = status == "waiting" || status == "running"
    val fraction get() = if (total != null && total > 0) (downloaded.toFloat() / total).coerceIn(0f, 1f) else 0f
}

data class State(val items: List<Item> = emptyList(), val speed: Long = 0, val relayOn: Boolean = false, val allowed: Boolean = false)

data class RelaySettings(val on: Boolean, val url: String, val key: String, val strict: Boolean)

data class RelayCheck(val state: String, val pingMs: Long?, val colo: String?, val error: String?)

private fun JSONObject.text(name: String) = if (isNull(name)) null else getString(name)
private fun JSONObject.number(name: String) = if (isNull(name)) null else getLong(name)

/** The requests of `Core::call` in Kotlin. */
object Downloads {
    private fun ask(what: String, vararg values: Pair<String, Any?>): JSONObject {
        val request = JSONObject().put("do", what)
        for ((k, v) in values) request.put(k, v)
        return JSONObject(Native.call(request.toString()))
    }

    fun state(): State {
        val v = ask("state")
        val list = v.getJSONArray("items")
        return State(
            items = List(list.length()) { n ->
                val i = list.getJSONObject(n)
                Item(
                    id = i.getString("id"),
                    url = i.getString("url"),
                    name = i.getString("name"),
                    status = i.getString("status"),
                    downloaded = i.getLong("downloaded"),
                    total = i.number("total"),
                    path = i.text("path"),
                    error = i.text("error"),
                    relayed = i.getBoolean("relayed"),
                    colo = i.text("colo"),
                    speed = i.getLong("speed"),
                    connections = i.getInt("connections"),
                    secondsLeft = i.number("secondsLeft"),
                )
            },
            speed = v.getLong("speed"),
            relayOn = v.getBoolean("relayOn"),
            allowed = v.getBoolean("allowed"),
        )
    }

    /** False when it isn't a link. */
    fun add(url: String) = !ask("add", "url" to url).has("error")
    fun pause(id: String) { ask("pause", "id" to id) }
    fun resume(id: String) { ask("resume", "id" to id) }
    fun remove(id: String, deleteFile: Boolean) { ask("remove", "id" to id, "deleteFile" to deleteFile) }

    /** Downloads may run from now on. Only from the job or service that keeps the app awake. */
    fun run() { ask("run") }

    /** Stops them and waits until their files are safe. */
    fun hold() { ask("hold") }

    fun settings(): RelaySettings = ask("settings").let {
        RelaySettings(it.getBoolean("relayOn"), it.getString("relayUrl"), it.getString("relayKey"), it.getBoolean("relayStrict"))
    }

    fun save(s: RelaySettings) {
        val v = JSONObject().put("relayOn", s.on).put("relayUrl", s.url).put("relayKey", s.key).put("relayStrict", s.strict)
        ask("saveSettings", "settings" to v)
    }

    fun check(url: String, key: String): RelayCheck = ask("check", "url" to url, "key" to key).let {
        RelayCheck(it.getString("state"), it.number("pingMs"), it.text("colo"), it.text("error"))
    }
}
