#!/usr/bin/env python3
"""«Живая» тестовая сборка для Windows: отправить правку интерфейса без новой установки (программа — src-tauri/src/live.rs).

  live.py base <номер сборки>                запомнить картинки и шрифты, которые лежат внутри этой сборки
  live.py push "<что изменилось>" <номер сборки> [ещё номера]   собрать, подписать, положить в ветку live-test

Ветка live-test хранит всегда один коммит: live.json и ui.pak. Ключ — тот же, что у выпусков, но подпись другого вида: выпущенные
программы такие пакеты не принимают. Ключ лежит вне репозитория.
"""
import datetime, hashlib, json, os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import ota
KEY = os.environ.get("PULSE_KEY", "/mnt/user-data/outputs/pulse-update-keys/update-ed25519.pem"); SRC = "/mnt/user-data/outputs/pulse-desktop"; D = SRC + "/live"
BIN = (".webp", ".png", ".jpg", ".wav", ".woff", ".woff2", ".mp4")
def run(*a, **k): return subprocess.run(a, check=True, capture_output=True, text=True, **k).stdout
def ui():
    run("node", os.path.join(ota.HERE, "build-ui.mjs"), SRC, env={**os.environ, "ESBUILD_DIR": "/opt/npm-tools"}); run("bash", os.path.join(ota.ROOT, "prepare-ui.sh"), "0.38.0")
    return ota.read_dir(os.path.join(ota.ROOT, "ui"))
def main():
    os.makedirs(D, exist_ok=True); cmd = sys.argv[1]
    if cmd == "base":
        b = {p: ota.sha(x) for p, x in ota.read_dir(os.path.join(ota.ROOT, "ui")).items() if p.endswith(BIN)}; json.dump(b, open(f"{D}/base-{sys.argv[2]}.json", "w")); print("сборка", sys.argv[2], "—", len(b), "файлов внутри"); return
    note, builds = sys.argv[2], [int(x) for x in sys.argv[3:]]; files = ui(); assert b"__tnav" not in files["app.js"]
    bases = [json.load(open(f"{D}/base-{b}.json")) for b in builds]; base = {p: h for p, h in bases[0].items() if all(x.get(p) == h for x in bases)}
    st = json.load(open(D + "/seq.json")) if os.path.exists(D + "/seq.json") else {"seq": 0}; seq = st["seq"] + 1; raw = ota.pack(files, f"live-{seq}", base); ota.unpack(raw)
    p = json.dumps({"channel": "live-desktop", "seq": seq, "builds": builds, "sha256": ota.sha(raw), "size": len(raw), "note": note}, ensure_ascii=False, separators=(",", ":")); sig = ota.sign("PULSE-LIVE-V1\n" + p, KEY)
    assert ota.verify("PULSE-LIVE-V1\n" + p, sig, ota.PUB); j = json.dumps({"payload": p, "sig": sig}, ensure_ascii=False)
    os.makedirs(D + "/out", exist_ok=True); open(D + "/out/live.json", "w").write(j); open(D + "/out/ui.pak", "wb").write(raw)
    if "--dry" in os.environ.get("LIVE", ""): print("проверено, не отправлено:", len(raw)); return
    g = lambda *a, **k: run("git", "-C", ota.GIT, *a, **k).strip()
    t = "".join(f"100644 blob {g('hash-object', '-w', D + '/out/' + n)}\t{n}\n" for n in ("live.json", "ui.pak")); tree = g("mktree", input=t)
    c = g("commit-tree", tree, "-m", f"Правка {seq}: {note} [skip ci]\n\nCo-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>\nClaude-Session: https://claude.ai/code/session_01Jy8kXKiTan9YFV4Z5APg5D")
    g("push", "-q", "--force", "origin", f"{c}:refs/heads/live-test"); json.dump({"seq": seq}, open(D + "/seq.json", "w")); print(f"правка {seq} отправлена: {len(raw) / 1048576:.2f} МБ, коммит {c[:10]}, {datetime.datetime.now():%H:%M:%S}")
main()
