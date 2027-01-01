package io.github.namasteindia.prismrelay

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Environment
import android.util.Base64
import android.util.Log
import android.webkit.URLUtil
import android.widget.Toast
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.File
import java.io.InputStream
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import org.mozilla.geckoview.AllowOrDeny
import org.mozilla.geckoview.Autocomplete
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSession.PermissionDelegate.ContentPermission
import org.mozilla.geckoview.GeckoSessionSettings
import org.mozilla.geckoview.GeckoView
import org.mozilla.geckoview.StorageController
import org.mozilla.geckoview.WebRequestError
import org.mozilla.geckoview.WebResponse

class Tab(val session: GeckoSession, /** The page whose link or script opened it. */ val opener: String?, val private: Boolean) {
    var url by mutableStateOf("")
    var title by mutableStateOf("")
    var progress by mutableIntStateOf(100)
    var canBack by mutableStateOf(false)
    var canForward by mutableStateOf(false)
    var secure by mutableStateOf(false)

    var visit by mutableStateOf(Visit())
    val blocked get() = visit.blocked
    val media get() = visit.media

    /** What the site was allowed or refused. */
    var permissions by mutableStateOf<List<ContentPermission>>(emptyList())

    /** To go on with it after the app was closed. */
    var state: GeckoSession.SessionState? = null

    /** From an earlier start of the app, and not opened since. */
    var asleep = false
}

/** What only an activity can do for the browser. */
interface BrowserHost {
    val view: GeckoView
    val activity: Activity
    fun offer(link: NewLink?)

    /** Shows the system's file picker. */
    fun pickFile(intent: Intent, then: (List<Uri>) -> Unit)
    fun permissions(names: Array<String>, then: (Boolean) -> Unit)
}

/** The built-in browser: Mozilla's GeckoView, with [Shield] in front of what pages load. Lives as long as the app. */
class Browser private constructor(val app: Context) {
    val tabs = mutableStateListOf<Tab>()

    /** Null: the start page. */
    var current by mutableStateOf<Tab?>(null)
        private set

    /** New tabs leave no trace on the phone. */
    var private by mutableStateOf(false)
    var desktop by mutableStateOf(false)
        private set

    /** A page, such as with a video, fills the screen. */
    var full by mutableStateOf(false)
        private set

    /** A link, picture or video held down. */
    var held by mutableStateOf<Held?>(null)

    /** A link for another app, which opens only when the user agrees. */
    var outside by mutableStateOf<Intent?>(null)

    /** The full lists are there, not only the built-in hosts. */
    var listsReady by mutableStateOf(false)
        private set

    /** What was looked for in the page, and how often it is there. */
    var found by mutableStateOf<Pair<Int, Int>?>(null)
        private set

    /** Set while an activity shows the app. */
    var host: BrowserHost? = null

    val prompts = Prompts(this)
    val history = History(app)
    val logins by lazy { Logins(app) }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    /** One after the other, so that what was cleared doesn't come back with a visit noted just before. */
    private val writing = Dispatchers.IO.limitedParallelism(1)
    private val kept = File(app.noBackupFilesDir, "tabs.json")

    data class Held(val link: String?, val image: String?, val media: String?)

    /** Made with the first page: whoever only downloads doesn't need an engine in memory. */
    val shield: Shield by lazy { Shield(app).also(::begin) }
    private var begun = false
    val addons: Addons by lazy { Addons(this, shield.runtime) }

    private fun begin(s: Shield) {
        begun = true
        s.whenReady {
            tabs.forEach {
                s.join(it.session)
                addons.join(it.session)
            }
        }
        s.onVisit = { session, visit -> tabs.find { it.session === session }?.visit = visit }
        s.runtime.autocompleteStorageDelegate = object : Autocomplete.StorageDelegate {
            override fun onLoginFetch(domain: String): GeckoResult<Array<Autocomplete.LoginEntry>> =
                GeckoResult.fromValue(if (Prefs.saveLogins) logins.of(domain).toTypedArray() else emptyArray())

            override fun onLoginSave(login: Autocomplete.LoginEntry) = logins.save(login)
        }
        if (Prefs.forget) s.runtime.storageController.clearData(StorageController.ClearFlags.ALL)
        scope.launch {
            listsReady = withContext(Dispatchers.IO) { Downloads.filters() }
            s.listsCame()
        }
    }

    /** What was typed: an address, or words to search for. */
    fun go(text: String) {
        val t = text.trim()
        if (t.isEmpty()) return
        val url = when {
            Regex("^(https?|about|view-source):\\S+$", RegexOption.IGNORE_CASE).matches(t) -> t
            Regex("^(localhost|[\\w-]+(\\.[\\w-]+)+)(:\\d+)?([/?#]\\S*)?$").matches(t) -> "https://$t"
            else -> "https://duckduckgo.com/?q=" + Uri.encode(t)
        }
        open(url)
    }

    fun open(url: String, newTab: Boolean = false, secret: Boolean = private) {
        val tab = current.takeUnless { newTab || it?.private != secret } ?: add(null, secret)
        tab.url = url
        show(tab)
        shield.whenReady {
            // Closed while it waited.
            if (tab !in tabs) return@whenReady
            if (!tab.session.isOpen) tab.session.open(shield.runtime)
            tab.session.loadUri(url)
        }
    }

    /** Puts a tab on the screen, or the start page. */
    fun show(tab: Tab?) {
        val before = current
        if (before !== tab) {
            before?.session?.takeIf { it.isOpen }?.let {
                it.setActive(false)
                shield.runtime.webExtensionController.setTabActive(it, false)
            }
            found = null
        }
        current = tab
        if (begun) addons.showActions()
        if (tab == null) return
        private = tab.private
        if (tab.asleep) {
            tab.asleep = false
            shield.whenReady {
                if (tab !in tabs) return@whenReady
                if (!tab.session.isOpen) tab.session.open(shield.runtime)
                val state = tab.state
                if (state != null) tab.session.restoreState(state) else tab.session.loadUri(tab.url)
                wake(tab)
            }
        } else {
            wake(tab)
        }
    }

    private fun wake(tab: Tab) {
        if (!tab.session.isOpen) return
        tab.session.setActive(true)
        shield.runtime.webExtensionController.setTabActive(tab.session, true)
    }

    /** The app comes to the screen, or leaves it. */
    fun active(on: Boolean) {
        current?.session?.takeIf { it.isOpen }?.setActive(on)
        if (!on) keep()
    }

    fun close(tab: Tab) {
        val at = tabs.indexOf(tab)
        if (at < 0) return
        tabs.removeAt(at)
        if (current === tab) {
            current = null
            full = false
            show(tabs.filter { it.private == tab.private }.let { it.getOrNull(at.coerceAtMost(it.size - 1)) })
        }
        if (begun) shield.closed(tab.session)
        host?.view?.let { if (it.session === tab.session) it.releaseSession() }
        tab.session.close()
    }

    fun closeAll() = tabs.toList().forEach(::close)

    private fun modes(s: GeckoSessionSettings) {
        s.userAgentMode = if (desktop) GeckoSessionSettings.USER_AGENT_MODE_DESKTOP else GeckoSessionSettings.USER_AGENT_MODE_MOBILE
        s.viewportMode = if (desktop) GeckoSessionSettings.VIEWPORT_MODE_DESKTOP else GeckoSessionSettings.VIEWPORT_MODE_MOBILE
    }

    fun useDesktop(on: Boolean) {
        desktop = on
        for (t in tabs) {
            modes(t.session.settings)
            if (t.session.isOpen) t.session.reload(GeckoSession.LOAD_FLAGS_BYPASS_CACHE)
        }
    }

    /** After a switch of the shield changed. */
    fun applyShield() {
        if (!begun) return
        shield.apply()
        // From memory, scripts would run again without being asked for.
        current?.session?.takeIf { it.isOpen }?.reload(GeckoSession.LOAD_FLAGS_BYPASS_CACHE)
    }

    /** Blocking on or off for the site of this tab, in Mozilla's engine as well. */
    fun protect(tab: Tab, on: Boolean) {
        val host = Uri.parse(tab.url).host ?: return
        Prefs.unshielded = if (on) Prefs.unshielded - host else Prefs.unshielded + host
        tab.permissions.filter { it.permission == GeckoSession.PermissionDelegate.PERMISSION_TRACKING }.forEach {
            allow(it, if (on) ContentPermission.VALUE_DENY else ContentPermission.VALUE_ALLOW)
        }
        applyShield()
    }

    fun allow(p: ContentPermission, value: Int) = shield.runtime.storageController.setPermission(p, value)

    /** After the whole phone's tunnel came or went. Open pages start again through it: their connections went directly. */
    fun proxy() {
        if (!begun) return
        val came = Device.port != null && !shield.byDevice
        shield.proxy()
        if (came) shield.whenReady { tabs.forEach { if (it.session.isOpen) it.session.reload() } }
    }

    fun clear() {
        closeAll()
        scope.launch(writing) { kept.delete() }
        clearHistory()
        shield.runtime.storageController.clearData(StorageController.ClearFlags.ALL)
    }

    fun clearHistory(then: () -> Unit = {}) {
        scope.launch {
            withContext(writing) { history.clear() }
            then()
        }
    }

    /** Another part of the app comes to the screen. */
    fun leaveFull() {
        if (full) current?.session?.exitFullScreen()
    }

    fun back(tab: Tab) {
        when {
            full -> tab.session.exitFullScreen()
            tab.canBack -> tab.session.goBack()
            tab.opener != null -> close(tab)
            else -> {
                tab.session.setActive(false)
                current = null
            }
        }
    }

    fun look(words: String, back: Boolean = false) {
        val finder = current?.session?.takeIf { it.isOpen }?.finder ?: return
        if (words.isEmpty()) {
            finder.clear()
            found = null
            return
        }
        finder.displayFlags = GeckoSession.FINDER_DISPLAY_HIGHLIGHT_ALL
        finder.find(words, if (back) GeckoSession.FINDER_FIND_BACKWARDS else 0).accept({ r -> if (r != null) found = r.current to r.total }, {})
    }

    /** Writes down which tabs are open. Not the private ones, and none when sites are to be forgotten. */
    private fun keep() {
        val list = tabs.filter { !it.private && it.url.startsWith("http") }
        if (Prefs.forget || list.isEmpty()) {
            scope.launch(writing) { kept.delete() }
            return
        }
        val json = JSONArray(list.map { JSONObject().put("url", it.url).put("title", it.title).put("state", it.state?.toString()) })
        val at = list.indexOf(current)
        scope.launch(writing) { kept.writeText(JSONObject().put("tabs", json).put("current", at).toString()) }
    }

    /** The tabs of the last time, which load when they are looked at. */
    private fun restore() {
        if (Prefs.forget || !kept.exists()) return
        runCatching {
            val all = JSONObject(kept.readText()).getJSONArray("tabs")
            for (n in 0 until all.length()) {
                val o = all.getJSONObject(n)
                add(null, false).apply {
                    url = o.getString("url")
                    title = o.getString("title")
                    state = if (o.has("state")) GeckoSession.SessionState.fromString(o.getString("state")) else null
                    asleep = true
                }
            }
        }.onFailure { Log.w("PrismRelay", "the open tabs weren't kept", it) }
    }

    /** Offers a file of a page for download, with what the site needs to know who asks. */
    fun download(url: String, tab: Tab?, name: String? = null, size: Long? = null) {
        if (!URLUtil.isNetworkUrl(url)) {
            Toast.makeText(app, R.string.cannot_download, Toast.LENGTH_LONG).show()
            return
        }
        val agent = if (desktop) desktopAgent() else GeckoSession.getDefaultUserAgent()
        shield.cookiesFor(url, tab?.private == true) { cookies ->
            host?.offer(
                NewLink(
                    url, name ?: URLUtil.guessFileName(url, null, null), size, cookies.ifEmpty { null },
                    tab?.url?.takeIf { it.startsWith("http") }, agent,
                ),
            )
        }
    }

    private fun desktopAgent(): String {
        val version = Regex("rv:([\\d.]+)").find(GeckoSession.getDefaultUserAgent())?.groupValues?.get(1) ?: "140.0"
        return "Mozilla/5.0 (X11; Linux x86_64; rv:$version) Gecko/20100101 Firefox/$version"
    }

    /** A file that exists only inside the page, or that can't be asked for twice: written down as it comes. */
    private fun save(body: InputStream, name: String) {
        scope.launch {
            val file = withContext(Dispatchers.IO) {
                var free: File? = null
                runCatching {
                    @Suppress("DEPRECATION")
                    val folder = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "Prism Relay").apply { mkdirs() }
                    val (stem, end) = name.substringBeforeLast('.') to name.substringAfterLast('.', "").let { if (it.isEmpty()) "" else ".$it" }
                    val new = generateSequence(0) { it + 1 }.map { File(folder, if (it == 0) name else "$stem ($it)$end") }.first { it.createNewFile() }
                    free = new
                    new.outputStream().use { body.copyTo(it) }
                    MediaScannerConnection.scanFile(app, arrayOf(new.path), null, null)
                    new
                }.onFailure { free?.delete() }.also { runCatching { body.close() } }.getOrNull()
            }
            Toast.makeText(app, if (file != null) app.getString(R.string.saved_as, file.name) else app.getString(R.string.not_saved), Toast.LENGTH_LONG).show()
        }
    }

    /** Another app's link: asks first. A page can't choose the app's part that opens, nor reach private ones. */
    private fun leaveFor(url: String) {
        if (url.startsWith("magnet:", ignoreCase = true)) {
            host?.offer(NewLink(url))
            return
        }
        val intent = runCatching { Intent.parseUri(url, Intent.URI_INTENT_SCHEME) }.getOrNull() ?: return
        outside = Intent(Intent.ACTION_VIEW, intent.data ?: return)
            .setPackage(intent.`package`)
            .addCategory(Intent.CATEGORY_BROWSABLE)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }

    /** A tab whose session isn't open yet: whoever asked for it opens it. */
    fun add(opener: String?, secret: Boolean): Tab {
        val settings = GeckoSessionSettings.Builder().usePrivateMode(secret).useTrackingProtection(true).suspendMediaWhenInactive(true).build()
        modes(settings)
        val tab = Tab(GeckoSession(settings), opener, secret)
        val on = Pages(tab)
        tab.session.apply {
            navigationDelegate = on
            progressDelegate = on
            contentDelegate = on
            historyDelegate = on
            promptDelegate = prompts.pages
            permissionDelegate = Permissions(tab)
        }
        tabs.add(tab)
        if (begun) {
            shield.join(tab.session)
            addons.join(tab.session)
        }
        return tab
    }

    private inner class Pages(val tab: Tab) :
        GeckoSession.NavigationDelegate, GeckoSession.ProgressDelegate, GeckoSession.ContentDelegate, GeckoSession.HistoryDelegate {
        override fun onLocationChange(s: GeckoSession, url: String?, permissions: MutableList<ContentPermission>, byUser: Boolean) {
            if (url == null || url == "about:blank" && tab.url.isNotEmpty()) return
            if (url.substringBefore('#') != tab.url.substringBefore('#')) tab.title = ""
            tab.url = url
            tab.permissions = permissions
        }

        override fun onCanGoBack(s: GeckoSession, can: Boolean) {
            tab.canBack = can
        }

        override fun onCanGoForward(s: GeckoSession, can: Boolean) {
            tab.canForward = can
        }

        override fun onLoadRequest(s: GeckoSession, r: GeckoSession.NavigationDelegate.LoadRequest): GeckoResult<AllowOrDeny> {
            val scheme = r.uri.substringBefore(':').lowercase()
            if (scheme in setOf("about", "blob", "data", "javascript", "view-source", "moz-extension", "resource")) return GeckoResult.allow()
            if (scheme != "http" && scheme != "https") {
                if (r.hasUserGesture || scheme == "magnet") leaveFor(r.uri)
                return GeckoResult.deny()
            }
            // A window that only shows an ad is closed again.
            if (tab.opener != null && tab.url.isEmpty() && shield.isAd(r.uri, tab.opener)) {
                close(tab)
                return GeckoResult.deny()
            }
            if (addons.isPackage(r.uri)) {
                addons.install(r.uri)
                return GeckoResult.deny()
            }
            return GeckoResult.allow()
        }

        override fun onNewSession(s: GeckoSession, url: String): GeckoResult<GeckoSession>? {
            if (shield.isAd(url, tab.url)) return null
            val new = add(tab.url, tab.private)
            // GeckoView opens it after this; until then it can't be made the active one.
            show(new)
            return GeckoResult.fromValue(new.session)
        }

        override fun onLoadError(s: GeckoSession, url: String?, e: WebRequestError): GeckoResult<String> {
            val text = when (e.category) {
                WebRequestError.ERROR_CATEGORY_SECURITY -> R.string.error_security
                WebRequestError.ERROR_CATEGORY_PROXY -> R.string.error_proxy
                else -> if (e.code == WebRequestError.ERROR_UNKNOWN_HOST) R.string.error_host else R.string.error_page
            }
            val page = """<!doctype html><meta name=viewport content="width=device-width"><meta name=color-scheme content="light dark">
                <title>${app.getString(R.string.error_title)}</title>
                <body style="font:16px/1.5 sans-serif;padding:22vh 28px 0;max-width:32em;margin:auto"><h1 style="font-size:22px">${app.getString(R.string.error_title)}</h1>
                <p>${app.getString(text)}<p style="opacity:.7;word-break:break-all">${android.text.TextUtils.htmlEncode(url.orEmpty().take(300))}"""
            return GeckoResult.fromValue("data:text/html;charset=utf-8;base64," + Base64.encodeToString(page.toByteArray(), Base64.NO_WRAP))
        }

        override fun onPageStart(s: GeckoSession, url: String) {
            tab.progress = 5
        }

        override fun onPageStop(s: GeckoSession, success: Boolean) {
            tab.progress = 100
        }

        override fun onProgressChange(s: GeckoSession, progress: Int) {
            tab.progress = progress
        }

        override fun onSecurityChange(s: GeckoSession, info: GeckoSession.ProgressDelegate.SecurityInformation) {
            tab.secure = info.isSecure
        }

        override fun onSessionStateChange(s: GeckoSession, state: GeckoSession.SessionState) {
            tab.state = state
        }

        override fun onTitleChange(s: GeckoSession, title: String?) {
            tab.title = title.orEmpty()
            if (!tab.private && Prefs.keepHistory && tab.url.startsWith("http") && tab.title.isNotEmpty()) {
                val (url, name) = tab.url to tab.title
                scope.launch(writing) { history.add(url, name) }
            }
        }

        override fun onCloseRequest(s: GeckoSession) = close(tab)

        override fun onFullScreen(s: GeckoSession, on: Boolean) {
            if (tab === current) full = on
        }

        override fun onContextMenu(s: GeckoSession, x: Int, y: Int, e: GeckoSession.ContentDelegate.ContextElement) {
            val image = e.srcUri.takeIf { e.type == GeckoSession.ContentDelegate.ContextElement.TYPE_IMAGE }
            val media = e.srcUri.takeIf { image == null && e.type != GeckoSession.ContentDelegate.ContextElement.TYPE_NONE }
            if (e.linkUri != null || image != null || media != null) held = Held(e.linkUri, image, media)
        }

        /** Something the engine doesn't show: a file. */
        override fun onExternalResponse(s: GeckoSession, r: WebResponse) {
            Log.i("PrismRelay", "a page leads to a file")
            shield.stayed(s)
            fun header(name: String) = r.headers.entries.find { it.key.equals(name, ignoreCase = true) }?.value
            // "Some bytes" says nothing, but would turn a .zip into a .bin.
            val type = header("content-type")?.substringBefore(';')?.trim()?.takeIf { it != "application/octet-stream" }
            val name = URLUtil.guessFileName(r.uri, header("content-disposition"), type)
            if (type == "application/x-xpinstall" && addons.isPackage(r.uri)) {
                r.body?.close()
                addons.install(r.uri)
            } else if (URLUtil.isNetworkUrl(r.uri)) {
                r.body?.close()
                download(r.uri, tab, name, header("content-length")?.toLongOrNull()?.takeIf { it > 0 })
            } else {
                r.body?.let { save(it, name) }
            }
            // A tab that was only opened for the file.
            if (tab.opener != null && tab.title.isEmpty() && tab.url.let { it.isEmpty() || it == r.uri }) close(tab)
        }

        /** The page's process ended. Another one shows it again. */
        override fun onCrash(s: GeckoSession) = again()

        override fun onKill(s: GeckoSession) = again()

        private fun again() {
            tab.asleep = true
            if (tab === current) {
                current = null
                show(tab)
            }
        }
    }

    private inner class Permissions(val tab: Tab) : GeckoSession.PermissionDelegate {
        override fun onAndroidPermissionsRequest(s: GeckoSession, names: Array<String>?, answer: GeckoSession.PermissionDelegate.Callback) {
            val host = host ?: return answer.reject()
            host.permissions(names.orEmpty().filter { it != Manifest.permission.MODIFY_AUDIO_SETTINGS }.toTypedArray()) { if (it) answer.grant() else answer.reject() }
        }

        override fun onContentPermissionRequest(s: GeckoSession, p: ContentPermission): GeckoResult<Int> {
            val question = when (p.permission) {
                GeckoSession.PermissionDelegate.PERMISSION_GEOLOCATION -> R.string.ask_location
                GeckoSession.PermissionDelegate.PERMISSION_MEDIA_KEY_SYSTEM_ACCESS -> R.string.ask_drm
                GeckoSession.PermissionDelegate.PERMISSION_LOCAL_DEVICE_ACCESS, GeckoSession.PermissionDelegate.PERMISSION_LOCAL_NETWORK_ACCESS -> R.string.ask_network
                GeckoSession.PermissionDelegate.PERMISSION_STORAGE_ACCESS -> if (Prefs.blockCookies && shielded(tab.url)) return no() else return yes()
                GeckoSession.PermissionDelegate.PERMISSION_PERSISTENT_STORAGE, GeckoSession.PermissionDelegate.PERMISSION_AUTOPLAY_INAUDIBLE -> return yes()
                // Sound that starts by itself, notifications, headsets.
                else -> return no()
            }
            val result = GeckoResult<Int>()
            prompts.ask(app.getString(question, hostOf(p.uri))) { result.complete(if (it) ContentPermission.VALUE_ALLOW else ContentPermission.VALUE_DENY) }
            return result
        }

        private fun yes() = GeckoResult.fromValue(ContentPermission.VALUE_ALLOW)
        private fun no() = GeckoResult.fromValue(ContentPermission.VALUE_DENY)

        override fun onMediaPermissionRequest(
            s: GeckoSession, url: String, video: Array<GeckoSession.PermissionDelegate.MediaSource>?,
            audio: Array<GeckoSession.PermissionDelegate.MediaSource>?, answer: GeckoSession.PermissionDelegate.MediaCallback,
        ) {
            val question = if (video.isNullOrEmpty()) R.string.ask_microphone else if (audio.isNullOrEmpty()) R.string.ask_camera else R.string.ask_both
            prompts.ask(app.getString(question, hostOf(url))) { if (it) answer.grant(video?.firstOrNull(), audio?.firstOrNull()) else answer.reject() }
        }
    }

    init {
        restore()
    }

    companion object {
        private var one: Browser? = null

        /** Only on the main thread. */
        fun of(c: Context) = one ?: Browser(c.applicationContext).also { one = it }

        /** When there is one already. */
        fun now() = one
    }
}
