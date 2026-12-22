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

/// Give spare vertical space to the trackpad instead of letterboxing a
/// landscape desktop. Zoom can reclaim that space down to the normal pad.
struct TrackpadLayout {
    static func height(in size: CGSize, video: CGSize, zoom: CGFloat) -> CGFloat {
        guard size.height >= 230, size.width > 0 else { return 0 }
        let minimum = size.height > size.width
            ? min(360, size.height * 0.39) : min(120, size.height * 0.30)
        guard video.width > 0, video.height > 0 else { return minimum }
        let picture = size.width * video.height / video.width * max(1, zoom)
        return max(minimum, size.height - picture)
    }
}
