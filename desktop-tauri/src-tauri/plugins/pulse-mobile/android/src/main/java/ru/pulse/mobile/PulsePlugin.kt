package ru.pulse.mobile

import android.app.Activity
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.view.KeyEvent
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.activity.result.ActivityResult
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File

@InvokeArg
class MediaArgs {
    var title: String = ""
    var artist: String = ""
    var album: String = ""
    var cover: String = ""
    var playing: Boolean = false
    var position: Double = 0.0
    // 22.12 звук играет движок (а не запасной <audio> окна) — «играет» и место служба берёт у него сама
    var engine: Boolean = false
    @Transient var moving: Boolean = false
    @Transient var rate: Double = 1.0
    @Transient var at: Long = 0L        // к какому моменту относится position (elapsedRealtime)
    var duration: Double = 0.0
    // 13.12 для кнопок «перемешать» и «в любимое» в шторке, на экране блокировки и в плеерах оболочек
    var shuffle: Boolean = false
    var repeat: Int = 0          // 0 — выкл, 1 — очередь, 2 — один трек
    var liked: Boolean = false
    var id: String = ""
    // 20.12 есть ли что играть дальше: без этого кнопка «Дальше» в шторке не показывается
    var hasNext: Boolean = true
}

@InvokeArg
class BarsArgs { var dark: Boolean = true }

@InvokeArg
class IconArgs { var id: String = "" }

@InvokeArg
class PicArgs { var name: String = ""; var data: String = ""; var share: Boolean = false }

/** своя музыка: folder — человек выбирает папку сам, иначе ищем все папки с музыкой */
@InvokeArg
class MusicArgs { var folder: Boolean = false }

@InvokeArg
class InstallArgs { var path: String = "" }

/** вход в аккаунт Пульса для уведомлений: пусто (session = "") — вышли из аккаунта */
@InvokeArg
class PushCfgArgs {
    var url: String = ""
    var session: String = ""
    var uid: String = ""
    var devId: String = ""
    var key: String = ""
    var on: Boolean = true
}

/** уведомление от окна программы (оно живо, но свёрнуто): t = msg | friend | spark | update | clear */
@InvokeArg
class NotifyArgs {
    var t: String = ""
    var uid: String = ""
    var name: String = ""
    var avatar: String = ""
    var id: Long = 0
    var text: String = ""
    var room: String = ""
    var st: String = ""
    var ver: String = ""
    var note: String = ""
    var f: Double = 0.0
}

/**
 * Связь окна Пульса с Android:
 *  • отступы экрана (строка состояния, полоска жестов, вырез камеры, клавиатура) — в окно как CSS-переменные;
 *  • системный крупный шрифт не растягивает вёрстку (размеры задаёт интерфейс);
 *  • значки строки состояния — светлые на тёмной теме и тёмные на белой;
 *  • плеер в шторке и на экране блокировки (PlaybackService), кнопки оттуда — обратно в окно;
 *  • установка скачанного обновления.
 */
@TauriPlugin(permissions = [
    Permission(strings = ["android.permission.READ_MEDIA_AUDIO"], alias = "music33"),
    Permission(strings = ["android.permission.READ_EXTERNAL_STORAGE"], alias = "music"),
])
class PulsePlugin(private val activity: Activity) : Plugin(activity) {
    private var web: WebView? = null
    private var ins = IntArray(5)   // сверху, справа, снизу, слева (dp), клавиатура (dp)

    companion object {
        @Volatile var instance: PulsePlugin? = null
        @Volatile private var guarded = false
    }

    override fun load(webView: WebView) {
        wv = webView
        crashGuard()
        // 13.12 проверка шторки в сборке (tools/android-smoke.py): запуск с --ez pulse_test_media true — интерфейс
        // сообщает о «треке» тем же путём, что плеер (navigator.mediaSession), и служба должна показать плеер в шторке
        if (activity.intent?.getBooleanExtra("pulse_test_media", false) == true) {
            // интерфейс может ещё загружаться (медленный эмулятор) — пробуем раз в 3 с, пока не ответит «ok» (до 10 раз)
            val js = "(function(){try{var ms=navigator.mediaSession;if(!ms||!window.pulse)return 'wait';ms.metadata=new MediaMetadata({title:'Проверка шторки',artist:'Пульс',album:'Тест',artwork:[]});ms.playbackState='playing';ms.setPositionState({duration:180,position:5,playbackRate:1});if(window.pulse.mediaExtra)window.pulse.mediaExtra({liked:true,shuffle:false,repeat:0,id:'test'});return 'ok'}catch(e){return 'ERR '+e}})()"
            var done = false
            for (k in 0 until 10) webView.postDelayed({
                if (!done) webView.evaluateJavascript(js) { r ->
                    android.util.Log.i("PulsePlugin", "проверка шторки (${k + 1}): $r")
                    if (r?.contains("ok") == true) done = true
                }
            }, 8000L + k * 3000L)
        }
        // 22.12 проверка звонков и полосы времени (tools/android-calls.py): --ez pulse_test_calls true. Играет движок, файл
        // кладёт проверка в папку программы; нет файла — ничего не происходит
        if (activity.intent?.getBooleanExtra("pulse_test_calls", false) == true) {
            val f = java.io.File(activity.getExternalFilesDir(null), "pulse-test.wav")
            if (f.exists()) {
                val js = "(function(){try{if(!window.pulse||!window.pulse.mediaExtra||!window.__TAURI__)return 'wait';if(window.__pt)return 'ok '+window.__pt;window.__pt='start';" +
                    "var I=window.__TAURI__.core.invoke,ms=navigator.mediaSession;(async function(){try{await I('local_add',{paths:['${f.path}']});var l;for(var i=0;i<20;i++){l=await I('local_list');l=(l&&(l.tracks||l.list))||l;if(l&&l.length)break;await new Promise(function(r){setTimeout(r,500)})}" +
                    "var t=l[0],id=String(t.file||t.id),u=t.url||('pulsefile://a/'+id);window.__pt='track '+JSON.stringify(t).slice(0,300);" +
                    "var v=await I('engine_create');await I('engine_open',{v:v,url:u,start:0});await I('engine_play',{v:v});await I('engine_neighbors',{v:v,cur:{url:u,id:'t1',meta:{}},next:null,prev:null,ahead:[],tok:null,q:null,st:''});" +
                    "ms.metadata=new MediaMetadata({title:'Звонки',artist:'Проверка',album:'',artwork:[]});window.pulse.mediaExtra({engine:true,id:'t1',hasNext:false});ms.playbackState='playing';ms.setPositionState({duration:600,position:0,playbackRate:1});" +
                    "var n=0;setInterval(async function(){var s=await I('engine_state',{v:v});window.__pt=JSON.stringify(s);n++;if(n%5===0)window.pulse.mediaExtra({liked:n%10===0})},2000)}catch(e){window.__pt='ERR '+e}})();return 'go'}catch(e){return 'ERR '+e}})()"
                val pz = java.io.File(activity.getExternalFilesDir(null), "pulse-test-pause")
                for (k in 0 until 200) webView.postDelayed({ if (pz.exists()) { pz.delete(); PlaybackService.testPause() }; webView.evaluateJavascript(js) { r -> android.util.Log.i("PulsePlugin", "проверка звонков: " + android.os.SystemClock.elapsedRealtime() + " " + r) } }, 8000L + k * 2000L)
            }
        }
        // 22.12 проверка обновления «по воздуху» при играющей музыке (tools/android-ota.py): --ez pulse_test_ota true. Файл проверки
        // встаёт в очередь обычного плеера и включается его же кнопкой, потом нажимается «Перезапустить» у скачанного обновления; нет файла — ничего не происходит
        if (activity.intent?.getBooleanExtra("pulse_test_ota", false) == true) {
            val f = java.io.File(activity.getExternalFilesDir(null), "pulse-test.wav")
            if (f.exists()) {
                val js = "(function(){try{if(!window.pulse||!window.__TAURI__)return 'wait';if(sessionStorage.__po==='2'){var u=[].slice.call(document.querySelectorAll('button')).filter(function(x){return /^Перезапустить/.test((x.textContent||'').trim())&&x.offsetWidth})[0];if(u){sessionStorage.__po='3';u.click();return 'restart'}return 'играет'}if(sessionStorage.__po==='3')return 'done';" +
                    "if(sessionStorage.__po==='1'){var b=[].slice.call(document.querySelectorAll('button')).filter(function(x){return /^(Играть|Слушать)$/.test(x.getAttribute('aria-label')||'')&&x.offsetWidth})[0];if(!b)return 'нет кнопки '+(localStorage.getItem('pulse.u.guest.session')||'').length;sessionStorage.__po='2';b.click();return 'play'}" +
                    "if(window.__po)return 'add';window.__po=1;var I=window.__TAURI__.core.invoke;(async function(){await I('local_add',{paths:['${f.path}']});var l;for(var i=0;i<20;i++){l=await I('local_list');l=(l&&(l.tracks||l.list))||l;if(l&&l.length)break;await new Promise(function(r){setTimeout(r,500)})}" +
                    "var r=l[0],t={id:'loc:'+r.file,title:'Проверка',artist:'Пульс',artists:[],cover:'',dur:600,local:{file:r.file,s:0,e:0}};sessionStorage.__po='1';window.addEventListener('pagehide',function(){localStorage.setItem('pulse.u.guest.session',JSON.stringify({acct:'guest',queue:[t],idx:0,src:'local',t:30,at:Date.now()}))});location.reload()})();return 'go'}catch(e){return 'ERR '+e}})()"
                for (k in 0 until 40) webView.postDelayed({ webView.evaluateJavascript(js) { r -> android.util.Log.i("PulsePlugin", "проверка обновления: $r") } }, 6000L + k * 1500L)
            }
        }
        // 01.01.2027 проверка заставки (tools/android-launch.py): --ei pulse_test_reload N — через N секунд интерфейс перезапускается, как после обновления
        activity.intent?.getIntExtra("pulse_test_reload", 0)?.takeIf { it in 5..120 }?.let { s -> webView.postDelayed({ android.util.Log.i("PulsePlugin", "проверка: перезапуск интерфейса"); webView.reload() }, s * 1000L) }
        // 14.12 проверка уведомлений в сборке (tools/android-smoke.py): --ez pulse_test_notify true — Пульс сворачивается и
        // показывает сообщение (текст — контрольное сообщение, расшифрованное на этом телефоне), заявку и обновление
        if (activity.intent?.getBooleanExtra("pulse_test_notify", false) == true) {
            webView.postDelayed({
                activity.moveTaskToBack(true)
                Thread {
                    Thread.sleep(2000)
                    val c = activity.applicationContext
                    Notifier.foreground = false
                    val text = Chat.selfTest()
                    android.util.Log.i("PulsePlugin", "проверка уведомлений: расшифровано «$text»")
                    Notifier.message(c, org.json.JSONObject().put("uid", "test1").put("name", "Алекс").put("id", 1).put("text", "Скинь тот трек, который вчера играл"))
                    Notifier.message(c, org.json.JSONObject().put("uid", "test1").put("name", "Алекс").put("id", 2).put("text", text))
                    Notifier.friend(c, org.json.JSONObject().put("uid", "test2").put("name", "Маша"))
                    Notifier.update(c, "avail", "0.66.0", "Проверка уведомления об обновлении")
                    android.util.Log.i("PulsePlugin", "проверка уведомлений: показаны")
                }.start()
            }, 7000)
        }
        // «Назад» (кнопка и жест): сначала спрашиваем интерфейс — он закроет меню, плеер, очередь или вернёт на
        // прошлую страницу; если закрывать нечего — сворачиваем Пульс, а не закрываем (музыка играет дальше).
        // Раньше «Назад» листал историю WebView — после входа можно было попасть обратно на страницу Яндекса
        webView.setOnKeyListener { _, code, ev ->
            if (code != KeyEvent.KEYCODE_BACK) return@setOnKeyListener false
            if (ev.action == KeyEvent.ACTION_UP) back()
            true
        }
        (activity as? ComponentActivity)?.let { ca ->
            ca.onBackPressedDispatcher.addCallback(ca, object : OnBackPressedCallback(true) { override fun handleOnBackPressed() { back() } })
        }
        instance = this
        web = webView
        PulseNative.load()
        webView.settings.textZoom = 100
        webView.settings.mediaPlaybackRequiresUserGesture = false   // звук заставки идёт до первого касания
        // музыка в фоне: очередь треков ведёт интерфейс (JS) — пусть его процесс не считается «фоновым и неважным»,
        // когда экран выключен или открыто другое приложение (иначе Android может приостановить или выгрузить его)
        // 22.12 ползунок прокрутки: страница занимает всё окно, поэтому Android рисует его сам — серый и толстый.
        // Делаем вдвое тоньше и намного темнее (как в программе для компьютера, 00-base.css)
        try {
            val dp = activity.resources.displayMetrics.density
            webView.scrollBarSize = (2 * dp).toInt().coerceAtLeast(2)
            if (Build.VERSION.SDK_INT >= 29) webView.verticalScrollbarThumbDrawable = android.graphics.drawable.GradientDrawable().apply { setColor(0xFF2C2C31.toInt()); cornerRadius = dp }
        } catch (_: Throwable) {}
        try { webView.setRendererPriorityPolicy(WebView.RENDERER_PRIORITY_IMPORTANT, false) } catch (_: Throwable) {}
        val w = activity.window
        WindowCompat.setDecorFitsSystemWindows(w, false)
        @Suppress("DEPRECATION")
        run { w.statusBarColor = Color.TRANSPARENT; w.navigationBarColor = Color.TRANSPARENT }
        if (Build.VERSION.SDK_INT >= 29) { w.isNavigationBarContrastEnforced = false; w.isStatusBarContrastEnforced = false }
        if (Build.VERSION.SDK_INT >= 28) {
            w.attributes = w.attributes.apply { layoutInDisplayCutoutMode = android.view.WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES }
        }
        setBars(true)
        fastScreen()
        // при возврате в приложение просьба о частоте экрана повторяется (оболочка могла сбросить её, пока Пульс был свёрнут)
        (activity as? ComponentActivity)?.lifecycle?.addObserver(androidx.lifecycle.LifecycleEventObserver { _, e ->
            if (e == androidx.lifecycle.Lifecycle.Event.ON_RESUME) fastScreen()
            // уведомления о сообщениях, заявках и обновлениях — только когда Пульс не на экране
            if (e == androidx.lifecycle.Lifecycle.Event.ON_START) { Notifier.foreground = true; Thread { try { Push.ensure(activity.applicationContext) } catch (_: Throwable) {} }.start() }
            if (e == androidx.lifecycle.Lifecycle.Event.ON_STOP) { Notifier.foreground = false; if (!activity.isChangingConfigurations) AppIcon.apply(activity) }
        })
        // проверка в сборке (tools/android-icon.py): --es pulse_test_icon st-vinil — то же, что выбор в настройках
        activity.intent?.getStringExtra("pulse_test_icon")?.let { id -> webView.postDelayed({ android.util.Log.i("PulsePlugin", "выбор значка: " + AppIcon.want(activity, id)) }, 9000) }
        AppIcon.recents(activity)
        Notifier.foreground = true
        Notifier.channels(activity.applicationContext)
        UpdateJob.schedule(activity.applicationContext)
        Thread { try { Push.register(activity.applicationContext) } catch (_: Throwable) {} }.start()
        activity.intent?.let { opened(it) }
        ViewCompat.setOnApplyWindowInsetsListener(webView) { _, wi ->
            val d = activity.resources.displayMetrics.density
            // строка состояния и полоска жестов — даже когда они спрятаны (полный экран, жест сверху): иначе кнопки
            // интерфейса то оказываются под часами и значками, то нет
            val v = wi.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
            val h = wi.getInsetsIgnoringVisibility(WindowInsetsCompat.Type.systemBars())
            val b = androidx.core.graphics.Insets.max(v, h)
            val k = wi.getInsets(WindowInsetsCompat.Type.ime())
            val n = intArrayOf((b.top / d).toInt(), (b.right / d).toInt(), (b.bottom / d).toInt(), (b.left / d).toInt(), (maxOf(0, k.bottom - b.bottom) / d).toInt())
            if (!n.contentEquals(ins)) { ins = n; android.util.Log.i("PulsePlugin", "отступы " + n.joinToString(",")); pushInsets() }
            wi
        }
        ViewCompat.requestApplyInsets(webView)
    }

    /** открыли Пульс нажатием на уведомление — передаём интерфейсу, куда перейти (он может ещё загружаться) */
    override fun onNewIntent(intent: Intent) { opened(intent) }
    private fun opened(intent: Intent) {
        val raw = intent.getStringExtra(Notifier.EXTRA_OPEN) ?: return
        intent.removeExtra(Notifier.EXTRA_OPEN)
        // 01.01 активность открыта наружу: экстру мог подложить кто угодно. Разбираем как JSON и сериализуем заново —
        // валидный JSON это безопасный JS-литерал с экранированными строками; мусор не подставляем
        val what = try { org.json.JSONObject(raw).toString() } catch (_: Throwable) { return }
        val w = wv ?: return
        val js = "(function(){try{return !!(window.__pulseOpenNotif&&window.__pulseOpenNotif($what))}catch(e){return false}})()"
        var done = false
        for (k in 0 until 20) w.postDelayed({ if (!done) w.evaluateJavascript(js) { r -> if (r == "true") done = true } }, 300L + k * 1000L)
    }

    private fun pushInsets() {
        val i = ins
        js("window.__pulseInsets&&window.__pulseInsets(${i[0]},${i[1]},${i[2]},${i[3]},${i[4]})")
    }

    fun js(code: String) {
        activity.runOnUiThread { try { web?.evaluateJavascript(code, null) } catch (_: Throwable) {} }
    }

    /** кнопка из шторки, с экрана блокировки, наушников или часов → окно (обработчики navigator.mediaSession) */
    fun sendMedia(action: String, arg: Double? = null) {
        val a = action.replace("'", "")
        js("window.__pulseMedia&&window.__pulseMedia('$a'${if (arg != null) ",$arg" else ""})")
    }

    private fun setBars(dark: Boolean) {
        activity.runOnUiThread {
            val c = WindowInsetsControllerCompat(activity.window, activity.window.decorView)
            c.isAppearanceLightStatusBars = !dark
            c.isAppearanceLightNavigationBars = !dark
            // 13.12 подложка окна и WebView — цвета темы. По умолчанию она белая: в кадр, где видеокарта ещё не успела
            // дорисовать новый слой (смена фона в большом плеере, открытие экранов), просвечивало белое — «моргание»
            val bg = if (dark) Color.rgb(10, 10, 10) else Color.WHITE
            // 01.01.2027 системная картинка запуска (Android 12+): ровный фон темы без значка — дальше сразу наша заставка. Система запоминает выбор до следующего запуска
            if (Build.VERSION.SDK_INT >= 31) try { activity.splashScreen.setSplashScreenTheme(if (dark) R.style.PulseSplashDark else R.style.PulseSplashLight) } catch (_: Throwable) {}
            try { web?.setBackgroundColor(bg); activity.window.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(bg)) } catch (_: Throwable) {}
        }
    }

    // 13.12 частота экрана: просим у системы самый быстрый режим при текущем разрешении (90, 120, 144, 165 Гц…).
    // Без просьбы многие оболочки держат приложения на WebView на 60 Гц — анимации, живой текст и прокрутка
    // идут с той частотой, что разрешила система. Оболочка может ограничить частоту для приложения в своих
    // настройках — тогда просьба не поможет, и это видно в журнале («экран: …»)
    private fun fastScreen() {
        activity.runOnUiThread {
            try {
                @Suppress("DEPRECATION")
                val d = (if (Build.VERSION.SDK_INT >= 30) activity.display else activity.windowManager.defaultDisplay) ?: return@runOnUiThread
                val cur = d.mode
                val all = d.supportedModes
                val best = all.filter { it.physicalWidth == cur.physicalWidth && it.physicalHeight == cur.physicalHeight }
                    .maxByOrNull { it.refreshRate } ?: return@runOnUiThread
                val w = activity.window
                if (w.attributes.preferredDisplayModeId != best.modeId) {
                    w.attributes = w.attributes.apply { preferredDisplayModeId = best.modeId; preferredRefreshRate = best.refreshRate }
                }
                // Android 15+: WebView сам голосует за частоту кадров — просим высокую категорию, пока окно на экране
                if (Build.VERSION.SDK_INT >= 35) try {
                    val cat = android.view.View::class.java.getField("REQUESTED_FRAME_RATE_CATEGORY_HIGH").getFloat(null)
                    android.view.View::class.java.getMethod("setRequestedFrameRate", java.lang.Float.TYPE).invoke(web, cat)
                } catch (_: Throwable) {}
                val hz = all.map { Math.round(it.refreshRate) }.distinct().sorted().joinToString("/")
                android.util.Log.i("PulsePlugin", "экран: сейчас ${Math.round(cur.refreshRate)} Гц, умеет $hz, просим ${Math.round(best.refreshRate)} Гц")
                lastHz = "сейчас ${Math.round(cur.refreshRate)} Гц, умеет $hz, просим ${Math.round(best.refreshRate)} Гц"
            } catch (e: Throwable) { android.util.Log.w("PulsePlugin", "частота экрана: $e") }
        }
    }
    @Volatile private var lastHz = ""

    private var wv: WebView? = null
    private var backAt = 0L

    private fun back() {
        val now = System.currentTimeMillis(); if (now - backAt < 250) return; backAt = now   // клавиша и диспетчер — один раз
        val w = wv ?: run { activity.moveTaskToBack(true); return }
        w.evaluateJavascript("(function(){try{return !!(window.__pulseBack&&window.__pulseBack())}catch(e){return false}})()") { r ->
            if (r != "true") activity.moveTaskToBack(true)
        }
    }

    /** 12.12 вылет Kotlin/Java (служба, плагин, WebView): записываем, где упало, и отдаём дальше системе.
     *  При следующем запуске интерфейс забирает запись командой crash и кладёт в «журнал звука» */
    private fun crashGuard() {
        if (guarded) return
        guarded = true
        val f = File(activity.filesDir, "pulse-crash.txt")
        val prev = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { t, e ->
            try {
                val st = android.util.Log.getStackTraceString(e).lines().map { it.trim() }.filter { it.isNotEmpty() }.take(14).joinToString(" | ")
                f.writeText(java.text.SimpleDateFormat("dd.MM HH:mm:ss", java.util.Locale.US).format(java.util.Date()) + " · поток " + t.name + " · " + st.take(1800))
            } catch (_: Throwable) {}
            prev?.uncaughtException(t, e)
        }
    }

    /** прошлый вылет: запись Kotlin (если была) и, на Android 11+, причина, по которой система закрыла программу */
    @Command
    fun crash(invoke: Invoke) {
        val o = JSObject()
        try {
            val f = File(activity.filesDir, "pulse-crash.txt")
            if (f.isFile) { o.put("kt", f.readText().take(2000)); f.delete() }
        } catch (_: Throwable) {}
        if (Build.VERSION.SDK_INT >= 30) try {
            val am = activity.getSystemService(android.app.ActivityManager::class.java)
            am.getHistoricalProcessExitReasons(activity.packageName, 0, 1).firstOrNull()?.let { x ->
                val why = when (x.reason) {
                    android.app.ApplicationExitInfo.REASON_CRASH -> "вылет (Java/Kotlin)"
                    android.app.ApplicationExitInfo.REASON_CRASH_NATIVE -> "вылет (машинный код)"
                    android.app.ApplicationExitInfo.REASON_ANR -> "не отвечала (ANR)"
                    android.app.ApplicationExitInfo.REASON_LOW_MEMORY -> "системе не хватило памяти"
                    android.app.ApplicationExitInfo.REASON_SIGNALED -> "закрыта сигналом"
                    android.app.ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE -> "слишком много ресурсов"
                    android.app.ApplicationExitInfo.REASON_USER_REQUESTED -> "закрыл человек"
                    android.app.ApplicationExitInfo.REASON_USER_STOPPED -> "остановлена в настройках"
                    android.app.ApplicationExitInfo.REASON_EXIT_SELF -> "закрылась сама"
                    android.app.ApplicationExitInfo.REASON_DEPENDENCY_DIED -> "упал зависимый процесс"
                    android.app.ApplicationExitInfo.REASON_PERMISSION_CHANGE -> "изменили разрешения"
                    else -> "причина " + x.reason
                }
                o.put("exit", why + (if (x.description.isNullOrEmpty()) "" else " · " + x.description!!.take(200)))
                o.put("exitAt", x.timestamp)
                o.put("pss", x.pss)
            }
            // 21.12 диагностика: последние записи о закрытых процессах — какой именно процесс (основной или изолированный
            // рендерер WebView), его номер, важность на момент закрытия и код причины
            val imp = { n: Int -> n.toString() + when {
                n <= 100 -> " (на экране)"; n <= 125 -> " (служба на переднем плане)"; n <= 200 -> " (видимый)"; n <= 230 -> " (заметный)"
                n <= 300 -> " (служба)"; n <= 400 -> " (в кэше)"; else -> "" } }
            o.put("exits", am.getHistoricalProcessExitReasons(activity.packageName, 0, 4).joinToString(" || ") { x ->
                "процесс " + x.processName + " · pid " + x.pid + " · важность " + imp(x.importance) + " · причина " + x.reason +
                " · статус " + x.status + " · " + java.text.SimpleDateFormat("HH:mm:ss", java.util.Locale.US).format(java.util.Date(x.timestamp)) +
                (if (x.description.isNullOrEmpty()) "" else " · " + x.description!!.take(80)) })
        } catch (_: Throwable) {}
        invoke.resolve(o)
    }

    @Command
    fun state(invoke: Invoke) {
        // интерфейс загрузился: история WebView больше не нужна (страницы входа в Яндекс — в прошлом)
        activity.runOnUiThread { try { wv?.clearHistory() } catch (_: Throwable) {} }
        val o = JSObject()
        o.put("top", ins[0]); o.put("right", ins[1]); o.put("bottom", ins[2]); o.put("left", ins[3]); o.put("kb", ins[4])
        o.put("sdk", Build.VERSION.SDK_INT)
        // 21.12 имя телефона для «играет на другом устройстве»: как в настройках («Об устройстве»), иначе производитель и модель
        val dn = (try { android.provider.Settings.Global.getString(activity.contentResolver, "device_name") } catch (_: Throwable) { null })?.trim()?.takeIf { it.isNotEmpty() }
            ?: (Build.MANUFACTURER.replaceFirstChar { it.uppercase() } + " " + Build.MODEL)
        o.put("devName", dn)
        try { Vault.update(activity) { it.put("devName", dn) } } catch (_: Throwable) {}
        o.put("hz", lastHz)
        o.put("night", (activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES)
        invoke.resolve(o)
    }

    /** 23.12 значок программы: пустой id — какой выбран; ok = false — эта сборка менять значок не умеет */
    @Command
    fun appicon(invoke: Invoke) {
        val a = invoke.parseArgs(IconArgs::class.java)
        val o = JSObject()
        o.put("ok", if (a.id.isEmpty()) AppIcon.has(activity) else AppIcon.want(activity, a.id))
        o.put("id", AppIcon.get(activity))
        invoke.resolve(o)
    }

    /** 01.01 куда идёт звук: список выходов и какой играет; об изменениях окно узнаёт само (window.__pulseOuts) */
    @Command
    fun outs(invoke: Invoke) {
        val c = activity.applicationContext
        try {
            activity.runOnUiThread { Outs.watch(c) { s -> instance?.js("window.__pulseOuts&&window.__pulseOuts($s)") } }
            val o = JSObject(); o.put("s", Outs.json(c).toString()); invoke.resolve(o)
        } catch (e: Throwable) { invoke.reject(e.message ?: "нет списка устройств") }
    }

    /** 01.01.2027 звук заставки: ok — только если телефон сейчас молчит. Играет музыка (наша или чужая), идёт звонок, включён
     *  беззвучный режим, вибрация или «не беспокоить» — нет. Не смогли узнать — тоже нет: лучше тишина, чем звук поверх музыки */
    @Command
    fun quiet(invoke: Invoke) {
        val o = JSObject()
        try {
            val am = activity.getSystemService(android.content.Context.AUDIO_SERVICE) as android.media.AudioManager
            val nm = activity.getSystemService(android.content.Context.NOTIFICATION_SERVICE) as android.app.NotificationManager
            val music = !QuietStart.silent() || PlaybackService.sounding
            val ring = am.ringerMode == android.media.AudioManager.RINGER_MODE_NORMAL
            val call = am.mode != android.media.AudioManager.MODE_NORMAL
            val dnd = nm.currentInterruptionFilter.let { it != android.app.NotificationManager.INTERRUPTION_FILTER_ALL && it != android.app.NotificationManager.INTERRUPTION_FILTER_UNKNOWN }
            o.put("ok", !music && ring && !call && !dnd); o.put("music", music); o.put("ring", ring); o.put("call", call); o.put("dnd", dnd)
            android.util.Log.i("PulsePlugin", "звук заставки: $o; " + QuietStart.say())
        } catch (e: Throwable) { o.put("ok", false); o.put("err", e.message ?: "?") }
        invoke.resolve(o)
    }

    /** настройки Bluetooth телефона */
    @Command
    fun btset(invoke: Invoke) {
        try { activity.startActivity(Intent(Settings.ACTION_BLUETOOTH_SETTINGS)); invoke.resolve() }
        catch (e: Throwable) { invoke.reject(e.message ?: "настройки не открылись") }
    }

    @Command
    fun bars(invoke: Invoke) {
        val a = invoke.parseArgs(BarsArgs::class.java)
        setBars(a.dark)
        invoke.resolve()
    }

    @Command
    fun media(invoke: Invoke) {
        val a = invoke.parseArgs(MediaArgs::class.java)
        if (a.playing) askNotify()
        try { PlaybackService.update(activity.applicationContext, a); invoke.resolve() }
        catch (e: Throwable) { invoke.reject(e.message ?: "служба не запустилась") }
    }

    /** 13.12 Android 13+: разрешение на уведомления спрашиваем один раз — при первом запуске музыки, когда человек
     *  сам нажал «Играть» и понятно, зачем оно. Плеер в шторке и на экране блокировки от него не зависит (уведомления
     *  медиасессии Android показывает и без него), но без разрешения служба воспроизведения не видна в шторке
     *  на части оболочек. Отказ не повторяем — дальше человек решает сам в настройках */
    private fun askNotify() {
        if (Build.VERSION.SDK_INT < 33) return
        val perm = "android.permission.POST_NOTIFICATIONS"
        if (androidx.core.content.ContextCompat.checkSelfPermission(activity, perm) == android.content.pm.PackageManager.PERMISSION_GRANTED) return
        val sp = activity.getSharedPreferences("pulse", android.content.Context.MODE_PRIVATE)
        if (sp.getBoolean("askedNotify", false)) return
        sp.edit().putBoolean("askedNotify", true).apply()
        activity.runOnUiThread { try { androidx.core.app.ActivityCompat.requestPermissions(activity, arrayOf(perm), 7101) } catch (_: Throwable) {} }
    }

    /** 14.12 интерфейс передаёт вход в аккаунт Пульса — уведомлениям, когда окна нет (ответ из шторки, Firebase) */
    @Command
    fun pushcfg(invoke: Invoke) {
        val a = invoke.parseArgs(PushCfgArgs::class.java)
        val ctx = activity.applicationContext
        Thread {
            try {
                if (a.session.isEmpty()) {
                    if (Vault.ready(ctx)) Push.unregister(ctx)
                    Vault.put(ctx, org.json.JSONObject())
                } else {
                    Vault.update(ctx) { o -> o.put("url", a.url).put("session", a.session).put("uid", a.uid).put("devId", a.devId).put("key", a.key).put("on", a.on) }
                    // настройки Firebase — с сервера Пульса (их нет в программе); нет — уведомления только от живого окна
                    try { Chat.call(ctx, "config", null, 8000).optJSONObject("fcm")?.let { f -> Vault.update(ctx) { it.put("fcm", f) } } } catch (_: Throwable) {}
                    if (a.on) Push.register(ctx) else Push.unregister(ctx)
                }
                val r = JSObject(); r.put("fcm", Vault.get(ctx).optJSONObject("fcm") != null); invoke.resolve(r)
            } catch (e: Throwable) { invoke.reject(e.message ?: "не сохранилось") }
        }.start()
        if (a.session.isNotEmpty() && a.on) askNotify()
    }

    @Command
    fun notifyshow(invoke: Invoke) {
        val a = invoke.parseArgs(NotifyArgs::class.java)
        val ctx = activity.applicationContext
        Thread {
            try {
                val o = org.json.JSONObject().put("uid", a.uid).put("name", a.name).put("avatar", a.avatar).put("id", a.id).put("text", a.text).put("room", a.room).put("ts", System.currentTimeMillis())
                when (a.t) {
                    "msg" -> Notifier.message(ctx, o)
                    "friend" -> Notifier.friend(ctx, o)
                    "spark" -> Notifier.spark(ctx, o)
                    "update" -> Notifier.update(ctx, a.st.ifEmpty { "avail" }, a.ver, a.note, a.f)
                    "clear" -> if (a.uid.isNotEmpty()) Notifier.clearChat(ctx, a.uid)
                }
            } catch (e: Throwable) { android.util.Log.w("PulseNotify", "уведомление: $e") }
        }.start()
        invoke.resolve()
    }

    @Command
    fun stop(invoke: Invoke) {
        PlaybackService.stop(activity.applicationContext)
        invoke.resolve()
    }

    /** 24.12 «Поделиться картинкой»: системное окно «Поделиться» или сохранение в галерею (Картинки → Пульс) */
    @Command
    fun pic(invoke: Invoke) {
        val a = invoke.parseArgs(PicArgs::class.java)
        try {
            val b = android.util.Base64.decode(a.data, android.util.Base64.DEFAULT)
            if (b.isEmpty() || b.size > 20 * 1024 * 1024) { invoke.reject("картинка пустая или слишком большая"); return }
            val name = a.name.filter { it.isLetterOrDigit() || it in " -_.,()" }.trim().take(80).ifEmpty { "Пульс" } + ".jpg"
            val o = JSObject()
            if (!a.share && Build.VERSION.SDK_INT >= 29) {
                val cr = activity.contentResolver
                val v = android.content.ContentValues().apply {
                    put(android.provider.MediaStore.Images.Media.DISPLAY_NAME, name)
                    put(android.provider.MediaStore.Images.Media.MIME_TYPE, "image/jpeg")
                    put(android.provider.MediaStore.Images.Media.RELATIVE_PATH, android.os.Environment.DIRECTORY_PICTURES + "/Пульс")
                }
                val u = cr.insert(android.provider.MediaStore.Images.Media.EXTERNAL_CONTENT_URI, v) ?: throw java.io.IOException("галерея недоступна")
                (cr.openOutputStream(u) ?: throw java.io.IOException("галерея недоступна")).use { it.write(b) }
                o.put("saved", true); invoke.resolve(o); return
            }
            // Android 8–9: запись в галерею требует отдельного разрешения — там сохраняют через «Поделиться»
            val dir = File(activity.cacheDir, "update").apply { mkdirs() }
            val f = File(dir, "pulse-pic.jpg"); f.writeBytes(b)
            val uri = FileProvider.getUriForFile(activity, activity.packageName + ".pulse.files", f)
            val i = Intent(Intent.ACTION_SEND).setType("image/jpeg").putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            i.clipData = android.content.ClipData.newRawUri(name, uri)
            activity.startActivity(Intent.createChooser(i, "Поделиться"))
            o.put("shared", true); invoke.resolve(o)
        } catch (e: Throwable) { invoke.reject(e.message ?: "не получилось") }
    }

    // ——— 24.12 своя музыка с телефона (Пульс Studio) ———
    // Android отдаёт программе только звуковые файлы и только после разрешения. Окно получает список папок, дальше их
    // разбирает та же библиотека, что на компьютере (library.rs)
    private fun canMusic(): Boolean {
        val p = if (Build.VERSION.SDK_INT >= 33) "android.permission.READ_MEDIA_AUDIO" else "android.permission.READ_EXTERNAL_STORAGE"
        return androidx.core.content.ContextCompat.checkSelfPermission(activity, p) == android.content.pm.PackageManager.PERMISSION_GRANTED
    }
    @Command
    fun music(invoke: Invoke) {
        if (canMusic()) { musicGo(invoke); return }
        requestPermissionForAlias(if (Build.VERSION.SDK_INT >= 33) "music33" else "music", invoke, "musicAsked")
    }
    @PermissionCallback
    private fun musicAsked(invoke: Invoke) {
        if (canMusic()) { musicGo(invoke); return }
        val p = if (Build.VERSION.SDK_INT >= 33) "android.permission.READ_MEDIA_AUDIO" else "android.permission.READ_EXTERNAL_STORAGE"
        // Android больше не спрашивает (дважды отказали) — открываем страницу Пульса в настройках
        val never = !androidx.core.app.ActivityCompat.shouldShowRequestPermissionRationale(activity, p)
        if (never) try { activity.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:" + activity.packageName))) } catch (_: Throwable) {}
        invoke.resolve(JSObject().apply { put("denied", true); put("settings", never) })
    }
    private fun musicGo(invoke: Invoke) {
        try {
            if (invoke.parseArgs(MusicArgs::class.java).folder) {
                startActivityForResult(invoke, Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), "musicFolder"); return
            }
        } catch (e: Throwable) { invoke.reject(e.message ?: "выбор папки недоступен"); return }
        Thread {
            try { invoke.resolve(JSObject().apply { put("paths", org.json.JSONArray(musicDirs())) }) } catch (e: Throwable) { invoke.reject(e.message ?: "музыка не нашлась") }
        }.start()
    }
    /** папки, где лежит музыка (без рингтонов и голосовых); вложенные входят в свою верхнюю папку */
    private fun musicDirs(): List<String> {
        val m = android.provider.MediaStore.Audio.Media.EXTERNAL_CONTENT_URI
        @Suppress("DEPRECATION") val col = android.provider.MediaStore.Audio.Media.DATA
        val dirs = java.util.TreeSet<String>(); val single = ArrayList<String>()
        activity.contentResolver.query(m, arrayOf(col), "is_music != 0 AND duration >= 30000", null, null)?.use { c ->
            while (c.moveToNext()) {
                val f = File(c.getString(0) ?: continue); val d = f.parent ?: continue
                // файлы прямо в корне памяти берём по одному: иначе пришлось бы разбирать весь телефон
                if (Regex("/storage/(emulated/\\d+|[^/]+)").matches(d)) single.add(f.path) else dirs.add(d)
            }
        }
        val out = ArrayList<String>()
        for (d in dirs) if (out.none { d == it || d.startsWith("$it/") }) out.add(d)
        return out + single.take(100)
    }
    @ActivityCallback
    private fun musicFolder(invoke: Invoke, result: ActivityResult) {
        val u = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || u == null) { invoke.resolve(JSObject().apply { put("paths", org.json.JSONArray()) }); return }
        val id = try { android.provider.DocumentsContract.getTreeDocumentId(u) } catch (_: Throwable) { "" }
        val v = id.substringBefore(':', ""); val rest = id.substringAfter(':', "").trim('/')
        val root = if (v == "primary") @Suppress("DEPRECATION") android.os.Environment.getExternalStorageDirectory().path else if (v == "home") @Suppress("DEPRECATION") android.os.Environment.getExternalStorageDirectory().path + "/Documents" else "/storage/$v"
        val f = File(if (rest.isEmpty()) root else "$root/$rest")
        // облачные диски и чужие хранилища настоящих файлов не дают
        if (u.authority != "com.android.externalstorage.documents" || v.isEmpty() || !f.isDirectory) { invoke.resolve(JSObject().apply { put("foreign", true) }); return }
        invoke.resolve(JSObject().apply { put("paths", org.json.JSONArray(listOf(f.path))) })
    }

    /** установщик Android для скачанного и проверенного обновления (подтверждает человек — так устроен Android) */
    @Command
    fun install(invoke: Invoke) {
        val a = invoke.parseArgs(InstallArgs::class.java)
        val f = File(a.path)
        val dir = File(activity.cacheDir, "update")
        if (!f.isFile || f.parentFile?.canonicalPath != dir.canonicalPath) { invoke.reject("файл обновления не найден"); return }
        val o = JSObject()
        if (Build.VERSION.SDK_INT >= 26 && !activity.packageManager.canRequestPackageInstalls()) {
            // первый раз Android просит разрешить Пульсу устанавливать приложения
            activity.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + activity.packageName)))
            o.put("allow", true)
            invoke.resolve(o)
            return
        }
        val uri = FileProvider.getUriForFile(activity, activity.packageName + ".pulse.files", f)
        val i = Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/vnd.android.package-archive")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        activity.startActivity(i)
        o.put("ok", true)
        invoke.resolve(o)
    }
}
