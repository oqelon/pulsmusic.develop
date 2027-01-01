#!/usr/bin/env python3
"""01.01.2027 Заставка на эмуляторе: настоящий старт с включённой анимацией, звук можно только в тишине, а при играющей музыке и
в беззвучном режиме — нельзя.   android-launch.py <apk> <папка>"""
import os, re, struct, subprocess, sys, time, wave
APK, OUT = sys.argv[1:3]; PKG = "ru.pulse.music"; os.makedirs(OUT, exist_ok=True); res = []; log = open(os.path.join(OUT, "launch.txt"), "w")
def say(*a): print(*a, flush=True); print(*a, file=log, flush=True)
def ok(n, g, more=""): res.append(bool(g)); say("ПРОЙДЕНО " if g else "ПРОВАЛ   ", n, more)
def adb(*a, t=90):
    try: return subprocess.run(["adb", *a], capture_output=True, timeout=t).stdout.decode(errors="replace")
    except subprocess.TimeoutExpired: return ""
def shot(n):
    with open(os.path.join(OUT, f"launch-{n}.png"), "wb") as f: f.write(subprocess.run(["adb", "exec-out", "screencap", "-p"], capture_output=True).stdout)
def lines(rx): return [l.split("PulsePlugin: ")[-1] for l in adb("logcat", "-d", "-s", "PulsePlugin:I").splitlines() if re.search(rx, l)]
def start(*x): adb("shell", "am", "force-stop", PKG); adb("logcat", "-c"); adb("shell", "am", "start", "-n", PKG + "/.MainActivity", *x)
def scale(v): [adb("shell", "settings", "put", "global", k, v) for k in ("window_animation_scale", "transition_animation_scale", "animator_duration_scale")]
def until(f, s):
    t = time.time()
    while time.time() - t < s:
        x = f()
        if x: return x
        time.sleep(.7)
adb("uninstall", PKG); say(adb("install", "-r", "-g", APK, t=200).strip()); scale("1"); adb("shell", "cmd", "audio", "set-ringer-mode", "NORMAL"); adb("shell", "cmd", "notification", "set_dnd", "off"); time.sleep(2)
start(); t = time.time()
for i in range(34): shot(f"{i:02d}-{time.time() - t:.1f}s")
ok("в тишине звук разрешён", until(lambda: lines('"ok":true'), 30), lines("звук заставки"))
ok("заставка без ошибок", "заставка:" not in adb("logcat", "-d"), [l[-200:] for l in adb("logcat", "-d").splitlines() if "заставка: " in l][:3])
snd = lambda: [l[-160:] for l in adb("logcat", "-d").splitlines() if "звук заставки пошёл" in l]
ok("звук и правда идёт", until(snd, 12), snd())
# Пульс давно открыт (процесс жив), тихо — звук разрешён и при новом запуске интерфейса: раньше через 25 с он пропадал навсегда
start("--ei", "pulse_test_reload", "45"); ok("интерфейс перезапустился в тишине", until(lambda: lines("перезапуск интерфейса"), 70)); time.sleep(14); a = lines("звук заставки")
ok("процесс старый, тихо — звук разрешён", len(a) > 1 and '"ok":true' in a[-1], a)
# играет музыка Пульса, интерфейс перезапускается (как после обновления)
w = wave.open("/tmp/pulse-test.wav", "wb"); w.setnchannels(1); w.setsampwidth(2); w.setframerate(22050); w.writeframes(struct.pack("<200h", *[int(3000 * ((i % 100) / 50 - 1)) for i in range(200)]) * (22050 * 300 // 200))
D = f"/sdcard/Android/data/{PKG}/files"; adb("shell", "mkdir", "-p", D); adb("push", "/tmp/pulse-test.wav", D + "/pulse-test.wav")
start("--ez", "pulse_test_calls", "true", "--ei", "pulse_test_reload", "40")
ok("музыка играет", until(lambda: re.search(r"state=(PLAYING|3)", adb("shell", "dumpsys media_session | grep -A12 " + PKG + " | grep state=")), 38))
n = len(lines("звук заставки")); ok("интерфейс перезапустился", until(lambda: lines("перезапуск интерфейса"), 40)); time.sleep(14); a = lines("звук заставки")[n:]
ok("при играющей музыке звука нет", not [x for x in a if '"ok":true' in x], a); shot("music")
adb("shell", "rm", D + "/pulse-test.wav"); adb("shell", "cmd", "notification", "set_dnd", "priority"); time.sleep(6)
start(); x = until(lambda: lines("звук заставки"), 30) or []; ok("в режиме «не беспокоить» звука нет", x and '"ok":false' in x[0] and '"dnd":true' in x[0], x)
adb("shell", "cmd", "notification", "set_dnd", "off"); scale("0"); bad = [l for l in adb("logcat", "-d", "*:E").splitlines() if "Process: " + PKG in l or ("Fatal signal" in l and "pulse" in l)]; ok("вылетов нет", not bad, bad[:3]); adb("uninstall", PKG)
say(f"===== ИТОГ ЗАСТАВКИ: {sum(res)} из {len(res)} =====")
