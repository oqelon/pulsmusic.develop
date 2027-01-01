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
import android.support.v4.media.MediaBrowserCompat
import android.support.v4.media.MediaMetadataCompat
import android.support.v4.media.RatingCompat
import android.support.v4.media.session.MediaSessionCompat
import android.support.v4.media.session.PlaybackStateCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.media.MediaBrowserServiceCompat
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread

/**
 * Музыка в фоне. Звук выводит сам Пульс (движок на Rust), а эта служба:
 *  • не даёт Android усыпить программу, пока играет музыка (служба переднего плана, процессор и Wi-Fi не засыпают);
 *  • показывает плеер в шторке, на экране блокировки, на часах и в машине: обложка, название, время, кнопки;
 *  • ставит паузу, когда звонят, когда другая программа включает звук и когда отключаются наушники;
 *  • кнопки оттуда передаёт окну Пульса (PulsePlugin.sendMedia).
 */
// 13.12 MediaBrowserServiceCompat вместо простой Service: системные и фирменные плееры оболочек (vivo «Origin Player» —
// карточка в центре управления, на экране блокировки и в «Острове»; машины; часы) подключаются к музыкальным
// программам через браузер медиатеки. Медиатеки у нас нет (пустой список) — нужна сама точка подключения и сессия.
class PlaybackService : MediaBrowserServiceCompat() {
    companion object {
        private const val CH = "pulse_playback"
        private const val ID = 7001
        private const val PAUSE_STOP_MS = 30 * 60 * 1000L   // на паузе дольше 30 минут — плеер из шторки убирается
        @Volatile private var last: MediaArgs? = null
        @Volatile private var running = false
        @Volatile private var inst: PlaybackService? = null
        /** играет ли сейчас музыка Пульса (звук заставки спрашивает, можно ли ему) */
        val sounding: Boolean get() = last?.playing == true
        // vivo OriginOS: «Origin Player» подключается только к службам с этим действием (иначе управляет программой
        // через общий контроллер с одними базовыми кнопками)
        const val VIVO = "com.vivo.musicwidgetmix.support.service"
        // ключи карточки vivo (com.vivo.musicwidgetmix) в метаданных сессии: без набора возможностей она гасит все
        // свои кнопки, с ним показывает сердце и режим повтора. Имена — как у vivo (см. LastWave, OriginOsMusicCard.kt)
        private const val VIVO_SUPPORT = "vivomusicmix.media.metadata.support_event"
        private const val VIVO_LOOP = "vivomusicmix.media.metadata.LOOP_MODE"
        private const val VIVO_PLAY_MODE = "vivomusicmix.media.action.PLAY_MODE"
        // управление (1), сведения (2), обложка (4), перемотка (16), сердце (64), режим повтора (128)
        private const val VIVO_EVENTS = 1L or 2L or 4L or 16L or 64L or 128L
        const val A_SHUFFLE = "pulse.shuffle"
        const val A_LIKE = "pulse.like"
        // служба открыта наружу (для плееров оболочек), поэтому кнопки уведомления несут секрет этого запуска:
        // чужая программа не сможет переключать треки, запуская службу с действием «act:next»
        private val KEY = java.util.UUID.randomUUID().toString()

        /** Служба уже работает — обновляем её напрямую (без нового запуска: Android 12+ запрещает запускать службы
         *  из фона). Не работает — запускаем; это бывает, когда человек сам нажал «Играть», т.е. Пульс на экране. */
        fun update(ctx: Context, a: MediaArgs) {
            a.at = android.os.SystemClock.elapsedRealtime()
            truth(a)
            last = a
            beatSet(ctx, a)
            val s = inst
            // служба уже запущена — обновляем напрямую; только подключена (к ней привязался плеер оболочки, а музыка
            // ещё не шла) — запускаем: startForeground можно звать лишь у запущенной службы
            if (s != null && s.started) { s.main.post { if (inst === s) s.refresh(a) }; return }
            try { ContextCompat.startForegroundService(ctx, Intent(ctx, PlaybackService::class.java).setAction("update")) }
            catch (e: Throwable) { android.util.Log.w("PulsePlayback", "служба не запущена: $e") }
        }

        /** 20.12 движок сменил трек сам (конец трека или кнопка шторки) — шторка показывает новый трек сразу,
         *  не дожидаясь окна. Окно потом пришлёт те же сведения ещё раз (с «в любимом», перемешиванием и т.д.) */
        fun advanced(json: String) {
            val o = try { org.json.JSONObject(json) } catch (_: Throwable) { return }
            val m = o.optJSONObject("meta") ?: return
            val p = last ?: MediaArgs()
            val a = MediaArgs().apply {
                title = m.optString("title"); artist = m.optString("artist"); album = m.optString("album")
                cover = m.optString("cover"); duration = m.optDouble("dur", 0.0).let { if (it.isNaN()) 0.0 else it }
                id = m.optString("id"); liked = m.optBoolean("liked", false)
                playing = true; position = 0.0
                shuffle = p.shuffle; repeat = p.repeat; hasNext = p.hasNext; engine = true
                at = android.os.SystemClock.elapsedRealtime()
            }
            last = a
            beatCtx?.let { beat(it, a) }   // 21.12 новый трек — другим устройствам сразу, без окна
            val s = inst
            if (s != null && s.started) s.main.post { if (inst === s) { truth(a); s.refresh(a) } }
        }

        /** 22.12 «играет», место и длительность — у движка, а не из последнего сообщения окна. Раньше полоса времени в
         *  шторке строилась по месту, которое окно прислало когда-то: пришла обложка, сменилось «в любимом» или
         *  перемешивание — и старое место уходило системе как «сейчас», полоса откатывалась назад; а пока звук
         *  догружался, полоса убегала вперёд. Звук играет окно (запасной путь) — место считаем от времени сообщения */
        private fun truth(a: MediaArgs) {
            val n = if (a.engine) PulseNative.now() else null
            val t = android.os.SystemClock.elapsedRealtime()
            if (n != null && n.size >= 6) {
                a.playing = n[0] > 0; a.moving = n[1] > 0; a.position = n[3]; a.rate = n[5]
                if (n[2] > 0 && n[4] > 0) a.duration = n[4]
            } else {
                if (a.playing && a.at > 0) { a.position += (t - a.at) / 1000.0; if (a.duration > 0) a.position = minOf(a.position, a.duration) }
                a.moving = a.playing; a.rate = 1.0
            }
            a.at = t
        }

        /** движок сообщил о перемене (играет, пауза, догружается, перемотка) — шторка сразу, без окна */
        fun engineChanged() {
            val s = inst ?: return
            s.main.removeCallbacks(s.syncR); s.main.post(s.syncR)
        }

        // ---------- 21.12 «играет на другом устройстве» ----------
        // Пока музыка играет, служба раз в минуту подтверждает серверу Пульса, что этот телефон играет (аренда 150 с):
        // окно в свёрнутом приложении может стоять, а без подтверждения другие устройства через 2,5 мин сочтут его остановленным.
        // На паузе и без музыки — ни одного запроса. Первое «играет» и паузу при открытом окне присылает само окно.
        private val beatH = android.os.Handler(android.os.Looper.getMainLooper())
        @Volatile private var beatCtx: Context? = null
        @Volatile private var beatOn = false
        private val beatR = object : Runnable { override fun run() { val c = beatCtx; val a = last; if (c != null && a != null && a.playing) { truth(a); beat(c, a); beatH.postDelayed(this, 60_000L) } } }
        private fun beatSet(ctx: Context, a: MediaArgs) {
            beatCtx = ctx.applicationContext
            val was = beatOn; beatOn = a.playing
            if (a.playing && !was) { beatH.removeCallbacks(beatR); beatH.postDelayed(beatR, 60_000L) }
            if (!a.playing && was) { beatH.removeCallbacks(beatR); beat(ctx, a) }
        }
        private fun beat(ctx: Context, a: MediaArgs) {
            val c = ctx.applicationContext; val v = Vault.get(c); val dev = v.optString("devId")
            if (dev.isEmpty() || v.optString("session").isEmpty()) return
            val body = org.json.JSONObject().put("dev", dev).put("name", v.optString("devName")).put("plat", "android")
                .put("st", if (a.playing) "play" else "pause").put("pos", a.position)
                .put("tr", org.json.JSONObject().put("id", a.id).put("title", a.title).put("artist", a.artist).put("cover", a.cover).put("dur", a.duration))
            Thread { try { Chat.call(c, "pb", body, 10000) } catch (e: Throwable) { android.util.Log.i("PulsePlayback", "подтверждение «играет» не ушло: $e") } }.start()
        }
        /** «Слушать здесь» на другом устройстве: пауза здесь (как кнопка «Пауза» в шторке) */
        /** проверка в сборке (tools/android-calls.py): «Пауза» тем же путём, что из шторки, — через контроллер сессии */
        fun testPause() { inst?.let { s -> s.main.post { s.session.controller.transportControls.pause() } } }
        /** 23.12 музыка играет или на паузе меньше пяти минут — Пульс сейчас закрывать нельзя (смена значка, AppIcon.kt) */
        @Volatile private var playedAt = 0L
        fun busy(): Boolean {
            val a = last ?: return false
            try { truth(a) } catch (_: Throwable) {}
            val t = android.os.SystemClock.elapsedRealtime()
            if (a.playing || playedAt == 0L) playedAt = t
            return a.playing || t - playedAt < 5 * 60_000L
        }
        fun remotePause() { val s = inst; if (s != null) s.main.post { s.userPause() } else if (last?.playing == true) PulsePlugin.instance?.sendMedia("pause") }

        fun stop(ctx: Context) {
            last = null
            val s = inst
            // к службе может быть привязан плеер оболочки — тогда stopService её не уничтожит: убираем уведомление
            // и гасим сессию сами
            if (s != null) s.main.post { if (inst === s) s.halt() }
            else if (running) ctx.stopService(Intent(ctx, PlaybackService::class.java))
        }
    }

    private lateinit var session: MediaSessionCompat
    private var wake: PowerManager.WakeLock? = null
    private var wifi: WifiManager.WifiLock? = null
    private var focus: AudioFocusRequest? = null
    private var held = false               // аудиофокус сейчас наш
    private var resumeOnGain = false       // музыку остановила система (звонок) — продолжить, когда звук освободится
    private var lostInCall = false         // фокус забрали насовсем, но во время звонка: после него просим сами
    private var modeL: Any? = null         // слушатель «звонок начался / закончился» (Android 12+)
    private val syncR = Runnable { last?.let { if (started) { val was = it.playing; truth(it); if (was != it.playing) beatSet(this, it); refresh(it) } } }
    private var coverUrl = ""
    private var cover: Bitmap? = null
    val main = Handler(Looper.getMainLooper())
    private var shown = ""           // что сейчас в уведомлении: название|исполнитель|играет|обложка — без изменений не перерисовываем
    private var fg = false
    @Volatile var started = false
    private var metaKey = ""
    // 12.12 процессор и Wi‑Fi отпускаем не сразу после паузы: трек кончился — пауза — следующий ещё грузится.
    // Раньше замки снимались в эту секунду, и при выключенном экране телефон засыпал, не начав следующий трек
    private val releaseLater = Runnable { if (last?.playing != true) release() }
    private val pauseStop = Runnable { if (last?.playing != true) { last = null; halt() } }

    /** музыка больше не нужна: уведомление убрать, сессию погасить, замки отпустить, службу остановить */
    fun halt() {
        main.removeCallbacks(pauseStop); main.removeCallbacks(releaseLater)
        resumeOnGain = false; lostInCall = false
        release(); dropFocus()
        try { session.setPlaybackState(PlaybackStateCompat.Builder().setState(PlaybackStateCompat.STATE_STOPPED, 0, 0f).build()); session.isActive = false } catch (_: Throwable) {}
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE); fg = false; shown = ""; metaKey = ""
        started = false; stopSelf()
    }

    private fun act(a: String, arg: Double? = null) { android.util.Log.i("PulsePlayback", "кнопка: $a" + (if (PulsePlugin.instance == null) " (окна нет)" else "")); PulsePlugin.instance?.sendMedia(a, arg) }

    private val noisy = object : BroadcastReceiver() {
        override fun onReceive(c: Context?, i: Intent?) { if (i?.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) { resumeOnGain = false; lostInCall = false; sysPause("наушники отключены") } }
    }

    // ---------- пауза и продолжение: человек, система, звонок ----------
    /** пауза, которую ставит система. Движку — напрямую: окно в свёрнутом приложении может стоять */
    private fun sysPause(why: String): Boolean {
        val a = last ?: return false
        truth(a)
        if (!a.playing) return false
        android.util.Log.i("PulsePlayback", "пауза: $why")
        if (!a.engine || !PulseNative.setPlaying(false)) { act("pause"); if (!a.engine) { a.playing = false; a.moving = false } }
        syncR.run()
        return true
    }
    /** человек нажал «Пауза» (шторка, наушники, часы) — после звонка музыка сама не включится */
    fun userPause() {
        android.util.Log.i("PulsePlayback", "человек: пауза, ждали конца звонка: $resumeOnGain")
        resumeOnGain = false; lostInCall = false
        if (!sysPause("кнопка")) last?.let { refresh(it) }
    }
    fun userPlay() {
        resumeOnGain = false; lostInCall = false
        if (last?.engine != true || !PulseNative.setPlaying(true)) act("play")
        syncR.run()
    }

    private val onFocus = AudioManager.OnAudioFocusChangeListener { ch ->
        android.util.Log.i("PulsePlayback", "аудиофокус: $ch, звонок: ${inCall()}, ждём: $resumeOnGain")
        when (ch) {
            AudioManager.AUDIOFOCUS_LOSS -> {
                // звук забрали насовсем. Во время звонка (так делают некоторые звонилки) — всё равно продолжим после него;
                // иначе это другой плеер: отпускаем и сами не включаемся
                val call = inCall()
                if (call) { if (sysPause("звонок")) resumeOnGain = true } else { resumeOnGain = false; sysPause("звук забрала другая программа") }
                lostInCall = call && resumeOnGain
                dropFocus()
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> { held = false; if (sysPause("звук временно забрали")) resumeOnGain = true }
            AudioManager.AUDIOFOCUS_GAIN -> { held = true; tryResume() }
        }
    }

    private fun am() = getSystemService(Context.AUDIO_SERVICE) as AudioManager
    /** звонит или идёт разговор (обычный или в мессенджере) — без разрешения на телефон */
    private fun inCall(): Boolean = am().mode.let { it == AudioManager.MODE_RINGTONE || it == AudioManager.MODE_IN_CALL || it == AudioManager.MODE_IN_COMMUNICATION }

    /** Продолжить, если музыку остановила система, звук снова наш и разговор правда закончен. Вызывается с двух
     *  сторон — «фокус вернулся» и «режим звонка выключен»: их порядок у телефонов разный, а между звонком и ответом
     *  фокус на миг возвращается. Флаг снимается до команды — повторного «Играть» не бывает */
    private fun tryResume() {
        if (!resumeOnGain) return
        if (Build.VERSION.SDK_INT >= 31 && inCall()) return     // конец разговора придёт в слушатель режима
        if (!held) { if (!lostInCall) return; askFocus(); if (!held) return }
        resumeOnGain = false; lostInCall = false
        android.util.Log.i("PulsePlayback", "звонок закончен — продолжаем")
        if (last?.engine != true || !PulseNative.setPlaying(true)) act("play")
        syncR.run()
    }

    private fun watchCalls() {
        if (Build.VERSION.SDK_INT < 31) return
        val l = AudioManager.OnModeChangedListener { m -> if (m == AudioManager.MODE_NORMAL) tryResume() }
        try { am().addOnModeChangedListener(ContextCompat.getMainExecutor(this), l); modeL = l } catch (e: Throwable) { android.util.Log.w("PulsePlayback", "режим звонка: $e") }
    }
    private fun unwatchCalls() {
        if (Build.VERSION.SDK_INT >= 31) (modeL as? AudioManager.OnModeChangedListener)?.let { try { am().removeOnModeChangedListener(it) } catch (_: Throwable) {} }
        modeL = null
    }

    // подключение браузера медиатеки: системное действие или действие vivo (подменяем на системное — сама
    // MediaBrowserService отвечает только на своё)
    override fun onBind(intent: Intent?): IBinder? =
        super.onBind(if (intent?.action == VIVO) Intent(intent).setAction(MediaBrowserServiceCompat.SERVICE_INTERFACE) else intent)

    override fun onGetRoot(clientPackageName: String, clientUid: Int, rootHints: android.os.Bundle?): MediaBrowserServiceCompat.BrowserRoot = MediaBrowserServiceCompat.BrowserRoot("pulse", null)

    override fun onLoadChildren(parentId: String, result: MediaBrowserServiceCompat.Result<MutableList<MediaBrowserCompat.MediaItem>>) { result.sendResult(mutableListOf()) }

    override fun onCreate() {
        super.onCreate()
        PulseNative.load()
        running = true
        inst = this
        val nm = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26 && nm.getNotificationChannel(CH) == null) {
            val c = NotificationChannel(CH, "Воспроизведение", NotificationManager.IMPORTANCE_LOW)
            c.description = "Плеер Пульса в шторке и на экране блокировки"
            c.setShowBadge(false)
            nm.createNotificationChannel(c)
        }
        session = MediaSessionCompat(this, "Pulse").apply {
            setCallback(object : MediaSessionCompat.Callback() {
                override fun onPlay() { userPlay() }
                override fun onPause() { userPause() }
                override fun onStop() { userPause() }
                // 20.12 «Дальше / Назад» выполняет движок (соседей ему присылает окно); соседа нет — решает окно
                override fun onSkipToNext() { if (!PulseNative.skipTo(1)) act("nexttrack") else android.util.Log.i("PulsePlayback", "кнопка: дальше (движок)") }
                override fun onSkipToPrevious() { if (!PulseNative.skipTo(-1)) act("previoustrack") else android.util.Log.i("PulsePlayback", "кнопка: назад (движок)") }
                override fun onSeekTo(pos: Long) { if (last?.engine != true || !PulseNative.seekTo(pos / 1000.0)) act("seekto", pos / 1000.0) }
                // свои кнопки: «перемешать» и «в любимое» (шторка Android 13+, экран блокировки, оболочки)
                override fun onCustomAction(action: String?, extras: android.os.Bundle?) {
                    when (action) {
                        A_SHUFFLE -> act("shuffle")
                        A_LIKE -> act("like")
                        // vivo Origin Player: кнопка режима — по кругу «список → один трек → перемешать»
                        VIVO_PLAY_MODE -> act("loop", (extras?.getInt(VIVO_LOOP, 0) ?: 0).toDouble())
                    }
                }
                // сердце в плеерах, которые ставят оценку (vivo Origin Player, часы, машины)
                override fun onSetRating(rating: RatingCompat?) {
                    if (rating?.ratingStyle == RatingCompat.RATING_HEART && rating.hasHeart() != (last?.liked == true)) act("like")
                }
            })
            setRatingType(RatingCompat.RATING_HEART)
            // нажатие на плеер в шторке / на экране блокировки / в острове оболочки — открыть Пульс
            AppIcon.open(this@PlaybackService)?.let {
                setSessionActivity(PendingIntent.getActivity(this@PlaybackService, 2, it.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
            }
            // активной сессия становится с первым треком (refresh), а не при подключении плеера оболочки —
            // иначе в шторке висела бы пустая карточка Пульса
        }
        sessionToken = session.sessionToken
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        wake = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Pulse:playback").apply { setReferenceCounted(false) }
        val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
        @Suppress("DEPRECATION")
        wifi = wm.createWifiLock(if (Build.VERSION.SDK_INT >= 29) WifiManager.WIFI_MODE_FULL_HIGH_PERF else WifiManager.WIFI_MODE_FULL, "Pulse:stream").apply { setReferenceCounted(false) }
        ContextCompat.registerReceiver(this, noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), ContextCompat.RECEIVER_NOT_EXPORTED)
        watchCalls()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        started = true
        if (intent?.getStringExtra("k") == KEY) when (intent?.action) {
            "act:prev" -> if (!PulseNative.skipTo(-1)) act("previoustrack")
            "act:toggle" -> if (last?.playing == true) userPause() else userPlay()
            "act:next" -> if (!PulseNative.skipTo(1)) act("nexttrack")
            "act:shuffle" -> act("shuffle")
            "act:like" -> act("like")
        }
        val a = last
        if (a == null) {
            // 12.12 службу запустили через startForegroundService, а трек к этому времени уже убрали: Android 8–11
            // всё равно требует startForeground — иначе через 5 секунд закрывает всю программу (вылет).
            // Становимся службой переднего плана на мгновение и сразу останавливаемся
            if (!fg) try {
                val n = notification(MediaArgs())
                if (Build.VERSION.SDK_INT >= 29) ServiceCompat.startForeground(this, ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK) else startForeground(ID, n)
            } catch (e: Throwable) { android.util.Log.w("PulsePlayback", "startForeground перед остановкой: $e") }
            halt(); return START_NOT_STICKY
        }
        refresh(a)
        return START_NOT_STICKY
    }

    /**
     * Сведения о треке — для всех мест, где Android и оболочки показывают музыку: шторка и быстрые настройки
     * (Android 11+), экран блокировки, «Now Bar» One UI 7+, «Суперостров» HyperOS, «Капсула» MagicOS, «Живые
     * оповещения» ColorOS, часы, машина. Все они берут данные из MediaSession: название, исполнитель, обложка,
     * длительность — из метаданных; кнопки (Android 13+) — из списка действий PlaybackState, а не из уведомления.
     */
    fun refresh(a: MediaArgs) {
        if (a.cover != coverUrl) { coverUrl = a.cover; cover = null; loadCover(a.cover) }
        val md = MediaMetadataCompat.Builder()
            .putString(MediaMetadataCompat.METADATA_KEY_TITLE, a.title)
            .putString(MediaMetadataCompat.METADATA_KEY_DISPLAY_TITLE, a.title)
            .putString(MediaMetadataCompat.METADATA_KEY_ARTIST, a.artist)
            .putString(MediaMetadataCompat.METADATA_KEY_DISPLAY_SUBTITLE, a.artist)
            .putString(MediaMetadataCompat.METADATA_KEY_ALBUM, a.album)
            .putLong(MediaMetadataCompat.METADATA_KEY_DURATION, if (a.duration > 0) (a.duration * 1000).toLong() else -1L)
        // адрес обложки — для плееров оболочек и машин, которые берут картинку по ссылке, а не из сессии
        if (a.cover.startsWith("https://")) {
            md.putString(MediaMetadataCompat.METADATA_KEY_ALBUM_ART_URI, a.cover)
            md.putString(MediaMetadataCompat.METADATA_KEY_ART_URI, a.cover)
            md.putString(MediaMetadataCompat.METADATA_KEY_DISPLAY_ICON_URI, a.cover)
        }
        cover?.let {
            md.putBitmap(MediaMetadataCompat.METADATA_KEY_ALBUM_ART, it)
            md.putBitmap(MediaMetadataCompat.METADATA_KEY_ART, it)
        }
        // номер трека (карточка vivo замечает новый трек по смене номера), сердце и режим повтора
        md.putString(MediaMetadataCompat.METADATA_KEY_MEDIA_ID, a.id.ifEmpty { (a.title + "|" + a.artist).hashCode().toString(16) })
        md.putRating(MediaMetadataCompat.METADATA_KEY_USER_RATING, RatingCompat.newHeartRating(a.liked))
        md.putLong(VIVO_SUPPORT, VIVO_EVENTS)
        md.putLong(VIVO_LOOP, if (a.shuffle) 3L else if (a.repeat == 2) 2L else 1L)
        // 12.12 метаданные с обложкой (картинки по ~1 МБ) уходят системе только когда трек или обложка сменились —
        // раньше уходили при каждой паузе, перемотке и смене состояния
        val mk = a.hasNext.toString() + a.title + "\u0001" + a.artist + "\u0001" + a.album + "\u0001" + a.duration + "\u0001" + (cover?.generationId ?: 0) + "\u0001" + a.liked + a.shuffle + a.repeat + a.id
        if (mk != metaKey) { metaKey = mk; session.setMetadata(md.build()) }
        session.setPlaybackState(PlaybackStateCompat.Builder()
            // 20.12 «Дальше» — только когда есть что играть дальше (иначе кнопка в шторке ничего не делала)
            .setActions(PlaybackStateCompat.ACTION_PLAY or PlaybackStateCompat.ACTION_PAUSE or PlaybackStateCompat.ACTION_PLAY_PAUSE or
                (if (a.hasNext) PlaybackStateCompat.ACTION_SKIP_TO_NEXT else 0L) or PlaybackStateCompat.ACTION_SKIP_TO_PREVIOUS or PlaybackStateCompat.ACTION_SEEK_TO or
                PlaybackStateCompat.ACTION_STOP)
            // место и момент, к которому оно относится: дальше полосу двигает сам Android. Звук догружается — скорость 0
            .setState(if (a.playing) PlaybackStateCompat.STATE_PLAYING else PlaybackStateCompat.STATE_PAUSED, (a.position * 1000).toLong(), if (a.moving) a.rate.toFloat() else 0f, a.at)
            // Android 13+ и оболочки рисуют эти две кнопки рядом с «назад / играть / дальше» — значками Пульса
            .addCustomAction(PlaybackStateCompat.CustomAction.Builder(A_SHUFFLE, if (a.shuffle) "Не перемешивать" else "Перемешать", if (a.shuffle) R.drawable.ic_pulse_shuffle_on else R.drawable.ic_pulse_shuffle).build())
            .addCustomAction(PlaybackStateCompat.CustomAction.Builder(A_LIKE, if (a.liked) "Убрать из любимого" else "В любимое", if (a.liked) R.drawable.ic_pulse_like_on else R.drawable.ic_pulse_like).build())
            .build())
        if (!session.isActive) session.isActive = true
        // уведомление — только когда изменилось видимое (иначе лишние перерисовки и ограничение частоты у Android)
        val key = a.title + "\u0001" + a.artist + "\u0001" + a.playing + "\u0001" + (cover?.generationId ?: 0) + "\u0001" + a.liked + a.shuffle
        if (key != shown || !fg) {
            shown = key
            val n = notification(a)
            try {
                if (Build.VERSION.SDK_INT >= 29) ServiceCompat.startForeground(this, ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
                else startForeground(ID, n)
                fg = true
            } catch (e: Throwable) {
                // Android 12+ не дал снова стать службой переднего плана из фона — показываем просто уведомление
                android.util.Log.w("PulsePlayback", "startForeground: $e")
                getSystemService(NotificationManager::class.java).notify(ID, n)
            }
        }
        main.removeCallbacks(pauseStop); main.removeCallbacks(releaseLater)
        if (a.playing) {
            // заиграло само собой, пока ждали конца звонка, — человек включил музыку: ждать больше нечего
            if (resumeOnGain) { resumeOnGain = false; lostInCall = false }
            hold(); askFocus()
        } else {
            main.postDelayed(releaseLater, 90_000L)
            // долгий разговор: плеер ждёт его конца, а не убирается через 30 минут
            if (!resumeOnGain) main.postDelayed(pauseStop, PAUSE_STOP_MS)
        }
    }

    private fun pi(code: Int, action: String): PendingIntent =
        PendingIntent.getService(this, code, Intent(this, PlaybackService::class.java).setAction(action).putExtra("k", KEY), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

    private fun notification(a: MediaArgs): Notification {
        val open = AppIcon.open(this)?.let {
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
            .setOngoing(a.playing)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            // кнопки для Android 10–12 и оболочек, которые берут их из уведомления (на 13+ — из PlaybackState)
            .addAction(NotificationCompat.Action(R.drawable.ic_pulse_prev, "Предыдущий трек", pi(11, "act:prev")))
            .addAction(NotificationCompat.Action(if (a.playing) R.drawable.ic_pulse_pause else R.drawable.ic_pulse_play, if (a.playing) "Пауза" else "Играть", pi(12, "act:toggle")))
            .addAction(NotificationCompat.Action(R.drawable.ic_pulse_next, "Следующий трек", pi(13, "act:next")))
            // в развёрнутом плеере (Android 10–12 и оболочки, которые рисуют само уведомление) — ещё две кнопки
            .addAction(NotificationCompat.Action(if (a.shuffle) R.drawable.ic_pulse_shuffle_on else R.drawable.ic_pulse_shuffle, if (a.shuffle) "Не перемешивать" else "Перемешать", pi(14, "act:shuffle")))
            .addAction(NotificationCompat.Action(if (a.liked) R.drawable.ic_pulse_like_on else R.drawable.ic_pulse_like, if (a.liked) "Убрать из любимого" else "В любимое", pi(15, "act:like")))
            .setStyle(androidx.media.app.NotificationCompat.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 1, 2))
            .build()
    }

    /** обложка — в фоне, только https; пришла — плеер в шторке обновляется */
    private fun loadCover(u: String) {
        val own = u.startsWith("pulsefile://c/") || u.startsWith("http://pulsefile.localhost/c/")   // своя музыка: картинка лежит на телефоне
        if (!own && !u.startsWith("https://")) return
        thread(name = "pulse-cover") {
            val bmp = try {
                // 13.12 обложка 1000×1000: сначала только размер, потом чтение с уменьшением в 2 раза — в памяти ~1 МБ, а не 4
                val bytes = if (own) java.io.File(PulseNative.artFile(u) ?: throw java.io.IOException("нет обложки")).readBytes() else {
                    val c = URL(u).openConnection() as HttpURLConnection
                    c.connectTimeout = 8000; c.readTimeout = 8000
                    c.inputStream.use { it.readBytes() }
                }
                val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size, o)
                var smp = 1; while (maxOf(o.outWidth, o.outHeight) / (smp * 2) >= 512) smp *= 2
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = smp })?.let { fit(it) }
            } catch (_: Throwable) { null }
            main.post { if (u == coverUrl && bmp != null) { cover = bmp; last?.let { if (running) { truth(it); refresh(it) } } } }
        }
    }

    /** обложка не больше 512×512: большие картинки система не передаёт в шторку (ошибка «слишком большая посылка») */
    private fun fit(b: Bitmap): Bitmap {
        val m = maxOf(b.width, b.height)
        return if (m <= 512) b else Bitmap.createScaledBitmap(b, b.width * 512 / m, b.height * 512 / m, true)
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
        if (held) return
        val am = am()
        val r = if (Build.VERSION.SDK_INT >= 26) {
            val q = focus ?: AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
                .setOnAudioFocusChangeListener(onFocus, main)
                .build()
            focus = q
            am.requestAudioFocus(q)
        } else {
            @Suppress("DEPRECATION")
            am.requestAudioFocus(onFocus, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN)
        }
        held = r == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
    }

    private fun dropFocus() {
        val am = getSystemService(Context.AUDIO_SERVICE) as AudioManager
        if (Build.VERSION.SDK_INT >= 26) focus?.let { am.abandonAudioFocusRequest(it) }
        else @Suppress("DEPRECATION") am.abandonAudioFocus(onFocus)
        focus = null; held = false
    }

    /** Пульс смахнули из недавних — музыка останавливается вместе с ним */
    override fun onTaskRemoved(rootIntent: Intent?) {
        if (!PulseNative.setPlaying(false)) act("pause")
        stopSelf()
        main.postDelayed({ android.os.Process.killProcess(android.os.Process.myPid()) }, 400)
    }

    override fun onDestroy() {
        running = false; started = false
        if (inst === this) inst = null
        fg = false
        main.removeCallbacks(pauseStop); main.removeCallbacks(releaseLater)
        release(); dropFocus(); unwatchCalls()
        try { unregisterReceiver(noisy) } catch (_: Throwable) {}
        session.isActive = false
        session.release()
        super.onDestroy()
    }
}
