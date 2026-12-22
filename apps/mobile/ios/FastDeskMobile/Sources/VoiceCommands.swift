import Foundation

// Local speech and the separately allowlisted Realtime classifier share navigation.
enum VoiceCommand: String, CaseIterable {
    case up, down, slower, faster, pause, resume
    case zoomIn, zoomOut, zoomHere, resetZoom, keyboard, finish
    case focusOn, focusOff, focus125, focus150, focus175, focus200
    case accessOn, accessOff, askOn, askOff, type, send, confirmSend, confirmType, cancel
    case left, right, higher, lower, click, rightClick, doubleClick, visual, controls

    static let phrases: [VoiceCommand: [String]] = [
        .up: ["往上慢慢翻", "往上", "往上翻", "向上翻", "往上滚", "向上滚动", "往上滚动", "上滑", "往上滑", "往上滑动", "向上滚", "向上滑", "scroll up", "go up"],
        .down: ["往下慢慢翻", "往下", "往下翻", "向下翻", "往下滚", "向下滚动", "往下滚动", "下滑", "往下滑", "往下滑动", "向下滚", "向下滑", "scroll down", "go down"],
        .slower: ["慢一点", "慢点", "再慢一点", "慢一些", "减速", "slower", "slow down"],
        .faster: ["快一点", "快点", "再快一点", "快一些", "加速", "faster", "speed up"],
        .pause: ["停就这里", "停在这", "stop here", "停", "停下", "暂停", "停止", "等一下", "停一下", "别动", "停在这里", "stop", "pause", "wait"],
        .resume: ["继续", "继续翻", "继续滚动", "resume", "continue", "keep going"],
        .zoomIn: ["放大", "放大一点", "再放大", "zoom in"],
        .zoomOut: ["缩小", "缩小一点", "再缩小", "zoom out"],
        .zoomHere: ["放大这里", "放大这儿", "局部放大", "zoom here", "zoom in here"],
        .resetZoom: ["复位", "恢复原样", "恢复原大小", "恢复大小", "重置缩放", "reset zoom", "actual size"],
        .keyboard: ["键盘", "打开键盘", "show keyboard", "keyboard"],
        .focusOn: ["开启聚焦", "打开聚焦", "开启自动聚焦", "打开自动聚焦", "focus on", "enable focus"],
        .focusOff: ["关闭聚焦", "关闭自动聚焦", "取消聚焦", "focus off", "disable focus"],
        .focus125: ["聚焦1.25倍", "聚焦一点二五倍", "聚焦到1.25倍", "focus 1.25", "focus 1.25 times"],
        .focus150: ["聚焦1.5倍", "聚焦一点五倍", "聚焦到1.5倍", "focus 1.5", "focus 1.5 times"],
        .focus175: ["聚焦1.75倍", "聚焦一点七五倍", "聚焦到1.75倍", "focus 1.75", "focus 1.75 times"],
        .focus200: ["聚焦2倍", "聚焦两倍", "聚焦二倍", "聚焦到2倍", "focus 2", "focus two", "focus 2 times"],
        .accessOn: ["开启完全访问", "打开完全访问", "开启full access", "enable full access", "full access on"],
        .accessOff: ["关闭完全访问", "关闭full access", "disable full access", "full access off"],
        .askOn: ["开启发送确认", "打开发送确认", "enable send confirmation"],
        .askOff: ["关闭发送确认", "disable send confirmation"],
        .send: ["发送", "回车", "按回车", "send", "press return", "press enter"],
        .confirmSend: ["确认发送", "确认回车", "confirm send", "confirm return"],
        .confirmType: ["确认输入", "confirm text", "confirm input"],
        .cancel: ["取消", "取消输入", "取消发送", "cancel"],
        .click: ["点击", "单击", "左键", "click", "left click"],
        .rightClick: ["右键", "右击", "right click"],
        .doubleClick: ["双击", "double click"],
        .left: ["鼠标左移", "向左移", "move left"],
        .right: ["鼠标右移", "向右移", "move right"],
        .higher: ["鼠标上移", "向上移", "move up"],
        .lower: ["鼠标下移", "向下移", "move down"],
        .controls: ["打开控制中心", "打开中控台", "显示控制中心", "打开远控设置",
                    "打开FastDesk控制中心", "open control center", "show remote controls"],
        .finish: ["退出语音", "结束语音", "关闭语音", "我来操作", "stop listening", "take over"]
    ]

    static func namesReturn(_ said: String) -> Bool {
        ["回车", "return", "enter"].contains(where: compact(said).contains)
    }

    static func compact(_ raw: String) -> String {
        raw.lowercased().replacingOccurrences(of: "．", with: ".")
            .replacingOccurrences(of: #"(?<=\d)\.(?=\d)"#, with: "点", options: .regularExpression)
            .components(separatedBy: .whitespacesAndNewlines.union(.punctuationCharacters)).joined()
    }

    static let lookup: [String: VoiceCommand] = Dictionary(uniqueKeysWithValues:
        phrases.flatMap { command, words in words.map { (compact($0), command) } }
    )
}

/// Recognition often returns another word that sounds the same, or a neighbour
/// such as 平 for 停. Fixed phrases are therefore also compared by sound.
enum VoiceSound {
    /// Pinyin without tones. Sounds that many speakers do not separate count as one.
    static func syllables(_ text: String) -> [String] {
        guard let latin = text.applyingTransform(.mandarinToLatin, reverse: false)?
            .applyingTransform(.stripDiacritics, reverse: false) else { return [] }
        return latin.lowercased().components(separatedBy: CharacterSet.alphanumerics.inverted).filter { !$0.isEmpty }.map { word in
            var s = word
            for (from, to) in [("zh", "z"), ("ch", "c"), ("sh", "s")] where s.hasPrefix(from) {
                s = to + s.dropFirst(2)
            }
            return s.hasSuffix("ing") || s.hasSuffix("eng") ? String(s.dropLast()) : s
        }
    }

    static func key(_ text: String) -> String { syllables(text).joined(separator: " ") }

    static let phrases: [String: VoiceCommand] = {
        var all: [String: VoiceCommand] = ["pin": .pause]
        for (command, words) in VoiceCommand.phrases {
            for word in words where word.utf8.contains(where: { $0 > 127 }) { all[key(word)] = command }
        }
        return all
    }()

    private static let little = ["一点儿", "一点", "一些", "一下", "点儿"].map(key)
    private static let page = ["一页", "一屏"].map(key)
    private static let endings: Set<String> = ["ba", "a", "ya", "la", "le", "ne"]

    /// `amount` is how long a scroll lasts when the user asked for a little or a page.
    static func command(_ text: String) -> (command: VoiceCommand, amount: Double?)? {
        guard text.count <= 14 else { return nil }
        var parts = syllables(text)
        while parts.count > 1, let last = parts.last, endings.contains(last) { parts.removeLast() }
        let said = parts.joined(separator: " ")
        if let command = phrases[said] {
            return (command, ["上一页"].map(key).contains(said) ? 1.6 : nil)
        }
        for (words, seconds) in [(little, 0.7), (page, 1.6)] {
            for word in words where said.hasSuffix(" " + word) {
                if let command = phrases[String(said.dropLast(word.count + 1))], command == .up || command == .down {
                    return (command, seconds)
                }
            }
        }
        return nil
    }

    /// True when two labels are the same word heard or read slightly differently.
    static func close(_ a: String, _ b: String) -> Bool {
        if a == b { return true }
        let (x, y) = (key(a), key(b))
        guard x.count >= 3, y.count >= 3 else { return false }
        if x == y { return true }
        // Chinese words of similar sound are too often different words.
        guard a.utf8.allSatisfy({ $0 < 128 }), b.utf8.allSatisfy({ $0 < 128 }), min(a.count, b.count) >= 4 else { return false }
        return distance(Array(a), Array(b)) <= max(a.count, b.count) / 4
    }

    private static func distance(_ a: [Character], _ b: [Character]) -> Int {
        var row = Array(0...b.count)
        for (i, x) in a.enumerated() {
            var last = row[0]
            row[0] = i + 1
            for (j, y) in b.enumerated() {
                let next = min(row[j + 1] + 1, row[j] + 1, last + (x == y ? 0 : 1))
                last = row[j + 1]
                row[j + 1] = next
            }
        }
        return row[b.count]
    }
}

// Apple returns a rolling, revisable transcript. Only consume an entire known
// phrase, once. Never search arbitrary text for e.g. "find" or "next page".
struct VoicePhrases {
    private var consumed = ""
    private var observed = ""
    private var raw = ""
    private var candidate: VoiceCommand?
    private(set) var payload: String?
    private(set) var plan: VoiceTarget.Plan?
    private(set) var selection: Int?
    private(set) var slowly = false
    private(set) var amount: Double?
    private var changedAt = 0.0

    /// `moving` is true while the desktop scrolls. Then a stop word counts at the end of any sentence.
    mutating func update(_ transcript: String, now: TimeInterval, moving: Bool = true) -> VoiceCommand? {
        let text = VoiceCommand.compact(transcript)
        guard transcript != raw else { return nil }
        // Punctuation that arrives later is not new speech.
        if text != observed { changedAt = now }
        raw = transcript
        observed = text
        candidate = nil
        payload = nil
        plan = nil
        selection = nil
        slowly = false
        amount = nil
        if text.hasPrefix(consumed) {
            let suffix = String(text.dropFirst(consumed.count))
            var remaining = transcript[...]
            var skip = consumed.count
            while skip > 0, let ch = remaining.popFirst() {
                skip -= VoiceCommand.compact(String(ch)).count
            }
            let cleaned = VoiceTarget.clean(String(remaining))
            let conversational = VoiceCommand.lookup[VoiceCommand.compact(cleaned)].flatMap { command -> VoiceCommand? in
                switch command {
                case .up, .down, .pause, .slower, .faster, .resume, .zoomIn, .zoomOut, .resetZoom, .controls: return command
                default: return nil
                }
            }
            let sound = VoiceSound.command(suffix) ?? VoiceSound.command(cleaned).flatMap { [.up, .down, .pause].contains($0.command) ? $0 : nil }
            if let command = VoiceCommand.lookup[suffix] ?? conversational ?? sound?.command {
                if command == .pause || command == .finish {
                    consumed = text
                    return command
                }
                slowly = suffix.contains("慢慢")
                amount = sound?.amount
                candidate = command
                return nil
            }
            // Keep punctuation, spacing and case in the payload. A nested command
            // is literal text, even if it ends in “stop” or “confirm send”.
            if VoiceSound.key(String(suffix.prefix(2))) == "su ru" || suffix.hasPrefix("type") {
                remaining = remaining.drop(while: { $0.isWhitespace || $0.isPunctuation })
                let zh = !suffix.hasPrefix("type")
                let body = remaining.dropFirst(zh ? 2 : 4)
                guard zh || body.first?.isWhitespace == true else { return nil }
                // The system ends every sentence with a full stop. The user did not say it.
                payload = VoiceDraft.prepare(String(body.last == "。" ? body.dropLast() : body))
                if payload != nil { candidate = .type }
                return nil
            }
            let request = String(remaining.drop(while: { $0.isPunctuation || $0.isWhitespace }))
            selection = VoiceTarget.choice(request)
            if selection == nil { plan = VoiceTarget.parse(request) }
            if selection != nil || plan != nil {
                candidate = .visual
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
        if moving, ["停", "停下", "暂停", "停止", "等一下", "停一下", "停在这里", "stop", "pause"].contains(where: text.hasSuffix) {
            consumed = text
            return .pause
        }
        return nil
    }

    /// How long the voice has to rest before the current words count as a sentence.
    /// Dictation and requests need room for a breath.
    var rest: Double {
        switch candidate {
        case .type, nil: return 1.0
        case .visual: return plan?.text == nil ? 0.7 : 1.0
        case .askOff, .send, .confirmSend, .confirmType, .accessOn, .click, .rightClick, .doubleClick: return 0.6
        default: return 0.4
        }
    }

    /// Words that no command has used yet.
    var leftover: Bool {
        candidate == nil && observed != consumed && !observed.isEmpty
            && !(observed.hasPrefix(consumed) && !consumed.isEmpty && VoiceSound.command(observed) != nil)
    }

    mutating func discardPending() {
        candidate = nil
        consumed = observed
    }

    mutating func settle(now: TimeInterval, final: Bool = false) -> VoiceCommand? {
        // Delay short prefixes like “放大” while the speaker may be saying “放大这里”.
        let wait: Double
        switch candidate {
        case .visual: wait = plan?.text == nil ? 0.85 : 1.1
        case .type: wait = 1.1
        case .askOff, .send, .confirmSend, .confirmType, .accessOn, .click, .rightClick, .doubleClick: wait = 0.75
        case .zoomIn, .controls: wait = 0.42
        default: wait = 0.24
        }
        guard final || now - changedAt >= wait else { return nil }
        defer { candidate = nil }
        if let candidate {
            consumed = observed
            return candidate
        }
        // An unknown partial ("不要", "输入") must not become a consumed
        // prefix that could turn its continuation into a bare action.
        return nil
    }
}

// Each prompt expires and can be consumed only once. Never combine text
// insertion with Return, even when Full Access is on.
struct VoiceInput {
    enum Pending: Equatable { case text(String), send }
    enum Effect: Equatable { case prompt, insert(String), enter, cancelled }
    private(set) var pending: Pending?
    private var deadline = 0.0

    func hasExpired(now: TimeInterval) -> Bool {
        pending != nil && now >= deadline
    }

    mutating func expire(now: TimeInterval) -> Bool {
        guard hasExpired(now: now) else { return false }
        pending = nil
        return true
    }

    mutating func apply(_ command: VoiceCommand, text: String?, fullAccess: Bool,
                        askBeforeReturn: Bool = true, now: TimeInterval) -> Effect? {
        _ = expire(now: now)
        let prior = pending
        pending = nil
        switch (command, prior) {
        case (.type, _):
            guard let text, let safe = VoiceDraft.prepare(text) else { return .cancelled }
            if fullAccess { return .insert(safe) }
            pending = .text(safe)
        case (.send, _):
            if fullAccess && !askBeforeReturn { return .enter }
            pending = .send
        case (.confirmSend, .send): return .enter
        case (.confirmType, .text(let value)): return .insert(value)
        case (.confirmSend, _), (.confirmType, _), (.cancel, _): return .cancelled
        default: return nil
        }
        deadline = now + 8
        return .prompt
    }
}

struct VoiceFocus {
    static let scales: [Double] = [1.25, 1.5, 1.75, 2]
    static let delay: TimeInterval = 2
    var pointer = CGPoint(x: 0.5, y: 0.5)

    mutating func move(x: CGFloat, y: CGFloat, relative: Bool) {
        let origin = relative ? pointer : CGPoint(x: 0, y: 0)
        pointer = CGPoint(x: min(1, max(0, origin.x + x)), y: min(1, max(0, origin.y + y)))
    }

    func pan(fit: CGSize, zoom: CGFloat) -> CGPoint {
        CGPoint(x: (0.5 - pointer.x) * fit.width * zoom,
                y: (0.5 - pointer.y) * fit.height * zoom)
    }
}

enum VoiceDraft {
    static func prepare(_ raw: String) -> String? {
        let text = raw.trimmingCharacters(in: .whitespaces)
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

    mutating func apply(_ command: VoiceCommand, now: TimeInterval, lasting: Double = 12) {
        switch command {
        case .up: direction = 1
        case .down: direction = -1
        case .slower: speed = max(0, speed - 1)
        case .faster: speed = min(2, speed + 1)
        case .resume: direction = previous
        default: direction = 0
        }
        if moving { previous = direction }
        until = now + lasting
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
