# 23.12 значок программы на выбор: входы в программу (activity-alias) в готовом проекте Android.
# Настоящее окно переименовывается в PulseActivity, а имя MainActivity получает вход с обычным значком: у тех, кто
# обновляется, ярлык на главном экране ведёт на MainActivity и остаётся рабочим. Остальные входы выключены, их включает
# plugins/pulse-mobile (AppIcon.kt). Имена входов менять и удалять нельзя.
import re, sys, glob, os
main = sys.argv[1]
IDS = ['skladka', 'bumaga', 'piksel', 'perlamutr', 'st-vinil', 'st-hrom', 'st-strelka', 'st-kasseta', 'st-disk', 'st-klavisha']
k = glob.glob(main + '/java/**/MainActivity.kt', recursive=True); assert len(k) == 1, k
s = open(k[0], encoding='utf-8').read(); assert re.search(r'class MainActivity\b', s)
open(os.path.join(os.path.dirname(k[0]), 'PulseActivity.kt'), 'w', encoding='utf-8').write(re.sub(r'\bMainActivity\b', 'PulseActivity', s)); os.remove(k[0])
p = main + '/AndroidManifest.xml'; m = open(p, encoding='utf-8').read()
a = re.search(r'<activity\b[^>]*android:name="\.MainActivity".*?</activity>', m, re.S); assert a, 'нет MainActivity'
act = a.group(0)
fl = [f for f in re.findall(r'\s*<intent-filter\b.*?</intent-filter>', act, re.S) if 'android.intent.action.MAIN' in f]; assert len(fl) == 1, fl
# relinquishTaskIdentity: без него окно, открытое значком, навсегда записано на этот значок, и Android закрывает окно, когда
# значок меняют (AppIcon.own)
new = act.replace(fl[0], '').replace('android:name=".MainActivity"', 'android:name=".PulseActivity"\n            android:relinquishTaskIdentity="true"')
assert 'relinquishTaskIdentity' in new
def alias(name, icon, on, rnd):
    return f'''
        <activity-alias
            android:name=".{name}"
            android:targetActivity=".PulseActivity"
            android:label="@string/main_activity_title"
            android:icon="@mipmap/{icon}"
            android:roundIcon="@mipmap/{rnd}"
            android:enabled="{on}"
            android:exported="true">{fl[0]}
        </activity-alias>'''
out = new + alias('MainActivity', 'ic_launcher', 'true', 'ic_launcher_round')
for i in IDS:
    n = i.replace('-', '_'); r = main + '/res/mipmap-anydpi-v26/ic_app_' + n + '.xml'; assert os.path.exists(r), r
    out += alias('Icon_' + n, 'ic_app_' + n, 'false', 'ic_app_' + n)
open(p, 'w', encoding='utf-8').write(m.replace(act, out)); print('входов:', 1 + len(IDS))
