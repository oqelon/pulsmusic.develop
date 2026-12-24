package ru.pulse.mobile

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import com.google.firebase.FirebaseApp
import com.google.firebase.FirebaseOptions
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL

/**
 * Доставка уведомлений, когда Пульс закрыт или заморожен системой — через Firebase Cloud Messaging (то же общее
 * соединение сервисов Google, через которое приходят уведомления других приложений; своего значка в шторке не нужно).
 * Настройки Firebase не зашиты в программу — их отдаёт сервер Пульса при входе (/s/config → fcm), они хранятся в
 * Vault. Без сервисов Google (Huawei и др.) Firebase не работает — тогда уведомления показывает живое окно программы.
 *
 * Сервер присылает: msg { peer, name, av, id, env? } — env: зашифрованный конверт (открывается здесь ключом этого
 * телефона; не поместился — берём сообщение с сервера); friend { uid, name, av }.
 */
object Push {
    @Synchronized
    fun init(ctx: Context): Boolean {
        val f = Vault.get(ctx).optJSONObject("fcm") ?: return false
        if (f.optString("appId").isEmpty() || f.optString("apiKey").isEmpty()) return false
        return try {
            if (FirebaseApp.getApps(ctx).isEmpty()) {
                FirebaseApp.initializeApp(ctx.applicationContext, FirebaseOptions.Builder()
                    .setApplicationId(f.getString("appId")).setApiKey(f.getString("apiKey"))
                    .setProjectId(f.optString("projectId")).setGcmSenderId(f.optString("senderId")).build())
            }
            true
        } catch (e: Throwable) { android.util.Log.w("PulseNotify", "Firebase не запустился: $e"); false }
    }

    /** сообщить серверу адрес этого телефона в Firebase (после входа и когда Firebase его сменил) */
    fun register(ctx: Context) {
        if (!Vault.ready(ctx) || !init(ctx)) return
        try {
            FirebaseMessaging.getInstance().token.addOnSuccessListener { t -> if (!t.isNullOrEmpty()) Thread { send(ctx, t) }.start() }
                .addOnFailureListener { e -> android.util.Log.w("PulseNotify", "Firebase не дал адрес: $e") }
        } catch (e: Throwable) { android.util.Log.w("PulseNotify", "Firebase: $e") }
    }
    /** 24.12 адрес не сохранился на сервере (не было сети при запуске) или давно не подтверждался — повторяем при возврате в Пульс */
    fun ensure(ctx: Context) {
        val o = Vault.get(ctx)
        if (o.optString("fcmToken").isEmpty() || System.currentTimeMillis() - o.optLong("fcmAt", 0L) > 6 * 3600_000L) register(ctx)
    }
    fun send(ctx: Context, token: String) {
        if (!Vault.ready(ctx)) return
        val old = Vault.get(ctx).optString("fcmToken")
        try { Chat.call(ctx, "push/fcm", JSONObject().put("token", token)); Vault.update(ctx) { it.put("fcmToken", token).put("fcmAt", System.currentTimeMillis()) } }
        catch (e: Throwable) { android.util.Log.w("PulseNotify", "адрес Firebase не сохранился на сервере: $e") }
        if (old.isNotEmpty() && old != token) try { Chat.call(ctx, "push/fcm-del", JSONObject().put("token", old)) } catch (_: Throwable) {}
    }
    /** вышли из аккаунта — сервер больше не шлёт уведомления на этот телефон */
    fun unregister(ctx: Context) {
        val t = Vault.get(ctx).optString("fcmToken")
        if (t.isNotEmpty()) try { Chat.call(ctx, "push/fcm-del", JSONObject().put("token", t), 6000) } catch (_: Throwable) {}
        try { if (init(ctx)) FirebaseMessaging.getInstance().deleteToken() } catch (_: Throwable) {}
    }

    /** событие от сервера (Firebase или окно программы) → уведомление */
    fun handle(ctx: Context, d: Map<String, String>) {
        // 21.12 «Слушать здесь» на другом устройстве: пауза на этом телефоне (окно в фоне может стоять — команда приходит сюда)
        if (d["t"] == "cmd") { if (d["a"] == "pause" && d["dev"].orEmpty().isNotEmpty() && d["dev"] == Vault.get(ctx).optString("devId")) PlaybackService.remotePause(); return }
        if (!Vault.ready(ctx)) return
        when (d["t"]) {
            "msg" -> {
                val peer = d["peer"] ?: return; val id = d["id"]?.toLongOrNull() ?: return
                var body: JSONObject? = null
                val env = d["env"]
                if (!env.isNullOrEmpty()) body = try { Chat.open(ctx, peer, JSONObject(env)) } catch (_: Throwable) { null }
                if (body == null) body = Chat.fetchMsg(ctx, peer, id)?.second
                show(ctx, peer, d["name"] ?: "", d["av"] ?: "", id, body)
            }
            "friend" -> Notifier.friend(ctx, JSONObject().put("uid", d["uid"]).put("name", d["name"]).put("avatar", d["av"] ?: ""))
        }
    }

    /** сообщение: обычное, Искра (приглашение) или реакция — каждое своим уведомлением */
    fun show(ctx: Context, peer: String, name: String, av: String, id: Long, body: JSONObject?) {
        if (body != null && body.has("r")) return   // реакции в шторку не шлём — только в приложении
        val inv = body?.optJSONObject("invite")
        if (inv != null) { Notifier.spark(ctx, JSONObject().put("uid", peer).put("name", name).put("avatar", av).put("room", inv.optString("room")).put("id", id)); return }
        Notifier.message(ctx, JSONObject().put("uid", peer).put("name", name).put("avatar", av).put("id", id).put("text", Chat.preview(body)).put("ts", System.currentTimeMillis()))
    }
}

class PulseFcmService : FirebaseMessagingService() {
    override fun onCreate() { Push.init(applicationContext); super.onCreate() }
    override fun onMessageReceived(m: RemoteMessage) {
        try { Push.handle(applicationContext, m.data) } catch (e: Throwable) { android.util.Log.w("PulseNotify", "уведомление не показалось: $e") }
    }
    override fun onNewToken(token: String) { Push.send(applicationContext, token) }
}

/**
 * Тихая проверка обновлений дважды в день — даже когда Пульс закрыт: читаем ленту latest.json (та же, что у
 * программы) и, если вышла версия новее установленной, показываем «Вышел Пульс X». Ставит обновление сама
 * программа (с проверкой подписи) — по нажатию на уведомление.
 */
class UpdateJob : JobService() {
    companion object {
        private const val ID = 7301
        private val FEEDS = listOf(
            "https://raw.githubusercontent.com/oqelon/pulsmusic.develop/main/updates/latest.json",
            "https://cdn.jsdelivr.net/gh/oqelon/pulsmusic.develop@main/updates/latest.json")
        fun schedule(ctx: Context) {
            try {
                val js = ctx.getSystemService(JobScheduler::class.java) ?: return
                if (js.getPendingJob(ID) != null) return
                js.schedule(JobInfo.Builder(ID, ComponentName(ctx, UpdateJob::class.java))
                    .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                    .setPeriodic(12 * 3600_000L)
                    .setPersisted(true)
                    .build())
            } catch (e: Throwable) { android.util.Log.w("PulseNotify", "проверка обновлений не запланировалась: $e") }
        }
        private fun newer(a: String, b: String): Boolean {
            val x = a.split('.').map { it.toIntOrNull() ?: 0 }; val y = b.split('.').map { it.toIntOrNull() ?: 0 }
            for (i in 0 until maxOf(x.size, y.size)) { val p = x.getOrElse(i) { 0 }; val q = y.getOrElse(i) { 0 }; if (p != q) return p > q }
            return false
        }
        fun check(ctx: Context) {
            var cur = try { ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName ?: "" } catch (_: Throwable) { "" }
            // 22.12 интерфейс мог обновиться «по воздуху» (ota.rs) — тогда версия новее, чем у APK
            try {
                val v = JSONObject(java.io.File(ctx.dataDir, "ota/state.json").readText()).optJSONObject("cur")?.optString("version") ?: ""
                if (v.isNotEmpty() && newer(v, cur)) cur = v
            } catch (_: Throwable) {}
            for (u in FEEDS) try {
                val c = URL(u).openConnection() as HttpURLConnection
                c.connectTimeout = 10000; c.readTimeout = 15000
                val m = JSONObject(c.inputStream.bufferedReader().use { it.readText() }); c.disconnect()
                val v = m.optString("version")
                if (m.optString("engine") == "tauri" && v.isNotEmpty() && newer(v, cur)) {
                    val note = m.optJSONArray("notes")?.optString(0) ?: ""
                    Notifier.update(ctx, "avail", v, note)
                }
                return
            } catch (e: Throwable) { android.util.Log.w("PulseNotify", "лента обновлений: $e") }
        }
    }
    override fun onStartJob(p: JobParameters): Boolean {
        Thread { try { check(applicationContext) } finally { jobFinished(p, false) } }.start()
        return true
    }
    override fun onStopJob(p: JobParameters) = true
}
