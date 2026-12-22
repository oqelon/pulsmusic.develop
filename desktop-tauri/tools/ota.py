#!/usr/bin/env python3
"""Обновления интерфейса Android «по воздуху» (программа — src-tauri/src/ota.rs, формат описан там же и в OTA.md).

  ota.py need    <репозиторий main>                      нужен ли новый APK: менялась ли нативная часть с прошлого APK
  ota.py shell   <версия> <ключ .pem> <репозиторий main>  выпущен APK: запомнить его нативную часть и файлы интерфейса
  ota.py publish <версия> <ключ .pem> <репозиторий main>  собрать, подписать и положить пакет в updates/ota (ветка main)
  ota.py check   <репозиторий main>                       проверить ленту, подпись и все пакеты

Закрытый ключ — только у разработчика: ни в репозитории, ни на сервере, ни в CI его нет. Ничего не отправляет: после
publish — обычный коммит и push ветки main.
"""
import ast, gzip, hashlib, json, os, shutil, subprocess, sys, datetime, base64, struct

HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(HERE); GIT = os.path.dirname(ROOT)
PUB = "0YOwoaasY+1McD/zRxs0yNs3eywt/TCfmjYyMDkCuIs="
RAW = ["https://raw.githubusercontent.com/oqelon/pulsmusic.develop/main/updates/ota/", "https://cdn.jsdelivr.net/gh/oqelon/pulsmusic.develop@main/updates/ota/"]
MAGIC = b"PULSEOTA1\n"
# нативная часть: всё, что попадает в APK кроме интерфейса. Только для компьютера — не в счёт
NATIVE = ["desktop-tauri/src-tauri", "desktop-tauri/android-res", ".github/workflows/tauri-android.yml"]
SKIP = ("src-tauri/src/cd-mac", "src-tauri/src/cd-ps", "tauri.release.conf.json", "src-tauri/icons/")
sha = lambda b: hashlib.sha256(b).hexdigest()
vt = lambda v: tuple(int(x) if x.isdigit() else 0 for x in v.split("."))


def node(code, *a): return subprocess.run(["node", "-e", code, *a], check=True, capture_output=True, text=True).stdout
def sign(msg, key): return node("const c=require('crypto'),f=require('fs');process.stdout.write(c.sign(null,Buffer.from(process.argv[1]),c.createPrivateKey(f.readFileSync(process.argv[2]))).toString('base64'))", msg, key)
def verify(msg, sig, pub): return node("const c=require('crypto');const k=c.createPublicKey({key:Buffer.concat([Buffer.from('302a300506032b6570032100','hex'),Buffer.from(process.argv[3],'base64')]),format:'der',type:'spki'});process.stdout.write(String(c.verify(null,Buffer.from(process.argv[1]),k,Buffer.from(process.argv[2],'base64'))))", msg, sig, pub) == "true"


def native():
    """отпечаток нативной части по содержимому рабочей копии"""
    fs = subprocess.run(["git", "-C", GIT, "ls-files", "-co", "--exclude-standard", "--", *NATIVE], check=True, capture_output=True, text=True).stdout.split("\n")
    h = hashlib.sha256()
    for f in sorted(x for x in fs if x and not any(s in x for s in SKIP) and os.path.isfile(os.path.join(GIT, x))):
        h.update(f.encode() + b"\0" + sha(open(os.path.join(GIT, f), "rb").read()).encode() + b"\n")
    return h.hexdigest()


def build_ui():
    """папка ui ровно та же, что кладёт в APK сборка Android"""
    subprocess.run(["bash", os.path.join(ROOT, "prepare-ui.sh"), "0.38.0"], check=True, stdout=subprocess.DEVNULL)
    subprocess.run(["node", os.path.join(HERE, "android-ui.mjs"), os.path.join(ROOT, "ui")], check=True, stdout=subprocess.DEVNULL)
    return read_dir(os.path.join(ROOT, "ui"))
def read_dir(d):
    out = {}
    for r, _, fs in os.walk(d):
        for f in fs: p = os.path.join(r, f); out[os.path.relpath(p, d).replace(os.sep, "/")] = open(p, "rb").read()
    return out


def pack(files, ver, base=()):
    """base — { файл: сумма } интерфейса внутри APK: совпавшие картинки и звуки берутся оттуда и не скачиваются"""
    files = dict(files); html = files["index.html"].decode()
    for f in ("app.js", "app.css", "pulse-bridge.js"): html = html.replace(f'"{f}"', f'"{f}?v={ver}"')   # WebView не возьмёт прежний файл из памяти
    files["index.html"] = html.encode(); base = dict(base); idx, data = [], b""
    for p in sorted(files):
        b = files[p]; e = {"p": p, "sha256": sha(b), "size": len(b)}
        if base.get(p) != e["sha256"] or p.endswith((".html", ".js", ".css")): e["off"] = len(data); data += b
        idx.append(e)
    h = json.dumps({"version": ver, "files": idx}, separators=(",", ":")).encode()
    return gzip.compress(MAGIC + struct.pack("<I", len(h)) + h + data, 9, mtime=0)


def unpack(raw):
    d = gzip.decompress(raw); assert d.startswith(MAGIC); n = struct.unpack_from("<I", d, len(MAGIC))[0]; o = len(MAGIC) + 4
    h = json.loads(d[o:o + n]); data = d[o + n:]
    for f in h["files"]:
        if "off" in f: assert sha(data[f["off"]:f["off"] + f["size"]]) == f["sha256"], f["p"]
    return h


def feed(payload, key): p = json.dumps(payload, ensure_ascii=False, separators=(",", ":")); return json.dumps({"payload": p, "sig": sign("PULSE-OTA-V1\n" + p, key)}, ensure_ascii=False)
def load(d, name, dflt):
    p = os.path.join(d, name); return json.load(open(p)) if os.path.exists(p) else dflt
def cur(d):
    f = load(d, "android.json", None); return json.loads(f["payload"]) if f else {"v": 1, "seq": 0, "channel": "android", "minSupported": "", "packages": []}
def save(d, pl, key):
    pl["seq"] += 1; pl["date"] = datetime.date.today().isoformat(); t = feed(pl, key); j = json.loads(t)
    assert verify("PULSE-OTA-V1\n" + j["payload"], j["sig"], PUB), "ключ не тот: программа такую подпись не примет"
    open(os.path.join(d, "android.json"), "w").write(t)
def notes(ver):
    for n in ast.parse(open(os.path.join(HERE, "sign-release.py")).read()).body:
        if isinstance(n, ast.Assign) and getattr(n.targets[0], "id", "") == "NOTES": return ast.literal_eval(n.value).get(ver)


def same_native(shells):
    """APK подряд с конца, у которых нативная часть такая же, как сейчас"""
    n, out = native(), []
    for v in sorted(shells, key=vt, reverse=True):
        if shells[v]["native"] != n: break
        out.append(v)
    return out


def main():
    cmd, a = sys.argv[1], sys.argv[2:]; repo = a[-1]; d = os.path.join(repo, "updates", "ota"); os.makedirs(d, exist_ok=True); shells = load(d, "shells.json", {})
    if cmd == "need":
        s = same_native(shells); print("хватит обновления по воздуху — подходит APK " + ", ".join(s) if s else "нужен новый APK: нативная часть изменилась"); sys.exit(0 if s else 3)
    if cmd == "shell":
        ver, key = a[0], a[1]; shells[ver] = {"native": native(), "files": {p: sha(b) for p, b in build_ui().items()}}
        json.dump(shells, open(os.path.join(d, "shells.json"), "w"), indent=1, sort_keys=True)
        save(d, cur(d), key); print("APK", ver, "записан")
    if cmd == "publish":
        ver, key = a[0], a[1]; s = same_native(shells)
        if not s: sys.exit("нативная часть изменилась — это обновление выпускается только полным APK")
        assert vt(ver) > vt(s[0]), "версия должна быть новее APK " + s[0]
        nt = notes(ver) or sys.exit(f"нет списка изменений для {ver} (NOTES в sign-release.py)")
        assert open(os.path.join(ROOT, "RELEASE")).read().strip() == ver, "RELEASE не совпадает с версией"
        base = {p: h for p, h in shells[s[0]]["files"].items() if all(shells[v]["files"].get(p) == h for v in s)}
        raw = pack(build_ui(), ver, base); unpack(raw); os.makedirs(os.path.join(d, ver), exist_ok=True); open(os.path.join(d, ver, "ui.pak"), "wb").write(raw)
        pl = cur(d); pl["packages"] = [p for p in pl["packages"] if p["minShell"] != s[-1] and p["version"] != ver]
        pl["packages"].append({"version": ver, "minShell": s[-1], "maxShell": s[0], "minAndroid": 26, "urls": [r + ver + "/ui.pak" for r in RAW], "size": len(raw), "sha256": sha(raw), "notes": nt, "mandatory": False, "date": datetime.date.today().isoformat()})
        keep = {p["version"] for p in pl["packages"]}
        for x in os.listdir(d):
            if os.path.isdir(os.path.join(d, x)) and x not in keep: shutil.rmtree(os.path.join(d, x))
        save(d, pl, key); print(f"пакет {ver}: {len(raw) / 1048576:.1f} МБ, для APK {s[-1]}…{s[0]}")
    if cmd in ("check", "publish", "shell"):
        f = load(d, "android.json", None); assert verify("PULSE-OTA-V1\n" + f["payload"], f["sig"], PUB); pl = json.loads(f["payload"])
        for p in pl["packages"]: b = open(os.path.join(d, p["version"], "ui.pak"), "rb").read(); assert (len(b), sha(b)) == (p["size"], p["sha256"]); assert unpack(b)["version"] == p["version"]
        print("лента №", pl["seq"], "— подпись и пакеты в порядке:", [p["version"] for p in pl["packages"]] or "пакетов нет")


if __name__ == "__main__": main()
