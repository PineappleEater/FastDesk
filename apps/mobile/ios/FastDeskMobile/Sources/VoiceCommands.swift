import Foundation

// Both recognizers produce the same closed vocabulary. No raw keycodes, coordinates,
// file paths, shell commands or "confirm" action can come from a model.
enum VoiceCommand: String, CaseIterable {
    case up, down, slower, faster, pause, resume, pageUp, pageDown
    case zoomIn, zoomOut, zoomHere, resetZoom, find, keyboard, files, finish

    static let phrases: [VoiceCommand: [String]] = [
        .up: ["往上慢慢翻", "往上", "往上翻", "向上翻", "往上滚", "向上滚动", "往上滚动", "上滑", "scroll up", "go up"],
        .down: ["往下慢慢翻", "往下", "往下翻", "向下翻", "往下滚", "向下滚动", "往下滚动", "下滑", "scroll down", "go down"],
        .slower: ["慢一点", "慢点", "再慢一点", "慢一些", "减速", "slower", "slow down"],
        .faster: ["快一点", "快点", "再快一点", "快一些", "加速", "faster", "speed up"],
        .pause: ["停就这里", "停在这", "stop here", "停", "停下", "暂停", "停止", "等一下", "停一下", "别动", "停在这里", "stop", "pause", "wait"],
        .resume: ["继续", "继续翻", "继续滚动", "resume", "continue", "keep going"],
        .pageUp: ["上一页", "往上翻一页", "page up", "previous page"],
        .pageDown: ["下一页", "往下翻一页", "page down", "next page"],
        .zoomIn: ["放大", "放大一点", "再放大", "zoom in"],
        .zoomOut: ["缩小", "缩小一点", "再缩小", "zoom out"],
        .zoomHere: ["放大这里", "放大这儿", "局部放大", "zoom here", "zoom in here"],
        .resetZoom: ["复位", "恢复原样", "恢复原大小", "恢复大小", "重置缩放", "reset zoom", "actual size"],
        .find: ["查找", "打开查找", "find", "open find"],
        .keyboard: ["键盘", "打开键盘", "show keyboard", "keyboard"],
        .files: ["文件", "打开文件传输", "文件传输", "show files", "open files"],
        .finish: ["退出语音", "结束语音", "关闭语音", "我来操作", "stop listening", "take over"]
    ]

    static func compact(_ raw: String) -> String {
        raw.lowercased().components(separatedBy: .whitespacesAndNewlines.union(.punctuationCharacters)).joined()
    }

    static let lookup: [String: VoiceCommand] = Dictionary(uniqueKeysWithValues:
        phrases.flatMap { command, words in words.map { (compact($0), command) } }
    )
}

// Apple returns a rolling, revisable transcript. Only consume an entire known
// phrase, once. Never search arbitrary text for e.g. "find" or "next page".
struct VoicePhrases {
    private var consumed = ""
    private var observed = ""
    private var candidate: VoiceCommand?
    private(set) var search: VoiceFileQuery?
    private(set) var slowly = false
    private var changedAt = 0.0

    mutating func update(_ transcript: String, now: TimeInterval) -> VoiceCommand? {
        let text = VoiceCommand.compact(transcript)
        guard text != observed else { return nil }
        observed = text
        changedAt = now
        candidate = nil
        search = nil
        slowly = false
        if text.hasPrefix(consumed) {
            let suffix = String(text.dropFirst(consumed.count))
            if let command = VoiceCommand.lookup[suffix] {
                if command == .pause || command == .finish {
                    consumed = text
                    return command
                }
                slowly = suffix.contains("慢慢")
                candidate = command
                return nil
            }
            if let query = VoiceFileQuery(suffix) {
                search = query
                candidate = .files
                return nil
            }
            // Some recognizers return a single partial for two short phrases.
            for end in ["慢一点", "慢点", "slower", "slowly"] where suffix.hasSuffix(end) {
                let direction = VoiceCommand.lookup[String(suffix.dropLast(end.count))]
                if direction == .up || direction == .down {
                    candidate = direction
                    slowly = true
                    return nil
                }
            }
        }
        // Even in a corrected or otherwise unknown partial, stopping is safe.
        if ["停", "停下", "暂停", "停止", "等一下", "停一下", "停在这里", "stop", "pause"].contains(where: text.hasSuffix) {
            consumed = text
            return .pause
        }
        return nil
    }

    mutating func discardPending() {
        candidate = nil
        consumed = observed
    }

    mutating func settle(now: TimeInterval, final: Bool = false) -> VoiceCommand? {
        // Delay short prefixes like “放大” while the speaker may be saying “放大这里”.
        let wait = search != nil ? 0.7 : candidate == .zoomIn || candidate == .find ? 0.42 : 0.24
        guard final || now - changedAt >= wait else { return nil }
        defer { candidate = nil }
        if let candidate {
            consumed = observed
            return candidate
        }
        if now - changedAt >= 0.75 { consumed = observed }
        return nil
    }
}

// Search the existing, bounded Downloads listing. Speech is never used as a path.
struct VoiceFileQuery: Equatable {
    let term: String
    let yesterday: Bool

    init?(_ phrase: String) {
        var text = phrase
        if text.hasPrefix("把"), text.hasSuffix("拿到手机上") {
            text = String(text.dropFirst().dropLast("拿到手机上".count))
        } else if let prefix = ["帮我找一下", "帮我找", "找一下", "找", "searchdownloadsfor"].first(where: text.hasPrefix) {
            text.removeFirst(prefix.count)
        } else { return nil }
        let date = ["昨天的", "昨天", "yesterdays", "yesterday"].first(where: text.hasPrefix)
        if let date { text.removeFirst(date.count) }
        guard !text.isEmpty, text.count <= 64 else { return nil }
        yesterday = date != nil
        term = text
    }

    func matches(name: String, modified: UInt64, date: Date = Date(), calendar: Calendar = .current) -> Bool {
        guard VoiceCommand.compact(name).contains(term) else { return false }
        if !yesterday { return true }
        guard let day = calendar.date(byAdding: .day, value: -1, to: date) else { return false }
        return calendar.isDate(day, inSameDayAs: Date(timeIntervalSince1970: TimeInterval(modified)))
    }
}

enum VoiceDraft {
    static func prepare(_ raw: String) -> String? {
        let text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, text.utf8.count <= 4096,
              text.rangeOfCharacter(from: CharacterSet.controlCharacters.union(.newlines)) == nil else {
            return nil
        }
        return text
    }
}

struct VoiceScroll {
    private(set) var direction: Int16 = 0
    private var previous: Int16 = 0
    private var speed = 1
    private var until = 0.0
    var moving: Bool { direction != 0 }

    mutating func apply(_ command: VoiceCommand, now: TimeInterval) {
        switch command {
        case .up: direction = 1
        case .down: direction = -1
        case .slower: speed = max(0, speed - 1)
        case .faster: speed = min(2, speed + 1)
        case .resume: direction = previous
        default: direction = 0
        }
        if moving { previous = direction }
        until = now + 12
    }

    mutating func tick(now: TimeInterval) -> Int16? {
        if now >= until { direction = 0 }
        guard moving else { return nil }
        return direction * [Int16(8), 18, 36][speed]
    }
}

struct VoiceViewport {
    let size: CGSize
    let zoom: CGFloat
    let pan: CGPoint

    // Centre the selected part of the video, taking the existing pan and zoom
    // into account. The Rust translator clamps the result to the video edges.
    func adjustment(scale: CGFloat, point: CGPoint?) -> (scale: CGFloat, dx: CGFloat, dy: CGFloat) {
        let factor = min(5, max(1, zoom * scale)) / zoom
        let x = (point?.x ?? size.width / 2) - size.width / 2
        let y = (point?.y ?? size.height / 2) - size.height / 2
        return (factor, (pan.x - x) * factor - pan.x, (pan.y - y) * factor - pan.y)
    }
}
