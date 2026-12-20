#!/usr/bin/env python3
"""Проверка «Пульса» для Android на эмуляторе (CI): установка, запуск, снимки экрана.

Снимает интерфейс без входа в Яндекс (кнопка «Продолжить без входа»): приветствие, главная, разделы нижнего меню,
профиль — в трёх ширинах экрана (360, 411 и 480 точек) и с крупным системным шрифтом. Плюс журнал (logcat)
программы. Ничего не нажимает «наугад»: кнопки ищутся по тексту / подписи (aria-label) в дереве экрана.

Использование: python3 android-smoke.py <apk> <папка для снимков>
"""
import os, re, subprocess, sys, time, xml.etree.ElementTree as ET

APK, OUT = sys.argv[1], sys.argv[2]
PKG = 'ru.pulse.music'
os.makedirs(OUT, exist_ok=True)
n = [0]


def sh(*a, check=False, timeout=120):
    r = subprocess.run(['adb', *a], capture_output=True, timeout=timeout)
    if check and r.returncode:
        print('adb', a, r.stderr.decode(errors='replace')[-500:])
    return r.stdout


def shot(name):
    n[0] += 1
    p = os.path.join(OUT, f'{n[0]:02d}-{name}.png')
    with open(p, 'wb') as f:
        f.write(sh('exec-out', 'screencap', '-p'))
    print('снимок', p)


def nodes():
    sh('shell', 'uiautomator', 'dump', '/sdcard/u.xml')
    x = sh('exec-out', 'cat', '/sdcard/u.xml').decode(errors='replace')
    try:
        return list(ET.fromstring(x[x.find('<'):]).iter('node'))
    except Exception as e:
        print('дерево экрана не прочитано:', e)
        return []


def tap(rx, wait=3.0):
    for nd in nodes():
        t = (nd.get('text') or '') + ' | ' + (nd.get('content-desc') or '')
        if re.search(rx, t):
            m = re.findall(r'\d+', nd.get('bounds') or '')
            if len(m) == 4:
                x1, y1, x2, y2 = map(int, m)
                sh('shell', 'input', 'tap', str((x1 + x2) // 2), str((y1 + y2) // 2))
                print('нажато:', rx, '→', t.strip(' |')[:60])
                time.sleep(wait)
                return True
    print('не найдено:', rx)
    return False


def texts(name):
    # все тексты экрана с размерами — по ним видно обрезанные подписи
    with open(os.path.join(OUT, f'{n[0]:02d}-{name}.txt'), 'w') as f:
        for nd in nodes():
            t = nd.get('text') or nd.get('content-desc') or ''
            if t.strip():
                f.write(f"{nd.get('bounds')}\t{t}\n")


def start():
    sh('shell', 'am', 'force-stop', PKG)
    for _ in range(3):
        sh('shell', 'am', 'start', '-W', '-n', f'{PKG}/.MainActivity')
        time.sleep(14)
        if sh('shell', 'pidof', PKG).strip():
            return
        print('не запустилась — ещё раз')


def tour(tag):
    shot(f'{tag}-главная')
    texts(f'{tag}-главная')
    for rx in (r'^Поиск|\| Поиск', r'Коллекц|Моя музыка|Медиатека', r'Друзья|Сообщения', r'Профиль и настройки'):
        if tap(rx):
            shot(f'{tag}-' + re.sub(r'\W+', '', rx.split('|')[0])[:12])
    tap(r'Главная', 2)
    if tap(r'Профиль и настройки'):
        shot(f'{tag}-профиль'); texts(f'{tag}-профиль')
        sh('shell', 'input', 'keyevent', '4'); time.sleep(2)


print(sh('install', '-r', '-g', APK, check=True, timeout=300).decode(errors='replace'))
sh('logcat', '-c')
sh('shell', 'settings', 'put', 'system', 'font_scale', '1.0')
start()
shot('запуск')
texts('запуск')
print('после запуска процесс:', sh('shell', 'pidof', PKG).decode().strip() or 'НЕТ')
# вход: страница Яндекса в этом же окне (не заблокирована ли), «Назад» — обратно в «Пульс»
if tap(r'Войти через Яндекс', 10):
    shot('вход-яндекс'); texts('вход-яндекс')
    sh('shell', 'input', 'keyevent', '4'); time.sleep(6)
    shot('вход-назад')
    if not tap(r'Продолжить без входа', 0.1):
        start()
for _ in range(15):          # интерфейс в WebView появляется не сразу — ждём кнопку до 30 с
    if tap(r'Продолжить без входа', 4):
        break
    time.sleep(2)
tap(r'^Настроить позже$', 2)
tour('411')

# плеер в шторке: «трек» тем же путём, что у плеера (navigator.mediaSession → служба), затем смотрим, что видит система
sh('shell', 'am', 'force-stop', PKG)
sh('shell', 'am', 'start', '-W', '-n', f'{PKG}/.MainActivity', '--ez', 'pulse_test_media', 'true')
time.sleep(45)
ntf = sh('shell', 'dumpsys', 'notification', '--noredact', timeout=60).decode(errors='replace')
msd = sh('shell', 'dumpsys', 'media_session', timeout=60).decode(errors='replace')
print('===== шторка: уведомления ru.pulse =====')
for l in [l for l in ntf.splitlines() if 'ru.pulse' in l or 'Проверка шторки' in l][:12]:
    print(l.strip()[:300])
print('===== шторка: сессии =====')
blk = msd.split('Sessions Stack')[-1] if 'Sessions Stack' in msd else msd
for l in [l for l in blk.splitlines() if re.search(r'Pulse|ru\.pulse|state=|metadata', l)][:14]:
    print(l.strip()[:300])
# кнопки: системная «пауза» и «дальше» (как с наушников / экрана блокировки) должны дойти до службы → в окно
sh('shell', 'cmd', 'media_session', 'dispatch', 'pause'); time.sleep(1)
sh('shell', 'cmd', 'media_session', 'dispatch', 'next'); time.sleep(1)
# точка подключения для плееров оболочек (браузер медиатеки, vivo Origin Player)
for act in ('android.media.browse.MediaBrowserService', 'com.vivo.musicwidgetmix.support.service'):
    q = sh('shell', 'cmd', 'package', 'query-services', '--brief', '-a', act, timeout=60).decode(errors='replace')
    print('служба для', act, ':', 'есть' if 'ru.pulse' in q else 'НЕТ')
sh('shell', 'cmd', 'statusbar', 'expand-notifications'); time.sleep(3)
shot('шторка')
sh('shell', 'cmd', 'statusbar', 'collapse'); time.sleep(1)

# 14.12 уведомления: «Пульс» сворачивается и показывает сообщение (текст — контрольное сообщение, расшифрованное на
# телефоне ключом WebCrypto-формата), заявку в друзья и обновление. Разрешение на уведомления даём, как дал бы человек
sh('shell', 'pm', 'grant', PKG, 'android.permission.POST_NOTIFICATIONS')
sh('shell', 'am', 'force-stop', PKG)
sh('logcat', '-c')
sh('shell', 'am', 'start', '-W', '-n', f'{PKG}/.MainActivity', '--ez', 'pulse_test_notify', 'true')
time.sleep(40)
lg = sh('logcat', '-d', '-s', 'PulsePlugin:I', 'PulseNotify:W', timeout=60).decode(errors='replace')
for l in [l for l in lg.splitlines() if 'проверка уведомлений' in l or 'PulseNotify' in l][:10]:
    print(l.strip()[:300])
ntf = sh('shell', 'dumpsys', 'notification', '--noredact', timeout=60).decode(errors='replace')
print('===== уведомления: каналы и тексты =====')
for l in [l for l in ntf.splitlines() if re.search(r'pulse\.(msg|social|upd)|android\.(title|text|messages)|Алекс|Маша|Вышел', l)][:24]:
    print(l.strip()[:300])
sh('shell', 'cmd', 'statusbar', 'expand-notifications'); time.sleep(3)
shot('уведомления')
sh('shell', 'cmd', 'statusbar', 'collapse'); time.sleep(1)

# узкий телефон: 360 точек
sh('shell', 'wm', 'density', '480')
time.sleep(8)
start()
tour('360')

# широкий: 480 точек
sh('shell', 'wm', 'density', '360')
time.sleep(8)
start()
tour('480')
sh('shell', 'wm', 'density', 'reset')

# крупный системный шрифт: интерфейс задаёт свои размеры (textZoom=100), подписи не должны расползаться
sh('shell', 'settings', 'put', 'system', 'font_scale', '1.3')
time.sleep(2)
start()
shot('шрифт130-главная')
sh('shell', 'settings', 'put', 'system', 'font_scale', '1.0')

# тёмная/светлая тема системы — цвет значков строки состояния
sh('shell', 'cmd', 'uimode', 'night', 'no')
time.sleep(3)
shot('системная-светлая')
sh('shell', 'cmd', 'uimode', 'night', 'yes')

log = sh('logcat', '-d', '-v', 'time', timeout=60)
with open(os.path.join(OUT, 'logcat.txt'), 'wb') as f:
    f.write(log)
pid = sh('shell', 'pidof', PKG).decode().strip()
print('процесс жив:', bool(pid), pid)
# главное из журнала — прямо в лог сборки (файлы сборки из этой среды не скачать)
KEY = re.compile(r'FATAL|AndroidRuntime|panicked|RustStdoutStderr|Tauri|tauri|PulsePlugin|PlaybackService|PulsePlayback|ru\.pulse|chromium.*(Uncaught|Console)|DEBUG\s*:|libc\s*:|SIGSEGV|SIGABRT|backtrace|  #\d\d pc ')
lines = [l for l in log.decode(errors='replace').splitlines() if KEY.search(l)]
print(f'===== журнал: {len(lines)} строк =====')
for l in lines[:400]:
    print(l[:400])
# снимки — уменьшенные (540 px), в лог сборки строками base64: SHOT <имя> <часть>
try:
    from PIL import Image
    import base64, io
    for fn in sorted(os.listdir(OUT)):
        if not fn.endswith('.png'):
            continue
        im = Image.open(os.path.join(OUT, fn)).convert('RGB')
        im = im.resize((540, round(im.height * 540 / im.width)))
        b = io.BytesIO(); im.save(b, 'JPEG', quality=70)
        e = base64.b64encode(b.getvalue()).decode()
        for i in range(0, len(e), 4000):
            print('SHOT', fn[:-4], e[i:i + 4000])
except Exception as ex:
    print('снимки в лог не попали:', ex)
