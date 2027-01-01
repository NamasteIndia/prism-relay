package io.github.namasteindia.prismrelay

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.os.Message
import android.view.View
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.ServiceWorkerClient
import android.webkit.ServiceWorkerController
import android.webkit.URLUtil
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Toast
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.ByteArrayInputStream
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** Files a page plays, which can be downloaded: whole ones, and the lists of streams. */
private val Media = setOf("mp4", "webm", "m4v", "mov", "mkv", "mp3", "m4a", "ogg", "flac", "m3u8", "mpd")

/** Android's WebView has no extensions, so the page's classes and ids are asked for the styles that hide ads. */
private const val NAMES = """(function(){var c=new Set(),i=new Set();
document.querySelectorAll('[class],[id]').forEach(function(e){if(c.size<4000)e.classList.forEach(function(n){c.add(n)});if(e.id&&i.size<4000)i.add(e.id)});
return {c:[...c],i:[...i]}})()"""

/** What came with one page. */
class Visit {
    /** What was kept from loading. */
    var blocked by mutableIntStateOf(0)
    val media = mutableStateListOf<String>()
}

class Tab(val web: WebView, /** The page whose link or script opened it. */ val opener: String?) {
    var url by mutableStateOf("")
    var title by mutableStateOf("")
    var progress by mutableIntStateOf(100)
    var canBack by mutableStateOf(false)
    var canForward by mutableStateOf(false)

    var visit by mutableStateOf(Visit())
    val blocked get() = visit.blocked
    val media get() = visit.media

    /** The visit being loaded: a page's parts can be asked for before Android says that the page started. */
    @Volatile
    var coming = visit

    /** The page for the threads that load its parts; [url] belongs to the main thread. */
    @Volatile
    var page = ""
}

/** The built-in browser: Android's own Chromium (WebView), with [Downloads.block] in front of what pages load. */
class Browser(private val activity: Activity, private val scope: CoroutineScope, private val onDownload: (NewLink) -> Unit) {
    val tabs = mutableStateListOf<Tab>()

    /** Null: the start page. */
    var current by mutableStateOf<Tab?>(null)
    var desktop by mutableStateOf(false)
        private set

    /** A video that fills the screen, and how to end that. */
    var fullscreen by mutableStateOf<View?>(null)
    private var leave: WebChromeClient.CustomViewCallback? = null

    /** A link or picture held down. */
    var held by mutableStateOf<Held?>(null)

    /** A link for another app, which opens only when the user agrees. */
    var outside by mutableStateOf<Intent?>(null)

    /** The full lists are there, not only the built-in hosts. */
    var listsReady by mutableStateOf(false)
        private set
    private var started = false

    /** Set by the activity: shows the system's file picker. */
    var pickFile: (Intent) -> Boolean = { false }
    private var picked: ValueCallback<Array<Uri>>? = null

    data class Held(val link: String?, val image: String?)

    private val phoneAgent by lazy {
        // Some sites refuse browsers inside apps.
        WebSettings.getDefaultUserAgent(activity).replace("; wv", "").replace(Regex(" Version/\\S+"), "")
    }
    private val desktopAgent by lazy {
        val chrome = Regex("Chrome/\\S+").find(phoneAgent)?.value ?: "Chrome/140.0.0.0"
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) $chrome Safari/537.36"
    }

    /** With the first page: clears what should be forgotten, and gets the filter lists. */
    private fun start() {
        if (started) return
        started = true
        if (Prefs.forget) clearData()
        ServiceWorkerController.getInstance().setServiceWorkerClient(object : ServiceWorkerClient() {
            // A worker belongs to a site, not to a tab.
            override fun shouldInterceptRequest(request: WebResourceRequest): WebResourceResponse? {
                val page = request.requestHeaders["Referer"] ?: return null
                return if (refused(request, page) != null) nothing() else null
            }
        })
        scope.launch {
            listsReady = withContext(Dispatchers.IO) { Downloads.filters() }
            // The first page was there before them.
            for (t in tabs.toList()) hideAds(t.web, t.web.url ?: continue)
        }
    }

    /** What was typed: an address, or words to search for. */
    fun go(text: String) {
        val t = text.trim()
        if (t.isEmpty()) return
        val url = when {
            Regex("^https?://\\S+$", RegexOption.IGNORE_CASE).matches(t) -> t
            Regex("^(localhost|[\\w-]+(\\.[\\w-]+)+)(:\\d+)?([/?#]\\S*)?$").matches(t) -> "https://$t"
            else -> "https://duckduckgo.com/?q=" + Uri.encode(t)
        }
        open(url)
    }

    fun open(url: String, newTab: Boolean = false) {
        val tab = current.takeUnless { newTab } ?: add(null)
        current = tab
        tab.web.loadUrl(tidy(url))
    }

    private fun tidy(url: String) = if (Prefs.cleanLinks && shielded(url)) Downloads.clean(url) else url

    private fun shielded(page: String) = Uri.parse(page).host !in Prefs.unshielded

    fun close(tab: Tab) {
        val at = tabs.indexOf(tab)
        if (at < 0) return
        tabs.removeAt(at)
        if (current === tab) current = tabs.getOrNull(at) ?: tabs.lastOrNull()
        tab.web.destroy()
    }

    fun closeAll() = tabs.toList().forEach(::close)

    fun useDesktop(on: Boolean) {
        desktop = on
        for (t in tabs) {
            t.web.settings.userAgentString = if (on) desktopAgent else phoneAgent
            t.web.reload()
        }
    }

    /** After a switch of the shield changed. */
    fun applyShield() {
        for (t in tabs) CookieManager.getInstance().setAcceptThirdPartyCookies(t.web, !Prefs.blockCookies || !shielded(t.url))
        // Scripts the page already has in memory would run again without being asked for.
        current?.web?.clearCache(false)
        current?.web?.reload()
    }

    fun clear() {
        closeAll()
        clearData()
    }

    private fun clearData() {
        CookieManager.getInstance().removeAllCookies(null)
        CookieManager.getInstance().flush()
        WebStorage.getInstance().deleteAllData()
        WebView(activity).run {
            clearCache(true)
            destroy()
        }
    }

    fun leaveFullscreen() {
        leave?.onCustomViewHidden()
        leave = null
        fullscreen = null
    }

    fun filePicked(result: Int, data: Intent?) {
        picked?.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(result, data))
        picked = null
    }

    fun download(url: String, tab: Tab?, name: String? = null, size: Long? = null) {
        if (!URLUtil.isNetworkUrl(url)) {
            Toast.makeText(activity, R.string.cannot_download, Toast.LENGTH_LONG).show()
            return
        }
        onDownload(
            NewLink(
                url, name ?: URLUtil.guessFileName(url, null, null), size,
                CookieManager.getInstance().getCookie(url), tab?.page?.takeIf { it.startsWith("http") }, tab?.web?.settings?.userAgentString,
            ),
        )
    }

    private fun nothing() = WebResourceResponse("text/plain", "utf-8", ByteArrayInputStream(ByteArray(0)))

    /** "ads" or "trackers" when the page may not load this. Called on the pages' own threads. */
    private fun refused(r: WebResourceRequest, page: String, type: String = kind(r)): String? {
        val url = r.url.toString()
        if (!url.startsWith("http") || !page.startsWith("http") || !shielded(page)) return null
        val (ads, trackers) = Prefs.blockAds to Prefs.blockTrackers
        if (!ads && !trackers) return null
        return Downloads.block(url, page, type, ads, trackers)
    }

    private fun kind(r: WebResourceRequest): String {
        val accept = r.requestHeaders["Accept"].orEmpty()
        val end = r.url.path.orEmpty().substringAfterLast('.', "").lowercase()
        return when {
            r.requestHeaders.containsKey("X-Requested-With") -> "xmlhttprequest"
            accept.startsWith("image/") || end in setOf("png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "ico") -> "image"
            accept.startsWith("text/css") || end == "css" -> "stylesheet"
            accept.startsWith("text/html") -> "sub_frame"
            end in setOf("woff", "woff2", "ttf", "otf") -> "font"
            end in Media -> "media"
            end == "js" -> "script"
            else -> ""
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun add(opener: String?): Tab {
        start()
        val web = WebView(activity)
        val tab = Tab(web, opener)
        web.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            useWideViewPort = true
            loadWithOverviewMode = true
            builtInZoomControls = true
            displayZoomControls = false
            allowFileAccess = false
            allowContentAccess = false
            setGeolocationEnabled(false)
            setSupportMultipleWindows(true)
            mixedContentMode = WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
            userAgentString = if (desktop) desktopAgent else phoneAgent
        }
        CookieManager.getInstance().setAcceptThirdPartyCookies(web, !Prefs.blockCookies)
        web.webViewClient = Pages(tab)
        web.webChromeClient = Chrome(tab)
        web.setDownloadListener { url, _, disposition, type, length ->
            // The link was no page: the one before it is still shown.
            tab.page = tab.url
            tab.coming = tab.visit
            // "Some bytes" says nothing, but would turn a .zip into a .bin.
            val known = type.takeIf { it != "application/octet-stream" }
            download(url, tab, URLUtil.guessFileName(url, disposition, known), length.takeIf { it > 0 })
            // A tab that was only opened for the file.
            if (tab.opener != null && tab.title.isEmpty()) close(tab)
        }
        web.setOnLongClickListener {
            val hit = web.hitTestResult
            val extra = hit.extra
            when (hit.type) {
                WebView.HitTestResult.SRC_ANCHOR_TYPE -> held = Held(extra, null)
                WebView.HitTestResult.IMAGE_TYPE -> held = Held(null, extra)
                WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE -> {
                    // Of a picture that is a link only the picture is given; the link comes in a message.
                    web.requestFocusNodeHref(
                        android.os.Handler(android.os.Looper.getMainLooper()) { m ->
                            held = Held(m.data.getString("url"), extra)
                            true
                        }.obtainMessage(),
                    )
                }
                else -> return@setOnLongClickListener false
            }
            true
        }
        tabs.add(tab)
        return tab
    }

    private inner class Pages(val tab: Tab) : WebViewClient() {
        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
            val url = request.url.toString()
            if (request.isForMainFrame) {
                // A window that only shows an ad is closed again.
                if (Prefs.blockPopups && tab.opener != null && tab.page.isEmpty() && refused(request, tab.opener, "sub_frame") != null) {
                    activity.runOnUiThread { close(tab) }
                    return nothing()
                }
                tab.page = url
                tab.coming = Visit()
                return null
            }
            val visit = tab.coming
            if (refused(request, tab.page) != null) {
                activity.runOnUiThread {
                    visit.blocked++
                    Prefs.blocked++
                }
                return nothing()
            }
            if (request.url.path.orEmpty().substringAfterLast('.', "").lowercase() in Media) {
                activity.runOnUiThread { if (url !in visit.media && visit.media.size < 20) visit.media.add(url) }
            }
            return null
        }

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            val url = request.url.toString()
            return when (request.url.scheme?.lowercase()) {
                "http", "https" -> {
                    val tidy = if (request.isForMainFrame) tidy(url) else url
                    if (tidy != url) view.loadUrl(tidy)
                    tidy != url
                }
                "about", "blob", "data", "javascript" -> false
                else -> {
                    if (request.isForMainFrame && request.hasGesture()) leaveFor(url)
                    true
                }
            }
        }

        override fun onPageStarted(view: WebView, url: String, icon: Bitmap?) {
            tab.page = url
            tab.url = url
            tab.title = ""
            if (tab.coming === tab.visit) tab.coming = Visit()
            tab.visit = tab.coming
            CookieManager.getInstance().setAcceptThirdPartyCookies(view, !Prefs.blockCookies || !shielded(url))
        }

        override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
            tab.url = url
            tab.canBack = view.canGoBack()
            tab.canForward = view.canGoForward()
        }

        override fun onPageCommitVisible(view: WebView, url: String) = hideAds(view, url)

        override fun onPageFinished(view: WebView, url: String) = hideAds(view, url)

        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            // Without an answer Android would end the whole app, downloads included.
            close(tab)
            return true
        }
    }

    private fun hideAds(view: WebView, url: String) {
        if (!Prefs.blockAds || !url.startsWith("http") || !shielded(url)) return
        view.evaluateJavascript(NAMES) { answer ->
            val names = runCatching { JSONObject(answer) }.getOrNull() ?: return@evaluateJavascript
            scope.launch {
                val css = withContext(Dispatchers.IO) { Downloads.hide(url, names.getJSONArray("c"), names.getJSONArray("i")) }
                // Not a <style>: many sites' security rules forbid it.
                if (css.isNotEmpty() && tabs.any { it.web === view } && view.url == url) {
                    view.evaluateJavascript(
                        "try{var s=new CSSStyleSheet();s.replaceSync(${JSONObject.quote(css)});" +
                            "document.adoptedStyleSheets=[...document.adoptedStyleSheets,s]}catch(e){}",
                        null,
                    )
                }
            }
        }
    }

    /** Another app's link: asks first. A page can't choose the app's part that opens, nor reach private ones. */
    private fun leaveFor(url: String) {
        if (url.startsWith("magnet:")) {
            Toast.makeText(activity, R.string.no_torrents, Toast.LENGTH_LONG).show()
            return
        }
        val intent = runCatching { Intent.parseUri(url, Intent.URI_INTENT_SCHEME) }.getOrNull() ?: return
        outside = Intent(Intent.ACTION_VIEW, intent.data ?: return)
            .setPackage(intent.`package`)
            .addCategory(Intent.CATEGORY_BROWSABLE)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }

    private inner class Chrome(val tab: Tab) : WebChromeClient() {
        override fun onProgressChanged(view: WebView, progress: Int) {
            tab.progress = progress
        }

        override fun onReceivedTitle(view: WebView, title: String?) {
            tab.title = title.orEmpty()
        }

        override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, result: Message): Boolean {
            if (Prefs.blockPopups && !isUserGesture) return false
            val new = add(tab.page)
            (result.obj as WebView.WebViewTransport).webView = new.web
            result.sendToTarget()
            current = new
            return true
        }

        override fun onCloseWindow(window: WebView) {
            tabs.find { it.web === window }?.let(::close)
        }

        override fun onShowCustomView(view: View, callback: CustomViewCallback) {
            leave = callback
            fullscreen = view
        }

        override fun onHideCustomView() {
            leave = null
            fullscreen = null
        }

        override fun onShowFileChooser(view: WebView, done: ValueCallback<Array<Uri>>, what: FileChooserParams): Boolean {
            picked?.onReceiveValue(null)
            picked = done
            if (pickFile(what.createIntent())) return true
            picked = null
            return false
        }
    }
}
