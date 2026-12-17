import SwiftUI
import UIKit

// MARK: - Sticky Modifier State & Hardware HID -> Windows VK Mapping

private enum StickyModifierKind: CaseIterable, Hashable {
    case ctrl
    case alt
    case meta
    case shift

    var bit: UInt8 {
        switch self {
        case .shift: return HardwareKeyMapper.modShift
        case .ctrl: return HardwareKeyMapper.modCtrl
        case .alt: return HardwareKeyMapper.modAlt
        case .meta: return HardwareKeyMapper.modMeta
        }
    }

    var vk: Int16 {
        switch self {
        case .shift: return 0xA0
        case .ctrl: return 0xA2
        case .alt: return 0xA4
        case .meta: return 0x5B
        }
    }
}

private enum StickyModifierState: Equatable {
    case off
    case latched   // 1-shot: auto-unlatches after next key or click
    case locked    // double-tap: stays held until tapped again
}

private struct StickyModifierStates: Equatable {
    var ctrl: StickyModifierState = .off
    var alt: StickyModifierState = .off
    var meta: StickyModifierState = .off
    var shift: StickyModifierState = .off

    subscript(_ kind: StickyModifierKind) -> StickyModifierState {
        get {
            switch kind {
            case .ctrl: return ctrl
            case .alt: return alt
            case .meta: return meta
            case .shift: return shift
            }
        }
        set {
            switch kind {
            case .ctrl: ctrl = newValue
            case .alt: alt = newValue
            case .meta: meta = newValue
            case .shift: shift = newValue
            }
        }
    }

    var activeMask: UInt8 {
        var mask: UInt8 = 0
        if shift != .off { mask |= HardwareKeyMapper.modShift }
        if ctrl != .off { mask |= HardwareKeyMapper.modCtrl }
        if alt != .off { mask |= HardwareKeyMapper.modAlt }
        if meta != .off { mask |= HardwareKeyMapper.modMeta }
        return mask
    }

    mutating func consumeOneShots() -> Bool {
        var changed = false
        if ctrl == .latched { ctrl = .off; changed = true }
        if alt == .latched { alt = .off; changed = true }
        if meta == .latched { meta = .off; changed = true }
        if shift == .latched { shift = .off; changed = true }
        return changed
    }

    mutating func clearAll() {
        ctrl = .off
        alt = .off
        meta = .off
        shift = .off
    }
}

private enum HardwareKeyMapper {
    static let modShift: UInt8 = 0x01
    static let modCtrl: UInt8 = 0x02
    static let modAlt: UInt8 = 0x04
    static let modMeta: UInt8 = 0x08
    static let modExtended: UInt8 = 0x10

    struct MappedKey {
        let vk: Int16
        let extended: Bool
        let modifierBit: UInt8
    }

    static func mapHIDUsage(
        _ usage: UIKeyboardHIDUsage,
        isMacHost: Bool,
        capsLockAsEsc: Bool,
        swapCmdCtrlOnWindows: Bool
    ) -> MappedKey? {
        let swapCmdCtrl = !isMacHost && swapCmdCtrlOnWindows

        switch usage {
        // Letters A-Z
        case .keyboardA: return MappedKey(vk: 0x41, extended: false, modifierBit: 0)
        case .keyboardB: return MappedKey(vk: 0x42, extended: false, modifierBit: 0)
        case .keyboardC: return MappedKey(vk: 0x43, extended: false, modifierBit: 0)
        case .keyboardD: return MappedKey(vk: 0x44, extended: false, modifierBit: 0)
        case .keyboardE: return MappedKey(vk: 0x45, extended: false, modifierBit: 0)
        case .keyboardF: return MappedKey(vk: 0x46, extended: false, modifierBit: 0)
        case .keyboardG: return MappedKey(vk: 0x47, extended: false, modifierBit: 0)
        case .keyboardH: return MappedKey(vk: 0x48, extended: false, modifierBit: 0)
        case .keyboardI: return MappedKey(vk: 0x49, extended: false, modifierBit: 0)
        case .keyboardJ: return MappedKey(vk: 0x4A, extended: false, modifierBit: 0)
        case .keyboardK: return MappedKey(vk: 0x4B, extended: false, modifierBit: 0)
        case .keyboardL: return MappedKey(vk: 0x4C, extended: false, modifierBit: 0)
        case .keyboardM: return MappedKey(vk: 0x4D, extended: false, modifierBit: 0)
        case .keyboardN: return MappedKey(vk: 0x4E, extended: false, modifierBit: 0)
        case .keyboardO: return MappedKey(vk: 0x4F, extended: false, modifierBit: 0)
        case .keyboardP: return MappedKey(vk: 0x50, extended: false, modifierBit: 0)
        case .keyboardQ: return MappedKey(vk: 0x51, extended: false, modifierBit: 0)
        case .keyboardR: return MappedKey(vk: 0x52, extended: false, modifierBit: 0)
        case .keyboardS: return MappedKey(vk: 0x53, extended: false, modifierBit: 0)
        case .keyboardT: return MappedKey(vk: 0x54, extended: false, modifierBit: 0)
        case .keyboardU: return MappedKey(vk: 0x55, extended: false, modifierBit: 0)
        case .keyboardV: return MappedKey(vk: 0x56, extended: false, modifierBit: 0)
        case .keyboardW: return MappedKey(vk: 0x57, extended: false, modifierBit: 0)
        case .keyboardX: return MappedKey(vk: 0x58, extended: false, modifierBit: 0)
        case .keyboardY: return MappedKey(vk: 0x59, extended: false, modifierBit: 0)
        case .keyboardZ: return MappedKey(vk: 0x5A, extended: false, modifierBit: 0)

        // Digits 0-9
        case .keyboard1: return MappedKey(vk: 0x31, extended: false, modifierBit: 0)
        case .keyboard2: return MappedKey(vk: 0x32, extended: false, modifierBit: 0)
        case .keyboard3: return MappedKey(vk: 0x33, extended: false, modifierBit: 0)
        case .keyboard4: return MappedKey(vk: 0x34, extended: false, modifierBit: 0)
        case .keyboard5: return MappedKey(vk: 0x35, extended: false, modifierBit: 0)
        case .keyboard6: return MappedKey(vk: 0x36, extended: false, modifierBit: 0)
        case .keyboard7: return MappedKey(vk: 0x37, extended: false, modifierBit: 0)
        case .keyboard8: return MappedKey(vk: 0x38, extended: false, modifierBit: 0)
        case .keyboard9: return MappedKey(vk: 0x39, extended: false, modifierBit: 0)
        case .keyboard0: return MappedKey(vk: 0x30, extended: false, modifierBit: 0)

        // Core Control & Editing
        case .keyboardReturnOrEnter: return MappedKey(vk: 0x0D, extended: false, modifierBit: 0)
        case .keypadEnter: return MappedKey(vk: 0x0D, extended: true, modifierBit: 0)
        case .keyboardEscape: return MappedKey(vk: 0x1B, extended: false, modifierBit: 0)
        case .keyboardDeleteOrBackspace: return MappedKey(vk: 0x08, extended: false, modifierBit: 0)
        case .keyboardTab: return MappedKey(vk: 0x09, extended: false, modifierBit: 0)
        case .keyboardSpacebar: return MappedKey(vk: 0x20, extended: false, modifierBit: 0)
        case .keyboardCapsLock:
            return MappedKey(vk: capsLockAsEsc ? 0x1B : 0x14, extended: false, modifierBit: 0)

        // Punctuation (US OEM VK layout)
        case .keyboardHyphen: return MappedKey(vk: 0xBD, extended: false, modifierBit: 0)
        case .keyboardEqualSign: return MappedKey(vk: 0xBB, extended: false, modifierBit: 0)
        case .keyboardOpenBracket: return MappedKey(vk: 0xDB, extended: false, modifierBit: 0)
        case .keyboardCloseBracket: return MappedKey(vk: 0xDD, extended: false, modifierBit: 0)
        case .keyboardBackslash, .keyboardNonUSPound:
            return MappedKey(vk: 0xDC, extended: false, modifierBit: 0)
        case .keyboardSemicolon: return MappedKey(vk: 0xBA, extended: false, modifierBit: 0)
        case .keyboardQuote: return MappedKey(vk: 0xDE, extended: false, modifierBit: 0)
        case .keyboardGraveAccentAndTilde, .keyboardNonUSBackslash:
            return MappedKey(vk: 0xC0, extended: false, modifierBit: 0)
        case .keyboardComma: return MappedKey(vk: 0xBC, extended: false, modifierBit: 0)
        case .keyboardPeriod: return MappedKey(vk: 0xBE, extended: false, modifierBit: 0)
        case .keyboardSlash: return MappedKey(vk: 0xBF, extended: false, modifierBit: 0)

        // Function Keys F1-F12
        case .keyboardF1: return MappedKey(vk: 0x70, extended: false, modifierBit: 0)
        case .keyboardF2: return MappedKey(vk: 0x71, extended: false, modifierBit: 0)
        case .keyboardF3: return MappedKey(vk: 0x72, extended: false, modifierBit: 0)
        case .keyboardF4: return MappedKey(vk: 0x73, extended: false, modifierBit: 0)
        case .keyboardF5: return MappedKey(vk: 0x74, extended: false, modifierBit: 0)
        case .keyboardF6: return MappedKey(vk: 0x75, extended: false, modifierBit: 0)
        case .keyboardF7: return MappedKey(vk: 0x76, extended: false, modifierBit: 0)
        case .keyboardF8: return MappedKey(vk: 0x77, extended: false, modifierBit: 0)
        case .keyboardF9: return MappedKey(vk: 0x78, extended: false, modifierBit: 0)
        case .keyboardF10: return MappedKey(vk: 0x79, extended: false, modifierBit: 0)
        case .keyboardF11: return MappedKey(vk: 0x7A, extended: false, modifierBit: 0)
        case .keyboardF12: return MappedKey(vk: 0x7B, extended: false, modifierBit: 0)

        // Extended Navigation Keys (MOD_EXTENDED = 0x10)
        case .keyboardInsert: return MappedKey(vk: 0x2D, extended: true, modifierBit: 0)
        case .keyboardHome: return MappedKey(vk: 0x24, extended: true, modifierBit: 0)
        case .keyboardPageUp: return MappedKey(vk: 0x21, extended: true, modifierBit: 0)
        case .keyboardDeleteForward: return MappedKey(vk: 0x2E, extended: true, modifierBit: 0)
        case .keyboardEnd: return MappedKey(vk: 0x23, extended: true, modifierBit: 0)
        case .keyboardPageDown: return MappedKey(vk: 0x22, extended: true, modifierBit: 0)
        case .keyboardRightArrow: return MappedKey(vk: 0x27, extended: true, modifierBit: 0)
        case .keyboardLeftArrow: return MappedKey(vk: 0x25, extended: true, modifierBit: 0)
        case .keyboardDownArrow: return MappedKey(vk: 0x28, extended: true, modifierBit: 0)
        case .keyboardUpArrow: return MappedKey(vk: 0x26, extended: true, modifierBit: 0)

        // Numpad
        case .keypad0: return MappedKey(vk: 0x60, extended: false, modifierBit: 0)
        case .keypad1: return MappedKey(vk: 0x61, extended: false, modifierBit: 0)
        case .keypad2: return MappedKey(vk: 0x62, extended: false, modifierBit: 0)
        case .keypad3: return MappedKey(vk: 0x63, extended: false, modifierBit: 0)
        case .keypad4: return MappedKey(vk: 0x64, extended: false, modifierBit: 0)
        case .keypad5: return MappedKey(vk: 0x65, extended: false, modifierBit: 0)
        case .keypad6: return MappedKey(vk: 0x66, extended: false, modifierBit: 0)
        case .keypad7: return MappedKey(vk: 0x67, extended: false, modifierBit: 0)
        case .keypad8: return MappedKey(vk: 0x68, extended: false, modifierBit: 0)
        case .keypad9: return MappedKey(vk: 0x69, extended: false, modifierBit: 0)
        case .keypadPeriod: return MappedKey(vk: 0x6E, extended: false, modifierBit: 0)
        case .keypadPlus: return MappedKey(vk: 0x6B, extended: false, modifierBit: 0)
        case .keypadHyphen: return MappedKey(vk: 0x6D, extended: false, modifierBit: 0)
        case .keypadAsterisk: return MappedKey(vk: 0x6A, extended: false, modifierBit: 0)
        case .keypadSlash: return MappedKey(vk: 0x6F, extended: true, modifierBit: 0)

        // Modifiers (with optional Cmd <-> Ctrl swap when targeting Windows hosts)
        case .keyboardLeftShift: return MappedKey(vk: 0xA0, extended: false, modifierBit: modShift)
        case .keyboardRightShift: return MappedKey(vk: 0xA1, extended: false, modifierBit: modShift)
        case .keyboardLeftAlt: return MappedKey(vk: 0xA4, extended: false, modifierBit: modAlt)
        case .keyboardRightAlt: return MappedKey(vk: 0xA5, extended: true, modifierBit: modAlt)
        case .keyboardLeftControl:
            return swapCmdCtrl
                ? MappedKey(vk: 0x5B, extended: false, modifierBit: modMeta)
                : MappedKey(vk: 0xA2, extended: false, modifierBit: modCtrl)
        case .keyboardRightControl:
            return swapCmdCtrl
                ? MappedKey(vk: 0x5C, extended: true, modifierBit: modMeta)
                : MappedKey(vk: 0xA3, extended: true, modifierBit: modCtrl)
        case .keyboardLeftGUI:
            return swapCmdCtrl
                ? MappedKey(vk: 0xA2, extended: false, modifierBit: modCtrl)
                : MappedKey(vk: 0x5B, extended: false, modifierBit: modMeta)
        case .keyboardRightGUI:
            return swapCmdCtrl
                ? MappedKey(vk: 0xA3, extended: true, modifierBit: modCtrl)
                : MappedKey(vk: 0x5C, extended: true, modifierBit: modMeta)

        default:
            return nil
        }
    }

    static func mapModifierFlags(
        _ flags: UIKeyModifierFlags,
        isMacHost: Bool,
        swapCmdCtrlOnWindows: Bool
    ) -> UInt8 {
        let swapCmdCtrl = !isMacHost && swapCmdCtrlOnWindows
        var mask: UInt8 = 0
        if flags.contains(.shift) { mask |= modShift }
        if flags.contains(.alternate) { mask |= modAlt }
        if flags.contains(.control) {
            mask |= swapCmdCtrl ? modMeta : modCtrl
        }
        if flags.contains(.command) {
            mask |= swapCmdCtrl ? modCtrl : modMeta
        }
        return mask
    }

    static func isFunctionKey(_ usage: UIKeyboardHIDUsage) -> Bool {
        switch usage {
        case .keyboardF1, .keyboardF2, .keyboardF3, .keyboardF4,
             .keyboardF5, .keyboardF6, .keyboardF7, .keyboardF8,
             .keyboardF9, .keyboardF10, .keyboardF11, .keyboardF12:
            return true
        default:
            return false
        }
    }

    static func isSpecialNavigationKey(_ usage: UIKeyboardHIDUsage) -> Bool {
        switch usage {
        case .keyboardEscape, .keyboardTab,
             .keyboardLeftArrow, .keyboardRightArrow, .keyboardUpArrow, .keyboardDownArrow,
             .keyboardDeleteForward, .keyboardHome, .keyboardEnd,
             .keyboardPageUp, .keyboardPageDown, .keyboardInsert:
            return true
        default:
            return false
        }
    }

    static func isNonShiftModifierKey(_ usage: UIKeyboardHIDUsage) -> Bool {
        switch usage {
        case .keyboardLeftControl, .keyboardRightControl,
             .keyboardLeftAlt, .keyboardRightAlt,
             .keyboardLeftGUI, .keyboardRightGUI:
            return true
        default:
            return false
        }
    }

    static func modifierDownEvents(for mask: UInt8, initialMask: UInt8 = 0) -> [DecodedInputEvent] {
        let ordered: [(bit: UInt8, vk: Int16)] = [
            (modCtrl, 0xA2),
            (modAlt, 0xA4),
            (modMeta, 0x5B),
            (modShift, 0xA0),
        ]
        var events: [DecodedInputEvent] = []
        var running = initialMask
        for item in ordered where (mask & item.bit) != 0 {
            running |= item.bit
            events.append(.keyboard(vk: item.vk, down: true, modifiers: running))
        }
        return events
    }

    static func modifierUpEvents(for mask: UInt8, finalMask: UInt8 = 0) -> [DecodedInputEvent] {
        let ordered: [(bit: UInt8, vk: Int16)] = [
            (modShift, 0xA0),
            (modMeta, 0x5B),
            (modAlt, 0xA4),
            (modCtrl, 0xA2),
        ]
        var events: [DecodedInputEvent] = []
        var running = finalMask | mask
        for item in ordered where (mask & item.bit) != 0 {
            running &= ~item.bit
            events.append(.keyboard(vk: item.vk, down: false, modifiers: running))
        }
        return events
    }

    static func wrapKeyPress(vk: Int16, extended: Bool, modifiers: UInt8) -> [DecodedInputEvent] {
        let modBits = modifiers & 0x0F
        let keyMods = modBits | (extended ? modExtended : 0)
        var events: [DecodedInputEvent] = []
        events.reserveCapacity(10)
        events.append(contentsOf: modifierDownEvents(for: modBits))
        events.append(.keyboard(vk: vk, down: true, modifiers: keyMods))
        events.append(.keyboard(vk: vk, down: false, modifiers: keyMods))
        events.append(contentsOf: modifierUpEvents(for: modBits))
        return events
    }

    static func mapAsciiScalar(_ s: UnicodeScalar) -> (vk: Int16, modifiers: UInt8)? {
        switch s.value {
        case 10, 13: return (0x0D, 0)
        case 9: return (0x09, 0)
        case 32: return (0x20, 0)
        case 65...90: return (Int16(s.value), modShift)
        case 97...122: return (Int16(s.value - 32), 0)
        case 48...57: return (Int16(s.value), 0)
        // Shifted number row !@#$%^&*()
        case 33: return (0x31, modShift)
        case 64: return (0x32, modShift)
        case 35: return (0x33, modShift)
        case 36: return (0x34, modShift)
        case 37: return (0x35, modShift)
        case 94: return (0x36, modShift)
        case 38: return (0x37, modShift)
        case 42: return (0x38, modShift)
        case 40: return (0x39, modShift)
        case 41: return (0x30, modShift)
        // OEM punctuation
        case 96: return (0xC0, 0)
        case 126: return (0xC0, modShift)
        case 45: return (0xBD, 0)
        case 95: return (0xBD, modShift)
        case 61: return (0xBB, 0)
        case 43: return (0xBB, modShift)
        case 91: return (0xDB, 0)
        case 123: return (0xDB, modShift)
        case 93: return (0xDD, 0)
        case 125: return (0xDD, modShift)
        case 92: return (0xDC, 0)
        case 124: return (0xDC, modShift)
        case 59: return (0xBA, 0)
        case 58: return (0xBA, modShift)
        case 39: return (0xDE, 0)
        case 34: return (0xDE, modShift)
        case 44: return (0xBC, 0)
        case 60: return (0xBC, modShift)
        case 46: return (0xBE, 0)
        case 62: return (0xBE, modShift)
        case 47: return (0xBF, 0)
        case 63: return (0xBF, modShift)
        default: return nil
        }
    }
}

// MARK: - Native UIInputView Accessory Strip (Docked Flush on Top of System Keyboard)

private final class RemoteAccessoryToolbarView: UIInputView {
    var onTapSpecialKey: ((_ vk: Int16, _ extended: Bool) -> Void)?
    var onStickyStatesChanged: ((StickyModifierStates) -> Void)?
    var onDismissKeyboard: (() -> Void)?

    private var isMacHost: Bool
    private var stickyStates = StickyModifierStates()
    private var lastModifierTapTime: [StickyModifierKind: TimeInterval] = [:]
    private var fnExpanded: Bool = false

    private let scrollView = UIScrollView()
    private let stackView = UIStackView()
    private let fnStackView = UIStackView()
    private let dismissButton = UIButton(type: .system)

    private var modifierButtons: [StickyModifierKind: UIButton] = [:]
    private var modifierLockBars: [StickyModifierKind: UIView] = [:]
    private var fnToggleButton: UIButton?

    private let lightHaptic = UIImpactFeedbackGenerator(style: .light)
    private let mediumHaptic = UIImpactFeedbackGenerator(style: .medium)

    init(isMacHost: Bool) {
        self.isMacHost = isMacHost
        super.init(frame: CGRect(x: 0, y: 0, width: 320, height: 42), inputViewStyle: .keyboard)
        allowsSelfSizing = true
        autoresizingMask = [.flexibleWidth]
        buildUI()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override var intrinsicContentSize: CGSize {
        CGSize(width: UIView.noIntrinsicMetric, height: 42)
    }

    func updateIsMacHost(_ isMac: Bool) {
        guard isMacHost != isMac else { return }
        isMacHost = isMac
        if var cfg = modifierButtons[.meta]?.configuration {
            cfg.title = isMac ? "⌘" : "Win"
            modifierButtons[.meta]?.configuration = cfg
        }
    }

    func syncStickyStates(_ states: StickyModifierStates) {
        guard stickyStates != states else { return }
        stickyStates = states
        refreshModifierVisuals()
    }

    private func buildUI() {
        let topHairline = UIView()
        topHairline.backgroundColor = UIColor.white.withAlphaComponent(0.12)
        topHairline.translatesAutoresizingMaskIntoConstraints = false
        addSubview(topHairline)

        scrollView.showsHorizontalScrollIndicator = false
        scrollView.showsVerticalScrollIndicator = false
        scrollView.alwaysBounceHorizontal = true
        scrollView.delaysContentTouches = false
        scrollView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(scrollView)

        stackView.axis = .horizontal
        stackView.alignment = .center
        stackView.spacing = 5
        stackView.translatesAutoresizingMaskIntoConstraints = false
        scrollView.addSubview(stackView)

        let divider = UIView()
        divider.backgroundColor = UIColor.white.withAlphaComponent(0.16)
        divider.translatesAutoresizingMaskIntoConstraints = false
        addSubview(divider)

        let dismissImage = UIImage(
            systemName: "keyboard.chevron.compact.down",
            withConfiguration: UIImage.SymbolConfiguration(pointSize: 15, weight: .medium)
        )
        dismissButton.setImage(dismissImage, for: .normal)
        dismissButton.tintColor = .white
        dismissButton.backgroundColor = UIColor.white.withAlphaComponent(0.14)
        dismissButton.layer.cornerRadius = 7
        dismissButton.layer.cornerCurve = .continuous
        dismissButton.translatesAutoresizingMaskIntoConstraints = false
        dismissButton.addTarget(self, action: #selector(handleDismissTap), for: .touchUpInside)
        addSubview(dismissButton)

        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 42),

            topHairline.topAnchor.constraint(equalTo: topAnchor),
            topHairline.leadingAnchor.constraint(equalTo: leadingAnchor),
            topHairline.trailingAnchor.constraint(equalTo: trailingAnchor),
            topHairline.heightAnchor.constraint(equalToConstant: 0.5),

            dismissButton.trailingAnchor.constraint(equalTo: safeAreaLayoutGuide.trailingAnchor, constant: -6),
            dismissButton.centerYAnchor.constraint(equalTo: centerYAnchor),
            dismissButton.widthAnchor.constraint(equalToConstant: 38),
            dismissButton.heightAnchor.constraint(equalToConstant: 30),

            divider.trailingAnchor.constraint(equalTo: dismissButton.leadingAnchor, constant: -6),
            divider.centerYAnchor.constraint(equalTo: centerYAnchor),
            divider.widthAnchor.constraint(equalToConstant: 0.5),
            divider.heightAnchor.constraint(equalToConstant: 20),

            scrollView.leadingAnchor.constraint(equalTo: safeAreaLayoutGuide.leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: divider.leadingAnchor, constant: -4),
            scrollView.topAnchor.constraint(equalTo: topAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomAnchor),

            stackView.leadingAnchor.constraint(equalTo: scrollView.contentLayoutGuide.leadingAnchor, constant: 6),
            stackView.trailingAnchor.constraint(equalTo: scrollView.contentLayoutGuide.trailingAnchor, constant: -6),
            stackView.centerYAnchor.constraint(equalTo: scrollView.frameLayoutGuide.centerYAnchor),
        ])

        // Primary PC keys: Esc, Tab
        stackView.addArrangedSubview(makeActionButton(title: "Esc", vk: 0x1B, extended: false))
        stackView.addArrangedSubview(makeActionButton(title: "Tab", vk: 0x09, extended: false))

        // Sticky modifiers: Ctrl, Alt, Win/⌘, Shift
        stackView.addArrangedSubview(makeStickyButton(kind: .ctrl, title: "Ctrl"))
        stackView.addArrangedSubview(makeStickyButton(kind: .alt, title: "Alt"))
        stackView.addArrangedSubview(makeStickyButton(kind: .meta, title: isMacHost ? "⌘" : "Win"))
        stackView.addArrangedSubview(makeStickyButton(kind: .shift, title: "Shift"))

        // Arrows & Del
        stackView.addArrangedSubview(makeActionButton(title: "←", vk: 0x25, extended: true, minWidth: 30))
        stackView.addArrangedSubview(makeActionButton(title: "↑", vk: 0x26, extended: true, minWidth: 30))
        stackView.addArrangedSubview(makeActionButton(title: "↓", vk: 0x28, extended: true, minWidth: 30))
        stackView.addArrangedSubview(makeActionButton(title: "→", vk: 0x27, extended: true, minWidth: 30))
        stackView.addArrangedSubview(makeActionButton(title: "Del", vk: 0x2E, extended: true))

        // Expandable inline Fn toggle + F1..F12
        let fnBtn = makePillButton(title: "Fn", minWidth: 34)
        fnBtn.addTarget(self, action: #selector(handleFnToggle), for: .touchUpInside)
        fnToggleButton = fnBtn
        stackView.addArrangedSubview(fnBtn)

        fnStackView.axis = .horizontal
        fnStackView.alignment = .center
        fnStackView.spacing = 4
        fnStackView.isHidden = true
        for index in 1...12 {
            let vk = Int16(0x6F + index) // 0x70 = F1 ... 0x7B = F12
            fnStackView.addArrangedSubview(makeActionButton(title: "F\(index)", vk: vk, extended: false, minWidth: 32))
        }
        stackView.addArrangedSubview(fnStackView)

        refreshModifierVisuals()
    }

    private func makePillButton(title: String, minWidth: CGFloat = 36) -> UIButton {
        var config = UIButton.Configuration.plain()
        config.title = title
        config.baseForegroundColor = .white
        config.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: 8, bottom: 0, trailing: 8)
        config.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { incoming in
            var outgoing = incoming
            outgoing.font = UIFont.monospacedSystemFont(ofSize: 12.5, weight: .medium)
            return outgoing
        }
        let btn = UIButton(configuration: config)
        btn.backgroundColor = UIColor.white.withAlphaComponent(0.14)
        btn.layer.cornerRadius = 7
        btn.layer.cornerCurve = .continuous
        btn.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            btn.heightAnchor.constraint(equalToConstant: 30),
            btn.widthAnchor.constraint(greaterThanOrEqualToConstant: minWidth),
        ])
        return btn
    }

    private func makeActionButton(title: String, vk: Int16, extended: Bool, minWidth: CGFloat = 34) -> UIButton {
        let btn = makePillButton(title: title, minWidth: minWidth)
        btn.addAction(
            UIAction { [weak self] _ in
                self?.lightHaptic.impactOccurred()
                self?.onTapSpecialKey?(vk, extended)
            },
            for: .touchUpInside
        )
        return btn
    }

    private func makeStickyButton(kind: StickyModifierKind, title: String) -> UIButton {
        let btn = makePillButton(title: title, minWidth: 38)
        let lockBar = UIView()
        lockBar.backgroundColor = .white
        lockBar.layer.cornerRadius = 1
        lockBar.isHidden = true
        lockBar.isUserInteractionEnabled = false
        lockBar.translatesAutoresizingMaskIntoConstraints = false
        btn.addSubview(lockBar)
        NSLayoutConstraint.activate([
            lockBar.centerXAnchor.constraint(equalTo: btn.centerXAnchor),
            lockBar.bottomAnchor.constraint(equalTo: btn.bottomAnchor, constant: -3),
            lockBar.widthAnchor.constraint(equalToConstant: 14),
            lockBar.heightAnchor.constraint(equalToConstant: 2),
        ])

        btn.addAction(
            UIAction { [weak self] _ in
                self?.handleStickyTap(kind)
            },
            for: .touchUpInside
        )
        modifierButtons[kind] = btn
        modifierLockBars[kind] = lockBar
        return btn
    }

    private func handleStickyTap(_ kind: StickyModifierKind) {
        let now = ProcessInfo.processInfo.systemUptime
        let last = lastModifierTapTime[kind] ?? 0
        lastModifierTapTime[kind] = now

        switch stickyStates[kind] {
        case .off:
            stickyStates[kind] = .latched
            lightHaptic.impactOccurred()
        case .latched:
            if now - last < 0.38 {
                stickyStates[kind] = .locked
                mediumHaptic.impactOccurred()
            } else {
                stickyStates[kind] = .off
                lightHaptic.impactOccurred()
            }
        case .locked:
            stickyStates[kind] = .off
            lightHaptic.impactOccurred()
        }

        refreshModifierVisuals()
        onStickyStatesChanged?(stickyStates)
    }

    private func refreshModifierVisuals() {
        for kind in StickyModifierKind.allCases {
            guard let btn = modifierButtons[kind], let lockBar = modifierLockBars[kind] else { continue }
            switch stickyStates[kind] {
            case .off:
                btn.backgroundColor = UIColor.white.withAlphaComponent(0.14)
                btn.layer.borderWidth = 0
                btn.layer.borderColor = nil
                lockBar.isHidden = true
            case .latched:
                btn.backgroundColor = UIColor.systemBlue.withAlphaComponent(0.90)
                btn.layer.borderWidth = 0
                btn.layer.borderColor = nil
                lockBar.isHidden = true
            case .locked:
                btn.backgroundColor = UIColor.systemIndigo.withAlphaComponent(0.95)
                btn.layer.borderWidth = 1.25
                btn.layer.borderColor = UIColor.white.withAlphaComponent(0.85).cgColor
                lockBar.isHidden = false
            }
        }
    }

    @objc private func handleFnToggle() {
        lightHaptic.impactOccurred()
        fnExpanded.toggle()
        fnToggleButton?.backgroundColor = fnExpanded
            ? UIColor.systemBlue.withAlphaComponent(0.88)
            : UIColor.white.withAlphaComponent(0.14)
        UIView.animate(withDuration: 0.2) {
            self.fnStackView.isHidden = !self.fnExpanded
            self.stackView.layoutIfNeeded()
        } completion: { _ in
            if self.fnExpanded {
                let targetX = max(0, self.scrollView.contentSize.width - self.scrollView.bounds.width)
                let scrollX = min(targetX, max(0, (self.fnToggleButton?.frame.minX ?? 0) - 16))
                self.scrollView.setContentOffset(CGPoint(x: scrollX, y: 0), animated: true)
            }
        }
    }

    @objc private func handleDismissTap() {
        lightHaptic.impactOccurred()
        onDismissKeyboard?()
    }
}

// MARK: - Lightweight Hardware Key Catcher (First Responder with ZERO Software Keyboard Popup)

private final class HardwareKeyCatcherView: UIView {
    var isMacHost: Bool = false
    var capsLockAsEsc: Bool = true
    var swapCmdCtrlOnWindows: Bool = true
    var onRawEvents: (([DecodedInputEvent]) -> Void)?

    private var activeHardwareKeys: [UIKeyboardHIDUsage: HardwareKeyMapper.MappedKey] = [:]
    private var activeModifierMask: UInt8 = 0

    override var canBecomeFirstResponder: Bool { true }

    override func resignFirstResponder() -> Bool {
        releaseAllHeldKeys()
        return super.resignFirstResponder()
    }

    func releaseAllHeldKeys() {
        guard !activeHardwareKeys.isEmpty else { return }
        var events: [DecodedInputEvent] = []
        let nonMods = activeHardwareKeys.values.filter { $0.modifierBit == 0 }
        let mods = activeHardwareKeys.values.filter { $0.modifierBit != 0 }
        for key in nonMods {
            let ext: UInt8 = key.extended ? HardwareKeyMapper.modExtended : 0
            events.append(.keyboard(vk: key.vk, down: false, modifiers: activeModifierMask | ext))
        }
        for mod in mods {
            activeModifierMask &= ~mod.modifierBit
            let ext: UInt8 = mod.extended ? HardwareKeyMapper.modExtended : 0
            events.append(.keyboard(vk: mod.vk, down: false, modifiers: activeModifierMask | ext))
        }
        activeHardwareKeys.removeAll()
        activeModifierMask = 0
        if !events.isEmpty {
            onRawEvents?(events)
        }
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        var unhandled = Set<UIPress>()
        var events: [DecodedInputEvent] = []

        for press in presses {
            guard let key = press.key,
                  let mapped = HardwareKeyMapper.mapHIDUsage(
                      key.keyCode,
                      isMacHost: isMacHost,
                      capsLockAsEsc: capsLockAsEsc,
                      swapCmdCtrlOnWindows: swapCmdCtrlOnWindows
                  )
            else {
                unhandled.insert(press)
                continue
            }

            // Caps Lock -> Esc on iPadOS Magic Keyboard: emit atomic pulse so Esc never sticks
            if key.keyCode == .keyboardCapsLock && capsLockAsEsc {
                events.append(.keyboard(vk: 0x1B, down: true, modifiers: activeModifierMask))
                events.append(.keyboard(vk: 0x1B, down: false, modifiers: activeModifierMask))
                continue
            }

            if mapped.modifierBit != 0 {
                activeModifierMask |= mapped.modifierBit
            }
            activeHardwareKeys[key.keyCode] = mapped
            let flagMask = HardwareKeyMapper.mapModifierFlags(
                key.modifierFlags,
                isMacHost: isMacHost,
                swapCmdCtrlOnWindows: swapCmdCtrlOnWindows
            )
            let effectiveMods = (activeModifierMask | flagMask) | (mapped.extended ? HardwareKeyMapper.modExtended : 0)
            events.append(.keyboard(vk: mapped.vk, down: true, modifiers: effectiveMods))
        }

        if !events.isEmpty {
            onRawEvents?(events)
        }
        if !unhandled.isEmpty {
            super.pressesBegan(unhandled, with: event)
        }
    }

    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        handlePressRelease(presses, with: event, cancelled: false)
    }

    override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        handlePressRelease(presses, with: event, cancelled: true)
    }

    private func handlePressRelease(_ presses: Set<UIPress>, with event: UIPressesEvent?, cancelled: Bool) {
        var unhandled = Set<UIPress>()
        var events: [DecodedInputEvent] = []

        for press in presses {
            guard let key = press.key else {
                unhandled.insert(press)
                continue
            }
            if key.keyCode == .keyboardCapsLock && capsLockAsEsc {
                continue
            }
            guard let mapped = activeHardwareKeys.removeValue(forKey: key.keyCode) else {
                unhandled.insert(press)
                continue
            }
            if mapped.modifierBit != 0 {
                // Only clear bit if no other left/right sibling of that modifier remains held
                let stillHeld = activeHardwareKeys.values.contains { $0.modifierBit == mapped.modifierBit }
                if !stillHeld {
                    activeModifierMask &= ~mapped.modifierBit
                }
            }
            let effectiveMods = activeModifierMask | (mapped.extended ? HardwareKeyMapper.modExtended : 0)
            events.append(.keyboard(vk: mapped.vk, down: false, modifiers: effectiveMods))
        }

        if !events.isEmpty {
            onRawEvents?(events)
        }
        if !unhandled.isEmpty {
            if cancelled {
                super.pressesCancelled(unhandled, with: event)
            } else {
                super.pressesEnded(unhandled, with: event)
            }
        }
    }
}

// MARK: - Multiline native IME with hardware interception

private final class RemoteNativeTextView: UITextView, UITextViewDelegate {
    var isMacHost = false
    var capsLockAsEsc = true
    var swapCmdCtrlOnWindows = true

    var onCommittedText: ((String) -> Void)?
    var onSoftBackspace: (() -> Void)?
    var onHardwareEvents: (([DecodedInputEvent]) -> Void)?
    var onDidResign: (() -> Void)?
    var onDraftChanged: ((Bool) -> Void)?
    var onDraftTooLong: (() -> Void)?

    private static let sentinel = "\u{200B}"
    private var interceptedKeys: [UIKeyboardHIDUsage: HardwareKeyMapper.MappedKey] = [:]
    private var interceptedModifierMask: UInt8 = 0
    private var syntheticModifiersForKey: [UIKeyboardHIDUsage: UInt8] = [:]

    override init(frame: CGRect, textContainer: NSTextContainer?) {
        super.init(frame: frame, textContainer: textContainer)
        delegate = self
        autocorrectionType = .no
        autocapitalizationType = .none
        spellCheckingType = .no
        smartQuotesType = .no
        smartDashesType = .no
        smartInsertDeleteType = .no
        keyboardAppearance = .dark
        returnKeyType = .default
        font = .preferredFont(forTextStyle: .body)
        textColor = .white
        backgroundColor = .secondarySystemBackground.withAlphaComponent(0.32)
        layer.cornerRadius = 10
        accessibilityLabel = mobileActionLabel("远端输入", "Remote input")
        resetSentinel()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    private var draft: String {
        let current = text ?? ""
        return current.hasPrefix(Self.sentinel) ? String(current.dropFirst()) : current
    }

    func resetSentinel() {
        text = Self.sentinel
        selectedRange = NSRange(location: 1, length: 0)
        onDraftChanged?(false)
    }

    func sendDraft() {
        guard markedTextRange == nil, !draft.isEmpty else { return }
        let message = draft
        guard message.utf8.count <= 4096 else {
            onDraftTooLong?()
            return
        }
        resetSentinel()
        onCommittedText?(message)
    }

    override func resignFirstResponder() -> Bool {
        releaseInterceptedKeys()
        let resigned = super.resignFirstResponder()
        if resigned { onDidResign?() }
        return resigned
    }

    override func deleteBackward() {
        if markedTextRange != nil || !draft.isEmpty {
            super.deleteBackward()
        } else {
            onSoftBackspace?()
            resetSentinel()
        }
    }

    func textViewDidChange(_ textView: UITextView) {
        guard markedTextRange == nil else { return }
        let current = text ?? ""
        if !current.hasPrefix(Self.sentinel) {
            let selection = selectedRange
            text = Self.sentinel + current
            selectedRange = NSRange(location: selection.location + 1, length: selection.length)
        }
        onDraftChanged?(!draft.isEmpty)
    }

    func releaseInterceptedKeys() {
        guard !interceptedKeys.isEmpty else { return }
        var events: [DecodedInputEvent] = []
        let nonMods = interceptedKeys.values.filter { $0.modifierBit == 0 }
        let mods = interceptedKeys.values.filter { $0.modifierBit != 0 }
        for key in nonMods {
            let ext: UInt8 = key.extended ? HardwareKeyMapper.modExtended : 0
            events.append(.keyboard(vk: key.vk, down: false, modifiers: interceptedModifierMask | ext))
        }
        var remainingSynth: UInt8 = 0
        for synth in syntheticModifiersForKey.values {
            remainingSynth |= synth
        }
        if remainingSynth != 0 {
            events.append(contentsOf: HardwareKeyMapper.modifierUpEvents(for: remainingSynth, finalMask: interceptedModifierMask))
        }
        for mod in mods {
            interceptedModifierMask &= ~mod.modifierBit
            let ext: UInt8 = mod.extended ? HardwareKeyMapper.modExtended : 0
            events.append(.keyboard(vk: mod.vk, down: false, modifiers: interceptedModifierMask | ext))
        }
        interceptedKeys.removeAll()
        syntheticModifiersForKey.removeAll()
        interceptedModifierMask = 0
        if !events.isEmpty {
            onHardwareEvents?(events)
        }
    }

    private func shouldInterceptHardwareKey(_ key: UIKey, isComposing: Bool) -> Bool {
        let usage = key.keyCode
        // Always intercept F1-F12
        if HardwareKeyMapper.isFunctionKey(usage) {
            return true
        }
        // CapsLock -> Esc when not composing
        if usage == .keyboardCapsLock && capsLockAsEsc && !isComposing {
            return true
        }
        // Special PC keys (Esc, Tab, Arrows, Del, Home/End/PgUp/PgDn/Insert) when not composing
        if !isComposing && HardwareKeyMapper.isSpecialNavigationKey(usage) {
            return true
        }
        // Ctrl / Alt / Cmd standalone modifiers when not composing
        if !isComposing && HardwareKeyMapper.isNonShiftModifierKey(usage) {
            return true
        }
        // Any shortcut combo involving Ctrl, Alt, or Cmd (e.g. Cmd+C/V/W, Ctrl+C, Alt+Tab)
        let hasCommandModifier = key.modifierFlags.contains(.control)
            || key.modifierFlags.contains(.alternate)
            || key.modifierFlags.contains(.command)
        if hasCommandModifier && !isComposing {
            return true
        }
        return false
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let isComposing = (markedTextRange != nil)
        var unhandled = Set<UIPress>()
        var events: [DecodedInputEvent] = []

        for press in presses {
            guard let key = press.key,
                  shouldInterceptHardwareKey(key, isComposing: isComposing),
                  let mapped = HardwareKeyMapper.mapHIDUsage(
                      key.keyCode,
                      isMacHost: isMacHost,
                      capsLockAsEsc: capsLockAsEsc,
                      swapCmdCtrlOnWindows: swapCmdCtrlOnWindows
                  )
            else {
                unhandled.insert(press)
                continue
            }

            if key.keyCode == .keyboardCapsLock && capsLockAsEsc {
                events.append(.keyboard(vk: 0x1B, down: true, modifiers: interceptedModifierMask))
                events.append(.keyboard(vk: 0x1B, down: false, modifiers: interceptedModifierMask))
                continue
            }

            if mapped.modifierBit != 0 {
                interceptedModifierMask |= mapped.modifierBit
                interceptedKeys[key.keyCode] = mapped
                let ext: UInt8 = mapped.extended ? HardwareKeyMapper.modExtended : 0
                events.append(.keyboard(vk: mapped.vk, down: true, modifiers: interceptedModifierMask | ext))
            } else {
                let flagsMask = HardwareKeyMapper.mapModifierFlags(
                    key.modifierFlags,
                    isMacHost: isMacHost,
                    swapCmdCtrlOnWindows: swapCmdCtrlOnWindows
                )
                let missingMods = (flagsMask & 0x0F) & ~interceptedModifierMask
                if missingMods != 0 {
                    syntheticModifiersForKey[key.keyCode] = missingMods
                    events.append(contentsOf: HardwareKeyMapper.modifierDownEvents(for: missingMods, initialMask: interceptedModifierMask))
                }
                interceptedKeys[key.keyCode] = mapped
                let fullMods = (interceptedModifierMask | flagsMask) | (mapped.extended ? HardwareKeyMapper.modExtended : 0)
                events.append(.keyboard(vk: mapped.vk, down: true, modifiers: fullMods))
            }
        }

        if !events.isEmpty {
            onHardwareEvents?(events)
        }
        if !unhandled.isEmpty {
            super.pressesBegan(unhandled, with: event)
        }
    }

    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        handleInterceptedRelease(presses, with: event, cancelled: false)
    }

    override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        handleInterceptedRelease(presses, with: event, cancelled: true)
    }

    private func handleInterceptedRelease(_ presses: Set<UIPress>, with event: UIPressesEvent?, cancelled: Bool) {
        var unhandled = Set<UIPress>()
        var events: [DecodedInputEvent] = []

        for press in presses {
            guard let key = press.key else {
                unhandled.insert(press)
                continue
            }
            if key.keyCode == .keyboardCapsLock && capsLockAsEsc {
                continue
            }
            guard let mapped = interceptedKeys.removeValue(forKey: key.keyCode) else {
                unhandled.insert(press)
                continue
            }

            if mapped.modifierBit != 0 {
                let stillHeld = interceptedKeys.values.contains { $0.modifierBit == mapped.modifierBit }
                if !stillHeld {
                    interceptedModifierMask &= ~mapped.modifierBit
                }
                let ext: UInt8 = mapped.extended ? HardwareKeyMapper.modExtended : 0
                events.append(.keyboard(vk: mapped.vk, down: false, modifiers: interceptedModifierMask | ext))
            } else {
                let synthMods = syntheticModifiersForKey.removeValue(forKey: key.keyCode) ?? 0
                let ext: UInt8 = mapped.extended ? HardwareKeyMapper.modExtended : 0
                let mods = interceptedModifierMask | synthMods | ext
                events.append(.keyboard(vk: mapped.vk, down: false, modifiers: mods))
                if synthMods != 0 {
                    events.append(contentsOf: HardwareKeyMapper.modifierUpEvents(for: synthMods, finalMask: interceptedModifierMask))
                }
            }
        }

        if !events.isEmpty {
            onHardwareEvents?(events)
        }
        if !unhandled.isEmpty {
            if cancelled {
                super.pressesCancelled(unhandled, with: event)
            } else {
                super.pressesEnded(unhandled, with: event)
            }
        }
    }
}

// MARK: - Unified SwiftUI Bridge for Native IME + Accessory Strip + Hardware Catcher

private final class RemoteKeyboardHostView: UIView {
    let hardwareCatcher = HardwareKeyCatcherView(frame: .zero)
    let textField = RemoteNativeTextView(frame: .zero, textContainer: nil)
    private let sendButton = UIButton(type: .system)
    let accessoryBar: RemoteAccessoryToolbarView

    var wantsSystemKeyboard: Bool = false
    var allowHardwareFocus: Bool = true

    init(isMacHost: Bool) {
        self.accessoryBar = RemoteAccessoryToolbarView(isMacHost: isMacHost)
        super.init(frame: CGRect(x: 0, y: 0, width: 1, height: 1))
        backgroundColor = .clear
        hardwareCatcher.frame = CGRect(x: 0, y: 0, width: 1, height: 1)
        addSubview(hardwareCatcher)

        textField.inputAccessoryView = accessoryBar
        textField.onDraftChanged = { [weak self] available in self?.sendButton.isEnabled = available }
        addSubview(textField)
        sendButton.configuration = .filled()
        sendButton.setImage(UIImage(systemName: "arrow.up"), for: .normal)
        sendButton.accessibilityLabel = mobileActionLabel("发送到电脑", "Send to computer")
        sendButton.isEnabled = false
        sendButton.addTarget(self, action: #selector(sendDraft), for: .touchUpInside)
        addSubview(sendButton)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil {
            DispatchQueue.main.async { [weak self] in
                self?.syncResponderState()
            }
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let editorWidth = max(0, bounds.width - 74)
        textField.frame = CGRect(x: 12, y: 4, width: editorWidth, height: max(0, bounds.height - 8))
        sendButton.frame = CGRect(x: editorWidth + 20, y: max(4, (bounds.height - 44) / 2), width: 44, height: 44)
    }

    @objc private func sendDraft() { textField.sendDraft() }

    func syncResponderState() {
        guard window != nil else { return }
        if wantsSystemKeyboard {
            hardwareCatcher.releaseAllHeldKeys()
            if !textField.isFirstResponder {
                _ = textField.becomeFirstResponder()
            }
        } else {
            if textField.isFirstResponder {
                _ = textField.resignFirstResponder()
            }
            if allowHardwareFocus {
                if !hardwareCatcher.isFirstResponder {
                    _ = hardwareCatcher.becomeFirstResponder()
                }
            } else if hardwareCatcher.isFirstResponder {
                _ = hardwareCatcher.resignFirstResponder()
            }
        }
    }
}

private struct RemoteNativeKeyboardBridge: UIViewRepresentable {
    @Binding var isSystemKeyboardActive: Bool
    @Binding var stickyModifiers: StickyModifierStates
    var isMacHost: Bool
    var capsLockAsEsc: Bool
    var swapCmdCtrlOnWindows: Bool
    var allowHardwareFocus: Bool
    var focusTriggerToken: Int
    var onViewCreated: (RemoteKeyboardHostView) -> Void

    var onCommittedText: (String) -> Void
    var onDraftTooLong: () -> Void
    var onSoftKey: (_ vk: Int16, _ extended: Bool) -> Void
    var onHardwareEvents: ([DecodedInputEvent]) -> Void

    func makeUIView(context: Context) -> RemoteKeyboardHostView {
        let host = RemoteKeyboardHostView(isMacHost: isMacHost)
        wireCallbacks(host)
        onViewCreated(host)
        return host
    }

    func updateUIView(_ uiView: RemoteKeyboardHostView, context: Context) {
        wireCallbacks(uiView)
        uiView.wantsSystemKeyboard = isSystemKeyboardActive
        uiView.textField.isHidden = !isSystemKeyboardActive
        uiView.isUserInteractionEnabled = isSystemKeyboardActive
        uiView.allowHardwareFocus = allowHardwareFocus

        uiView.hardwareCatcher.isMacHost = isMacHost
        uiView.hardwareCatcher.capsLockAsEsc = capsLockAsEsc
        uiView.hardwareCatcher.swapCmdCtrlOnWindows = swapCmdCtrlOnWindows

        uiView.textField.isMacHost = isMacHost
        uiView.textField.capsLockAsEsc = capsLockAsEsc
        uiView.textField.swapCmdCtrlOnWindows = swapCmdCtrlOnWindows

        uiView.accessoryBar.updateIsMacHost(isMacHost)
        uiView.accessoryBar.syncStickyStates(stickyModifiers)

        let _ = focusTriggerToken
        DispatchQueue.main.async {
            uiView.syncResponderState()
        }
    }

    private func wireCallbacks(_ host: RemoteKeyboardHostView) {
        host.hardwareCatcher.onRawEvents = onHardwareEvents
        host.textField.onHardwareEvents = onHardwareEvents
        host.textField.onCommittedText = onCommittedText
        host.textField.onDraftTooLong = onDraftTooLong
        host.textField.onSoftBackspace = {
            onSoftKey(0x08, false)
        }
        host.textField.onDidResign = { [weak host] in
            DispatchQueue.main.async {
                guard let host, host.window != nil else { return }
                if isSystemKeyboardActive {
                    isSystemKeyboardActive = false
                }
                host.wantsSystemKeyboard = false
                host.syncResponderState()
            }
        }
        host.accessoryBar.onTapSpecialKey = { vk, extended in
            onSoftKey(vk, extended)
        }
        host.accessoryBar.onStickyStatesChanged = { next in
            stickyModifiers = next
        }
        host.accessoryBar.onDismissKeyboard = {
            DispatchQueue.main.async {
                isSystemKeyboardActive = false
            }
        }
    }
}

// MARK: - Stream window keyboard and input lifecycle

private struct DockedKeyboardInsetReader: UIViewRepresentable {
    var onInsetChanged: (CGFloat) -> Void

    func makeUIView(context: Context) -> KeyboardInsetView {
        KeyboardInsetView(frame: .zero)
    }

    func updateUIView(_ uiView: KeyboardInsetView, context: Context) {
        uiView.onInsetChanged = onInsetChanged
    }

    final class KeyboardInsetView: UIView {
        var onInsetChanged: ((CGFloat) -> Void)?
        private var lastInset: CGFloat = -1

        override init(frame: CGRect) {
            super.init(frame: frame)
            isUserInteractionEnabled = false
            keyboardLayoutGuide.followsUndockedKeyboard = false
            let available = LayoutObserver()
            available.translatesAutoresizingMaskIntoConstraints = false
            available.onLayout = { [weak self] in self?.publishInset() }
            addSubview(available)
            NSLayoutConstraint.activate([
                available.topAnchor.constraint(equalTo: safeAreaLayoutGuide.topAnchor),
                available.bottomAnchor.constraint(equalTo: keyboardLayoutGuide.topAnchor),
                available.leadingAnchor.constraint(equalTo: leadingAnchor),
                available.trailingAnchor.constraint(equalTo: trailingAnchor),
            ])
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

        override func layoutSubviews() {
            super.layoutSubviews()
            publishInset()
        }

        private func publishInset() {
            guard window != nil else { return }
            let safeFrame = safeAreaLayoutGuide.layoutFrame
            let keyboardFrame = keyboardLayoutGuide.layoutFrame
            guard keyboardFrame.width > 0 else { return }
            let inset = min(safeFrame.height, max(0, safeFrame.maxY - keyboardFrame.minY))
            guard inset != lastInset else { return }
            lastInset = inset
            DispatchQueue.main.async { [weak self] in
                guard let self, self.window != nil, self.lastInset == inset else { return }
                self.onInsetChanged?(inset)
            }
        }
    }

    private final class LayoutObserver: UIView {
        var onLayout: (() -> Void)?

        override func layoutSubviews() {
            super.layoutSubviews()
            onLayout?()
        }
    }
}

private final class TextOrderBox: @unchecked Sendable {
    private let lock = NSLock()
    private var generation: UInt64 = 0
    private var pendingCount: Int = 0

    func reset() {
        lock.lock()
        generation &+= 1
        pendingCount = 0
        lock.unlock()
    }

    func beginText() -> UInt64 {
        lock.lock()
        let gen = generation
        pendingCount += 1
        lock.unlock()
        return gen
    }

    func beginDeferredKeyIfNeeded() -> UInt64? {
        lock.lock()
        defer { lock.unlock() }
        guard pendingCount > 0 else { return nil }
        let gen = generation
        pendingCount += 1
        return gen
    }

    func isCurrent(_ expected: UInt64) -> Bool {
        lock.lock()
        let ok = (generation == expected)
        lock.unlock()
        return ok
    }

    func finish(_ expected: UInt64) {
        lock.lock()
        if generation == expected && pendingCount > 0 {
            pendingCount -= 1
        }
        lock.unlock()
    }
}

@MainActor
private final class StreamInputSession {
    var remoteCursor = CGPoint(x: 0.5, y: 0.5)
    var scrollRemainder = CGPoint.zero
    var lastHitQuery: TimeInterval = 0
    weak var keyboard: RemoteKeyboardHostView?
    weak var canvas: VideoCanvasUIView?
    var acceptsInput = false

    private let queue = DispatchQueue(label: "com.fastdesk.mobile.stream-input", qos: .userInteractive)
    private let textQueue = DispatchQueue(label: "com.fastdesk.mobile.stream-text-input", qos: .userInitiated)
    private let textOrder = TextOrderBox()

    func send(_ events: [DecodedInputEvent]) {
        guard acceptsInput else { return }
        let encoded = events.compactMap(RustCoreBridge.encodeCEvent)
        guard !encoded.isEmpty else { return }
        let inputQueue = queue
        inputQueue.async {
            encoded.withUnsafeBufferPointer { events in
                _ = fastdesk_mobile_stream_send_input(events.baseAddress, events.count)
            }
        }
    }

    /// Sends key events immediately when no Unicode HTTP text send is in flight, or
    /// queues them behind pending `sendUnicodeText` calls so Enter/Backspace never race
    /// ahead of committed CJK/Unicode text while keeping mouse/touch input unblocked.
    func sendTextOrdered(_ events: [DecodedInputEvent]) {
        guard acceptsInput else { return }
        let encoded = events.compactMap(RustCoreBridge.encodeCEvent)
        guard !encoded.isEmpty else { return }
        let inputQueue = queue
        guard let expectedGen = textOrder.beginDeferredKeyIfNeeded() else {
            inputQueue.async {
                encoded.withUnsafeBufferPointer { events in
                    _ = fastdesk_mobile_stream_send_input(events.baseAddress, events.count)
                }
            }
            return
        }
        let order = textOrder
        textQueue.async {
            defer { order.finish(expectedGen) }
            guard order.isCurrent(expectedGen) else { return }
            inputQueue.async {
                guard order.isCurrent(expectedGen) else { return }
                encoded.withUnsafeBufferPointer { events in
                    _ = fastdesk_mobile_stream_send_input(events.baseAddress, events.count)
                }
            }
        }
    }

    func sendUnicodeText(_ text: String, baseURL: String, trustToken: String) {
        guard acceptsInput, !text.isEmpty else { return }
        let expectedGen = textOrder.beginText()
        let order = textOrder
        textQueue.async {
            defer { order.finish(expectedGen) }
            guard order.isCurrent(expectedGen) else { return }
            baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    text.withCString { cText in
                        if let ptr = fastdesk_mobile_sidecar_input_text(cBase, cTok, cText) {
                            fastdesk_mobile_free_string(ptr)
                        }
                    }
                }
            }
        }
    }

    func suspend() {
        acceptsInput = false
        textOrder.reset()
        // Deliver any queued releases to the old backend before stopping it.
        queue.sync {}
    }
}

// MARK: - Main Remote Desktop StreamView

@MainActor
struct StreamView: View {
    let peer: PeerDevice
    let tunnel: TunnelConnectionInfo
    let config: WorkspaceConfig
    let onDisconnect: () -> Void

    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    @State private var options = StreamSessionOptions()
    @State private var currentZoom: CGFloat = 1.0
    @State private var resetZoomToken: Int = 0
    @State private var systemKeyboardActive: Bool = false
    @State private var dockedKeyboardInset: CGFloat = 0
    @State private var focusTriggerToken: Int = 0
    @State private var inputSession = StreamInputSession()

    @State private var stickyModifiers = StickyModifierStates()
    @State private var heldMouseStickyMask: UInt8 = 0

    @State private var showSessionMenu = false
    @State private var immersive = false
    @State private var padExpanded = true
    @State private var padHeight: CGFloat = 205
    @State private var initialPadHeight: CGFloat?
    @State private var precisionResetToken = 0
    @State private var precisionLocked = false
    @State private var geometry = MobileCanvasGeometry()
    @State private var keyboardTarget = CGPoint(x: 0.5, y: 0.5)
    @State private var magnet = false
    @State private var hitTask: Task<Void, Never>?

    @State private var largeScreen = false
    @State private var profileRevision = 0
    @State private var profileTask: Task<Void, Never>?
    @State private var lastProfile: String?
    @State private var nativeDisplayID: String?
    @State private var windows: [MobileWindow] = []
    @State private var windowTask: Task<Void, Never>?
    @State private var windowPickerStart: Int?
    @State private var pickedWindow: MobileWindow?
    @State private var currentWindow: MobileWindow?
    @State private var carouselNeighbor: MobileWindow?
    @State private var carouselProgress: CGFloat = 0
    @State private var windowRevision = 0

    @State private var selection: MobileSelection?
    @State private var selectionTask: Task<Void, Never>?
    @State private var selectionRevision = 0
    @State private var magnifierPoint: CGPoint?
    @State private var magnifierHandle: String?
    @State private var selectionDragOrigin: CGPoint?

    @StateObject private var agent = MobileAgentSession()
    @StateObject private var voice = MobileVoiceInput()
    @State private var showAgent = false
    @State private var showAgentIdentity = false
    @State private var agentPrompt = ""
    @State private var agentQuote: String?
    @State private var agentAnchor: CGPoint?
    @State private var pickingAnchor = false
    @State private var voicePressed = false

    @State private var showControlCenter: Bool = false
    @State private var showTerminal: Bool = false
    @State private var showFiles: Bool = false
    @State private var showClipboard: Bool = false
    @State private var showGestureGuide: Bool = false
    @State private var showDisconnectConfirmation: Bool = false
    @State private var pendingDisconnectConfirmation: Bool = false
    @State private var toastMessage: String?

    @State private var streamStatus: StreamStatusModel?
    @State private var streamRetryToken: Int = 0
    @State private var streamRequested = true
    @State private var ownsStream = false
    @State private var streamGeneration: UInt64 = 0
    @State private var audioGeneration: UInt64?
    @State private var isLeaving = false
    @State private var reconnectAttempt: Int?
    @State private var streamStartError: String?

    private static let reconnectDelays: [UInt64] = [1, 2, 4]

    private var anyModalSheetPresented: Bool {
        showSessionMenu || showControlCenter || showTerminal || showFiles || showClipboard || showGestureGuide || showAgentIdentity
            || showDisconnectConfirmation || pendingDisconnectConfirmation
    }

    private var canSendDesktopInput: Bool {
        inputSession.acceptsInput && !agent.controlsDesktop && agent.response?.state != .confirm
            && !showAgent && !anyModalSheetPresented
    }

    private var streamHasVideo: Bool {
        streamStatus?.connected == true && (streamStatus?.frames_received ?? 0) > 0
    }

    private var streamEnded: Bool {
        streamStartError != nil || streamStatus?.stage == "error" || streamStatus?.stage == "stopped"
    }

    private var activeLinkMode: String {
        if let lm = streamStatus?.link_mode, !lm.isEmpty {
            return lm
        }
        if !tunnel.link_mode.isEmpty {
            return tunnel.link_mode
        }
        return peer.link_mode
    }

    private var liveLinkBadgeText: String {
        let rtt = streamStatus?.rtt_ms ?? tunnel.rtt_ms
        switch activeLinkMode.lowercased() {
        case "lan": return rtt > 0 ? "LAN \(rtt)ms" : "LAN"
        case "campus":
            let campus = mobileActionLabel("校园直连", "Campus")
            return rtt > 0 ? "\(campus) \(rtt)ms" : campus
        case "relay": return rtt > 0 ? "Relay \(rtt)ms" : "Relay"
        default: return rtt > 0 ? "P2P \(rtt)ms" : "P2P"
        }
    }

    private var liveLinkBadgeColor: Color {
        switch activeLinkMode.lowercased() {
        case "lan", "campus": return Color(red: 0.09, green: 0.64, blue: 0.29)
        case "relay": return Color(red: 0.85, green: 0.47, blue: 0.02)
        default: return Color(red: 0.15, green: 0.39, blue: 0.92)
        }
    }

    var body: some View {
        GeometryReader { layout in
            let landscape = layout.size.width > layout.size.height * 1.15
            let showControls = !immersive && !systemKeyboardActive && !showAgent
            let sidePadWidth = min(268, layout.size.width * 0.35)
            VStack(spacing: 5) {
                if !immersive || showAgent || systemKeyboardActive {
                    mobileTopBar
                }
                HStack(alignment: .top, spacing: 5) {
                    mobileStage(landscape: landscape, showControls: showControls)
                    if landscape && showControls && padExpanded {
                        VStack(spacing: 5) {
                            precisionPad(height: max(106, layout.size.height - 111), resizable: false)
                            voiceBar
                        }
                        .frame(width: sidePadWidth)
                    }
                }
                .frame(height: showAgent ? max(72, layout.size.height * 0.24) : nil)

                if showAgent {
                    MobileAgentPanel(session: agent, prompt: $agentPrompt, quote: agentQuote, anchor: agentAnchor,
                                     ask: submitAgentPrompt, start: startAgent)
                } else if showControls && !landscape {
                    if padExpanded {
                        precisionPad(height: min(padHeight, max(106, layout.size.height * 0.40)), resizable: true)
                    }
                    HStack(spacing: 6) {
                        mobileQuickKeys
                        Spacer(minLength: 0)
                        voiceBar
                    }
                }

                nativeInputBridge
                    .frame(height: systemKeyboardActive ? 62 : 0)
                    .opacity(systemKeyboardActive ? 1 : 0.01)
            }
            .padding(.horizontal, immersive ? 0 : 6)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .onChange(of: landscape) { _ in releaseInputState() }
        }
        .background(MobileTouchMonitor(onTouch: pauseAgentForTouch).allowsHitTesting(false))
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(.bottom, dockedKeyboardInset)
        .background {
            DockedKeyboardInsetReader { dockedKeyboardInset = $0 }
                .allowsHitTesting(false)
        }
        .background(Color.black.ignoresSafeArea())
        .ignoresSafeArea(.keyboard)
        .statusBarHidden(immersive)
        .persistentSystemOverlays(immersive ? .hidden : .visible)
        .preferredColorScheme(.dark)
        .onChange(of: streamHasVideo) { ready in
            if ready { prepareMobileControls() }
        }
        .task(id: streamRetryToken) {
            await runStream(retryToken: streamRetryToken)
        }
        .onDisappear {
            streamRequested = false
            stopLiveStream()
            if !isLeaving {
                streamStatus = nil
                reconnectAttempt = nil
                streamStartError = streamStartError ?? "视频流已停止"
            }
        }
        .onChange(of: anyModalSheetPresented) { presented in
            if presented {
                releaseInputState()
                systemKeyboardActive = false
                pauseAgentForTouch()
            } else {
                focusTriggerToken &+= 1
            }
        }
        .onChange(of: scenePhase) { phase in
            updateStreamAudioMute()
            if phase == .active {
                focusTriggerToken &+= 1
            } else {
                releaseInputState()
                pauseAgentForTouch()
                voice.cancel()
                voicePressed = false
            }
        }
        .onChange(of: options.localAudioMuted) { _ in updateStreamAudioMute() }
        .onChange(of: systemKeyboardActive) { _ in
            releaseInputState()
            queueDisplayProfile()
        }
        .onChange(of: streamStatus?.active_display_id) { _ in
            if streamHasVideo { fetchWindows() }
        }
        .onChange(of: agent.isAvailable) { available in
            if !available {
                resetAgentUI()
                if let error = agent.error { flash(error) }
            }
        }
        .onChange(of: agent.response?.state) { state in
            if state == .confirm {
                releaseInputState()
                systemKeyboardActive = false
                voice.cancel()
                showAgent = false
            }
        }
        .onChange(of: options.touchMode) { _ in
            releaseInputState()
        }
        .onChange(of: options.displayMode) { mode in
            releaseInputState()
            currentWindow = nil
            lastProfile = nil
            largeScreen = peer.isWindows && mode == .superScreen
            queueDisplayProfile()
        }
        .confirmationDialog(mobileActionLabel("会话菜单", "Session menu"), isPresented: $showSessionMenu, titleVisibility: .visible) {
            if peer.isWindows {
                Button(options.privacyScreen ? mobileActionLabel("关闭防窥", "Turn off privacy screen")
                       : mobileActionLabel("开启防窥", "Turn on privacy screen"), action: togglePrivacyFromQuickBar)
            }
            Button(mobileActionLabel("旋转屏幕", "Rotate screen"), action: rotateScreen)
            Button(mobileActionLabel("控制中心", "Control Center")) { showControlCenter = true }
            Button(mobileActionLabel("助手身份", "Assistant identity")) { showAgentIdentity = true }
            Button(mobileActionLabel("终端", "Terminal")) { showTerminal = true }
            Button(mobileActionLabel("文件", "Files")) { showFiles = true }
            Button(mobileActionLabel("剪贴板", "Clipboard")) { showClipboard = true }
            Button(mobileActionLabel("返回设备", "Return to devices"), role: .destructive, action: requestDisconnect)
            Button(mobileActionLabel("取消", "Cancel"), role: .cancel) {}
        }
        .sheet(isPresented: $showAgentIdentity) {
            MobileAgentIdentitySheet(reconnect: retryManually)
        }
        .sheet(isPresented: $showControlCenter, onDismiss: {
            if pendingDisconnectConfirmation {
                pendingDisconnectConfirmation = false
                showDisconnectConfirmation = true
            }
        }) {
            ControlCenterSheet(
                hostName: peer.hostname,
                hostOS: peer.os,
                peerEndpointId: peer.endpoint_id,
                linkBadge: liveLinkBadgeText,
                isCoreEngine: streamStatus?.isCoreEngine ?? false,
                sidecarBaseURL: tunnel.sidecarBaseURL,
                trustToken: config.trustToken,
                options: $options,
                onDisconnect: { pendingDisconnectConfirmation = true },
                onSendShortcut: { name in
                    sendShortcut(name, label: name.uppercased())
                },
                onRequestStreamRestart: retryManually
            )
        }
        .sheet(isPresented: $showTerminal) {
            TerminalView(
                hostName: peer.hostname,
                hostOS: peer.os,
                baseURL: tunnel.sidecarBaseURL,
                trustToken: config.trustToken
            )
        }
        .sheet(isPresented: $showFiles) {
            FileTransferSheet(
                hostName: peer.hostname,
                baseURL: tunnel.sidecarBaseURL,
                trustToken: config.trustToken
            )
        }
        .sheet(isPresented: $showClipboard) {
            ClipboardSyncSheet(
                hostName: peer.hostname,
                baseURL: tunnel.sidecarBaseURL,
                trustToken: config.trustToken,
                coreGeneration: streamStatus?.isCoreEngine == true ? streamGeneration : nil,
                sessionReady: streamGeneration > 0 && streamStatus?.connected == true
            )
        }
        .sheet(isPresented: $showGestureGuide) {
            gestureGuide
        }
        .alert(mobileActionLabel("断开连接？", "Disconnect?"), isPresented: $showDisconnectConfirmation) {
            Button(mobileActionLabel("取消", "Cancel"), role: .cancel) {}
            Button(mobileActionLabel("断开", "Disconnect"), role: .destructive, action: disconnect)
        }
    }

    private var gestureGuide: some View {
        NavigationStack {
            List {
                Section(mobileActionLabel("画面", "Screen")) {
                    Text(mobileActionLabel("单点点击电脑。双击选择文字。用键盘按钮打开手机键盘。", "Tap to click the desktop. Double-tap to select text. Use the keyboard button to open the phone keyboard."))
                }
                Section(mobileActionLabel("精密触控板", "Precision trackpad")) {
                    Text(mobileActionLabel("单指移鼠标，长按左键锁定拖拽。双指滑动选择窗口，松手进入。", "Move the cursor with one finger. Hold Left click to lock dragging. Slide with two fingers to select a window and lift to enter it."))
                    Text(mobileActionLabel("单窗中双指左右切窗，上下滚动。", "In single-window view, swipe left or right with two fingers to switch and up or down to scroll."))
                }
                Section("AI") {
                    Text(mobileActionLabel("长按语音按钮说话。AI 控机时，触屏即可暂停。", "Hold the microphone button to speak. Touch the screen at any time to pause AI control."))
                }
            }
            .navigationTitle(mobileActionLabel("手势指南", "Gesture guide"))
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(mobileActionLabel("完成", "Done")) { showGestureGuide = false }
                }
            }
        }
    }

    private var streamLoadingOverlay: some View {
        VStack(spacing: 12) {
            if let reconnectAttempt {
                ProgressView().tint(.white)
                Text("正在重新连接（\(reconnectAttempt)/\(Self.reconnectDelays.count)）")
                    .font(.subheadline.weight(.medium))
                    .foregroundColor(.white)
                HStack(spacing: 12) {
                    Button("立即重试", action: retryManually)
                        .buttonStyle(.borderedProminent)
                    Button("取消重连", action: cancelReconnect)
                        .buttonStyle(.bordered)
                        .tint(.white)
                }
                .controlSize(.small)
            } else if streamEnded {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.title2)
                    .foregroundColor(.orange)
                Text(streamStartError ?? streamStatus?.status_text ?? "视频流连接失败")
                    .font(.subheadline.weight(.medium))
                    .foregroundColor(.white)
                    .multilineTextAlignment(.center)
                HStack(spacing: 12) {
                    Button("重试连接", action: retryManually)
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)

                    Button("打开终端") {
                        showTerminal = true
                    }
                    .buttonStyle(.bordered)
                    .tint(.green)
                    .controlSize(.small)

                    Button("返回", action: disconnect)
                    .buttonStyle(.bordered)
                    .tint(.white)
                    .controlSize(.small)
                }
            } else {
                ProgressView()
                    .tint(.white)
                Text(streamStatus?.status_text ?? "正在建立 FastDesk Core 视频流...")
                    .font(.subheadline.weight(.medium))
                    .foregroundColor(.white.opacity(0.9))
                Text("\(peer.hostname) · \(liveLinkBadgeText)")
                    .font(.caption)
                    .foregroundColor(.white.opacity(0.6))
            }
        }
        .padding(.horizontal, 24)
        .padding(.vertical, 20)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .strokeBorder(.white.opacity(0.18), lineWidth: 0.75)
        )
        .padding(.horizontal, 32)
    }

    // MARK: - Native Keyboard Input Routing & Sticky Modifier Handling

    private func toggleNativeKeyboard() {
        guard streamHasVideo, !agent.controlsDesktop, agent.response?.state != .confirm else { return }
        releaseInputState()
        if !systemKeyboardActive {
            keyboardTarget = inputSession.remoteCursor
            clearSelection()
            immersive = false
        }
        withAnimation(accessibilityReduceMotion ? nil : .easeInOut(duration: 0.2)) {
            systemKeyboardActive.toggle()
        }
    }

    private func releaseInputState() {
        if precisionLocked {
            inputSession.send([.mouseButton(pressed: false, button: 1)])
            precisionLocked = false
        }
        precisionResetToken &+= 1
        inputSession.scrollRemainder = .zero
        windowPickerStart = nil
        pickedWindow = nil
        initialPadHeight = nil
        carouselNeighbor = nil
        carouselProgress = 0
        magnifierPoint = nil
        magnifierHandle = nil
        selectionDragOrigin = nil
        inputSession.canvas?.releaseInput()
        inputSession.keyboard?.hardwareCatcher.releaseAllHeldKeys()
        inputSession.keyboard?.textField.releaseInterceptedKeys()
        inputSession.send(HardwareKeyMapper.modifierUpEvents(for: heldMouseStickyMask))
        heldMouseStickyMask = 0
        stickyModifiers.clearAll()
        inputSession.keyboard?.accessoryBar.syncStickyStates(stickyModifiers)
        options.dragLock = false
    }

    private func handleCommittedNativeText(_ text: String) {
        guard canSendDesktopInput, !text.isEmpty else { return }
        let stickyMask = stickyModifiers.activeMask
        let hasNonASCII = text.unicodeScalars.contains { !$0.isASCII }

        // Route CJK/Unicode IME or multi-character swipe/dictation commits via /v1/input/text
        if hasNonASCII || (text.count > 1 && stickyMask == 0) {
            if stickyMask != 0 {
                _ = stickyModifiers.consumeOneShots()
            }
            sendUnicodeText(text)
            return
        }

        // Fast ASCII VK path combined with any active sticky modifiers
        var mapped: [(vk: Int16, modifiers: UInt8)] = []
        mapped.reserveCapacity(text.unicodeScalars.count)
        for scalar in text.unicodeScalars {
            guard let pair = HardwareKeyMapper.mapAsciiScalar(scalar) else {
                if stickyMask != 0 {
                    _ = stickyModifiers.consumeOneShots()
                }
                sendUnicodeText(text)
                return
            }
            mapped.append(pair)
        }

        var events: [DecodedInputEvent] = []
        for (vk, baseMods) in mapped {
            let combined = baseMods | stickyMask
            events.append(contentsOf: HardwareKeyMapper.wrapKeyPress(vk: vk, extended: false, modifiers: combined))
        }
        if !events.isEmpty {
            inputSession.sendTextOrdered(events)
        }
        if stickyMask != 0 {
            _ = stickyModifiers.consumeOneShots()
        }
    }

    private func sendSoftKey(vk: Int16, extended: Bool) {
        guard canSendDesktopInput else { return }
        let stickyMask = stickyModifiers.activeMask
        let events = HardwareKeyMapper.wrapKeyPress(vk: vk, extended: extended, modifiers: stickyMask)
        inputSession.sendTextOrdered(events)
        if stickyMask != 0 {
            _ = stickyModifiers.consumeOneShots()
        }
    }

    private func sendUnicodeText(_ text: String) {
        inputSession.sendUnicodeText(
            text,
            baseURL: tunnel.sidecarBaseURL,
            trustToken: config.trustToken
        )
    }

    private func handleCanvasInputEvents(_ events: [DecodedInputEvent]) {
        guard inputSession.acceptsInput else { return }
        if canSendDesktopInput {
            sendCanvasInput(events)
        } else {
            sendCanvasInput(events.filter(isInputRelease))
        }
    }

    private func isInputRelease(_ event: DecodedInputEvent) -> Bool {
        switch event {
        case .mouseButton(let pressed, _), .keyboard(_, let pressed, _):
            return !pressed
        default:
            return false
        }
    }

    private func sendCanvasInput(_ events: [DecodedInputEvent]) {
        guard inputSession.acceptsInput, !events.isEmpty else { return }
        for event in events {
            switch event {
            case .mouseMoveAbs(let x, let y, let w, let h) where w > 0 && h > 0:
                inputSession.remoteCursor = CGPoint(x: CGFloat(x) / CGFloat(w), y: CGFloat(y) / CGFloat(h))
            case .mouseMoveRel(let x, let y):
                inputSession.remoteCursor = CGPoint(x: min(max(inputSession.remoteCursor.x + CGFloat(x) / max(1, streamPixelSize.width), 0), 1),
                                       y: min(max(inputSession.remoteCursor.y + CGFloat(y) / max(1, streamPixelSize.height), 0), 1))
            default:
                break
            }
        }
        let stickyMask = stickyModifiers.activeMask
        guard stickyMask != 0 || heldMouseStickyMask != 0 else {
            inputSession.send(events)
            return
        }

        var output: [DecodedInputEvent] = []
        output.reserveCapacity(events.count + 8)
        var consumedClick = false

        for ev in events {
            switch ev {
            case .mouseButton(let pressed, _):
                if pressed {
                    if stickyMask != 0 && heldMouseStickyMask == 0 {
                        heldMouseStickyMask = stickyMask
                        output.append(contentsOf: HardwareKeyMapper.modifierDownEvents(for: stickyMask))
                    }
                    output.append(ev)
                } else {
                    output.append(ev)
                    if heldMouseStickyMask != 0 {
                        output.append(contentsOf: HardwareKeyMapper.modifierUpEvents(for: heldMouseStickyMask))
                        heldMouseStickyMask = 0
                        consumedClick = true
                    }
                }
            case .keyboard(let vk, let down, let mods):
                output.append(.keyboard(vk: vk, down: down, modifiers: mods | stickyMask))
            default:
                output.append(ev)
            }
        }

        inputSession.send(output)
        if consumedClick {
            _ = stickyModifiers.consumeOneShots()
        }
    }

    // MARK: - Stream launch and recovery

    private func retryManually() {
        guard !isLeaving else { return }
        stopLiveStream()
        streamStatus = nil
        reconnectAttempt = nil
        streamStartError = nil
        streamRequested = true
        streamRetryToken &+= 1
    }

    private func cancelReconnect() {
        streamRequested = false
        streamRetryToken &+= 1
        stopLiveStream()
        reconnectAttempt = nil
        streamStartError = "已取消自动重连"
    }

    private func requestDisconnect() {
        releaseInputState()
        showDisconnectConfirmation = true
    }

    private func disconnect() {
        guard !isLeaving else { return }
        isLeaving = true
        streamRequested = false
        streamRetryToken &+= 1
        stopLiveStream()
        onDisconnect()
    }

    private func stopLiveStream() {
        profileTask?.cancel()
        profileTask = nil
        windowTask?.cancel()
        windowTask = nil
        hitTask?.cancel()
        hitTask = nil
        selectionTask?.cancel()
        selectionTask = nil
        selectionRevision &+= 1
        windowRevision &+= 1
        selection = nil
        currentWindow = nil
        windows = []
        lastProfile = nil
        agent.end()
        resetAgentUI()
        syncStreamAudio(active: false)
        releaseInputState()
        inputSession.suspend()
        systemKeyboardActive = false
        if ownsStream {
            streamGeneration = 0
            showClipboard = false
            RustCoreBridge.stopStream()
            ownsStream = false
        }
        inputSession.canvas?.resetVideoDecoder()
    }

    private var streamAudioMuted: Bool {
        options.localAudioMuted || scenePhase == .background
    }

    private func updateStreamAudioMute() {
        if let generation = audioGeneration {
            StreamAudioPlayer.shared.setMuted(streamAudioMuted, generation: generation)
        }
    }

    private func syncStreamAudio(active: Bool) {
        let next = active ? RustCoreBridge.coreAudioGeneration() : 0
        guard next != (audioGeneration ?? 0) else { return }
        if let previous = audioGeneration {
            StreamAudioPlayer.shared.stop(generation: previous)
        }
        audioGeneration = next == 0 ? nil : next
        if next != 0 {
            StreamAudioPlayer.shared.start(generation: next, muted: streamAudioMuted)
        }
    }

    private func runStream(retryToken: Int) async {
        func canContinue() -> Bool {
            !Task.isCancelled && streamRequested && !isLeaving && streamRetryToken == retryToken
        }

        guard canContinue() else { return }
        let clock = ContinuousClock()
        var healthySince: ContinuousClock.Instant?
        var sawCoreVideo = false
        var attempts = 0
        var launchFailed = !startLiveStream(automatic: false)

        while canContinue() {
            let status = launchFailed ? nil : RustCoreBridge.streamStatus()
            if let status { streamStatus = status }
            let terminal = launchFailed || status?.stage == "error" || status?.stage == "stopped"
            let hasFrames = (status?.frames_received ?? 0) > 0
            let isCore = status?.isCoreEngine == true
            let healthy = !terminal && status?.connected == true && hasFrames
            syncStreamAudio(active: healthy)
            // Core resets its frame count at launch and retains it on disconnect.
            // This also detects a connection that delivered frames between two polls.
            if isCore && hasFrames { sawCoreVideo = true }
            if healthy {
                if !inputSession.acceptsInput {
                    releaseInputState()
                    inputSession.acceptsInput = true
                    if isCore {
                        agent.attach(generation: RustCoreBridge.agentGeneration(),
                                     baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken)
                    }
                }
                reconnectAttempt = nil
            }
            if healthy && isCore {
                if let since = healthySince {
                    if since.duration(to: clock.now) >= .seconds(5) { attempts = 0 }
                } else {
                    healthySince = clock.now
                }
            } else {
                healthySince = nil
            }

            if terminal {
                stopLiveStream()
                guard sawCoreVideo, launchFailed || isCore,
                      attempts < Self.reconnectDelays.count else {
                    reconnectAttempt = nil
                    return
                }

                let delay = Self.reconnectDelays[attempts]
                attempts += 1
                reconnectAttempt = attempts
                do {
                    try await Task.sleep(nanoseconds: delay * 1_000_000_000)
                } catch {
                    return
                }
                guard canContinue() else { return }
                streamStartError = nil
                streamStatus = nil
                launchFailed = !startLiveStream(automatic: true)
            } else {
                do {
                    try await Task.sleep(nanoseconds: 500_000_000)
                } catch {
                    return
                }
            }
        }
    }

    private func startLiveStream(automatic: Bool) -> Bool {
        let fallbackMoonlight = automatic ? nil : StreamStartRequestModel(
            host_ip: "127.0.0.1",
            media_http_port: tunnel.local_media_http_port,
            media_https_port: tunnel.local_media_https_port,
            rtsp_port: tunnel.local_rtsp_port,
            sidecar_base_url: tunnel.sidecarBaseURL,
            trust_token: config.trustToken,
            device_name: UIDevice.current.name,
            storage_dir: RustCoreBridge.identityStorageDir,
            width: UInt32(options.resolutionWidth),
            height: UInt32(options.resolutionHeight),
            fps: UInt32(options.fps),
            bitrate_kbps: options.bitrateKbps,
            chroma444: options.chroma444,
            virtual_display: options.displayMode.usesVirtualDisplay,
            wire_format: UInt8(FD_WIRE_HVCC_AVCC)
        )

        let effectiveRelay: String? = {
            let cfgRelay = config.relayURL.trimmingCharacters(in: .whitespacesAndNewlines)
            if !cfgRelay.isEmpty { return cfgRelay }
            let peerRelay = peer.relay_url.trimmingCharacters(in: .whitespacesAndNewlines)
            return peerRelay.isEmpty ? nil : peerRelay
        }()

        let trimmedInvite = config.inviteCode.trimmingCharacters(in: .whitespacesAndNewlines)
        let savedUnlockPw = !automatic && peer.isWindows ? KeychainPasswordStore.load(for: peer.endpoint_id) : nil

        let assistantSecret: String?
        do {
            assistantSecret = try MobileAgentIdentityStore.loadSecret()
        } catch {
            streamStartError = mobileActionLabel("无法读取本机的助手身份", "Couldn’t read the assistant identity from this device")
            return false
        }

        let coreReq = CoreStreamStartRequestModel(
            kdf_version: config.kdfVersion,
            passphrase: config.passphrase,
            peer_endpoint_id: peer.endpoint_id,
            direct_addrs: peer.direct_addrs,
            relay_url: effectiveRelay,
            invite_code: trimmedInvite.isEmpty ? nil : trimmedInvite,
            secret_key_hex: assistantSecret,
            client_name: UIDevice.current.name,
            client_os: "ios",
            width: UInt32(options.resolutionWidth),
            height: UInt32(options.resolutionHeight),
            fps: UInt32(options.fps),
            bitrate_kbps: options.bitrateKbps,
            codec: "hevc",
            chroma444: options.chroma444,
            ten_bit: options.chroma444,
            color_full_range: true,
            display_mode: options.displayMode.rawValue,
            virtual_display: options.displayMode.usesVirtualDisplay,
            privacy_screen: options.privacyScreen,
            dpi_percent: peer.isWindows ? options.dpiPercent : nil,
            target_display_id: options.targetDisplayId,
            vfr_enabled: true,
            fec_group_size: 4,
            unlock_password: savedUnlockPw,
            wire_format: UInt8(FD_WIRE_HVCC_AVCC),
            fallback_moonlight: fallbackMoonlight
        )

        inputSession.canvas?.resetVideoDecoder()

        do {
            streamGeneration = try RustCoreBridge.coreStartStream(coreReq)
            ownsStream = true
            return true
        } catch {
            guard let fallbackMoonlight else {
                streamStartError = "重新连接失败: \(error.localizedDescription)"
                return false
            }
            do {
                streamGeneration = try RustCoreBridge.startStream(fallbackMoonlight)
                ownsStream = true
                return true
            } catch {
                streamStartError = "启动串流失败: \(error.localizedDescription)"
                return false
            }
        }
    }

    private func togglePrivacyFromQuickBar() {
        let prev = options.privacyScreen
        let next = !prev
        options.privacyScreen = next
        let isCore = streamStatus?.isCoreEngine ?? false
        let baseURL = tunnel.sidecarBaseURL
        let token = config.trustToken
        Task {
            do {
                if isCore {
                    try await RustCoreBridge.coreSetPrivacy(enabled: next)
                } else {
                    try await RustCoreBridge.setPrivacy(
                        baseURL: baseURL,
                        trustToken: token,
                        enabled: next
                    )
                }
                flash(next ? "已开启远端防窥屏" : "已恢复远端显示")
            } catch {
                options.privacyScreen = prev
                flash("防窥屏切换失败: \(error.localizedDescription)")
            }
        }
    }

    private func quickUnlockFromHUD() {
        guard let saved = KeychainPasswordStore.load(for: peer.endpoint_id), !saved.isEmpty else {
            showControlCenter = true
            return
        }
        let isCore = streamStatus?.isCoreEngine ?? false
        let baseURL = tunnel.sidecarBaseURL
        let token = config.trustToken
        Task {
            do {
                if isCore {
                    try await RustCoreBridge.coreUnlockDesktop(password: saved)
                } else {
                    _ = try await RustCoreBridge.sidecarUnlockDesktop(
                        baseURL: baseURL,
                        trustToken: token,
                        password: saved
                    )
                }
                flash("已发送免密解锁指令")
            } catch {
                flash("解锁失败: \(error.localizedDescription)")
            }
        }
    }

    private func sendShortcut(_ name: String, label: String) {
        let evs = RustCoreBridge.shortcutEvents(name: name)
        inputSession.send(evs)
        flash("已发送 \(label)")
    }

    private func flash(_ text: String) {
        withAnimation(accessibilityReduceMotion ? nil : .default) { toastMessage = text }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.8) {
            if toastMessage == text {
                withAnimation(accessibilityReduceMotion ? nil : .default) { toastMessage = nil }
            }
        }
    }
}


private extension StreamView {
    var nativeInputBridge: some View {
        RemoteNativeKeyboardBridge(
            isSystemKeyboardActive: $systemKeyboardActive,
            stickyModifiers: $stickyModifiers,
            isMacHost: peer.isMacOS,
            capsLockAsEsc: options.capsLockAsEsc,
            swapCmdCtrlOnWindows: options.swapCmdCtrlOnWindows,
            allowHardwareFocus: streamHasVideo && !anyModalSheetPresented && !showAgent
                && !agent.controlsDesktop && agent.response?.state != .confirm,
            focusTriggerToken: focusTriggerToken,
            onViewCreated: { inputSession.keyboard = $0 },
            onCommittedText: handleCommittedNativeText,
            onDraftTooLong: { flash(mobileActionLabel("单次最多发送 4096 字节，请分段发送", "Send up to 4,096 bytes at a time")) },
            onSoftKey: sendSoftKey,
            onHardwareEvents: { inputSession.send(canSendDesktopInput ? $0 : $0.filter(isInputRelease)) }
        )
    }

    var mobileTopBar: some View {
        HStack(spacing: 3) {
            Button(action: smartBack) {
                HStack(spacing: 4) {
                    Image(systemName: "chevron.left").font(.subheadline.weight(.semibold))
                    if showAgent || systemKeyboardActive || currentWindow != nil {
                        Text(backLabel).font(.caption.weight(.semibold)).lineLimit(1)
                    }
                }
                .padding(.horizontal, 7)
                .frame(minWidth: 34, minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(backLabel)
            HStack(spacing: 5) {
                Circle()
                    .fill(streamHasVideo ? liveLinkBadgeColor : .gray)
                    .frame(width: 6, height: 6)
                Text(peer.hostname)
                    .lineLimit(1)
                    .font(.caption.weight(.semibold))
                if options.showTopHUD {
                    Text(liveLinkBadgeText).font(.caption2).lineLimit(1)
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 7)
            .background(.white.opacity(0.10), in: Capsule())
            Spacer(minLength: 0)
            Button {
                if showAgent {
                    closeAgent()
                } else if agent.isAvailable {
                    openAgent()
                } else {
                    releaseInputState()
                    showAgentIdentity = true
                }
            } label: {
                Label("AI", systemImage: "sparkles")
                    .font(.caption.weight(.bold))
                    .padding(.horizontal, 8)
                    .frame(height: 44)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(agent.isAvailable ? mobileActionLabel("AI 控机", "AI control")
                                : mobileActionLabel("设置助手身份", "Set up assistant identity"))
            .disabled(!streamHasVideo)
            mobileIcon("scope", label: mobileActionLabel("复位镜头", "Reset camera"), active: cameraZoomed, action: resetCamera)
            if !systemKeyboardActive {
                mobileIcon("questionmark", label: mobileActionLabel("手势指南", "Gesture guide")) { showGestureGuide = true }
                mobileIcon("arrow.up.left.and.arrow.down.right", label: mobileActionLabel("沉浸全屏", "Immersive full screen")) {
                    releaseInputState()
                    immersive = true
                }
            }
        }
        .padding(.horizontal, 1)
        .foregroundStyle(.white)
    }

    var backLabel: String {
        if showAgent { return mobileActionLabel("返回画面", "Return to desktop") }
        if systemKeyboardActive { return mobileActionLabel("收起键盘", "Hide keyboard") }
        if currentWindow != nil { return mobileActionLabel("返回多窗", "Return to multiple windows") }
        if cameraZoomed { return mobileActionLabel("退回全景", "Reset camera") }
        return mobileActionLabel("会话菜单", "Session menu")
    }

    var cameraZoomed: Bool {
        currentZoom > 1.02 || currentWindow != nil || systemKeyboardActive
    }

    func smartBack() {
        if showAgent {
            closeAgent()
        } else if systemKeyboardActive {
            systemKeyboardActive = false
        } else if currentWindow != nil {
            leaveWindow()
        } else if currentZoom > 1.02 {
            resetCamera()
        } else if immersive {
            releaseInputState()
            immersive = false
        } else {
            releaseInputState()
            showSessionMenu = true
        }
    }

    func resetCamera() {
        releaseInputState()
        resetZoomToken &+= 1
        if currentWindow != nil { leaveWindow() }
        if systemKeyboardActive { keyboardTarget = CGPoint(x: 0.5, y: 0.5) }
    }

    func mobileIcon(_ icon: String, label: String, active: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 15, weight: .semibold))
                .frame(width: 38, height: 44)
                .contentShape(Rectangle())
                .background(.white.opacity(active ? 0.13 : 0.05), in: RoundedRectangle(cornerRadius: 10))
                .overlay {
                    if active {
                        RoundedRectangle(cornerRadius: 10)
                            .strokeBorder(.blue.opacity(0.95), lineWidth: 1.2)
                            .padding(2)
                    }
                }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .foregroundStyle(.white)
    }

    var streamPixelSize: CGSize {
        let width = Int(streamStatus?.width ?? 0)
        let height = Int(streamStatus?.height ?? 0)
        return CGSize(width: width > 0 ? width : options.resolutionWidth,
                      height: height > 0 ? height : options.resolutionHeight)
    }

    var stageCamera: MobileCamera? {
        if showAgent { return MobileCamera(center: CGPoint(x: 0.5, y: 0.5), zoom: 1) }
        if let state = agent.response?.state, state == .running || state == .confirm,
           let focus = agent.response?.focus {
            let zoom = min(2.7, max(1.35, 0.65 / max(focus.w, focus.h, 0.03)))
            return MobileCamera(center: CGPoint(x: focus.rect.midX, y: focus.rect.midY), zoom: zoom)
        }
        if systemKeyboardActive {
            let zoom: CGFloat = largeScreen || currentWindow != nil ? 1.14 : 1.55
            let center = CGPoint(x: keyboardTarget.x, y: max(0, keyboardTarget.y - 0.06))
            if let window = currentWindow {
                let crop = CGRect(x: center.x - window.w / (zoom * 2), y: center.y - window.h / (zoom * 2),
                                  width: window.w / zoom, height: window.h / zoom)
                return MobileCamera(center: center, zoom: zoom, crop: crop)
            }
            return MobileCamera(center: center, zoom: zoom)
        }
        if let window = currentWindow {
            let rect = window.rect
            let crop: CGRect
            if let neighbor = carouselNeighbor, carouselProgress > 0 {
                let other = neighbor.rect
                crop = CGRect(x: rect.minX + (other.minX - rect.minX) * carouselProgress,
                              y: rect.minY + (other.minY - rect.minY) * carouselProgress,
                              width: rect.width + (other.width - rect.width) * carouselProgress,
                              height: rect.height + (other.height - rect.height) * carouselProgress)
            } else {
                crop = rect
            }
            return MobileCamera(center: CGPoint(x: crop.midX, y: crop.midY), zoom: 1, crop: crop)
        }
        return nil
    }

    func mobileStage(landscape: Bool, showControls: Bool) -> some View {
        ZStack {
            MetalVideoCanvas(
                touchMode: options.touchMode,
                streamSize: streamPixelSize,
                dragLock: false,
                resetZoomToken: resetZoomToken,
                camera: stageCamera,
                spring: !accessibilityReduceMotion && carouselNeighbor == nil,
                magnifierPoint: magnifierPoint,
                claimDirectTouch: { pickingAnchor || !canSendDesktopInput },
                onDesktopTap: handleDesktopTap,
                onGeometryChanged: updateGeometry,
                onInputCancelled: releaseInputState,
                onInputEvents: handleCanvasInputEvents,
                onZoomChanged: { currentZoom = $0 },
                onThreeFingerTap: toggleNativeKeyboard,
                onViewCreated: { inputSession.canvas = $0 }
            )
            .allowsHitTesting(streamHasVideo && !showAgent)

            if !streamHasVideo || reconnectAttempt != nil || streamEnded {
                streamLoadingOverlay
            } else {
                if let pickedWindow { windowPickerOverlay(pickedWindow) }
                if let selection, !showAgent, !systemKeyboardActive, !agent.controlsDesktop {
                    selectionOverlay(selection)
                }
                if pickingAnchor || agentAnchor != nil && !showAgent {
                    anchorOverlay
                }
                if showAgent {
                    Button(action: closeAgent) {
                        Color.clear
                            .contentShape(Rectangle())
                            .overlay(alignment: .topLeading) {
                                Label(mobileActionLabel("返回画面", "Return to desktop"), systemImage: "chevron.left")
                                    .font(.caption.weight(.semibold))
                                    .padding(8)
                                    .background(.regularMaterial, in: Capsule())
                                    .padding(8)
                            }
                    }
                    .buttonStyle(.plain)
                }
            }

            VStack {
                if let toastMessage {
                    Text(toastMessage)
                        .font(.caption.weight(.medium))
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(.black.opacity(0.8), in: Capsule())
                        .padding(.top, 6)
                        .allowsHitTesting(false)
                }
                if peer.isWindows, streamStatus?.desktop_state == "lock_screen", !showAgent, !agent.controlsDesktop {
                    Button(action: quickUnlockFromHUD) {
                        Label(mobileActionLabel("解锁电脑", "Unlock computer"), systemImage: "lock.open")
                            .font(.caption.weight(.semibold))
                            .padding(8)
                            .background(.orange, in: Capsule())
                    }
                    .buttonStyle(.plain)
                }
                Spacer()
            }
            .foregroundStyle(.white)

            if agent.response?.state == .paused && !showAgent {
                VStack {
                    Spacer()
                    Button(action: { openAgent() }) {
                        Label(mobileActionLabel("AI 已暂停", "AI paused"), systemImage: "pause.circle")
                            .font(.caption.weight(.semibold))
                            .padding(8)
                            .background(.regularMaterial, in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .padding(.bottom, 8)
                }
            }

            if let focus = agent.response?.focus, agent.response?.state == .running {
                focusRadar(focus)
            }

            if let response = agent.response, response.state == .confirm {
                ZStack {
                    Color.black.opacity(0.55)
                    MobileAgentConfirmationCard(message: response.confirmation ?? response.message,
                                                busy: agent.busy, perform: resolveAgentConfirmation)
                        .padding(12)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .overlay(alignment: .topTrailing) {
            if immersive {
                mobileIcon("arrow.down.right.and.arrow.up.left", label: mobileActionLabel("退出全屏", "Exit full screen")) {
                    releaseInputState()
                    immersive = false
                }
                .padding(6)
            }
        }
        .overlay(alignment: .bottomLeading) {
            if landscape && showControls {
                VStack(alignment: .leading, spacing: 3) {
                    mobileQuickKeys
                    if !padExpanded { voiceBar }
                }
                .background(.black.opacity(0.75), in: RoundedRectangle(cornerRadius: 10))
                .padding(7)
            }
        }
        .clipped()
    }

    var mobileQuickKeys: some View {
        HStack(spacing: 3) {
            mobileIcon("keyboard", label: mobileActionLabel("键盘", "Keyboard"), action: toggleNativeKeyboard)
            mobileIcon("rectangle.and.hand.point.up.left", label: mobileActionLabel("精密触控板", "Precision trackpad"),
                       active: padExpanded) {
                releaseInputState()
                padExpanded.toggle()
            }
            if streamStatus?.isCoreEngine == true {
                mobileIcon("rectangle.on.rectangle", label: mobileActionLabel("选择窗口", "Choose window"),
                           active: currentWindow != nil) {
                    if currentWindow != nil {
                        leaveWindow()
                    } else if pickedWindow != nil {
                        commitWindow(pickedWindow)
                    } else {
                        releaseInputState()
                        fetchWindows(showFirst: true)
                    }
                }
            }
            if peer.isWindows && streamStatus?.isCoreEngine == true {
                mobileIcon("textformat.size.larger", label: mobileActionLabel("大字屏", "Large text display"),
                           active: largeScreen) {
                    releaseInputState()
                    currentWindow = nil
                    largeScreen.toggle()
                    queueDisplayProfile()
                }
            }
        }
        .disabled(!streamHasVideo || agent.controlsDesktop || agent.response?.state == .confirm)
    }

    var voiceBar: some View {
        HStack(spacing: 3) {
            Image(systemName: voice.recording ? "waveform" : "mic.fill")
                .foregroundStyle(voice.recording ? .red : .white)
                .frame(width: 38, height: 44)
                .contentShape(Rectangle())
                .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 10))
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { _ in
                            if !voicePressed {
                                voicePressed = true
                                beginVoiceInput()
                            }
                        }
                        .onEnded { _ in
                            voicePressed = false
                            voice.end()
                        }
                )
                .accessibilityLabel(mobileActionLabel("按住说话", "Hold to speak"))
                .accessibilityAddTraits(.isButton)
                .accessibilityAction {
                    if voice.recording { voice.end() } else { beginVoiceInput() }
                }
            mobileIcon("location.viewfinder", label: mobileActionLabel("指哪说哪", "Point and speak"),
                       active: pickingAnchor || agentAnchor != nil) {
                releaseInputState()
                if pickingAnchor {
                    pickingAnchor = false
                    agentAnchor = nil
                } else {
                    agentAnchor = nil
                    pickingAnchor = true
                    flash(mobileActionLabel("点一下要标记的位置，再按住说话", "Tap a location, then hold to speak"))
                }
            }
        }
        .disabled(!streamHasVideo || !agent.isAvailable || agent.controlsDesktop || agent.response?.state == .confirm)
        .onDisappear {
            voicePressed = false
            voice.cancel()
        }
    }

    func precisionPad(height: CGFloat, resizable: Bool) -> some View {
        MobilePrecisionPad(height: height, resizable: resizable, single: currentWindow != nil, magnet: magnet,
                           resetToken: precisionResetToken, locked: precisionLocked,
                           onResize: resizePad, onResult: handlePrecision, onButton: padClick,
                           onLock: togglePrecisionLock, onScroll: scrollPad, onCancelled: releaseInputState)
            .disabled(!streamHasVideo || agent.controlsDesktop || agent.response?.state == .confirm)
    }

    func windowPickerOverlay(_ window: MobileWindow) -> some View {
        let rect = geometry.project(window.rect)
        return ZStack(alignment: .topLeading) {
            Path { path in
                path.addRect(geometry.bounds)
                path.addRoundedRect(in: rect, cornerSize: CGSize(width: 8, height: 8))
            }
            .fill(.black.opacity(0.62), style: FillStyle(eoFill: true))
            RoundedRectangle(cornerRadius: 8)
                .strokeBorder(.cyan, lineWidth: 2)
                .shadow(color: .cyan.opacity(0.65), radius: 8)
                .frame(width: rect.width, height: rect.height)
                .position(x: rect.midX, y: rect.midY)
            Text(window.title)
                .font(.caption.weight(.semibold))
                .lineLimit(1)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(.black.opacity(0.84), in: Capsule())
                .position(x: geometry.bounds.midX, y: max(18, geometry.bounds.maxY - 26))
        }
        .allowsHitTesting(false)
    }

    @ViewBuilder
    var anchorOverlay: some View {
        if let anchor = agentAnchor {
            let point = geometry.project(anchor)
            Image(systemName: "mappin.circle.fill")
                .font(.title)
                .foregroundStyle(.cyan)
                .shadow(radius: 2)
                .position(x: point.x, y: point.y)
                .allowsHitTesting(false)
        }
    }

    func focusRadar(_ focus: MobileAgentFocus) -> some View {
        VStack {
            HStack {
                Spacer()
                VStack(alignment: .trailing, spacing: 4) {
                    ZStack(alignment: .topLeading) {
                        RoundedRectangle(cornerRadius: 5).strokeBorder(.white.opacity(0.48), lineWidth: 1)
                        RoundedRectangle(cornerRadius: 2)
                            .fill(.cyan.opacity(0.36))
                            .overlay { RoundedRectangle(cornerRadius: 2).strokeBorder(.cyan, lineWidth: 1) }
                            .frame(width: max(2, focus.w * 70), height: max(2, focus.h * 40))
                            .offset(x: focus.x * 70, y: focus.y * 40)
                    }
                    .frame(width: 70, height: 40)
                    Label(focus.step_label, systemImage: "sparkles")
                        .font(.caption2.weight(.semibold))
                        .lineLimit(2)
                        .frame(maxWidth: 185, alignment: .trailing)
                }
                .padding(7)
                .background(.black.opacity(0.78), in: RoundedRectangle(cornerRadius: 8))
            }
            Spacer()
        }
        .padding(8)
        .allowsHitTesting(false)
    }

    func selectionOverlay(_ value: MobileSelection) -> some View {
        let rect = geometry.project(value.rect)
        let actionWidth = min(max(1, geometry.bounds.width - 12), 310)
        let actionX = min(max(rect.midX, actionWidth / 2 + 5), geometry.bounds.width - actionWidth / 2 - 5)
        let actionY = rect.minY > 51 ? rect.minY - 29 : min(geometry.bounds.height - 24, rect.maxY + 31)
        return ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: 3)
                .strokeBorder(.cyan.opacity(0.80), lineWidth: 1)
                .frame(width: max(1, rect.width), height: max(1, rect.height))
                .position(x: rect.midX, y: rect.midY)
                .allowsHitTesting(false)
            selectionHandle("start", point: CGPoint(x: rect.minX, y: rect.minY))
            selectionHandle("end", point: CGPoint(x: rect.maxX, y: rect.maxY))
            if magnifierHandle == nil {
                HStack(spacing: 0) {
                    selectionButton(mobileActionLabel("剪切", "Cut")) { selectText("cut") }
                    selectionButton(mobileActionLabel("复制", "Copy")) { selectText("copy") }
                    selectionButton(mobileActionLabel("全选", "Select all")) { selectText("all") }
                    if agent.isAvailable {
                        selectionButton(mobileActionLabel("✨ 问 AI", "✨ Ask AI")) {
                            openAgent(quote: value.text)
                            clearSelection()
                        }
                    }
                }
                .frame(width: actionWidth, height: 44)
                .background(.regularMaterial, in: Capsule())
                .position(x: actionX, y: actionY)
            }
        }
    }

    func selectionHandle(_ name: String, point: CGPoint) -> some View {
        Image(systemName: "drop.fill")
            .rotationEffect(.degrees(name == "start" ? 180 : 0))
            .font(.system(size: 20, weight: .semibold))
            .foregroundStyle(.cyan)
            .shadow(color: .black.opacity(0.9), radius: 2)
            .frame(width: 38, height: 44)
            .overlay {
                MobileSelectionHandleSurface(
                    label: name == "start" ? mobileActionLabel("选区起点", "Start of selection")
                        : mobileActionLabel("选区终点", "End of selection"),
                    onUpdate: { delta, finished in
                        if selectionDragOrigin == nil { selectionDragOrigin = point }
                        let origin = selectionDragOrigin ?? point
                        let location = CGPoint(x: origin.x + delta.width, y: origin.y + delta.height)
                        let target = geometry.desktopPoint(at: location)
                        magnifierHandle = finished ? nil : name
                        magnifierPoint = finished ? nil : target
                        if finished { selectionDragOrigin = nil }
                        if finished || delta != .zero { selectText(name, at: target) }
                    },
                    onCancelled: releaseInputState
                )
            }
            .position(x: point.x, y: point.y)
    }

    func selectionButton(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.caption.weight(.semibold))
                .lineLimit(1)
                .frame(maxWidth: .infinity, minHeight: 44)
        }
        .buttonStyle(.plain)
    }
}


private extension StreamView {
    func desktopAction<Result: Decodable & Sendable>(_ operation: String, command: MobileActionCommand = MobileActionCommand(),
                                           as type: Result.Type) async throws -> Result {
        try await RustCoreBridge.mobileAction(
            baseURL: tunnel.session_id > 0 ? "fastdesk-tunnel://\(tunnel.session_id)" : tunnel.sidecarBaseURL,
            trustToken: config.trustToken, operation: operation, payload: command, as: type
        )
    }

    func prepareMobileControls() {
        guard streamStatus?.isCoreEngine == true else { return }
        nativeDisplayID = RustCoreBridge.coreGetDisplays()?.displays?.first(where: { $0.is_primary && !$0.is_virtual })?.id
        largeScreen = peer.isWindows && options.displayMode == .superScreen
        if largeScreen { queueDisplayProfile() }
        fetchWindows()
    }

    func updateGeometry(_ value: MobileCanvasGeometry) {
        let resized = geometry.bounds.size != value.bounds.size
        geometry = value
        if resized { queueDisplayProfile() }
    }

    func queueDisplayProfile() {
        guard streamHasVideo, streamStatus?.isCoreEngine == true, peer.isWindows, !showAgent,
              currentWindow == nil, geometry.bounds.width >= 80, geometry.bounds.height >= 80,
              largeScreen || lastProfile?.hasPrefix("mobile_super:") == true || profileTask != nil else { return }
        profileRevision &+= 1
        guard profileTask == nil else { return }
        let generation = streamGeneration
        profileTask = Task {
            defer { if streamGeneration == generation { profileTask = nil } }
            while !Task.isCancelled, streamGeneration == generation, streamHasVideo, !showAgent {
                let revision = profileRevision
                do { try await Task.sleep(nanoseconds: 210_000_000) } catch { return }
                if revision != profileRevision { continue }
                let nextLarge = largeScreen
                let mode = nextLarge ? "mobile_super" : "native"
                let width = Int(geometry.bounds.width.rounded())
                let height = Int(geometry.bounds.height.rounded())
                let key = "\(mode):\(width):\(height)"
                if lastProfile == key { return }
                do {
                    let profile = try await desktopAction("display-profile", command: MobileActionCommand(
                        mode: mode, viewport_w: width, viewport_h: height, display_id: streamStatus?.active_display_id
                    ), as: MobileDisplayProfile.self)
                    guard streamGeneration == generation, !Task.isCancelled, !showAgent, currentWindow == nil else { return }
                    if revision != profileRevision { continue }
                    guard profile.ok else { throw RustBridgeError.message(mobileActionLabel("无法切换屏幕", "Display switch failed")) }
                    if nextLarge {
                        guard profile.target_display_id == "fastdesk:mobile-super",
                              let width = profile.width, let height = profile.height, let dpi = profile.dpi_percent else {
                            throw RustBridgeError.message(mobileActionLabel("电脑尚未支持自适应大字屏", "This computer does not support adaptive large text"))
                        }
                        try await RustCoreBridge.coreSetDisplay(generation: generation, displayMode: "super_screen",
                            targetDisplayId: profile.target_display_id, width: width, height: height,
                            fps: streamStatus?.target_fps ?? UInt32(options.fps), dpiPercent: dpi)
                    } else {
                        try await RustCoreBridge.coreSetDisplay(generation: generation, displayMode: "physical", targetDisplayId: nativeDisplayID,
                            width: UInt32(options.resolutionWidth), height: UInt32(options.resolutionHeight),
                            fps: streamStatus?.target_fps ?? UInt32(options.fps))
                    }
                    guard streamGeneration == generation, !Task.isCancelled else { return }
                    lastProfile = key
                    windows = []
                    fetchWindows()
                } catch {
                    guard streamGeneration == generation, !Task.isCancelled else { return }
                    if revision == profileRevision {
                        largeScreen = lastProfile?.hasPrefix("mobile_super:") == true
                        flash(error.localizedDescription)
                        return
                    }
                }
                if revision == profileRevision { return }
            }
        }
    }

    func fetchWindows(showFirst: Bool = false) {
        guard streamStatus?.isCoreEngine == true else { return }
        if !windows.isEmpty && showFirst {
            pickedWindow = windows.first
        }
        guard windowTask == nil else { return }
        let generation = streamGeneration
        let displayID = streamStatus?.active_display_id
        windowTask = Task {
            defer { if streamGeneration == generation { windowTask = nil } }
            do {
                let list = try await desktopAction("windows", command: MobileActionCommand(display_id: displayID),
                                                   as: MobileWindowList.self)
                guard !Task.isCancelled, streamGeneration == generation else { return }
                guard displayID == streamStatus?.active_display_id else { return }
                windows = list.windows.filter { $0.w > 0.005 && $0.h > 0.005 }
                if showFirst {
                    pickedWindow = windows.first
                    if windows.isEmpty { flash(mobileActionLabel("没有可选窗口", "No windows available")) }
                }
            } catch {
                if showFirst, !Task.isCancelled, streamGeneration == generation { flash(error.localizedDescription) }
            }
        }
    }

    func commitWindow(_ window: MobileWindow?) {
        guard let window else { return }
        releaseInputState()
        clearSelection()
        windowRevision &+= 1
        let revision = windowRevision
        let generation = streamGeneration
        let viewport = geometry.bounds.size
        Task {
            do {
                let result = try await desktopAction("display-profile", command: MobileActionCommand(
                    mode: "single_window", viewport_w: max(1, Int(viewport.width.rounded())),
                    viewport_h: max(1, Int(viewport.height.rounded())),
                    window_id: window.id, display_id: streamStatus?.active_display_id, activate_window: true
                ), as: MobileDisplayProfile.self)
                guard streamGeneration == generation, revision == windowRevision else { return }
                guard result.ok, let selected = result.window, selected.w > 0.005, selected.h > 0.005 else {
                    throw RustBridgeError.message(mobileActionLabel("窗口已关闭", "Window no longer available"))
                }
                currentWindow = selected
                resetZoomToken &+= 1
                UISelectionFeedbackGenerator().selectionChanged()
            } catch {
                if streamGeneration == generation, revision == windowRevision { flash(error.localizedDescription) }
            }
        }
    }

    func leaveWindow() {
        releaseInputState()
        clearSelection()
        windowRevision &+= 1
        currentWindow = nil
        resetZoomToken &+= 1
        queueDisplayProfile()
    }

    func resizePad(_ offset: CGFloat, finished: Bool) {
        if initialPadHeight == nil {
            releaseInputState()
            initialPadHeight = padHeight
        }
        let next = (initialPadHeight ?? padHeight) - offset
        padHeight = max(106, min(340, next))
        if finished {
            initialPadHeight = nil
            if next < 112 {
                padExpanded = false
                padHeight = 205
            }
        }
    }

    func padClick(_ button: UInt8, double: Bool) {
        guard canSendDesktopInput else { return }
        if pickedWindow != nil {
            if button == 1 { commitWindow(pickedWindow) } else { pickedWindow = nil }
            return
        }
        if precisionLocked, button == 1 {
            togglePrecisionLock()
            return
        }
        sendCanvasInput([.mouseButton(pressed: true, button: button), .mouseButton(pressed: false, button: button)])
        if double && button == 1 {
            selectText("word", at: inputSession.remoteCursor)
        } else if button == 1 {
            dismissSelectionAtCursor()
        }
    }

    func togglePrecisionLock() {
        guard canSendDesktopInput else { return }
        precisionLocked.toggle()
        sendCanvasInput([.mouseButton(pressed: precisionLocked, button: 1)])
        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
    }

    func handlePrecision(_ action: MobilePrecisionResult) {
        guard canSendDesktopInput else { return }
        switch action.kind {
        case .none:
            break
        case .move:
            guard action.dx != 0 || action.dy != 0 else { return }
            let size = streamPixelSize
            let limits = currentWindow?.rect ?? CGRect(x: 0, y: 0, width: 1, height: 1)
            let point = CGPoint(
                x: min(max(inputSession.remoteCursor.x + action.dx / max(1, size.width), limits.minX), limits.maxX),
                y: min(max(inputSession.remoteCursor.y + action.dy / max(1, size.height), limits.minY), limits.maxY)
            )
            let width = Int16(clamping: Int(size.width))
            let height = Int16(clamping: Int(size.height))
            sendCanvasInput([.mouseMoveAbs(x: Int16((point.x * CGFloat(width)).rounded()),
                                            y: Int16((point.y * CGFloat(height)).rounded()), refW: width, refH: height)])
            queryMagnet(at: point)
        case .tap:
            padClick(1, double: false)
        case .double:
            padClick(1, double: true)
        case .pick:
            handleWindowPicker(action)
        case .switch:
            handleWindowCarousel(action)
        case .scroll:
            scrollPad(0, action.dy)
        case .cancel:
            releaseInputState()
        }
    }

    func handleWindowPicker(_ action: MobilePrecisionResult) {
        if windows.isEmpty {
            fetchWindows(showFirst: action.finished)
            return
        }
        if windowPickerStart == nil {
            if precisionLocked { togglePrecisionLock() }
            windowPickerStart = windows.firstIndex(where: { $0.rect.contains(inputSession.remoteCursor) }) ?? 0
            resetZoomToken &+= 1
        }
        let start = windowPickerStart ?? 0
        let primary = abs(action.dx) >= abs(action.dy) ? action.dx : action.dy
        let steps = Int((primary / 48).rounded())
        let index = ((start + steps) % windows.count + windows.count) % windows.count
        let next = windows[index]
        if pickedWindow?.id != next.id {
            UISelectionFeedbackGenerator().selectionChanged()
            pickedWindow = next
        }
        if action.finished { commitWindow(next) }
    }

    func handleWindowCarousel(_ action: MobilePrecisionResult) {
        guard let currentWindow, let index = windows.firstIndex(where: { $0.id == currentWindow.id }),
              windows.count > 1 else { return }
        if precisionLocked { togglePrecisionLock() }
        let direction = action.dx < 0 ? 1 : -1
        let neighbor = windows[(index + direction + windows.count) % windows.count]
        let progress = min(abs(action.dx) * 1.85 / max(1, geometry.bounds.width), 0.96)
        if progress > 0.24, carouselProgress <= 0.24 { UISelectionFeedbackGenerator().selectionChanged() }
        carouselProgress = progress
        carouselNeighbor = neighbor
        if action.finished {
            carouselProgress = 0
            carouselNeighbor = nil
            if progress > 0.24 { commitWindow(neighbor) }
        }
    }

    func scrollPad(_ horizontal: CGFloat, _ vertical: CGFloat) {
        guard canSendDesktopInput else { return }
        inputSession.scrollRemainder.x += horizontal * 2.6
        inputSession.scrollRemainder.y += vertical * 2.6
        let h = Int16(clamping: Int(inputSession.scrollRemainder.x))
        let v = Int16(clamping: Int(inputSession.scrollRemainder.y))
        guard h != 0 || v != 0 else { return }
        inputSession.scrollRemainder.x -= CGFloat(h)
        inputSession.scrollRemainder.y -= CGFloat(v)
        sendCanvasInput([.highResScroll(deltaV: v, deltaH: h)])
    }

    func queryMagnet(at point: CGPoint) {
        let time = ProcessInfo.processInfo.systemUptime
        guard streamStatus?.isCoreEngine == true, hitTask == nil, time - inputSession.lastHitQuery > 0.14 else { return }
        inputSession.lastHitQuery = time
        let generation = streamGeneration
        hitTask = Task {
            defer { if streamGeneration == generation { hitTask = nil } }
            let result = try? await desktopAction("ui-hit", command: MobileActionCommand(
                display_id: streamStatus?.active_display_id, x: point.x, y: point.y
            ), as: MobileTarget.self)
            guard streamGeneration == generation, !Task.isCancelled else { return }
            let role = result?.role.lowercased() ?? ""
            magnet = ["edit", "text", "input", "button", "link", "menuitem", "checkbox"].contains { role.contains($0) }
        }
    }

    func handleDesktopTap(_ point: CGPoint, _ double: Bool, _ claimed: Bool) {
        if pickingAnchor {
            agentAnchor = point
            pickingAnchor = false
            UISelectionFeedbackGenerator().selectionChanged()
            return
        }
        guard !claimed, canSendDesktopInput else { return }
        if options.touchMode == .directTouch { inputSession.remoteCursor = point }
        if let window = pickedWindow {
            if window.rect.contains(point) { commitWindow(window) } else { pickedWindow = nil }
        } else if double {
            selectText("word", at: inputSession.remoteCursor)
        } else {
            dismissSelectionAtCursor()
        }
    }

    func dismissSelectionAtCursor() {
        if let selection, !selection.rect.contains(inputSession.remoteCursor) {
            clearSelection()
        }
    }

    func clearSelection() {
        guard selection != nil || selectionTask != nil else { return }
        selection = nil
        magnifierPoint = nil
        magnifierHandle = nil
        selectText("clear")
    }

    func selectText(_ action: String, at point: CGPoint? = nil) {
        guard streamHasVideo, !agent.controlsDesktop else { return }
        selectionRevision &+= 1
        let revision = selectionRevision
        let prior = selectionTask
        let generation = streamGeneration
        selectionTask = Task {
            await prior?.value
            guard selectionRevision == revision, streamGeneration == generation, !Task.isCancelled else { return }
            defer { if selectionRevision == revision { selectionTask = nil } }
            do {
                let result = try await desktopAction("text-selection", command: MobileActionCommand(
                    action: action, display_id: streamStatus?.active_display_id, x: point?.x, y: point?.y
                ), as: MobileSelectionResponse.self)
                guard selectionRevision == revision, streamGeneration == generation, !Task.isCancelled else { return }
                if action == "copy" || action == "cut" {
                    if let text = result.text, !text.isEmpty {
                        UIPasteboard.general.string = text
                    } else {
                        let clipboard = try await RustCoreBridge.getClipboard(baseURL: tunnel.sidecarBaseURL,
                                                                              trustToken: config.trustToken, sinceSha: "")
                        guard selectionRevision == revision, streamGeneration == generation else { return }
                        if let text = clipboard.payload?.text, !text.isEmpty { UIPasteboard.general.string = text }
                    }
                    if action == "cut" { selection = nil }
                } else if action != "clear" {
                    if let updated = result.selection {
                        if selection != updated { UISelectionFeedbackGenerator().selectionChanged() }
                        selection = updated
                    } else if action == "word" || action == "all" {
                        selection = nil
                    }
                }
            } catch {
                guard selectionRevision == revision, streamGeneration == generation, !Task.isCancelled else { return }
                if action == "copy" || action == "cut" || action == "all" { flash(error.localizedDescription) }
            }
        }
    }

    func resetAgentUI() {
        showAgent = false
        agentPrompt = ""
        agentQuote = nil
        agentAnchor = nil
        pickingAnchor = false
        voice.cancel()
        voicePressed = false
    }

    func openAgent(quote: String? = nil) {
        guard streamHasVideo, agent.isAvailable else { return }
        releaseInputState()
        systemKeyboardActive = false
        immersive = false
        showAgent = true
        if let quote { agentQuote = quote }
    }

    func closeAgent() {
        releaseInputState()
        showAgent = false
        queueDisplayProfile()
    }

    func submitAgentPrompt() {
        let prompt = agentPrompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !prompt.isEmpty, streamHasVideo, agent.isAvailable, !agent.busy, !agent.controlsDesktop,
              agent.response?.state != .thinking else { return }
        agentPrompt = ""
        releaseInputState()
        agent.ask(prompt, quote: agentQuote, anchor: agentAnchor)
    }

    func startAgent() {
        closeAgent()
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        agent.perform("start")
    }

    func pauseAgentForTouch() {
        guard agent.controlsDesktop else { return }
        releaseInputState()
        agent.pauseForTouch()
    }

    func resolveAgentConfirmation(_ action: String) {
        releaseInputState()
        agent.perform(action)
    }

    func beginVoiceInput() {
        guard streamHasVideo, agent.isAvailable, !agent.controlsDesktop else { return }
        releaseInputState()
        voice.start(onError: flash) { text in
            agentQuote = nil
            openAgent()
            agentPrompt = text
        }
    }

    func rotateScreen() {
        releaseInputState()
        guard let scene = inputSession.canvas?.window?.windowScene else { return }
        let orientation: UIInterfaceOrientationMask = scene.interfaceOrientation.isLandscape ? .portrait : .landscape
        scene.requestGeometryUpdate(.iOS(interfaceOrientations: orientation)) { _ in
            Task { @MainActor in
                flash(mobileActionLabel("旋转不可用，请检查系统方向锁定", "Rotation is unavailable. Check orientation lock."))
            }
        }
    }
}
