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
        print("Task speech: ok")
    }
}
