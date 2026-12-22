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

/// One shared backdrop for the launcher and the shortcuts it reveals.
struct ShortcutSurfaces<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        if #available(iOS 26.0, *) {
            GlassEffectContainer(spacing: 6) { content }
        } else {
            content
        }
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
    let zoomed: Bool
    let toggleFit: () -> Void
    let toggleHold: () -> Void
    let stopScroll: () -> Void
    let coast: (CGFloat) -> Void
    let scroll: (Int16) -> Void
    @GestureState private var scrolling = false
    @State private var previous: CGFloat = 0

    var body: some View {
        GeometryReader { proxy in
            let height = mode.padHeight(in: proxy.size)
            ZStack(alignment: .bottom) {
                if height > 0 {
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
                    HStack {
                        Button(action: toggleFit) {
                            Image(systemName: zoomed ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right")
                                .frame(width: 44, height: 44)
                                .contentShape(Circle())
                                .remoteSurface(Circle(), interactive: true)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(zoomed ? mobileActionLabel("显示完整桌面", "Fit desktop")
                                                  : mobileActionLabel("填满画面", "Fill video area"))
                        Spacer()
                    }.padding(.leading, 18).padding(.bottom, 12)
                }
                Button {
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    toggleHold()
                } label: {
                    Label(holding ? mobileActionLabel("松开左键", "Release")
                                  : mobileActionLabel("按住左键", "Hold left"),
                          systemImage: holding ? "hand.raised.fill" : "hand.tap")
                        .font(.subheadline.weight(.medium))
                        .frame(minHeight: 44)
                        .padding(.horizontal, 16)
                        .lineLimit(1)
                        .contentShape(Capsule())
                        .remoteSurface(Capsule(), interactive: true)
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(holding ? .isSelected : [])
                .padding(.trailing, height > 0 ? 56 : 0)
                .padding(.bottom, height > 0 ? 12 : 8)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
        }
    }
}
