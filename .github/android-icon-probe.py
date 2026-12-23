import re, subprocess, sys, time
PKG = 'ru.pulse.music'
def sh(*a, t=90): return subprocess.run(['adb', *a], capture_output=True, timeout=t).stdout.decode(errors='replace')
print(sh('install', '-r', '-g', sys.argv[1], t=240))
def log(name):
    for l in sh('logcat', '-d', '-b', 'all').splitlines():
        if re.search(r'(PulsePlugin|AndroidRuntime|FATAL|Fatal|tombstone|DEBUG  |am_crash|am_kill|am_proc_died|am_proc_start|ActivityTaskManager: START|ActivityManager: (Killing|Force|Process)|RustStdout|panick|libc    ).*', l) and (PKG in l or re.search('AndroidRuntime|DEBUG|Rust|libc|PulsePlugin', l)): print('ЖУРНАЛ', name, l[:250])
def go(name, *a):
    sh('logcat', '-c'); print('ПРОБА', name, 'старт:', sh('shell', 'am', 'start', '-W', '-n', *a).replace('\n', ' | ')[:300]); 
    for k in range(5): time.sleep(4); print('ПРОБА', name, k, 'pid', sh('shell', 'pidof', PKG).strip() or 'НЕТ')
go('1 вход', PKG + '/.MainActivity', '--es', 'pulse_test_icon', 'st-vinil'); sh('shell', 'input', 'keyevent', 'HOME'); time.sleep(6)
sh('shell', 'monkey', '-p', PKG, '-c', 'android.intent.category.LAUNCHER', '1'); time.sleep(12); print('ПРОБА после monkey pid', sh('shell', 'pidof', PKG).strip()); log('1')
sh('shell', 'am', 'force-stop', PKG)
go('2 окно', PKG + '/.PulseActivity', '--es', 'pulse_test_icon', 'bumaga'); log('2'); sh('shell', 'am', 'force-stop', PKG)
go('3 вход', PKG + '/.Icon_st_vinil'); log('3')
