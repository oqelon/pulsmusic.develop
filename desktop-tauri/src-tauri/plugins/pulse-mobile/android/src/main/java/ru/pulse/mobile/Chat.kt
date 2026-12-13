package ru.pulse.mobile

import android.content.Context
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.math.BigInteger
import java.net.HttpURLConnection
import java.net.URL
import java.security.AlgorithmParameters
import java.security.KeyFactory
import java.security.SecureRandom
import java.security.interfaces.ECPrivateKey
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.security.spec.ECParameterSpec
import java.security.spec.ECPoint
import java.security.spec.ECPrivateKeySpec
import java.security.spec.ECPublicKeySpec
import javax.crypto.Cipher
import javax.crypto.KeyAgreement
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * Переписка «Пульса» без окна программы: запросы к серверу и сквозное шифрование — то же, что делает интерфейс
 * (src/services/social.js): у каждого устройства пара ключей ECDH P-256; ключ пары устройств — ECDH → HKDF-SHA256
 * (соль «pulse-chat-v1», info «wrap») → AES-GCM 256; сообщение шифруется случайным ключом AES-GCM, а он — отдельно
 * для каждого устройства собеседника и своих устройств. Сервер видит только шифр.
 * Здесь: открыть пришедшее сообщение (показать текст в уведомлении) и зашифровать ответ из шторки.
 */
object Chat {
    private val rnd = SecureRandom()
    private val params: ECParameterSpec by lazy {
        AlgorithmParameters.getInstance("EC").apply { init(ECGenParameterSpec("secp256r1")) }.getParameterSpec(ECParameterSpec::class.java)
    }
    private val devCache = HashMap<String, Pair<Long, JSONArray>>()   // uid → (когда, устройства)
    private val pairCache = HashMap<String, ByteArray>()              // x+y чужого ключа → ключ пары

    private fun b64(b: ByteArray) = Base64.encodeToString(b, Base64.NO_WRAP)
    private fun unb64(s: String) = Base64.decode(s, Base64.DEFAULT)
    private fun unb64u(s: String) = Base64.decode(s, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
    private fun big(s: String) = BigInteger(1, unb64u(s))

    // ---------- сервер ----------
    class ApiError(val status: Int, msg: String) : Exception(msg)

    fun call(ctx: Context, path: String, body: JSONObject? = null, timeout: Int = 15000): JSONObject {
        val cfg = Vault.get(ctx)
        val base = cfg.optString("url").ifEmpty { "https://pulse-online.pulsmusic.workers.dev" }
        val c = URL("$base/s/$path").openConnection() as HttpURLConnection
        try {
            c.connectTimeout = timeout; c.readTimeout = timeout
            c.setRequestProperty("content-type", "application/json")
            val s = cfg.optString("session"); if (s.isNotEmpty()) c.setRequestProperty("authorization", "Bearer $s")
            if (body != null) { c.requestMethod = "POST"; c.doOutput = true; c.outputStream.use { it.write(body.toString().toByteArray(Charsets.UTF_8)) } }
            val code = c.responseCode
            val txt = (if (code < 400) c.inputStream else c.errorStream)?.bufferedReader(Charsets.UTF_8)?.use { it.readText() } ?: ""
            val o = try { JSONObject(txt) } catch (_: Throwable) { JSONObject().put("ok", false).put("error", "сервер ответил $code") }
            if (!o.optBoolean("ok", false)) throw ApiError(code, o.optString("error", "ошибка $code"))
            return o
        } finally { c.disconnect() }
    }

    private fun devs(ctx: Context, uid: String, fresh: Boolean = false): JSONArray {
        synchronized(devCache) { devCache[uid]?.let { if (!fresh && System.currentTimeMillis() - it.first < 10 * 60_000) return it.second } }
        val d = call(ctx, "keys?uid=$uid").optJSONArray("devs") ?: JSONArray()
        synchronized(devCache) { devCache[uid] = System.currentTimeMillis() to d }
        return d
    }

    // ---------- ключи ----------
    private fun myPriv(ctx: Context): ECPrivateKey {
        val jwk = JSONObject(Vault.get(ctx).optString("key"))
        return KeyFactory.getInstance("EC").generatePrivate(ECPrivateKeySpec(big(jwk.getString("d")), params)) as ECPrivateKey
    }
    private fun pubOf(jwk: JSONObject): ECPublicKey =
        KeyFactory.getInstance("EC").generatePublic(ECPublicKeySpec(ECPoint(big(jwk.getString("x")), big(jwk.getString("y"))), params)) as ECPublicKey

    private fun hmac(key: ByteArray, data: ByteArray): ByteArray = Mac.getInstance("HmacSHA256").run { init(SecretKeySpec(key, "HmacSHA256")); doFinal(data) }

    /** ключ пары «моё устройство — чужое»: ECDH (32 байта) → HKDF-SHA256 (соль «pulse-chat-v1», info «wrap», 32 байта) */
    private fun pairKey(ctx: Context, pub: JSONObject): ByteArray {
        val k = pub.getString("x") + pub.getString("y")
        synchronized(pairCache) { pairCache[k]?.let { return it } }
        val ka = KeyAgreement.getInstance("ECDH"); ka.init(myPriv(ctx)); ka.doPhase(pubOf(pub), true)
        val bits = ka.generateSecret()
        val prk = hmac("pulse-chat-v1".toByteArray(), bits)
        val okm = hmac(prk, "wrap".toByteArray() + byteArrayOf(1))
        synchronized(pairCache) { pairCache[k] = okm }
        return okm
    }

    private fun gcm(mode: Int, key: ByteArray, iv: ByteArray, data: ByteArray): ByteArray =
        Cipher.getInstance("AES/GCM/NoPadding").run { init(mode, SecretKeySpec(key, "AES"), GCMParameterSpec(128, iv)); doFinal(data) }

    /** открыть конверт сообщения от from → содержимое ({ text } | { share } | { invite } | { r }) или null */
    fun open(ctx: Context, from: String, env: JSONObject): JSONObject? = try {
        val dev = Vault.get(ctx).optString("devId")
        val w = env.optJSONObject("keys")?.optJSONObject(dev) ?: throw IllegalStateException("не для этого устройства")
        var d = findDev(devs(ctx, from), env.optString("dev"))
        if (d == null) d = findDev(devs(ctx, from, true), env.optString("dev"))
        if (d == null) throw IllegalStateException("нет ключа отправителя")
        val mk = gcm(Cipher.DECRYPT_MODE, pairKey(ctx, d.getJSONObject("pub")), unb64(w.getString("iv")), unb64(w.getString("k")))
        JSONObject(String(gcm(Cipher.DECRYPT_MODE, mk, unb64(env.getString("iv")), unb64(env.getString("ct"))), Charsets.UTF_8))
    } catch (e: Throwable) { android.util.Log.w("PulseNotify", "сообщение не открылось: $e"); null }

    private fun findDev(a: JSONArray, id: String): JSONObject? { for (i in 0 until a.length()) { val x = a.optJSONObject(i); if (x != null && x.optString("id") == id) return x }; return null }

    /** зашифровать для собеседника и своих устройств — как seal() в интерфейсе */
    fun seal(ctx: Context, peer: String, payload: JSONObject): JSONObject {
        val cfg = Vault.get(ctx)
        val all = ArrayList<JSONObject>()
        val theirs = devs(ctx, peer, true); val mine = devs(ctx, cfg.optString("uid"))
        for (a in listOf(theirs, mine)) for (i in 0 until a.length()) a.optJSONObject(i)?.let { all.add(it) }
        val mk = ByteArray(32).also { rnd.nextBytes(it) }; val iv = ByteArray(12).also { rnd.nextBytes(it) }
        val ct = gcm(Cipher.ENCRYPT_MODE, mk, iv, payload.toString().toByteArray(Charsets.UTF_8))
        val keys = JSONObject()
        for (d in all) {
            val id = d.optString("id"); if (id.isEmpty() || keys.has(id)) continue
            val wiv = ByteArray(12).also { rnd.nextBytes(it) }
            keys.put(id, JSONObject().put("iv", b64(wiv)).put("k", b64(gcm(Cipher.ENCRYPT_MODE, pairKey(ctx, d.getJSONObject("pub")), wiv, mk))))
        }
        return JSONObject().put("v", 1).put("dev", cfg.optString("devId")).put("iv", b64(iv)).put("ct", b64(ct)).put("keys", keys)
    }

    /** проверка шифрования на этом телефоне (сборочная проверка на эмуляторе): контрольное сообщение, зашифрованное
     *  в WebCrypto тем же способом, что в интерфейсе, — открывается здесь тем же кодом, что сообщения друзей */
    fun selfTest(): String = try {
        val v = JSONObject(SELF_TEST)
        val priv = KeyFactory.getInstance("EC").generatePrivate(ECPrivateKeySpec(big(v.getString("d")), params)) as ECPrivateKey
        val ka = KeyAgreement.getInstance("ECDH"); ka.init(priv); ka.doPhase(pubOf(JSONObject().put("x", v.getString("x")).put("y", v.getString("y"))), true)
        val okm = hmac(hmac("pulse-chat-v1".toByteArray(), ka.generateSecret()), "wrap".toByteArray() + byteArrayOf(1))
        val env = v.getJSONObject("env"); val w = env.getJSONObject("keys").getJSONObject("devB")
        val mk = gcm(Cipher.DECRYPT_MODE, okm, unb64(w.getString("iv")), unb64(w.getString("k")))
        JSONObject(String(gcm(Cipher.DECRYPT_MODE, mk, unb64(env.getString("iv")), unb64(env.getString("ct"))), Charsets.UTF_8)).optString("text")
    } catch (e: Throwable) { "ОШИБКА $e" }
    private const val SELF_TEST = """{"d":"wmwHoQ9_fXghO2bZ4z9677_3SUD82_tOUU2QLAe7dzw","x":"22CXuP0uK3m_r6plZ04kStUy1uvhHwz7qaArb7mcU1g","y":"ZWjQPknS4-H8d_YCE6iu2Mplb7kbj-YfSSwsesjXKRo","env":{"v":1,"dev":"devA","iv":"YDf8IJLKV0Pm6mQb","ct":"Q1nwwn0s7inL7RkrwiweNZsKZVZ9/qmmgI5R5Xuf3aJ+1TL8rCeLwnOoTqPQ8fWccFsP8JgvRLUq/zw=","keys":{"devB":{"iv":"lQk5ekikU6KYHGds","k":"LDRFthrDz4UD+Y1Ti9jd1lE5snjn6afhKOTlMGxFhfVlyCNvsr6DF4T9JPpX2Egv"}}}}"""

    /** текст для уведомления по содержимому сообщения */
    fun preview(b: JSONObject?): String {
        if (b == null) return "Новое сообщение"
        val sh = b.optJSONObject("share")
        val text = b.optString("text").trim()
        if (sh != null) {
            val t = sh.optJSONObject("t")
            val what = when (sh.optString("kind")) {
                "track" -> "Трек: " + listOf(t?.optString("title") ?: sh.optString("title"), t?.optString("artist") ?: sh.optString("artist")).filter { !it.isNullOrBlank() }.joinToString(" — ")
                "album" -> "Альбом: " + sh.optString("title", "")
                "playlist" -> "Плейлист: " + sh.optString("title", "")
                else -> "Поделился музыкой"
            }
            return if (text.isNotEmpty()) "$text\n$what" else what
        }
        if (b.has("invite")) return "Зовёт слушать вместе в «Искре»"
        if (b.has("r")) return "Реакция " + b.optString("r")
        return text.ifEmpty { "Новое сообщение" }
    }

    /** найти сообщение по номеру и открыть (когда конверт не поместился в уведомление Firebase) */
    fun fetchMsg(ctx: Context, peer: String, id: Long): Pair<JSONObject, JSONObject?>? = try {
        val list = call(ctx, "chat/$peer?after=${id - 1}").optJSONArray("list") ?: JSONArray()
        var m: JSONObject? = null
        for (i in 0 until list.length()) { val x = list.optJSONObject(i); if (x != null && x.optLong("id") == id) m = x }
        m?.let { it to open(ctx, it.optString("from"), it.getJSONObject("env")) }
    } catch (e: Throwable) { android.util.Log.w("PulseNotify", "сообщение не загрузилось: $e"); null }

    fun send(ctx: Context, peer: String, text: String): JSONObject = call(ctx, "chat/$peer/send", JSONObject().put("env", seal(ctx, peer, JSONObject().put("text", text.take(2000)))))
    fun read(ctx: Context, peer: String, seq: Long) { try { call(ctx, "chat/$peer/read", JSONObject().put("seq", seq)) } catch (_: Throwable) {} }
    fun friend(ctx: Context, uid: String, act: String) = call(ctx, "friend", JSONObject().put("uid", uid).put("act", act))
}
