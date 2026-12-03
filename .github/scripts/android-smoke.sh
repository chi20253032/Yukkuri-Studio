#!/usr/bin/env bash
# Android emulator smoke test: install, launch, create a project, add a line, capture screens + crashes.
set -u
APK=$(ls YukkuriStudio-*.apk | head -1)
OUT=android-smoke
mkdir -p "$OUT"
adb install -r "$APK" | tee "$OUT/install.txt"
adb logcat -c
adb shell am start -W -n studio.yukkuri/.MainActivity | tee "$OUT/start.txt"
sleep 20
adb exec-out screencap -p > "$OUT/a-home.png"

tap_text() {
  adb shell uiautomator dump /sdcard/ui.xml >/dev/null 2>&1
  adb pull /sdcard/ui.xml "$OUT/ui.xml" >/dev/null 2>&1
  local b
  b=$(python3 - "$OUT/ui.xml" "$1" <<'P'
import re, sys
xml = open(sys.argv[1], encoding="utf-8").read()
for m in re.finditer(r'<node [^>]*>', xml):
    n = m.group(0)
    if sys.argv[2] in n:
        b = re.search(r'bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', n)
        if b:
            x1, y1, x2, y2 = map(int, b.groups())
            print((x1 + x2) // 2, (y1 + y2) // 2)
            break
P
)
  if [ -n "$b" ]; then adb shell input tap $b; echo "tapped $1 at $b"; else echo "NOT FOUND: $1"; fi
}

tap_text "新規プロジェクト" | tee -a "$OUT/steps.txt"
sleep 12
adb exec-out screencap -p > "$OUT/b-editor.png"
tap_text "セリフを入力" | tee -a "$OUT/steps.txt"
sleep 2
adb shell input text "yukkuri"
adb shell input keyevent 66
sleep 15
adb exec-out screencap -p > "$OUT/c-line-added.png"
adb shell input keyevent 4
sleep 5
adb exec-out screencap -p > "$OUT/d-back-home.png"

adb logcat -d > "$OUT/logcat.txt"
grep -E "FATAL EXCEPTION|E AndroidRuntime: Process: studio.yukkuri|panicked at|UnsatisfiedLinkError" -A25 "$OUT/logcat.txt" > "$OUT/crashes.txt" || true
pid=$(adb shell pidof studio.yukkuri | tr -d '\r')
echo "app pid after test: ${pid:-NOT RUNNING}" | tee -a "$OUT/steps.txt"
[ -s "$OUT/crashes.txt" ] && echo "CRASH DETECTED" | tee -a "$OUT/steps.txt"
exit 0
