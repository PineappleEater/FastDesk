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
    let light: PadLight
    /// Both for VoiceOver only. The canvas below takes every touch.
    let click: (UInt8) -> Void
    let scroll: (Int16) -> Void

    private var stripInUse: Bool { light.contains(.strip) }

    var body: some View {
        if mode == .fullTrackpad { scrollHint } else { separatePad }
    }

    /// Shows where one finger scrolls.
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
        let keys = landscape ? 0 : pad.keys
        let shape = RoundedRectangle(cornerRadius: Corner.large, style: .continuous)
        return HStack(spacing: TrackpadLayout.gap) {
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

            Image(systemName: "arrow.up.arrow.down")
                .frame(width: TrackpadLayout.strip)
                .frame(maxHeight: .infinity)
                .background(.primary.opacity(stripInUse ? 0.12 : 0), in: Capsule())
                .remoteSurface(Capsule())
                .accessibilityLabel(mobileActionLabel("滚动", "Scroll"))
                .accessibilityAdjustableAction { scroll($0 == .increment ? 120 : -120) }
                .padding(.vertical, landscape ? TrackpadLayout.stripInset(height) : 0)
        }
        .allowsHitTesting(false)
        .padding(.horizontal, pad.margin)
        .frame(height: landscape ? max(0, height - 16) : height)
        .padding(.top, 8)
    }
}

/// The left mouse key under the column of controls in landscape. It lies outside the canvas and
/// passes its touches on, so a finger moves the pointer from here as well.
struct LeftMouseKey: View {
    let down: Bool
    let canvas: () -> VideoCanvasUIView?

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Corner.medium, style: .continuous)
        MouseKeyFace(title: mobileActionLabel("左键", "Left"), down: down) { canvas()?.click(1) }
            .clipShape(shape)
            .remoteSurface(shape)
            .overlay(TouchRelay(canvas: canvas))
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
    let canvas: () -> VideoCanvasUIView?

    func makeUIView(context: Context) -> TouchRelayView { TouchRelayView() }
    func updateUIView(_ view: TouchRelayView, context: Context) { view.canvas = canvas }
}

private final class TouchRelayView: UIView {
    var canvas: (() -> VideoCanvasUIView?)?
    private var touched = false

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        touched = true
        canvas?()?.touchesBegan(touches, with: event)
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        canvas?()?.touchesMoved(touches, with: event)
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        touched = false
        canvas?()?.touchesEnded(touches, with: event)
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        touched = false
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
                Text(mobileActionLabel("轻点哪里就点哪里，单指滑动页面。长按后松手是右键。双指捏合放大，放大后单指先移动画面，到边再滚页。",
                                       "Tap to click there and slide one finger to scroll. Hold and lift to right-click. Pinch to zoom. When zoomed in, a slide moves the picture first and scrolls the page at its edge."))
            }
            Section(mobileActionLabel("触控板：像电脑", "Pad: like a laptop")) {
                Text(mobileActionLabel("单指移动鼠标，轻点单击，双指滑动滚页。左右键也是触控板的一部分，手指可以直接滑过。停在键上不动，震动后就是按下：抬手松开，继续滑动或移动另一根手指就是拖动。竖屏的键在触控板底部，横屏的左键在屏幕左侧。",
                                       "Slide to move the pointer, tap to click and slide two fingers to scroll. The mouse keys are part of the pad, so a finger can slide across them. Rest it on a key until it vibrates to press the button. Lift to release, or slide on or move another finger to drag. In portrait the keys are at the bottom of the pad, in landscape a left key is on the left of the screen."))
            }
            Section(mobileActionLabel("全屏触控板", "Full trackpad")) {
                Text(mobileActionLabel("整个屏幕都是触控板。沿右侧的竖线上下滑动滚页，双指捏合放大，放大后双指移动画面。",
                                       "The whole screen is the pad. Slide along the line on the right side to scroll. Pinch to zoom, then move the picture with two fingers."))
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
