#!/usr/bin/env python3
"""Пульс Studio на Android-эмуляторе (CI): своя музыка с телефона — разрешение, поиск, обложки, звук — и снимки всех разделов.
   python3 android-studio.py <apk> <папка снимков>"""
import os, re, subprocess, sys, time, xml.etree.ElementTree as ET
APK, OUT = sys.argv[1], sys.argv[2]; PKG = 'ru.pulse.music'; HERE = os.path.dirname(os.path.abspath(__file__)); os.makedirs(OUT, exist_ok=True); n = [0]; bad = []
def sh(*a, timeout=120): return subprocess.run(['adb', *a], capture_output=True, timeout=timeout).stdout
def shot(name): n[0] += 1; open(os.path.join(OUT, f'st{n[0]:02d}-{name}.png'), 'wb').write(sh('exec-out', 'screencap', '-p')); print('снимок', name, flush=True)
def nodes():
    sh('shell', 'uiautomator', 'dump', '/sdcard/u.xml'); x = sh('exec-out', 'cat', '/sdcard/u.xml').decode(errors='replace')
    try: return list(ET.fromstring(x[x.find('<'):]).iter('node'))
    except Exception: return []
def text(nd): return (nd.get('text') or '') + ' | ' + (nd.get('content-desc') or '')
def tap(rx, wait=3, tries=4, must=True):
    for _ in range(tries):
        for nd in nodes():
            if re.search(rx, text(nd)):
                m = list(map(int, re.findall(r'\d+', nd.get('bounds') or '')))
                if len(m) == 4 and m[2] > m[0] and m[3] > m[1]:
                    sh('shell', 'input', 'tap', str((m[0] + m[2]) // 2), str((m[1] + m[3]) // 2)); print('нажато', rx, '→', text(nd).strip(' |')[:50], flush=True); time.sleep(wait); return True
        time.sleep(2)
    print('НЕ НАЙДЕНО', rx, flush=True)
    if must: bad.append(rx)
    return False
def see(rx, tries=8):
    for _ in range(tries):
        if any(re.search(rx, text(x)) for x in nodes()): print('видно:', rx, flush=True); return True
        time.sleep(2)
    print('НЕ ВИДНО', rx, flush=True); bad.append('видно ' + rx); return False
print(sh('install', '-r', '-g', APK, timeout=300).decode(errors='replace').strip())
sh('shell', 'mkdir', '-p', '/sdcard/Music/PulseTest')
for f in ('1.mp3', '2.mp3', '3.mp3'): sh('push', os.path.join(HERE, 'test-music', f), '/sdcard/Music/PulseTest/' + f)
print(sh('shell', 'content', 'call', '--uri', 'content://media', '--method', 'scan_volume', '--arg', 'external_primary').decode(errors='replace').strip()[:120])
sh('shell', 'pm', 'revoke', PKG, 'android.permission.READ_MEDIA_AUDIO'); sh('logcat', '-c')
sh('shell', 'am', 'force-stop', PKG); sh('shell', 'am', 'start', '-W', '-n', f'{PKG}/.MainActivity'); time.sleep(16)
tap(r'Продолжить без входа', 4, 15); tap(r'^Настроить позже', 3, 2, False)
tap(r'^Studio \|', 5); shot('комната')
tap(r'^Проигрыватели', 4); shot('проигрыватели')
tap(r'^Журналы', 5); shot('журналы')
tap(r'^Медиатека', 4); shot('медиатека-пусто')
tap(r'Найти музыку', 4); shot('разрешение')
tap(r'(?i)^(allow|разрешить) \|', 9); shot('медиатека-нашлась')
if see(r'Альбом на телефоне'):
    tap(r'Альбом на телефоне', 5); shot('альбом'); tap(r'^Слушать', 6); shot('играет')
    p = sh('shell', 'dumpsys', 'media_session').decode(errors='replace'); print('системный плеер:', re.findall(r'description=([^\n]*)', p)[:2], re.findall(r'state=PlaybackState \{state=(\S+)', p)[:2])
    sh('shell', 'cmd', 'statusbar', 'expand-notifications'); time.sleep(4); shot('шторка'); sh('shell', 'cmd', 'statusbar', 'collapse'); time.sleep(2)
sh('shell', 'input', 'keyevent', '4'); time.sleep(3); shot('назад')
log = sh('logcat', '-d', timeout=60).decode(errors='replace'); print('\n'.join([l[:260] for l in log.split('\n') if re.search(r'FATAL|AndroidRuntime|UnsatisfiedLink|panicked|not allowed|Uncaught', l)][:25]))
print('жив:', sh('shell', 'pidof', PKG).decode().strip() or 'НЕТ'); print('ИТОГ', 'всё прошло' if not bad else 'не прошло: ' + '; '.join(bad))
