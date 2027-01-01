package io.github.namasteindia.prismrelay

import android.graphics.Bitmap
import android.util.Log
import android.widget.Toast
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.util.WeakHashMap
import org.mozilla.geckoview.AllowOrDeny
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoRuntime
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.WebExtension
import org.mozilla.geckoview.WebExtensionController

/** An add-on worth naming: most of Mozilla's recommended ones for Android. */
class Offer(val id: String, val name: String, val text: Int)

val Offers = listOf(
    Offer("ublock-origin", "uBlock Origin", R.string.offer_ublock),
    Offer("darkreader", "Dark Reader", R.string.offer_dark),
    Offer("privacy-badger17", "Privacy Badger", R.string.offer_badger),
    Offer("bitwarden-password-manager", "Bitwarden", R.string.offer_bitwarden),
    Offer("sponsorblock", "SponsorBlock", R.string.offer_sponsor),
)

/** Firefox add-ons. Mozilla signs every one; GeckoView refuses others. */
class Addons(private val browser: Browser, runtime: GeckoRuntime) {
    private val controller = runtime.webExtensionController

    /** All but the app's own. */
    var list by mutableStateOf<List<WebExtension>>(emptyList())
        private set
    val icons = mutableStateMapOf<String, Bitmap>()

    /** What an add-on's button does now: its title, its badge, whether it can be tapped. */
    val actions = mutableStateMapOf<String, WebExtension.Action>()

    /** What [actions] is made of: an add-on's button everywhere, and where it differs in one tab. */
    private val usual = HashMap<String, WebExtension.Action>()
    private val special = WeakHashMap<GeckoSession, HashMap<String, WebExtension.Action>>()

    /** One is being downloaded. */
    var busy by mutableStateOf(false)
        private set

    /** The little page an add-on shows after a tap on its button. */
    var popup by mutableStateOf<GeckoSession?>(null)
        private set

    init {
        controller.setPromptDelegate(object : WebExtensionController.PromptDelegate {
            override fun onInstallPromptRequest(
                e: WebExtension, permissions: Array<String>, sites: Array<String>, data: Array<String>,
            ): GeckoResult<WebExtension.PermissionPromptResponse> {
                val result = GeckoResult<WebExtension.PermissionPromptResponse>()
                val app = browser.app
                val may = describe(permissions, sites)
                browser.prompts.ask(app.getString(R.string.install_addon, e.metaData.name, e.metaData.version) + may) {
                    result.complete(WebExtension.PermissionPromptResponse(it, false, false))
                }
                return result
            }

            override fun onUpdatePrompt(e: WebExtension, permissions: Array<String>, sites: Array<String>, data: Array<String>) = more(e, permissions, sites)

            override fun onOptionalPrompt(e: WebExtension, permissions: Array<String>, sites: Array<String>, data: Array<String>) = more(e, permissions, sites)

            private fun more(e: WebExtension, permissions: Array<String>, sites: Array<String>): GeckoResult<AllowOrDeny> {
                val result = GeckoResult<AllowOrDeny>()
                browser.prompts.ask(browser.app.getString(R.string.addon_wants, e.metaData.name) + describe(permissions, sites)) {
                    result.complete(if (it) AllowOrDeny.ALLOW else AllowOrDeny.DENY)
                }
                return result
            }
        })
        controller.setAddonManagerDelegate(object : WebExtensionController.AddonManagerDelegate {
            override fun onInstalled(e: WebExtension) = read()
            override fun onUninstalled(e: WebExtension) = read()
            override fun onEnabled(e: WebExtension) = read()
            override fun onDisabled(e: WebExtension) = read()
            override fun onReady(e: WebExtension) = read()
        })
        read(update = true)
    }

    private fun describe(permissions: Array<String>, sites: Array<String>): String {
        val all = permissions.toList() + if (sites.any { it == "<all_urls>" || it.startsWith("*://*/") }) listOf(browser.app.getString(R.string.every_site)) else sites.toList()
        return if (all.isEmpty()) "" else "\n\n" + browser.app.getString(R.string.it_may) + "\n" + all.take(14).joinToString("\n") { "• $it" }
    }

    private fun read(update: Boolean = false) {
        controller.list().accept({ all ->
            list = all.orEmpty().filter { !it.isBuiltIn }
            for (e in list) {
                e.metaData.icon.getBitmap(96).accept({ if (it != null) icons[e.id] = it }, {})
                e.setActionDelegate(Buttons(e, null))
                e.setTabDelegate(object : WebExtension.TabDelegate {
                    override fun onNewTab(from: WebExtension, what: WebExtension.CreateTabDetails): GeckoResult<GeckoSession> {
                        val tab = browser.add(null, browser.private)
                        if (what.active != false) browser.show(tab)
                        popup = null
                        return GeckoResult.fromValue(tab.session)
                    }

                    override fun onOpenOptionsPage(from: WebExtension) = options(from)
                })
                if (update && e.metaData.enabled) controller.update(e).accept({}, {})
            }
            browser.tabs.forEach { join(it.session) }
        }, { Log.w("PrismRelay", "the add-ons can't be listed", it) })
    }

    /** Add-ons have a button for each tab, and may close tabs or open other addresses in them. */
    fun join(session: GeckoSession) {
        val of = session.webExtensionController
        for (e in list) {
            of.setActionDelegate(e, Buttons(e, session))
            of.setTabDelegate(e, object : WebExtension.SessionTabDelegate {
                override fun onCloseTab(from: WebExtension?, s: GeckoSession): GeckoResult<AllowOrDeny> {
                    browser.tabs.find { it.session === s }?.let(browser::close)
                    return GeckoResult.allow()
                }

                override fun onUpdateTab(from: WebExtension, s: GeckoSession, what: WebExtension.UpdateTabDetails): GeckoResult<AllowOrDeny> {
                    if (what.active == true) browser.tabs.find { it.session === s }?.let(browser::show)
                    return GeckoResult.allow()
                }
            })
        }
    }

    /** The buttons as they are for the tab on the screen. */
    fun showActions() {
        val here = browser.current?.let { special[it.session] }
        for (e in list) {
            val all = usual[e.id]
            val own = here?.get(e.id)
            val now = if (own != null && all != null) own.withDefault(all) else own ?: all
            if (now != null) actions[e.id] = now else actions.remove(e.id)
        }
    }

    private inner class Buttons(val e: WebExtension, val of: GeckoSession?) : WebExtension.ActionDelegate {
        override fun onBrowserAction(from: WebExtension, session: GeckoSession?, action: WebExtension.Action) {
            if (of == null) usual[e.id] = action else special.getOrPut(of) { HashMap() }[e.id] = action
            showActions()
        }

        override fun onTogglePopup(from: WebExtension, action: WebExtension.Action) = open()

        override fun onOpenPopup(from: WebExtension, action: WebExtension.Action) = open()

        private fun open(): GeckoResult<GeckoSession> {
            val session = GeckoSession()
            session.contentDelegate = object : GeckoSession.ContentDelegate {
                override fun onCloseRequest(s: GeckoSession) = closePopup()
            }
            session.promptDelegate = browser.prompts.pages
            session.open(browser.shield.runtime)
            val before = popup
            popup = session
            before?.close()
            return GeckoResult.fromValue(session)
        }
    }

    fun closePopup() {
        popup?.close()
        popup = null
    }

    fun options(e: WebExtension) {
        closePopup()
        e.metaData.optionsPageUrl?.let { browser.open(it, newTab = true, secret = false) }
    }

    /** Whether a link of addons.mozilla.org leads to an add-on itself, not to its page. */
    fun isPackage(url: String) = url.startsWith("https://addons.mozilla.org/") && url.substringBefore('?').endsWith(".xpi")

    fun install(o: Offer) = install("https://addons.mozilla.org/firefox/downloads/latest/${o.id}/latest.xpi")

    fun install(url: String) {
        busy = true
        controller.install(url, WebExtensionController.INSTALLATION_METHOD_MANAGER).accept(
            {
                busy = false
                read()
            },
            {
                busy = false
                Log.w("PrismRelay", "the add-on wasn't installed", it)
                Toast.makeText(browser.app, R.string.addon_failed, Toast.LENGTH_LONG).show()
            },
        )
    }

    fun enable(e: WebExtension, on: Boolean) {
        val by = WebExtensionController.EnableSource.USER
        (if (on) controller.enable(e, by) else controller.disable(e, by)).accept({ read() }, {})
    }

    fun remove(e: WebExtension) {
        controller.uninstall(e).accept({ read() }, {})
        actions.remove(e.id)
        usual.remove(e.id)
        special.values.forEach { it.remove(e.id) }
    }

    fun allowPrivate(e: WebExtension, on: Boolean) {
        controller.setAllowedInPrivateBrowsing(e, on).accept({ read() }, {})
    }
}
