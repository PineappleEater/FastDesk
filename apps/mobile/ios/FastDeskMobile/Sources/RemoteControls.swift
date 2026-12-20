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
