import Foundation

// Runs on macOS without an installed simulator.
@main
enum LayoutTests {
    static func main() {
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
            let size = CGSize(width: CGFloat(width), height: CGFloat(height))
            let minimum = size.height > size.width ? min(360, size.height * 0.39) : min(120, size.height * 0.3)
            for video in [CGSize(width: 1920, height: 1080), CGSize(width: 2560, height: 1600),
                          CGSize(width: 1080, height: 1920), CGSize(width: 3440, height: 1440)] {
                let fitBelow = min(size.width / video.width, (size.height - minimum) / video.height)
                let fitBeside = min((size.width - 240) / video.width, size.height / video.height)
                let expectedSide = width > height && fitBeside > fitBelow
                var previous = size
                for zoom: CGFloat in [1, 1.25, 1.5, 2, 3, 4, 5] {
                    let pad = TrackpadLayout(in: size, video: video, zoom: zoom)
                    precondition(pad.onRight == expectedSide && pad.visible)
                    precondition(pad.bottom <= previous.height && pad.right <= previous.width)
                    precondition((pad.bottom == 0) != (pad.right == 0))
                    let fit = min(pad.viewport.width / video.width, pad.viewport.height / video.height)
                    precondition(abs(fit - (expectedSide ? fitBeside : fitBelow)) < 0.0001)
                    precondition(abs(size.width - pad.viewport.width - pad.right) < 0.001)
                    precondition(abs(size.height - pad.viewport.height - pad.bottom) < 0.001)
                    precondition(!TrackpadLayout(in: size, video: video, zoom: zoom, enabled: false).visible)
                    previous = CGSize(width: pad.right, height: pad.bottom)
                    checks += 1
                }
            }
        }
        print("Verified \(checks) trackpad placements")
        for os in ["darwin", "Darwin 25", "macOS", "Linux"] { precondition(!isWindowsDesktop(os)) }
        for os in ["Win32", "Windows 11"] { precondition(isWindowsDesktop(os)) }
        print("Verified \(cases.count) layouts and six host names")
    }
}
