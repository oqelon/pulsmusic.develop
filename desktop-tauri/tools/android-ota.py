#!/usr/bin/env python3
"""Обновление «по воздуху» на эмуляторе (CI): настоящая программа, свой сервер и одноразовый ключ этой сборки.
   python3 android-ota.py <apk> <папка> <версия apk> <ключ .pem>"""
import http.server, json, os, re, struct, subprocess, sys, threading, time, wave
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ota

APK, OUT, VER, KEY = sys.argv[1:5]; PKG = "ru.pulse.music"; ST = f"/data/data/{PKG}/ota/state.json"
os.makedirs(OUT, exist_ok=True); res = []; log = open(os.path.join(OUT, "ota.txt"), "w"); T0 = time.time()
def say(*a): print(*a, flush=True); print(*a, file=log, flush=True)
def ok(n, g, more=""): res.append(bool(g)); say(("ПРОЙДЕНО " if g else "ПРОВАЛ   ") + n, more, f"[{time.time() - T0:.0f} с]")
def raw(*a, t=120):
    try: return subprocess.run(["adb", *a], capture_output=True, timeout=t).stdout.decode(errors="replace")
    except subprocess.TimeoutExpired: return ""
def adb(*a, t=120):
    # связь с эмулятором иногда пропадает (после adb root) — ждём её, иначе пустой ответ сойдёт за ошибку программы
    x = raw(*a, t=t)
    if not x and raw("get-state").strip() != "device":
        say("  связь с эмулятором пропала — жду"); raw("reconnect", "offline"); raw("wait-for-device", t=90); time.sleep(3); x = raw(*a, t=t)
    return x
V = lambda k: ".".join(VER.split(".")[:2] + [str(int(VER.split(".")[2]) + k)])
S = {"files": {}, "cut": None, "log": []}
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(s):
        p = s.path.split("?")[0]; b = S["files"].get(p); r = s.headers.get("Range"); S["log"].append((p, r))
        if b is None: s.send_error(404); return
        f = int(re.search(r"\d+", r)[0]) if r else 0; s.send_response(206 if r else 200)
        if r: s.send_header("Content-Range", f"bytes {f}-{len(b) - 1}/{len(b)}")
        s.send_header("Content-Length", str(len(b) - f)); s.end_headers(); x = b[f:]
        if S["cut"] and p.endswith(".pak"): x = x[:S["cut"]]
        try: s.wfile.write(x); s.wfile.flush()
        except OSError: pass
        s.close_connection = True
    def log_message(s, *a): pass
srv = http.server.ThreadingHTTPServer(("0.0.0.0", 8799), H); threading.Thread(target=srv.serve_forever, daemon=True).start()

UI = ota.read_dir(os.path.join(ota.ROOT, "ui")); BASE = {p: ota.sha(b) for p, b in UI.items()}; seq = [0]
def mk(ver, mark, js=None):
    f = dict(UI); f["index.html"] = f["index.html"].replace(b'<div id="root">', f'<div style="position:fixed;top:44%;left:0;right:0;z-index:2147483647;color:#fff;font:700 26px sans-serif;text-align:center;pointer-events:none">{mark}</div><div id="root">'.encode())
    if js: f["app.js"] = js
    return ota.pack(f, ver, BASE)
def put(ver, raw, serve=None, sig=True, **k):
    seq[0] += 1; S["files"]["/" + ver + ".pak"] = serve or raw
    p = {"version": ver, "minShell": VER, "maxShell": VER, "minAndroid": 26, "urls": [f"http://10.0.2.2:8799/{ver}.pak"], "size": len(raw), "sha256": ota.sha(raw), "notes": ["проверка"], **k}
    t = ota.feed({"v": 1, "seq": seq[0], "channel": "android", "packages": [p]}, KEY)
    if not sig: j = json.loads(t); j["payload"] = j["payload"].replace("проверка", "подмена"); t = json.dumps(j)
    S["files"]["/android.json"] = t.encode()
def st():
    try: return json.loads(adb("shell", "cat", ST))
    except Exception: return {}
def until(f, sec):
    t = time.time()
    while time.time() - t < sec:
        x = f()
        if x: return x
        time.sleep(1)
    return None
def start(*x): adb("shell", "am", "force-stop", PKG); adb("shell", "am", "start", "-W", "-n", PKG + "/.MainActivity", *x)
def dump(): adb("shell", "uiautomator", "dump", "/sdcard/u.xml"); return adb("exec-out", "cat", "/sdcard/u.xml")
def mark(): m = re.search(r"OTA-[A-Z]", dump()); return m and m[0]
def shot(n):
    with open(os.path.join(OUT, f"ota-{n}.png"), "wb") as f: f.write(subprocess.run(["adb", "exec-out", "screencap", "-p"], capture_output=True).stdout)
def tap(rx):
    for m in re.finditer(r"<node [^>]*>", dump()):
        t = " ".join(re.findall(r'(?:text|content-desc)="([^"]*)"', m[0]))
        if re.search(rx, t):
            b = list(map(int, re.findall(r"\d+", re.search(r'bounds="([^"]*)"', m[0])[1]))); adb("shell", "input", "tap", str((b[0] + b[2]) // 2), str((b[1] + b[3]) // 2)); return True
    return False
def cur(): return (st().get("cur") or {})
def media():
    d = adb("shell", "dumpsys media_session; cat /proc/uptime")
    if not d.strip(): return (0, 0.0)
    up = float(d.strip().splitlines()[-1].split()[0]) * 1000; i = d.find("package=" + PKG)
    m = re.search(r"state=PlaybackState \{state=(?:\w+\()?(\d+)\)?, position=(-?\d+).*?speed=([\d.]+), updated=(\d+)", d[i:] if i >= 0 else "")
    return (int(m[1]), (int(m[2]) + (up - int(m[4])) * float(m[3])) / 1000) if m else (0, 0.0)

raw("root"); time.sleep(4); raw("wait-for-device"); until(lambda: raw("shell", "getprop sys.boot_completed").strip() == "1" and "uid=0" in raw("shell", "id"), 60); say("права:", raw("shell", "id")[:30].strip()); adb("install", "-r", "-g", APK, t=300); adb("logcat", "-c")
# 1. связь рвётся каждые 400 КБ
A = mk(V(1), "OTA-A"); put(V(1), A); S["cut"] = 400_000; say("пакет", len(A) // 1024, "КБ")
start(); until(lambda: tap("Продолжить без входа"), 60); time.sleep(3); tap("^Настроить позже")
ok("скачалось само, несмотря на обрывы связи", until(lambda: (st().get("staged") or {}).get("version") == V(1), 90), [x[1] for x in S["log"] if x[0].endswith(".pak")])
ok("докачивалось с места обрыва", sum(1 for x in S["log"] if x[0].endswith(".pak") and x[1]) >= 1)
ok("до перезапуска работает прежний интерфейс", not mark()); S["cut"] = None
start(); ok("после перезапуска — новые файлы, а не старые из памяти", until(lambda: mark() == "OTA-A", 60)); ok("новая версия подтверждена", until(lambda: cur().get("ok"), 40), cur()); shot("A")
ok("установщик Android не открывался", "packageinstaller" not in adb("shell", "dumpsys activity activities | grep -i packageinstaller | head -3"))
# 2. вторая версия поверх первой, при играющей музыке, кнопкой «Перезапустить»
w = wave.open("/tmp/pulse-test.wav", "wb"); w.setnchannels(1); w.setsampwidth(2); w.setframerate(22050); w.writeframes(struct.pack("<200h", *[int(3000 * ((i % 100) / 50 - 1)) for i in range(200)]) * (22050 * 600 // 200)); w.close()
D = f"/sdcard/Android/data/{PKG}/files"; adb("shell", "mkdir", "-p", D); adb("push", "/tmp/pulse-test.wav", D + "/pulse-test.wav")
put(V(2), mk(V(2), "OTA-B")); start("--ez", "pulse_test_ota", "true"); ok("музыка играет в обычном плеере", until(lambda: media()[0] == 3, 90), media())
# пока играет музыка, дерево экрана не читается (анимации) — «Перезапустить» в острове нажимает сама проверка в программе
a = media(); seen = []; t = time.time()
while time.time() - t < 60 and not (cur().get("version") == V(2) and cur().get("ok")): seen.append(media()); time.sleep(0.3)
for _ in range(8): seen.append(media()); time.sleep(0.5)
ok("версия сменилась одной кнопкой", cur().get("version") == V(2) and cur().get("ok"), cur()); shot("B")
ok("музыка не прерывалась и место не сбросилось", seen and all(x[0] == 3 for x in seen) and all(y[1] > x[1] - 1.2 for x, y in zip(seen, seen[1:])) and seen[-1][1] > a[1], (a, seen[-1], sorted({x[0] for x in seen})))
b = media(); time.sleep(6); c = media(); ok("и играет дальше", c[0] == 3 and 4 < c[1] - b[1] < 9, (b, c))
adb("shell", "cmd", "media_session", "dispatch", "pause"); time.sleep(2); ok("пауза из шторки работает и после обновления", media()[0] == 2, media())
ok("на экране новая версия", until(lambda: mark() == "OTA-B", 40)); say("  журнал:", *[l[-90:] for l in adb("logcat", "-d", "-s", "PulsePlugin:I").splitlines() if "restart" in l][:2]); ok("данные на месте: приветствия нет", "Продолжить без входа" not in dump())
# 3. негодные пакеты и лента
# решает файл состояния (что поставлено и что ждёт), а надпись на экране читаем с повторами: uiautomator часто не отвечает
def none(n, sec=34):
    start(); time.sleep(sec); s = st(); m = until(mark, 40)
    ok(n, bool(s) and not s.get("staged") and (s.get("cur") or {}).get("version") == V(2) and m in ("OTA-B", None), (s.get("staged"), s.get("seq"), "на экране: " + str(m)))
r = mk(V(3), "OTA-C"); x = bytearray(r); x[len(x) // 2] ^= 1; put(V(3), r, bytes(x)); none("повреждённый пакет не поставился")
s0 = st().get("seq"); put(V(4), mk(V(4), "OTA-C"), sig=False); none("лента с неверной подписью отвергнута"); ok("номер ленты не изменился", st().get("seq") == s0)
put(V(5), mk(V(5), "OTA-C"), minShell="9.0.0", maxShell=""); none("пакет для другой версии программы не предлагается")
keep = seq[0]; seq[0] = 0; put(V(6), mk(V(6), "OTA-C")); none("старая лента (меньший номер) отвергнута"); seq[0] = keep
# 4. интерфейс, который не открывается
put(V(7), mk(V(7), "OTA-X", b"throw new Error('broken')")); start(); ok("нерабочая версия скачалась", until(lambda: (st().get("staged") or {}).get("version") == V(7), 60))
start(); time.sleep(6); ok("она включилась на испытание", cur().get("version") == V(7), cur()); ok("прежняя версия вернулась сама", until(lambda: cur().get("version") == V(2), 80), st())
ok("и открылась на экране", until(lambda: mark() == "OTA-B", 40)); shot("откат")
lg = adb("logcat", "-d", "*:E"); open(os.path.join(OUT, "ota-logcat.txt"), "w").write(lg[-60000:]); bad = [l for l in lg.splitlines() if ("Process: " + PKG) in l or ("Fatal signal" in l and "pulse" in l)]; ok("вылетов нет", not bad, bad[:2])   # вылет самого uiautomator — не наш
adb("uninstall", PKG)
say(f"===== ИТОГ ОБНОВЛЕНИЙ: {sum(res)} из {len(res)} =====")
