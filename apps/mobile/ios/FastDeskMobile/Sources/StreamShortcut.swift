import SwiftUI
import UIKit

/// Keep continuous movement in UIKit. Only the final position and open/close
/// actions cross into SwiftUI, so a drag never re-lays out the remote desktop.
struct StreamShortcut: UIViewRepresentable {
    let home: CGPoint
    let travel: CGRect
    let size: CGFloat
    let open: Bool
    let dimmed: Bool
    let color: UIColor
    let label: String
    let value: String
    var onTouch: () -> Void
    var onDrag: () -> Void
    var onDrop: (CGPoint) -> Void
    var onTap: () -> Void

    func makeUIView(context: Context) -> ShortcutHost { ShortcutHost() }

    func updateUIView(_ host: ShortcutHost, context: Context) {
        let button = host.button
        button.bounds.size = CGSize(width: size, height: size)
        let sameWindow = button.travel == travel
        button.travel = travel
        if !button.hasContact { button.settle(at: home, animated: sameWindow) }
        button.accessibilityLabel = label
        button.accessibilityValue = value
        button.onTouch = onTouch
        button.onDrag = onDrag
        button.onDrop = onDrop
        button.onTap = onTap
        button.update(open: open, dimmed: dimmed, color: color)
    }
}

final class ShortcutHost: UIView {
    let button = ShortcutButton()

    override init(frame: CGRect) {
        super.init(frame: frame)
        addSubview(button)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        guard isUserInteractionEnabled, !isHidden, alpha > 0.01 else { return nil }
        return button.hitTest(button.convert(point, from: self), with: event)
    }
}

final class ShortcutButton: UIControl {
    private let surface = UIVisualEffectView()
    private let glyph = UIImageView()
    private let dot = UIView()
    private var icon: String?
    private var start: CGPoint?
    private var originalCenter = CGPoint.zero
    private var dragging = false
    private var last: (point: CGPoint, time: TimeInterval)?
    private var speed = CGPoint.zero
    private let tapSlop = UILongPressGestureRecognizer().allowableMovement
    var hasContact: Bool { start != nil }
    var travel = CGRect.zero
    var onTouch: (() -> Void)?
    var onDrag: (() -> Void)?
    var onDrop: ((CGPoint) -> Void)?
    var onTap: (() -> Void)?

    override init(frame: CGRect) {
        super.init(frame: frame)
        isAccessibilityElement = true
        accessibilityIdentifier = "stream-orb"
        accessibilityTraits = .button
        for view in [surface, glyph, dot] {
            view.isUserInteractionEnabled = false
            addSubview(view)
        }
        glyph.tintColor = .label
        glyph.contentMode = .center
        dot.layer.borderWidth = 1.5
        dot.layer.cornerRadius = 4.5
        refreshMaterial()
        NotificationCenter.default.addObserver(self, selector: #selector(refreshMaterial),
            name: UIAccessibility.reduceTransparencyStatusDidChangeNotification, object: nil)
        addTarget(self, action: #selector(activate), for: .primaryActionTriggered)
    }

    required init?(coder: NSCoder) { fatalError() }

    @objc private func refreshMaterial() {
        surface.clipsToBounds = true
        let solid = UIAccessibility.isReduceTransparencyEnabled || traitCollection.accessibilityContrast == .high
        surface.layer.borderWidth = solid ? 1 : 0
        surface.layer.borderColor = UIColor.label.resolvedColor(with: traitCollection).cgColor
        if solid {
            surface.effect = nil
            surface.backgroundColor = .secondarySystemBackground
        } else {
            surface.backgroundColor = .clear
            if #available(iOS 26.0, *) {
                surface.effect = UIGlassEffect(style: .regular)
            } else {
                surface.effect = UIBlurEffect(style: .systemMaterial)
            }
        }
    }

    override func traitCollectionDidChange(_ previous: UITraitCollection?) {
        super.traitCollectionDidChange(previous)
        if previous?.accessibilityContrast != traitCollection.accessibilityContrast { refreshMaterial() }
        dot.layer.borderColor = UIColor.systemBackground.resolvedColor(with: traitCollection).cgColor
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        surface.frame = bounds
        surface.layer.cornerRadius = bounds.width / 2
        glyph.frame = bounds
        dot.frame = CGRect(x: bounds.width - 10, y: 1, width: 9, height: 9)
    }

    func update(open: Bool, dimmed: Bool, color: UIColor) {
        let next = open ? "xmark" : "slider.horizontal.3"
        if icon != next {
            icon = next
            glyph.image = UIImage(systemName: next, withConfiguration: UIImage.SymbolConfiguration(pointSize: 17, weight: .semibold))
        }
        dot.backgroundColor = color
        let target: CGFloat = dimmed && !hasContact ? 0.76 : 1
        if alpha != target {
            UIView.animate(withDuration: UIAccessibility.isReduceMotionEnabled ? 0 : 0.2,
                           delay: 0, options: [.allowUserInteraction, .beginFromCurrentState]) { self.alpha = target }
        }
    }

    func settle(at home: CGPoint, animated: Bool) {
        guard center != home else { return }
        guard animated, window != nil, !UIAccessibility.isReduceMotionEnabled else { center = home; return }
        UIView.animate(withDuration: 0.42, delay: 0, usingSpringWithDamping: 0.78, initialSpringVelocity: 0,
                       options: [.allowUserInteraction, .beginFromCurrentState]) { self.center = home }
    }

    override func beginTracking(_ touch: UITouch, with event: UIEvent?) -> Bool {
        guard let superview else { return false }
        // Catch it where it is while it still moves to its edge.
        if let shown = layer.presentation()?.position, shown != center {
            layer.removeAnimation(forKey: "position")
            center = shown
        }
        last = nil
        speed = .zero
        start = touch.location(in: superview)
        originalCenter = center
        dragging = false
        onTouch?()
        return true
    }

    private func move(to touch: UITouch) {
        guard let start, let superview else { return }
        let current = touch.location(in: superview)
        if let last, touch.timestamp > last.time {
            let seconds = CGFloat(touch.timestamp - last.time)
            speed = CGPoint(x: speed.x * 0.4 + (current.x - last.point.x) / seconds * 0.6,
                            y: speed.y * 0.4 + (current.y - last.point.y) / seconds * 0.6)
        }
        last = (current, touch.timestamp)
        let dx = current.x - start.x
        let dy = current.y - start.y
        if !dragging && hypot(dx, dy) > tapSlop {
            dragging = true
            onDrag?()
        }
        UIView.performWithoutAnimation {
            center = CGPoint(x: min(travel.maxX, max(travel.minX, originalCenter.x + dx)),
                             y: min(travel.maxY, max(travel.minY, originalCenter.y + dy)))
        }
    }

    override func continueTracking(_ touch: UITouch, with event: UIEvent?) -> Bool {
        move(to: touch)
        return true
    }

    override func endTracking(_ touch: UITouch?, with event: UIEvent?) {
        guard hasContact else { return }
        if let touch { move(to: touch) }
        start = nil
        if dragging {
            // A flick goes to the edge it was thrown at.
            onDrop?(CGPoint(x: center.x + speed.x * 0.12, y: center.y + speed.y * 0.12))
        } else {
            center = originalCenter
            onTap?()
        }
        dragging = false
    }

    override func cancelTracking(with event: UIEvent?) {
        if hasContact { onDrop?(center) }
        start = nil
        dragging = false
    }

    @objc private func activate() { onTap?() }
    override func accessibilityActivate() -> Bool {
        onTap?()
        return true
    }
}
