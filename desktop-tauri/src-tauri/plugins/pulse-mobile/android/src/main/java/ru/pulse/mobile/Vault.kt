package ru.pulse.mobile

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Что нужно уведомлениям, когда окно «Пульса» не работает (свёрнуто, выгружено, телефон перезагрузили):
 * адрес сервера, ключ сеанса аккаунта «Пульса», номер этого устройства и закрытый ключ переписки (JWK), настройки
 * Firebase. Всё это интерфейс передаёт сам при входе (команда pushCfg).
 *
 * Хранится зашифрованным: ключ AES лежит в защищённом хранилище Android (Android Keystore) и не покидает его,
 * в настройках программы — только шифр. Другие приложения папку программы не видят.
 */
object Vault {
    private const val ALIAS = "pulse.notify.v1"
    private const val PREFS = "pulse.notify"
    @Volatile private var cache: JSONObject? = null

    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val g = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        g.init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build())
        return g.generateKey()
    }

    @Synchronized
    fun get(ctx: Context): JSONObject {
        cache?.let { return it }
        val raw = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString("cfg", null)
        val o = try {
            if (raw == null) JSONObject() else {
                val b = Base64.decode(raw, Base64.NO_WRAP)
                val c = Cipher.getInstance("AES/GCM/NoPadding")
                c.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, b.copyOfRange(0, 12)))
                JSONObject(String(c.doFinal(b.copyOfRange(12, b.size)), Charsets.UTF_8))
            }
        } catch (e: Throwable) { android.util.Log.w("PulseNotify", "хранилище не прочиталось: $e"); JSONObject() }
        cache = o
        return o
    }

    @Synchronized
    fun put(ctx: Context, o: JSONObject) {
        cache = o
        val sp = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (o.length() == 0) { sp.edit().remove("cfg").apply(); return }
        try {
            val c = Cipher.getInstance("AES/GCM/NoPadding")
            c.init(Cipher.ENCRYPT_MODE, key())
            val ct = c.doFinal(o.toString().toByteArray(Charsets.UTF_8))
            sp.edit().putString("cfg", Base64.encodeToString(c.iv + ct, Base64.NO_WRAP)).apply()
        } catch (e: Throwable) { android.util.Log.w("PulseNotify", "хранилище не записалось: $e") }
    }

    fun update(ctx: Context, f: (JSONObject) -> Unit) { val o = JSONObject(get(ctx).toString()); f(o); put(ctx, o) }

    /** вошли в аккаунт «Пульса» и уведомления не выключены в настройках */
    fun ready(ctx: Context): Boolean { val o = get(ctx); return o.optString("session").isNotEmpty() && o.optString("key").isNotEmpty() && o.optBoolean("on", true) }
}
