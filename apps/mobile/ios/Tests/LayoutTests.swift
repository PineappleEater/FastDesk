import Foundation

// Runs on macOS without an installed simulator.
@main
enum LayoutTests {
    static func main() {
        let phone = CGSize(width: 440, height: 860)
        let landscape = CGSize(width: 832, height: 420)
        precondition(DesktopSize.matching(window: phone, separate: false, limit: 1920)
            == DesktopSize(width: 984, height: 1920))
        precondition(DesktopSize.matching(window: phone, separate: true, limit: 1920)
            == DesktopSize(width: 1560, height: 1920))
        precondition(DesktopSize.matching(window: landscape, separate: true, limit: 1920)
            == DesktopSize(width: 1920, height: 1360))
        precondition(DesktopSize.matching(window: CGSize(width: 0, height: 0), separate: true, limit: 1920) == nil)
        let video = CGSize(width: 1920, height: 1080)
        let before = TypingViewport(zoom: 1, pan: CGPoint(x: 0, y: 0), picture: CGSize(width: 592, height: 333))
        let input = CGSize(width: 592, height: 174)
        for end in [0.0, 0.1, 0.5, 0.8, 1.0] {
            let focused = before.focused(in: input, video: video, anchor: CGPoint(x: end, y: end))
            let scale = 174 / video.height * focused.zoom
            precondition(abs(video.width * scale - 888) < 0.01)
            let x = input.width / 2 + (end - 0.5) * video.width * scale + focused.pan.x
            let y = input.height / 2 + (end - 0.5) * video.height * scale + focused.pan.y
            precondition(x >= -0.01 && x <= input.width + 0.01)
            precondition(y >= -0.01 && y <= input.height + 0.01)
        }
        let manual = TypingViewport(zoom: 2, pan: CGPoint(x: 50, y: 25), picture: before.picture)
        let enlarged = manual.focused(in: input, video: video, anchor: CGPoint(x: 0.7, y: 0.4))
        precondition(enlarged.zoom > 3.8 && enlarged.pan.x < 0 && enlarged.pan.y > 0)
        print("Verified adaptive sizes and keyboard focus")

        let cases: [(Int, Int, Bool, Bool, Int)] = [
            (320, 540, true, false, 1), (390, 730, true, false, 1),
            (744, 298, true, false, 2), (834, 1090, true, false, 1),
            (1194, 760, true, false, 2), (1194, 760, true, true, 1),
            (592, 768, true, false, 1), (834, 1090, false, false, 2),
            (1194, 760, false, false, 3), (1194, 760, false, true, 2)
        ]
        for (width, height, single, large, columns) in cases {
            let layout = MobileLayout(size: CGSize(width: CGFloat(width), height: CGFloat(height)),
                                      oneOnlineDevice: single, largeText: large)
            precondition(layout.columns == columns)
            precondition(layout.split == (single && columns == 2))
            precondition(layout.previewHeight > 0 && layout.previewHeight < CGFloat(height))
            if layout.split {
                precondition(layout.settingsWidth >= 320)
                precondition(layout.settingsWidth <= (layout.contentWidth - 56) / 2)
            }
        }
        var checks = 0
        for (width, height, _, _, _) in cases + [(830, 420, true, false, 2), (1210,782,true,false,2)] {
            let wide = width > height
            let size = CGSize(width: CGFloat(width) - (wide ? TrackpadLayout.rail : 0), height: CGFloat(height))
            let minimum = min(340, size.height * 0.37)
            for video in [CGSize(width: 1920, height: 1080), CGSize(width: 2560, height: 1600),
                          CGSize(width: 1080, height: 1920), CGSize(width: 3440, height: 1440)] {
                let fitBelow = min(size.width / video.width, (size.height - minimum) / video.height)
                let fitBeside = min((size.width - min(180, size.width * 0.40)) / video.width, size.height / video.height)
                var previous = size
                for zoom: CGFloat in [1, 1.25, 1.5, 2, 3, 4, 5] {
                    let pad = TrackpadLayout(in: size, video: video, zoom: zoom, landscape: wide)
                    precondition(pad.onRight == wide && pad.visible)
                    precondition(pad.bottom <= previous.height && pad.right <= previous.width)
                    precondition(wide || pad.bottom == minimum)
                    precondition((pad.bottom == 0) != (pad.right == 0))
                    let fit = min(pad.viewport.width / video.width, pad.viewport.height / video.height)
                    precondition(abs(fit - (wide ? fitBeside : fitBelow)) < 0.0001)
                    precondition(abs(size.width - pad.viewport.width - pad.right) < 0.001)
                    precondition(abs(size.height - pad.viewport.height - pad.bottom) < 0.001)
                    precondition(!TrackpadLayout(in: size, video: video, zoom: zoom, enabled: false, landscape: wide).visible)
                    previous = CGSize(width: pad.right, height: pad.bottom)
                    checks += 1
                }
            }
        }
        let reduced = CGSize(width: 440, height: 300)
        let desktop = CGSize(width: 1920, height: 1080)
        precondition(TrackpadLayout(in: reduced, video: desktop, zoom: 1, landscape: false).bottom > 0)
        precondition(TrackpadLayout(in: reduced, video: desktop, zoom: 1, landscape: true).right > 0)
        print("Verified \(checks) trackpad placements")
        checkShortcut()
        for os in ["darwin", "Darwin 25", "macOS", "Linux"] { precondition(!isWindowsDesktop(os)) }
        for os in ["Win32", "Windows 11"] { precondition(isWindowsDesktop(os)) }
        print("Verified \(cases.count) layouts and six host names")
    }

    /// Dropped anywhere, the shortcut rests at an edge and covers no other control.
    static func checkShortcut() {
        var drops = 0
        for size in [CGSize(width: 375, height: 647), CGSize(width: 390, height: 763), CGSize(width: 834, height: 1150),
                     CGSize(width: 844, height: 390), CGSize(width: 1194, height: 814)] {
            for (pad, bar) in [(true, false), (true, true), (false, false), (false, true)] {
                let wide = size.width > size.height
                let controls = StreamControls(size: size, landscape: wide, typing: false, separatePad: pad, topBar: bar,
                                              voiceBar: false, leading: wide ? 47 : 0, bottom: wide ? 21 : 34,
                                              phone: size.width < 834 || size.height < 700,
                                              video: CGSize(width: 1920, height: 1080), zoom: 1)
                let dock = controls.dock(44)
                for x in stride(from: 0, through: size.width, by: 30) {
                    for y in stride(from: 0, through: size.height, by: 30) {
                        let rest = dock.rest(near: CGPoint(x: x, y: y))
                        let slot = dock.slots.contains(rest)
                        precondition(slot || rest.x == dock.travel.minX || rest.x == dock.travel.maxX, "\(size) \(rest)")
                        let button = CGRect(x: rest.x - 22, y: rest.y - 22, width: 44, height: 44)
                        precondition(!dock.others.contains { $0.width > 0 && $0.height > 0 && $0.insetBy(dx: 0.01, dy: 0.01).intersects(button) },
                                     "\(size) \(rest)")
                        precondition(dock.rest(near: rest) == rest)
                        drops += 1
                    }
                }
            }
        }
        print("Verified \(drops) shortcut drops")
    }
}
