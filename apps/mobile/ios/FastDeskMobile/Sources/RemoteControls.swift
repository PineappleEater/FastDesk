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
    let landscape: Bool
    let typing: Bool
    let topBar: Bool
    let edges: EdgeInsets
    let toggleOrientation: () -> Void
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
            let rail = landscape && mode == .trackpadRelative ? TrackpadLayout.rail : 0
            let inputSize = CGSize(width: max(1, proxy.size.width - rail), height: proxy.size.height)
            let pad = TrackpadLayout(in: inputSize, video: videoSize, zoom: zoom,
                                     enabled: mode == .trackpadRelative, landscape: landscape, typing: typing)
            ZStack(alignment: .bottomLeading) {
                if pad.visible {
                    padSurface(height: pad.onRight ? proxy.size.height : pad.bottom)
                        .frame(width: pad.onRight ? pad.right : proxy.size.width,
                               height: pad.onRight ? proxy.size.height : pad.bottom)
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
                            railButtons(top: false, bottom: true)
                                .remoteSurface(Capsule())
                        }
                        .padding(.vertical, 20)
                        .frame(width: TrackpadLayout.rail, height: proxy.size.height)
                    } else {
                        ViewThatFits(in: .vertical) {
                            railButtons().fixedSize(horizontal: false, vertical: true)
                            ScrollView(.vertical, showsIndicators: false) { railButtons() }
                        }
                        .frame(width: 48)
                        .remoteSurface(RoundedRectangle(cornerRadius: 24, style: .continuous))
                        .frame(width: TrackpadLayout.rail, height: space)
                        .padding(.leading, edges.leading)
                    }
                } else if pad.visible {
                    HStack(spacing: 8) {
                        rotateButton
                        fitButton
                        if proxy.size.width >= 362 { keyboardButton }
                        Spacer(minLength: 0)
                        holdButton(compact: proxy.size.width < 436)
                        Spacer(minLength: 0)
                    }
                    .padding(.leading, 18)
                    .padding(.trailing, 122)
                    .padding(.bottom, max(12, edges.bottom))
                } else {
                    rotateButton.padding(.leading, 12).padding(.bottom, max(8, edges.bottom))
                    if mode == .fullTrackpad {
                        holdButton(compact: false)
                            .frame(maxWidth: .infinity, alignment: .center)
                            .padding(.bottom, max(8, edges.bottom))
                    }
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
                if mode != .directTouch {
                    railIcon(holding ? "hand.raised.fill" : "hand.tap",
                             holding ? mobileActionLabel("松开左键", "Release") : mobileActionLabel("按住左键", "Hold left"),
                             changeHold, selected: holding)
                }
            }
        }
        .padding(.vertical, 4)
        .frame(width: 48)
    }

    private func railIcon(_ symbol: String, _ title: String, _ action: @escaping () -> Void,
                          selected: Bool = false) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 18, weight: .medium))
                .foregroundStyle(selected ? Color.white : Color.primary)
                .frame(width: 36, height: 36)
                .background(selected ? Color.accentColor : Color.clear, in: Circle())
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private func changeHold() {
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        toggleHold()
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

    private func padSurface(height: CGFloat) -> some View {
        HStack(spacing: 8) {
            // All pointer contacts outside the scroll strip reach the canvas.
            ZStack {
                if height > 140 {
                    Image(systemName: "hand.draw").font(.title3).foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                }
            }
            .padding(.bottom, landscape ? 0 : 48)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .remoteSurface(RoundedRectangle(cornerRadius: 22, style: .continuous))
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
                        let step = Int16(clamping: Int((delta * ScrollMomentum.wheelPerPoint).rounded()))
                        if step != 0 { scroll(step) }
                    }
                    .onEnded { value in
                        if !holding { coast(value.predictedEndTranslation.height - value.translation.height) }
                    })
                .onChange(of: scrolling) { if !$0 { previous = 0 } }
                .accessibilityLabel(mobileActionLabel("滚动", "Scroll"))
                .accessibilityAdjustableAction { scroll($0 == .increment ? 120 : -120) }
                .padding(.top, landscape ? min(topBar ? 116 : 56, max(0, height - 64)) : 0)
        }
        .padding(.leading, landscape ? 8 : 12)
        .padding(.trailing, landscape ? 8 : 12)
        .padding(.vertical, 8)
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
        return Button(action: changeHold) {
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
