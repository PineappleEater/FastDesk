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
        for os in ["darwin", "Darwin 25", "macOS", "Linux"] { precondition(!isWindowsDesktop(os)) }
        for os in ["Win32", "Windows 11"] { precondition(isWindowsDesktop(os)) }
        print("Verified \(cases.count) layouts and six host names")
    }
}
