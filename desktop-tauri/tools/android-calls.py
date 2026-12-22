"""Звонки и полоса времени в шторке — на эмуляторе (CI). Звонки настоящие для Android: adb emu gsm call / accept / cancel.

Смотрим не на интерфейс, а на то, что видит система: dumpsys media_session (играет ли, место, скорость, когда обновлено)
и dumpsys audio (кому принадлежит аудиофокус). Использование: python3 android-calls.py <apk> <папка>
"""
import os, re, struct, subprocess, sys, time, wave

APK, OUT = sys.argv[1], sys.argv[2]
PKG = 'ru.pulse.music'; NUM = '5551234'
os.makedirs(OUT, exist_ok=True)
res = []; log = open(os.path.join(OUT, 'calls.txt'), 'w')


def say(*a, **k):
    print(*a, flush=True, **k); print(*a, file=log, flush=True, **k)


def adb(*a, timeout=120):
    return subprocess.run(['adb', *a], capture_output=True, timeout=timeout).stdout.decode(errors='replace')


def ok(name, good, more=''):
    res.append(bool(good)); say(('ПРОЙДЕНО ' if good else 'ПРОВАЛ   ') + name, more)


def st():
    """(состояние, место сейчас по мнению системы, скорость, место в момент обновления)"""
    d = adb('shell', 'dumpsys media_session; cat /proc/uptime')
    up = float(d.strip().splitlines()[-1].split()[0]) * 1000
    i = d.find('package=' + PKG)
    m = re.search(r'state=PlaybackState \{state=(?:\w+\()?(\d+)\)?, position=(-?\d+).*?speed=([\d.]+), updated=(\d+)', d[i:] if i >= 0 else '')
    if not m: return (0, 0.0, 0.0, 0.0)
    s, p, sp, u = int(m[1]), int(m[2]), float(m[3]), int(m[4])
    return (s, (p + (up - u) * sp) / 1000, sp, p / 1000)


def wait(state, sec=15):
    t = time.time()
    while time.time() - t < sec:
        if st()[0] == state: return round(time.time() - t, 1)
        time.sleep(0.4)
    return None


def mode():
    m = re.search(r'mAudioMode|[Aa]udio mode[^\n]*|- mode \(internal\)[^\n]*', adb('shell', 'dumpsys', 'audio')); return m[0] if m else '?'


def focus():
    d = adb('shell', 'dumpsys', 'audio'); i = d.find('Audio Focus stack entries')
    return [l.strip()[:230] for l in d[i:i + 3000].splitlines()[1:8] if 'source:' in l or 'pack:' in l]


def gsm(*a): say('  gsm', *a, adb('emu', 'gsm', *a).strip())


def key(k): adb('shell', 'cmd', 'media_session', 'dispatch', k)


w = wave.open('/tmp/pulse-test.wav', 'wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(22050)
w.writeframes(struct.pack('<200h', *[int(3000 * ((i % 100) / 50 - 1)) for i in range(200)]) * (22050 * 600 // 200)); w.close()
adb('install', '-r', '-g', APK, timeout=300)
adb('shell', 'am', 'start', '-W', '-n', f'{PKG}/.MainActivity'); time.sleep(12); adb('shell', 'am', 'force-stop', PKG)
D = f'/sdcard/Android/data/{PKG}/files'
adb('shell', 'mkdir', '-p', D); adb('push', '/tmp/pulse-test.wav', D + '/pulse-test.wav')
adb('logcat', '-G', '8M'); adb('logcat', '-c')
adb('shell', 'am', 'start', '-W', '-n', f'{PKG}/.MainActivity', '--ez', 'pulse_test_calls', 'true')
ok('музыка заиграла', wait(3, 90) is not None, st())
time.sleep(24)

# --- полоса времени: место у системы против места у движка (движок опрашивает само окно раз в 2 с)
lg = adb('logcat', '-d', '-s', 'PulsePlugin:I')
eng = [(int(m[1]), float(m[2])) for m in re.finditer(r'проверка звонков: (\d+) .*?\\"t\\":([\d.]+)', lg)]
say('  движок:', eng[-3:], '| последняя строка:', lg.strip().splitlines()[-1:][0][-300:] if lg.strip() else '')
d = []
for _ in range(6):
    a = st(); up = float(adb('shell', 'cat', '/proc/uptime').split()[0]) * 1000; lg = adb('logcat', '-d', '-s', 'PulsePlugin:I')
    e = [(int(m[1]), float(m[2])) for m in re.finditer(r'проверка звонков: (\d+) .*?\\"t\\":([\d.]+)', lg)]
    if len(e) > 2: d.append(round(a[1] + (e[-1][0] - up) / 1000 - e[-1][1], 2))
    time.sleep(2.3)
# окно опрашивает движок раз в 2 с, поэтому его число само запаздывает на 0–2 с: система может быть впереди до ~2,3 с
say('  система − окно, с:', d)
ok('полоса в шторке идёт вместе со звуком (сердечко меняется каждые 10 с — место не откатывается)', d and min(d) > -0.6 and max(d) < 2.6, d)
a = st(); time.sleep(10); b = st()
ok('за 10 с полоса ушла на ~10 с', 9 < b[1] - a[1] < 13, round(b[1] - a[1], 2))
say('  фокус:', *focus(), sep='\n    ')

adb('shell', 'input', 'keyevent', 'HOME'); time.sleep(2)


def call(name, accept=True, talk=6, during=None, before=None, want=3, lock=False):
    say('---', name)
    if before: before(); time.sleep(1.5)
    if lock: adb('shell', 'input', 'keyevent', 'SLEEP'); time.sleep(2)
    p0 = st()[1]; gsm('call', NUM); time.sleep(4); s1 = st(); say('  звонит:', s1, mode())
    if accept: gsm('accept', NUM); time.sleep(talk); say('  разговор:', st(), mode())
    s2 = st()
    ok(name + ': во время звонка тихо', s1[0] != 3 and s2[0] != 3, (s1[0], s2[0]))
    if during: during(); time.sleep(1)
    gsm('cancel', NUM)
    if want == 3:
        t = wait(3, 20); p = st()[1]
        ok(name + ': музыка продолжилась сама', t is not None, f'через {t} с, место {p0:.1f} → {p:.1f}')
        time.sleep(3); ok(name + ': играет и дальше', st()[0] == 3, st())
    else:
        time.sleep(8); ok(name + ': осталась на паузе', st()[0] != 3, st())
    say('  фокус:', *focus(), sep='\n    ')
    if lock: adb('shell', 'input', 'keyevent', 'WAKEUP'); adb('shell', 'wm', 'dismiss-keyguard'); adb('shell', 'input', 'keyevent', 'HOME'); time.sleep(1)


call('звонок с ответом, программа свёрнута')
call('пропущенный звонок', accept=False)
call('экран заблокирован, разговор 100 с', talk=100, lock=True)
call('пауза человеком во время разговора', during=lambda: (adb('shell', 'touch', D + '/pulse-test-pause'), time.sleep(5)), want=2)
key('play'); ok('кнопка «Играть» из шторки', wait(3, 8) is not None, st())
call('пауза была до звонка', before=lambda: key('pause'), want=2)
key('play'); wait(3, 8)
t0 = time.time(); key('pause'); t = wait(2, 8); ok('кнопка «Пауза» из шторки', t is not None, f'{t} с')
a = st(); time.sleep(4); b = st(); ok('на паузе полоса стоит', abs(a[1] - b[1]) < 0.05, (a[1], b[1]))
key('play'); wait(3, 8)
adb('shell', 'cmd', 'statusbar', 'expand-notifications'); time.sleep(3)
with open(os.path.join(OUT, 'calls-shade.png'), 'wb') as f: f.write(subprocess.run(['adb', 'exec-out', 'screencap', '-p'], capture_output=True).stdout)
adb('shell', 'cmd', 'statusbar', 'collapse')
lg = adb('logcat', '-d', '-v', 'time', '-s', 'PulsePlayback:I', 'PulseNative:W', 'AndroidRuntime:E')
say('===== журнал службы ====='); say('\n'.join(lg.splitlines()[-120:]))
say(f'===== ИТОГ: {sum(res)} из {len(res)} =====')
adb('shell', 'am', 'force-stop', PKG); adb('shell', 'rm', '-f', D + '/pulse-test.wav')
