package io.github.namasteindia.prismrelay

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Log
import java.io.File
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONArray
import org.json.JSONObject
import org.mozilla.geckoview.Autocomplete.LoginEntry

/** Saved sign-ins. Encrypted with a key that never leaves this phone's key store, so a copy of the file is worth nothing. */
class Logins(c: Context) {
    private val file = File(c.noBackupFilesDir, "logins")
    private var list: List<LoginEntry> = read()

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(KEY, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(
                KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256).build(),
            )
            generateKey()
        }
    }

    private fun read(): List<LoginEntry> = try {
        if (!file.exists()) {
            emptyList()
        } else {
            val all = file.readBytes()
            val cipher = Cipher.getInstance(CIPHER)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, all, 0, NONCE))
            val json = JSONArray(String(cipher.doFinal(all, NONCE, all.size - NONCE)))
            List(json.length()) { n ->
                val o = json.getJSONObject(n)
                fun text(name: String) = if (o.has(name)) o.getString(name) else null
                LoginEntry.Builder().guid(text("guid")).origin(o.getString("origin")).formActionOrigin(text("form")).httpRealm(text("realm"))
                    .username(o.getString("user")).password(o.getString("password")).build()
            }
        }
    } catch (e: Exception) {
        // Such as after the key store was reset.
        Log.w("PrismRelay", "the saved sign-ins can't be read: ${e.javaClass.simpleName}")
        emptyList()
    }

    private fun write() {
        val json = JSONArray(
            list.map {
                JSONObject().put("guid", it.guid).put("origin", it.origin).put("form", it.formActionOrigin).put("realm", it.httpRealm)
                    .put("user", it.username).put("password", it.password)
            },
        )
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val new = File(file.path + ".new")
        new.writeBytes(cipher.iv + cipher.doFinal(json.toString().toByteArray()))
        new.renameTo(file)
    }

    @Synchronized
    fun all(): List<LoginEntry> = list

    /** Those of a site: "example.org" also has the ones of "accounts.example.org". */
    @Synchronized
    fun of(domain: String): List<LoginEntry> = list.filter { hostOf(it.origin).let { h -> h == domain.removePrefix("www.") || h.endsWith(".$domain") } }

    @Synchronized
    fun save(e: LoginEntry) {
        val new = if (e.guid != null) e else LoginEntry.Builder().guid(UUID.randomUUID().toString()).origin(e.origin)
            .formActionOrigin(e.formActionOrigin).httpRealm(e.httpRealm).username(e.username).password(e.password).build()
        fun same(a: LoginEntry) = a.origin == new.origin && a.formActionOrigin == new.formActionOrigin &&
            a.httpRealm == new.httpRealm && a.username == new.username
        list = list.filter { it.guid != new.guid && !same(it) } + new
        write()
    }

    @Synchronized
    fun remove(e: LoginEntry) {
        list = list.filter { it.guid != e.guid }
        write()
    }

    private companion object {
        const val KEY = "logins"
        const val CIPHER = "AES/GCM/NoPadding"
        const val NONCE = 12
    }
}
