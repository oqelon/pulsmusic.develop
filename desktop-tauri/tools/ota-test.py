#!/usr/bin/env python3
"""Обновление «по воздуху» только для тестового APK. Пакет подходит ровно одной версии APK (minShell = maxShell), которой нет ни у кого,
кроме проверяющего; пакеты и shells.json выпущенных версий не трогаются.

  ota-test.py base    <файл.json>                                   запомнить интерфейс внутри тестового APK (из той же рабочей копии)
  ota-test.py publish <APK> <версия> <ключ .pem> <main> <файл.json> "заметка" …   собрать, подписать, положить в updates/ota
"""
import sys, os, json, shutil, datetime
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import ota as O
if sys.argv[1] == "base":
    json.dump({"native": O.native(), "files": {p: O.sha(b) for p, b in O.build_ui().items()}}, open(sys.argv[2], "w")); print("записано")
else:
    shell, ver, key, repo, base, *nt = sys.argv[2:]; d = os.path.join(repo, "updates", "ota"); S = json.load(open(base)); rel = O.load(d, "shells.json", {})
    assert S["native"] == O.native(), "нативная часть изменилась — нужен новый APK"
    pl = O.cur(d); old = [p for p in pl["packages"] if p["minShell"] != shell]
    # ни один выпущенный APK не должен подойти: тестовая версия новее всех выпущенных
    assert shell not in rel and all(O.vt(shell) > O.vt(v) for v in rel) and all(O.vt(shell) > O.vt(p["version"]) for p in old), "такой APK есть у людей"
    assert O.vt(ver) > O.vt(shell) and nt
    raw = O.pack(O.build_ui(), ver, S["files"]); O.unpack(raw)
    for p in pl["packages"]:
        if p not in old: shutil.rmtree(os.path.join(d, p["version"]), ignore_errors=True)
    os.makedirs(os.path.join(d, ver), exist_ok=True); open(os.path.join(d, ver, "ui.pak"), "wb").write(raw)
    pl["packages"] = old + [{"version": ver, "minShell": shell, "maxShell": shell, "minAndroid": 26, "urls": [r + ver + "/ui.pak" for r in O.RAW], "size": len(raw), "sha256": O.sha(raw), "notes": nt, "mandatory": False, "date": datetime.date.today().isoformat()}]
    O.save(d, pl, key); print(f"пакет {ver}: {len(raw) / 1048576:.1f} МБ, только для APK {shell}")
