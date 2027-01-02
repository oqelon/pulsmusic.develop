#!/bin/bash
# Сборка APK без Gradle: aapt2 → javac → d8 → zipalign. Подпись — отдельно, ключа здесь нет.  build.sh <версия> <номер> <куда>
set -e; cd "$(dirname "$0")"; V=$1; C=$2; O=$3; BT="$ANDROID_HOME/build-tools/$(ls "$ANDROID_HOME/build-tools" | sort -V | tail -1)"; J="$ANDROID_HOME/platforms/android-35/android.jar"; T=$(mktemp -d)
"$BT/aapt2" compile --dir res -o "$T/res.zip"
"$BT/aapt2" link -o "$T/a.apk" -I "$J" --manifest AndroidManifest.xml -A assets --java "$T/gen" --min-sdk-version 26 --target-sdk-version 35 --version-code "$C" --version-name "$V" "$T/res.zip"
mkdir -p "$T/cls"; javac -encoding UTF-8 -source 11 -target 11 -nowarn -classpath "$J" -d "$T/cls" $(find java "$T/gen" -name '*.java')
"$BT/d8" --release --min-api 26 --lib "$J" --output "$T" $(find "$T/cls" -name '*.class'); (cd "$T" && zip -q a.apk classes.dex)
"$BT/zipalign" -f -P 16 4 "$T/a.apk" "$O"; "$BT/aapt2" dump badging "$O" | head -3
