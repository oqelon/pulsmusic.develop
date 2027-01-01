package ru.pulse.mobile

import android.app.Activity
import android.app.Application
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.media.AudioManager
import android.media.AudioPlaybackConfiguration
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock

/**
 * 01.01.2027 Играет ли музыка в другом приложении. Для звука заставки и живых моментов: он никогда не ложится на музыку.
 * Просто спросить Android нельзя: движок держит свой выход открытым всё время, и ответ всегда «играет». Поэтому:
 *  • первый экран в этом процессе (движка ещё нет) — спрашиваем до его старта;
 *  • дальше — считаем, сколько источников звука звучит в системе, и вычитаем свой.
 * Раньше верили только первым 25 секундам жизни процесса, а Android держит его в памяти и после закрытия Пульса — звука не было почти никогда.
 */
class QuietStart : ContentProvider() {
    companion object {
        private const val WARM = 6_000L
        @Volatile private var am: AudioManager? = null
        @Volatile private var up = false         // экран уже открывали: движок работает
        @Volatile private var music = true       // не узнали — считаем, что играет: лучше тишина
        @Volatile private var n0 = 0             // сколько источников звучало до нашего движка
        @Volatile private var own = 0            // виден ли в этом списке наш собственный выход
        @Volatile private var at = 0L
        private fun count(): Int = try { am?.activePlaybackConfigurations?.size ?: -1 } catch (_: Throwable) { -1 }
        private fun age() = SystemClock.elapsedRealtime() - at

        private fun first() {
            if (up) return; up = true
            try {
                val a = am ?: return; music = a.isMusicActive; n0 = count(); at = SystemClock.elapsedRealtime()
                a.registerAudioPlaybackCallback(object : AudioManager.AudioPlaybackCallback() {
                    override fun onPlaybackConfigChanged(configs: MutableList<AudioPlaybackConfiguration>?) { if (age() < WARM && (configs?.size ?: 0) > n0) own = 1 }
                }, Handler(Looper.getMainLooper()))
            } catch (_: Throwable) { music = true }
        }
        /** вокруг тихо: кроме нашего (молчащего) выхода никто не звучит */
        fun silent(): Boolean {
            val n = count(); if (!up || n < 0) return false
            return if (age() < WARM) !music && n <= n0 + 1 else n - own <= 0
        }
        fun say() = "экран открыт " + age() + " мс назад, тогда " + (if (music) "играло" else "тихо") + " ($n0), сейчас источников " + count() + ", из них наших " + own
    }
    override fun onCreate(): Boolean {
        try {
            val c = context!!; am = c.getSystemService(Context.AUDIO_SERVICE) as AudioManager
            (c.applicationContext as Application).registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
                override fun onActivityPreCreated(a: Activity, b: Bundle?) = first()
                override fun onActivityCreated(a: Activity, b: Bundle?) { if (Build.VERSION.SDK_INT < 29) first() }
                override fun onActivityStarted(a: Activity) {}
                override fun onActivityResumed(a: Activity) {}
                override fun onActivityPaused(a: Activity) {}
                override fun onActivityStopped(a: Activity) {}
                override fun onActivitySaveInstanceState(a: Activity, b: Bundle) {}
                override fun onActivityDestroyed(a: Activity) {}
            })
        } catch (_: Throwable) {}
        return true
    }
    override fun query(u: Uri, p: Array<String>?, s: String?, a: Array<String>?, o: String?) = null
    override fun getType(u: Uri): String? = null
    override fun insert(u: Uri, v: ContentValues?): Uri? = null
    override fun delete(u: Uri, s: String?, a: Array<String>?) = 0
    override fun update(u: Uri, v: ContentValues?, s: String?, a: Array<String>?) = 0
}
