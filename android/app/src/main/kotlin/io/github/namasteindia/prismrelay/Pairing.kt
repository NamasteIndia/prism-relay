package io.github.namasteindia.prismrelay

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import java.net.URLDecoder

/** The code Prism Relay shows on the PC (`pairingLink` in app/src/lib/relay.ts): a relay's addresses and its key. */
object Pairing {
    /** These settings with the PC's relay. Null when the text is no such code. */
    fun read(text: String, now: Settings): Settings? {
        val link = Uri.parse(text.trim())
        if (link.scheme != "prism-relay" || link.host != "pair") return null
        // As a form writes it: a plus is a space, and a plus itself is %2B.
        val all = runCatching {
            link.encodedQuery.orEmpty().split('&').map { part ->
                fun read(s: String) = URLDecoder.decode(s, "UTF-8").trim()
                read(part.substringBefore('=')) to read(part.substringAfter('=', ""))
            }
        }.getOrNull() ?: return null
        fun one(name: String) = all.firstOrNull { it.first == name }?.second.orEmpty()
        fun web(url: String) = Uri.parse(url).run {
            userInfo == null && (scheme == "https" && !host.isNullOrEmpty() || scheme == "http" && host == "127.0.0.1")
        }
        if (!web(one("u")) || one("k").isEmpty()) return null
        val known = Regions.all.map { it.id }.toSet()
        val account = one("a").takeIf { Regex("[A-Za-z0-9-]+").matches(it) }
        val usual = if (account == null) emptyList() else one("c").split(' ').map { it to "https://prism-relay-$it.$account.workers.dev/" }
        val others = all.filter { it.first == "x" }.map { (_, it) -> it.substringBefore(' ') to it.substringAfter(' ', "") }
        val regions = (usual + others).filter { (id, url) -> id in known && web(url) }.toMap()
        return now.copy(relayOn = true, relayUrl = one("u"), relayKey = one("k"), regions = regions, region = one("r").takeIf { it in regions }.orEmpty())
    }
}

/** Takes the code with the camera or as text, and asks before anything changes. */
@Composable
fun PairDialog(onClose: () -> Unit) {
    var text by remember { mutableStateOf("") }
    var wrong by remember { mutableStateOf(false) }
    var found by remember { mutableStateOf<Settings?>(null) }
    fun take(code: String) {
        found = Pairing.read(code, Downloads.settings)
        wrong = found == null
    }
    val scan = rememberLauncherForActivityResult(ScanContract()) { it.contents?.let(::take) }
    val say = stringResource(R.string.pair_scan_text)
    val new = found
    if (new != null) {
        AlertDialog(
            onClose,
            { TextButton({ Downloads.save(new); onClose() }) { Text(stringResource(R.string.use_it)) } },
            dismissButton = { TextButton(onClose) { Text(stringResource(R.string.cancel)) } },
            title = { Text(stringResource(R.string.pair_found), fontSize = 18.sp) },
            text = { Text(stringResource(R.string.pair_found_text, hostOf(new.relayUrl), new.regions.size)) },
            containerColor = card,
        )
        return
    }
    AlertDialog(
        onClose,
        { TextButton({ take(text) }) { Text(stringResource(R.string.use_text)) } },
        dismissButton = { TextButton(onClose) { Text(stringResource(R.string.cancel)) } },
        title = { Text(stringResource(R.string.pair), fontSize = 18.sp) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(stringResource(R.string.pair_text))
                MainButton(stringResource(R.string.pair_scan), Modifier.fillMaxWidth(), R.drawable.ic_grid) {
                    scan.launch(ScanOptions().setDesiredBarcodeFormats(ScanOptions.QR_CODE).setPrompt(say).setBeepEnabled(false).setOrientationLocked(false))
                }
                Field(text, { text = it; wrong = false }, R.string.pair_as_text, error = if (wrong) stringResource(R.string.pair_wrong) else null)
            }
        },
        containerColor = card,
    )
}
