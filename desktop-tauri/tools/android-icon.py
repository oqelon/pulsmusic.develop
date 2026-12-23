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
def start(cur, *x): sh('shell', 'am', 'force-stop', PKG); sh('logcat', '-c'); sh('shell', 'am', 'start', '-W', '-n', f'{PKG}/{cur}', *x)
def pick(cur, id, name, alive):
    start(cur, '--es', 'pulse_test_icon', id); time.sleep(20)
    p = pid(); b = entries(); sh('shell', 'input', 'keyevent', 'HOME'); time.sleep(6); e = entries()
    ok(f'{id}: пока окно открыто, вход прежний', len(b) == 1 and b[0] != e[0], b)
    ok(f'{id}: после «Домой» вход новый и один', len(e) == 1 and e[0].endswith(name), e)
    if alive: ok(f'{id}: окно открыто не значком — программа жива', p and pid() == p, f'{p} → {pid()}')
    drawer('значок-' + id); sh('shell', 'monkey', '-p', PKG, '-c', 'android.intent.category.LAUNCHER', '1'); time.sleep(12)
    top = sh('shell', 'dumpsys', 'activity', 'activities'); ok(f'{id}: новый значок открывает «Пульс»', bool(pid()) and bool(re.search(r'(top|m)ResumedActivity.*' + re.escape(PKG), top)))
pick('.MainActivity', 'st-vinil', '.Icon_st_vinil', False); pick('.PulseActivity', 'bumaga', '.Icon_bumaga', True)
# музыка: окно открыто значком, играет «трек» — после «Домой» программа жива и значок ждёт
start('.Icon_bumaga', '--es', 'pulse_test_icon', 'st-disk', '--ez', 'pulse_test_media', 'true'); time.sleep(45); p = pid(); sh('shell', 'input', 'keyevent', 'HOME'); time.sleep(40); e = entries()
ok('музыка играет: программа не закрылась', p and pid() == p, f'{p} → {pid()}'); ok('музыка играет: значок ждёт', len(e) == 1 and e[0].endswith('.Icon_bumaga') and 'значок ждёт' in sh('logcat', '-d', '-s', 'PulsePlugin:*'), e)
pick('.Icon_bumaga', 'klassika', '.MainActivity', False)
sh('shell', 'am', 'force-stop', PKG); sh('uninstall', PKG); print('ЗНАЧОК ИТОГ', 'всё хорошо' if not bad else 'сбои: ' + '; '.join(bad))
