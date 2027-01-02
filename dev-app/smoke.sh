# эмулятор: вход, неверный код → ответ настоящего сервера, код телефона → шифрование ключа, неверный ключ Cloudflare, падений нет
mkdir -p shots; exec > >(tee shots/log.txt) 2>&1; P=ru.pulsmusic.developer; S() { adb exec-out screencap -p > shots/$1.png; }; adb install -r -g /tmp/ci.apk; adb shell locksettings set-pin 1234; adb logcat -c; (node dev-app/test/mock.mjs 8787 >/dev/null 2>&1 &)
adb shell am start -W -n $P/.MainActivity; sleep 10; S 1
adb shell am start -W -n $P/.SafeTest; sleep 4; S 2; adb shell input text 1234; adb shell input keyevent ENTER; sleep 9
adb shell am start -W -n $P/.MainActivity; sleep 2; adb shell input tap 539 1785; sleep 2; S 3; adb shell input tap 539 1880; sleep 1; adb shell input text kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk; sleep 1; adb shell input keyevent ENTER; sleep 4; S 4; adb shell input text 1234; adb shell input keyevent ENTER; sleep 9; S 5
adb shell cmd jobscheduler run -f $P 1; sleep 5; adb shell input keyevent BACK; sleep 2; S 6
adb logcat -d | grep -iE "PULSDEV|FATAL|AndroidRuntime|chromium.*(CONSOLE|error)" | head -30 | sed 's/^/DEV /'; echo "DEV процесс: $(adb shell pidof $P)"
