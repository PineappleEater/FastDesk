import CoreGraphics

@main
struct KeyTouchTests {
    static func main() {
        let at = CGPoint(x: 40, y: 20)
        // A tap clicks when the finger lifts, and not before.
        var key = KeyTouch()
        precondition(!key.touched)
        key.began(at: at)
        precondition(key.touched && !key.held)
        key.moved(to: CGPoint(x: 46, y: 26))
        precondition(key.ended() == .click && !key.touched)
        // A finger that slides over the key or away from it does nothing, however long it stays.
        key.began(at: at)
        key.moved(to: CGPoint(x: 40, y: 31))
        precondition(!key.touched)
        key.moved(to: at)
        precondition(key.rested() == .nothing && key.ended() == .nothing)
        // One that rests holds the button, and may move then.
        key.began(at: at)
        precondition(key.rested() == .press && key.held && key.rested() == .nothing)
        key.moved(to: CGPoint(x: 90, y: 90))
        precondition(key.touched && key.ended() == .release && !key.held)
        // The system takes the finger for a gesture of its own.
        key.began(at: at)
        precondition(key.cancelled() == .nothing)
        key.began(at: at)
        _ = key.rested()
        precondition(key.cancelled() == .release && key.ended() == .nothing)
        print("KeyTouchTests: OK")
    }
}
