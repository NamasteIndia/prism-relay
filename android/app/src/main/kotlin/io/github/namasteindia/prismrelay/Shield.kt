package io.github.namasteindia.prismrelay

import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONArray
import org.json.JSONObject
import org.mozilla.geckoview.ContentBlocking
import org.mozilla.geckoview.GeckoPreferenceController
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoRuntime
import org.mozilla.geckoview.GeckoRuntimeSettings
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.WebExtension

/** Files a page plays, which can be downloaded: whole ones, and the lists of streams. */
private val Media = setOf("mp4", "webm", "m4v", "mov", "mkv", "mp3", "m4a", "ogg", "flac", "m3u8", "mpd")

private const val TAG = "PrismRelay"

/** What came with one page. */
class Visit {
    /** What was kept from loading. */
    var blocked by mutableIntStateOf(0)
    val media = mutableStateListOf<String>()
}

fun shielded(page: String) = Uri.parse(page).host !in Prefs.unshielded

/** Mozilla's GeckoView, once for the whole app, with the app's own extension (`assets/shield`) in front of every request. */
class Shield(app: Context) {
    val runtime: GeckoRuntime = GeckoRuntime.create(
        app,
        GeckoRuntimeSettings.Builder()
            .contentBlocking(
                // Google's list of dangerous sites needs a key of theirs, and would tell them about this phone.
                ContentBlocking.Settings.Builder().safeBrowsing(ContentBlocking.SafeBrowsing.NONE).cookiePurging(true).build(),
            )
            .loginAutofillEnabled(true)
            .globalPrivacyControlEnabled(true)
            // "Add to Firefox" on addons.mozilla.org.
            .extensionsWebAPIEnabled(true)
            // The test's builds say what goes wrong inside the engine.
            .consoleOutput(BuildConfig.UPDATES.startsWith("http://127."))
            .preferredColorScheme(GeckoRuntimeSettings.COLOR_SCHEME_SYSTEM)
            .build(),
    )
    private val visits = HashMap<Int, Visit>()

    /** The page being loaded: its parts can be asked for before it takes the place of the last one. */
    private val coming = HashMap<Int, Visit>()
    private val sessions = HashMap<Int, GeckoSession>()
    private var port: WebExtension.Port? = null
    private var listening = false
    private var ready = false
    private val queue = mutableListOf<() -> Unit>()
    private val cookies = HashMap<Int, (String) -> Unit>()
    private var asked = 0

    /** Set by the browser. */
    var onVisit: (GeckoSession, Visit) -> Unit = { _, _ -> }

    var extension by mutableStateOf<WebExtension?>(null)
        private set

    private val messages = object : WebExtension.MessageDelegate {
        override fun onConnect(new: WebExtension.Port) {
            port = new
            listening = false
            ready = false
            new.setDelegate(object : WebExtension.PortDelegate {
                override fun onPortMessage(message: Any, from: WebExtension.Port) {
                    if (message is JSONObject) answer(message, from)
                }

                override fun onDisconnect(from: WebExtension.Port) {
                    if (port !== from) return
                    port = null
                    listening = false
                    ready = false
                }
            })
        }

        override fun onMessage(name: String, message: Any, sender: WebExtension.MessageSender): GeckoResult<Any>? {
            val session = sender.session ?: return null
            val tab = (message as? JSONObject)?.optInt("tab", -1)?.takeIf { it >= 0 } ?: return null
            sessions[tab] = session
            onVisit(session, visits.getOrPut(tab) { coming.remove(tab) ?: Visit() })
            return null
        }
    }

    /** Counts the changes of the proxy: only the last one's end counts. */
    private var change = 0

    /** Whether pages go through the whole device's server. */
    var byDevice = false
        private set

    private var isSettled = false
    private var hasProxy = false

    /** Pages wait for the blocking and the proxy. When one of them couldn't be set up they don't load at all. */
    var failed by mutableStateOf(false)
        private set

    init {
        apply()
        start()
        proxy()
    }

    /** The user wants to try it again. */
    fun again() {
        failed = false
        if (!isSettled) start()
        if (!hasProxy) proxy()
    }

    private fun fail(what: String, e: Throwable?) {
        Log.e(TAG, what, e)
        failed = true
    }

    private fun start() {
        runtime.webExtensionController.ensureBuiltIn("resource://android/assets/shield/", "shield@prism-relay.app").accept(
            { ext ->
                extension = ext
                ext?.setMessageDelegate(messages, "browser")
                // This starts the extension again, and until then it stops nothing.
                if (ext == null || ext.metaData.allowedInPrivateBrowsing) settled()
                else runtime.webExtensionController.setAllowedInPrivateBrowsing(ext, true).accept({ settled() }, { fail("private tabs aren't protected", it) })
            },
            { fail("the browser's blocking didn't start", it) },
        )
    }

    /** What a page's own script says reaches only the delegate of its session. */
    fun join(session: GeckoSession) {
        extension?.let { session.webExtensionController.setMessageDelegate(it, messages, "browser") }
    }

    private fun settled() {
        isSettled = true
        go()
    }

    private fun go() {
        if (ready || !listening || !isSettled || !hasProxy) return
        ready = true
        failed = false
        val waiting = queue.toList()
        queue.clear()
        waiting.forEach { it() }
    }

    /** Runs it once nothing can load past the blocking or the proxy any more. */
    fun whenReady(then: () -> Unit) {
        if (ready) then() else queue.add(then)
    }

    /** The app itself is outside the whole phone's tunnel, so its browser goes to the engine by itself. Never directly then. */
    fun proxy() {
        val port = Device.port
        val mine = ++change
        byDevice = port != null
        hasProxy = false
        ready = false
        val user = GeckoPreferenceController.PREF_BRANCH_USER
        fun set(name: String, value: Any) = when (value) {
            is Int -> GeckoPreferenceController.setGeckoPref(name, value, user)
            is Boolean -> GeckoPreferenceController.setGeckoPref(name, value, user)
            else -> GeckoPreferenceController.setGeckoPref(name, value as String, user)
        }
        val all = listOf(
            set("network.proxy.socks", "127.0.0.1"),
            set("network.proxy.socks_port", port ?: 9),
            set("network.proxy.socks_version", 5),
            set("network.proxy.socks_remote_dns", true),
            set("network.proxy.failover_direct", false),
            set("network.proxy.no_proxies_on", ""),
            set("media.peerconnection.ice.proxy_only", port != null),
            set("network.proxy.type", if (port != null) 1 else 5),
        )
        GeckoResult.allOf(all).accept({
            if (mine == change) {
                hasProxy = true
                go()
            }
        }, { if (mine == change) fail("the browser's proxy wasn't set", it) })
    }

    /** The switches that Mozilla's engine has itself. */
    fun apply() {
        val trackers = Prefs.blockTrackers
        runtime.settings.contentBlocking
            .setAntiTracking(if (trackers) ContentBlocking.AntiTracking.STRICT else ContentBlocking.AntiTracking.NONE)
            .setEnhancedTrackingProtectionLevel(if (trackers) ContentBlocking.EtpLevel.STRICT else ContentBlocking.EtpLevel.NONE)
            .setStrictSocialTrackingProtection(trackers)
            .setCookieBehavior(cookies())
            .setCookieBehaviorPrivateMode(cookies())
    }

    private fun cookies() =
        if (Prefs.blockCookies) ContentBlocking.CookieBehavior.ACCEPT_FIRST_PARTY else ContentBlocking.CookieBehavior.ACCEPT_ALL

    /** The full filter lists are there now: pages that are open get their styles too. */
    fun listsCame() {
        port?.postMessage(JSONObject().put("what", "again"))
    }

    /** The cookies a download needs, which the browser has. */
    fun cookiesFor(url: String, private: Boolean, then: (String) -> Unit) {
        val port = port ?: return then("")
        val id = ++asked
        cookies[id] = then
        // Without an answer the download goes on without them.
        Handler(Looper.getMainLooper()).postDelayed({ cookies.remove(id)?.also { Log.w(TAG, "the browser didn't name its cookies") }?.invoke("") }, 3000)
        port.postMessage(JSONObject().put("what", "cookies").put("id", id).put("url", url).put("private", private))
    }

    /** The navigation became a download: the page before it stays. */
    fun stayed(session: GeckoSession) {
        sessions.entries.find { it.value === session }?.let { coming.remove(it.key) }
    }

    fun closed(session: GeckoSession) {
        sessions.entries.filter { it.value === session }.map { it.key }.forEach {
            sessions.remove(it)
            visits.remove(it)
            coming.remove(it)
        }
    }

    private fun answer(m: JSONObject, from: WebExtension.Port) {
        val tab = m.optInt("tab", -1)
        when (m.getString("what")) {
            "request" -> from.postMessage(request(m, tab).put("id", m.getInt("id")))
            "listening" -> {
                listening = true
                go()
            }
            "media" -> media(tab, m.getString("url"))
            "page" -> {
                val visit = coming.remove(tab) ?: Visit()
                visits[tab] = visit
                sessions[tab]?.let { onVisit(it, visit) }
            }
            "hide" -> {
                val page = m.optString("page")
                val css = if (!Prefs.blockAds || !shielded(page)) ""
                else Downloads.hide(m.getString("url"), m.optJSONArray("classes") ?: JSONArray(), m.optJSONArray("ids") ?: JSONArray())
                from.postMessage(JSONObject().put("id", m.getInt("id")).put("css", css))
            }
            "cookies" -> cookies.remove(m.getInt("id"))?.invoke(m.getString("cookies"))
        }
    }

    private fun request(m: JSONObject, tab: Int): JSONObject {
        val url = m.getString("url")
        val type = m.getString("type")
        val no = JSONObject()
        if (type == "main_frame") {
            coming[tab] = Visit()
            val tidy = if (Prefs.cleanLinks && m.getBoolean("get") && shielded(url)) Downloads.clean(url) else url
            return if (tidy != url) no.put("url", tidy) else no
        }
        if (refused(url, m.getString("page"), type) != null) {
            Prefs.blocked++
            (coming[tab] ?: visits[tab])?.let { it.blocked++ }
            return no.put("cancel", true)
        }
        if (Uri.parse(url).path.orEmpty().substringAfterLast('.', "").lowercase() in Media) media(tab, url)
        return no
    }

    private fun media(tab: Int, url: String) {
        val found = (coming[tab] ?: visits[tab])?.media ?: return
        if (url !in found && found.size < 20) found.add(url)
    }

    /** Whether a window this page opens only shows an ad. */
    fun isAd(url: String, opener: String) = Prefs.blockPopups && refused(url, opener, "sub_frame") != null

    /** "ads" or "trackers" when the page may not load this. */
    private fun refused(url: String, page: String, type: String): String? {
        if (!page.startsWith("http") || !shielded(page) || !Prefs.blockAds && !Prefs.blockTrackers) return null
        return Downloads.block(url, page, type, Prefs.blockAds, Prefs.blockTrackers)
    }
}
