import Foundation
import CoreGraphics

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
        for phrase in ["不要往下翻", "别帮我查找", "Delete the file", "confirm", "发送这条", "发送确认发送", "找昨天的周报", "上一页", "查找", "show files", "运行命令", "解锁"] {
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

        // What the phone really returned for these commands.
        for (heard, command, amount) in [("往下翻译点", VoiceCommand.down, 0.7), ("往下翻译一点", .down, nil), ("往下翻一点。", .down, 0.7),
                                         ("帮我往上滚一下", .up, 0.7), ("往下翻一页", .down, 1.6), ("往下翻吧", .down, nil),
                                         ("平。", .pause, nil), ("听", .pause, nil), ("停一下吧", .pause, nil), ("确认发颂", .confirmSend, nil)]
            as [(String, VoiceCommand, Double?)] {
            var rough = VoicePhrases()
            let got = rough.update(heard, now: 0, moving: false) ?? rough.settle(now: 0, final: true)
            if heard == "往下翻译一点" { precondition(got == nil, "not close enough") } else {
                precondition(got == command && rough.amount == amount, heard)
            }
        }
        var music = VoicePhrases()
        precondition(music.update("把音乐暂停", now: 0, moving: false) == nil && music.settle(now: 3) == nil, "a task, not a stop")
        var sounds: [String: VoiceCommand] = [:]
        for (command, words) in VoiceCommand.phrases {
            for word in words where word.utf8.contains(where: { $0 > 127 }) {
                precondition(sounds.updateValue(command, forKey: VoiceSound.key(word)) ?? command == command, "sounds like another command: " + word)
            }
        }
        var dictated = VoicePhrases()
        _ = dictated.update("输如我马上就到。", now: 0)
        precondition(dictated.settle(now: 3) == .type && dictated.payload == "我马上就到")
        func hit(_ name: String, _ labels: [String]) -> [String] {
            VoiceTarget.parse("点击" + name)!.steps[0].matches(labels.map { .init(label: $0, x: 0.5, y: 0.5) }).map(\.label)
        }
        precondition(hit("Crome", ["Chrome", "Home"]) == ["Chrome"])
        precondition(hit("VScote", ["VS Code"]) == ["VS Code"])
        precondition(hit("社治", ["设置", "社区"]) == ["设置"])
        precondition(hit("山初", ["删除"]).isEmpty, "a misheard word must not delete")
        precondition(VoiceTarget.parse("打开微信")!.steps[0].opens && !VoiceTarget.parse("点击微信")!.steps[0].opens)
        print("Misheard words passed")

        func plan(_ words: String) -> VoiceTarget.Plan {
            var utterance = VoicePhrases()
            precondition(utterance.update(words, now: 0) == nil)
            precondition(utterance.settle(now: 0.4) == nil)
            precondition(utterance.settle(now: 1.25) == .visual, words)
            precondition(utterance.settle(now: 2) == nil)
            return utterance.plan!
        }
        let settings = plan("请帮我点击屏幕右上角的设置按钮").steps[0]
        let hits: [VoiceTarget.Hit] = [
            .init(label: "设置", x: 0.1, y: 0.6),
            .init(label: "设置", x: 0.8, y: 0.1),
            .init(label: "重置设置", x: 0.9, y: 0.1),
            .init(label: "设置", x: 2, y: 0.3)
        ]
        precondition(settings.matches(hits).map(\.x) == [0.8])
        precondition(plan("Click Settings").steps[0].matches(hits).map(\.x) == [0.8, 0.1])
        precondition(plan("先点设置，然后点通用").steps.map(\.name) == ["设置", "通用"])
        precondition(plan("click settings then click general").steps.map(\.name) == ["settings", "general"])
        precondition(plan("移到左边的设置").steps[0].clicks == 0)
        precondition(plan("Double click Edit").steps[0].clicks == 2)
        precondition(plan("在搜索框里输入FastDesk").steps.first?.name == "搜索")
        precondition(plan("在搜索框里输入点击发送").text == "点击发送")
        precondition(plan("点击搜索框，然后输入Open AI").text == "Open AI")
        precondition(plan("Click Search and type Hello, there!").text == "Hello, there!")
        precondition(plan("点击发送").steps.first?.requiresManualAction == true)
        precondition(plan("点击删除").steps.first?.requiresManualAction == true)
        precondition(VoiceTarget.parse("不要帮我点击设置") == nil)
        precondition(VoiceTarget.parse("点设置然后点通用然后点显示然后点外观") == nil)
        precondition(VoiceTarget.choice("选第二个") == 1)
        var correctedTarget = VoicePhrases()
        _ = correctedTarget.update("点击设置", now: 0)
        _ = correctedTarget.update("不要点击设置", now: 0.3)
        precondition(correctedTarget.settle(now: 2) == nil)
        print("Spoken targets, geometry, repeated labels, literal text and negative phrases passed")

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
        var gate = VoiceInput()
        func perform(_ word: VoiceCommand, _ time: TimeInterval, full: Bool = true, text: String? = nil) -> VoiceInput.Effect? {
            gate.apply(word, text: text, fullAccess: full, now: time)
        }
        precondition(perform(.type, 0, full: false, text: "hello") == .prompt)
        precondition(perform(.confirmSend, 1) == .cancelled)
        precondition(perform(.confirmType, 2) == .cancelled)
        precondition(perform(.type, 3, full: false, text: "中文") == .prompt)
        precondition(perform(.confirmType, 4) == .insert("中文"))
        precondition(perform(.type, 5, text: "发送") == .insert("发送"))
        precondition(perform(.type, 6, text: "去掉这行\r") == .cancelled)
        precondition(perform(.send, 7) == .prompt)
        precondition(perform(.confirmSend, 15) == .cancelled)
        precondition(perform(.send, 16) == .prompt)
        precondition(perform(.confirmSend, 17) == .enter)
        precondition(perform(.confirmSend, 18) == .cancelled)
        precondition(perform(.send, 19) == .prompt)
        precondition(perform(.cancel, 20) == .cancelled)
        precondition(perform(.confirmSend, 21) == .cancelled)
        precondition(perform(.send, 22) == .prompt)
        precondition(perform(.click, 23) == nil && gate.pending == nil)
        precondition(perform(.confirmSend, 24) == .cancelled)
        precondition(gate.apply(.send, text: nil, fullAccess: false, askBeforeReturn: false, now: 25) == .prompt)
        precondition(gate.apply(.send, text: nil, fullAccess: true, askBeforeReturn: false, now: 26) == .enter)
        precondition(perform(.confirmSend, 27) == .cancelled)
        for prefix in ["输入", "不要", "请勿"] {
            var phrase = VoicePhrases()
            _ = phrase.update(prefix, now: 0)
            _ = phrase.settle(now: 1)
            _ = phrase.update(prefix + "发送", now: 1.1)
            precondition(phrase.settle(now: 3) != .send)
        }
        for (spoken, expected) in [("输入 明天 2:30！", "明天 2:30！"), ("输入确认发送", "确认发送"),
                                   ("Type Hello, STOP", "Hello, STOP"), ("输入关闭完全访问", "关闭完全访问")] {
            var phrase = VoicePhrases()
            precondition(phrase.update(spoken, now: 0) == nil)
            precondition(phrase.settle(now: 0.9) == nil)
            precondition(phrase.settle(now: 1.2) == .type && phrase.payload == expected)
            precondition(phrase.settle(now: 2) == nil)
        }
        var pointer = VoiceFocus()
        pointer.move(x: 0.75, y: 0.25, relative: false)
        precondition(pointer.pan(fit: CGSize(width: 800, height: 400), zoom: 1.5) == CGPoint(x: -300, y: 150))
        pointer.move(x: 0.75, y: -0.5, relative: true)
        precondition(pointer.pointer == CGPoint(x: 1, y: 0))
        precondition(VoiceFocus.delay == 2 && VoiceFocus.scales.contains(1.5))
        precondition(VoiceCommand.lookup[VoiceCommand.compact("聚焦15倍")] == nil)
        print("Literal dictation, Full Access, confirmation expiry, single-use Return and pointer focus passed")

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
        for command in ["visual", "controls", "askOff", "accessOn", "type", "click", "send", "confirmSend", "confirmType", "pageUp", "keyboard", "files", "find", "delete", "up\ndown", "tap", "confirm"] {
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
