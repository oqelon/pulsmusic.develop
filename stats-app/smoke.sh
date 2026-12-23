# запуск на эмуляторе: экран кода, неверный код → ответ настоящего сервера, фоновая проверка, падений нет
mkdir -p shots; P=ru.pulsmusic.stats; S() { adb exec-out screencap -p > shots/$1.png; }
adb install -r -g /tmp/ci.apk; adb logcat -c; adb shell am start -W -n $P/.MainActivity; sleep 10; S 1
adb shell input tap 540 1160; sleep 2; adb shell input text A1B2C3D4E5F6; sleep 2; S 2; adb shell input keyevent ENTER; sleep 8; S 3
adb shell cmd jobscheduler run -f $P 1; sleep 5; adb shell input keyevent HOME; sleep 2; S 4; adb shell am start -W -n $P/.MainActivity; sleep 3; S 5
adb logcat -d | grep -iE "FATAL|AndroidRuntime|chromium.*(CONSOLE|error)" | head -20 | sed 's/^/СТАТ /'; echo "СТАТ процесс: $(adb shell pidof $P)"
