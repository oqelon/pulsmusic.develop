package ru.pulse.mobile

import android.app.Activity
import android.app.ActivityManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log

/**
 * 23.12 значок программы на выбор. На экране телефона значок — это «вход» в программу; входов одиннадцать
 * (activity-alias, tools/android-icons.py), включён всегда ровно один. Обычный вход называется MainActivity — как
 * и раньше, поэтому у тех, кто значок не менял, ярлык на главном экране после обновления остаётся на месте.
 * Меняем, когда «Пульс» ушёл с экрана: на глазах лаунчер перерисовывался бы рывком. Если окно открыли тем входом, который
 * сейчас выключается, Android закрывает это окно (проверено на эмуляторе, tools/android-icon.py) — от этого own(). Если на
 * какой-то оболочке own() не помог, во время музыки ждём: значок сменится после пяти минут паузы. Сама программа (PulseActivity) не выключается никогда.
 * Входы из выпущенных версий удалять нельзя: у выбравшего такой значок программа пропала бы с экрана.
 */
object AppIcon {
    private val IDS = listOf("klassika", "skladka", "bumaga", "piksel", "perlamutr", "st-vinil", "st-hrom", "st-strelka", "st-kasseta", "st-disk", "st-klavisha")
    private fun sp(c: Context) = c.getSharedPreferences("pulse.appicon", Context.MODE_PRIVATE)
    private fun comp(a: Activity, id: String) = ComponentName(a.packageName, a.javaClass.name.substringBeforeLast('.') + if (id == "klassika") ".MainActivity" else ".Icon_" + id.replace('-', '_'))
    private fun on(a: Activity, id: String): Boolean = when (a.packageManager.getComponentEnabledSetting(comp(a, id))) {
        PackageManager.COMPONENT_ENABLED_STATE_ENABLED -> true
        PackageManager.COMPONENT_ENABLED_STATE_DEFAULT -> id == "klassika"
        else -> false
    }
    fun has(a: Activity) = try { a.packageManager.getActivityInfo(comp(a, "st-klavisha"), PackageManager.MATCH_DISABLED_COMPONENTS); true } catch (_: Throwable) { false }
    fun get(a: Activity): String = sp(a).getString("want", null)?.takeIf { it in IDS } ?: IDS.firstOrNull { on(a, it) } ?: "klassika"
    fun want(a: Activity, id: String): Boolean { if (id !in IDS || !has(a)) return false; sp(a).edit().putString("want", id).apply(); recents(a); own(a); return true }

    /** Android помнит, каким входом открыто окно, и закрывает его секунд через десять после выключения этого входа — даже если
     *  в «Пульс» уже вернулись. Поэтому открываем окно «само из себя»: оно остаётся тем же, но записано уже на себя, а не на вход */
    private fun own(a: Activity) {
        try { a.startActivity(Intent(Intent.ACTION_MAIN).setClass(a, a.javaClass).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_NO_ANIMATION)) }
        catch (x: Throwable) { Log.w("PulsePlugin", "окно не переписано на себя", x) }
    }
    private val h = android.os.Handler(android.os.Looper.getMainLooper())
    /** открыто ли окно одним из выключаемых входов */
    private fun closes(a: Activity, off: List<String>) = try {
        val c = off.map { comp(a, it) }
        (a.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager).appTasks.any { it.taskInfo.baseIntent.component in c }
    } catch (_: Throwable) { true }

    /** «Пульс» ушёл с экрана — включить выбранный вход и выключить прежний */
    fun apply(a: Activity) {
        val id = sp(a).getString("want", null)?.takeIf { it in IDS } ?: return
        try {
            if (!has(a)) return
            val off = IDS.filter { it != id && on(a, it) }
            if (on(a, id) && off.isEmpty()) return
            if (closes(a, off) && PlaybackService.busy()) { h.removeCallbacksAndMessages(null); h.postDelayed({ if (!Notifier.foreground) apply(a) }, 30_000L); Log.i("PulsePlugin", "значок ждёт: играет музыка"); return }
            val pm = a.packageManager
            val e = PackageManager.COMPONENT_ENABLED_STATE_ENABLED; val d = PackageManager.COMPONENT_ENABLED_STATE_DISABLED
            if (Build.VERSION.SDK_INT >= 33) {
                pm.setComponentEnabledSettings((listOf(id to e) + off.map { it to d }).map { PackageManager.ComponentEnabledSetting(comp(a, it.first), it.second, PackageManager.DONT_KILL_APP) })
            } else {
                // сначала новый, потом прежний: ни мгновения без значка
                pm.setComponentEnabledSetting(comp(a, id), e, PackageManager.DONT_KILL_APP)
                off.forEach { pm.setComponentEnabledSetting(comp(a, it), d, PackageManager.DONT_KILL_APP) }
            }
            Log.i("PulsePlugin", "значок: $id")
        } catch (x: Throwable) { Log.w("PulsePlugin", "значок не сменился", x) }
    }
    /** значок в списке недавних программ */
    @Suppress("DEPRECATION")
    fun recents(a: Activity) {
        if (Build.VERSION.SDK_INT < 28) return
        try {
            val id = get(a)
            val r = a.resources.getIdentifier(if (id == "klassika") "ic_launcher" else "ic_app_" + id.replace('-', '_'), "mipmap", a.packageName)
            if (r != 0) a.setTaskDescription(ActivityManager.TaskDescription("Пульс", r))
        } catch (_: Throwable) {}
    }
    /** открыть «Пульс» из уведомления: сразу само окно, а не вход, — вход могли сменить уже после показа уведомления */
    fun open(c: Context): Intent? = c.packageManager.getLaunchIntentForPackage(c.packageName)?.apply {
        try { component?.let { k -> c.packageManager.getActivityInfo(k, 0).targetActivity?.let { component = ComponentName(c.packageName, it) } } } catch (_: Throwable) {}
    }
}
