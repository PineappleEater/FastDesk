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
    let holding: Bool
    let videoSize: CGSize
    let zoom: CGFloat
    private var zoomed: Bool { zoom > 1.02 }
    let toggleKeyboard: () -> Void
    let toggleFit: () -> Void
    let toggleHold: () -> Void
    let stopScroll: () -> Void
    let coast: (CGFloat) -> Void
    let scroll: (Int16) -> Void
    @GestureState private var scrolling = false
    @State private var previous: CGFloat = 0

    var body: some View {
        GeometryReader { proxy in
            let pad = TrackpadLayout(in: proxy.size, video: videoSize, zoom: zoom,
                                     enabled: mode == .trackpadRelative)
            let width = pad.onRight ? pad.right : proxy.size.width
            let height = pad.onRight ? proxy.size.height : pad.bottom
            ZStack(alignment: .bottom) {
                if pad.visible {
                    HStack(spacing: 8) {
                        // Leave the whole pad transparent to the canvas's
                        // multi-touch handler, apart from the scroll strip.
                        VStack {
                            if height > 140 {
                                Image(systemName: "hand.draw")
                                    .font(.title3)
                                    .foregroundStyle(.secondary)
                                    .accessibilityHidden(true)
                            }
                        }
                        .padding(.bottom, 48)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .remoteSurface(RoundedRectangle(cornerRadius: 26, style: .continuous))
                        .allowsHitTesting(false)
                        Image(systemName: "arrow.up.arrow.down")
                            .frame(width: 48)
                            .frame(maxHeight: .infinity)
                            .contentShape(Capsule())
                            .remoteSurface(Capsule(), interactive: true)
                            .gesture(DragGesture(minimumDistance: 0)
                                .updating($scrolling) { _, active, _ in active = true }
                                .onChanged { value in
                                    stopScroll()
                                    let delta = value.translation.height - previous
                                    previous = value.translation.height
                                    scroll(Int16(clamping: Int((delta * ScrollMomentum.wheelPerPoint).rounded())))
                                }
                                .onEnded { value in
                                    // SwiftUI predicts the remaining distance from the system gesture.
                                    if !holding { coast(value.predictedEndTranslation.height - value.translation.height) }
                                })
                            .onChange(of: scrolling) { if !$0 { previous = 0 } }
                            .accessibilityLabel(mobileActionLabel("滚动", "Scroll"))
                            .accessibilityAdjustableAction { scroll($0 == .increment ? 120 : -120) }
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .frame(height: height)
                    HStack(spacing: 0) {
                        padButton(zoomed ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right",
                                  label: zoomed ? mobileActionLabel("显示完整桌面", "Fit desktop")
                                                : mobileActionLabel("填满画面", "Fill video area"),
                                  action: toggleFit)
                        if width >= 300 {
                            padButton("keyboard", label: mobileActionLabel("键盘", "Keyboard"),
                                      action: toggleKeyboard)
                                .padding(.leading, 8)
                        }
                        Spacer(minLength: 0)
                        holdButton(compact: width < 380)
                        Spacer(minLength: 0)
                    }
                    .padding(.leading, 18)
                    .padding(.trailing, 122)
                    .padding(.bottom, 12)
                } else {
                    holdButton(compact: false).padding(.bottom, 8)
                }
            }
            .frame(width: width, height: pad.visible ? height : proxy.size.height, alignment: .bottom)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
        }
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

    private func holdButton(compact: Bool) -> some View {
        let title = holding ? mobileActionLabel("松开左键", "Release") : mobileActionLabel("按住左键", "Hold left")
        let symbol = holding ? "hand.raised.fill" : "hand.tap"
        return Button {
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            toggleHold()
        } label: {
            ViewThatFits(in: .horizontal) {
                if !compact {
                    Label(title, systemImage: symbol)
                        .font(.subheadline.weight(.medium))
                        .padding(.horizontal, 16)
                        .fixedSize()
                }
                Image(systemName: symbol)
            }
            .frame(minWidth: 44, minHeight: 44)
            .contentShape(Capsule())
            .remoteSurface(Capsule(), interactive: true)
            .overlay {
                if holding {
                    Capsule().strokeBorder(Color.accentColor, lineWidth: 2).allowsHitTesting(false)
                }
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityAddTraits(holding ? .isSelected : [])
    }
}
