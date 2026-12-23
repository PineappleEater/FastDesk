import Foundation

/// Use the actual navigation content bounds. An iPad split window can be narrower than a phone.
struct MobileLayout {
    let size: CGSize
    let oneOnlineDevice: Bool
    let largeText: Bool

    var split: Bool {
        oneOnlineDevice && !largeText && size.width >= 720 && size.width >= size.height * 1.2
    }

    var short: Bool { size.height < 490 }
    var contentWidth: CGFloat {
        min(size.width, split ? 1280 : oneOnlineDevice ? 720 : 1440)
    }
    var previewHeight: CGFloat {
        short ? max(124, size.height - (split ? 80 : largeText ? 218 : 150)) : max(250, size.height * 0.62)
    }
    var settingsWidth: CGFloat {
        let usable = max(0, contentWidth - 56)
        return short ? usable / 2 : min(usable / 2, max(320, min(440, usable * 0.38)))
    }

    var columns: Int {
        if split { return 2 }
        if oneOnlineDevice { return 1 }
        return min(4, max(1, Int((contentWidth - 20) / (largeText ? 492 : 344))))
    }
}

func isWindowsDesktop(_ os: String) -> Bool {
    let lower = os.lowercased()
    return lower.contains("win") && !lower.contains("darwin")
}

/// The leading rail is outside the video/input view. The trackpad is inside
/// that view so a drag can continue across its boundary. Keyboard height
/// never decides which edge the controls use.
struct TrackpadLayout {
    static let rail: CGFloat = 60
    static let row: CGFloat = 44
    static let gap: CGFloat = 8
    let viewport: CGSize
    let maximumViewport: CGSize
    let right: CGFloat
    let bottom: CGFloat

    var onRight: Bool { right > 0 }
    var visible: Bool { right > 0 || bottom > 0 }

    init(in size: CGSize, video: CGSize, zoom: CGFloat, enabled: Bool = true, landscape: Bool, typing: Bool = false) {
        let w = max(1, size.width)
        let h = max(1, size.height)
        guard enabled, h >= (landscape ? 116 : 230), w > 1 else {
            viewport = CGSize(width: w, height: h)
            maximumViewport = viewport
            right = 0
            bottom = 0
            return
        }
        let aspect = video.width > 0 && video.height > 0 ? video.width / video.height : 0
        if landscape {
            // The 60pt rail and 180pt pad together cost the same width as
            // the previous single 240pt pad. Use spare room for the pad.
            let minimum = min(180, w * 0.40)
            maximumViewport = CGSize(width: w - minimum, height: h)
            right = aspect > 0 && !typing ? max(minimum, w - h * aspect * max(1, zoom)) : minimum
            bottom = 0
        } else {
            // One thumb's reach. The rest stays with the picture, whose empty
            // border is room for a second hand to zoom.
            bottom = min(340, h * 0.37)
            maximumViewport = CGSize(width: w, height: h - bottom)
            right = 0
        }
        viewport = CGSize(width: w - right, height: h - bottom)
    }

    static func lift(_ safeBottom: CGFloat) -> CGFloat { max(12, safeBottom) }

    /// Height of the portrait pad with its two mouse keys, above the button row.
    func surface(safeBottom: CGFloat) -> CGFloat {
        max(0, bottom - Self.lift(safeBottom) - Self.row - 2 * Self.gap)
    }

    /// Zero while the window is too short for keys, for example above the keyboard.
    func keys(safeBottom: CGFloat) -> CGFloat {
        let height = surface(safeBottom: safeBottom)
        return height < 150 ? 0 : min(56, max(44, height * 0.22))
    }
}

/// Use the stable video area, before zoom and keyboard insets. The quality
/// preset supplies a pixel budget, not a fixed orientation.
struct DesktopSize: Equatable {
    let width: Int
    let height: Int

    static func matching(window: CGSize, separate: Bool, limit: Int) -> Self? {
        let wide = window.width > window.height
        let size = CGSize(width: window.width - (wide && separate ? TrackpadLayout.rail : 0),
                          height: window.height)
        guard size.width > 1, size.height > 1 else { return nil }
        let area = TrackpadLayout(in: size, video: CGSize(width: 0, height: 0), zoom: 1, enabled: separate,
                                  landscape: wide).maximumViewport
        let scale = CGFloat(limit) / max(area.width, area.height)
        func aligned(_ length: CGFloat) -> Int { Int((length * scale / 8).rounded()) * 8 }
        return Self(width: max(640, aligned(area.width)), height: max(480, aligned(area.height)))
    }
}

/// Preserve the user's view separately from the transient keyboard crop.
struct TypingViewport {
    let zoom: CGFloat
    let pan: CGPoint
    let picture: CGSize

    func focused(in area: CGSize, video: CGSize, anchor: CGPoint) -> (zoom: CGFloat, pan: CGPoint) {
        guard video.width > 0, video.height > 0, area.width > 1, area.height > 1 else { return (zoom, pan) }
        let fit = min(area.width / video.width, area.height / video.height)
        let width = video.width * fit
        let height = video.height * fit
        // Keep at least the pre-keyboard reading size, including an existing
        // manual zoom. The native translator supports up to 5×.
        let scale = min(5, max(1.5, picture.width / width * max(zoom, 1.5)))
        func offset(_ point: CGFloat, _ length: CGFloat, _ span: CGFloat) -> CGFloat {
            let overflow = max(0, (length * scale - span) / 2)
            return max(-overflow, min(overflow, (0.5 - point) * length * scale))
        }
        return (scale, CGPoint(x: offset(anchor.x, width, area.width),
                               y: offset(anchor.y, height, area.height)))
    }
}
