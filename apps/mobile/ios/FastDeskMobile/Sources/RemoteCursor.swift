import os
import UIKit

/// The shape of the mouse as the computer sent it.
struct CursorShape {
    let image: CGImage
    /// The point that clicks, in pixels of the image.
    let hot: CGPoint
    /// The width as a part of the desktop.
    let span: CGFloat

    /// Six little-endian 16-bit numbers, then premultiplied BGRA.
    init?(_ bytes: Data) {
        func number(_ i: Int) -> Int { Int(bytes[bytes.startIndex + 2 * i]) | Int(bytes[bytes.startIndex + 2 * i + 1]) << 8 }
        guard bytes.count > 12 else { return nil }
        let width = number(0), height = number(1)
        guard width > 0, height > 0, bytes.count == 12 + width * height * 4,
              let pixels = CGDataProvider(data: bytes.dropFirst(12) as CFData),
              let image = CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
                                  space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                  bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedFirst.rawValue)
                                      .union(.byteOrder32Little),
                                  provider: pixels, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { return nil }
        self.image = image
        hot = CGPoint(x: CGFloat(Int16(truncatingIfNeeded: number(2))), y: CGFloat(Int16(truncatingIfNeeded: number(3))))
        span = CGFloat(number(4)) / 65535
    }
}

/// Draws the mouse over the picture, where it moves with the finger.
final class CursorLayer: CALayer {
    /// The number follows from the shape, so it is the same for every computer.
    private var shapes: [UInt32: CursorShape] = [:]
    private var number: UInt32?
    private var shape: CursorShape?

    override init() {
        super.init()
        isHidden = true
    }

    override init(layer: Any) { super.init(layer: layer) }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    /// `picture` is where the whole desktop lies on the screen right now.
    func show(_ cursor: RustCoreBridge.RemoteCursor, on picture: CGRect) {
        if cursor.drawn == .here, cursor.shape != number {
            if let known = shapes[cursor.shape] ?? RustCoreBridge.remoteCursorShape(cursor.shape) {
                if shapes.count >= 256 { shapes.removeAll() }
                shapes[cursor.shape] = known
                shape = known
                contents = known.image
                number = cursor.shape
            }
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        isHidden = cursor.drawn != .here || shape == nil
        if let shape, !isHidden {
            frame = CursorPlacement.frame(size: CGSize(width: shape.image.width, height: shape.image.height), hot: shape.hot,
                                          span: shape.span, at: cursor.at, picture: picture)
        }
        CATransaction.commit()
    }
}

/// Waits on a thread of its own, so that nothing has to ask at every frame.
final class CursorWatch {
    private let stopped = OSAllocatedUnfairLock(initialState: false)

    init(_ changed: @escaping @MainActor () -> Void) {
        let stopped = stopped
        let thread = Thread {
            var seen: UInt64 = 0
            while !stopped.withLock({ $0 }) {
                let now = fastdesk_mobile_cursor_wait(seen, 1000)
                guard now != seen else { continue }
                seen = now
                DispatchQueue.main.async { MainActor.assumeIsolated { changed() } }
            }
        }
        thread.qualityOfService = .userInteractive
        thread.name = "com.fastdesk.mobile.cursor"
        thread.start()
    }

    func stop() { stopped.withLock { $0 = true } }
}
