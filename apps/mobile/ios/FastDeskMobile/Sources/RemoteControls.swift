import SwiftUI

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
    private var zoomed: Bool { zoom > 1.02 }
    let landscape: Bool
    let typing: Bool
    let topBar: Bool
    let edges: EdgeInsets
    /// Beside the other buttons in portrait.
    let voice: AnyView
    let toggleOrientation: () -> Void
    let toggleKeyboard: () -> Void
    let toggleFit: () -> Void
    let mouseKey: (UInt8, Bool) -> Void
    let stopScroll: () -> Void
    let coast: (CGFloat) -> Void
    let scroll: (Int16) -> Void
    @GestureState private var scrolling = false
    @State private var travel = StripTravel()

    var body: some View {
        GeometryReader { proxy in
            let rail = landscape && mode == .trackpadRelative ? TrackpadLayout.rail : 0
            let inputSize = CGSize(width: max(1, proxy.size.width - rail), height: proxy.size.height)
            let pad = TrackpadLayout(in: inputSize, video: videoSize, zoom: zoom,
                                     enabled: mode == .trackpadRelative, landscape: landscape, typing: typing)
            ZStack(alignment: .bottomLeading) {
                if pad.visible {
                    padSurface(pad, height: pad.onRight ? proxy.size.height : pad.surface(safeBottom: edges.bottom))
                        .frame(width: pad.onRight ? pad.right : proxy.size.width,
                               height: pad.onRight ? proxy.size.height : pad.bottom, alignment: .top)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
                }
                if landscape {
                    let reservedTop: CGFloat = topBar ? 58 : 0
                    let space = max(1, proxy.size.height - reservedTop)
                    // Keep the middle of the physical edge clear for the sensor housing.
                    if !typing && proxy.size.height >= 352 && UIDevice.current.userInterfaceIdiom == .phone {
                        VStack(spacing: 0) {
                            railButtons(top: true, bottom: false)
                                .remoteSurface(Capsule())
                            Spacer(minLength: 0)
                            keyboardButton
                            if mode != .directTouch {
                                leftKey.frame(width: 52, height: max(60, proxy.size.height / 2 - 66 - 12 - 50))
                                    .padding(.top, 6)
                            }
                        }
                        .padding(.vertical, 12)
                        .frame(width: TrackpadLayout.rail, height: proxy.size.height)
                    } else {
                        VStack(spacing: 8) {
                            ViewThatFits(in: .vertical) {
                                railButtons().fixedSize(horizontal: false, vertical: true)
                                ScrollView(.vertical, showsIndicators: false) { railButtons() }
                            }
                            .frame(width: 48)
                            .remoteSurface(RoundedRectangle(cornerRadius: 24, style: .continuous))
                            if mode != .directTouch && !typing && space >= 232 {
                                leftKey.frame(width: 52, height: min(120, space - 164))
                            }
                        }
                        .frame(width: TrackpadLayout.rail, height: space)
                        .padding(.leading, edges.leading)
                    }
                } else if pad.visible {
                    HStack(spacing: 8) {
                        rotateButton
                        fitButton
                        keyboardButton
                        voice
                    }
                    .padding(.leading, 18)
                    .padding(.bottom, TrackpadLayout.lift(edges.bottom))
                } else {
                    HStack(spacing: 8) {
                        rotateButton
                        voice
                    }
                    .padding(.leading, 12).padding(.bottom, max(8, edges.bottom))
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
        }
    }

    private func railButtons(top: Bool = true, bottom: Bool = true) -> some View {
        VStack(spacing: 0) {
            if top {
                railIcon("rotate.left", mobileActionLabel("切换竖屏", "Switch to portrait"), toggleOrientation)
                    .accessibilityIdentifier("stream.rotate")
                railIcon(zoomed ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right",
                         zoomed ? mobileActionLabel("显示完整桌面", "Fit desktop") : mobileActionLabel("填满画面", "Fill video area"), toggleFit)
            }
            if bottom {
                railIcon("keyboard", mobileActionLabel("键盘", "Keyboard"), toggleKeyboard)
            }
        }
        .padding(.vertical, 4)
        .frame(width: 48)
    }

    private func railIcon(_ symbol: String, _ title: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 18, weight: .medium))
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
    }

    private var leftKey: some View {
        MouseKey(title: mobileActionLabel("左键", "Left")) { mouseKey(1, $0) }
            .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
            .remoteSurface(RoundedRectangle(cornerRadius: 16, style: .continuous))
    }

    private var rotateButton: some View {
        Button(action: toggleOrientation) {
            Image(systemName: landscape ? "rotate.left" : "rotate.right")
                .font(.system(size: 18, weight: .medium))
            .frame(width: 44, height: 44)
            .contentShape(Circle())
            .remoteSurface(Circle(), interactive: true)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("stream.rotate")
        .accessibilityLabel(landscape ? mobileActionLabel("切换竖屏", "Switch to portrait")
                                       : mobileActionLabel("切换横屏", "Switch to landscape"))
    }

    private var fitButton: some View {
        padButton(zoomed ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right",
                  label: zoomed ? mobileActionLabel("显示完整桌面", "Fit desktop")
                                : mobileActionLabel("填满画面", "Fill video area"),
                  action: toggleFit)
    }

    private var keyboardButton: some View {
        padButton("keyboard", label: mobileActionLabel("键盘", "Keyboard"), action: toggleKeyboard)
    }

    private func padSurface(_ pad: TrackpadLayout, height: CGFloat) -> some View {
        let keys = landscape || typing ? 0 : pad.keys(safeBottom: edges.bottom)
        let shape = RoundedRectangle(cornerRadius: 22, style: .continuous)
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
                        let step = travel.step(to: value.translation.height * ScrollMomentum.wheelPerPoint * ScrollSpeed.strip)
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


    private func padButton(_ icon: String, label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .frame(width: 44, height: 44)
                .contentShape(Circle())
                .remoteSurface(Circle(), interactive: true)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

/// A mouse button beside the pad. It stays down for as long as the thumb does,
/// while another finger moves the pointer.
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
    private var down = false {
        didSet {
            guard down != oldValue else { return }
            backgroundColor = down ? .label.withAlphaComponent(0.16) : .clear
            if down { feedback.impactOccurred() }
            press?(down)
        }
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
    }

    required init?(coder: NSCoder) { fatalError() }

    override func beginTracking(_ touch: UITouch, with event: UIEvent?) -> Bool {
        down = true
        return true
    }

    override func endTracking(_ touch: UITouch?, with event: UIEvent?) { down = false }
    override func cancelTracking(with event: UIEvent?) { down = false }

    // Rotation or a disconnect can remove the key under the thumb.
    override func willMove(toWindow newWindow: UIWindow?) {
        super.willMove(toWindow: newWindow)
        if newWindow == nil { down = false }
    }

    override func accessibilityActivate() -> Bool {
        down = true
        down = false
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
                Text(mobileActionLabel("单指移动鼠标，轻点单击，双指滑动滚页。竖屏下方有左右键，横屏左侧有左键，可以一手按住，另一手移动。",
                                       "Slide to move the pointer, tap to click and slide two fingers to scroll. The mouse keys are below the pad in portrait, and a left key is on the left in landscape. Hold one while another finger moves."))
            }
            Section(mobileActionLabel("画面和触控板都可以", "On both")) {
                Text(mobileActionLabel("点两下双击。点一下后马上再按住，就是按住左键，可以拖动或选字，抬手松开。双指轻点是右键，三指轻点切换键盘。",
                                       "Tap twice to double-click. Tap, then touch again and hold, to keep the left button down for dragging or selecting. Lift to release. Tap with two fingers to right-click, or with three for the keyboard."))
            }
        }
        .navigationTitle(mobileActionLabel("手势指南", "Gestures"))
        .navigationBarTitleDisplayMode(.inline)
    }
}
