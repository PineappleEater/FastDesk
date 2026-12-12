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

// MARK: - Full UITextField Native IME Responder (Pinyin / Shuangpin / Dictation / 3rd-Party IME + Hardware Intercept)

private final class RemoteNativeTextField: UITextField, UITextFieldDelegate {
    var isMacHost: Bool = false
    var capsLockAsEsc: Bool = true
    var swapCmdCtrlOnWindows: Bool = true

    var onCommittedText: ((String) -> Void)?
    var onSoftBackspace: (() -> Void)?
    var onSoftReturn: (() -> Void)?
    var onHardwareEvents: (([DecodedInputEvent]) -> Void)?
    var onDidResign: (() -> Void)?

    private var isResettingSentinel: Bool = false
    private var interceptedKeys: [UIKeyboardHIDUsage: HardwareKeyMapper.MappedKey] = [:]
    private var interceptedModifierMask: UInt8 = 0
    private var syntheticModifiersForKey: [UIKeyboardHIDUsage: UInt8] = [:]

    override init(frame: CGRect) {
        super.init(frame: frame)
        delegate = self
        autocorrectionType = .no
        autocapitalizationType = .none
        spellCheckingType = .no
        smartQuotesType = .no
        smartDashesType = .no
        smartInsertDeleteType = .no
        keyboardAppearance = .dark
        returnKeyType = .default
        enablesReturnKeyAutomatically = false
        tintColor = .clear
        textColor = .clear
        backgroundColor = .clear
        addTarget(self, action: #selector(editingDidChange), for: .editingChanged)
        resetSentinel()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    func resetSentinel() {
        isResettingSentinel = true
        text = " "
        moveCaretToEnd()
        isResettingSentinel = false
    }

    private func moveCaretToEnd() {
        let end = endOfDocument
        selectedTextRange = textRange(from: end, to: end)
    }

    override func becomeFirstResponder() -> Bool {
        let ok = super.becomeFirstResponder()
        if ok {
            resetSentinel()
        }
        return ok
    }

    override func resignFirstResponder() -> Bool {
        releaseInterceptedKeys()
        let ok = super.resignFirstResponder()
        if ok {
            onDidResign?()
        }
        return ok
    }

    override func deleteBackward() {
        // While IME composition is active (e.g. Pinyin syllables), let UIKit edit the marked text.
        if markedTextRange != nil {
            super.deleteBackward()
            return
        }
        let current = text ?? ""
        if current.isEmpty {
            onSoftBackspace?()
            resetSentinel()
            return
        }
        // If caret somehow sits before the sentinel space, send backspace directly without double-firing.
        if let sel = selectedTextRange, sel.isEmpty, sel.start == beginningOfDocument {
            onSoftBackspace?()
            moveCaretToEnd()
            return
        }
        // Normal path: super deletes the sentinel space -> editingDidChange fires with empty text -> 1 Backspace.
        super.deleteBackward()
    }

    @objc private func editingDidChange() {
        guard !isResettingSentinel else { return }
        // CRITICAL: Never commit partial Pinyin / Shuangpin / Japanese composition!
        if markedTextRange != nil {
            return
        }
        let current = text ?? ""
        if current.isEmpty {
            onSoftBackspace?()
            resetSentinel()
            return
        }
        if current == " " {
            moveCaretToEnd()
            return
        }
        let committed: String = current.hasPrefix(" ") ? String(current.dropFirst()) : current
        resetSentinel()
        if !committed.isEmpty {
            onCommittedText?(committed)
        }
    }

    // MARK: UITextFieldDelegate

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        // If composing in Pinyin/Japanese IME, let Return confirm raw composition text.
        if textField.markedTextRange != nil {
            return true
        }
        onSoftReturn?()
        return false
    }

    // MARK: Hardware Keyboard Interception Inside Active IME TextField

    private func releaseInterceptedKeys() {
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
    let textField = RemoteNativeTextField(frame: CGRect(x: 0, y: 0, width: 1, height: 1))
    let accessoryBar: RemoteAccessoryToolbarView

    var wantsSystemKeyboard: Bool = false
    var allowHardwareFocus: Bool = true

    init(isMacHost: Bool) {
        self.accessoryBar = RemoteAccessoryToolbarView(isMacHost: isMacHost)
        super.init(frame: CGRect(x: 0, y: 0, width: 1, height: 1))
        backgroundColor = .clear
        isUserInteractionEnabled = false

        hardwareCatcher.frame = CGRect(x: 0, y: 0, width: 1, height: 1)
        addSubview(hardwareCatcher)

        textField.inputAccessoryView = accessoryBar
        textField.alpha = 0.01
        addSubview(textField)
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

    var onCommittedText: (String) -> Void
    var onSoftKey: (_ vk: Int16, _ extended: Bool) -> Void
    var onHardwareEvents: ([DecodedInputEvent]) -> Void

    func makeUIView(context: Context) -> RemoteKeyboardHostView {
        let host = RemoteKeyboardHostView(isMacHost: isMacHost)
        wireCallbacks(host)
        return host
    }

    func updateUIView(_ uiView: RemoteKeyboardHostView, context: Context) {
        wireCallbacks(uiView)
        uiView.wantsSystemKeyboard = isSystemKeyboardActive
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
        host.textField.onSoftBackspace = {
            onSoftKey(0x08, false)
        }
        host.textField.onSoftReturn = {
            onSoftKey(0x0D, false)
        }
        host.textField.onDidResign = {
            DispatchQueue.main.async {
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
            DispatchQueue.main.async {
                stickyModifiers = next
            }
        }
        host.accessoryBar.onDismissKeyboard = {
            DispatchQueue.main.async {
                isSystemKeyboardActive = false
            }
        }
    }
}

// MARK: - Main Remote Desktop StreamView

struct StreamView: View {
    let peer: PeerDevice
    let tunnel: TunnelConnectionInfo
    let config: WorkspaceConfig
    let onDisconnect: () -> Void

    @Environment(\.scenePhase) private var scenePhase

    @State private var options = StreamSessionOptions()
    @State private var currentZoom: CGFloat = 1.0
    @State private var resetZoomToken: Int = 0
    @State private var systemKeyboardActive: Bool = false
    @State private var keyboardHeight: CGFloat = 0
    @State private var focusTriggerToken: Int = 0

    @State private var stickyModifiers = StickyModifierStates()
    @State private var heldMouseStickyMask: UInt8 = 0

    // UU-style edge-snapping floating ball state
    @State private var orbEdgeRight: Bool = true
    @State private var orbYRatio: CGFloat = 0.62
    @State private var orbDragOffset: CGSize = .zero
    @State private var isDraggingOrb: Bool = false
    @State private var isFloatingMenuOpen: Bool = false
    @State private var isOrbIdleDimmed: Bool = false
    @State private var orbIdleTask: Task<Void, Never>?

    @State private var showControlCenter: Bool = false
    @State private var showTerminal: Bool = false
    @State private var showFiles: Bool = false
    @State private var showClipboard: Bool = false
    @State private var toastMessage: String?

    @State private var streamStatus: StreamStatusModel?
    @State private var streamRetryToken: Int = 0

    private let orbSize: CGFloat = 44

    private var anyModalSheetPresented: Bool {
        showControlCenter || showTerminal || showFiles || showClipboard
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
        case "campus": return rtt > 0 ? "校园直连 \(rtt)ms" : "校园直连"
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
        ZStack {
            Color.black.ignoresSafeArea()

            // Native iOS/iPadOS IME responder + docked PC accessory strip + hardware keyboard catcher
            RemoteNativeKeyboardBridge(
                isSystemKeyboardActive: $systemKeyboardActive,
                stickyModifiers: $stickyModifiers,
                isMacHost: peer.isMacOS,
                capsLockAsEsc: options.capsLockAsEsc,
                swapCmdCtrlOnWindows: options.swapCmdCtrlOnWindows,
                allowHardwareFocus: !anyModalSheetPresented,
                focusTriggerToken: focusTriggerToken,
                onCommittedText: { text in
                    handleCommittedNativeText(text)
                },
                onSoftKey: { vk, extended in
                    sendSoftKey(vk: vk, extended: extended)
                },
                onHardwareEvents: { events in
                    RustCoreBridge.sendStreamInput(events)
                }
            )
            .frame(width: 1, height: 1)
            .opacity(0.01)

            // Full-bleed video stream + indirect pointer + direct/trackpad touch + 3-finger tap
            MetalVideoCanvas(
                touchMode: options.touchMode,
                streamSize: CGSize(
                    width: Int(streamStatus?.width ?? 0) > 0 ? Int(streamStatus?.width ?? 0) : options.resolutionWidth,
                    height: Int(streamStatus?.height ?? 0) > 0 ? Int(streamStatus?.height ?? 0) : options.resolutionHeight
                ),
                dragLock: options.dragLock,
                resetZoomToken: resetZoomToken,
                keyboardHeight: systemKeyboardActive ? keyboardHeight : 0,
                onInputEvents: { events in
                    handleCanvasInputEvents(events)
                },
                onZoomChanged: { zoom in
                    currentZoom = zoom
                },
                onThreeFingerTap: {
                    toggleNativeKeyboard()
                },
                dismissOverlayMenuIfOpen: {
                    collapseFloatingMenuIfOpen()
                }
            )
            .ignoresSafeArea()

            if (streamStatus?.frames_received ?? 0) == 0 {
                streamLoadingOverlay
            }

            // Optional Top HUD, Lock Screen Unlock Banner, Reset-Zoom Pill & Toasts
            VStack(spacing: 6) {
                if options.showTopHUD {
                    topOverlayBar
                        .transition(.move(edge: .top).combined(with: .opacity))
                } else if currentZoom > 1.02 {
                    HStack {
                        Spacer()
                        Button {
                            resetZoomToken += 1
                            flash("已重置画面缩放")
                        } label: {
                            HStack(spacing: 4) {
                                Image(systemName: "arrow.down.right.and.arrow.up.left")
                                    .font(.system(size: 10, weight: .semibold))
                                Text(String(format: "%.1f× 复位", currentZoom))
                                    .font(.caption2.weight(.semibold))
                            }
                            .foregroundColor(.white)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .background(.ultraThinMaterial, in: Capsule())
                            .overlay(Capsule().strokeBorder(.white.opacity(0.22), lineWidth: 0.6))
                        }
                    }
                    .padding(.horizontal, 14)
                    .padding(.top, 8)
                }

                if peer.isWindows, streamStatus?.desktop_state == "lock_screen" {
                    Button {
                        quickUnlockFromHUD()
                    } label: {
                        HStack(spacing: 6) {
                            Image(systemName: "lock.open.fill")
                                .font(.caption2.weight(.bold))
                            Text("检测到锁屏 · 点此一键免密解锁")
                                .font(.caption2.weight(.semibold))
                        }
                        .foregroundColor(.white)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(Color.orange.opacity(0.92), in: Capsule())
                        .shadow(color: .black.opacity(0.25), radius: 8, y: 3)
                    }
                    .padding(.top, options.showTopHUD ? 2 : 8)
                }

                if let toastMessage {
                    Text(toastMessage)
                        .font(.caption.weight(.medium))
                        .foregroundColor(.white)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(.black.opacity(0.75), in: Capsule())
                        .padding(.top, 4)
                        .transition(.opacity)
                }

                Spacer()
            }

            // UU-style draggable edge-snapping floating orb + expandable frosted quick bar
            floatingOrbOverlay
        }
        .statusBarHidden(!options.showTopHUD)
        .onAppear {
            scheduleOrbIdleDim()
        }
        .task(id: streamRetryToken) {
            startLiveStream()
        }
        .task {
            while !Task.isCancelled {
                streamStatus = RustCoreBridge.streamStatus()
                try? await Task.sleep(nanoseconds: 500_000_000)
            }
        }
        .onDisappear {
            orbIdleTask?.cancel()
            orbIdleTask = nil
            RustCoreBridge.stopStream()
        }
        .onChange(of: anyModalSheetPresented) { presented in
            if presented {
                systemKeyboardActive = false
                collapseFloatingMenuIfOpen()
            } else {
                focusTriggerToken &+= 1
            }
        }
        .onChange(of: scenePhase) { phase in
            if phase == .active {
                focusTriggerToken &+= 1
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) { notif in
            updateKeyboardHeight(from: notif)
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in
            keyboardHeight = 0
        }
        .sheet(isPresented: $showControlCenter) {
            ControlCenterSheet(
                hostName: peer.hostname,
                hostOS: peer.os,
                peerEndpointId: peer.endpoint_id,
                linkBadge: liveLinkBadgeText,
                isCoreEngine: streamStatus?.isCoreEngine ?? false,
                sidecarBaseURL: tunnel.sidecarBaseURL,
                trustToken: config.trustToken,
                options: $options,
                onDisconnect: onDisconnect,
                onSendShortcut: { name in
                    sendShortcut(name, label: name.uppercased())
                },
                onRequestStreamRestart: {
                    streamRetryToken += 1
                }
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
                trustToken: config.trustToken
            )
        }
    }

    // MARK: - UU-Style Edge-Snapping Floating Ball & Quick Bar

    private var floatingOrbOverlay: some View {
        GeometryReader { geo in
            let safeTop = max(geo.safeAreaInsets.top, 10) + 28
            let activeKb = systemKeyboardActive ? keyboardHeight : 0
            let safeBottom = max(safeTop + 40, geo.size.height - max(geo.safeAreaInsets.bottom, 12) - activeKb - 28)
            let edgeInset: CGFloat = 10
            let leftSafe = max(geo.safeAreaInsets.leading, 0) + edgeInset
            let rightSafe = geo.size.width - max(geo.safeAreaInsets.trailing, 0) - edgeInset
            let minX = leftSafe + orbSize * 0.5
            let maxX = rightSafe - orbSize * 0.5

            let baseX = orbEdgeRight ? maxX : minX
            let baseY = min(max(safeTop + (safeBottom - safeTop) * orbYRatio, safeTop), safeBottom)
            let liveX = min(max(baseX + orbDragOffset.width, minX), maxX)
            let liveY = min(max(baseY + orbDragOffset.height, safeTop), safeBottom)
            let maxMenuWidth = max(180, rightSafe - leftSafe - orbSize - 10)
            let barWidth = min(maxMenuWidth, estimatedQuickBarWidth)
            let rawMenuX = orbEdgeRight
                ? (liveX - orbSize * 0.5 - 8 - barWidth * 0.5)
                : (liveX + orbSize * 0.5 + 8 + barWidth * 0.5)
            let menuCenterX = min(max(rawMenuX, leftSafe + barWidth * 0.5), rightSafe - barWidth * 0.5)

            ZStack(alignment: .topLeading) {
                if isFloatingMenuOpen {
                    QuickMenuDismissBackdrop {
                        collapseFloatingMenuIfOpen()
                    }
                    .ignoresSafeArea()

                    floatingQuickBar(width: barWidth)
                        .position(x: menuCenterX, y: liveY)
                        .transition(.scale(scale: 0.88, anchor: orbEdgeRight ? .trailing : .leading).combined(with: .opacity))
                }

                floatingOrbButton
                    .position(x: liveX, y: liveY)
                    .gesture(
                        DragGesture(minimumDistance: 4)
                            .onChanged { value in
                                if !isDraggingOrb {
                                    isDraggingOrb = true
                                    wakeOrb()
                                    if isFloatingMenuOpen {
                                        withAnimation(.easeOut(duration: 0.16)) {
                                            isFloatingMenuOpen = false
                                        }
                                    }
                                }
                                orbDragOffset = value.translation
                            }
                            .onEnded { value in
                                let finalX = baseX + value.translation.width
                                let finalY = min(max(baseY + value.translation.height, safeTop), safeBottom)
                                let nextRight = finalX >= geo.size.width * 0.5
                                let span = max(safeBottom - safeTop, 1)
                                let nextRatio = min(max((finalY - safeTop) / span, 0), 1)
                                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                                withAnimation(.spring(response: 0.32, dampingFraction: 0.78)) {
                                    orbEdgeRight = nextRight
                                    orbYRatio = nextRatio
                                    orbDragOffset = .zero
                                    isDraggingOrb = false
                                }
                                scheduleOrbIdleDim()
                            }
                    )
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private var estimatedQuickBarWidth: CGFloat {
        var count: CGFloat = 8 // 键盘, 触控/指针, 终端, 文件, 剪贴板, 控制, 顶栏, 断开
        if options.touchMode == .trackpadRelative { count += 1 }
        if peer.isWindows { count += 1 }
        return count * 42 + max(0, count - 1) * 4 + 16
    }

    private var floatingOrbButton: some View {
        Button {
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            wakeOrb()
            withAnimation(.spring(response: 0.30, dampingFraction: 0.82)) {
                isFloatingMenuOpen.toggle()
            }
            if !isFloatingMenuOpen {
                scheduleOrbIdleDim()
            }
        } label: {
            ZStack(alignment: .topTrailing) {
                ZStack {
                    Circle()
                        .fill(Color.black.opacity(0.42))
                    Circle()
                        .fill(.ultraThinMaterial)
                    Image(systemName: isFloatingMenuOpen ? "xmark" : "slider.horizontal.3")
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundColor(.white)
                }
                .frame(width: orbSize, height: orbSize)
                .overlay(
                    Circle()
                        .strokeBorder(
                            LinearGradient(
                                colors: [.white.opacity(0.48), .white.opacity(0.12)],
                                startPoint: .top,
                                endPoint: .bottom
                            ),
                            lineWidth: 0.85
                        )
                )
                .shadow(color: .black.opacity(0.42), radius: 12, y: 4)

                // Live link-status indicator dot (green LAN / blue P2P / amber Relay)
                Circle()
                    .fill(liveLinkBadgeColor)
                    .frame(width: 9, height: 9)
                    .overlay(
                        Circle()
                            .stroke(Color.black.opacity(0.75), lineWidth: 1.5)
                    )
                    .offset(x: -1, y: 1)
            }
        }
        .buttonStyle(.plain)
        .opacity((isOrbIdleDimmed && !isFloatingMenuOpen && !isDraggingOrb) ? 0.48 : 1.0)
        .animation(.easeInOut(duration: 0.3), value: isOrbIdleDimmed)
        .accessibilityLabel("快捷菜单悬浮球")
    }

    private func floatingQuickBar(width: CGFloat) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 4) {
                quickBarItem(
                    icon: "keyboard",
                    label: "键盘",
                    highlighted: systemKeyboardActive
                ) {
                    toggleNativeKeyboard()
                    collapseFloatingMenuIfOpen()
                }

                quickBarItem(
                    icon: options.touchMode == .directTouch ? "hand.point.up.left" : "computermouse",
                    label: options.touchMode == .directTouch ? "触控" : "指针",
                    highlighted: options.touchMode == .trackpadRelative
                ) {
                    if options.touchMode == .directTouch {
                        options.touchMode = .trackpadRelative
                        flash("已切换为指针模式")
                    } else {
                        options.touchMode = .directTouch
                        options.dragLock = false
                        flash("已切换为直接触控")
                    }
                }

                if options.touchMode == .trackpadRelative {
                    quickBarItem(
                        icon: options.dragLock ? "hand.tap.fill" : "hand.tap",
                        label: "拖拽",
                        highlighted: options.dragLock
                    ) {
                        options.dragLock.toggle()
                        flash(options.dragLock ? "拖拽锁定已开启" : "拖拽锁定已关闭")
                    }
                }

                quickBarItem(
                    icon: "terminal",
                    label: "终端",
                    tint: Color.green.opacity(0.32)
                ) {
                    collapseFloatingMenuIfOpen()
                    showTerminal = true
                }

                if peer.isWindows {
                    quickBarItem(
                        icon: options.privacyScreen ? "eye.slash.fill" : "eye.slash",
                        label: "防窥",
                        highlighted: options.privacyScreen
                    ) {
                        togglePrivacyFromQuickBar()
                    }
                }

                quickBarItem(icon: "folder", label: "文件") {
                    collapseFloatingMenuIfOpen()
                    showFiles = true
                }

                quickBarItem(icon: "doc.on.clipboard", label: "剪贴板") {
                    collapseFloatingMenuIfOpen()
                    showClipboard = true
                }

                quickBarItem(icon: "slider.horizontal.3", label: "控制") {
                    collapseFloatingMenuIfOpen()
                    showControlCenter = true
                }

                quickBarItem(
                    icon: "rectangle.topthird.inset.filled",
                    label: "顶栏",
                    highlighted: options.showTopHUD
                ) {
                    withAnimation(.easeInOut(duration: 0.2)) {
                        options.showTopHUD.toggle()
                    }
                }

                quickBarItem(
                    icon: "power",
                    label: "断开",
                    tint: Color.red.opacity(0.32),
                    foreground: Color(red: 1.0, green: 0.45, blue: 0.42)
                ) {
                    collapseFloatingMenuIfOpen()
                    onDisconnect()
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
        }
        .frame(width: width)
        .background(Color.black.opacity(0.45), in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 18, style: .continuous)
                .strokeBorder(
                    LinearGradient(
                        colors: [.white.opacity(0.42), .white.opacity(0.10)],
                        startPoint: .top,
                        endPoint: .bottom
                    ),
                    lineWidth: 0.75
                )
        )
        .shadow(color: .black.opacity(0.38), radius: 18, y: 6)
    }

    private func quickBarItem(
        icon: String,
        label: String,
        highlighted: Bool = false,
        tint: Color? = nil,
        foreground: Color = .white,
        action: @escaping () -> Void
    ) -> some View {
        Button {
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            action()
        } label: {
            VStack(spacing: 3) {
                Image(systemName: icon)
                    .font(.system(size: 13.5, weight: .semibold))
                Text(label)
                    .font(.system(size: 9.5, weight: .medium))
                    .lineLimit(1)
            }
            .foregroundColor(foreground)
            .frame(width: 42, height: 40)
            .background(
                highlighted
                    ? Color.accentColor.opacity(0.88)
                    : (tint ?? Color.white.opacity(0.10)),
                in: RoundedRectangle(cornerRadius: 11, style: .continuous)
            )
        }
        .buttonStyle(.plain)
    }

    private func wakeOrb() {
        orbIdleTask?.cancel()
        orbIdleTask = nil
        isOrbIdleDimmed = false
    }

    private func scheduleOrbIdleDim() {
        orbIdleTask?.cancel()
        orbIdleTask = Task {
            try? await Task.sleep(nanoseconds: 3_000_000_000)
            guard !Task.isCancelled else { return }
            await MainActor.run {
                if !isFloatingMenuOpen && !isDraggingOrb {
                    isOrbIdleDimmed = true
                }
            }
        }
    }

    @discardableResult
    private func collapseFloatingMenuIfOpen() -> Bool {
        guard isFloatingMenuOpen else { return false }
        withAnimation(.spring(response: 0.25, dampingFraction: 0.85)) {
            isFloatingMenuOpen = false
        }
        scheduleOrbIdleDim()
        return true
    }

    // MARK: - Top Overlay HUD (Optional, Controlled via options.showTopHUD)

    private var topOverlayBar: some View {
        HStack(spacing: 8) {
            Button {
                onDisconnect()
            } label: {
                Image(systemName: "xmark")
                    .font(.caption.weight(.bold))
                    .frame(width: 28, height: 28)
                    .background(.white.opacity(0.14), in: Circle())
            }

            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 5) {
                    Text(peer.hostname)
                        .font(.caption.weight(.semibold))
                        .lineLimit(1)

                    if let engineLabel = streamStatus?.engineBadgeLabel, !engineLabel.isEmpty {
                        Text(engineLabel)
                            .font(.system(size: 9, weight: .bold))
                            .padding(.horizontal, 5)
                            .padding(.vertical, 2)
                            .background(
                                (streamStatus?.isCoreEngine == true ? Color.indigo : Color.gray).opacity(0.9),
                                in: Capsule()
                            )
                    }

                    Text(liveLinkBadgeText)
                        .font(.system(size: 9, weight: .semibold))
                        .padding(.horizontal, 5)
                        .padding(.vertical, 2)
                        .background(liveLinkBadgeColor.opacity(0.85), in: Capsule())
                }
                Text(hudTelemetryText)
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundColor(.white.opacity(0.72))
                    .lineLimit(1)
            }

            Spacer(minLength: 4)

            if currentZoom > 1.02 {
                Button {
                    resetZoomToken += 1
                    flash("已重置画面缩放")
                } label: {
                    Text(String(format: "%.1f×", currentZoom))
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 5)
                        .background(.white.opacity(0.16), in: Capsule())
                }
            }

            Button {
                showTerminal = true
            } label: {
                Image(systemName: "terminal")
                    .font(.caption.weight(.semibold))
                    .frame(width: 28, height: 28)
                    .background(Color.green.opacity(0.28), in: Circle())
            }

            Button {
                showFiles = true
            } label: {
                Image(systemName: "folder")
                    .font(.caption.weight(.semibold))
                    .frame(width: 28, height: 28)
                    .background(.white.opacity(0.12), in: Circle())
            }

            Button {
                showClipboard = true
            } label: {
                Image(systemName: "doc.on.clipboard")
                    .font(.caption.weight(.semibold))
                    .frame(width: 28, height: 28)
                    .background(.white.opacity(0.12), in: Circle())
            }

            Button {
                showControlCenter = true
            } label: {
                Image(systemName: "slider.horizontal.3")
                    .font(.caption.weight(.semibold))
                    .frame(width: 28, height: 28)
                    .background(Color.accentColor.opacity(0.85), in: Circle())
            }

            Button {
                withAnimation(.easeOut(duration: 0.2)) { options.showTopHUD = false }
            } label: {
                Image(systemName: "chevron.up")
                    .font(.caption2.weight(.bold))
                    .frame(width: 24, height: 24)
                    .background(.white.opacity(0.1), in: Circle())
            }
        }
        .foregroundColor(.white)
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(.ultraThinMaterial, in: Capsule())
        .overlay(
            Capsule()
                .strokeBorder(
                    LinearGradient(
                        colors: [.white.opacity(0.45), .white.opacity(0.08)],
                        startPoint: .top,
                        endPoint: .bottom
                    ),
                    lineWidth: 0.75
                )
        )
        .shadow(color: .black.opacity(0.32), radius: 16, y: 6)
        .padding(.horizontal, 10)
        .padding(.top, 6)
    }

    private var hudTelemetryText: String {
        let w = Int(streamStatus?.width ?? 0) > 0 ? Int(streamStatus?.width ?? 0) : options.resolutionWidth
        let h = Int(streamStatus?.height ?? 0) > 0 ? Int(streamStatus?.height ?? 0) : options.resolutionHeight
        let codec = streamStatus?.codec ?? (options.chroma444 ? "HEVC 10-bit 4:4:4" : "HEVC 4:2:0")
        if let fps = streamStatus?.live_fps, fps > 0.5 {
            let mbps = streamStatus?.bitrate_mbps ?? 0
            return String(format: "%d×%d · %.0f fps · %.1f Mbps · %@", w, h, fps, mbps, codec)
        }
        return "\(w)×\(h) · \(options.fps)Hz · \(codec)"
    }

    private var streamLoadingOverlay: some View {
        VStack(spacing: 12) {
            if streamStatus?.stage == "error" {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.title2)
                    .foregroundColor(.orange)
                Text(streamStatus?.status_text ?? "视频流连接失败")
                    .font(.subheadline.weight(.medium))
                    .foregroundColor(.white)
                    .multilineTextAlignment(.center)
                HStack(spacing: 12) {
                    Button("重试连接") {
                        streamRetryToken += 1
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)

                    Button("打开终端") {
                        showTerminal = true
                    }
                    .buttonStyle(.bordered)
                    .tint(.green)
                    .controlSize(.small)

                    Button("返回") {
                        onDisconnect()
                    }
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
        withAnimation(.easeInOut(duration: 0.2)) {
            systemKeyboardActive.toggle()
        }
        if !systemKeyboardActive {
            stickyModifiers.clearAll()
        }
    }

    private func updateKeyboardHeight(from notification: Notification) {
        guard let endFrame = notification.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else {
            return
        }
        let screenBounds = UIScreen.main.bounds
        // Ignore iPad floating/undocked mini keyboards that don't span the bottom edge
        if endFrame.width < screenBounds.width * 0.75 && endFrame.maxY < screenBounds.height - 20 {
            keyboardHeight = 0
            return
        }
        let overlap = max(0, screenBounds.height - endFrame.minY)
        keyboardHeight = overlap
    }

    private func handleCommittedNativeText(_ text: String) {
        guard !text.isEmpty else { return }
        let stickyMask = stickyModifiers.activeMask
        let hasNonASCII = text.unicodeScalars.contains { !$0.isASCII }

        // Route CJK/Unicode IME or multi-character swipe/dictation commits via /v1/input/text
        if hasNonASCII || (text.count > 1 && stickyMask == 0) {
            sendUnicodeText(text)
            return
        }

        // Fast ASCII VK path combined with any active sticky modifiers
        var mapped: [(vk: Int16, modifiers: UInt8)] = []
        mapped.reserveCapacity(text.unicodeScalars.count)
        for scalar in text.unicodeScalars {
            guard let pair = HardwareKeyMapper.mapAsciiScalar(scalar) else {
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
            RustCoreBridge.sendStreamInput(events)
        }
        if stickyMask != 0 {
            _ = stickyModifiers.consumeOneShots()
        }
    }

    private func sendSoftKey(vk: Int16, extended: Bool) {
        let stickyMask = stickyModifiers.activeMask
        let events = HardwareKeyMapper.wrapKeyPress(vk: vk, extended: extended, modifiers: stickyMask)
        RustCoreBridge.sendStreamInput(events)
        if stickyMask != 0 {
            _ = stickyModifiers.consumeOneShots()
        }
    }

    private func sendUnicodeText(_ text: String) {
        let baseURL = tunnel.sidecarBaseURL
        let token = config.trustToken
        Task.detached(priority: .userInitiated) {
            _ = try? await RustCoreBridge.sidecarInputText(
                baseURL: baseURL,
                trustToken: token,
                text: text
            )
        }
    }

    private func handleCanvasInputEvents(_ events: [DecodedInputEvent]) {
        let stickyMask = stickyModifiers.activeMask
        guard stickyMask != 0 || heldMouseStickyMask != 0 else {
            RustCoreBridge.sendStreamInput(events)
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

        RustCoreBridge.sendStreamInput(output)
        if consumedClick {
            _ = stickyModifiers.consumeOneShots()
        }
    }

    // MARK: - Native FastDesk Core Stream Launch (with automatic Apollo fallback)

    private func startLiveStream() {
        let fallbackMoonlight = StreamStartRequestModel(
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
        let savedUnlockPw = peer.isWindows ? KeychainPasswordStore.load(for: peer.endpoint_id) : nil

        let coreReq = CoreStreamStartRequestModel(
            passphrase: config.passphrase,
            peer_endpoint_id: peer.endpoint_id,
            direct_addrs: peer.direct_addrs,
            relay_url: effectiveRelay,
            invite_code: trimmedInvite.isEmpty ? nil : trimmedInvite,
            secret_key_hex: nil,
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

        do {
            _ = try RustCoreBridge.coreStartStream(coreReq)
        } catch {
            do {
                _ = try RustCoreBridge.startStream(fallbackMoonlight)
            } catch {
                flash("启动串流失败: \(error.localizedDescription)")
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
        RustCoreBridge.sendStreamInput(evs)
        flash("已发送 \(label)")
    }

    private func flash(_ text: String) {
        withAnimation { toastMessage = text }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.8) {
            if toastMessage == text {
                withAnimation { toastMessage = nil }
            }
        }
    }
}

/// Full-screen transparent UIKit touch/scroll-swallowing backdrop shown beneath the expanded
/// floating quick bar so tapping, pressing+dragging, long-pressing, or trackpad-scrolling
/// outside the menu only dismisses the quick bar with zero input leaking to the remote canvas.
private struct QuickMenuDismissBackdrop: UIViewRepresentable {
    var onDismiss: () -> Void

    func makeUIView(context: Context) -> QuickMenuDismissUIView {
        let view = QuickMenuDismissUIView(frame: .zero)
        view.onDismiss = onDismiss
        return view
    }

    func updateUIView(_ uiView: QuickMenuDismissUIView, context: Context) {
        uiView.onDismiss = onDismiss
    }
}

private final class QuickMenuDismissUIView: UIView {
    var onDismiss: (() -> Void)?
    private var didDismissForCurrentGesture = false

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isUserInteractionEnabled = true
        isMultipleTouchEnabled = true

        let scrollInterceptor = UIPanGestureRecognizer(
            target: self,
            action: #selector(handleIndirectScroll(_:))
        )
        scrollInterceptor.allowedScrollTypesMask = .all
        scrollInterceptor.allowedTouchTypes = []
        addGestureRecognizer(scrollInterceptor)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    @objc private func handleIndirectScroll(_ recognizer: UIPanGestureRecognizer) {
        if recognizer.state == .began {
            onDismiss?()
        }
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        if !didDismissForCurrentGesture {
            didDismissForCurrentGesture = true
            onDismiss?()
        }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        // Intentionally absorbed so dragging after dismiss never leaks to the remote canvas.
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        if (event?.allTouches?.allSatisfy { $0.phase == .ended || $0.phase == .cancelled }) ?? true {
            didDismissForCurrentGesture = false
        }
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        didDismissForCurrentGesture = false
    }
}
