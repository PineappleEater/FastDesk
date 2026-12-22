import Foundation

/// Decides from a rolling transcript when the user has finished a sentence and
/// when they want everything to stop. Holds no audio and does no networking.
struct TaskTalk {
    enum Event: Equatable { case stop, say(String) }

    /// Recognition revises its text for a moment. A shorter pause cuts sentences in half.
    static let pause = 1.3

    private(set) var text = ""
    private var changedAt = 0.0

    private static func set(_ command: VoiceCommand, _ more: [String]) -> Set<String> {
        Set(((VoiceCommand.phrases[command] ?? []) + more).map(VoiceCommand.compact))
    }
    private static let halts = set(.pause, ["停下来", "快停", "快停下", "先停", "先停下", "stop it", "stop now", "hold on"])
    /// These also answer a question, so they only stop something while it runs.
    private static let refusals = set(.cancel, ["别做了", "不要做了", "别弄了", "算了", "never mind"])

    private static func isHalt(_ said: String) -> Bool {
        // "停停停" is one word said three times.
        halts.contains(said) || (!said.isEmpty && said.allSatisfy { $0 == "停" })
    }

    /// `running` is true while a task runs or an answer is being read aloud. Only
    /// then can a stop word mean something, and it counts before the sentence ends.
    mutating func hear(_ transcript: String, running: Bool, now: TimeInterval) -> Event? {
        guard transcript != text else { return nil }
        text = transcript
        changedAt = now
        let said = VoiceCommand.compact(transcript)
        guard running, Self.isHalt(said) || Self.refusals.contains(said) else { return nil }
        text = ""
        return .stop
    }

    mutating func settle(now: TimeInterval, final: Bool = false) -> Event? {
        let said = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !said.isEmpty, final || now - changedAt >= Self.pause else { return nil }
        text = ""
        // Nothing is running any more, so a lone "stop" has nothing left to do.
        return Self.isHalt(VoiceCommand.compact(said)) ? nil : .say(said)
    }

    mutating func clear() { text = "" }
}

struct TaskEvent: Decodable, Equatable {
    var seq: UInt64
    var kind: String
    var text: String
}

struct TaskUpdate: Decodable {
    var last: UInt64
    var running: Bool
    var events: [TaskEvent]
    /// Requests that still wait for an answer. Older ones must not be carried out.
    var open: [UInt64]?
}

/// Tells when a desktop has reacted and come to rest, so nobody has to guess how long that takes.
/// It compares the brightness of a coarse grid. A blinking cursor or a small clock is not a change.
struct Settle {
    static let columns = 32, rows = 20
    /// How long nothing may move, and how much longer than the first reaction all of it may take.
    static let rest = 0.45, more = 1.8

    private let before: [UInt8]
    private let reaction: Double
    private let start: Double
    private var last: [UInt8] = []
    private var still: Double
    private var moved = false

    /// `reaction` is how long to wait for the first change.
    init(before: [UInt8], reaction: Double, now: Double) {
        (self.before, self.reaction, start, still) = (before, reaction, now, now)
    }

    static func differ(_ a: [UInt8], _ b: [UInt8]) -> Bool {
        a.count != b.count || zip(a, b).reduce(0) { $0 + (abs(Int($1.0) - Int($1.1)) > 6 ? 1 : 0) } >= 3
    }

    mutating func done(_ cells: [UInt8], now: Double) -> Bool {
        if now - start >= reaction + Self.more { return true }
        if !moved {
            guard Self.differ(before, cells) else { return now - start >= reaction }
            moved = true
        }
        if Self.differ(last, cells) { (last, still) = (cells, now) }
        return now - still >= Self.rest
    }
}

/// Something Codex wants to see or do on the desktop this phone shows.
struct TaskAct: Decodable, Equatable {
    struct Step: Decodable, Equatable {
        var `do`: String
        var text, key: String?
        var modifiers: [String]?
        // Models write 12.0 where a whole number is expected.
        private var x, y, to_x, to_y, dy, seconds: Double?
        var from: (x: Int?, y: Int?) { (whole(x), whole(y)) }
        var to: (x: Int?, y: Int?) { (whole(to_x), whole(to_y)) }
        var notches: Int? { whole(dy) }
        var wait: Double { min(5, max(0, seconds ?? 0)) }
        private func whole(_ value: Double?) -> Int? { value.flatMap { abs($0) < 100_000 ? Int($0.rounded()) : nil } }
    }
    struct Arguments: Decodable, Equatable {
        var steps: [Step]?
        private var wait_seconds: Double?
        /// How long the desktop may take to show something new.
        var wait: Double { min(10, max(0, wait_seconds ?? (steps == nil ? 4 : 1.2))) }
    }
    enum Input: Equatable {
        case move(x: Int, y: Int), button(UInt8, down: Bool), wheel(Int)
        case key(Int16, extended: Bool, modifiers: UInt8), text(String), wait(Double)
    }

    /// Between two steps, so programs keep up.
    static let gap = 0.12
    /// The Mac gives up on a request that takes longer.
    static let longest = 15.0

    var call: UInt64
    var tool: String
    var arguments: Arguments

    /// The number of a request that could not be read, so it can still be refused.
    static func number(of text: String) -> UInt64? {
        struct Number: Decodable { var call: UInt64 }
        return try? JSONDecoder().decode(Number.self, from: Data(text.utf8)).call
    }

    static let named: [String: (code: Int16, extended: Bool)] = [
        "meta": (0x5B, true), "win": (0x5B, true), "windows": (0x5B, true),
        "enter": (0x0D, false), "return": (0x0D, false), "escape": (0x1B, false), "esc": (0x1B, false), "tab": (0x09, false),
        "space": (0x20, false), "backspace": (0x08, false), "delete": (0x2E, true), "home": (0x24, true), "end": (0x23, true),
        "pageup": (0x21, true), "pagedown": (0x22, true), "left": (0x25, true), "up": (0x26, true), "right": (0x27, true),
        "down": (0x28, true), "arrowleft": (0x25, true), "arrowup": (0x26, true), "arrowright": (0x27, true), "arrowdown": (0x28, true),
        "-": (0xBD, false), "=": (0xBB, false), "+": (0xBB, false), ",": (0xBC, false), ".": (0xBE, false), "/": (0xBF, false)
    ]

    /// Everything to send on a picture of this size. Nil when any step makes no sense, and then nothing is sent.
    func inputs(width: Int, height: Int) -> [Input]? {
        guard tool == "act", let steps = arguments.steps, (1...20).contains(steps.count),
              steps.reduce(0, { $0 + $1.wait }) <= Self.longest else { return nil }
        var all: [Input] = []
        for step in steps {
            guard let inputs = Self.inputs(step, width: width, height: height) else { return nil }
            if !all.isEmpty { all.append(.wait(Self.gap)) }
            all += inputs
        }
        return all
    }

    private static func inputs(_ step: Step, width: Int, height: Int) -> [Input]? {
        func point(_ x: Int?, _ y: Int?) -> Input? {
            guard let x, let y, (0..<width).contains(x), (0..<height).contains(y) else { return nil }
            return .move(x: x, y: y)
        }
        func press(_ button: UInt8, _ times: Int = 1) -> [Input] {
            (0..<times).flatMap { _ in [Input.button(button, down: true), .button(button, down: false)] }
        }
        switch step.do {
        case "wait": return [.wait(step.wait)]
        case "type":
            guard let text = step.text.flatMap(VoiceDraft.prepare) else { return nil }
            return [.text(text)]
        case "key":
            guard let name = step.key?.lowercased() else { return nil }
            var mask: UInt8 = 0
            for modifier in step.modifiers ?? [] {
                guard let bit = ["shift": 1, "ctrl": 2, "alt": 4, "meta": 8][modifier] as UInt8? else { return nil }
                mask |= bit
            }
            if let key = named[name] { return [.key(key.code, extended: key.extended, modifiers: mask)] }
            if name.count == 1, let code = name.uppercased().utf8.first, (48...57).contains(code) || (65...90).contains(code) {
                return [.key(Int16(code), extended: false, modifiers: mask)]
            }
            if name.first == "f", let number = Int16(name.dropFirst()), (1...12).contains(number) {
                return [.key(0x6F + number, extended: false, modifiers: mask)]
            }
            return nil
        default: break
        }
        guard let start = point(step.from.x, step.from.y) else { return nil }
        switch step.do {
        case "move": return [start]
        case "click": return [start] + press(1)
        case "right_click": return [start] + press(3)
        case "double_click": return [start] + press(1, 2)
        case "scroll":
            guard let notches = step.notches, notches != 0, abs(notches) <= 20 else { return nil }
            return [start, .wheel(-120 * notches)]
        case "drag":
            guard let end = point(step.to.x, step.to.y), let x = step.from.x, let y = step.from.y,
                  let tx = step.to.x, let ty = step.to.y else { return nil }
            // Programs only notice a drag that passes through places on the way.
            let way = (1...8).map { Input.move(x: x + (tx - x) * $0 / 8, y: y + (ty - y) * $0 / 8) }
            return [start, .button(1, down: true)] + way + [end, .button(1, down: false)]
        default: return nil
        }
    }
}
