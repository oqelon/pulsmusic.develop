#!/usr/bin/env python3
"""Обход интерфейса «Пульса» на эмуляторе Android (CI, без входа в Яндекс — «Продолжить без входа»).

На каждой вкладке нижнего меню и в профиле нажимается каждый видимый нажимаемый элемент (по дереву экрана:
WebView отдаёт кнопки как узлы clickable). После каждого нажатия проверяется: жива ли программа, нет ли окна
«не отвечает» / «остановлена», не ушла ли программа в другое приложение; затем «Назад» и вкладка заново.
В конце — сводка строкой CRAWL {...} и ошибки JavaScript из журнала (chromium: Uncaught …).

Использование: python3 android-crawl.py <папка для снимков> [элементов на вкладку, по умолчанию 30]
"""
import json, os, re, subprocess, sys, time, xml.etree.ElementTree as ET

OUT = sys.argv[1]
LIM = int(sys.argv[2]) if len(sys.argv) > 2 else 30
PKG = 'ru.pulse.music'
os.makedirs(OUT, exist_ok=True)


ADB_ERR = []


def sh(*a, timeout=120):
    try:
        r = subprocess.run(['adb', *a], capture_output=True, timeout=timeout)
        if r.returncode != 0 and len(ADB_ERR) < 20:
            ADB_ERR.append(' '.join(a[:3]) + ': ' + r.stderr.decode(errors='replace')[:160])
        return r.stdout
    except subprocess.TimeoutExpired:
        if len(ADB_ERR) < 20:
            ADB_ERR.append(' '.join(a[:3]) + ': timeout')
        return b''


def nodes():
    sh('shell', 'uiautomator', 'dump', '/sdcard/u.xml')
    x = sh('exec-out', 'cat', '/sdcard/u.xml').decode(errors='replace')
    try:
        return list(ET.fromstring(x[x.find('<'):]).iter('node'))
    except Exception:
        return []


def box(nd):
    m = re.findall(r'\d+', nd.get('bounds') or '')
    return tuple(map(int, m)) if len(m) == 4 else None


def label(nd):
    return ((nd.get('content-desc') or '') + ' ' + (nd.get('text') or '')).strip()[:60]


def tap_xy(b):
    sh('shell', 'input', 'tap', str((b[0] + b[2]) // 2), str((b[1] + b[3]) // 2))


def find(rx):
    for nd in nodes():
        if re.search(rx, label(nd)) and box(nd):
            return nd
    return None


def tap(rx, wait=2.5):
    nd = find(rx)
    if nd is None:
        return False
    tap_xy(box(nd)); time.sleep(wait)
    return True


def alive():
    return bool(sh('shell', 'pidof', PKG).strip())


def focus():
    d = sh('shell', 'dumpsys', 'window', 'windows', timeout=60).decode(errors='replace')
    m = re.search(r'mCurrentFocus=Window\{[^ ]+ [^ ]+ ([^}]+)\}', d)
    return m.group(1) if m else ''


def start():
    if not alive():
        sh('shell', 'am', 'force-stop', PKG)
    sh('shell', 'am', 'start', '-W', '-n', f'{PKG}/.MainActivity')
    for _ in range(20):                      # интерфейс в WebView появляется не сразу: ждём вход или нижнее меню
        time.sleep(2)
        ls = [label(nd) for nd in nodes()]
        if any(re.search(r'Продолжить без входа', l) for l in ls):
            tap(r'Продолжить без входа', 4); break
        if any(re.search(r'^Главная$', l) for l in ls):
            break
    tap(r'^Настроить позже$', 2)             # первый запуск: шаги настройки — позже
    for _ in range(6):
        if not tap(r'^(Пропустить|Дальше|Готово|Начать слушать)$', 1.5):
            break
    print('перезапуск: жива', alive(), 'окно', focus()[:60], flush=True)


def crash_log():
    ps = sh('shell', 'ps', '-A', timeout=30).decode(errors='replace')
    out = ['ps: ' + l for l in ps.splitlines() if 'pulse' in l.lower()][:6]
    lg = sh('logcat', '-d', '-v', 'time', timeout=90).decode(errors='replace').splitlines()[-1500:]
    out += [l[:300] for l in lg if re.search(r'pulse|ActivityManager|AndroidRuntime|FATAL|libc |DEBUG  |lowmemory|lmkd|chromium|backtrace|#\d\d pc|Process .* died|ANR|WindowManager.*Window\{', l, re.I)][-60:]
    return out
    lg = ''
    return [l[:300] for l in lg.splitlines() if re.search(r'ru\.pulse|ActivityManager.*(died|Killing|crash)|AndroidRuntime|FATAL|libc |DEBUG  |lowmemory|lmkd|chromium.*(Uncaught|crash|Renderer)|backtrace|#\d\d pc', l)][-40:]


SCR = sh('shell', 'wm', 'size').decode()
H = int(re.findall(r'(\d+)x(\d+)', SCR)[-1][1]) if re.findall(r'(\d+)x(\d+)', SCR) else 2400
TABS = [('Главная', r'^Главная$'), ('Стопка', r'^Стопка$'), ('Поиск', r'^Поиск$'), ('Моя музыка', r'^Моя музыка$'), ('Сообщения', r'^Сообщения$'), ('Профиль', r'Профиль и настройки')]
DANGER = re.compile(r'Выйти|Удалить аккаунт|Сбросить|Стереть|Удалить все|Забыть')
res = {'tabs': {}, 'crashes': [], 'anr': [], 'left': [], 'taps': 0}
sh('logcat', '-c')
sh('logcat', '-G', '8M')
start()
for name, rx in TABS:
    if not tap(rx, 3):
        res['tabs'][name] = 'вкладка не найдена'; continue
    seen, items = set(), []
    for nd in nodes():
        b = box(nd)
        if not b or nd.get('clickable') != 'true' or nd.get('package') != PKG:
            continue
        if b[1] > H - 260 or b[3] - b[1] < 8 or b[2] - b[0] < 8:   # нижнее меню и мини-плеер — отдельно (вкладки)
            continue
        lb = label(nd); k = lb + str(b[1] // 40)
        if k in seen:
            continue
        seen.add(k); items.append((lb, b))
    out = []
    for lb, b in items[:LIM]:
        if DANGER.search(lb):
            out.append([lb, 'пропущено (необратимое)']); continue
        tap(rx, 2.0)                          # с чистой вкладки
        tap_xy(b); res['taps'] += 1; time.sleep(2.5)
        f = focus(); st = 'ok'
        if not alive():
            time.sleep(3)
        if not alive():
            st = 'ПРОГРАММА ЗАКРЫЛАСЬ'; res['crashes'].append([name, lb])
            if len(res.setdefault('crash_logs', [])) < 3:
                res['crash_logs'].append({'tap': name + ' / ' + lb, 'log': crash_log()})
        elif re.search(r'Application Not Responding|isn.t responding|не отвечает', f):
            st = 'НЕ ОТВЕЧАЕТ'; res['anr'].append([name, lb]); sh('shell', 'input', 'keyevent', '66')
        elif PKG not in f and f:
            st = 'ушла в ' + f[:60]; res['left'].append([name, lb, f[:60]])
        out.append([lb or '(без подписи)', st])
        if not alive() or (PKG not in focus()):
            start()
        if not tap(rx, 1.5):
            sh('shell', 'input', 'keyevent', '4'); time.sleep(1.2)
            if not alive() or (PKG not in focus()):
                start()
            tap(rx, 1.5)
    res['tabs'][name] = out
    print('вкладка', name, 'элементов', len(items), 'нажато', len(out))

log = sh('logcat', '-d', '-v', 'time', timeout=60).decode(errors='replace')
js = [l for l in log.splitlines() if re.search(r'Uncaught|TypeError|ReferenceError|Unhandled', l) and re.search(r'chromium|Console|Tauri', l)]
res['js_errors'] = js[:40]
res['adb_errors'] = ADB_ERR
res['fatal'] = [l for l in log.splitlines() if re.search(r'FATAL EXCEPTION|panicked|SIGSEGV|SIGABRT', l)][:20]
print('CRAWL ' + json.dumps(res, ensure_ascii=False))
