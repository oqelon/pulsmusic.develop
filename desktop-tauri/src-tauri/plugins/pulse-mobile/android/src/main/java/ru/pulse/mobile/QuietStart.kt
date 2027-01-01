package ru.pulse.mobile

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.media.AudioManager
import android.net.Uri
import android.os.SystemClock

/**
 * 01.01.2027 Играла ли музыка в тот миг, когда запустили Пульс. Для звука заставки: позже не узнать — движок держит свой выход
 * открытым с самого старта, и Android отвечает «музыка играет» всегда. Поставщики данных Android создаёт первыми, до движка.
 */
class QuietStart : ContentProvider() {
    companion object {
        @Volatile private var music = true      // не узнали — считаем, что играет: лучше тишина
        @Volatile private var at = 0L
        /** программа только что запущена (а не обновила интерфейс и не открыта заново) и до неё было тихо */
        fun silent(): Boolean = !music && at > 0 && SystemClock.elapsedRealtime() - at < 25_000
        fun say() = "до запуска " + (if (music) "играло" else "тихо") + ", прошло " + (SystemClock.elapsedRealtime() - at) + " мс"
    }
    override fun onCreate(): Boolean {
        try { music = (context!!.getSystemService(Context.AUDIO_SERVICE) as AudioManager).isMusicActive; at = SystemClock.elapsedRealtime() } catch (_: Throwable) {}
        return true
    }
    override fun query(u: Uri, p: Array<String>?, s: String?, a: Array<String>?, o: String?) = null
    override fun getType(u: Uri): String? = null
    override fun insert(u: Uri, v: ContentValues?): Uri? = null
    override fun delete(u: Uri, s: String?, a: Array<String>?) = 0
    override fun update(u: Uri, v: ContentValues?, s: String?, a: Array<String>?) = 0
}
