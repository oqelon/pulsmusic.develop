package ru.pulse.mobile

import android.util.Log

/**
 * 20.12 Прямая связь с движком «Пульса» (Rust, src-tauri/src/native.rs) — без окна.
 * Кнопки «Дальше / Назад» из шторки, с экрана блокировки, наушников и часов движок выполняет сам: соседей по очереди
 * ему заранее присылает окно. О смене трека (конец трека или кнопка) движок сообщает сюда — служба сразу обновляет
 * шторку, даже если окно в свёрнутом приложении стоит.
 */
object PulseNative {
    @Volatile private var ready = false

    @JvmStatic external fun init()
    @JvmStatic external fun skip(dir: Int): Boolean

    /** библиотеку движка уже загрузила сама программа; связь включается один раз */
    fun load() {
        if (ready) return
        try { init(); ready = true } catch (e: Throwable) { Log.w("PulseNative", "нет связи с движком: $e") }
    }

    /** true — движок переключил сам; false — соседа нет (конец очереди, «Стопка» ещё подбирает): решает окно */
    fun skipTo(dir: Int): Boolean {
        load()
        if (!ready) return false
        return try { skip(dir) } catch (e: Throwable) { Log.w("PulseNative", "skip: $e"); false }
    }

    /** вызывает движок (из своего потока): {"dir":1,"by":"auto","url":"…","meta":{title, artist, album, cover, dur, id}} */
    @JvmStatic fun onAdvance(json: String) {
        try { PlaybackService.advanced(json) } catch (e: Throwable) { Log.w("PulseNative", "onAdvance: $e") }
    }
}
