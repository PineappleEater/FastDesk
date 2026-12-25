import Foundation

/// Use the actual navigation content bounds. An iPad split window can be narrower than a phone.
struct MobileLayout {
    let size: CGSize
    let oneOnlineDevice: Bool
    let largeText: Bool

    var short: Bool { size.height < 490 }
    var contentWidth: CGFloat {
        min(size.width, oneOnlineDevice ? 720 : 1440)
    }
    var previewHeight: CGFloat {
        short ? max(124, size.height - (largeText ? 218 : 150)) : max(250, size.height * 0.62)
    }

    var columns: Int {
        if oneOnlineDevice { return 1 }
        return min(4, max(1, Int((contentWidth - 20) / (largeText ? 492 : 344))))
    }
}

func isWindowsDesktop(_ os: String) -> Bool {
    let lower = os.lowercased()
    return lower.contains("win") && !lower.contains("darwin")
}

/// The trackpad is inside the video/input view so a drag can continue across
/// its boundary. The buttons are outside, see DockLayout. Keyboard height
/// never decides which edge the pad uses.
struct TrackpadLayout {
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
            let minimum = min(180, w * 0.40)
            maximumViewport = CGSize(width: w - minimum, height: h)
            right = aspect > 0 && !typing ? max(minimum, w - h * aspect * max(1, zoom)) : minimum
            bottom = 0
        } else {
            // One thumb's reach. The rest stays with the picture, whose empty
            // border is room for a second hand to zoom.
            bottom = min(260, h * 0.34)
            maximumViewport = CGSize(width: w, height: h - bottom)
            right = 0
        }
        viewport = CGSize(width: w - right, height: h - bottom)
    }

    /// Height of the portrait pad with its two mouse keys.
    var surface: CGFloat { max(0, bottom - Self.gap) }

    /// Zero while the window is too short for keys, for example above the keyboard.
    var keys: CGFloat { surface < 150 ? 0 : min(56, max(44, surface * 0.22)) }
}

/// Use the stable picture area, before zoom and keyboard insets. The quality
/// preset supplies a pixel budget, not a fixed orientation.
struct DesktopSize: Equatable {
    let width: Int
    let height: Int

    static func matching(canvas size: CGSize, landscape: Bool, separate: Bool, limit: Int) -> Self? {
        guard size.width > 1, size.height > 1 else { return nil }
        let area = TrackpadLayout(in: size, video: CGSize(width: 0, height: 0), zoom: 1, enabled: separate,
                                  landscape: landscape).maximumViewport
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
        return (scale, Self.centered(on: anchor, picture: CGSize(width: width * scale, height: height * scale), in: area))
    }

    /// The pan that brings a point to the middle, as far as the picture reaches the border.
    private static func centered(on point: CGPoint, picture: CGSize, in area: CGSize) -> CGPoint {
        func offset(_ point: CGFloat, _ length: CGFloat, _ span: CGFloat) -> CGFloat {
            let overflow = max(0, (length - span) / 2)
            return max(-overflow, min(overflow, (0.5 - point) * length))
        }
        return CGPoint(x: offset(point.x, picture.width, area.width), y: offset(point.y, picture.height, area.height))
    }

    /// How far from the middle a point gets before the picture moves to keep it in view, as a part of
    /// the view.
    static let room: CGFloat = 0.3

    /// Where to move the picture after the pointer or the caret moved. Nil while it is well in view,
    /// so the picture rests while someone types or moves the pointer a little.
    static func following(_ point: CGPoint, picture: CGSize, pan: CGPoint, in area: CGSize, room: CGFloat = room) -> CGPoint? {
        // Only as far as needed: the picture then follows a moving mouse evenly instead of in leaps.
        func moved(_ point: CGFloat, _ length: CGFloat, _ pan: CGFloat, _ span: CGFloat) -> CGFloat {
            let at = (point - 0.5) * length + pan
            let near = min(span * room, max(-span * room, at))
            let overflow = max(0, (length - span) / 2)
            return at == near ? pan : max(-overflow, min(overflow, pan + near - at))
        }
        let next = CGPoint(x: moved(point.x, picture.width, pan.x, area.width), y: moved(point.y, picture.height, pan.y, area.height))
        return abs(next.x - pan.x) < 0.01 && abs(next.y - pan.y) < 0.01 ? nil : next
    }

    /// Where the picture belongs when it always follows: the mouse is as far across the view as it is
    /// across the desktop. Then both arrive at the edge together, and the picture never has to catch up.
    static func home(_ point: CGPoint, picture: CGSize, in area: CGSize) -> CGPoint {
        CGPoint(x: (0.5 - point.x) * max(0, picture.width - area.width), y: (0.5 - point.y) * max(0, picture.height - area.height))
    }

    /// The next step on the way there. Two fingers may have put the picture elsewhere. That fades as
    /// the mouse moves on, slower than the mouse itself, which therefore never seems to turn back.
    static func carried(from old: CGPoint, to point: CGPoint, picture: CGSize, pan: CGPoint, in area: CGSize) -> CGPoint {
        func axis(_ old: CGFloat, _ point: CGFloat, _ length: CGFloat, _ pan: CGFloat, _ span: CGFloat) -> CGFloat {
            let overflow = max(0, length - span)
            let away = pan - (0.5 - old) * overflow
            let step = abs(point - old) * min(length, span) * 0.5
            guard abs(away) > step else { return (0.5 - point) * overflow }
            let next = (0.5 - point) * overflow + (away > 0 ? away - step : away + step)
            // It must not leave the view meanwhile.
            let at = (point - 0.5) * length + next, edge = span * 0.46
            return next + min(edge, max(-edge, at)) - at
        }
        return CGPoint(x: axis(old.x, point.x, picture.width, pan.x, area.width),
                       y: axis(old.y, point.y, picture.height, pan.y, area.height))
    }
}

/// How the mouse lies over the picture. On a phone its real size can be a tenth of an inch, so it
/// does not get smaller than what the eye finds.
enum CursorPlacement {
    static let smallest: CGFloat = 24

    static func frame(size: CGSize, hot: CGPoint, span: CGFloat, at point: CGPoint, picture: CGRect) -> CGRect {
        let scale = max(span * picture.width / size.width, smallest / max(size.width, size.height))
        return CGRect(x: picture.minX + point.x * picture.width - hot.x * scale,
                      y: picture.minY + point.y * picture.height - hot.y * scale,
                      width: size.width * scale, height: size.height * scale)
    }
}

/// When an enlarged picture moves along with the mouse.
enum FollowStyle: String, CaseIterable {
    case always, edge
}

/// The colors along the top edge of the picture. They go on behind the camera, where the picture
/// itself must not: the desktop would lose its topmost buttons there.
struct PictureTop: Equatable {
    static let parts = 16
    /// The stretch of the view that the picture covers.
    let x: CGFloat
    let width: CGFloat
    /// What the picture leaves free below the top of the view, less than a point.
    let gap: CGFloat
    let colors: [SIMD3<UInt8>]

    struct Place: Equatable {
        let x: CGFloat
        let width: CGFloat
        let gap: CGFloat
        /// The first two points in view, in pixels of the picture.
        let pixels: CGRect

        /// Nil while the picture does not reach the top of the view. The size of a desktop is a
        /// multiple of 8, so the picture can miss it by a part of a point.
        init?(picture: CGRect, area: CGSize, pixels size: CGSize) {
            x = max(0, picture.minX)
            width = min(area.width, picture.maxX) - x
            gap = max(0, picture.minY)
            guard width >= 1, picture.minY < 1, picture.maxY > 2, size.width >= 1, size.height >= 1 else { return nil }
            let across = size.width / picture.width, down = size.height / picture.height
            let left = min(size.width - 1, ((x - picture.minX) * across).rounded(.down))
            let top = min(size.height - 1, (max(0, -picture.minY) * down).rounded(.down))
            pixels = CGRect(x: left, y: top, width: max(1, min(size.width - left, (width * across).rounded())),
                            height: max(1, min(size.height - top, (2 * down).rounded())))
        }
    }

    /// The mean of each part of `rgba`, from left to right.
    static func means(_ rgba: [UInt8], width: Int, height: Int) -> [SIMD3<UInt8>] {
        guard width > 0, height > 0, rgba.count >= width * height * 4 else { return [] }
        return (0 ..< parts).map { part in
            let from = min(width - 1, part * width / parts)
            let to = max(from + 1, (part + 1) * width / parts)
            var sum = SIMD3<Int>()
            for y in 0 ..< height {
                for x in from ..< to {
                    let i = (y * width + x) * 4
                    sum &+= SIMD3(Int(rgba[i]), Int(rgba[i + 1]), Int(rgba[i + 2]))
                }
            }
            let count = (to - from) * height
            return SIMD3(UInt8(sum.x / count), UInt8(sum.y / count), UInt8(sum.z / count))
        }
    }
}
