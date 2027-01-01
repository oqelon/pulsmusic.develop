#!/usr/bin/env python3
"""01.01.2027 Самый первый запуск: системная картинка Android до нашей заставки — ровный тёмный фон без значка (дальше тему запоминает
PulsePlugin.setBars). Дополняет созданную Tauri тему программы.  android-splash.py <gen/android/app/src/main/res>"""
import glob, os, re, sys
R = sys.argv[1]
bg = '<item name="android:windowBackground">@color/pulse_splash_dark</item>'
v31 = bg + '<item name="android:windowSplashScreenBackground">@color/pulse_splash_dark</item><item name="android:windowSplashScreenAnimatedIcon">@android:color/transparent</item>'
n = 0
for f in glob.glob(R + '/values*/themes.xml'):
    s = open(f, encoding='utf-8').read()
    def put(items):
        t = re.sub(r'(<style\b[^>]*?)\s*/>', r'\1></style>', s)
        return re.sub(r'(<style\b[^>]*>)', lambda m: m.group(1) + items, t)
    d = os.path.basename(os.path.dirname(f)); open(f, 'w', encoding='utf-8').write(put(bg)); o = R + '/' + d + '-v31'; os.makedirs(o, exist_ok=True); open(o + '/themes.xml', 'w', encoding='utf-8').write(put(v31)); n += 1; print(f, '->', put(v31)[:600])
assert n, 'тема программы не найдена'
