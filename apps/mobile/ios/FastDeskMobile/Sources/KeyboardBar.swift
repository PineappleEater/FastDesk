import UIKit

/// The keys a phone keyboard lacks. They fill the width evenly and never scroll: two rows of
/// eight on a phone in portrait, one row of sixteen where there is room.
final class RemoteAccessoryToolbarView: UIInputView {
    var onKey: ((_ vk: Int16, _ extended: Bool, _ modifiers: UInt8) -> Void)?
    var onCopy: (() -> Void)?
    var onPaste: (() -> Void)?
    var onStickyStatesChanged: ((StickyModifierStates) -> Void)?
    var onDismissKeyboard: (() -> Void)?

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
        rebuild()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    private var totalHeight: CGFloat {
        let rows: CGFloat = wide ? 1 : 2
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
            return wide ? f + ends + [.function, .dismiss] : f + ends + [key("Ins", 0x2D), .function]
        }
        let top: [Key] = [.press("Esc", 0x1B), .press("Tab", 0x09), .sticky(.ctrl), .sticky(.alt), .sticky(.meta),
                          .sticky(.shift), key("Del", 0x2E)]
        let bottom: [Key] = [.copy, .paste, key("←", 0x25), key("↑", 0x26), key("↓", 0x28), key("→", 0x27),
                             .press("^C", 0x43, modifiers: control), .function]
        return wide ? top + bottom + [.dismiss] : top + [.dismiss] + bottom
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
                            image: UIImage(systemName: "keyboard.chevron.compact.down"))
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
        let nextWide = area.width >= 640
        if nextWide != wide {
            wide = nextWide
            height.constant = totalHeight
            invalidateIntrinsicContentSize()
            rebuild()
        }
        let columns = wide ? 16 : 8
        let width = (area.width - CGFloat(columns - 1) * Self.spacing) / CGFloat(columns)
        for (index, item) in keys.enumerated() {
            item.button.frame = CGRect(x: area.minX + CGFloat(index % columns) * (width + Self.spacing),
                                       y: 6 + CGFloat(index / columns) * (Self.rowHeight + Self.spacing),
                                       width: width, height: Self.rowHeight)
        }
        composingLabel.frame = area.insetBy(dx: 10, dy: 0)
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

    func show(_ title: String?, spoken: String? = nil, image: UIImage? = nil) {
        setTitle(title, for: .normal)
        setImage(image?.withConfiguration(UIImage.SymbolConfiguration(pointSize: 15, weight: .regular)), for: .normal)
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
        backgroundColor = on ? .systemBlue : UIColor.white.withAlphaComponent(isHighlighted ? 0.36 : 0.18)
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        titleLabel?.frame = bounds.insetBy(dx: 2, dy: 0)
        titleLabel?.textAlignment = .center
        lockBar.frame = CGRect(x: bounds.midX - 7, y: bounds.maxY - 5, width: 14, height: 2)
    }
}
