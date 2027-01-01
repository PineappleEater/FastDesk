import UIKit

/// The keys a phone keyboard lacks. They fill the width evenly and never scroll: two rows on a
/// phone in portrait, one row of sixteen where there is room. The blue key at the right end
/// hides the keyboard, and so does a swipe down anywhere on the bar.
final class RemoteAccessoryToolbarView: UIInputView, UIGestureRecognizerDelegate {
    var onKey: ((_ vk: Int16, _ extended: Bool, _ modifiers: UInt8) -> Void)?
    var onCopy: (() -> Void)?
    var onPaste: (() -> Void)?
    var onStickyStatesChanged: ((StickyModifierStates) -> Void)?
    var onDismissKeyboard: (() -> Void)?
    var onNeedsHeightReload: (() -> Void)?

    private enum Key: Equatable {
        case press(String, Int16, extended: Bool = false, modifiers: UInt8 = 0)
        case sticky(StickyModifierKind)
        case copy, paste, function, dismiss
    }

    private static let spacing: CGFloat = 5
    private static let rowHeight: CGFloat = 38

    private var isMacHost: Bool
    private var stickyStates = StickyModifierStates()
    private var lastModifierTapTime: [StickyModifierKind: TimeInterval] = [:]
    private var functionKeys = false
    private var keys: [(key: Key, button: KeyCap)] = []
    private var wide = false
    private let composingLabel = UILabel()
    private lazy var height = heightAnchor.constraint(equalToConstant: totalHeight)

    private let lightHaptic = UIImpactFeedbackGenerator(style: .light)
    private let mediumHaptic = UIImpactFeedbackGenerator(style: .medium)

    init(isMacHost: Bool) {
        self.isMacHost = isMacHost
        super.init(frame: CGRect(x: 0, y: 0, width: 320, height: 92), inputViewStyle: .keyboard)
        allowsSelfSizing = true
        autoresizingMask = [.flexibleWidth]
        overrideUserInterfaceStyle = .dark // the keyboard below is always dark
        composingLabel.font = .preferredFont(forTextStyle: .title3)
        composingLabel.textColor = .label
        composingLabel.lineBreakMode = .byTruncatingHead
        composingLabel.isHidden = true
        addSubview(composingLabel)
        height.isActive = true
        let swipe = UIPanGestureRecognizer(target: self, action: #selector(swipeDown(_:)))
        swipe.delegate = self
        addGestureRecognizer(swipe)
        rebuild()
    }

    override func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
        guard let pan = recognizer as? UIPanGestureRecognizer, pan.view === self else {
            return super.gestureRecognizerShouldBegin(recognizer)
        }
        let speed = pan.velocity(in: self)
        return speed.y > abs(speed.x)
    }

    @objc private func swipeDown(_ pan: UIPanGestureRecognizer) {
        guard pan.state == .changed, pan.translation(in: self).y > 24 else { return }
        pan.state = .cancelled
        lightHaptic.impactOccurred()
        onDismissKeyboard?()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    private var narrowFn = false
    private var totalHeight: CGFloat {
        let rows: CGFloat = wide ? 1 : (narrowFn ? 3 : 2)
        return rows * Self.rowHeight + (rows - 1) * Self.spacing + 10
    }

    override var intrinsicContentSize: CGSize {
        CGSize(width: UIView.noIntrinsicMetric, height: totalHeight)
    }

    func updateIsMacHost(_ isMac: Bool) {
        guard isMacHost != isMac else { return }
        isMacHost = isMac
        rebuild()
    }

    func syncStickyStates(_ states: StickyModifierStates) {
        guard stickyStates != states else { return }
        stickyStates = states
        refresh()
    }

    /// Letters of an unfinished Chinese or Japanese word. The text field itself is invisible,
    /// and the keys have no use until the word is chosen, so the letters take their place.
    func showComposing(_ text: String?) {
        composingLabel.text = text
        composingLabel.isHidden = text == nil
        keys.forEach { $0.button.isHidden = text != nil }
    }

    private var page: [Key] {
        func key(_ title: String, _ vk: Int16) -> Key { .press(title, vk, extended: true) }
        let control = HardwareKeyMapper.modCtrl
        if functionKeys {
            let f = (1...12).map { Key.press("F\($0)", Int16(0x6F + $0)) }
            let ends = [key("Home", 0x24), key("End", 0x23)]
            return f + ends + (wide ? [] : [key("Ins", 0x2D), key("Del", 0x2E)]) + [.function, .dismiss]
        }
        let top: [Key] = [.press("Esc", 0x1B), .press("Tab", 0x09), .sticky(.ctrl), .sticky(.alt), .sticky(.meta), .sticky(.shift)]
        let stop = Key.press("^C", 0x43, modifiers: control)
        let bottom: [Key] = [.copy, .paste, key("←", 0x25), key("↑", 0x26), key("↓", 0x28), key("→", 0x27)]
        return wide ? top + [key("Del", 0x2E)] + bottom + [stop, .function, .dismiss] : top + [stop] + bottom + [.function, .dismiss]
    }

    private func rebuild() {
        keys.forEach { $0.button.removeFromSuperview() }
        keys = page.map { key in
            let button = KeyCap()
            switch key {
            case let .press(title, _, _, _): button.show(title)
            case .sticky(.ctrl): button.show("Ctrl")
            case .sticky(.alt): button.show(isMacHost ? "⌥" : "Alt", spoken: "Alt")
            case .sticky(.meta): button.show(isMacHost ? "⌘" : "Win", spoken: isMacHost ? "Command" : "Windows")
            case .sticky(.shift): button.show("Shift")
            case .copy: button.show(mobileActionLabel("复制", "Copy"))
            case .paste: button.show(mobileActionLabel("粘贴", "Paste"))
            case .function: button.show("Fn")
            case .dismiss:
                button.show(nil, spoken: mobileActionLabel("收起键盘", "Hide keyboard"),
                            image: UIImage(systemName: "keyboard.chevron.compact.down"), size: 20)
                button.prominent = true
            }
            button.addAction(UIAction { [weak self] _ in self?.tap(key) }, for: .touchUpInside)
            button.isHidden = !composingLabel.isHidden
            addSubview(button)
            return (key, button)
        }
        refresh()
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let area = bounds.inset(by: UIEdgeInsets(top: 0, left: max(6, safeAreaInsets.left), bottom: 0, right: max(6, safeAreaInsets.right)))
        let winH = window?.bounds.height ?? 999
        let nextWide = area.width >= 640 || (winH <= 340 && area.width >= 500)
        if nextWide != wide {
            wide = nextWide
            height.constant = totalHeight
            invalidateIntrinsicContentSize()
            rebuild()
            if window != nil {
                // Ask owning first responder in the app window to re-measure accessory bar height without dismissing keyboard.
                DispatchQueue.main.async { [weak self] in
                    guard let self else { return }
                    var v: UIView? = self.superview
                    while let cur = v {
                        cur.setNeedsLayout()
                        v = cur.superview
                    }
                    if let reload = self.onNeedsHeightReload {
                        reload()
                    } else {
                        self.findFirstResponder(in: self.window)?.reloadInputViews()
                    }
                }
            }
        }
        let nextNarrowFn = !wide && functionKeys && area.width < 390
        let columns = wide ? 16 : functionKeys ? (nextNarrowFn ? 7 : 10) : 8
        let rows = wide ? 1 : (nextNarrowFn ? 3 : 2)
        if nextNarrowFn != narrowFn {
            narrowFn = nextNarrowFn
            height.constant = totalHeight
            invalidateIntrinsicContentSize()
            setNeedsLayout()
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                if let reload = self.onNeedsHeightReload {
                    reload()
                } else {
                    self.findFirstResponder(in: self.window)?.reloadInputViews()
                }
            }
        }
        let width = (area.width - CGFloat(columns - 1) * Self.spacing) / CGFloat(columns)
        // The last column belongs to the key that hides the keyboard.
        let perRow = wide ? columns : columns - 1
        for (index, item) in keys.enumerated() {
            let last = !wide && item.key == .dismiss
            let column = last ? perRow : index % perRow
            let span = !wide && item.key == .function ? perRow - column : 1
            item.button.frame = CGRect(x: area.minX + CGFloat(column) * (width + Self.spacing),
                                       y: 6 + (last ? 0 : CGFloat(index / perRow) * (Self.rowHeight + Self.spacing)),
                                       width: CGFloat(span) * (width + Self.spacing) - Self.spacing,
                                       height: last ? CGFloat(rows) * Self.rowHeight + CGFloat(rows - 1) * Self.spacing : Self.rowHeight)
        }
        composingLabel.adjustsFontSizeToFitWidth = true
        composingLabel.minimumScaleFactor = 0.55
        composingLabel.frame = area.insetBy(dx: 10, dy: 4)
    }

    private func findFirstResponder(in view: UIView?) -> UIResponder? {
        guard let view else { return nil }
        if view.isFirstResponder { return view }
        for sub in view.subviews {
            if let hit = findFirstResponder(in: sub) { return hit }
        }
        return nil
    }

    private func tap(_ key: Key) {
        if case let .sticky(kind) = key { return tapSticky(kind) }
        lightHaptic.impactOccurred()
        switch key {
        case let .press(_, vk, extended, modifiers): onKey?(vk, extended, modifiers)
        case .copy: onCopy?()
        case .paste: onPaste?()
        case .function:
            functionKeys.toggle()
            rebuild()
        case .dismiss: onDismissKeyboard?()
        case .sticky: break
        }
    }

    private func tapSticky(_ kind: StickyModifierKind) {
        let now = ProcessInfo.processInfo.systemUptime
        let last = lastModifierTapTime[kind] ?? 0
        lastModifierTapTime[kind] = now
        if stickyStates[kind] == .latched, now - last < 0.38 {
            stickyStates[kind] = .locked
            mediumHaptic.impactOccurred()
        } else {
            stickyStates[kind] = stickyStates[kind] == .off ? .latched : .off
            lightHaptic.impactOccurred()
        }
        refresh()
        onStickyStatesChanged?(stickyStates)
    }

    private func refresh() {
        for (key, button) in keys {
            switch key {
            case let .sticky(kind): button.state(on: stickyStates[kind] != .off, locked: stickyStates[kind] == .locked)
            case .function: button.state(on: functionKeys, locked: false)
            default: button.state(on: false, locked: false)
            }
        }
    }
}

/// Drawn like the keys of the system keyboard below it.
private final class KeyCap: UIButton {
    private let lockBar = UIView()
    private var on = false
    var prominent = false

    override init(frame: CGRect) {
        super.init(frame: frame)
        layer.cornerRadius = Corner.small
        layer.cornerCurve = .continuous
        tintColor = .white
        setTitleColor(.white, for: .normal)
        titleLabel?.font = .systemFont(ofSize: 15)
        titleLabel?.adjustsFontSizeToFitWidth = true
        titleLabel?.minimumScaleFactor = 0.6
        titleLabel?.lineBreakMode = .byClipping
        titleLabel?.baselineAdjustment = .alignCenters
        lockBar.backgroundColor = .white
        lockBar.layer.cornerRadius = 1
        lockBar.isUserInteractionEnabled = false
        addSubview(lockBar)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    func show(_ title: String?, spoken: String? = nil, image: UIImage? = nil, size: CGFloat = 15) {
        setTitle(title, for: .normal)
        setImage(image?.withConfiguration(UIImage.SymbolConfiguration(pointSize: size, weight: .regular)), for: .normal)
        accessibilityLabel = spoken ?? title
    }

    func state(on: Bool, locked: Bool) {
        self.on = on
        lockBar.isHidden = !locked
        accessibilityTraits = on ? [.button, .selected] : .button
        accessibilityValue = locked ? mobileActionLabel("已锁定", "Locked") : nil
        paint()
    }

    override var isHighlighted: Bool { didSet { paint() } }

    private func paint() {
        backgroundColor = on || prominent ? UIColor.systemBlue.withAlphaComponent(prominent && isHighlighted ? 0.6 : 1) : UIColor.white.withAlphaComponent(isHighlighted ? 0.36 : 0.18)
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        titleLabel?.frame = bounds.insetBy(dx: 2, dy: 0)
        titleLabel?.textAlignment = .center
        lockBar.frame = CGRect(x: bounds.midX - 7, y: bounds.maxY - 5, width: 14, height: 2)
    }
}
