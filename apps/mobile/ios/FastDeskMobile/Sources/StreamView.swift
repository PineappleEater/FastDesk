import SwiftUI
import UIKit
import VideoToolbox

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
        var dismiss = keyStyle()
        dismiss.image = dismissImage
        dismiss.contentInsets = .zero
        dismissButton.configuration = dismiss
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

    private func keyStyle(accent: UIColor? = nil) -> UIButton.Configuration {
        var style: UIButton.Configuration
        if #available(iOS 26, *), !UIAccessibility.isReduceTransparencyEnabled,
           !UIAccessibility.isDarkerSystemColorsEnabled {
            style = accent == nil ? .glass() : .prominentGlass()
        } else {
            style = accent == nil ? .gray() : .filled()
        }
        style.baseForegroundColor = accent == nil ? .label : .white
        style.baseBackgroundColor = accent
        return style
    }

    private func updateKey(_ button: UIButton, accent: UIColor?) {
        let old = button.configuration
        var style = keyStyle(accent: accent)
        style.title = old?.title
        style.titleTextAttributesTransformer = old?.titleTextAttributesTransformer
        style.contentInsets = old?.contentInsets ?? .zero
        button.configuration = style
    }

    private func makePillButton(title: String, minWidth: CGFloat = 36) -> UIButton {
        var config = keyStyle()
        config.title = title
        config.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: 8, bottom: 0, trailing: 8)
        config.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { incoming in
            var outgoing = incoming
            outgoing.font = UIFont.monospacedSystemFont(ofSize: 12.5, weight: .medium)
            return outgoing
        }
        let btn = UIButton(configuration: config)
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
            case .off: updateKey(btn, accent: nil)
            case .latched: updateKey(btn, accent: .systemBlue)
            case .locked: updateKey(btn, accent: .systemIndigo)
            }
            lockBar.isHidden = stickyStates[kind] != .locked
        }
    }

    @objc private func handleFnToggle() {
        lightHaptic.impactOccurred()
        fnExpanded.toggle()
        if let fnToggleButton { updateKey(fnToggleButton, accent: fnExpanded ? .systemBlue : nil) }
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
    var onViewCreated: (RemoteKeyboardHostView) -> Void

    var onCommittedText: (String) -> Void
    var onSoftKey: (_ vk: Int16, _ extended: Bool) -> Void
    var onHardwareEvents: ([DecodedInputEvent]) -> Void

    final class Coordinator {
        var lastFocusToken: Int?
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> RemoteKeyboardHostView {
        let host = RemoteKeyboardHostView(isMacHost: isMacHost)
        wireCallbacks(host)
        onViewCreated(host)
        return host
    }

    func updateUIView(_ uiView: RemoteKeyboardHostView, context: Context) {
        wireCallbacks(uiView)
        let needsFocus = context.coordinator.lastFocusToken != focusTriggerToken
            || uiView.wantsSystemKeyboard != isSystemKeyboardActive
            || uiView.allowHardwareFocus != allowHardwareFocus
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

        guard needsFocus else { return }
        context.coordinator.lastFocusToken = focusTriggerToken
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
    weak var keyboard: RemoteKeyboardHostView?
    weak var canvas: VideoCanvasUIView?
    var acceptsInput = false

    private let queue = DispatchQueue(label: "com.fastdesk.mobile.stream-input", qos: .userInteractive)
    private let textQueue = DispatchQueue(label: "com.fastdesk.mobile.stream-text-input", qos: .userInitiated)
    private let textOrder = TextOrderBox()
    private var queuedScroll: DispatchWorkItem?
    private var pendingDictations = 0
    private var voiceGeneration: UInt64 = 0

    func invalidateDictation() {
        voiceGeneration &+= 1
        pendingDictations = 0
    }

    var dictationBusy: Bool { pendingDictations > 0 }

    func cancelScroll() {
        queuedScroll?.cancel()
        queuedScroll = nil
    }

    func scroll(_ delta: Int16) {
        cancelScroll()
        guard acceptsInput else { return }
        // Keep at most one unsent tick. Manual input never waits behind a
        // burst of stale scroll deltas when the transport is busy.
        let work = DispatchWorkItem {
            guard var event = RustCoreBridge.encodeCEvent(.highResScroll(deltaV: delta, deltaH: 0)) else { return }
            _ = fastdesk_mobile_stream_send_input(&event, 1)
        }
        queuedScroll = work
        queue.async(execute: work)
    }

    func send(_ events: [DecodedInputEvent]) {
        guard acceptsInput else { return }
        canvas?.trackActivity(events)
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
        canvas?.trackActivity(events)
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

    /// A click must not arrive before the text that was typed ahead of it.
    func textSent() async {
        await withCheckedContinuation { done in textQueue.async { done.resume() } }
    }

    func sendUnicodeText(_ text: String, baseURL: String, trustToken: String,
                         onFailure: (@MainActor @Sendable () -> Void)? = nil) {
        guard acceptsInput, !text.isEmpty else { return }
        canvas?.focusActivity()
        let expectedGen = textOrder.beginText()
        let generation = voiceGeneration
        if onFailure != nil { pendingDictations += 1 }
        let order = textOrder
        textQueue.async { [weak self] in
            defer { order.finish(expectedGen) }
            guard order.isCurrent(expectedGen) else { return }
            let ok = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    text.withCString { cText in
                        guard let ptr = fastdesk_mobile_sidecar_input_text(cBase, cTok, cText) else { return false }
                        defer { fastdesk_mobile_free_string(ptr) }
                        guard onFailure != nil else { return true }
                        let response = try? JSONSerialization.jsonObject(with: Data(String(cString: ptr).utf8))
                        return (response as? [String: Any])?["ok"] as? Bool == true
                    }
                }
            }
            if let onFailure {
                Task { @MainActor [weak self] in
                    guard let self, self.voiceGeneration == generation else { return }
                    self.pendingDictations -= 1
                    if !ok { onFailure() }
                }
            }
        }
    }

    func suspend() {
        acceptsInput = false
        cancelScroll()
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
    let trace: ConnectionTrace
    let config: WorkspaceConfig
    /// Where to look for a Mac that takes over larger requests. Empty for a guest.
    let peers: [PeerDevice]
    let onDisconnect: () -> Void

    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @Environment(\.colorSchemeContrast) private var contrast

    @State private var options = StreamSessionOptions.homeDefaults()
    @AppStorage("remote.touch.layout") private var savedTouchMode = TouchControlMode.directTouch.rawValue
    @AppStorage("remote.fitWindow") private var fitWindow = false
    @State private var desktopWindow = CGSize.zero
    @State private var requestedFit: DesktopSize?
    @State private var currentZoom: CGFloat = 1.0
    @State private var localQuarterTurn = false
    @State private var rotationRequest = 0
    @State private var systemKeyboardActive: Bool = false
    @State private var dockedKeyboardInset: CGFloat = 0
    @State private var focusTriggerToken: Int = 0
    @State private var inputSession = StreamInputSession()
    @StateObject private var voice = VoiceSession()
    @State private var showVoiceOptions = false
    @StateObject private var task = StreamTask()
    @State private var lastTouch = 0.0
    private static let pictures = CIContext(options: [.cacheIntermediates: false])

    @State private var stickyModifiers = StickyModifierStates()
    @State private var heldMouseStickyMask: UInt8 = 0

    // Shortcut position and presentation
    @State private var shortcutPosition: CGPoint?
    @State private var isDraggingOrb: Bool = false
    @State private var isFloatingMenuOpen: Bool = false
    @State private var isOrbIdleDimmed: Bool = false
    @State private var orbIdleTask: Task<Void, Never>?

    @State private var showControlCenter: Bool = false
    @State private var showTerminal: Bool = false
    @State private var showFiles: Bool = false
    @State private var showClipboard: Bool = false
    @State private var showGestureGuide: Bool = false
    @State private var showDisconnectConfirmation: Bool = false
    @State private var panelPosition = CGPoint(x: 0.5, y: 0.5)
    @State private var pickingDisplay = false
    @State private var showingOverview = false
    @State private var displayChoices: CoreDisplaysSnapshotModel?
    @State private var openDisplays = false
    @State private var switchingDisplay = false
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

    private let orbSize: CGFloat = 44

    private var shouldDimOrb: Bool {
        isOrbIdleDimmed && !isFloatingMenuOpen && !isDraggingOrb && !reduceTransparency && contrast == .standard
    }

    private var anyModalSheetPresented: Bool {
        showVoiceOptions || showControlCenter || showTerminal || showFiles || showClipboard ||
            showGestureGuide || showDisconnectConfirmation || showingOverview || pickingDisplay
    }

    private var videoSize: CGSize {
        CGSize(width: streamStatus?.width.flatMap { $0 > 0 ? Int($0) : nil } ?? options.resolutionWidth,
               height: streamStatus?.height.flatMap { $0 > 0 ? Int($0) : nil } ?? options.resolutionHeight)
    }

    private var streamHasVideo: Bool {
        streamStatus?.connected == true && (streamStatus?.frames_received ?? 0) > 0
    }

    private var streamEnded: Bool {
        streamStartError != nil || streamStatus?.stage == "error" || streamStatus?.stage == "stopped"
    }

    private var voiceAllowed: Bool {
        ownsStream && streamHasVideo && !streamEnded && !isLeaving && reconnectAttempt == nil &&
            streamStatus?.video_health != "stalled" &&
            ["", "normal"].contains(streamStatus?.desktop_state ?? "")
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
        let rtt = (streamStatus?.rtt_ms).flatMap { $0 > 0 ? $0 : nil } ?? tunnel.rtt_ms
        return mobileRouteLabel(mode: activeLinkMode, rttMs: rtt > 0 ? rtt : nil)
    }

    private var liveLinkBadgeColor: Color {
        switch activeLinkMode.lowercased() {
        case "lan", "campus": return Color(red: 0.09, green: 0.64, blue: 0.29)
        case "relay": return Color(red: 0.85, green: 0.47, blue: 0.02)
        default: return Color(red: 0.15, green: 0.39, blue: 0.92)
        }
    }

    private func streamLayers(landscape: Bool, typingWindow: CGSize?, edges: EdgeInsets) -> some View {
        let leading = landscape && options.touchMode == .trackpadRelative ? TrackpadLayout.rail : 0
        return ZStack {
            // Native iOS/iPadOS IME responder + docked PC accessory strip + hardware keyboard catcher
            RemoteNativeKeyboardBridge(
                isSystemKeyboardActive: $systemKeyboardActive,
                stickyModifiers: $stickyModifiers,
                isMacHost: peer.isMacOS,
                capsLockAsEsc: options.capsLockAsEsc,
                swapCmdCtrlOnWindows: options.swapCmdCtrlOnWindows,
                allowHardwareFocus: streamHasVideo && !anyModalSheetPresented,
                focusTriggerToken: focusTriggerToken,
                onViewCreated: { inputSession.keyboard = $0 },
                onCommittedText: { text in
                    handleCommittedNativeText(text)
                },
                onSoftKey: { vk, extended in
                    sendSoftKey(vk: vk, extended: extended)
                },
                onHardwareEvents: { events in
                    if !events.isEmpty { cancelVoice() }
                    inputSession.send(events)
                }
            )
            .frame(width: 1, height: 1)
            .opacity(0.01)

            MetalVideoCanvas(
                landscape: landscape,
                typingWindow: typingWindow.map { CGSize(width: $0.width - leading, height: $0.height) },
                touchMode: options.touchMode,
                streamSize: videoSize,
                focusScale: voice.focusEnabled ? voice.focusScale : nil,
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
                    voice.interrupt()
                    return collapseFloatingMenuIfOpen()
                },
                onViewCreated: { inputSession.canvas = $0 }
            )
            .allowsHitTesting(streamHasVideo && !switchingDisplay)
            .overlay {
                GeometryReader { proxy in
                    Color.clear.allowsHitTesting(false)
                        .onChange(of: proxy.size) { _ in
                            voice.interrupt()
                        }
                }
                if voice.pointing {
                    // Consume the pointing tap completely, including in trackpad mode.
                    Color.clear.contentShape(Rectangle()).onTapGesture { point in
                        if inputSession.canvas?.containsVideo(point) == true { voice.select(point) }
                    }
                } else if let point = voice.anchor {
                    Circle().stroke(.white, lineWidth: 2)
                        .background(Color.accentColor.opacity(0.4), in: Circle())
                        .frame(width: 30, height: 30)
                        .position(point)
                        .allowsHitTesting(false)
                }
            }
            .padding(.leading, leading)

            // Optional Top HUD, Lock Screen Unlock Banner, Reset-Zoom Pill & Toasts
            VStack(spacing: 6) {
                if options.showTopHUD {
                    topOverlayBar
                        .padding(.horizontal, landscape ? max(60, edges.leading) : 0)
                        .transition(accessibilityReduceMotion ? .opacity : .move(edge: .top).combined(with: .opacity))
                } else if currentZoom > 1.02 && !landscape && options.touchMode != .trackpadRelative {
                    HStack {
                        Spacer()
                        Button {
                            resetViewport()
                        } label: {
                            HStack(spacing: 4) {
                                Image(systemName: "arrow.down.right.and.arrow.up.left")
                                    .font(.system(size: 10, weight: .semibold))
                                Text(String(format: mobileActionLabel("%.1f× 复位", "%.1f× Reset"), currentZoom))
                                    .font(.caption2.weight(.semibold))
                            }
                            .padding(.horizontal, 14)
                            .frame(minWidth: 44, minHeight: 44)
                            .contentShape(Capsule())
                            .remoteSurface(Capsule(), interactive: true)
                        }
                    }
                    .padding(.trailing, 68)
                    .padding(.top, 8)
                }

                if peer.isWindows, streamStatus?.desktop_state == "lock_screen" {
                    Button {
                        quickUnlockFromHUD()
                    } label: {
                        HStack(spacing: 6) {
                            Image(systemName: "lock.open.fill")
                                .font(.caption2.weight(.bold))
                            Text(mobileActionLabel("解锁远端电脑", "Unlock Remote Computer"))
                                .font(.caption2.weight(.semibold))
                        }
                        .padding(.horizontal, 16)
                        .frame(minHeight: 44)
                        .contentShape(Capsule())
                        .remoteSurface(Capsule(), interactive: true)
                    }
                    .buttonStyle(.plain)
                    .padding(.top, options.showTopHUD ? 2 : 8)
                }

                if switchingDisplay && !showControlCenter {
                    ProgressView(mobileActionLabel("正在切换屏幕…", "Switching displays…"))
                        .padding(12).remoteSurface(RoundedRectangle(cornerRadius: 14))
                } else if let toastMessage {
                    Text(toastMessage)
                        .font(.caption.weight(.medium))
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                        .remoteSurface(Capsule())
                        .padding(.top, 4)
                        .transition(.opacity)
                }

                Spacer()
            }

            if streamHasVideo {
                TrackpadControls(mode: options.touchMode, videoSize: videoSize, zoom: currentZoom,
                    landscape: landscape, typing: typingWindow != nil, topBar: options.showTopHUD, edges: edges,
                    voice: AnyView(voiceButton),
                    toggleOrientation: { rotateStream(landscape: landscape) },
                    toggleKeyboard: toggleNativeKeyboard,
                    toggleFit: {
                        if currentZoom > 1.02 { resetViewport() }
                        else { inputSession.canvas?.fillVideoArea() }
                    }) { button, down in
                    if down { voice.interrupt() }
                    inputSession.canvas?.mouseKey(button, down: down)
                } stopScroll: {
                    inputSession.canvas?.stopScrolling()
                } coast: { distance in
                    inputSession.canvas?.coastStrip(distance)
                } scroll: { delta in
                    handleCanvasInputEvents([.highResScroll(deltaV: delta, deltaH: 0)])
                }
                .allowsHitTesting(!isFloatingMenuOpen)
                .accessibilityHidden(isFloatingMenuOpen)
            }

            if voice.visible || task.visible {
                GeometryReader { proxy in
                    VoiceBar(session: voice, task: task, listen: openVoice)
                        .padding(.leading, landscape ? TrackpadLayout.rail : 0)
                        .padding(.bottom, StreamControls.voiceLift(
                            in: proxy.size, landscape: landscape, typing: typingWindow != nil,
                            separatePad: options.touchMode == .trackpadRelative, bottom: edges.bottom))
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
                }
            }

            // Leave the decoder and input views mounted throughout the handoff.
            // Fade the timeline above both the video and its controls so the pad
            // cannot flash into view first. Keep the shortcut reachable while connecting.
            ZStack {
                if reconnectAttempt != nil || streamEnded {
                    streamLoadingOverlay
                } else if !streamHasVideo {
                    ConnectionTimeline(trace: trace, route: activeLinkMode == "guest" ? "" : liveLinkBadgeText)
                        .allowsHitTesting(false)
                        .transition(.asymmetric(insertion: .identity, removal: .opacity))
                }
            }
            .animation(accessibilityReduceMotion ? nil : .easeOut(duration: 0.24), value: streamHasVideo)
            .task(id: streamHasVideo) {
                guard streamHasVideo, trace.backdrop != nil else { return }
                if !accessibilityReduceMotion { try? await Task.sleep(nanoseconds: 240_000_000) }
                if !Task.isCancelled { trace.backdrop = nil }
            }

            // Draggable shortcuts above the input surface
            floatingOrbOverlay(landscape: landscape, typing: typingWindow != nil, edges: edges)
                .padding(.bottom, landscape ? 0 : edges.bottom)
                .padding(.horizontal, landscape && typingWindow != nil ? edges.leading : 0)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .allowsHitTesting(!showControlCenter && !showingOverview && !pickingDisplay)
        .accessibilityHidden(showControlCenter || showingOverview || pickingDisplay)
        .overlay { displayOverlay(edges: edges) }
        .animation(accessibilityReduceMotion ? nil : .easeOut(duration: 0.16), value: pickingDisplay)
        .overlay {
            if showingOverview, let snapshot = displayChoices, let canvas = inputSession.canvas {
                DisplayOverview(snapshot: snapshot, generation: streamGeneration, canvas: canvas,
                                edges: edges, dismiss: { showingOverview = false }, select: selectDisplay)
            }
        }
        .overlay { controlCenterOverlay }
    }

    var body: some View {
        GeometryReader { bounds in
            // Size video, controls and input to the current window. A regular
            // iPad size class can stay unchanged across a 90-degree rotation.
            let inset = systemKeyboardActive ? dockedKeyboardInset : 0
            let physicalWide = bounds.size.width > bounds.size.height
            // Extend the video and its input coordinates together under the home
            // indicator. Keep the portrait camera and docked keyboard outside.
            let wide = physicalWide && !localQuarterTurn
            let safe = bounds.safeAreaInsets
            let edges = EdgeInsets(top: 0, leading: wide ? safe.leading : 0,
                                   bottom: localQuarterTurn || inset > 0 ? 0 : safe.bottom,
                                   trailing: wide ? safe.trailing : 0)
            let size = CGSize(width: bounds.size.width + edges.leading + edges.trailing,
                              height: max(1, bounds.size.height + edges.bottom - inset))
            let full = localQuarterTurn ? CGSize(width: bounds.size.height, height: bounds.size.width)
                : CGSize(width: size.width, height: bounds.size.height + safe.bottom)
            streamLayers(landscape: physicalWide != localQuarterTurn, typingWindow: inset > 0 ? full : nil, edges: edges)
                .onAppear { desktopWindow = full }
                .onChange(of: full) { desktopWindow = $0 }
                .frame(width: localQuarterTurn ? size.height : size.width,
                       height: localQuarterTurn ? size.width : size.height)
                .rotationEffect(localQuarterTurn ? .degrees(90) : .zero)
                .position(x: size.width * 0.5 - edges.leading, y: size.height * 0.5)
                .onChange(of: physicalWide) { _ in
                    rotationRequest &+= 1
                    localQuarterTurn = false
                    releaseInputState()
                }
        }
        .background {
            if systemKeyboardActive {
                DockedKeyboardInsetReader { dockedKeyboardInset = $0 }
                    .allowsHitTesting(false)
            }
        }
        .background(Color(uiColor: .systemGray6).ignoresSafeArea())
        .ignoresSafeArea(.keyboard)
        .statusBarHidden(!options.showTopHUD)
        .onAppear {
            options.touchMode = TouchControlMode(rawValue: savedTouchMode) ?? .directTouch
            scheduleOrbIdleDim()
        }
        .task(id: resizeKey) { await syncDesktopSize() }
        .task(id: streamRetryToken) {
            await runStream(retryToken: streamRetryToken)
        }
        .onDisappear {
            orbIdleTask?.cancel()
            orbIdleTask = nil
            streamRequested = false
            stopLiveStream()
            if !isLeaving {
                streamStatus = nil
                reconnectAttempt = nil
                streamStartError = streamStartError ?? mobileActionLabel("视频流已停止", "The picture stopped")
            }
        }
        .onReceive(voice.actions, perform: handleVoice)
        .onChange(of: voiceAllowed) { allowed in
            if !allowed { cancelVoice() }
        }
        .onChange(of: streamStatus?.active_display_id) { _ in voice.interrupt(); showingOverview = false }
        .onChange(of: streamGeneration) { _ in showingOverview = false; pickingDisplay = false }
        .onChange(of: streamHasVideo) { ready in
            if !ready { showingOverview = false; pickingDisplay = false }
        }
        .onChange(of: streamStatus?.width) { _ in voice.interrupt() }
        .onChange(of: streamStatus?.height) { _ in voice.interrupt() }
        .onChange(of: anyModalSheetPresented) { presented in
            if presented {
                cancelVoice()
                releaseInputState()
                systemKeyboardActive = false
                collapseFloatingMenuIfOpen()
            } else {
                focusTriggerToken &+= 1
            }
        }
        .onChange(of: scenePhase) { phase in
            updateStreamAudioMute()
            if phase != .active { trace.backdrop = nil; showingOverview = false }
            if phase == .background || (phase == .inactive && voice.phase != .permission) { cancelVoice() }
            if phase == .active {
                focusTriggerToken &+= 1
            } else {
                releaseInputState()
            }
        }
        .onChange(of: options.localAudioMuted) { _ in updateStreamAudioMute() }
        .onChange(of: systemKeyboardActive) { active in
            if active { cancelVoice() } else { releaseInputState() }
        }
        .onChange(of: options.touchMode) { mode in
            if isFloatingMenuOpen {
                collapseFloatingMenuIfOpen()
                flash(mode.title)
            }
            savedTouchMode = mode.rawValue
            voice.interrupt()
            releaseInputState()
            inputSession.canvas?.resetZoom()
        }
        .onReceive(task.$running) { voice.working = $0 }
        .onReceive(task.$answered) { voice.conversing = $0 }
        .sheet(isPresented: $showVoiceOptions) {
            VoiceOptionsSheet(session: voice).presentationDragIndicator(.visible)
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

    // MARK: - Edge-Snapping Shortcuts

    private var controlCenterOverlay: some View {
        ZStack {
            if showControlCenter {
                Color.black.opacity(0.16)
                    .ignoresSafeArea()
                    .onTapGesture { showControlCenter = false }
                    .accessibilityHidden(true)
                    .transition(.opacity)
                ControlCenterSheet(
                    trace: trace,
                    hostName: peer.hostname,
                    hostOS: peer.os,
                    peerEndpointId: peer.endpoint_id,
                    linkBadge: mobileRouteLabel(mode: activeLinkMode),
                    isCoreEngine: streamStatus?.isCoreEngine ?? false,
                    openDisplays: openDisplays,
                    windowSize: desktopWindow,
                    fitWindow: $fitWindow,
                    switchDisplay: switchDisplay,
                    sidecarBaseURL: tunnel.sidecarBaseURL,
                    trustToken: config.trustToken,
                    options: $options,
                    onDisconnect: requestDisconnect,
                    onSendShortcut: { name in
                        sendShortcut(name, label: name.uppercased())
                    },
                    onRequestStreamRestart: retryManually,
                    dismiss: { showControlCenter = false; openDisplays = false },
                    position: $panelPosition
                )
                .transition(accessibilityReduceMotion ? .opacity : .scale(scale: 0.96).combined(with: .opacity))
                .zIndex(1)
            }
        }
        .animation(accessibilityReduceMotion ? .easeOut(duration: 0.14) : .spring(response: 0.28, dampingFraction: 0.9),
                   value: showControlCenter)
    }

    private func rotateStream(landscape: Bool) {
        voice.interrupt()
        collapseFloatingMenuIfOpen()
        releaseInputState()
        systemKeyboardActive = false
        rotationRequest &+= 1
        let request = rotationRequest
        if localQuarterTurn {
            localQuarterTurn = false
            return
        }
        guard let scene = inputSession.canvas?.window?.windowScene else { return }
        let mask: UIInterfaceOrientationMask = landscape ? .portrait : .landscape
        scene.requestGeometryUpdate(.iOS(interfaceOrientations: mask)) { _ in
            // A windowed iPad can deny geometry changes. Rotate just this
            // session, including its input surface, within the same window.
            Task { @MainActor in
                guard rotationRequest == request, streamHasVideo, !isLeaving else { return }
                localQuarterTurn = true
            }
        }
    }

    private func floatingOrbOverlay(landscape: Bool, typing: Bool, edges: EdgeInsets) -> some View {
        GeometryReader { geo in
            let leftSafe = min(10, geo.size.width * 0.5)
            let rightSafe = geo.size.width - leftSafe
            let controls = StreamControls(size: geo.size, landscape: landscape, typing: typing, separatePad: options.touchMode == .trackpadRelative,
                                          topBar: options.showTopHUD, voiceBar: voice.visible || task.visible, leading: edges.leading,
                                          bottom: edges.bottom, phone: UIDevice.current.userInterfaceIdiom == .phone,
                                          video: videoSize, zoom: currentZoom)
            let displayAt = controls.display(orbSize)
            let dock = controls.dock(orbSize)
            let travel = dock.travel
            let wanted = shortcutPosition.map {
                CGPoint(x: travel.minX + travel.width * $0.x, y: travel.minY + travel.height * $0.y)
            } ?? dock.slots.first ?? CGPoint(x: travel.maxX, y: landscape ? travel.maxY : travel.minY + travel.height * 0.62)
            let home = dock.rest(near: wanted)
            let liveX = home.x
            let liveY = home.y
            let orbEdgeRight = liveX >= geo.size.width / 2
            let maxMenuWidth = max(1, rightSafe - leftSafe - orbSize - 10)
            let barWidth = min(maxMenuWidth, 360)
            let menuEdgeX = liveX + (orbEdgeRight ? -1 : 1) * (orbSize * 0.5 + 8)

            ZStack(alignment: .topLeading) {
                if streamHasVideo {
                    displayMenu.position(displayAt)
                    if landscape { voiceButton.position(controls.voice(orbSize)) }
                }

                if isFloatingMenuOpen {
                    QuickMenuDismissBackdrop {
                        collapseFloatingMenuIfOpen()
                    }
                    .ignoresSafeArea()

                    QuickBarPlacement(width: barWidth, edge: CGPoint(x: menuEdgeX, y: liveY), alignTrailing: orbEdgeRight) {
                        floatingQuickBar
                    }
                    .transition(
                        accessibilityReduceMotion
                            ? .opacity
                            : .scale(scale: 0.88, anchor: orbEdgeRight ? .trailing : .leading).combined(with: .opacity)
                    )
                }

                StreamShortcut(
                    home: home,
                    travel: travel,
                    size: orbSize, open: isFloatingMenuOpen, dimmed: shouldDimOrb,
                    color: UIColor(liveLinkBadgeColor),
                    label: isFloatingMenuOpen ? mobileActionLabel("关闭快捷菜单", "Close Shortcuts")
                                              : mobileActionLabel("打开快捷菜单", "Open Shortcuts"),
                    value: liveLinkBadgeText,
                    onTouch: {
                        voice.interrupt()
                        inputSession.canvas?.stopScrolling()
                        wakeOrb()
                    },
                    onDrag: {
                        isDraggingOrb = true
                        if isFloatingMenuOpen { isFloatingMenuOpen = false }
                    },
                    onDrop: { center in
                        shortcutPosition = CGPoint(
                            x: min(max((center.x - travel.minX) / max(travel.width, 1), 0), 1),
                            y: min(max((center.y - travel.minY) / max(travel.height, 1), 0), 1)
                        )
                        isDraggingOrb = false
                        scheduleOrbIdleDim()
                    },
                    onTap: toggleShortcuts
                )
                .frame(width: geo.size.width, height: geo.size.height)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func toggleShortcuts() {
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        wakeOrb()
        withAnimation(
            accessibilityReduceMotion
                ? .easeInOut(duration: 0.15)
                : .spring(response: 0.30, dampingFraction: 0.82)
        ) {
            isFloatingMenuOpen.toggle()
        }
        if !isFloatingMenuOpen {
            scheduleOrbIdleDim()
        }
    }

    private var floatingQuickBar: some View {
        VStack(spacing: 4) {
            Text(liveLinkBadgeText)
                .font(.caption.monospacedDigit())
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
            ViewThatFits {
                HStack(spacing: 4) {
                    primaryQuickBarItems
                    quickBarMore
                }
                .fixedSize()
                VStack(spacing: 4) {
                    primaryQuickBarItems
                    quickBarMore
                }
                .fixedSize()
                HStack(spacing: 4) {
                    ScrollView(.horizontal) {
                        HStack(spacing: 4) { primaryQuickBarItems }.fixedSize()
                    }
                    .fixedSize(horizontal: false, vertical: true)
                    quickBarMore.fixedSize()
                }
            }
        }
        .padding(8)
        .remoteSurface(RoundedRectangle(cornerRadius: 24, style: .continuous))
    }

    @ViewBuilder
    private var primaryQuickBarItems: some View {
        quickBarItem(
            icon: "keyboard",
            label: mobileActionLabel("键盘", "Keyboard"),
            highlighted: systemKeyboardActive
        ) {
            toggleNativeKeyboard()
            collapseFloatingMenuIfOpen()
        }
        .disabled(!streamHasVideo)
        .opacity(streamHasVideo ? 1 : 0.55)

        Menu {
            Picker(mobileActionLabel("操作方式", "Input mode"), selection: $options.touchMode) {
                ForEach(TouchControlMode.allCases, id: \.rawValue) { mode in
                    Label(mode.title, systemImage: mode.icon).tag(mode)
                }
            }
            Button { showGestureGuide = true } label: {
                Label(mobileActionLabel("手势指南", "Gestures"), systemImage: "hand.draw")
            }
        } label: {
            quickBarLabel(icon: options.touchMode.icon, label: options.touchMode.shortTitle)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(mobileActionLabel("操作方式", "Input mode"))
        .accessibilityValue(options.touchMode.title)
    }

    private var displayMenu: some View {
        let title = mobileActionLabel("屏幕", "Displays")
        return Button {
            displayChoices = streamStatus?.isCoreEngine == true ? RustCoreBridge.coreGetDisplays() : nil
            pickingDisplay = true
        } label: {
            Image(systemName: "display.2")
                .font(.system(size: 18, weight: .medium))
                .frame(width: 44, height: 44)
                .contentShape(Circle())
                .remoteSurface(Circle(), interactive: true)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("stream.displays")
        .accessibilityLabel(title)
        .disabled(switchingDisplay)
    }

    @ViewBuilder
    private func displayOverlay(edges: EdgeInsets) -> some View {
        if pickingDisplay {
            ZStack(alignment: .topTrailing) {
                Color.clear.contentShape(Rectangle()).onTapGesture { pickingDisplay = false }
                DisplayPicker(snapshot: displayChoices, allowOverview: activeLinkMode != "guest",
                    overview: { pickingDisplay = false; showingOverview = true },
                    settings: {
                        pickingDisplay = false
                        openDisplays = true
                        showControlCenter = true
                    },
                    select: { display in
                        pickingDisplay = false
                        selectDisplay(display)
                    })
                    .remoteSurface(RoundedRectangle(cornerRadius: 20, style: .continuous))
                    .padding(.trailing, max(12, edges.trailing))
                    .padding(.top, 12)
                    .padding(.bottom, max(12, edges.bottom))
            }
            .accessibilityAddTraits(.isModal)
            .accessibilityAction(.escape) { pickingDisplay = false }
            .transition(.opacity)
        }
    }

    private func selectDisplay(_ display: RemoteDisplayInfo) {
        showingOverview = false
        guard display.id != displayChoices?.active_display_id else { return }
        Task {
            if !(await switchDisplay(display)) {
                flash(mobileActionLabel("远端未确认换屏，请重试", "Display not confirmed. Try again."))
            }
        }
    }

    @MainActor
    private func switchDisplay(_ display: RemoteDisplayInfo) async -> Bool {
        guard !switchingDisplay, streamHasVideo, streamStatus?.isCoreEngine == true,
              display.isEnabled, !display.id.isEmpty else { return false }
        let generation = streamGeneration
        switchingDisplay = true
        defer { switchingDisplay = false }
        voice.interrupt()
        releaseInputState()
        do {
            try await RustCoreBridge.switchDisplay(generation: generation, id: display.id)
            guard generation == streamGeneration, !isLeaving else { return false }
            options.targetDisplayId = display.id
            resetViewport()
            return true
        } catch {
            return false
        }
    }

    private var quickBarMore: some View {
        Menu {
            Section {
                if peer.isWindows {
                    Button(action: togglePrivacyFromQuickBar) {
                        Label(
                            options.privacyScreen
                                ? mobileActionLabel("关闭防窥屏", "Turn Off Privacy Screen")
                                : mobileActionLabel("开启防窥屏", "Turn On Privacy Screen"),
                            systemImage: "eye.slash"
                        )
                    }
                }
                if currentZoom > 1.02 {
                    Button(action: resetViewport) {
                        Label(mobileActionLabel("显示完整桌面", "Fit desktop"), systemImage: "arrow.down.right.and.arrow.up.left")
                    }
                } else {
                    Button { inputSession.canvas?.fillVideoArea() } label: {
                        Label(mobileActionLabel("填满画面", "Fill video area"), systemImage: "arrow.up.left.and.arrow.down.right")
                    }
                }
                Toggle(isOn: $options.showTopHUD) {
                    Label(mobileActionLabel("显示顶栏", "Show Top Bar"), systemImage: "rectangle.topthird.inset.filled")
                }
            }

            Section {
                Button { showTerminal = true } label: { Label(mobileActionLabel("终端", "Terminal"), systemImage: "terminal") }
                Button { showFiles = true } label: { Label(mobileActionLabel("文件", "Files"), systemImage: "folder") }
                Button { showClipboard = true } label: { Label(mobileActionLabel("剪贴板", "Clipboard"), systemImage: "doc.on.clipboard") }
                Button { showVoiceOptions = true } label: {
                    Label(mobileActionLabel("语音与聚焦", "Voice and focus"), systemImage: "mic")
                }
                Button { showControlCenter = true } label: { Label(mobileActionLabel("控制中心", "Control Center"), systemImage: "slider.horizontal.3") }
                Button { showGestureGuide = true } label: { Label(mobileActionLabel("手势指南", "Gesture Guide"), systemImage: "hand.draw") }
            }

            Section {
                Button(role: .destructive, action: requestDisconnect) {
                    Label(mobileActionLabel("断开", "Disconnect"), systemImage: "power")
                }
            }
        } label: {
            quickBarLabel(icon: "ellipsis", label: mobileActionLabel("更多", "More"))
        }
        .buttonStyle(.plain)
    }

    private var gestureGuide: some View {
        NavigationStack {
            GestureGuide()
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button(mobileActionLabel("完成", "Done")) { showGestureGuide = false }
                    }
                }
        }
    }

    private func quickBarItem(
        icon: String,
        label: String,
        highlighted: Bool = false,
        action: @escaping () -> Void
    ) -> some View {
        Button {
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            action()
        } label: {
            quickBarLabel(icon: icon, label: label)
                .background(
                    highlighted ? Color.primary.opacity(0.14) : Color.clear,
                    in: RoundedRectangle(cornerRadius: 14, style: .continuous)
                )
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(highlighted ? .isSelected : [])
    }

    private func quickBarLabel(icon: String, label: String) -> some View {
        VStack(spacing: 3) {
            Image(systemName: icon)
                .font(.system(size: 16, weight: .semibold))
                .accessibilityHidden(true)
            Text(label)
                .font(.caption.weight(.medium))
                .lineLimit(1)
                .fixedSize()
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .frame(minWidth: 44, minHeight: 44)
        .contentShape(Rectangle())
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
        withAnimation(
            accessibilityReduceMotion
                ? .easeInOut(duration: 0.12)
                : .spring(response: 0.25, dampingFraction: 0.85)
        ) {
            isFloatingMenuOpen = false
        }
        scheduleOrbIdleDim()
        return true
    }

    // MARK: - Top Overlay HUD (Optional, Controlled via options.showTopHUD)

    private var topOverlayBar: some View {
        ViewThatFits(in: .horizontal) {
            hudControls(expanded: true)
            hudControls(expanded: false)
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .remoteSurface(RoundedRectangle(cornerRadius: 26, style: .continuous))
        .padding(.horizontal, 10)
        .padding(.top, 6)
    }

    private func hudControls(expanded: Bool) -> some View {
        HStack(spacing: 2) {
            hudButton("power", mobileActionLabel("断开连接", "Disconnect"), action: requestDisconnect)

            VStack(alignment: .leading, spacing: 2) {
                Text(peer.hostname)
                    .font(.subheadline.weight(.semibold))
                Text(expanded ? "\(liveLinkBadgeText) · \(hudTelemetryText)" : liveLinkBadgeText)
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
            }
            .lineLimit(1)
            .frame(minWidth: expanded ? 280 : 0, maxWidth: expanded ? 560 : .infinity, alignment: .leading)
            .padding(.horizontal, 4)

            if expanded {
                if currentZoom > 1.02 {
                    Button(action: resetViewport) {
                        Text(String(format: "%.1f×", currentZoom))
                            .font(.subheadline.monospacedDigit())
                            .frame(minWidth: 44, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .accessibilityLabel(Text(mobileActionLabel("重置缩放", "Reset Zoom")))
                }
                hudButton("terminal", mobileActionLabel("终端", "Terminal")) { showTerminal = true }
                hudButton("folder", mobileActionLabel("文件", "Files")) { showFiles = true }
                hudButton("doc.on.clipboard", mobileActionLabel("剪贴板", "Clipboard")) { showClipboard = true }
            } else {
                Menu {
                    Section(peer.hostname) {
                        Text(liveLinkBadgeText)
                        Text(hudTelemetryText)
                    }
                    if currentZoom > 1.02 {
                        Button(action: resetViewport) {
                            Label(mobileActionLabel("重置缩放", "Reset Zoom"), systemImage: "arrow.down.right.and.arrow.up.left")
                        }
                    }
                    Button { showTerminal = true } label: { Label(mobileActionLabel("终端", "Terminal"), systemImage: "terminal") }
                    Button { showFiles = true } label: { Label(mobileActionLabel("文件", "Files"), systemImage: "folder") }
                    Button { showClipboard = true } label: { Label(mobileActionLabel("剪贴板", "Clipboard"), systemImage: "doc.on.clipboard") }
                } label: {
                    Image(systemName: "ellipsis")
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .accessibilityLabel(Text(mobileActionLabel("更多", "More")))
            }
            hudButton("slider.horizontal.3", mobileActionLabel("控制中心", "Control Center")) { showControlCenter = true }
            hudButton("chevron.up", mobileActionLabel("收起顶栏", "Hide Top Bar")) {
                withAnimation(accessibilityReduceMotion ? nil : .easeOut(duration: 0.2)) {
                    options.showTopHUD = false
                }
            }
        }
    }

    private func hudButton(_ icon: String, _ label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 17, weight: .medium))
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .accessibilityLabel(Text(label))
    }

    private func resetViewport() {
        voice.interrupt()
        inputSession.canvas?.resetZoom()
    }

    private var hudTelemetryText: String {
        let w = Int(streamStatus?.width ?? 0) > 0 ? Int(streamStatus?.width ?? 0) : options.resolutionWidth
        let h = Int(streamStatus?.height ?? 0) > 0 ? Int(streamStatus?.height ?? 0) : options.resolutionHeight
        let codec = streamStatus?.codec ?? (VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC) ? (options.chroma444 ? "HEVC 10-bit 4:4:4" : "HEVC 4:2:0") : "H.264")
        if let fps = streamStatus?.live_fps, fps > 0.5 {
            let mbps = streamStatus?.bitrate_mbps ?? 0
            return String(format: "%d×%d · %.0f fps · %.1f Mbps · %@", w, h, fps, mbps, codec)
        }
        return "\(w)×\(h) · \(options.fps)Hz · \(codec)"
    }

    private var streamLoadingOverlay: some View {
        VStack(spacing: 12) {
            if let reconnectAttempt {
                ProgressView().tint(.primary)
                Text(mobileActionLabel("正在重新连接（\(reconnectAttempt)/\(Self.reconnectDelays.count)）", "Reconnecting (\(reconnectAttempt)/\(Self.reconnectDelays.count))"))
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(.primary)
                HStack(spacing: 12) {
                    Button(mobileActionLabel("立即重试", "Try now"), action: retryManually)
                        .mobileButton(prominent: true)
                    Button(mobileActionLabel("取消重连", "Stop reconnecting"), action: cancelReconnect)
                        .mobileButton()
                        .tint(.primary)
                }
                .controlSize(.small)
            } else if streamEnded {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.title2)
                    .foregroundColor(.orange)
                Text(streamStartError ?? streamStatus?.status_text ?? mobileActionLabel("视频流连接失败", "Could not connect"))
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(.primary)
                    .multilineTextAlignment(.center)
                HStack(spacing: 12) {
                    Button(mobileActionLabel("重试连接", "Try again"), action: retryManually)
                    .mobileButton(prominent: true)
                    .controlSize(.small)

                    Button(mobileActionLabel("打开终端", "Open Terminal")) {
                        showTerminal = true
                    }
                    .mobileButton()
                    .tint(.green)
                    .controlSize(.small)

                    Button(mobileActionLabel("返回", "Back"), action: disconnect)
                    .mobileButton()
                    .tint(.primary)
                    .controlSize(.small)
                }

            }
        }
        .padding(.horizontal, 24)
        .padding(.vertical, 20)
        .remoteSurface(RoundedRectangle(cornerRadius: 24, style: .continuous))
        .padding(.horizontal, 32)
    }

    // MARK: - Native Keyboard Input Routing & Sticky Modifier Handling

    private var voiceButton: some View {
        Button { voice.visible ? cancelVoice() : openVoice() } label: {
            Image(systemName: voice.visible ? "mic.fill" : "mic")
                .font(.system(size: 18, weight: .medium))
                .foregroundStyle(voice.visible ? Color.white : Color.primary)
                .frame(width: 44, height: 44)
                .background { if voice.visible { Circle().fill(Color.accentColor) } }
                .contentShape(Circle())
                .remoteSurface(Circle(), interactive: true)
        }
        .buttonStyle(.plain)
        .disabled(!voiceAllowed)
        .accessibilityIdentifier("stream.voice")
        .accessibilityLabel(voice.visible ? mobileActionLabel("关闭麦克风", "Stop listening") : mobileActionLabel("说话", "Speak"))
    }

    private func cancelVoice() {
        if voice.visible { voice.stop() }
        inputSession.invalidateDictation()
        inputSession.cancelScroll()
    }

    private func openVoice() {
        guard voiceAllowed, inputSession.acceptsInput, scenePhase == .active else { return }
        cancelVoice()
        collapseFloatingMenuIfOpen()
        systemKeyboardActive = false
        guard !anyModalSheetPresented else { return }
        releaseInputState()
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        let locale = VoiceLanguage.current
        voice.frameProvider = { frame() }
        // A guest was given this desktop only. The owner's Mac is not theirs to use.
        voice.canAsk = !peers.isEmpty
        if voice.canAsk {
            task.look = { await picture() }
            task.glance = { await cells() }
            task.act = { await carryOut($0, on: $1) }
            task.prepare(config: config, peers: peers, device: peer, locale: locale)
        }
        voice.begin(VoiceStart(locale: locale))
    }

    private func frame() -> CVPixelBuffer? {
        if #available(iOS 17.4, *) {
            return inputSession.canvas?.displayLayer.sampleBufferRenderer.displayedPixelBuffer()
        }
        return nil
    }

    private func picture() async -> StreamTask.Picture? {
        guard voiceAllowed, let buffer = frame() else { return nil }
        struct Frame: @unchecked Sendable { let buffer: CVPixelBuffer }
        let (frame, context) = (Frame(buffer: buffer), Self.pictures)
        return await Task.detached(priority: .userInitiated) { StreamTask.picture(of: frame.buffer, context: context) }.value
    }

    private func cells() async -> [UInt8]? {
        guard voiceAllowed, let buffer = frame() else { return nil }
        struct Frame: @unchecked Sendable { let buffer: CVPixelBuffer }
        let (frame, context) = (Frame(buffer: buffer), Self.pictures)
        return await Task.detached(priority: .userInitiated) { StreamTask.cells(of: frame.buffer, context: context) }.value
    }

    /// Codex works through the same connection as the user's own hands, which always come first.
    /// Returns how many steps were sent.
    private func carryOut(_ steps: [TaskAct.Input], on picture: StreamTask.Picture) async -> Int {
        func free() -> Bool {
            voiceAllowed && inputSession.acceptsInput && scenePhase == .active && !anyModalSheetPresented &&
                ProcessInfo.processInfo.systemUptime - lastTouch > 1.5
        }
        guard free() else { return 0 }
        inputSession.canvas?.focusActivity()
        var held: UInt8?
        defer { if let held { inputSession.send([.mouseButton(pressed: false, button: held)]) } }
        for (sent, step) in steps.enumerated() {
            guard free(), !Task.isCancelled else { return sent }
            switch step {
            case .move(let x, let y):
                inputSession.send([.mouseMoveAbs(x: Int16(x), y: Int16(y), refW: Int16(picture.width), refH: Int16(picture.height))])
            case .button(let button, let down):
                inputSession.send([.mouseButton(pressed: down, button: button)])
                held = down ? button : nil
            case .wheel(let delta):
                inputSession.send([.highResScroll(deltaV: Int16(delta), deltaH: 0)])
            case .key(let code, let extended, let modifiers):
                inputSession.sendTextOrdered(HardwareKeyMapper.wrapKeyPress(vk: code, extended: extended, modifiers: modifiers))
            case .text(let text):
                sendUnicodeText(text)
                await inputSession.textSent()
            case .wait(let seconds):
                let end = ProcessInfo.processInfo.systemUptime + seconds
                while free(), !Task.isCancelled, ProcessInfo.processInfo.systemUptime < end {
                    try? await Task.sleep(nanoseconds: 50_000_000)
                }
                continue
            }
            try? await Task.sleep(nanoseconds: 25_000_000)
        }
        return steps.count
    }

    private func handleVoice(_ action: VoiceSession.Action) {
        if case .halt = action { inputSession.cancelScroll(); return }
        guard voiceAllowed, inputSession.acceptsInput, !anyModalSheetPresented,
              scenePhase == .active, !systemKeyboardActive else { cancelVoice(); return }
        switch action {
        case .halt: break
        case .ask(let text): task.say(text)
        case .stopTask: task.stop()
        case .scroll(let delta):
            inputSession.canvas?.focusActivity()
            inputSession.scroll(delta)
        case .enter:
            guard !inputSession.dictationBusy else {
                voice.insertionFailed()
                return
            }
            sendSoftKey(vk: 0x0D, extended: false)
        case .target(let x, let y, let clicks):
            var events: [DecodedInputEvent] = [.mouseMoveAbs(x: x, y: y, refW: 10000, refH: 10000)]
            for _ in 0..<clicks {
                events += [.mouseButton(pressed: true, button: 1), .mouseButton(pressed: false, button: 1)]
            }
            inputSession.send(events)
        case .move(let dx, let dy):
            inputSession.send([.mouseMoveRel(dx: dx, dy: dy)])
        case .click(let button, let count):
            let click: [DecodedInputEvent] = [.mouseButton(pressed: true, button: button),
                                               .mouseButton(pressed: false, button: button)]
            inputSession.send(count == 2 ? click + click : click)
        case .controls: showControlCenter = true
        case .keyboard: toggleNativeKeyboard()
        case .reset: inputSession.canvas?.resetZoom()
        case .zoom(let scale, let point): inputSession.canvas?.voiceZoom(scale, around: point)
        case .insert(let text):
            inputSession.sendUnicodeText(text, baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken) {
                if voice.visible { voice.insertionFailed() }
            }
        }
    }

    private func toggleNativeKeyboard() {
        cancelVoice()
        guard streamHasVideo else { return }
        withAnimation(accessibilityReduceMotion ? nil : .easeInOut(duration: 0.2)) {
            systemKeyboardActive.toggle()
        }
    }

    private func releaseInputState() {
        inputSession.canvas?.releaseInput()
        inputSession.keyboard?.hardwareCatcher.releaseAllHeldKeys()
        inputSession.keyboard?.textField.releaseInterceptedKeys()
        inputSession.send(HardwareKeyMapper.modifierUpEvents(for: heldMouseStickyMask))
        heldMouseStickyMask = 0
        stickyModifiers.clearAll()
        inputSession.keyboard?.accessoryBar.syncStickyStates(stickyModifiers)
    }

    private func handleCommittedNativeText(_ text: String) {
        cancelVoice()
        guard inputSession.acceptsInput, !text.isEmpty else { return }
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
        guard inputSession.acceptsInput else { return }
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
        if !events.isEmpty {
            // Hands and voice work together. Touching only ends what voice is doing right now.
            voice.interrupt()
            lastTouch = ProcessInfo.processInfo.systemUptime
        }
        guard inputSession.acceptsInput else { return }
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
        streamStartError = mobileActionLabel("已取消自动重连", "Reconnecting was stopped")
    }

    private func requestDisconnect() {
        collapseFloatingMenuIfOpen()
        showDisconnectConfirmation = true
    }

    private func disconnect() {
        guard !isLeaving else { return }
        isLeaving = true
        task.close()
        streamRequested = false
        streamRetryToken &+= 1
        stopLiveStream()
        collapseFloatingMenuIfOpen()
        onDisconnect()
    }

    private func stopLiveStream() {
        cancelVoice()
        showVoiceOptions = false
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
            let status = launchFailed ? nil : await Task.detached(priority: .utility) {
                RustCoreBridge.streamStatus()
            }.value
            guard canContinue() else { return }
            if let status {
                trace.observe(status)
                let hud = options.showTopHUD && !showControlCenter
                let route = hud || (isFloatingMenuOpen && !showControlCenter) || (status.frames_received ?? 0) == 0
                let next = status.presentation(hud: hud, route: route)
                if streamStatus != next { streamStatus = next }
            }
            let terminal = launchFailed || status?.stage == "error" || status?.stage == "stopped"
            if terminal { trace.failed() }
            if terminal && tunnel.link_mode == "guest" { break }
            let hasFrames = (status?.frames_received ?? 0) > 0
            let isCore = status?.isCoreEngine == true
            let healthy = !terminal && status?.connected == true && hasFrames
            if !healthy || status?.video_health == "stalled" { cancelVoice() }
            syncStreamAudio(active: healthy)
            // Core resets its frame count at launch and retains it on disconnect.
            // This also detects a connection that delivered frames between two polls.
            if isCore && hasFrames { sawCoreVideo = true }
            if healthy {
                if !inputSession.acceptsInput {
                    releaseInputState()
                    inputSession.acceptsInput = true
                }
                if reconnectAttempt != nil { reconnectAttempt = nil }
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
                    try await Task.sleep(nanoseconds: healthy ? 500_000_000 : 120_000_000)
                } catch {
                    return
                }
            }
        }
    }

    private var adaptiveSize: DesktopSize? {
        guard fitWindow, options.displayMode.usesVirtualDisplay else { return nil }
        return DesktopSize.matching(window: desktopWindow,
                                    separate: options.touchMode == .trackpadRelative,
                                    limit: max(options.resolutionWidth, options.resolutionHeight))
    }

    private struct ResizeKey: Equatable {
        let generation: UInt64
        let size: DesktopSize?
        let display: String?
        let mode: DisplayModeOption
    }

    private var resizeKey: ResizeKey {
        ResizeKey(generation: streamHasVideo && streamStatus?.isCoreEngine == true ? streamGeneration : 0,
                  size: adaptiveSize, display: streamStatus?.active_display_id, mode: options.displayMode)
    }

    private func syncDesktopSize() async {
        let key = resizeKey
        guard key.generation != 0, key.mode.usesVirtualDisplay,
              key.size != nil || requestedFit != nil else { return }
        // Coalesce intermediate rotation and window-resize layouts. Keyboard
        // insets, pinch zoom and the floating toolbar never participate.
        do { try await Task.sleep(nanoseconds: 350_000_000) } catch { return }
        guard key == resizeKey, !isLeaving, !switchingDisplay else { return }
        let target = key.size ?? DesktopSize(width: options.resolutionWidth, height: options.resolutionHeight)
        guard let snapshot = RustCoreBridge.coreGetDisplays(), snapshot.active == true else { return }
        if snapshot.displays?.first(where: { $0.id == snapshot.active_display_id })?.is_virtual == false { return }
        if snapshot.width == UInt32(target.width), snapshot.height == UInt32(target.height) {
            requestedFit = key.size
            return
        }
        requestedFit = key.size
        let confirmed = await RustCoreBridge.resizeVirtualDisplay(generation: key.generation, size: target)
        guard !Task.isCancelled, key == resizeKey, !isLeaving else { return }
        if confirmed {
            resetViewport()
        } else {
            flash(mobileActionLabel("远端保留了原分辨率", "The host kept its current resolution"))
        }
    }

    private func startLiveStream(automatic: Bool) -> Bool {
        trace.beginStream()
        let supportsHEVC = VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC)
        if !supportsHEVC { options.chroma444 = false }
        let fallbackMoonlight = automatic || tunnel.link_mode == "guest" ? nil : StreamStartRequestModel(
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
        let savedUnlockPw = !automatic && tunnel.link_mode != "guest" && peer.isWindows ? KeychainPasswordStore.load(for: peer.endpoint_id) : nil

        let fitting = adaptiveSize
        requestedFit = fitting
        let coreReq = CoreStreamStartRequestModel(
            passphrase: config.passphrase,
            peer_endpoint_id: peer.endpoint_id,
            direct_addrs: peer.direct_addrs,
            relay_url: effectiveRelay,
            invite_code: trimmedInvite.isEmpty ? nil : trimmedInvite,
            secret_key_hex: nil,
            client_name: UIDevice.current.name,
            client_os: "ios",
            width: UInt32(fitting?.width ?? options.resolutionWidth),
            height: UInt32(fitting?.height ?? options.resolutionHeight),
            fps: UInt32(options.fps),
            bitrate_kbps: options.bitrateKbps,
            codec: supportsHEVC ? "hevc" : "h264",
            chroma444: options.chroma444,
            ten_bit: options.chroma444,
            color_full_range: true,
            display_mode: options.displayMode.rawValue,
            virtual_display: options.displayMode.usesVirtualDisplay,
            privacy_screen: options.privacyScreen,
            dpi_percent: peer.isWindows ? options.dpiPercent : nil,
            target_display_id: fitting == nil ? options.targetDisplayId : nil,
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
                streamStartError = mobileActionLabel("重新连接失败: \(error.localizedDescription)", "Could not reconnect: \(error.localizedDescription)")
                return false
            }
            do {
                streamGeneration = try RustCoreBridge.startStream(fallbackMoonlight)
                ownsStream = true
                return true
            } catch {
                streamStartError = mobileActionLabel("启动串流失败: \(error.localizedDescription)", "Could not start the picture: \(error.localizedDescription)")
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
                flash(next ? mobileActionLabel("已开启远端防窥屏", "Privacy screen on") : mobileActionLabel("已恢复远端显示", "Privacy screen off"))
            } catch {
                options.privacyScreen = prev
                flash(mobileActionLabel("防窥屏切换失败: \(error.localizedDescription)", "Could not change the privacy screen: \(error.localizedDescription)"))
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
                flash(mobileActionLabel("已发送解锁请求", "Unlock request sent"))
            } catch {
                flash(mobileActionLabel("解锁失败: \(error.localizedDescription)", "Could not unlock: \(error.localizedDescription)"))
            }
        }
    }

    private func sendShortcut(_ name: String, label: String) {
        let evs = RustCoreBridge.shortcutEvents(name: name)
        inputSession.send(evs)
        flash(mobileActionLabel("已发送 \(label)", "Sent \(label)"))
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

private struct QuickBarPlacement: Layout {
    let width: CGFloat
    let edge: CGPoint
    let alignTrailing: Bool

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        proposal.replacingUnspecifiedDimensions()
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        guard let bar = subviews.first else { return }
        let barProposal = ProposedViewSize(width: width, height: max(0, bounds.height - 8))
        let measured = bar.sizeThatFits(barProposal)
        let height = measured.height
        let inset = min(height / 2 + 4, bounds.height / 2)
        let y = min(max(edge.y, inset), bounds.height - inset)
        let idealX = alignTrailing ? edge.x - measured.width : edge.x
        let x = min(max(idealX, 0), max(0, bounds.width - measured.width))
        let overlaps = idealX < 0 || idealX + measured.width > bounds.width
        let preferredY = edge.y > bounds.midY ? edge.y - 30 - height / 2 : edge.y + 30 + height / 2
        let center = overlaps ? min(max(preferredY, inset), bounds.height - inset) : y
        bar.place(
            at: CGPoint(x: bounds.minX + x, y: bounds.minY + center),
            anchor: .leading,
            proposal: barProposal
        )
    }
}

/// The backdrop absorbs touches and trackpad scrolling outside the shortcut bar.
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
