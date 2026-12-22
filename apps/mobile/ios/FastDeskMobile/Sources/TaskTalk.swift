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
}
