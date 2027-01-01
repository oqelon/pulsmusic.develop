package ru.pulse.mobile

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import org.json.JSONArray
import org.json.JSONObject

/**
 * 01.01 Где играет: наушники, колонки и динамик телефона — для мини-плеера, большого плеера и окна «Где играет».
 * Только список и имена; сам звук переводит движок (engine_set_device, имя «#номер» — см. vendor/cpal, oboe).
 * Разрешений не нужно: имя Bluetooth-устройства Android отдаёт вместе со звуковым выходом.
 */
object Outs {
    private var cb: AudioDeviceCallback? = null
    private fun am(c: Context) = c.getSystemService(Context.AUDIO_SERVICE) as AudioManager

    /** вид выхода: bt — наушники или колонка Bluetooth, wire — провод, usb, phone — динамик телефона, tv; пусто — в списке не нужен */
    private fun kind(t: Int): String = when (t) {
        AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, 23 /* слуховой аппарат */, 26 /* BLE-наушники */, 27 /* BLE-колонка */, 30 /* BLE-вещание */ -> "bt"
        AudioDeviceInfo.TYPE_WIRED_HEADSET, AudioDeviceInfo.TYPE_WIRED_HEADPHONES, AudioDeviceInfo.TYPE_LINE_ANALOG, AudioDeviceInfo.TYPE_AUX_LINE -> "wire"
        AudioDeviceInfo.TYPE_USB_DEVICE, AudioDeviceInfo.TYPE_USB_ACCESSORY, 22 /* USB-наушники */, AudioDeviceInfo.TYPE_DOCK -> "usb"
        AudioDeviceInfo.TYPE_HDMI, AudioDeviceInfo.TYPE_HDMI_ARC, 29 /* eARC */ -> "tv"
        AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> "phone"
        else -> ""
    }
    private val ORDER = listOf("bt", "usb", "wire", "tv", "phone")

    /** {list:[{id,name,kind}], now:id} — now: куда система ведёт музыку сейчас */
    fun json(c: Context): JSONObject {
        val all = try { am(c).getDevices(AudioManager.GET_DEVICES_OUTPUTS).toList() } catch (_: Throwable) { emptyList() }
        val seen = HashSet<String>()
        val l = all.filter { kind(it.type).isNotEmpty() }.sortedBy { ORDER.indexOf(kind(it.type)) }
        var now = -1
        if (Build.VERSION.SDK_INT >= 33) try {
            val a = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()
            now = am(c).getAudioDevicesForAttributes(a).firstOrNull { d -> kind(d.type).isNotEmpty() && l.any { it.id == d.id } }?.id ?: -1
        } catch (_: Throwable) {}
        if (now < 0) now = l.firstOrNull()?.id ?: -1
        val arr = JSONArray()
        for (d in l) {
            val k = kind(d.type)
            // у проводных наушников и динамика Android пишет модель самого телефона — показываем обычные слова
            val raw = d.productName?.toString()?.trim().orEmpty()
            val name = when (k) {
                "phone" -> ""
                "wire" -> "Наушники"
                else -> if (raw.isEmpty() || raw == Build.MODEL) (if (k == "bt") "Bluetooth" else if (k == "usb") "USB-наушники" else "Телевизор") else raw
            }
            // одно устройство бывает двумя выходами (USB, BLE) — в списке оно одно; играющее сейчас важнее
            val key = "$k|$name"
            if (d.id != now && l.any { it.id == now && kind(it.type) == k && (it.productName?.toString()?.trim().orEmpty() == raw) }) continue
            if (!seen.add(key)) continue
            arr.put(JSONObject().put("id", d.id).put("name", name).put("kind", k))
        }
        return JSONObject().put("list", arr).put("now", now)
    }

    /** подключили или отключили устройство — сразу сообщаем окну */
    fun watch(c: Context, tell: (String) -> Unit) {
        if (cb != null) return
        val h = Handler(Looper.getMainLooper())
        val say = Runnable { try { tell(json(c).toString()) } catch (_: Throwable) {} }
        // система переводит звук чуть позже, чем сообщает об устройстве, — поэтому дважды
        val soon = { h.removeCallbacks(say); h.postDelayed(say, 250); h.postDelayed(say, 1500); Unit }
        val n = object : AudioDeviceCallback() {
            override fun onAudioDevicesAdded(added: Array<out AudioDeviceInfo>?) { soon() }
            override fun onAudioDevicesRemoved(removed: Array<out AudioDeviceInfo>?) { soon() }
        }
        try { am(c).registerAudioDeviceCallback(n, h); cb = n } catch (_: Throwable) {}
    }
}
