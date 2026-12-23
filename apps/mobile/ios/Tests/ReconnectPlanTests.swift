import Foundation

@main
struct ReconnectPlanTests {
    static func main() {
        var plan = ReconnectPlan()
        var delays: [Double] = []
        while let delay = plan.next() { delays.append(delay) }
        precondition(delays.count == ReconnectPlan.limit)
        precondition(Array(delays.prefix(6)) == [0, 1, 2, 4, 8, 8] && delays.last == 8)
        precondition(plan.next() == nil)
        plan.reset()
        precondition(plan.next() == 0)
        plan.reset()
        var first: [Double] = []
        while let delay = plan.next(opened: false) { first.append(delay) }
        precondition(first == [0, 1, 2])

        func due(_ waited: Double, online: Bool = true, visible: Bool = true, nudged: Bool = false) -> Bool {
            ReconnectPlan.due(waited: waited, delay: 8, online: online, visible: visible, nudged: nudged)
        }
        precondition(!due(7.9) && due(8))
        precondition(due(0, nudged: true))
        // Never from the background, and only rarely without a network.
        precondition(!due(100, visible: false) && !due(100, visible: false, nudged: true))
        precondition(!due(29, online: false, nudged: true) && due(30, online: false))
        print("reconnect plan ok")
    }
}
