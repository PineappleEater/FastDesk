import Foundation

// No network, personal credentials, microphone or remote device required.
@main
enum CloudVoiceTests {
    static func main() {
        var state = MacLiveTurn()
        state.begin("a")
        precondition(!state.commit("old", now: 0))
        precondition(state.commit("a", now: 1))
        precondition(!state.commit("a", now: 2))
        let previous = state.epoch
        state.begin("b")
        precondition(previous != state.epoch && !state.take("a", now: 3))
        precondition(state.commit("b", now: 4))
        precondition(state.take("b", now: 4.3))
        precondition(!state.take("b", now: 5))
        state.begin("c")
        precondition(state.commit("c", now: 6))
        precondition(!state.take("c", now: 14))
        state.begin("d")
        precondition(state.commit("d", now: 15))
        state.interrupt()
        precondition(!state.take("d", now: 16))

        let draft = #"{"steps":[{"action":"click","target":"搜索框"},{"action":"type","text":"蓝牙"}]}"#
        let plan = MacLivePlan.parse(draft)
        precondition(plan?.steps.count == 2 && plan?.steps.last?.text == "蓝牙")
        for invalid in [
            #"{"steps":[]}"#,
            #"{"steps":[{"action":"click","x":5,"y":20}]}"#,
            #"{"steps":[{"action":"type","text":"hello\nworld"}]}"#,
            #"{"steps":[{"action":"type","text":"yes"},{"action":"pressReturn"}]}"#,
            #"{"steps":[{"action":"click","target":"聊天"},{"action":"pressReturn"}]}"#,
            #"{"steps":[{"action":"confirm"}]}"#,
            #"{"steps":[{"action":"accessOn"}]}"#,
            #"{"steps":[{"action":"shell"}]}"#,
            #"{"steps":[{"action":"pause"},{"action":"pause"},{"action":"pause"},{"action":"pause"}]}"#
        ] { precondition(MacLivePlan.parse(invalid) == nil, invalid) }

        let hits = [VoiceTarget.Hit(label:"设置", x:0.15, y:0.1),
                    VoiceTarget.Hit(label:"设置", x:0.85, y:0.7)]
        for label in ["左边那个设置", "左边 设置", "左侧的设置", "左边的设置"] {
            let target = MacLivePlan.target(label, clicks: 1)
            precondition(target?.matches(hits).count == 1 && target?.matches(hits)[0].x == 0.15, label)
        }
        precondition(MacLivePlan.target("右边的设置", clicks: 1)?.matches(hits)[0].x == 0.85)
        precondition(MacLivePlan.target("设置", clicks: 1)?.matches(hits).count == 2)
        precondition(MacLivePlan.target("搜索框然后点击确认", clicks: 1) == nil)
        precondition(MacLivePlan.target("发送", clicks: 1)?.requiresManualAction == true)
        precondition(MacLivePlan.target("Delete", clicks: 1)?.requiresManualAction == true)
        precondition(JSONSerialization.isValidJSONObject(MacLivePlan.configuration))
        print("Cloud voice: turn expiry, interruption, deduplication, labels and input policy passed")
    }
}
