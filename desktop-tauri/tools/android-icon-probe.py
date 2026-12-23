# почему «Пульс» закрывается при смене входа: запуск входом (alias) и запуск самим окном, журнал системы после «Домой»
import re, subprocess, sys, time
PKG = 'ru.pulse.music'
def sh(*a, t=90): return subprocess.run(['adb', *a], capture_output=True, timeout=t).stdout.decode(errors='replace')
print(sh('install', '-r', '-g', sys.argv[1], t=240))
def run(name, comp, icon):
    sh('shell', 'am', 'force-stop', PKG); sh('logcat', '-c'); sh('shell', 'am', 'start', '-W', '-n', f'{PKG}/{comp}', '--es', 'pulse_test_icon', icon); time.sleep(18)
    p = sh('shell', 'pidof', PKG).strip(); r = sh('shell', 'dumpsys', 'activity', 'recents')
    print('ПРОБА', name, 'pid', p, '|', [l.strip()[:160] for l in r.splitlines() if PKG in l and ('intent=' in l or 'realActivity' in l or 'origActivity' in l)][:5])
    sh('shell', 'input', 'keyevent', 'HOME'); time.sleep(8); q = sh('shell', 'pidof', PKG).strip(); print('ПРОБА', name, 'после «Домой»:', 'ЖИВ' if p and p == q else f'ЗАКРЫЛСЯ {q}')
    for l in sh('logcat', '-d', '-b', 'all').splitlines():
        if re.search(r'значок|wm_task_removed|wm_finish|wm_destroy|am_kill|am_proc_died|am_crash|FATAL|Fatal signal|remove task|' + r'Killing \d+:' + PKG.replace('.', r'\.'), l): print('   ', l[:260])
run('вход', '.MainActivity', 'st-vinil'); run('само окно', '.PulseActivity', 'bumaga'); run('само окно, без смены', '.PulseActivity', 'bumaga')
