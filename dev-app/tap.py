# нажать на подпись на экране: tap.py "текст" [last]
import re,subprocess,sys
x=subprocess.run("adb shell uiautomator dump /sdcard/u.xml >/dev/null; adb shell cat /sdcard/u.xml",shell=True,capture_output=True,text=True).stdout
m=[n for n in re.findall(r"<node [^>]*>",x) if sys.argv[1] in n]; print("DEV нашёл",len(m),sys.argv[1])
if m:
    a,b,c,d=map(int,re.search(r'bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"',m[-1 if len(sys.argv)>2 else 0]).groups()); subprocess.run(["adb","shell","input","tap",str((a+c)//2),str((b+d)//2)])
