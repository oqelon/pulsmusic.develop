package ru.pulse.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.support.v4.media.MediaMetadataCompat
import android.support.v4.media.session.MediaSessionCompat
import android.support.v4.media.session.PlaybackStateCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread

/**
 * Музыка в фоне. Звук выводит сам «Пульс» (движок на Rust), а эта служба:
 *  • не даёт Android усыпить программу, пока играет музыка (служба переднего плана, процессор и Wi-Fi не засыпают);
 *  • показывает плеер в шторке, на экране блокировки, на часах и в машине: обложка, название, время, кнопки;
 *  • ставит паузу, когда звонят, когда другая программа включает звук и когда отключаются наушники;
 *  • кнопки оттуда передаёт окну «Пульса» (PulsePlugin.sendMedia).
 */
class PlaybackService : Service() {
    companion object {
        private const val CH = "pulse_playback"
        private const val ID = 7001
        @Volatile private var last: MediaArgs? = null
        @Volatile private var running = false

        fun update(ctx: Context, a: MediaArgs) {
            last = a
            val i = Intent(ctx, PlaybackService::class.java).setAction("update")
            if (running) ctx.startService(i) else ContextCompat.startForegroundService(ctx, i)
        }

        fun stop(ctx: Context) {
            last = null
            if (running) ctx.stopService(Intent(ctx, PlaybackService::class.java))
        }
    }

    private lateinit var session: MediaSessionCompat
    private var wake: PowerManager.WakeLock? = null
    private var wifi: WifiManager.WifiLock? = null
    private var focus: AudioFocusRequest? = null
    private var resumeOnGain = false
    private var coverUrl = ""
    private var cover: Bitmap? = null
    private val main = Handler(Looper.getMainLooper())

    private fun act(a: String, arg: Double? = null) { PulsePlugin.instance?.sendMedia(a, arg) }

    private val noisy = object : BroadcastReceiver() {
        override fun onReceive(c: Context?, i: Intent?) { if (i?.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) act("pause") }
    }

    private val onFocus = AudioManager.OnAudioFocusChangeListener { ch ->
        when (ch) {
            AudioManager.AUDIOFOCUS_LOSS -> { resumeOnGain = false; act("pause") }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> { if (last?.playing == true) { resumeOnGain = true; act("pause") } }
            AudioManager.AUDIOFOCUS_GAIN -> { if (resumeOnGain) { resumeOnGain = false; act("play") } }
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        running = true
        val nm = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26 && nm.getNotificationChannel(CH) == null) {
            val c = NotificationChannel(CH, "Воспроизведение", NotificationManager.IMPORTANCE_LOW)
            c.description = "Плеер «Пульса» в шторке и на экране блокировки"
            c.setShowBadge(false)
            nm.createNotificationChannel(c)
        }
        session = MediaSessionCompat(this, "Pulse").apply {
            setCallback(object : MediaSessionCompat.Callback() {
                override fun onPlay() { act("play") }
                override fun onPause() { act("pause") }
                override fun onStop() { act("pause") }
                override fun onSkipToNext() { act("nexttrack") }
                override fun onSkipToPrevious() { act("previoustrack") }
                override fun onSeekTo(pos: Long) { act("seekto", pos / 1000.0) }
            })
            isActive = true
        }
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        wake = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Pulse:playback").apply { setReferenceCounted(false) }
        val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
        @Suppress("DEPRECATION")
        wifi = wm.createWifiLock(if (Build.VERSION.SDK_INT >= 29) WifiManager.WIFI_MODE_FULL_HIGH_PERF else WifiManager.WIFI_MODE_FULL, "Pulse:stream").apply { setReferenceCounted(false) }
        ContextCompat.registerReceiver(this, noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), ContextCompat.RECEIVER_NOT_EXPORTED)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            "act:prev" -> act("previoustrack")
            "act:toggle" -> act(if (last?.playing == true) "pause" else "play")
            "act:next" -> act("nexttrack")
        }
        val a = last
        if (a == null) { ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE); stopSelf(); return START_NOT_STICKY }
        refresh(a)
        return START_NOT_STICKY
    }

    private fun refresh(a: MediaArgs) {
        if (a.cover != coverUrl) { coverUrl = a.cover; cover = null; loadCover(a.cover) }
        val md = MediaMetadataCompat.Builder()
            .putString(MediaMetadataCompat.METADATA_KEY_TITLE, a.title)
            .putString(MediaMetadataCompat.METADATA_KEY_ARTIST, a.artist)
            .putString(MediaMetadataCompat.METADATA_KEY_ALBUM, a.album)
            .putLong(MediaMetadataCompat.METADATA_KEY_DURATION, if (a.duration > 0) (a.duration * 1000).toLong() else -1L)
        cover?.let { md.putBitmap(MediaMetadataCompat.METADATA_KEY_ALBUM_ART, it) }
        session.setMetadata(md.build())
        session.setPlaybackState(PlaybackStateCompat.Builder()
            .setActions(PlaybackStateCompat.ACTION_PLAY or PlaybackStateCompat.ACTION_PAUSE or PlaybackStateCompat.ACTION_PLAY_PAUSE or
                PlaybackStateCompat.ACTION_SKIP_TO_NEXT or PlaybackStateCompat.ACTION_SKIP_TO_PREVIOUS or PlaybackStateCompat.ACTION_SEEK_TO)
            .setState(if (a.playing) PlaybackStateCompat.STATE_PLAYING else PlaybackStateCompat.STATE_PAUSED, (a.position * 1000).toLong(), if (a.playing) 1f else 0f)
            .build())
        val n = notification(a)
        if (Build.VERSION.SDK_INT >= 29) ServiceCompat.startForeground(this, ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
        else startForeground(ID, n)
        if (a.playing) { hold(); askFocus() } else release()
    }

    private fun pi(code: Int, action: String): PendingIntent =
        PendingIntent.getService(this, code, Intent(this, PlaybackService::class.java).setAction(action), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

    private fun notification(a: MediaArgs): Notification {
        val open = packageManager.getLaunchIntentForPackage(packageName)?.let {
            PendingIntent.getActivity(this, 1, it.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        }
        return NotificationCompat.Builder(this, CH)
            .setSmallIcon(R.drawable.ic_pulse_note)
            .setContentTitle(a.title.ifEmpty { "Пульс" })
            .setContentText(a.artist)
            .setLargeIcon(cover)
            .setContentIntent(open)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setShowWhen(false)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setCategory(NotificationCompat.CATEGORY_TRANSPORT)
            .addAction(NotificationCompat.Action(android.R.drawable.ic_media_previous, "Назад", pi(11, "act:prev")))
            .addAction(NotificationCompat.Action(if (a.playing) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play, if (a.playing) "Пауза" else "Играть", pi(12, "act:toggle")))
            .addAction(NotificationCompat.Action(android.R.drawable.ic_media_next, "Вперёд", pi(13, "act:next")))
            .setStyle(androidx.media.app.NotificationCompat.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 1, 2))
            .build()
    }

    /** обложка — в фоне, только https; пришла — плеер в шторке обновляется */
    private fun loadCover(u: String) {
        if (!u.startsWith("https://")) return
        thread(name = "pulse-cover") {
            val bmp = try {
                val c = URL(u).openConnection() as HttpURLConnection
                c.connectTimeout = 8000; c.readTimeout = 8000
                c.inputStream.use { BitmapFactory.decodeStream(it) }
            } catch (_: Throwable) { null }
            main.post { if (u == coverUrl && bmp != null) { cover = bmp; last?.let { if (running) refresh(it) } } }
        }
    }

    private fun hold() {
        try { if (wake?.isHeld != true) wake?.acquire(6 * 60 * 60 * 1000L) } catch (_: Throwable) {}
        try { if (wifi?.isHeld != true) wifi?.acquire() } catch (_: Throwable) {}
    }

    private fun release() {
        try { if (wake?.isHeld == true) wake?.release() } catch (_: Throwable) {}
        try { if (wifi?.isHeld == true) wifi?.release() } catch (_: Throwable) {}
    }

    private fun askFocus() {
        if (focus != null) return
        val am = getSystemService(Context.AUDIO_SERVICE) as AudioManager
        if (Build.VERSION.SDK_INT >= 26) {
            val r = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
                .setOnAudioFocusChangeListener(onFocus, main)
                .build()
            am.requestAudioFocus(r)
            focus = r
        } else {
            @Suppress("DEPRECATION")
            am.requestAudioFocus(onFocus, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN)
        }
    }

    private fun dropFocus() {
        val am = getSystemService(Context.AUDIO_SERVICE) as AudioManager
        if (Build.VERSION.SDK_INT >= 26) focus?.let { am.abandonAudioFocusRequest(it) }
        else @Suppress("DEPRECATION") am.abandonAudioFocus(onFocus)
        focus = null
    }

    /** «Пульс» смахнули из недавних — музыка останавливается вместе с ним */
    override fun onTaskRemoved(rootIntent: Intent?) {
        act("pause")
        stopSelf()
        main.postDelayed({ android.os.Process.killProcess(android.os.Process.myPid()) }, 400)
    }

    override fun onDestroy() {
        running = false
        release(); dropFocus()
        try { unregisterReceiver(noisy) } catch (_: Throwable) {}
        session.isActive = false
        session.release()
        super.onDestroy()
    }
}
