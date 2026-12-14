package ru.pulse.mobile

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.Rect
import android.graphics.RectF
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import androidx.core.app.RemoteInput
import androidx.core.graphics.drawable.IconCompat
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/**
 * Уведомления «Пульса» (кроме плеера в шторке — он в PlaybackService):
 *  • сообщение — аватарка, имя, текст; сообщения одного человека — одна карточка (последние 6), кнопки «Ответить»
 *    (прямо из шторки) и «Прочитано», нажатие открывает чат;
 *  • заявка в друзья — «Принять» / «Позже»; зов в «Искру» — «Присоединиться»;
 *  • обновление — «Вышел «Пульс» X» («Обновить» / «Позже»), скачивание с полоской, «Готов — установить».
 * Показываются, только когда «Пульс» не на экране: открытая программа сообщает о новом сама (остров).
 * Одно и то же сообщение может прийти двумя путями (из окна и через Firebase) — показывается один раз.
 */
object Notifier {
    const val CH_MSG = "pulse.msg"
    const val CH_SOCIAL = "pulse.social"
    const val CH_UPD = "pulse.upd"
    const val CH_UPDP = "pulse.updp"
    private const val ID_UPD = 0x7000
    const val EXTRA_OPEN = "pulse_open"
    const val KEY_REPLY = "pulse_reply"

    /** окно «Пульса» сейчас на экране (PulsePlugin следит за жизненным циклом) */
    @Volatile var foreground = false

    private fun nm(ctx: Context) = NotificationManagerCompat.from(ctx)
    private fun sp(ctx: Context) = ctx.getSharedPreferences("pulse.notify.state", Context.MODE_PRIVATE)
    fun idFor(key: String) = 0x10000 + (key.hashCode() and 0x3fffffff) % 0x3fff0000

    fun channels(ctx: Context) {
        if (Build.VERSION.SDK_INT < 26) return
        val m = ctx.getSystemService(NotificationManager::class.java)
        fun ch(id: String, name: String, imp: Int, desc: String) {
            if (m.getNotificationChannel(id) != null) return
            m.createNotificationChannel(NotificationChannel(id, name, imp).apply { description = desc; setShowBadge(id != CH_UPDP) })
        }
        ch(CH_MSG, "Сообщения", NotificationManager.IMPORTANCE_HIGH, "Новые сообщения от друзей")
        ch(CH_SOCIAL, "Друзья и «Искра»", NotificationManager.IMPORTANCE_HIGH, "Заявки в друзья и приглашения слушать вместе")
        ch(CH_UPD, "Обновления", NotificationManager.IMPORTANCE_DEFAULT, "Новая версия «Пульса»")
        ch(CH_UPDP, "Скачивание обновления", NotificationManager.IMPORTANCE_LOW, "Как идёт скачивание новой версии")
    }

    private fun allowed(ctx: Context): Boolean = nm(ctx).areNotificationsEnabled()

    /** открыть «Пульс» и передать интерфейсу, куда перейти */
    fun openIntent(ctx: Context, req: Int, what: JSONObject): PendingIntent {
        val i = (ctx.packageManager.getLaunchIntentForPackage(ctx.packageName) ?: Intent()).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            putExtra(EXTRA_OPEN, what.toString())
        }
        return PendingIntent.getActivity(ctx, req, i, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    }
    private fun action(ctx: Context, req: Int, act: String, data: JSONObject, mutable: Boolean = false): PendingIntent {
        val i = Intent(ctx, NotifyReceiver::class.java).setAction("ru.pulse.notify.$act").putExtra("d", data.toString())
        val fl = PendingIntent.FLAG_UPDATE_CURRENT or (if (mutable && Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else PendingIntent.FLAG_IMMUTABLE)
        return PendingIntent.getBroadcast(ctx, req, i, fl)
    }

    // ---------- аватарки ----------
    /** круглая аватарка: фото из профиля (в кэше на сутки) или первая буква имени на сером круге — как в приложении */
    /** аватарка для уведомления: фото человека (или фигуры PRO) и маленький значок «Пульса» в правом нижнем углу */
    fun avatar(ctx: Context, uid: String, name: String, url: String): Bitmap = withBadge(ctx, avatarRaw(ctx, uid, name, url))
    private var appIcon: Bitmap? = null
    private fun withBadge(ctx: Context, src: Bitmap): Bitmap {
        val s = 192; val out = Bitmap.createBitmap(s, s, Bitmap.Config.ARGB_8888); val c = Canvas(out)
        val p = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        c.drawBitmap(src, Rect(0, 0, src.width, src.height), Rect(0, 0, s, s), p)
        val icon = appIcon ?: try {
            val d = ctx.packageManager.getApplicationIcon(ctx.packageName)
            Bitmap.createBitmap(96, 96, Bitmap.Config.ARGB_8888).also { b -> val cc = Canvas(b); d.setBounds(0, 0, 96, 96); d.draw(cc) }
        } catch (_: Throwable) { null }
        appIcon = icon
        if (icon != null) {
            val bs = 76f; val x = s - bs; val y = s - bs; val gap = 7f
            // прозрачное кольцо вокруг значка — сквозь него видно фон уведомления (светлый или тёмный)
            val clear = Paint(Paint.ANTI_ALIAS_FLAG).apply { xfermode = PorterDuffXfermode(PorterDuff.Mode.CLEAR) }
            c.drawOval(RectF(x - gap, y - gap, s + gap, s + gap), clear)
            val sv = c.saveLayer(RectF(x, y, s.toFloat(), s.toFloat()), null)
            c.drawOval(RectF(x, y, s.toFloat(), s.toFloat()), p)
            p.xfermode = PorterDuffXfermode(PorterDuff.Mode.SRC_IN)
            c.drawBitmap(icon, Rect(0, 0, icon.width, icon.height), RectF(x, y, s.toFloat(), s.toFloat()), p)
            p.xfermode = null
            c.restoreToCount(sv)
        }
        return out
    }
    private fun avatarRaw(ctx: Context, uid: String, name: String, url: String): Bitmap {
        val dir = File(ctx.cacheDir, "avatars").apply { mkdirs() }
        val f = File(dir, uid.replace(Regex("[^\\w-]"), "_") + ".png")
        if (url.startsWith("https://")) {
            try {
                if (!f.isFile || System.currentTimeMillis() - f.lastModified() > 86_400_000L) {
                    val c = URL(url).openConnection() as HttpURLConnection
                    c.connectTimeout = 4000; c.readTimeout = 5000
                    val src = c.inputStream.use { BitmapFactory.decodeStream(it) }; c.disconnect()
                    if (src != null) f.outputStream().use { circle(src).compress(Bitmap.CompressFormat.PNG, 100, it) }
                }
                if (f.isFile) BitmapFactory.decodeFile(f.path)?.let { return it }
            } catch (e: Throwable) { android.util.Log.w("PulseNotify", "аватарка не загрузилась: $e") }
        }
        return letter(uid)
    }
    private fun circle(src: Bitmap): Bitmap {
        val s = 192; val out = Bitmap.createBitmap(s, s, Bitmap.Config.ARGB_8888); val c = Canvas(out)
        val p = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        c.drawOval(RectF(0f, 0f, s.toFloat(), s.toFloat()), p)
        p.xfermode = PorterDuffXfermode(PorterDuff.Mode.SRC_IN)
        val m = minOf(src.width, src.height); val l = (src.width - m) / 2; val t = (src.height - m) / 2
        c.drawBitmap(src, Rect(l, t, l + m, t + m), Rect(0, 0, s, s), p)
        return out
    }
    /** аватарка без фото — фигуры логотипа PRO, как в приложении (ui/shapes.jsx: ShapeAva, seed «ava:<uid>») */
    private fun letter(uid: String): Bitmap {
        val s = 192; val out = Bitmap.createBitmap(s, s, Bitmap.Config.ARGB_8888); val c = Canvas(out)
        val p = Paint(Paint.ANTI_ALIAS_FLAG); p.color = Color.rgb(38, 38, 38)
        c.drawOval(RectF(0f, 0f, s.toFloat(), s.toFloat()), p)
        // viewBox -8 -8 116 116 → холст s×s
        val sc = s / 116f
        c.save(); c.clipPath(android.graphics.Path().apply { addOval(RectF(0f, 0f, s.toFloat(), s.toFloat()), android.graphics.Path.Direction.CW) })
        c.scale(sc, sc); c.translate(8f, 8f)
        val g = 100f * 0.06f; val k = (100f - g) / 2f
        for (part in Glyph.parts("ava:$uid")) {
            if (part.kind == 0) continue
            val cx = (part.i % 2) * (k + g); val cy = (part.i / 2) * (k + g)
            val path = if (part.kind == 2) Glyph.leaf(cx, cy, k) else Glyph.quarter(cx, cy, k)
            val m = android.graphics.Matrix(); m.setRotate(part.r.toFloat(), cx + k / 2, cy + k / 2); path.transform(m)
            p.color = if (part.tone == 1) Color.argb(128, 142, 142, 147) else Color.rgb(51, 51, 51)
            c.drawPath(path, p)
        }
        c.restore()
        return out
    }

    // ---------- сообщения ----------
    /** уже показанные сообщения (номера) — чтобы одно сообщение не пришло дважды */
    @Synchronized
    private fun seen(ctx: Context, key: String): Boolean {
        val a = JSONArray(sp(ctx).getString("seen", "[]"))
        for (i in 0 until a.length()) if (a.optString(i) == key) return true
        val n = JSONArray(); val from = maxOf(0, a.length() - 199)
        for (i in from until a.length()) n.put(a.optString(i))
        n.put(key); sp(ctx).edit().putString("seen", n.toString()).apply()
        return false
    }

    /**
     * новое сообщение. o: { uid, name, avatar, id, text, ts }. mine=true — свой ответ из шторки (добавляется в
     * карточку, без звука)
     */
    @Synchronized
    fun message(ctx: Context, o: JSONObject, mine: Boolean = false) {
        if (!allowed(ctx)) return
        val uid = o.optString("uid"); if (uid.isEmpty()) return
        if (!mine && (foreground || seen(ctx, "m:$uid:" + o.optString("id")))) return
        channels(ctx)
        val name = o.optString("name").ifEmpty { "Друг" }
        // история карточки этого чата — до 6 последних строк; очищается, когда чат открыли
        val hk = "h:$uid"
        val hist = JSONArray(sp(ctx).getString(hk, "[]"))
        hist.put(JSONObject().put("t", o.optString("text").take(600)).put("ts", o.optLong("ts", System.currentTimeMillis())).put("me", mine))
        val keep = JSONArray(); for (i in maxOf(0, hist.length() - 6) until hist.length()) keep.put(hist.get(i))
        val meta = JSONObject().put("name", name).put("avatar", o.optString("avatar", "")).put("last", if (mine) sp(ctx).getLong("last:$uid", 0) else o.optLong("id"))
        sp(ctx).edit().putString(hk, keep.toString()).putString("meta:$uid", meta.toString()).putLong("last:$uid", meta.optLong("last")).apply()

        val friend = Person.Builder().setName(name).setKey(uid).setIcon(IconCompat.createWithBitmap(avatar(ctx, uid, name, o.optString("avatar")))).build()
        val me = Person.Builder().setName("Вы").setKey("me").build()
        val st = NotificationCompat.MessagingStyle(me)
        for (i in 0 until keep.length()) { val h = keep.getJSONObject(i); st.addMessage(h.optString("t"), h.optLong("ts"), if (h.optBoolean("me")) me else friend) }
        val nid = idFor("chat:$uid")
        val data = JSONObject().put("uid", uid).put("name", name).put("avatar", o.optString("avatar", "")).put("id", meta.optLong("last"))
        val reply = NotificationCompat.Action.Builder(0, "Ответить", action(ctx, nid + 1, "reply", data, mutable = true))
            .addRemoteInput(RemoteInput.Builder(KEY_REPLY).setLabel("Сообщение для $name").build())
            .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_REPLY).setShowsUserInterface(false).setAllowGeneratedReplies(true).build()
        val read = NotificationCompat.Action.Builder(0, "Прочитано", action(ctx, nid + 2, "read", data))
            .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_MARK_AS_READ).setShowsUserInterface(false).build()
        val n = NotificationCompat.Builder(ctx, CH_MSG)
            .setSmallIcon(R.drawable.ic_stat_pulse)
            .setStyle(st)
            .setLargeIcon(avatar(ctx, uid, name, o.optString("avatar")))
            .setContentTitle(name).setContentText(o.optString("text").take(200))
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setAutoCancel(true)
            .setOnlyAlertOnce(mine)
            .setSilent(mine)
            .setContentIntent(openIntent(ctx, nid, JSONObject().put("t", "chat").put("uid", uid)))
            .addAction(reply).addAction(read)
            .setGroup("pulse.chat")
            .build()
        try { nm(ctx).notify(nid, n) } catch (e: SecurityException) { android.util.Log.w("PulseNotify", "нет разрешения на уведомления") }
    }

    /** чат открыли (в окне или «Прочитано») — карточка и её история больше не нужны */
    fun clearChat(ctx: Context, uid: String) {
        nm(ctx).cancel(idFor("chat:$uid"))
        sp(ctx).edit().remove("h:$uid").apply()
    }
    fun meta(ctx: Context, uid: String): JSONObject = try { JSONObject(sp(ctx).getString("meta:$uid", "{}")) } catch (_: Throwable) { JSONObject() }

    // ---------- друзья и «Искра» ----------
    fun friend(ctx: Context, o: JSONObject) {
        if (!allowed(ctx) || foreground) return
        val uid = o.optString("uid"); if (uid.isEmpty() || seen(ctx, "f:$uid:" + (System.currentTimeMillis() / 600_000))) return
        channels(ctx)
        val name = o.optString("name").ifEmpty { "Кто-то" }
        val nid = idFor("friend:$uid")
        val d = JSONObject().put("uid", uid).put("name", name)
        val n = NotificationCompat.Builder(ctx, CH_SOCIAL)
            .setSmallIcon(R.drawable.ic_stat_pulse)
            .setLargeIcon(avatar(ctx, uid, name, o.optString("avatar")))
            .setContentTitle(name).setContentText("Хочет добавить вас в друзья")
            .setCategory(NotificationCompat.CATEGORY_SOCIAL).setPriority(NotificationCompat.PRIORITY_HIGH).setAutoCancel(true)
            .setContentIntent(openIntent(ctx, nid, JSONObject().put("t", "friends")))
            .addAction(0, "Принять", action(ctx, nid + 1, "accept", d))
            .addAction(0, "Позже", action(ctx, nid + 2, "dismiss", d.put("nid", nid)))
            .build()
        try { nm(ctx).notify(nid, n) } catch (_: SecurityException) {}
    }

    fun spark(ctx: Context, o: JSONObject) {
        if (!allowed(ctx) || foreground) return
        val uid = o.optString("uid"); val room = o.optString("room")
        if (uid.isEmpty() || seen(ctx, "s:$uid:$room:" + o.optString("id"))) return
        channels(ctx)
        val name = o.optString("name").ifEmpty { "Друг" }
        val nid = idFor("spark:$uid")
        val open = JSONObject().put("t", "spark").put("uid", uid).put("room", room)
        val n = NotificationCompat.Builder(ctx, CH_SOCIAL)
            .setSmallIcon(R.drawable.ic_stat_pulse)
            .setLargeIcon(avatar(ctx, uid, name, o.optString("avatar")))
            .setContentTitle(name).setContentText("Зовёт слушать вместе в «Искре»")
            .setCategory(NotificationCompat.CATEGORY_SOCIAL).setPriority(NotificationCompat.PRIORITY_HIGH).setAutoCancel(true)
            .setContentIntent(openIntent(ctx, nid, JSONObject().put("t", "chat").put("uid", uid)))
            .addAction(0, "Присоединиться", openIntent(ctx, nid + 1, open))
            .addAction(0, "Позже", action(ctx, nid + 2, "dismiss", JSONObject().put("nid", nid)))
            .build()
        try { nm(ctx).notify(nid, n) } catch (_: SecurityException) {}
    }

    // ---------- обновления ----------
    /** st: avail — вышла версия; dl — скачивается (f — доля 0…1); ready — готово к установке; off — убрать */
    fun update(ctx: Context, st: String, ver: String, note: String = "", f: Double = 0.0) {
        if (st == "off") { nm(ctx).cancel(ID_UPD); return }
        if (!allowed(ctx) || foreground) return
        if (st == "avail" && seen(ctx, "u:$ver")) return
        channels(ctx)
        val b = NotificationCompat.Builder(ctx, if (st == "dl") CH_UPDP else CH_UPD).setSmallIcon(R.drawable.ic_stat_pulse).setOnlyAlertOnce(true)
            .setContentIntent(openIntent(ctx, ID_UPD, JSONObject().put("t", "update")))
        when (st) {
            "avail" -> b.setContentTitle("Вышел «Пульс» $ver").setContentText(note.ifEmpty { "Новая версия готова к установке" })
                .setStyle(NotificationCompat.BigTextStyle().bigText(note.ifEmpty { "Новая версия готова к установке" })).setAutoCancel(true)
                .addAction(0, "Обновить", openIntent(ctx, ID_UPD + 1, JSONObject().put("t", "update").put("go", true)))
                .addAction(0, "Позже", action(ctx, ID_UPD + 2, "dismiss", JSONObject().put("nid", ID_UPD)))
            "dl" -> { val p = (f.coerceIn(0.0, 1.0) * 100).toInt(); b.setContentTitle("Скачиваю «Пульс» $ver").setContentText("$p%").setProgress(100, p, f <= 0.0).setOngoing(true) }
            "ready" -> b.setContentTitle("«Пульс» $ver готов").setContentText("Нажмите, чтобы установить").setAutoCancel(true)
                .addAction(0, "Установить", openIntent(ctx, ID_UPD + 3, JSONObject().put("t", "update").put("go", true)))
        }
        try { nm(ctx).notify(ID_UPD, b.build()) } catch (_: SecurityException) {}
    }

    fun cancel(ctx: Context, nid: Int) = nm(ctx).cancel(nid)
}
