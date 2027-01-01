package io.github.namasteindia.prismrelay

import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONArray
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
    /** The relay region that carries it; empty: the main Worker. */
    val region: String,
    /** Its own speed limit, 0 for none. */
    val limit: Long,
    /** "wifi", "charging" or "night" while one of the rules holds it back. */
    val waitsFor: String?,
    val speed: Long,
    val connections: Int,
    val secondsLeft: Long?,
    /** How far each connection is with its part. */
    val parts: List<Float>,
    val torrent: Boolean,
    val uploaded: Long,
    val uploadSpeed: Long,
) {
    val active get() = status == "waiting" || status == "running"

    /** Something to do for the app, also once the files are there. */
    val alive get() = active || status == "sharing"
    val ratio get() = if (downloaded > 0) uploaded.toFloat() / downloaded else 0f
    val fraction get() = if (total != null && total > 0) (downloaded.toFloat() / total).coerceIn(0f, 1f) else 0f
}

data class State(
    val items: List<Item> = emptyList(),
    val speed: Long = 0,
    val relayOn: Boolean = false,
    val allowed: Boolean = false,
    /** What the relay carried, by hour since 1970. */
    val carried: Map<Long, Long> = emptyMap(),
)

/** What the New download sheet starts with. */
data class NewLink(
    val url: String,
    val name: String = "",
    val size: Long? = null,
    val cookies: String? = null,
    val referer: String? = null,
    val userAgent: String? = null,
    /** A .torrent file in the app's own folder, instead of a link. */
    val file: String? = null,
) {
    val isTorrent get() = file != null || url.startsWith("magnet:", ignoreCase = true) ||
        Uri.parse(url.trim()).encodedPath.orEmpty().endsWith(".torrent", ignoreCase = true)
}

data class Settings(
    val relayOn: Boolean = false,
    val relayUrl: String = "",
    val relayKey: String = "",
    val relayStrict: Boolean = false,
    val regions: Map<String, String> = emptyMap(),
    val region: String = "",
    val connections: Int = 0,
    val speedLimit: Long = 0,
    val wifiOnly: Boolean = false,
    val chargingOnly: Boolean = false,
    val nightOnly: Boolean = false,
    /** Minutes since midnight. */
    val nightFrom: Int = 60,
    val nightTo: Int = 420,
    /** One bit for each weekday, Monday the lowest. */
    val nightDays: Int = 0x7f,
    /** Torrents go on uploading after they finished, up to [sharePercent] of their size. */
    val share: Boolean = false,
    val sharePercent: Int = 150,
    val torrentRelay: Boolean = false,
    val server: Int = 0,
    val killSwitch: Boolean = true,
) {
    val relayAddress get() = regions[region]?.takeIf { it.isNotBlank() } ?: relayUrl
}

/** A V2Ray server. Its link holds its password, so only the Rust side has it. */
data class Server(val name: String, val kind: String, val address: String)

/** The whole phone's connection: "off", "connecting", "on" or "failed". */
data class DeviceState(val state: String = "off", val seconds: Long? = null, val pingMs: Long? = null, val error: String? = null)

data class RelayCheck(val state: String, val pingMs: Long?, val colo: String?, val error: String?)

private fun JSONObject.text(name: String) = if (isNull(name)) null else getString(name)
private fun JSONObject.number(name: String) = if (isNull(name)) null else getLong(name)

/** The requests of `Core::call` in Kotlin. */
object Downloads {
    /** Read once at the start, then kept the same as what was saved. Change it with [save]. */
    var settings by mutableStateOf(Settings())
        private set

    private fun ask(what: String, vararg values: Pair<String, Any?>): JSONObject {
        val request = JSONObject().put("do", what)
        for ((k, v) in values) request.put(k, v)
        return JSONObject(Native.call(request.toString()))
    }

    fun state(): State {
        val v = ask("state")
        val list = v.getJSONArray("items")
        val carried = v.getJSONArray("carried")
        return State(
            items = List(list.length()) { n ->
                val i = list.getJSONObject(n)
                val parts = i.getJSONArray("parts")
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
                    region = i.getString("region"),
                    limit = i.getLong("limit"),
                    waitsFor = i.text("waitsFor"),
                    speed = i.getLong("speed"),
                    connections = i.getInt("connections"),
                    secondsLeft = i.number("secondsLeft"),
                    parts = List(parts.length()) { parts.getDouble(it).toFloat() },
                    torrent = i.getBoolean("torrent"),
                    uploaded = i.getLong("uploaded"),
                    uploadSpeed = i.getLong("uploadSpeed"),
                )
            },
            speed = v.getLong("speed"),
            relayOn = v.getBoolean("relayOn"),
            allowed = v.getBoolean("allowed"),
            carried = (0 until carried.length()).associate { n -> carried.getJSONArray(n).let { it.getLong(0) to it.getLong(1) } },
        )
    }

    /** False when it isn't a link. */
    fun add(link: NewLink, relay: Boolean, connections: Int, wifiOnly: Boolean, nightOnly: Boolean) = !ask(
        "add", "url" to link.url, "file" to link.file, "itemNightOnly" to nightOnly, "name" to link.name, "cookies" to link.cookies, "referer" to link.referer,
        "userAgent" to link.userAgent, "direct" to !relay, "itemConnections" to connections, "itemWifiOnly" to wifiOnly,
    ).has("error")

    fun pause(id: String) { ask("pause", "id" to id) }
    fun resume(id: String) { ask("resume", "id" to id) }
    fun remove(id: String, deleteFile: Boolean) { ask("remove", "id" to id, "deleteFile" to deleteFile) }
    fun limit(id: String, bytes: Long) { ask("limit", "id" to id, "bytes" to bytes) }

    /** Downloads may run from now on. Only from the job or service that keeps the app awake. */
    fun run() { ask("run") }

    /** Stops them and waits until their files are safe. */
    fun hold() { ask("hold") }

    /** What the rules (only on Wi-Fi, while charging, at night) go by. */
    fun conditions(wifi: Boolean, charging: Boolean, night: Boolean) {
        ask("conditions", "wifi" to wifi, "charging" to charging, "night" to night)
    }

    fun servers(): List<Server> {
        val all = ask("servers").getJSONArray("servers")
        return List(all.length()) { n -> all.getJSONObject(n).let { Server(it.getString("name"), it.getString("kind"), it.getString("address")) } }
    }

    /** Takes server links or a WireGuard configuration. Null when that worked, else why not. */
    fun addServers(text: String): String? {
        val answer = ask("addServers", "text" to text)
        if (answer.has("error")) return answer.getString("error")
        // The first of them is the chosen one now.
        load()
        return null
    }

    fun removeServer(n: Int) {
        ask("removeServer", "n" to n)
        load()
    }

    /** Starts the V2Ray engine for the tunnel Android opened. Null when it runs, else why not. */
    fun connect(engine: String, fd: Int): Pair<Int?, String?> =
        ask("connect", "engine" to engine, "fd" to fd).let { if (it.has("error")) null to it.getString("error") else it.getInt("port") to null }

    fun disconnect() { ask("disconnect") }

    fun device() = ask("device").let { DeviceState(it.getString("state"), it.number("seconds"), it.number("pingMs"), it.text("error")) }

    fun load() {
        val v = ask("settings")
        val regions = v.getJSONArray("relayRegions")
        settings = Settings(
            relayOn = v.getBoolean("relayOn"),
            relayUrl = v.getString("relayUrl"),
            relayKey = v.getString("relayKey"),
            relayStrict = v.getBoolean("relayStrict"),
            regions = (0 until regions.length()).associate { n -> regions.getJSONObject(n).let { it.getString("id") to it.getString("url") } },
            region = v.getString("relayRegion"),
            connections = v.getInt("connections"),
            speedLimit = v.getLong("speedLimit"),
            wifiOnly = v.getBoolean("wifiOnly"),
            chargingOnly = v.getBoolean("chargingOnly"),
            nightOnly = v.getBoolean("nightOnly"),
            nightFrom = v.getInt("nightFrom"),
            nightTo = v.getInt("nightTo"),
            nightDays = v.getInt("nightDays"),
            share = v.getBoolean("share"),
            sharePercent = v.getInt("sharePercent"),
            torrentRelay = v.getBoolean("torrentRelay"),
            server = v.getInt("server"),
            killSwitch = v.getBoolean("killSwitch"),
        )
    }

    fun save(s: Settings) {
        val regions = JSONArray(s.regions.map { (id, url) -> JSONObject().put("id", id).put("url", url) })
        val v = JSONObject()
            .put("relayOn", s.relayOn).put("relayUrl", s.relayUrl).put("relayKey", s.relayKey)
            .put("relayStrict", s.relayStrict).put("relayRegions", regions).put("relayRegion", s.region)
            .put("connections", s.connections).put("speedLimit", s.speedLimit)
            .put("wifiOnly", s.wifiOnly).put("chargingOnly", s.chargingOnly)
            .put("nightOnly", s.nightOnly).put("nightFrom", s.nightFrom).put("nightTo", s.nightTo).put("nightDays", s.nightDays)
            .put("share", s.share).put("sharePercent", s.sharePercent).put("torrentRelay", s.torrentRelay)
            .put("server", s.server).put("killSwitch", s.killSwitch)
        ask("saveSettings", "settings" to v)
        settings = s
    }

    private fun check(v: JSONObject) = RelayCheck(v.getString("state"), v.number("pingMs"), v.text("colo"), v.text("error"))

    /** Waits for the network, as does [checkAll]. */
    fun check(url: String, key: String) = check(ask("check", "url" to url, "key" to key))

    fun checkAll(urls: List<String>, key: String): List<RelayCheck> {
        val all = ask("checkAll", "urls" to JSONArray(urls), "key" to key).getJSONArray("checks")
        return List(all.length()) { check(all.getJSONObject(it)) }
    }

    /** The Worker's code, to copy into Cloudflare. */
    fun worker(): String = ask("worker").getString("code")

    /** Reads the browser's filter lists, and downloads them when they are old. True when both are there. */
    fun filters() = ask("filters").getBoolean("full")

    /** Whether the browser may load something: null, "ads" or "trackers". */
    fun block(url: String, page: String, type: String, ads: Boolean, trackers: Boolean) =
        ask("block", "url" to url, "page" to page, "type" to type, "ads" to ads, "trackers" to trackers).text("block")

    /** Styles that hide the places ads leave empty. */
    fun hide(url: String, classes: JSONArray, ids: JSONArray): String =
        ask("hide", "url" to url, "classes" to classes, "ids" to ids).getString("css")

    /** The link without the parts that only track. */
    fun clean(url: String): String = ask("clean", "url" to url).getString("url")
}
