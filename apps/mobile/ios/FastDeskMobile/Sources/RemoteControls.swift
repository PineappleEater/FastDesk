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

/// Glacier light-blue Liquid Glass surface for the landscape control handle tab.
private struct RemoteAccentSurface<Shape: InsettableShape>: ViewModifier {
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @Environment(\.colorSchemeContrast) private var contrast
    let shape: Shape
    let interactive: Bool

    private let glacierTint = Color(red: 0.353, green: 0.722, blue: 1.0) // #5AB8FF
    private let rimColor = Color(red: 0.678, green: 0.878, blue: 1.0)    // #ADE0FF

    @ViewBuilder
    func body(content: Content) -> some View {
        if reduceTransparency || contrast == .increased {
            content
                .foregroundStyle(.white)
                .background(Color(red: 0.22, green: 0.56, blue: 0.90), in: shape)
                .overlay(shape.strokeBorder(Color.white.opacity(0.9), lineWidth: 1).allowsHitTesting(false))
        } else if #available(iOS 26.0, *) {
            content
                .foregroundStyle(.white)
                .glassEffect(.regular.tint(glacierTint.opacity(0.42)).interactive(interactive), in: shape)
                .overlay(shape.strokeBorder(rimColor.opacity(0.62), lineWidth: 0.85).allowsHitTesting(false))
        } else {
            content
                .foregroundStyle(.white)
                .background(.ultraThinMaterial, in: shape)
                .background(
                    LinearGradient(
                        colors: [
                            Color(red: 0.447, green: 0.776, blue: 1.0).opacity(0.50),
                            Color(red: 0.282, green: 0.659, blue: 0.973).opacity(0.36),
                        ],
                        startPoint: .top,
                        endPoint: .bottom
                    ),
                    in: shape
                )
                .overlay(shape.strokeBorder(rimColor.opacity(0.76), lineWidth: 0.9).allowsHitTesting(false))
        }
    }
}

extension View {
    func remoteSurface<S: InsettableShape>(_ shape: S, interactive: Bool = false) -> some View {
        modifier(RemoteSurface(shape: shape, interactive: interactive))
    }

    func remoteAccentSurface<S: InsettableShape>(_ shape: S, interactive: Bool = false) -> some View {
        modifier(RemoteAccentSurface(shape: shape, interactive: interactive))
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
    let light: PadLight
    let stripY: CGFloat?
    var stripOnBezel: Bool = false
    var backdrop: StreamBackdrop = .gray
    var showInnerScrollHint: Bool = true
    /// Both for VoiceOver only. The canvas below takes every touch.
    let click: (UInt8) -> Void
    let scroll: (Int16) -> Void
    @Environment(\.colorScheme) private var colorScheme

    private var stripInUse: Bool { light.contains(.strip) }
    private var cardStripActive: Bool { light.contains(.strip) && !stripOnBezel }
    private var bezelStripLinked: Bool { light.contains(.strip) && stripOnBezel }

    var body: some View {
        Group {
            if mode == .fullTrackpad {
                if showInnerScrollHint { scrollHint }
            } else {
                separatePad
            }
        }
        .coordinateSpace(name: "streamCanvas")
    }

    /// Shows where one finger scrolls with a dynamic edge light glow.
    private var scrollHint: some View {
        GeometryReader { proxy in
            let height = proxy.size.height
            let targetY = stripY ?? height / 2
            let clampedY = min(max(36, targetY), max(36, height - 36))
            ZStack {
                RadialGradient(
                    colors: [Color.black.opacity(0.12), Color.black.opacity(0.04), .clear],
                    center: .center,
                    startRadius: 4,
                    endRadius: 60
                )
                .frame(width: 120, height: 120)
                .scaleEffect(x: 0.48, y: 1.0)
                .position(x: proxy.size.width, y: clampedY)

                RadialGradient(
                    colors: [Color.white.opacity(0.52), Color.white.opacity(0.16), .clear],
                    center: .center,
                    startRadius: 1,
                    endRadius: 48
                )
                .frame(width: 96, height: 96)
                .scaleEffect(x: 0.45, y: 1.0)
                .position(x: proxy.size.width, y: clampedY)
            }
            .opacity(stripInUse ? 1 : 0)
            .animation(.easeOut(duration: 0.18), value: stripInUse)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .clipped()
            .allowsHitTesting(false)
            .accessibilityElement()
            .accessibilityLabel(mobileActionLabel("滚动", "Scroll"))
            .accessibilityAdjustableAction { scroll($0 == .increment ? 120 : -120) }
        }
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
        let shape = RoundedRectangle(cornerRadius: Corner.large, style: .continuous)
        if landscape {
            let onLightGray = backdrop == .gray && colorScheme == .light
            let dividerLit = cardStripActive || bezelStripLinked
            let dividerColor: Color = {
                if dividerLit {
                    return onLightGray
                        ? Color.accentColor.opacity(cardStripActive ? 0.72 : 0.45)
                        : Color(red: 0.73, green: 0.90, blue: 1.0).opacity(cardStripActive ? 0.88 : 0.55)
                }
                return onLightGray ? Color.primary.opacity(0.16) : Color.white.opacity(0.22)
            }()
            let washLeft = onLightGray
                ? Color.accentColor.opacity(0.05)
                : Color(red: 0.35, green: 0.72, blue: 1.0).opacity(0.14)
            let washMid = onLightGray
                ? Color.accentColor.opacity(0.09)
                : Color(red: 0.58, green: 0.83, blue: 1.0).opacity(0.20)
            let washRight = onLightGray
                ? Color.primary.opacity(0.08)
                : Color.white.opacity(0.22)
            let bloomMid = onLightGray ? Color.primary.opacity(0.08) : Color.white.opacity(0.20)
            let bloomCore = onLightGray ? Color.accentColor.opacity(0.32) : Color.white.opacity(0.70)
            let bloomInner = onLightGray
                ? Color.accentColor.opacity(0.12)
                : Color(red: 0.68, green: 0.88, blue: 1.0).opacity(0.28)
            return AnyView(
                HStack(spacing: 0) {
                    ZStack {
                        if height > 100 {
                            Image(systemName: "hand.draw")
                                .font(.title3)
                                .foregroundStyle(.secondary)
                                .opacity(dividerLit ? 0.65 : 1.0)
                                .animation(.easeOut(duration: dividerLit ? 0.08 : 0.22), value: dividerLit)
                                .accessibilityHidden(true)
                        }
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .tutorialAnchor("pad.surface")

                    Rectangle()
                        .fill(dividerColor)
                        .frame(width: dividerLit ? 1.25 : 1.0)
                        .frame(maxHeight: .infinity)
                        .shadow(color: dividerLit ? Color(red: 0.35, green: 0.72, blue: 1.0).opacity(cardStripActive ? 0.55 : 0.30) : .clear,
                                radius: dividerLit ? 4 : 0)
                        .animation(.easeOut(duration: dividerLit ? 0.08 : 0.22), value: dividerLit)

                    ZStack {
                        // Layer 1: full-height wash gradient (full while scrolling card, faint when linked to right bezel).
                        LinearGradient(
                            colors: [washLeft, washMid, washRight],
                            startPoint: .leading,
                            endPoint: .trailing
                        )
                        .mask(
                            LinearGradient(
                                stops: [
                                    .init(color: .white.opacity(0.65), location: 0.0),
                                    .init(color: .white, location: 0.10),
                                    .init(color: .white, location: 0.90),
                                    .init(color: .white.opacity(0.65), location: 1.0)
                                ],
                                startPoint: .top,
                                endPoint: .bottom
                            )
                        )
                        .opacity(cardStripActive ? 1.0 : (bezelStripLinked ? 0.22 : 0.0))
                        .animation(.easeOut(duration: cardStripActive || bezelStripLinked ? 0.08 : 0.22), value: cardStripActive)
                        .animation(.easeOut(duration: bezelStripLinked ? 0.08 : 0.22), value: bezelStripLinked)

                        // Layer 2: finger-centered optical bloom ONLY when scrolling inside the card.
                        GeometryReader { geo in
                            let frame = geo.frame(in: .named("streamCanvas"))
                            let rawY = (stripY ?? frame.midY) - frame.minY
                            let clampedY = min(max(12, rawY), max(12, geo.size.height - 12))
                            ZStack {
                                RadialGradient(
                                    colors: [Color.accentColor.opacity(0.45), bloomMid, .clear],
                                    center: .center,
                                    startRadius: 2,
                                    endRadius: 56
                                )
                                .frame(width: 112, height: 112)
                                .position(x: geo.size.width / 2, y: clampedY)

                                RadialGradient(
                                    colors: [bloomCore, bloomInner, .clear],
                                    center: .center,
                                    startRadius: 1,
                                    endRadius: 30
                                )
                                .frame(width: 60, height: 60)
                                .position(x: geo.size.width / 2, y: clampedY)
                            }
                            .opacity(cardStripActive ? 1 : 0)
                            .animation(.easeOut(duration: cardStripActive ? 0.08 : 0.22), value: cardStripActive)
                        }

                        Image(systemName: "arrow.up.arrow.down")
                            .font(.system(size: 13, weight: .medium))
                            .foregroundStyle(.secondary)
                            .opacity(cardStripActive ? 0.35 : 0.80)
                            .animation(.easeOut(duration: cardStripActive ? 0.08 : 0.22), value: cardStripActive)
                    }
                    .frame(width: TrackpadLayout.strip)
                    .frame(maxHeight: .infinity)
                    .clipped()
                    .tutorialAnchor("pad.scrollStrip")
                    .accessibilityElement()
                    .accessibilityLabel(mobileActionLabel("滚动", "Scroll"))
                    .accessibilityAdjustableAction { scroll($0 == .increment ? 120 : -120) }
                }
                .clipShape(shape)
                .remoteSurface(shape)
                .allowsHitTesting(false)
                .padding(.horizontal, pad.margin)
                .frame(height: max(0, height - 16))
                .padding(.top, 8)
            )
        }

        let keys = pad.keys
        return AnyView(HStack(spacing: TrackpadLayout.gap) {
            ZStack {
                if height - keys > 100 {
                    Image(systemName: "hand.draw").font(.title3).foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                }
            }
            .padding(.bottom, keys)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .remoteSurface(shape)
            .overlay(alignment: .bottom) {
                if keys > 0 {
                    HStack(spacing: 0) {
                        MouseKeyFace(title: mobileActionLabel("左键", "Left"), down: light.contains(.leftKey)) { click(1) }
                        Divider().padding(.vertical, 10)
                        MouseKeyFace(title: mobileActionLabel("右键", "Right"), down: light.contains(.rightKey)) { click(3) }
                    }
                    .frame(height: keys)
                    .overlay(alignment: .top) { Divider() }
                    .frame(maxHeight: .infinity, alignment: .bottom)
                    .clipShape(shape)
                }
            }
            .tutorialAnchor("pad.surface")

            Image(systemName: "arrow.up.arrow.down")
                .frame(width: TrackpadLayout.strip)
                .frame(maxHeight: .infinity)
                .overlay {
                    GeometryReader { geo in
                        let frame = geo.frame(in: .named("streamCanvas"))
                        let rawY = (stripY ?? frame.midY) - frame.minY
                        let clampedY = min(max(12, rawY), max(12, geo.size.height - 12))
                        ZStack {
                            RadialGradient(
                                colors: [.primary.opacity(0.14), .primary.opacity(0.04), .clear],
                                center: .center,
                                startRadius: 2,
                                endRadius: 56
                            )
                            RadialGradient(
                                colors: [Color.white.opacity(0.42), Color.white.opacity(0.12), .clear],
                                center: .center,
                                startRadius: 1,
                                endRadius: 44
                            )
                        }
                        .frame(width: 112, height: 112)
                        .position(x: geo.size.width / 2, y: clampedY)
                        .opacity(stripInUse ? 1 : 0)
                        .animation(.easeOut(duration: 0.18), value: stripInUse)
                    }
                    .clipShape(Capsule())
                    .allowsHitTesting(false)
                }
                .remoteSurface(Capsule())
                .tutorialAnchor("pad.scrollStrip")
                .accessibilityLabel(mobileActionLabel("滚动", "Scroll"))
                .accessibilityAdjustableAction { scroll($0 == .increment ? 120 : -120) }
        }
        .allowsHitTesting(false)
        .padding(.horizontal, pad.margin)
        .frame(height: height)
        .padding(.top, 8))
    }
}

/// Invisible tactile mouse click zone on the landscape left bezel (upper half = left click,
/// lower half = right click). Clean at rest; illuminates softly with a finger-centered bloom on press.
struct SideMouseKey: View {
    let button: UInt8
    let down: Bool
    let padPlace: PadPlace
    let isUpperHalf: Bool
    var backdrop: StreamBackdrop = .gray
    let canvas: () -> VideoCanvasUIView?
    @Environment(\.colorScheme) private var colorScheme
    @State private var touchPoint: CGPoint?

    var body: some View {
        let onLightGray = backdrop == .gray && colorScheme == .light
        let washEdge = onLightGray ? Color.primary.opacity(0.10) : Color.white.opacity(0.14)
        let washFar = onLightGray ? Color.primary.opacity(0.015) : Color.white.opacity(0.02)
        let bloomMid = onLightGray ? Color.primary.opacity(0.08) : Color.white.opacity(0.12)
        let bloomCore = onLightGray ? Color.accentColor.opacity(0.32) : Color.white.opacity(0.48)
        let bloomInner = onLightGray ? Color.accentColor.opacity(0.12) : Color.white.opacity(0.14)
        let label = button == 3 ? mobileActionLabel("右键", "Right") : mobileActionLabel("左键", "Left")
        let maskStops: [Gradient.Stop] = isUpperHalf
            ? [
                .init(color: .clear, location: 0.0),
                .init(color: .white, location: 0.08),
                .init(color: .white, location: 0.78),
                .init(color: .clear, location: 1.0)
            ]
            : [
                .init(color: .clear, location: 0.0),
                .init(color: .white, location: 0.22),
                .init(color: .white, location: 0.92),
                .init(color: .clear, location: 1.0)
            ]
        GeometryReader { proxy in
            let w = max(1, proxy.size.width)
            let h = max(1, proxy.size.height)
            let pt = touchPoint ?? CGPoint(x: w * 0.5, y: h * (isUpperHalf ? 0.44 : 0.56))
            let cx = min(max(10, pt.x), max(10, w - 10))
            let cy = min(max(20, pt.y), max(20, h - 20))
            ZStack {
                // Layer 1: feathered full-zone ambient gradient wash.
                LinearGradient(
                    colors: [washEdge, Color.accentColor.opacity(onLightGray ? 0.10 : 0.08), washFar],
                    startPoint: .leading,
                    endPoint: .trailing
                )
                .mask(
                    LinearGradient(
                        stops: maskStops,
                        startPoint: .top,
                        endPoint: .bottom
                    )
                )
                .opacity(down ? 1 : 0)

                // Layer 2: finger-centered optical light bloom (retains position on fade-out).
                RadialGradient(
                    colors: [Color.accentColor.opacity(0.24), bloomMid, .clear],
                    center: .center,
                    startRadius: 2,
                    endRadius: 58
                )
                .frame(width: 116, height: 116)
                .position(x: cx, y: cy)
                .opacity(down ? 1 : 0)

                RadialGradient(
                    colors: [bloomCore, bloomInner, .clear],
                    center: .center,
                    startRadius: 1,
                    endRadius: 30
                )
                .frame(width: 60, height: 60)
                .position(x: cx, y: cy)
                .opacity(down ? 1 : 0)
            }
            .animation(.easeOut(duration: down ? 0.08 : 0.22), value: down)
            .clipped()
            .overlay(TouchRelay(padPlace: padPlace, onTouchPoint: { touchPoint = $0 }, canvas: canvas))
            .accessibilityElement()
            .accessibilityLabel(label)
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { canvas()?.click(button) }
        }
    }
}

/// Invisible vertical scroll strip occupying the landscape right black bezel in full-trackpad mode.
/// Pure OLED black at rest; illuminates the whole bezel softly plus a finger-centered optical bloom
/// while scrolling, fading out in place on lift.
struct RightScrollBezel: View {
    let inUse: Bool
    let stripY: CGFloat?
    var backdrop: StreamBackdrop = .gray
    let canvas: () -> VideoCanvasUIView?
    let scroll: (Int16) -> Void
    @Environment(\.colorScheme) private var colorScheme
    @State private var touchPoint: CGPoint?

    var body: some View {
        let onLightGray = backdrop == .gray && colorScheme == .light
        let washFar = onLightGray ? Color.primary.opacity(0.015) : Color.white.opacity(0.02)
        let washEdge = onLightGray ? Color.primary.opacity(0.09) : Color.white.opacity(0.11)
        let bloomMid = onLightGray ? Color.primary.opacity(0.08) : Color.white.opacity(0.12)
        let bloomCore = onLightGray ? Color.accentColor.opacity(0.32) : Color.white.opacity(0.48)
        let bloomInner = onLightGray ? Color.accentColor.opacity(0.12) : Color.white.opacity(0.14)
        GeometryReader { proxy in
            let w = max(1, proxy.size.width)
            let h = max(1, proxy.size.height)
            let pt = touchPoint ?? CGPoint(x: w * 0.5, y: stripY ?? h * 0.5)
            let cx = min(max(10, pt.x), max(10, w - 10))
            let cy = min(max(20, pt.y), max(20, h - 20))
            ZStack {
                // Layer 1: feathered full-bezel ambient gradient wash (soft fades at top/bottom curved tips).
                LinearGradient(
                    colors: [washFar, Color.accentColor.opacity(onLightGray ? 0.09 : 0.06), washEdge],
                    startPoint: .leading,
                    endPoint: .trailing
                )
                .mask(
                    LinearGradient(
                        stops: [
                            .init(color: .clear, location: 0.0),
                            .init(color: .white, location: 0.08),
                            .init(color: .white, location: 0.92),
                            .init(color: .clear, location: 1.0)
                        ],
                        startPoint: .top,
                        endPoint: .bottom
                    )
                )
                .opacity(inUse ? 1 : 0)

                // Layer 2: finger-centered optical light bloom.
                RadialGradient(
                    colors: [Color.accentColor.opacity(0.24), bloomMid, .clear],
                    center: .center,
                    startRadius: 2,
                    endRadius: 58
                )
                .frame(width: 116, height: 116)
                .position(x: cx, y: cy)
                .opacity(inUse ? 1 : 0)

                RadialGradient(
                    colors: [bloomCore, bloomInner, .clear],
                    center: .center,
                    startRadius: 1,
                    endRadius: 30
                )
                .frame(width: 60, height: 60)
                .position(x: cx, y: cy)
                .opacity(inUse ? 1 : 0)
            }
            .animation(.easeOut(duration: inUse ? 0.08 : 0.22), value: inUse)
            .clipped()
            .overlay(TouchRelay(padPlace: .strip, onTouchPoint: { touchPoint = $0 }, canvas: canvas))
            .accessibilityElement()
            .accessibilityLabel(mobileActionLabel("滚动", "Scroll"))
            .accessibilityAdjustableAction { scroll($0 == .increment ? 120 : -120) }
        }
    }
}

/// Only the look of a mouse key. The canvas takes its touches, see `touch/keys.rs`: a finger that
/// rests on a key holds the button down, and one that slides moves the pointer.
private struct MouseKeyFace: View {
    let title: String
    let down: Bool
    let click: () -> Void

    var body: some View {
        Text(title).font(.caption).foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(.primary.opacity(down ? 0.18 : 0))
            .allowsHitTesting(false)
            .accessibilityElement()
            .accessibilityLabel(title)
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { click() }
    }
}

private struct TouchRelay: UIViewRepresentable {
    var padPlace: PadPlace = .sideLeftKey
    var onTouchPoint: ((CGPoint) -> Void)? = nil
    let canvas: () -> VideoCanvasUIView?

    func makeUIView(context: Context) -> TouchRelayView { TouchRelayView() }
    func updateUIView(_ view: TouchRelayView, context: Context) {
        view.padPlace = padPlace
        view.onTouchPoint = onTouchPoint
        view.canvas = canvas
    }
}

final class TouchRelayView: UIView {
    var padPlace: PadPlace = .sideLeftKey
    var onTouchPoint: ((CGPoint) -> Void)?
    var canvas: (() -> VideoCanvasUIView?)?
    private var touched = false

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        touched = true
        if let first = touches.first { onTouchPoint?(first.location(in: self)) }
        canvas?()?.touchesBegan(touches, with: event)
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        if let first = touches.first { onTouchPoint?(first.location(in: self)) }
        canvas?()?.touchesMoved(touches, with: event)
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        let remaining = event?.touches(for: self)?.subtracting(touches) ?? []
        if remaining.isEmpty {
            touched = false
        }
        canvas?()?.touchesEnded(touches, with: event)
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        let remaining = event?.touches(for: self)?.subtracting(touches) ?? []
        if remaining.isEmpty {
            touched = false
        }
        canvas?()?.touchesCancelled(touches, with: event)
    }

    // Rotation or a disconnect can remove the key under the thumb.
    override func willMove(toWindow newWindow: UIWindow?) {
        super.willMove(toWindow: newWindow)
        if newWindow == nil, touched {
            touched = false
            canvas?()?.releaseInput()
        }
    }
}

struct GestureGuide: View {
    var body: some View {
        List {
            Section(mobileActionLabel("画面：像平板", "Picture: like a tablet")) {
                Text(mobileActionLabel("轻点哪里就点哪里，单指滑动滚页。长按后松手是右键。双指捏合放大，放大后双指移动画面。",
                                       "Tap to click there and slide one finger to scroll. Hold and lift to right-click. Pinch to zoom, then move the enlarged picture with two fingers."))
            }
            Section(mobileActionLabel("触控板：像电脑", "Pad: like a laptop")) {
                Text(mobileActionLabel("单指在触控板移动鼠标，轻点单击，双指滑动滚页；在画面区单指只滚页，双指缩放和挪动放大的画面。竖屏左右键也是触控板的一部分，手指可以直接滑过移动指针；轻点抬手即可点击，停在键上约 0.19 秒震动后按住，继续滑动或移动另一根手指即可拖动。横屏时左上角边缘为左键、左下角边缘为右键，按下即触发。",
                                       "Slide on the pad to move the pointer, tap to click, and slide two fingers to scroll. On the picture, one finger only scrolls and two fingers zoom and pan when enlarged. The portrait mouse keys are part of the pad, so a finger can slide across them to move the pointer; a quick tap clicks on lift, and resting briefly vibrates and holds for dragging. In landscape, the upper-left bezel is left click and the lower-left bezel is right click, firing immediately on press."))
            }
            Section(mobileActionLabel("全屏触控板", "Full trackpad")) {
                Text(mobileActionLabel("整个屏幕都是触控板。沿屏幕右侧边缘上下滑动滚页，双指捏合放大，放大后双指移动画面。",
                                       "The whole screen is the pad. Slide along the right edge to scroll. Pinch to zoom, then move the picture with two fingers."))
            }
            Section(mobileActionLabel("画面和触控板都可以", "On both")) {
                Text(mobileActionLabel("点两下双击。点一下后马上再按住，就是按住左键，可以拖动或选字，抬手松开。双指轻点是右键，三指轻点切换键盘。",
                                       "Tap twice to double-click. Tap, then touch again and hold, to keep the left button down for dragging or selecting. Lift to release. Tap with two fingers to right-click, or with three for the keyboard."))
            }
            Section(mobileActionLabel("三指滑动：屏幕任意位置", "Three fingers: anywhere on the screen")) {
                // Four fingers belong to iPadOS on an iPad.
                let pad = UIDevice.current.userInterfaceIdiom == .pad
                Text(mobileActionLabel("上滑显示所有窗口，下滑返回。\nWindows：下滑显示桌面，左右滑切换窗口，手指不抬起可以继续选。" + (pad ? "" : "四指左右滑切换虚拟桌面。") + "\nMac：下滑显示当前 App 的窗口，左右滑切换桌面和全屏 App。",
                                       "Swipe up to see all windows and down to go back.\nWindows: swipe down for the desktop and sideways to switch windows. Keep the fingers down to choose another one." + (pad ? "" : " Four fingers sideways switch desktops.") + "\nMac: swipe down for the windows of the app and sideways to switch desktops and full-screen apps."))
            }
        }
        .navigationTitle(mobileActionLabel("手势说明", "Gestures"))
        .navigationBarTitleDisplayMode(.inline)
    }
}
