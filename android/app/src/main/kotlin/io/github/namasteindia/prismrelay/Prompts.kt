package io.github.namasteindia.prismrelay

import android.app.DatePickerDialog
import android.app.TimePickerDialog
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import android.text.format.DateFormat
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.io.File
import java.time.LocalDate
import java.time.LocalTime
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.mozilla.geckoview.AllowOrDeny
import org.mozilla.geckoview.Autocomplete
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSession.PromptDelegate
import org.mozilla.geckoview.GeckoSession.PromptDelegate.PromptResponse

/** What pages ask the user: messages, lists to choose from, dates, files, sign-ins, permissions. */
class Prompts(private val browser: Browser) {
    /** One after the other; the first is shown. */
    val open = mutableStateListOf<Ask>()
    private val scope = MainScope()

    class Ask(
        val title: String?,
        val text: String?,
        /** Fields to fill in: their names, what they start with, and whether it is a password. */
        val fields: List<Triple<Int, String, Boolean>> = emptyList(),
        val choices: List<Option> = emptyList(),
        val several: Boolean = false,
        val yes: Int = R.string.ok,
        val no: Int? = R.string.cancel,
        /** The answer: what the fields hold, or the chosen ones' numbers. Null: cancelled. */
        val done: (List<String>?) -> Unit,
    )

    class Option(val id: String, val name: String, val on: Boolean, val enabled: Boolean, val heading: Boolean = false)

    private fun Ask.show() {
        open.add(this)
    }

    /** A question for yes or no. */
    fun ask(text: String, then: (Boolean) -> Unit) = Ask(null, text, yes = R.string.allow, no = R.string.refuse) { then(it != null) }.show()

    private fun <T : PromptDelegate.BasePrompt> T.show(ask: (done: (PromptResponse) -> Unit) -> Ask): GeckoResult<PromptResponse> {
        val result = GeckoResult<PromptResponse>()
        // Asked once: whoever takes a question off `open` answers it. `isComplete` says nothing here, as it is set
        // by making the answer.
        val shown = ask { result.complete(it) }
        setDelegate(object : PromptDelegate.PromptInstanceDelegate {
            // The page took it back.
            override fun onPromptDismiss(prompt: PromptDelegate.BasePrompt) {
                open.remove(shown)
            }
        })
        shown.show()
        return result
    }

    val pages = object : PromptDelegate {
        override fun onAlertPrompt(s: GeckoSession, p: PromptDelegate.AlertPrompt) =
            p.show { done -> Ask(p.title, p.message, no = null) { done(p.dismiss()) } }

        override fun onButtonPrompt(s: GeckoSession, p: PromptDelegate.ButtonPrompt) = p.show { done ->
            Ask(p.title, p.message) {
                done(p.confirm(if (it != null) PromptDelegate.ButtonPrompt.Type.POSITIVE else PromptDelegate.ButtonPrompt.Type.NEGATIVE))
            }
        }

        override fun onTextPrompt(s: GeckoSession, p: PromptDelegate.TextPrompt) = p.show { done ->
            Ask(p.title, p.message, listOf(Triple(R.string.answer, p.defaultValue.orEmpty(), false))) { done(if (it != null) p.confirm(it[0]) else p.dismiss()) }
        }

        override fun onAuthPrompt(s: GeckoSession, p: PromptDelegate.AuthPrompt) = p.show { done ->
            val only = p.authOptions.flags and PromptDelegate.AuthPrompt.AuthOptions.Flags.ONLY_PASSWORD != 0
            val password = Triple(R.string.password, p.authOptions.password.orEmpty(), true)
            val fields = if (only) listOf(password) else listOf(Triple(R.string.user_name, p.authOptions.username.orEmpty(), false), password)
            Ask(p.title, listOfNotNull(p.authOptions.uri?.let(::hostOf), p.message).joinToString("\n"), fields) {
                done(if (it == null) p.dismiss() else if (only) p.confirm(it[0]) else p.confirm(it[0], it[1]))
            }
        }

        override fun onChoicePrompt(s: GeckoSession, p: PromptDelegate.ChoicePrompt) = p.show { done ->
            val several = p.type == PromptDelegate.ChoicePrompt.Type.MULTIPLE
            val all = p.choices.filter { !it.separator }.flatMap { c ->
                val own = c.items
                if (own == null) listOf(Option(c.id, c.label, c.selected, !c.disabled))
                else listOf(Option(c.id, c.label, false, enabled = false, heading = true)) + own.map { Option(it.id, it.label, it.selected, !it.disabled && !c.disabled) }
            }
            Ask(p.title, p.message, choices = all, several = several) {
                done(if (it == null) p.dismiss() else if (several) p.confirm(it.toTypedArray()) else p.confirm(it[0]))
            }
        }

        override fun onColorPrompt(s: GeckoSession, p: PromptDelegate.ColorPrompt) = p.show { done ->
            Ask(p.title ?: app().getString(R.string.choose_colour), null, listOf(Triple(R.string.colour, p.defaultValue.orEmpty(), false))) {
                done(if (it != null && Regex("#[0-9a-fA-F]{6}").matches(it[0].trim())) p.confirm(it[0].trim()) else p.dismiss())
            }
        }

        override fun onDateTimePrompt(s: GeckoSession, p: PromptDelegate.DateTimePrompt): GeckoResult<PromptResponse> {
            val activity = browser.host?.activity
            val result = GeckoResult<PromptResponse>()
            val done = { text: String? -> if (!p.isComplete) result.complete(if (text != null) p.confirm(text) else p.dismiss()) }
            val now = p.defaultValue.orEmpty()
            return when {
                activity == null -> GeckoResult.fromValue(p.dismiss())
                p.type == PromptDelegate.DateTimePrompt.Type.DATE -> {
                    val day = runCatching { LocalDate.parse(now) }.getOrDefault(LocalDate.now())
                    DatePickerDialog(activity, { _, y, m, d -> done(LocalDate.of(y, m + 1, d).toString()) }, day.year, day.monthValue - 1, day.dayOfMonth).run {
                        setOnCancelListener { done(null) }
                        show()
                    }
                    result
                }
                p.type == PromptDelegate.DateTimePrompt.Type.TIME -> {
                    val time = runCatching { LocalTime.parse(now) }.getOrDefault(LocalTime.now())
                    TimePickerDialog(activity, { _, h, m -> done("%02d:%02d".format(Locale.ROOT, h, m)) }, time.hour, time.minute, DateFormat.is24HourFormat(activity)).run {
                        setOnCancelListener { done(null) }
                        show()
                    }
                    result
                }
                else -> {
                    val form = when (p.type) {
                        PromptDelegate.DateTimePrompt.Type.MONTH -> "2027-05"
                        PromptDelegate.DateTimePrompt.Type.WEEK -> "2027-W20"
                        else -> "2027-05-31T18:30"
                    }
                    p.show { finish ->
                        Ask(p.title, app().getString(R.string.written_as, form), listOf(Triple(R.string.answer, now, false))) { finish(if (it != null) p.confirm(it[0].trim()) else p.dismiss()) }
                    }
                }
            }
        }

        override fun onBeforeUnloadPrompt(s: GeckoSession, p: PromptDelegate.BeforeUnloadPrompt) = p.show { done ->
            Ask(app().getString(R.string.leave_page), app().getString(R.string.leave_page_text), yes = R.string.leave) { done(p.confirm(allow(it != null))) }
        }

        override fun onRepostConfirmPrompt(s: GeckoSession, p: PromptDelegate.RepostConfirmPrompt) = p.show { done ->
            Ask(null, app().getString(R.string.send_again)) { done(p.confirm(allow(it != null))) }
        }

        // Windows that open without a tap.
        override fun onPopupPrompt(s: GeckoSession, p: PromptDelegate.PopupPrompt): GeckoResult<PromptResponse> =
            GeckoResult.fromValue(p.confirm(allow(!Prefs.blockPopups)))

        override fun onFolderUploadPrompt(s: GeckoSession, p: PromptDelegate.FolderUploadPrompt): GeckoResult<PromptResponse> =
            GeckoResult.fromValue(p.confirm(AllowOrDeny.DENY))

        override fun onSharePrompt(s: GeckoSession, p: PromptDelegate.SharePrompt): GeckoResult<PromptResponse> {
            val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, listOfNotNull(p.text, p.uri).joinToString("\n"))
            browser.host?.activity?.startActivity(Intent.createChooser(send, p.title))
            return GeckoResult.fromValue(p.confirm(PromptDelegate.SharePrompt.Result.SUCCESS))
        }

        override fun onFilePrompt(s: GeckoSession, p: PromptDelegate.FilePrompt): GeckoResult<PromptResponse> {
            val host = browser.host ?: return GeckoResult.fromValue(p.dismiss())
            val types = p.mimeTypes.orEmpty().filter { it.contains('/') }
            val intent = Intent(Intent.ACTION_GET_CONTENT).addCategory(Intent.CATEGORY_OPENABLE).setType(types.singleOrNull() ?: "*/*")
            if (types.size > 1) intent.putExtra(Intent.EXTRA_MIME_TYPES, types.toTypedArray())
            if (p.type == PromptDelegate.FilePrompt.Type.MULTIPLE) intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
            val result = GeckoResult<PromptResponse>()
            host.pickFile(intent) { picked ->
                scope.launch {
                    val files = withContext(Dispatchers.IO) { picked.mapNotNull { copyOf(app(), it) } }
                    if (!p.isComplete) result.complete(if (files.isEmpty()) p.dismiss() else p.confirm(app(), files.toTypedArray()))
                }
            }
            return result
        }

        override fun onLoginSave(s: GeckoSession, p: PromptDelegate.AutocompleteRequest<Autocomplete.LoginSaveOption>): GeckoResult<PromptResponse> {
            val login = p.options.firstOrNull()
            if (login == null || !Prefs.saveLogins || s.settings.usePrivateMode) return GeckoResult.fromValue(p.dismiss())
            return p.show { done ->
                Ask(app().getString(R.string.save_login, hostOf(login.value.origin)), login.value.username, yes = R.string.save, no = R.string.not_now) {
                    done(if (it != null) p.confirm(login) else p.dismiss())
                }
            }
        }

        override fun onLoginSelect(s: GeckoSession, p: PromptDelegate.AutocompleteRequest<Autocomplete.LoginSelectOption>) = p.show { done ->
            val all = p.options.mapIndexed { n, o -> Option("$n", o.value.username.ifEmpty { app().getString(R.string.no_user_name) }, false, true) }
            Ask(app().getString(R.string.choose_login), null, choices = all) { done(if (it != null) p.confirm(p.options[it[0].toInt()]) else p.dismiss()) }
        }
    }

    private fun app(): Context = browser.app
    private fun allow(yes: Boolean) = if (yes) AllowOrDeny.ALLOW else AllowOrDeny.DENY

    /** The engine reads files by path, which other apps' ones don't have. */
    private fun copyOf(c: Context, uri: Uri): Uri? = runCatching {
        val name = c.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { if (it.moveToFirst()) it.getString(0) else null }?.substringAfterLast('/')?.takeIf { it.isNotBlank() && it != ".." } ?: "file"
        val folder = File(c.cacheDir, "uploads/${System.nanoTime()}").apply { mkdirs() }
        val file = File(folder, name)
        c.contentResolver.openInputStream(uri)!!.use { from -> file.outputStream().use { from.copyTo(it) } }
        Uri.fromFile(file)
    }.getOrNull()
}

@Composable
fun PromptDialog(prompts: Prompts) {
    val ask = prompts.open.firstOrNull() ?: return
    key(ask) {
        val values = remember { mutableStateListOf(*ask.fields.map { it.second }.toTypedArray()) }
        var on by remember { mutableStateOf(ask.choices.filter { it.on }.map { it.id }.toSet()) }
        fun end(answer: List<String>?) {
            if (prompts.open.remove(ask)) ask.done(answer)
        }
        AlertDialog(
            { end(null) },
            {
                if (ask.choices.isEmpty() || ask.several) TextButton({ end(if (ask.several) on.toList() else values.toList()) }) { Text(stringResource(ask.yes)) }
            },
            dismissButton = ask.no?.let { { TextButton({ end(null) }) { Text(stringResource(it)) } } },
            title = ask.title?.takeIf { it.isNotBlank() }?.let { { Text(it, fontSize = 18.sp) } },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    if (!ask.text.isNullOrBlank()) Text(ask.text)
                    ask.fields.forEachIndexed { n, (name, _, secret) -> Field(values[n], { values[n] = it }, name, secret) }
                    if (ask.choices.isNotEmpty()) {
                        LazyColumn(Modifier.heightIn(max = 420.dp)) {
                            items(ask.choices) { c ->
                                if (c.heading) {
                                    Text(c.name, Modifier.padding(vertical = 8.dp), muted, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                                } else {
                                    val choose = { if (ask.several) on = if (c.id in on) on - c.id else on + c.id else end(listOf(c.id)) }
                                    Row(
                                        Modifier.fillMaxWidth().clickable(c.enabled) { choose() }.padding(vertical = 2.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        if (ask.several) Checkbox(c.id in on, { choose() }, enabled = c.enabled) else RadioButton(c.id in on, { choose() }, enabled = c.enabled)
                                        Text(c.name, color = if (c.enabled) MaterialTheme.colorScheme.onSurface else muted)
                                    }
                                }
                            }
                        }
                    }
                }
            },
            containerColor = card,
        )
    }
}
