#!/bin/bash
set -euo pipefail
stage="$RUNNER_TEMP/review"
mkdir -p "$stage"
app="$stage/Review.app"
mkdir -p "$app" shots
if [ "$1" = build ]; then
cp -R apps/mobile/ios/FastDeskMobile/Sources "$stage"
cp web/site/public/wallpapers/*.jpg "$app"
python3 - "$stage" <<'PY'
import re,sys,plistlib
from pathlib import Path
stage=Path(sys.argv[1])
path=stage/'Sources'
header=Path('apps/mobile/rust-core/include/fastdesk_mobile.h').read_text()
names=sorted(set(re.findall(r'\b(fastdesk_mobile_\w+)\s*\(',header)))
(stage/'isolated.c').write_text(''.join('void '+x+'(void){__builtin_trap();}\n' for x in names))
info=dict(CFBundleIdentifier='app.fastdesk.review',CFBundleExecutable='Review',CFBundleName='Review',CFBundlePackageType='APPL',CFBundleVersion='1',CFBundleShortVersionString='1.0',CFBundleDevelopmentRegion='en',CFBundleLocalizations=['zh-Hans','en'],MinimumOSVersion='16.0',UIDeviceFamily=[1,2],UILaunchScreen={},UIApplicationSceneManifest={'UIApplicationSupportsMultipleScenes':False})
(stage/'Review.app/Info.plist').write_bytes(plistlib.dumps(info))
def patch(file,before,after):
 f=path/(file+'.swift')
 text=f.read_text()
 assert text.count(before)==1,(file,before)
 f.write_text(text.replace(before,after))
patch('DeviceListView','.task(id: config) {\n                await refreshPeers()', '''.task(id: config) {
                peers = demoPeers
                previews = ["one": UIImage(named: "win-studio.jpg")!, "two": UIImage(named: "mac-alpine.jpg")!]''')
patch('StreamView','isFloatingMenuOpen: Bool = false','isFloatingMenuOpen: Bool = true')
patch('StreamView','streamStatus?.connected == true && (streamStatus?.frames_received ?? 0) > 0','true')
(path/'FastDeskMobileApp.swift').write_text('''
import SwiftUI
let demoPeers = [
    PeerDevice(device_id:"one",hostname:"Studio-PC",os:"Windows",endpoint_id:"one",direct_addrs:[],relay_url:"",media_port:0,sidecar_port:0,codec_summary:"HEVC 10-bit 4:4:4",ssh_user:"",updated_at:0,online:true,link_mode:"lan",rtt_ms:5),
    PeerDevice(device_id:"two",hostname:"MacBook Pro",os:"macOS",endpoint_id:"two",direct_addrs:[],relay_url:"",media_port:0,sidecar_port:0,codec_summary:"HEVC",ssh_user:"",updated_at:0,online:true,link_mode:"relay",rtt_ms:46),
    PeerDevice(device_id:"three",hostname:"Office-Laptop",os:"Windows",endpoint_id:"three",direct_addrs:[],relay_url:"",media_port:0,sidecar_port:0,codec_summary:"",ssh_user:"",updated_at:0,online:false,link_mode:"",rtt_ms:nil)
]
@main struct ReviewApp: App {
 var body: some Scene {
   WindowGroup {
     Group {
       if CommandLine.arguments.contains("pair") {
        WorkspaceOnboardingView(config:.constant(.default),themePreference:.constant(.system),onAddKnownPeer:{_ in},onJoinWorkspace:{_ in})
       } else if CommandLine.arguments.contains("stream") {
        StreamView(peer:demoPeers[0],tunnel:TunnelConnectionInfo(session_id:0,peer_endpoint_id:"one",link_mode:"lan",rtt_ms:5,local_sidecar_port:0,local_media_http_port:0,local_media_https_port:0,local_rtsp_port:0,local_video_udp_port:0,local_control_udp_port:0,local_audio_udp_port:0),config:.default,onDisconnect:{})
       } else {
        DeviceListView(config:.default,knownPeers:[],namespaceId:"7fab321047856ec5",themePreference:.constant(.system),onEditWorkspace:{},onMergeKnownPeers:{_ in},onConnectPeer:{_,_ in})
       }
     }
     .dynamicTypeSize(CommandLine.arguments.contains("large") ? .accessibility2 : .large)
   }
 }
}
''')
f=path/'StreamView.swift'
s=f.read_text()
start=s.index('    var body: some View {',s.index('struct StreamView: View'))
end=s.index('    private var floatingOrbOverlay:',start)
s=s[:start]+'''    var body: some View {
        ZStack {
           Color.black.ignoresSafeArea()
           GeometryReader { geo in
               ZStack(alignment: .topLeading) {
                   let backdrop = CommandLine.arguments.contains("bright") ? "mac-alpine.jpg" : "win-studio.jpg"
                   Image(uiImage: UIImage(named: backdrop)!)
                       .resizable().scaledToFill()
                       .frame(width: geo.size.width, height: geo.size.height)
                       .clipped()
                   VStack(alignment: .leading, spacing: 0) {
                       HStack(spacing: 12) {
                           Image(systemName: "terminal")
                           Text("PowerShell")
                           Spacer()
                           Image(systemName: "minus")
                           Image(systemName: "square")
                           Image(systemName: "xmark")
                       }.padding(12).background(Color.white.opacity(0.10))
                       VStack(alignment: .leading, spacing: 10) {
                           Text("PS  ~  git status").foregroundStyle(.cyan)
                           Text("On branch main")
                           Text("Your branch is up to date.")
                           Text("Working tree clean.")
                           Text("PS  ~  _").foregroundStyle(.cyan)
                       }.padding(14)
                       Spacer()
                   }
                   .font(.system(size: 13, design:.monospaced)).foregroundStyle(.white)
                   .frame(width: geo.size.width * 0.78, height: geo.size.height * 0.45)
                   .background(Color(red:0.09,green:0.105,blue:0.14))
                   .clipShape(RoundedRectangle(cornerRadius: 9))
                   .shadow(radius:16)
                   .offset(x: geo.size.width * 0.07, y:geo.size.height * 0.21)
               }
           }.ignoresSafeArea()
           VStack { topOverlayBar; Spacer() }
           ShortcutSurfaces { floatingOrbOverlay }
        }
    }
''' + s[end:]
f.write_text(s)
PY
sdk="$(xcrun --sdk iphonesimulator --show-sdk-path)"
target=arm64-apple-ios16.0-simulator
xcrun --sdk iphonesimulator clang -isysroot "$sdk" -target "$target" -c "$stage/isolated.c" -o "$stage/isolated.o"
xcrun --sdk iphonesimulator swiftc -sdk "$sdk" -target "$target" -swift-version 5 -j 3 -import-objc-header apps/mobile/ios/FastDeskMobile/Bridging-Header.h -I apps/mobile/rust-core/include "$stage"/Sources/*.swift "$stage/isolated.o" -o "$app/Review"
codesign -s - --force "$app"
exit 0
fi
xcrun simctl list runtimes
for device in "$1"; do
    sim=$(xcrun simctl list devices available -j | python3 -c 'import sys,json; d=json.load(sys.stdin)["devices"]; print(next(x["udid"] for k in sorted(d,reverse=True) if "iOS-26" in k or "iOS-27" in k for x in d[k] if x["name"].startswith(sys.argv[1])))' "$device")
    echo "$device $sim"
    xcrun simctl bootstatus "$sim" -b
    xcrun simctl status_bar "$sim" override --time "9:41" --batteryLevel 100 || true
    xcrun simctl install "$sim" "$app"
    for which in stream-bright; do
        mode=light; lang=zh-Hans; size=regular
        case "$which" in *bright) size=bright;; *dark) mode=dark;; *large) size=large;lang=en;; *english) lang=en;; esac
        xcrun simctl ui "$sim" appearance "$mode"
        xcrun simctl launch --terminate-running-process "$sim" app.fastdesk.review "${which%-*}" "$size" -AppleLanguages "($lang)" -AppleLocale zh_CN
        sleep 15
        xcrun simctl io "$sim" screenshot "shots/$device-$which.png"
        sleep 12
        xcrun simctl io "$sim" screenshot "shots/$device-settled.png"
        xcrun simctl ui "$sim" increase_contrast enabled
        sleep 5
        xcrun simctl io "$sim" screenshot "shots/$device-contrast.png"
    done
    echo "Finished $sim"
done
