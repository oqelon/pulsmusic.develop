package ru.pulse.mobile

import android.util.Log

/**
 * 20.12 Прямая связь с движком Пульса (Rust, src-tauri/src/native.rs) — без окна.
 * Кнопки «Дальше / Назад» из шторки, с экрана блокировки, наушников и часов движок выполняет сам: соседей по очереди
 * ему заранее присылает окно. О смене трека (конец трека или кнопка) движок сообщает сюда — служба сразу обновляет
 * шторку, даже если окно в свёрнутом приложении стоит.
 */
object PulseNative {
    @Volatile private var ready = false

    @JvmStatic external fun init()
    @JvmStatic external fun skip(dir: Int): Boolean
    @JvmStatic external fun play(on: Boolean): Boolean
    @JvmStatic external fun seek(t: Double): Boolean
    @JvmStatic external fun state(): DoubleArray?
    @JvmStatic external fun art(id: String): String?

    /** библиотеку движка уже загрузила сама программа; связь включается один раз */
    fun load() {
        if (ready) return
        try { init(); ready = true } catch (e: Throwable) { Log.w("PulseNative", "нет связи с движком: $e") }
    }

    /** true — движок переключил сам; false — соседа нет (конец очереди, Стопка ещё подбирает): решает окно */
    fun skipTo(dir: Int): Boolean {
        load()
        if (!ready) return false
        return try { skip(dir) } catch (e: Throwable) { Log.w("PulseNative", "skip: $e"); false }
    }

    /** 22.12 играть / пауза и перемотка — движку напрямую; false — нечего (решает окно) */
    fun setPlaying(on: Boolean): Boolean { load(); return ready && try { play(on) } catch (e: Throwable) { Log.w("PulseNative", "play: $e"); false } }
    fun seekTo(t: Double): Boolean { load(); return ready && try { seek(t) } catch (e: Throwable) { Log.w("PulseNative", "seek: $e"); false } }
    /** [играет, звук идёт, загружен, место, длительность, скорость] — прямо сейчас; null — движок не играл */
    fun now(): DoubleArray? { load(); return if (!ready) null else try { state() } catch (e: Throwable) { Log.w("PulseNative", "state: $e"); null } }

    /** файл обложки своей музыки по адресу pulsefile://c/<номер> */
    fun artFile(u: String): String? { load(); return if (!ready) null else try { art(u.substringAfterLast("/c/").substringBefore('?')) } catch (e: Throwable) { Log.w("PulseNative", "art: $e"); null } }

    /** вызывает движок: играет / пауза / догружается / перемотка — системный плеер берёт точное место */
    @JvmStatic fun onState() { try { PlaybackService.engineChanged() } catch (e: Throwable) { Log.w("PulseNative", "onState: $e") } }

    /** вызывает движок (из своего потока): {"dir":1,"by":"auto","url":"…","meta":{title, artist, album, cover, dur, id}} */
    @JvmStatic fun onAdvance(json: String) {
        try { PlaybackService.advanced(json) } catch (e: Throwable) { Log.w("PulseNative", "onAdvance: $e") }
    }
}
