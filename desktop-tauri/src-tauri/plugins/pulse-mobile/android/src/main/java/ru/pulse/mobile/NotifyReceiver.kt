package ru.pulse.mobile

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.RemoteInput
import org.json.JSONObject

/**
 * Кнопки уведомлений, которые работают без открытия «Пульса»: «Ответить» (текст шифруется на телефоне и уходит
 * на сервер, как из чата), «Прочитано», «Принять» заявку, «Позже». Окно программы, если оно живо, узнаёт о
 * новом само — сервер присылает его же событие в живое соединение.
 */
class NotifyReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        val act = intent.action?.substringAfterLast('.') ?: return
        val d = try { JSONObject(intent.getStringExtra("d") ?: "{}") } catch (_: Throwable) { JSONObject() }
        val app = ctx.applicationContext
        val pr = goAsync()
        Thread {
            try {
                val uid = d.optString("uid")
                when (act) {
                    "reply" -> {
                        val text = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(Notifier.KEY_REPLY)?.toString()?.trim().orEmpty()
                        if (uid.isNotEmpty() && text.isNotEmpty()) {
                            try {
                                val r = Chat.send(app, uid, text)
                                val id = r.optJSONObject("msg")?.optLong("id") ?: 0L
                                Chat.read(app, uid, maxOf(id, d.optLong("id")))
                                Notifier.message(app, JSONObject().put("uid", uid).put("name", d.optString("name")).put("avatar", d.optString("avatar")).put("id", id).put("text", text), mine = true)
                                PulsePlugin.instance?.js("window.__pulseNotified&&window.__pulseNotified({t:'sent',uid:${JSONObject.quote(uid)}})")
                            } catch (e: Throwable) {
                                android.util.Log.w("PulseNotify", "ответ не отправился: $e")
                                Notifier.message(app, JSONObject().put("uid", uid).put("name", d.optString("name")).put("avatar", d.optString("avatar")).put("id", 0).put("text", "Не отправилось: $text"), mine = true)
                            }
                        }
                    }
                    "read" -> { if (uid.isNotEmpty()) { Chat.read(app, uid, d.optLong("id")); Notifier.clearChat(app, uid) } }
                    "accept" -> {
                        if (uid.isNotEmpty()) try { Chat.friend(app, uid, "accept"); Notifier.cancel(app, Notifier.idFor("friend:$uid")) }
                        catch (e: Throwable) { android.util.Log.w("PulseNotify", "заявка не принялась: $e") }
                    }
                    "dismiss" -> { val nid = d.optInt("nid", 0); if (nid != 0) Notifier.cancel(app, nid) }
                }
            } finally { pr.finish() }
        }.start()
    }
}
