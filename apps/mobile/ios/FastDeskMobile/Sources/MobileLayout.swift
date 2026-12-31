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
    private let typing: Bool

    var onRight: Bool { right > 0 }
    var visible: Bool { right > 0 || bottom > 0 }

    init(in size: CGSize, video: CGSize, zoom: CGFloat, enabled: Bool = true, landscape: Bool, typing: Bool = false) {
        let w = max(1, size.width)
        let h = max(1, size.height)
        self.typing = typing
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

    /// Zero while typing and while the window is too short for keys.
    var keys: CGFloat { typing || surface < 150 ? 0 : min(56, max(44, surface * 0.22)) }

    static let strip: CGFloat = 48
    /// Beside the pad and its strip.
    var margin: CGFloat { onRight ? 8 : 12 }

    /// What lies at this point of the canvas, apart from the picture and the open pad.
    func place(at point: CGPoint, in size: CGSize) -> PadPlace? {
        guard visible, point.x >= viewport.width || point.y >= viewport.height else { return nil }
        let end = size.width - margin - Self.strip
        if point.x >= end {
            return .strip
        }
        guard !onRight, keys > 0, point.y >= size.height - keys else { return nil }
        return point.x < (margin + end) / 2 ? .leftKey : .rightKey
    }
}

/// What a finger landed on, when that is not simply the picture or the pad. The numbers are those of
/// `fastdesk_mobile_touch_land`.
enum PadPlace: UInt8 {
    case leftKey = 1, rightKey, strip, sideLeftKey, sideRightKey
}

/// The parts of the pad in use, which light up. The bits are those of `fastdesk_mobile_touch_state`.
struct PadLight: OptionSet {
    let rawValue: UInt8
    static let leftKey = PadLight(rawValue: 1)
    static let rightKey = PadLight(rawValue: 2)
    static let strip = PadLight(rawValue: 4)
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
        var w = aligned(area.width)
        var h = aligned(area.height)
        if w < 640 && w > 0 {
            let srcAspect = Double(area.width) / Double(max(1, area.height))
            let lift = 640.0 / Double(w)
            w = 640
            h = max(480, Int((Double(h) * lift / 8).rounded()) * 8)
            if h > limit {
                // Keep exact aspect inside limit when extreme narrow aspect forces height past budget.
                h = Int((Double(limit) / 8).rounded(.down)) * 8
                w = max(640, Int((Double(area.width) * (Double(h) / Double(max(1, area.height))) / 8).rounded()) * 8)
            }
            let dstAspect = Double(w) / Double(max(1, h))
            if max(dstAspect / srcAspect, srcAspect / dstAspect) > 1.15 {
                // Avoid grossly distorted virtual displays on ultra-narrow Slide Over / Stage Manager windows.
                return nil
            }
        }
        return Self(width: max(640, w), height: max(480, h))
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

    /// How close the mouse gets to the border of the view. At the edge of the desktop an empty strip
    /// then appears beside the picture. Without it the mouse would end where nobody sees it.
    static func margin(_ span: CGFloat) -> CGFloat { min(72, span * 0.2) }

    /// The pan that brings a point to the middle, as far as the picture reaches the border, or the mouse
    /// its margin.
    static func centered(on point: CGPoint, picture: CGSize, in area: CGSize, mouse: Bool = false) -> CGPoint {
        func offset(_ point: CGFloat, _ length: CGFloat, _ span: CGFloat) -> CGFloat {
            let overflow = max(0, (length - span) / 2 + (mouse ? margin(span) : 0))
            return max(-overflow, min(overflow, (0.5 - point) * length))
        }
        return CGPoint(x: offset(point.x, picture.width, area.width), y: offset(point.y, picture.height, area.height))
    }

    /// How far from the middle a point gets before the picture moves to keep it in view, as a part of
    /// the view.
    static let room: CGFloat = 0.3

    /// Where to move the picture after the pointer or the caret moved. Nil while it is well in view,
    /// so the picture rests while someone types or moves the pointer a little.
    static func following(_ point: CGPoint, picture: CGSize, pan: CGPoint, in area: CGSize, mouse: Bool = false) -> CGPoint? {
        // Only as far as needed: the picture then follows a moving mouse evenly instead of in leaps.
        func moved(_ point: CGFloat, _ length: CGFloat, _ pan: CGFloat, _ span: CGFloat) -> CGFloat {
            let at = (point - 0.5) * length + pan
            let near = min(span * room, max(-span * room, at))
            let overflow = max(0, (length - span) / 2 + (mouse ? margin(span) : 0))
            return at == near ? pan : max(-overflow, min(overflow, pan + near - at))
        }
        let next = CGPoint(x: moved(point.x, picture.width, pan.x, area.width), y: moved(point.y, picture.height, pan.y, area.height))
        return abs(next.x - pan.x) < 0.01 && abs(next.y - pan.y) < 0.01 ? nil : next
    }

    /// Where the picture belongs when it always follows: the mouse is as far across the view, inside its
    /// margins, as it is across the desktop. So the picture never has to catch up.
    static func home(_ point: CGPoint, picture: CGSize, in area: CGSize) -> CGPoint {
        CGPoint(x: (0.5 - point.x) * way(picture.width, area.width), y: (0.5 - point.y) * way(picture.height, area.height))
    }

    /// How far the picture moves while the mouse crosses the desktop.
    private static func way(_ length: CGFloat, _ span: CGFloat) -> CGFloat { max(0, length - span + 2 * margin(span)) }

    /// The next step on the way there. Two fingers may have put the picture elsewhere. That fades as
    /// the mouse moves on, slower than the mouse itself, which therefore never seems to turn back.
    static func carried(from old: CGPoint, to point: CGPoint, picture: CGSize, pan: CGPoint, in area: CGSize) -> CGPoint {
        func axis(_ old: CGFloat, _ point: CGFloat, _ length: CGFloat, _ pan: CGFloat, _ span: CGFloat) -> CGFloat {
            let way = way(length, span)
            let away = pan - (0.5 - old) * way
            let step = abs(point - old) * (length - way) * 0.5
            guard abs(away) > step else { return (0.5 - point) * way }
            let next = (0.5 - point) * way + (away > 0 ? away - step : away + step)
            // It must not leave the view meanwhile.
            let at = (point - 0.5) * length + next, edge = span * 0.46
            return next + min(edge, max(-edge, at)) - at
        }
        return CGPoint(x: axis(old.x, point.x, picture.width, pan.x, area.width),
                       y: axis(old.y, point.y, picture.height, pan.y, area.height))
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
