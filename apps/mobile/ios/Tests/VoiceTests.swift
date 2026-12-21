import Foundation

// Runs on a Mac without a simulator, a microphone, API credentials or a remote host.
@main
enum VoiceTests {
    @MainActor
    static func main() {
        for (command, list) in VoiceCommand.phrases {
            for phrase in list {
                var partial = VoicePhrases()
                let decoded = partial.update(phrase, now: 0) ?? partial.settle(now: 0, final: true)
                precondition(decoded == command, phrase)
                precondition(partial.update(phrase, now: 1) == nil)
                precondition(partial.settle(now: 2) == nil, "duplicate command")
            }
        }
        print("Bilingual commands and deduplication:", VoiceCommand.lookup.count)

        var speech = VoicePhrases()
        precondition(speech.update("往下", now: 0) == nil)
        precondition(speech.update("往下翻", now: 0.14) == nil)
        precondition(speech.settle(now: 0.42) == .down)
        precondition(speech.update("往下翻，慢一点", now: 1) == nil)
        precondition(speech.settle(now: 1.3) == .slower)
        precondition(speech.update("往下翻，慢一点，停", now: 1.4) == .pause)
        precondition(speech.update("往下翻，慢一点，停。继续", now: 2) == nil)
        precondition(speech.settle(now: 2.25) == .resume)
        _ = speech.update("往下翻，慢一点，停。继续放大", now: 3)
        precondition(speech.settle(now: 3.25) == nil)
        _ = speech.update("往下翻，慢一点，停。继续放大这里", now: 3.26)
        precondition(speech.settle(now: 3.6) == .zoomHere)
        for phrase in ["不要往下翻", "别帮我查找", "Delete the file", "confirm", "发送", "运行命令", "解锁"] {
            var command = VoicePhrases()
            precondition(command.update(phrase, now: 0) == nil && command.settle(now: 2) == nil)
        }
        for combined in ["往下翻慢一点", "Scroll down slowly"] {
            var fast = VoicePhrases()
            _ = fast.update(combined, now: 1)
            precondition(fast.settle(now: 1.3) == .down && fast.slowly)
        }
        var corrected = VoicePhrases()
        _ = corrected.update("Scroll down", now: 0)
        _ = corrected.update("Don't scroll down", now: 0.1)
        precondition(corrected.settle(now: 1) == nil)
        _ = corrected.update("Don't scroll down. Next page.", now: 2)
        corrected.discardPending()
        precondition(corrected.settle(now: 3) == nil)
        print("Rolling transcripts, pause, corrections and takeover passed")

        var motion = VoiceScroll()
        motion.apply(.resume, now: 0)
        precondition(motion.tick(now: 0) == nil)
        motion.apply(.down, now: 1)
        let normal = motion.tick(now: 1)!
        motion.apply(.slower, now: 2)
        let slow = motion.tick(now: 2)!
        precondition(normal < slow && slow < 0)
        motion.apply(.pause, now: 3)
        precondition(motion.tick(now: 3) == nil)
        motion.apply(.resume, now: 4)
        precondition(motion.tick(now: 4) == slow)
        motion.apply(.up, now: 5)
        precondition(motion.tick(now: 5) == -slow)
        precondition(motion.tick(now: 17) == nil)
        let view = VoiceViewport(size: CGSize(width: 932, height: 430), zoom: 2, pan: CGPoint(x: 65, y: -21))
        let zoom = view.adjustment(scale: 1.5, point: CGPoint(x: 600, y: 220))
        precondition(zoom.dx + 65 + 1.5 * (600 - 466 - 65) == 0)
        precondition(zoom.dy - 21 + 1.5 * (220 - 215 + 21) == 0)
        precondition(view.adjustment(scale: 0.2, point: nil).scale == 0.5)
        print("Motion deadline, reversal, speed and anchored zoom passed")

        precondition(VoiceDraft.prepare("  你好，FastDesk！ ") == "你好，FastDesk！")
        precondition(VoiceDraft.prepare("First line\nSecond line") == nil)
        precondition(VoiceDraft.prepare("\u{1b}clear") == nil)
        precondition(VoiceDraft.prepare(String(repeating: "你", count: 1500)) == nil)
        var files = VoicePhrases()
        _ = files.update("把昨天的周报拿到手机上。", now: 0)
        precondition(files.settle(now: 0.4) == nil)
        precondition(files.settle(now: 1) == .files)
        let query = files.search!
        let day = Date(timeIntervalSince1970: 1_800_000_000)
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 0)!
        precondition(query.matches(name: "项目周报.pdf", modified: 1_799_913_600, date: day, calendar: calendar))
        precondition(!query.matches(name: "项目周报.pdf", modified: 1_800_000_000, date: day, calendar: calendar))
        precondition(!query.matches(name: "纪要.pdf", modified: 1_799_913_600, date: day, calendar: calendar))
        precondition(VoiceFileQuery("找昨天的周报") == query)
        precondition(VoiceFileQuery("找昨天的") == nil)
        print("Dictation limits and date-scoped file lookup passed")

        func reply(_ id: String, _ command: String) -> [String: Any] {
            ["status": "completed", "metadata": ["turn": id],
             "output": [["type": "message", "content": [["type": "output_text", "text": command]]]]]
        }
        precondition(!VoiceRealtime.validSecret("sk-never-accept-project-secrets"))
        precondition(JSONSerialization.isValidJSONObject(VoiceRealtimeTurn.configuration))
        var live = VoiceRealtimeTurn()
        precondition(live.commit(id: "a", now: 1) == nil)
        live.began(id: "a")
        precondition(JSONSerialization.isValidJSONObject(live.commit(id: "a", now: 1)!))
        live.began(id: "b")
        _ = live.commit(id: "b", now: 2)
        precondition(live.result(reply("a", "up"), now: 2) == nil)
        precondition(live.result(reply("b", "down"), now: 2) == .down)
        precondition(live.result(reply("b", "down"), now: 2) == nil)
        for command in ["keyboard", "files", "find", "delete", "up\ndown", "tap", "confirm"] {
            live.began(id: "c")
            _ = live.commit(id: "c", now: 3)
            precondition(live.result(reply("c", command), now: 4) == nil)
        }
        live.began(id: "d")
        _ = live.commit(id: "d", now: 4)
        precondition(live.result(reply("d", "down"), now: 8) == nil)
        print("Realtime allowlist, stale turns, deadlines and duplicate replies passed")
    }
}
