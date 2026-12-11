#!/usr/bin/env bash
# Подпись APK «Пульса» ключом приложения — вне GitHub (репозиторий открытый, ключа в нём нет).
# Каждая версия должна быть подписана ОДНИМ И ТЕМ ЖЕ ключом: иначе Android не поставит обновление поверх
# и потребует удалить программу (вместе с её данными).
#
#   tools/android-sign.sh <папка со сборкой из «Tauri — Android»> <ключ .jks> <файл с паролем> <версия> [тег релиза]
#
# В папке — Pulse-<что угодно>-arm64-unsigned.apk, …-x86_64-unsigned.apk и apksigner.jar (их кладёт сборка).
# Результат — Pulse-Android-arm64.apk и Pulse-Android-x64.apk рядом; с тегом — сразу добавляются в релиз
# (после этого tools/sign-release.py создаст android.json).
set -euo pipefail
D="$1"; KS="$2"; PASS="$3"; VER="$4"; TAG="${5:-}"
J="$D/apksigner.jar"
[ -f "$J" ] || { echo "нет $J"; exit 1; }
for pair in arm64:arm64 x86_64:x64; do
  src="$(ls "$D"/Pulse-*-"${pair%%:*}"-unsigned.apk | head -1)"
  dst="$D/Pulse-Android-${pair##*:}.apk"
  java -jar "$J" sign --ks "$KS" --ks-pass "file:$PASS" --ks-key-alias pulse --v1-signing-enabled false --v2-signing-enabled true --v3-signing-enabled true --out "$dst" "$src"
  java -jar "$J" verify --verbose "$dst" | grep -E "Verified using v[23]|Number of signers" || true
  echo "$dst  $(stat -c %s "$dst") байт  sha256 $(sha256sum "$dst" | cut -c1-16)…"
done
java -jar "$J" verify --print-certs "$D/Pulse-Android-arm64.apk" | grep -i "SHA-256" | head -1
if [ -n "$TAG" ]; then
  gh release upload "$TAG" "$D/Pulse-Android-arm64.apk" "$D/Pulse-Android-x64.apk" --clobber -R oqelon/pulsmusic.develop
  echo "добавлено в релиз $TAG — теперь tools/sign-release.py $VER …"
fi
