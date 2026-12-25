#!/usr/bin/env python3
# Тестовая лента Windows: после предрелиза win-test-<N> кладёт в updates/tauri-test/win/ файлы test-latest.json и win.json, подписанные
# ТЕСТОВЫМ ключом (вне репозитория). Тестовые сборки (не выпускные) сами смотрят эту ленту: updater.rs, TEST_FEED_WIN.
#   python3 tools/test-feed-win.py <N> <тестовый закрытый ключ .pem> "что нового" "ещё строка"
import hashlib, json, os, subprocess, sys
n, key, notes = sys.argv[1], sys.argv[2], sys.argv[3:]
repo, name, ver = "oqelon/pulsmusic.develop", "Pulse-Tauri-Test-Windows-Setup.exe", "0.38.0"
aid = subprocess.run(["gh", "api", f"repos/{repo}/releases/tags/win-test-{n}", "-q", f'.assets[] | select(.name=="{name}") | .id'], check=True, capture_output=True, text=True).stdout.strip()
b = subprocess.run(["gh", "api", "-H", "Accept: application/octet-stream", f"repos/{repo}/releases/assets/{aid}"], check=True, capture_output=True).stdout
assert len(b) > 20_000_000 and b[:2] == b"MZ", "это не установщик"
sha, size = hashlib.sha256(b).hexdigest(), len(b)
def sign(m): return subprocess.run(["node", "-e", "const c=require('crypto'),fs=require('fs');process.stdout.write(c.sign(null,Buffer.from(process.argv[1]),c.createPrivateKey(fs.readFileSync(process.argv[2]))).toString('base64'))", m, key], check=True, capture_output=True, text=True).stdout
raw = f"https://raw.githubusercontent.com/{repo}/tauri-migration/updates/tauri-test/win/"
a = {"url": f"https://github.com/{repo}/releases/download/win-test-{n}/{name}", "sha256": sha, "size": size, "sig": sign("\n".join(["PULSE-WIN-V1", ver, "x64", sha, str(size)]))}
lat = {"version": ver, "engine": "tauri", "build": int(n), "url": raw + "test-latest.json", "sha256": sha, "size": size, "minElectron": "999.0.0", "notes": notes or [f"Тестовая сборка №{n}"]}
lat["sig"] = sign("\n".join(["PULSE-UPDATE-V1", ver, sha, str(size), lat["minElectron"]]))
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "updates", "tauri-test", "win"); os.makedirs(out, exist_ok=True)
json.dump({"version": ver, "engine": "tauri", "x64": a}, open(os.path.join(out, "win.json"), "w"), indent=2)
json.dump(lat, open(os.path.join(out, "test-latest.json"), "w"), indent=2, ensure_ascii=False)
print("готово:", raw + "test-latest.json", sha, size)
