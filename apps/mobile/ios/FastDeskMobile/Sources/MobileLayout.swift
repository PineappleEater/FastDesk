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
    let viewport: CGSize
    let maximumViewport: CGSize
    let right: CGFloat
    let bottom: CGFloat

    var onRight: Bool { right > 0 }
    var visible: Bool { right > 0 || bottom > 0 }

    init(in size: CGSize, video: CGSize, zoom: CGFloat, enabled: Bool = true, landscape: Bool) {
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
            right = aspect > 0 ? max(minimum, w - h * aspect * max(1, zoom)) : minimum
            bottom = 0
        } else {
            let minimum = min(360, h * 0.39)
            maximumViewport = CGSize(width: w, height: h - minimum)
            bottom = aspect > 0 ? max(minimum, h - w * max(1, zoom) / aspect) : minimum
            right = 0
        }
        viewport = CGSize(width: w - right, height: h - bottom)
    }
}
