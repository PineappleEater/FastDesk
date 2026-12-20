#!/bin/bash
set -euo pipefail
if [ "$1" = build ]; then
  dest=apps/mobile/android/app/src/main/res/drawable-nodpi
  mkdir -p "$dest"
  cp web/site/public/wallpapers/win-studio.jpg "$dest/studio.jpg"
  cp web/site/public/wallpapers/mac-alpine.jpg "$dest/alpine.jpg"
  python3 - <<'PY'
from pathlib import Path
p=Path('apps/mobile/android/app/src/main/java/com/fastdesk/mobile')
f=p/'MainActivity.kt'
s=f.read_text()
s=s[:s.index('class MainActivity :')] + '''
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            val dark = isSystemInDarkTheme()
            val colors = if (dark) FastDeskDarkColors else FastDeskLightColors
            SideEffect { applySystemBars(dark, colors.surface) }
            MaterialTheme(colorScheme = colors) {
                if (intent.getStringExtra("page") == "pairing") {
                    OnboardingScreen(WorkspaceConfig(), {}, {}, ThemePreference.SYSTEM, {}, {})
                } else DeviceListScreen(WorkspaceConfig(), emptyList(), "7fab321047856ec5", ThemePreference.SYSTEM,
                    {}, {}, {}, {_,_->}, {_,_->})
            }
        }
    }
}
'''
f.write_text(s)
f=p/'DeviceListScreen.kt'
s=f.read_text()
assert s.count('\n        refreshPeers().await()')==1
s=s.replace('\n        refreshPeers().await()', '''
        peers = listOf(
            PeerDevice("one","Studio-PC","Windows","one",codec_summary="HEVC 10-bit 4:4:4",link_mode="lan",rtt_ms=5),
            PeerDevice("two","MacBook Pro","macOS","two",codec_summary="HEVC",link_mode="relay",rtt_ms=46),
            PeerDevice("three","Office-Laptop","Windows","three",online=false)
        )
        previews = mapOf("one" to BitmapFactory.decodeResource(context.resources, R.drawable.studio), "two" to BitmapFactory.decodeResource(context.resources, R.drawable.alpine))''')
f.write_text(s)
PY
  cd apps/mobile/android
  gradle --console=plain assembleDebug
  exit 0
fi
mkdir shots
export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"
sdkmanager "platform-tools" "emulator" "system-images;android-35;google_apis;x86_64"
export ANDROID_AVD_HOME="$RUNNER_TEMP/avds"
mkdir -p "$ANDROID_AVD_HOME"
echo no | avdmanager create avd -n Review -k "system-images;android-35;google_apis;x86_64" --device pixel_6
if [ ! -e "$ANDROID_AVD_HOME/Review.ini" ]; then
  ini=$(find "$HOME" "$RUNNER_TEMP" -iname Review.ini -print -quit)
  test -n "$ini"
  export ANDROID_AVD_HOME="$(dirname "$ini")"
fi
emulator -list-avds | grep Review
command -v setfacl || (sudo apt-get update && sudo apt-get install -y acl)
sudo setfacl -m "u:$(id -un):rw" /dev/kvm
emulator -avd Review -gpu swiftshader_indirect -no-window -no-audio -no-snapshot -no-boot-anim -no-metrics > /tmp/avd.log 2>&1 &
trap 'tail -15 /tmp/avd.log; adb emu kill || true' EXIT
timeout 100 adb wait-for-device
for i in $(seq 1 90); do
  if adb shell getprop sys.boot_completed | grep -q 1; then break; fi
  sleep 2
done
adb install apps/mobile/android/app/build/outputs/apk/debug/app-debug.apk
adb shell input keyevent 82
for size in 1080x2340 1920x1440 960x1728; do
  density=480
  if [ "$size" = 1920x1440 ]; then density=320; fi
  if [ "$size" = 960x1728 ]; then adb shell settings put system font_scale 2.0; fi
  adb shell wm size "$size"
  adb shell wm density "$density"
  for dark in no yes; do
    adb shell cmd uimode night "$dark"
    adb shell am start -S -W -n com.fastdesk.mobile/.MainActivity --es page pairing
    sleep 3
    adb exec-out screencap -p > "shots/pairing-$size-$dark.png"
    adb shell am start -S -W -n com.fastdesk.mobile/.MainActivity
    sleep 5
    adb exec-out screencap -p > "shots/android-$size-$dark.png"
    adb shell dumpsys activity activities | grep -m1 mResumedActivity || true
  done
done
