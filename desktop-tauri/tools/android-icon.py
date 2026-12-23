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
def start(cur, *x): sh('shell', 'am', 'force-stop', PKG); time.sleep(3); sh('logcat', '-c'); print('  пуск', cur, sh('shell', 'am', 'start', '-W', '-n', f'{PKG}/{cur}', *x).replace('\n', ' | ')[:260])
def pick(cur, id, name, media=False):
    start(cur, '--es', 'pulse_test_icon', id, *(['--ez', 'pulse_test_media', 'true'] if media else [])); time.sleep(45 if media else 20)
    t = 'музыка, ' if media else ''; p = pid(); b = entries(); sh('shell', 'input', 'keyevent', 'HOME'); time.sleep(6); e = entries()
    ok(f'{t}{id}: пока окно открыто, вход прежний', len(b) == 1 and b != e, b)
    ok(f'{t}{id}: после «Домой» вход новый и один', len(e) == 1 and e[0].endswith(name), e)
    time.sleep(16); ok(f'{t}{id}: через 20 секунд программа жива', p and pid() == p, f'{p} → {pid()}')   # система закрывает окно с задержкой 10 секунд
    if not p or pid() != p: print('  ЖУРНАЛ', *[l[:230] for l in sh('logcat', '-d', '-b', 'all').splitlines() if re.search(r'am_crash|am_proc_died|am_kill|am_proc_start|am_anr|wm_task_removed|wm_finish|FATAL|E AndroidRuntime|F libc|F DEBUG|Force stopping|panick', l) and (PKG in l or re.search('AndroidRuntime|libc|DEBUG|panick', l))][:60], sep='\n    ')
    print('  задача', re.findall(r'(?:intent=\{[^}]*' + re.escape(PKG) + r'[^}]*\})', sh('shell', 'dumpsys', 'activity', 'recents'))[:2])
    drawer('значок-' + id); sh('shell', 'monkey', '-p', PKG, '-c', 'android.intent.category.LAUNCHER', '1'); time.sleep(6)
    top = sh('shell', 'dumpsys', 'activity', 'activities'); ok(f'{t}{id}: новый значок открывает то же окно', pid() == p and bool(re.search(r'(top|m)ResumedActivity.*' + re.escape(PKG), top)))
    print(*[l[33:200] for l in sh('logcat', '-d', '-s', 'PulsePlugin:*').splitlines() if 'знач' in l or 'окно' in l], sep='\n')
pick('.MainActivity', 'st-vinil', '.Icon_st_vinil'); pick('.Icon_st_vinil', 'bumaga', '.Icon_bumaga', True); pick('.PulseActivity', 'klassika', '.MainActivity')
sh('shell', 'am', 'force-stop', PKG); sh('uninstall', PKG); print('ЗНАЧОК ИТОГ', 'всё хорошо' if not bad else 'сбои: ' + '; '.join(bad))
