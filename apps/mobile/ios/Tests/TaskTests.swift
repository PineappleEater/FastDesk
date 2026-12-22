import Foundation

// Runs on a Mac without a simulator, a microphone or a remote host.
@main
enum TaskTests {
    static func main() {
        for word in ["停", "停。", "停停停", "停下来", "等一下", "取消", "算了", "Stop", "stop it", "Hold on"] {
            var talk = TaskTalk()
            precondition(talk.hear(word, running: true, now: 0) == .stop, word)
            precondition(talk.settle(now: 9) == nil, "a stop must not be sent as a task")
        }
        for word in ["停", "stop"] {
            var talk = TaskTalk()
            precondition(talk.hear(word, running: false, now: 0) == nil)
            precondition(talk.settle(now: 9) == nil, "nothing to stop")
        }
        var answer = TaskTalk()
        _ = answer.hear("取消", running: false, now: 0)
        precondition(answer.settle(now: 2) == .say("取消"), "an answer to a question")

        var talk = TaskTalk()
        precondition(talk.hear("把停车", running: true, now: 0) == nil)
        precondition(talk.hear("把停车费的发票找出来", running: true, now: 0.4) == nil)
        precondition(talk.settle(now: 1.2) == nil, "the user may still be talking")
        precondition(talk.hear("把停车费的发票找出来", running: true, now: 1.5) == nil)
        precondition(talk.settle(now: 1.8) == .say("把停车费的发票找出来"))
        precondition(talk.settle(now: 9) == nil, "sent twice")
        _ = talk.hear("Open the report", running: false, now: 10)
        precondition(talk.settle(now: 10.1, final: true) == .say("Open the report"))

        let json = #"{"last":3,"running":false,"events":[{"seq":3,"kind":"says","text":"好了"}]}"#
        let update = try! JSONDecoder().decode(TaskUpdate.self, from: Data(json.utf8))
        precondition(update.events == [TaskEvent(seq: 3, kind: "says", text: "好了")])
        func act(_ tool: String, _ arguments: String) -> TaskAct {
            try! JSONDecoder().decode(TaskAct.self, from: Data(#"{"call":5,"tool":"\#(tool)","arguments":\#(arguments)}"#.utf8))
        }
        func steps(_ list: String...) -> [TaskAct.Input]? {
            act("act", #"{"steps":[\#(list.joined(separator: ","))]}"#).inputs(width: 1600, height: 900)
        }
        precondition(act("screen", "{}").inputs(width: 1600, height: 900) == nil && act("shell", "{}").inputs(width: 9, height: 9) == nil)
        precondition(act("screen", #"{"wait_seconds":0.2}"#).arguments.wait == 0.2 && act("screen", "{}").arguments.wait == 4)
        precondition(steps(#"{"do":"move","x":10.0,"y":20.4}"#) == [.move(x: 10, y: 20)])
        precondition(TaskAct.number(of: #"{"call":7,"tool":"act","arguments":{"steps":"left"}}"#) == 7)
        precondition(steps(#"{"do":"click","x":10,"y":20}"#) == [.move(x: 10, y: 20), .button(1, down: true), .button(1, down: false)])
        precondition(steps(#"{"do":"double_click","x":0,"y":0}"#)?.count == 5)
        precondition(steps(#"{"do":"scroll","x":1,"y":1,"dy":3}"#) == [.move(x: 1, y: 1), .wheel(-360)], "down is negative")
        let drag = steps(#"{"do":"drag","x":0,"y":0,"to_x":800,"to_y":80}"#)!
        precondition(drag[1] == .button(1, down: true) && drag.last == .button(1, down: false) && drag.contains(.move(x: 400, y: 40)))
        let fine = #"{"do":"key","key":"a"}"#
        for bad in [#"{"do":"click","x":1600,"y":20}"#, #"{"do":"click","x":-1,"y":2}"#, #"{"do":"click","x":3}"#,
                    #"{"do":"hold","x":3,"y":3}"#, #"{"do":"scroll","x":3,"y":3}"#, #"{"do":"drag","x":3,"y":3}"#,
                    #"{"do":"key","key":"F13"}"#, #"{"do":"key","key":"a","modifiers":["hyper"]}"#, #"{"do":"type","text":"a\nb"}"#] {
            precondition(steps(bad) == nil && steps(fine, bad) == nil, bad)
        }
        precondition(steps() == nil && steps(#"{"do":"key"}"#) == nil)
        precondition(act("act", #"{"steps":[\#(Array(repeating: fine, count: 21).joined(separator: ","))]}"#).inputs(width: 9, height: 9) == nil)
        let slow = #"{"do":"wait","seconds":5}"#
        precondition(steps(slow, slow, slow) != nil && steps(slow, slow, slow, slow) == nil, "the Mac would give up")
        precondition(steps(#"{"do":"key","key":"l","modifiers":["ctrl"]}"#) == [.key(0x4C, extended: false, modifiers: 2)])
        precondition(steps(#"{"do":"key","key":"F11"}"#) == [.key(0x7A, extended: false, modifiers: 0)])
        precondition(steps(#"{"do":"key","key":"Delete","modifiers":["shift","meta"]}"#) == [.key(0x2E, extended: true, modifiers: 9)])
        precondition(steps(#"{"do":"key","key":"meta"}"#, #"{"do":"wait","seconds":0.5}"#, #"{"do":"type","text":"你好"}"#, #"{"do":"key","key":"Enter"}"#) == [
            .key(0x5B, extended: true, modifiers: 0), .wait(TaskAct.gap), .wait(0.5), .wait(TaskAct.gap), .text("你好"), .wait(TaskAct.gap),
            .key(0x0D, extended: false, modifiers: 0)
        ])

        let blank = [UInt8](repeating: 20, count: Settle.columns * Settle.rows)
        var clock = blank; clock[3] = 90; clock[4] = 90
        let window = blank.map { $0 + 100 }
        var half = blank; for i in 0..<200 { half[i] = 120 }
        func rests(_ frames: [(Double, [UInt8])], reaction: Double = 1.2) -> Double? {
            var settle = Settle(before: blank, reaction: reaction, now: 0)
            var at = 0.0
            while at < 9 {
                if settle.done(frames.last { $0.0 <= at }!.1, now: at) { return at }
                at += 0.1
            }
            return nil
        }
        func about(_ a: Double?, _ b: Double) -> Bool { a.map { abs($0 - b) < 0.11 } ?? false }
        precondition(about(rests([(0, blank)]), 1.2), "nothing happens")
        precondition(about(rests([(0, clock)]), 1.2), "a clock is not a change")
        precondition(about(rests([(0, window)]), 0.5), "an immediate change")
        precondition(about(rests([(0, blank), (0.8, half), (1.1, window)]), 1.6), "a window that opens in two steps")
        precondition(about(rests([(0, blank), (3.4, window)], reaction: 4), 3.9), "a slow program is seen as soon as it is there")
        precondition(about(rests((0..<60).map { (Double($0) / 10, $0 % 2 == 0 ? half : window) }), 3), "a video never rests")
        print("Task speech and requests from Codex: ok")
    }
}
