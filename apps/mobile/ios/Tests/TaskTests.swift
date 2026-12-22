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
        func steps(_ tool: String, _ arguments: String) -> [TaskAct.Input]? { act(tool, arguments).inputs(width: 1600, height: 900) }
        precondition(steps("screen", "{}") == [])
        precondition(act("screen", #"{"wait_seconds":0.2}"#).arguments.wait == 0.2)
        precondition(steps("mouse", #"{"action":"move","x":10.0,"y":20.4}"#) == [.move(x: 10, y: 20)])
        precondition(TaskAct.number(of: #"{"call":7,"tool":"mouse","arguments":{"x":"left"}}"#) == 7)
        precondition(steps("mouse", #"{"action":"click","x":10,"y":20}"#) == [.move(x: 10, y: 20), .button(1, down: true), .button(1, down: false)])
        precondition(steps("mouse", #"{"action":"double_click","x":0,"y":0}"#)?.count == 5)
        precondition(steps("mouse", #"{"action":"scroll","x":1,"y":1,"dy":3}"#) == [.move(x: 1, y: 1), .wheel(-360)], "down is negative")
        let drag = steps("mouse", #"{"action":"drag","x":0,"y":0,"to_x":800,"to_y":80}"#)!
        precondition(drag[1] == .button(1, down: true) && drag.last == .button(1, down: false) && drag.contains(.move(x: 400, y: 40)))
        for bad in [#"{"action":"click","x":1600,"y":20}"#, #"{"action":"click","x":-1,"y":2}"#, #"{"action":"click","x":3}"#,
                    #"{"action":"hold","x":3,"y":3}"#, #"{"action":"scroll","x":3,"y":3}"#, #"{"action":"drag","x":3,"y":3}"#] {
            precondition(steps("mouse", bad) == nil, bad)
        }
        precondition(steps("key", #"{"key":"l","modifiers":["ctrl"]}"#) == [.key(0x4C, extended: false, modifiers: 2)])
        precondition(steps("key", #"{"key":"F11"}"#) == [.key(0x7A, extended: false, modifiers: 0)])
        precondition(steps("key", #"{"key":"Delete","modifiers":["shift","meta"]}"#) == [.key(0x2E, extended: true, modifiers: 9)])
        precondition(steps("key", #"{"key":"F13"}"#) == nil && steps("key", #"{"key":"a","modifiers":["hyper"]}"#) == nil)
        precondition(steps("type_text", #"{"text":"你好"}"#) == [.text("你好")] && steps("type_text", #"{"text":"a\nb"}"#) == nil)
        precondition(steps("shell", "{}") == nil)
        print("Task speech and requests from Codex: ok")
    }
}
