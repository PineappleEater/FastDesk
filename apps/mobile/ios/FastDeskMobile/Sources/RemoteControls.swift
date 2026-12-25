import SwiftUI
import UIKit

/// The only three corner sizes. Round controls use Circle or Capsule.
enum Corner {
    /// Chips and small pictures.
    static let small: CGFloat = 8
    /// Tiles, cards and rows of buttons.
    static let medium: CGFloat = 14
    /// Panels, bars and the pad.
    static let large: CGFloat = 24
}

/// What to call the device in the user's hand.
@MainActor var deviceWord: String {
    UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : mobileActionLabel("手机", "phone")
}

/// Only for controls floating over a desktop or thumbnail. Keep the video layer
/// intact and let the compositor sample it, even while the controls move.
private struct RemoteSurface<Shape: InsettableShape>: ViewModifier {
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @Environment(\.colorSchemeContrast) private var contrast
    let shape: Shape
    let interactive: Bool

    @ViewBuilder
    func body(content: Content) -> some View {
        if reduceTransparency || contrast == .increased {
            content
                .foregroundStyle(.primary)
                .background(Color(uiColor: .systemBackground), in: shape)
                .overlay(shape.strokeBorder(.primary, lineWidth: 1).allowsHitTesting(false))
        } else if #available(iOS 26.0, *) {
            content
                .foregroundStyle(.primary)
                .glassEffect(.regular.interactive(interactive), in: shape)
        } else {
            content
                .foregroundStyle(.primary)
                .background(.regularMaterial, in: shape)
        }
    }
}

extension View {
    func remoteSurface<S: InsettableShape>(_ shape: S, interactive: Bool = false) -> some View {
        modifier(RemoteSurface(shape: shape, interactive: interactive))
    }
}

/// Standard button sizes, tint and pressed feedback stay with the system.
private struct MobileButton: ViewModifier {
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @Environment(\.colorSchemeContrast) private var contrast
    let prominent: Bool

    @ViewBuilder
    func body(content: Content) -> some View {
        if #available(iOS 26, *), !reduceTransparency, contrast == .standard {
            if prominent { content.buttonStyle(.glassProminent) }
            else { content.buttonStyle(.glass) }
        } else if prominent {
            content.buttonStyle(.borderedProminent)
        } else {
            content.buttonStyle(.bordered)
        }
    }
}

extension View {
    func mobileButton(prominent: Bool = false) -> some View {
        modifier(MobileButton(prominent: prominent))
    }
}

struct TrackpadControls: View {
    let mode: TouchControlMode
    let videoSize: CGSize
    let zoom: CGFloat
    let landscape: Bool
    let typing: Bool
    let mouseKey: (UInt8, Bool) -> Void
    let stopScroll: () -> Void
    let coast: (CGFloat) -> Void
    let scroll: (Int16) -> Void
    var stripInUse = false
    @GestureState private var scrolling = false
    @State private var travel = StripTravel()

    var body: some View {
        if mode == .fullTrackpad { scrollHint } else { separatePad }
    }

    /// Shows where one finger scrolls. The canvas below takes the touch.
    private var scrollHint: some View {
        Capsule()
            // Reads on a white page and on a dark window.
            .fill(Color(white: 0.55).opacity(stripInUse ? 1 : 0.7))
            .overlay(Capsule().strokeBorder(.white.opacity(0.45), lineWidth: 0.5))
            .frame(width: stripInUse ? 7 : 4, height: 88)
            .padding(.trailing, 5)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .trailing)
            .allowsHitTesting(false)
            .animation(.easeOut(duration: 0.15), value: stripInUse)
            .accessibilityElement()
            .accessibilityLabel(mobileActionLabel("滚动", "Scroll"))
            .accessibilityAdjustableAction { scroll($0 == .increment ? 120 : -120) }
    }

    private var separatePad: some View {
        GeometryReader { proxy in
            let pad = TrackpadLayout(in: proxy.size, video: videoSize, zoom: zoom,
                                     enabled: mode == .trackpadRelative, landscape: landscape, typing: typing)
            if pad.visible {
                padSurface(pad, height: pad.onRight ? proxy.size.height : pad.surface)
                    .frame(width: pad.onRight ? pad.right : proxy.size.width,
                           height: pad.onRight ? proxy.size.height : pad.bottom, alignment: .top)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
            }
        }
    }

    private func padSurface(_ pad: TrackpadLayout, height: CGFloat) -> some View {
        let keys = landscape || typing ? 0 : pad.keys
        let shape = RoundedRectangle(cornerRadius: Corner.large, style: .continuous)
        return HStack(spacing: 8) {
            // All pointer contacts outside the scroll strip reach the canvas.
            ZStack {
                if height - keys > 100 {
                    Image(systemName: "hand.draw").font(.title3).foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                }
            }
            .padding(.bottom, keys)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .remoteSurface(shape)
            .allowsHitTesting(false)
            .overlay(alignment: .bottom) {
                if keys > 0 {
                    HStack(spacing: 0) {
                        MouseKey(title: mobileActionLabel("左键", "Left")) { mouseKey(1, $0) }
                        Divider().padding(.vertical, 10)
                        MouseKey(title: mobileActionLabel("右键", "Right")) { mouseKey(3, $0) }
                    }
                    .frame(height: keys)
                    .overlay(alignment: .top) { Divider() }
                    .frame(maxHeight: .infinity, alignment: .bottom)
                    .clipShape(shape)
                }
            }

            Image(systemName: "arrow.up.arrow.down")
                .frame(width: 48)
                .frame(maxHeight: .infinity)
                .contentShape(Capsule())
                .remoteSurface(Capsule(), interactive: true)
                .gesture(DragGesture(minimumDistance: 0)
                    .updating($scrolling) { _, active, _ in active = true }
                    .onChanged { value in
                        stopScroll()
                        let step = travel.step(to: value.translation.height * ScrollMomentum.wheelPerPoint(mode) * ScrollSpeed.strip)
                        if step != 0 { scroll(step) }
                    }
                    .onEnded { value in
                        coast(value.predictedEndTranslation.height - value.translation.height)
                    })
                .onChange(of: scrolling) { if !$0 { travel = StripTravel() } }
                .accessibilityLabel(mobileActionLabel("滚动", "Scroll"))
                .accessibilityAdjustableAction { scroll($0 == .increment ? 120 : -120) }
                .padding(.vertical, landscape ? min(68, max(0, height - 64) / 2) : 0)
        }
        .padding(.horizontal, landscape ? 8 : 12)
        .frame(height: landscape ? max(0, height - 16) : height)
        .padding(.top, 8)
    }
}

/// The left mouse key under the column of controls in landscape.
struct LeftMouseKey: View {
    let press: (Bool) -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Corner.medium, style: .continuous)
        MouseKey(title: mobileActionLabel("左键", "Left"), press: press).clipShape(shape).remoteSurface(shape)
    }
}

/// A mouse button beside the pad. It clicks when the finger lifts. A thumb that rests on it
/// holds it down, while another finger moves the pointer.
private struct MouseKey: UIViewRepresentable {
    let title: String
    let press: (Bool) -> Void

    func makeUIView(context: Context) -> MouseKeyControl { MouseKeyControl() }

    func updateUIView(_ key: MouseKeyControl, context: Context) {
        key.press = press
        key.title = title
    }
}

private final class MouseKeyControl: UIControl {
    var press: ((Bool) -> Void)?
    var title = "" {
        didSet {
            caption.text = title
            accessibilityLabel = title
        }
    }
    private let caption = UILabel()
    private let feedback = UIImpactFeedbackGenerator(style: .light)
    private var finger = KeyTouch() { didSet { show() } }
    private var resting: DispatchWorkItem?
    private var releasing: DispatchWorkItem?
    private var down = false {
        didSet {
            guard down != oldValue else { return }
            show()
            if down {
                feedback.impactOccurred()
                feedback.prepare()
            }
            press?(down)
        }
    }

    private func show() {
        backgroundColor = down ? .label.withAlphaComponent(0.16) : finger.touched ? .label.withAlphaComponent(0.07) : .clear
    }

    private func take(_ step: KeyTouch.Step) {
        resting?.cancel()
        resting = nil
        switch step {
        case .nothing: break
        case .press: down = true
        case .release: down = false
        case .click:
            finishClick()
            down = true
            let release = DispatchWorkItem { [weak self] in self?.down = false }
            releasing = release
            DispatchQueue.main.asyncAfter(deadline: .now() + KeyTouch.click, execute: release)
        }
    }

    private func finishClick() {
        guard let releasing else { return }
        releasing.cancel()
        self.releasing = nil
        down = false
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        caption.font = .preferredFont(forTextStyle: .caption1)
        caption.textColor = .secondaryLabel
        caption.textAlignment = .center
        caption.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        addSubview(caption)
        isAccessibilityElement = true
        accessibilityTraits = .button
        feedback.prepare()
    }

    required init?(coder: NSCoder) { fatalError() }

    override func beginTracking(_ touch: UITouch, with event: UIEvent?) -> Bool {
        finishClick()
        finger.began(at: touch.location(in: self))
        let rest = DispatchWorkItem { [weak self] in
            guard let self else { return }
            take(finger.rested())
        }
        resting = rest
        DispatchQueue.main.asyncAfter(deadline: .now() + KeyTouch.holdAfter, execute: rest)
        return true
    }

    override func continueTracking(_ touch: UITouch, with event: UIEvent?) -> Bool {
        finger.moved(to: touch.location(in: self))
        return true
    }

    override func endTracking(_ touch: UITouch?, with event: UIEvent?) {
        if let touch { finger.moved(to: touch.location(in: self)) }
        take(finger.ended())
    }

    override func cancelTracking(with event: UIEvent?) { take(finger.cancelled()) }

    // Rotation or a disconnect can remove the key under the thumb.
    override func willMove(toWindow newWindow: UIWindow?) {
        super.willMove(toWindow: newWindow)
        guard newWindow == nil else { return }
        take(finger.cancelled())
        finishClick()
    }

    override func accessibilityActivate() -> Bool {
        take(.click)
        return true
    }
}

struct GestureGuide: View {
    var body: some View {
        List {
            Section(mobileActionLabel("画面：像平板", "Picture: like a tablet")) {
                Text(mobileActionLabel("轻点哪里就点哪里，单指滑动页面。长按后松手是右键。双指捏合放大，放大后单指先移动画面，到边再滚页。",
                                       "Tap to click there and slide one finger to scroll. Hold and lift to right-click. Pinch to zoom. When zoomed in, a slide moves the picture first and scrolls the page at its edge."))
            }
            Section(mobileActionLabel("触控板：像电脑", "Pad: like a laptop")) {
                Text(mobileActionLabel("单指移动鼠标，轻点单击，双指滑动滚页。竖屏下方有左右键，横屏左侧有左键：轻点单击，按住到震动后用另一手移动，就是拖动。",
                                       "Slide to move the pointer, tap to click and slide two fingers to scroll. The mouse keys are below the pad in portrait, and a left key is on the left in landscape. Tap one to click. To drag, hold it until it vibrates and move another finger."))
            }
            Section(mobileActionLabel("全屏触控板", "Full trackpad")) {
                Text(mobileActionLabel("整个屏幕都是触控板。沿右侧的竖线上下滑动滚页，双指捏合放大，放大后双指移动画面。",
                                       "The whole screen is the pad. Slide along the line on the right side to scroll. Pinch to zoom, then move the picture with two fingers."))
            }
            Section(mobileActionLabel("画面和触控板都可以", "On both")) {
                Text(mobileActionLabel("点两下双击。点一下后马上再按住，就是按住左键，可以拖动或选字，抬手松开。双指轻点是右键，三指轻点切换键盘。",
                                       "Tap twice to double-click. Tap, then touch again and hold, to keep the left button down for dragging or selecting. Lift to release. Tap with two fingers to right-click, or with three for the keyboard."))
            }
        }
        .navigationTitle(mobileActionLabel("手势说明", "Gestures"))
        .navigationBarTitleDisplayMode(.inline)
    }
}
