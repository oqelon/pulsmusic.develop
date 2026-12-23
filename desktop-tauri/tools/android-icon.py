# 23.12 смена значка на эмуляторе: выбор → «Домой» → вход сменился, программа не закрылась, запуск новым входом поднимает
# то же окно; потом обратно на обычный. Снимки — экран со всеми программами
import os, re, subprocess, sys, time
apk, out = sys.argv[1], sys.argv[2]; PKG = 'ru.pulse.music'; os.makedirs(out, exist_ok=True); bad = []
def sh(*a, t=90): return subprocess.run(['adb', *a], capture_output=True, timeout=t).stdout.decode(errors='replace')
def ok(name, c, info=''): print('ЗНАЧОК', 'ок ' if c else 'СБОЙ', name, info); (c or bad.append(name))
def entries(): return re.findall(re.escape(PKG) + r'/\S+', sh('shell', 'cmd', 'package', 'query-activities', '--brief', '-a', 'android.intent.action.MAIN', '-c', 'android.intent.category.LAUNCHER'))
def pid(): return sh('shell', 'pidof', PKG).strip()
def drawer(n):
    sh('shell', 'input', 'keyevent', 'HOME'); time.sleep(3); sh('shell', 'input', 'swipe', '540', '2000', '540', '400', '250'); time.sleep(4)
    open(f'{out}/{n}.png', 'wb').write(subprocess.run(['adb', 'exec-out', 'screencap', '-p'], capture_output=True, timeout=60).stdout); sh('shell', 'input', 'keyevent', 'HOME'); time.sleep(1)
print(sh('install', '-r', '-g', apk, t=240).strip()); e = entries(); ok('после установки вход один и прежний', len(e) == 1 and e[0].endswith('.MainActivity'), e)
def pick(cur, id, name):
    sh('shell', 'am', 'force-stop', PKG); sh('logcat', '-c'); sh('shell', 'am', 'start', '-W', '-n', f'{PKG}/{cur}', '--es', 'pulse_test_icon', id); time.sleep(20)
    p = pid(); b = entries(); sh('shell', 'input', 'keyevent', 'HOME'); time.sleep(6); e = entries()
    ok(f'{id}: пока окно открыто, вход прежний', len(b) == 1 and b[0].endswith(cur.split('.')[-1]), b)
    ok(f'{id}: после «Домой» вход новый и один', len(e) == 1 and e[0].endswith(name), e); ok(f'{id}: программа не закрылась', p and pid() == p, f'{p} → {pid()}')
    drawer('значок-' + id); sh('shell', 'monkey', '-p', PKG, '-c', 'android.intent.category.LAUNCHER', '1'); time.sleep(5)
    top = sh('shell', 'dumpsys', 'activity', 'activities'); n = len(set(re.findall(r'ActivityRecord\{\S+ u0 ' + re.escape(PKG) + r'/\S+ t(\d+)', top)))
    ok(f'{id}: новым входом открылось то же окно', pid() == p and n == 1 and 'PulseActivity' in top, f'задач {n}'); print(sh('logcat', '-d', '-s', 'PulsePlugin:*').split('значок')[-1][:80])
pre = e[0].split('/')[1].rsplit('.', 1)[0] if e else ''
pick(pre + '.MainActivity', 'st-vinil', '.Icon_st_vinil'); pick(pre + '.Icon_st_vinil', 'bumaga', '.Icon_bumaga'); pick(pre + '.Icon_bumaga', 'klassika', '.MainActivity')
sh('shell', 'am', 'force-stop', PKG); sh('uninstall', PKG); print('ЗНАЧОК ИТОГ', 'всё хорошо' if not bad else 'сбои: ' + '; '.join(bad))
