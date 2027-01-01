import AVFoundation
import SwiftUI
import UIKit
import VideoToolbox

// MARK: - Sticky Modifier State & Hardware HID -> Windows VK Mapping

enum StickyModifierKind: CaseIterable, Hashable {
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

enum StickyModifierState: Equatable {
    case off
    case latched   // 1-shot: auto-unlatches after next key or click
    case locked    // double-tap: stays held until tapped again
}

struct StickyModifierStates: Equatable {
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

enum HardwareKeyMapper {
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

// MARK: - Lightweight Hardware Key Catcher (First Responder with ZERO Software Keyboard Popup)

private final class HardwareKeyCatcherView: UIView {
    var isMacHost: Bool = false
    var capsLockAsEsc: Bool = true
    var swapCmdCtrlOnWindows: Bool = true
    var onRawEvents: (([DecodedInputEvent]) -> Void)?

    private var activeHardwareKeys: [UIKeyboardHIDUsage: HardwareKeyMapper.MappedKey] = [:]
    private var activeModifierMask: UInt8 = 0

    override var canBecomeFirstResponder: Bool { true }
    override var editingInteractionConfiguration: UIEditingInteractionConfiguration { .none }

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
    var onComposing: ((String?) -> Void)?

    private var isResettingSentinel: Bool = false
    private var interceptedKeys: [UIKeyboardHIDUsage: HardwareKeyMapper.MappedKey] = [:]
    private var interceptedModifierMask: UInt8 = 0
    private var syntheticModifiersForKey: [UIKeyboardHIDUsage: UInt8] = [:]

    // Three fingers belong to the computer, not to undo and paste of this phone.
    override var editingInteractionConfiguration: UIEditingInteractionConfiguration { .none }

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
        onComposing?(nil)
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
        let composing = markedTextRange.flatMap { self.text(in: $0) }
        onComposing?(composing?.isEmpty == false ? composing : nil)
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
        textField.onComposing = { [weak accessoryBar] in accessoryBar?.showComposing($0) }
        accessoryBar.onNeedsHeightReload = { [weak textField] in
            textField?.reloadInputViews()
        }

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
    var onSoftKey: (_ vk: Int16, _ extended: Bool, _ modifiers: UInt8) -> Void
    var onCopy: () -> Void
    var onPaste: () -> Void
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
            onSoftKey(0x08, false, 0)
        }
        host.textField.onSoftReturn = {
            onSoftKey(0x0D, false, 0)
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
        host.accessoryBar.onKey = onSoftKey
        host.accessoryBar.onCopy = onCopy
        host.accessoryBar.onPaste = onPaste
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

    func sendUnicodeText(_ text: String, baseURL: String, trustToken: String, failed: @escaping @MainActor (String) -> Void) {
        guard acceptsInput, !text.isEmpty else { return }
        canvas?.focusActivity()
        let expectedGen = textOrder.beginText()
        let order = textOrder
        textQueue.async {
            defer { order.finish(expectedGen) }
            guard order.isCurrent(expectedGen) else { return }
            baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    text.withCString { cText in
                        if let error = RustCoreBridge.inputTextError(cBase, cTok, cText) {
                            Task { @MainActor in failed(error) }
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
    let trace: ConnectionTrace
    let config: WorkspaceConfig
    /// Where to look for a Mac that takes over larger requests. Empty for a guest.
    let onDisconnect: () -> Void

    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    @State private var options = StreamSessionOptions.homeDefaults()
    @AppStorage("remote.touch.layout") private var savedTouchMode = TouchControlMode.directTouch.rawValue
    @AppStorage("remote.fitWindow") private var fitWindow = true
    @State private var desktopWindow = CGSize.zero
    @State private var desktopCanvas = CGSize.zero
    @State private var desktopLandscape = false
    @State private var requestedFit: DesktopSize?
    @State private var currentZoom: CGFloat = 1.0
    @State private var padLight: PadLight = []
    @State private var stripY: CGFloat? = nil
    @State private var localQuarterTurn = false
    @State private var rotationRequest = 0
    @State private var systemKeyboardActive: Bool = false
    @State private var dockedKeyboardInset: CGFloat = 0
    @State private var focusTriggerToken: Int = 0
    @State private var inputSession = StreamInputSession()
    @AppStorage(AutoFocus.enabledKey) private var focusEnabled = false
    @AppStorage(AutoFocus.scaleKey) private var focusScale = 1.5

    @State private var stickyModifiers = StickyModifierStates()
    @State private var heldMouseStickyMask: UInt8 = 0

    @AppStorage(KeyMapping.capsLockKey) private var capsLockAsEsc = true
    @AppStorage(KeyMapping.commandKey) private var swapCmdCtrl = true
    @AppStorage("remote.dock.folded") private var dockFolded = false
    @AppStorage(RemoteTutorial.completedKey) private var tutorialCompleted = false
    @State private var showingTutorial = false
    @State private var tutorialLeftClickToken = 0
    @State private var tutorialRightClickToken = 0
    @State private var tutorialScrollToken = 0
    @State private var tutorialMoveToken = 0
    @State private var tutorialDragToken = 0
    @State private var tutorialFilterToken = 0
    @State private var tutorialScrollToFilterToken = 0
    @State private var tutorialKeyboardToken = 0
    @State private var tutorialThreeFingerToken = 0
    @State private var tutorialLeftHeld = false
    @State private var tutorialFrames: [String: CGRect] = [:]
    @AppStorage(StreamBackdrop.key) private var backdrop = StreamBackdrop.gray
    @AppStorage("remote.dock.orb.v2.x") private var dockOrbXFraction: Double = -1.0
    @AppStorage("remote.dock.orb.v2.y") private var dockOrbYFraction: Double = -1.0
    @State private var dockOrbDragOffset: CGSize = .zero
    @State private var dockOrbDragging = false
    @GestureState private var dockOrbGestureActive = false
    /// The camera housing is at the left in one of the two landscape orientations.
    @State private var housingLeft = true
    @State private var didForceLandscape = false
    @State private var rememberLandscapeInBackground = false

    @State private var panel: StreamPanel?
    @State private var tool: StreamTool?
    @State private var micActive = false
    @State private var micBusy = false
    @State private var micResumeOnActive = false
    @State private var micDevice = ""
    @State private var micLevel: Float = 0
    @AppStorage("stream.mic.landscape.v2.y") private var micLandscapeYFraction: Double = 0.04
    @State private var micDragOffsetY: CGFloat = 0
    @State private var askingPassword = false
    /// Asked once per visit. After that the button on the lock screen does it.
    @State private var askedPassword = false
    @State private var savedPasswordFailed = false
    @State private var sawDesktop = false
    /// Someone locked the computer during this session, so a reconnect must not unlock it.
    @State private var lockedMeanwhile = false
    @State private var pendingPower: PowerAction?
    /// Where to offer Copy after a selection, in the coordinates of the picture.
    @State private var copyAt: CGPoint?
    @State private var copyTask: Task<Void, Never>?
    /// The pasteboard as this device last exchanged it with the computer.
    @State private var sharedPasteboard = -1
    @State private var showingOverview = false
    @StateObject private var overview = OverviewStage()
    @State private var displayChoices: CoreDisplaysSnapshotModel?
    @State private var switchingDisplay = false
    @State private var toastMessage: String?
    @State private var toastWarning = false
    @State private var toastToken = 0

    @State private var streamStatus: StreamStatusModel?
    @State private var streamRetryToken: Int = 0
    @State private var streamRequested = true
    @State private var ownsStream = false
    @State private var streamGeneration: UInt64 = 0
    @State private var audioGeneration: UInt64?
    @State private var isLeaving = false
    @State private var reconnecting = false
    @StateObject private var link = LinkWatch()
    @State private var streamStartError: String?

    private var anyModalSheetPresented: Bool {
        tool != nil || askingPassword || pendingPower != nil || showingOverview || panel != nil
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

    private var canShowAllDisplays: Bool {
        streamHasVideo && streamStatus?.isCoreEngine == true && activeLinkMode != "guest"
            && (displayChoices?.visibleDisplays.count ?? 0) > 1
    }

    /// The window without a keyboard, and the desktop size to ask for, use the unfolded bar,
    /// so that folding it never changes the resolution of the computer.
    private func dock(in size: CGSize, landscape: Bool, edges: EdgeInsets, folded: Bool = false, typing: Bool = false) -> DockLayout {
        DockLayout(
            in: size,
            landscape: landscape,
            housingLeft: housingLeft ? edges.leading : 0,
            housingRight: !housingLeft ? edges.trailing : 0,
            cutoutBand: nil,
            bottom: edges.bottom,
            mouseKey: options.touchMode != .directTouch,
            rightScrollBezel: true,
            orbXFraction: dockOrbXFraction >= 0 ? CGFloat(dockOrbXFraction) : nil,
            orbYFraction: dockOrbYFraction >= 0 ? CGFloat(dockOrbYFraction) : nil,
            folded: folded,
            typing: typing,
            top: edges.top,
            showAllDisplays: canShowAllDisplays,
            avoidTopTrailing: !landscape && micActive
        )
    }

    private func streamLayers(size: CGSize, landscape: Bool, typingWindow: CGSize?, edges: EdgeInsets, above: CGFloat) -> some View {
        let typing = typingWindow != nil
        let dock = dock(in: size, landscape: landscape, edges: edges, folded: dockFolded, typing: typing)
        return ZStack(alignment: .topLeading) {
            // Native iOS/iPadOS IME responder + docked PC accessory strip + hardware keyboard catcher
            RemoteNativeKeyboardBridge(
                isSystemKeyboardActive: $systemKeyboardActive,
                stickyModifiers: $stickyModifiers,
                isMacHost: peer.isMacOS,
                capsLockAsEsc: capsLockAsEsc,
                swapCmdCtrlOnWindows: swapCmdCtrl,
                allowHardwareFocus: streamHasVideo && !anyModalSheetPresented,
                focusTriggerToken: focusTriggerToken,
                onViewCreated: { inputSession.keyboard = $0 },
                onCommittedText: { text in
                    handleCommittedNativeText(text)
                },
                onSoftKey: sendSoftKey,
                onCopy: copySelection,
                onPaste: paste,
                onHardwareEvents: { events in
                    inputSession.send(events)
                }
            )
            .frame(width: 1, height: 1)
            .opacity(0.01)

            MetalVideoCanvas(
                landscape: landscape,
                typingWindow: typingWindow,
                touchMode: options.touchMode,
                streamSize: videoSize,
                externalScrollBezelWidth: dock.rightScroll?.width ?? 0,
                backdrop: backdrop,
                targetFps: streamHasVideo ? options.fps : 60,
                remoteMac: peer.isMacOS,
                focusScale: focusEnabled ? focusScale : nil,
                onInputEvents: { events in
                    handleCanvasInputEvents(events)
                },
                onZoomChanged: { zoom in
                    currentZoom = zoom
                },
                onThreeFingerTap: {
                    toggleNativeKeyboard()
                },
                onPadLight: { next in
                    if next.contains(.leftKey) && !padLight.contains(.leftKey) {
                        tutorialLeftClickToken &+= 1
                    }
                    if next.contains(.rightKey) && !padLight.contains(.rightKey) {
                        tutorialRightClickToken &+= 1
                    }
                    if next.contains(.strip) && !padLight.contains(.strip) {
                        tutorialScrollToken &+= 1
                    }
                    padLight = next
                },
                onStripY: { stripY = $0 },
                dismissOverlayMenuIfOpen: {
                    if copyAt != nil { offerCopy(at: nil) }
                    return closePanel()
                },
                onSelected: { offerCopy(at: $0) },
                onViewCreated: { inputSession.canvas = $0 }
            )
            .allowsHitTesting(streamHasVideo && !switchingDisplay)
            .modifier(Placed(dock.canvas))

            if streamHasVideo, above > 0 {
                PictureTopStrip(height: above) { await inputSession.canvas?.topEdge() }
                    .frame(width: dock.canvas.width)
                    .offset(x: dock.canvas.minX, y: -above)
            }

            // Lock screen button and messages
            VStack(spacing: 6) {
                if peer.isWindows, streamStatus?.desktop_state == "lock_screen" {
                    Button {
                        unlock(askAgain: false)
                    } label: {
                        HStack(spacing: 6) {
                            Image(systemName: "lock.open")
                            Text(mobileActionLabel("解锁电脑", "Unlock computer"))
                        }
                        .font(.caption.weight(.semibold))
                        .padding(.horizontal, 16)
                        .frame(minHeight: 44)
                        .contentShape(Capsule())
                        .remoteSurface(Capsule(), interactive: true)
                    }
                    .buttonStyle(.plain)
                    .padding(.top, (!landscape && (canShowAllDisplays || micActive)) ? 66 : 8)
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.leading, landscape ? dock.canvas.minX : 0)

            if streamHasVideo {
                TrackpadControls(mode: options.touchMode, videoSize: videoSize, zoom: currentZoom,
                    landscape: landscape, typing: typing, light: padLight, stripY: stripY,
                    backdrop: backdrop,
                    showInnerScrollHint: dock.rightScroll == nil, click: { button in
                        inputSession.canvas?.click(button)
                    }, scroll: { delta in
                        handleCanvasInputEvents([.highResScroll(deltaV: delta, deltaH: 0)])
                    })
                .modifier(Placed(dock.canvas))
                .allowsHitTesting(panel == nil)
                .accessibilityHidden(panel != nil)

                if let copyAt { copyButton(at: copyAt, in: dock.canvas) }
            }

            // Leave the decoder and input views mounted throughout the handoff.
            // Fade the timeline above both the video and its controls so the pad
            // cannot flash into view first. Keep the bar reachable while connecting.
            ZStack(alignment: .center) {
                if !reconnecting && !streamEnded && !streamHasVideo {
                    ConnectionTimeline(trace: trace, route: activeLinkMode == "guest" ? "" : liveLinkBadgeText)
                        .allowsHitTesting(false)
                        .transition(.asymmetric(insertion: .identity, removal: .opacity))
                }
            }
            .frame(width: dock.canvas.width, height: dock.canvas.height, alignment: .center)
            .position(x: dock.canvas.midX, y: dock.canvas.midY)
            .animation(accessibilityReduceMotion ? nil : .easeOut(duration: 0.24), value: streamHasVideo)
            .task(id: streamHasVideo) {
                guard streamHasVideo, trace.backdrop != nil else { return }
                if !accessibilityReduceMotion { try? await Task.sleep(nanoseconds: 240_000_000) }
                if !Task.isCancelled { trace.backdrop = nil }
            }

            controls(dock, landscape: landscape, typing: typing, size: size, edges: edges)
        }
        .frame(width: size.width, height: size.height)
        .coordinateSpace(name: "streamStage")
        .onPreferenceChange(TutorialAnchorFramesKey.self) { next in
            if !next.isEmpty { tutorialFrames = next }
        }
        .overlay(alignment: .center) {
            if reconnecting {
                reconnectingBar
                    .transition(.opacity)
            } else if streamEnded {
                streamLoadingOverlay
                    .transition(.opacity)
            }
        }
        .overlay(alignment: .center) {
            VStack(spacing: 6) {
                if switchingDisplay {
                    ProgressView(mobileActionLabel("正在切换显示器…", "Switching displays…"))
                        .padding(.horizontal, 16)
                        .padding(.vertical, 12)
                        .remoteSurface(RoundedRectangle(cornerRadius: Corner.medium, style: .continuous))
                } else if let toastMessage {
                    if toastWarning {
                        HStack(spacing: 8) {
                            Image(systemName: "exclamationmark.triangle.fill")
                                .font(.caption.weight(.bold))
                                .foregroundStyle(Color(red: 0.58, green: 0.37, blue: 0.0))
                            Text(toastMessage)
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(Color(red: 0.32, green: 0.21, blue: 0.02))
                                .multilineTextAlignment(.center)
                        }
                        .padding(.horizontal, 16)
                        .padding(.vertical, 10)
                        .background(
                            RoundedRectangle(cornerRadius: 18, style: .continuous)
                                .fill(Color(red: 1.0, green: 0.965, blue: 0.82).opacity(0.97))
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 18, style: .continuous)
                                .strokeBorder(Color(red: 0.90, green: 0.73, blue: 0.24).opacity(0.70), lineWidth: 1)
                        )
                        .shadow(color: .black.opacity(0.20), radius: 12, y: 5)
                        .transition(.opacity.combined(with: .scale(scale: 0.94)))
                    } else {
                        Text(toastMessage)
                            .font(.caption.weight(.medium))
                            .multilineTextAlignment(.center)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 8)
                            .remoteSurface(RoundedRectangle(cornerRadius: 18, style: .continuous))
                            .transition(.opacity.combined(with: .scale(scale: 0.94)))
                    }
                }
            }
            .padding(.horizontal, 24)
            .allowsHitTesting(false)
        }
        .overlay(alignment: landscape ? .topLeading : .topTrailing) {
            if micActive && panel == nil && !showingOverview {
                if landscape {
                    let minY = max(edges.top, 8) + 22
                    let maxY = max(minY, size.height - max(edges.bottom, 8) - 22)
                    let span = max(1, maxY - minY)
                    let baseY = minY + span * CGFloat(min(max(micLandscapeYFraction, 0.0), 1.0))
                    let micRect = landscapeMicFrame(dock, in: size, edges: edges)
                    liveMicPill
                        .frame(width: micRect.width, height: micRect.height)
                        .contentShape(Circle())
                        .padding(.leading, micRect.minX)
                        .offset(y: micRect.minY)
                        .highPriorityGesture(
                            DragGesture(minimumDistance: 6, coordinateSpace: .named("streamStage"))
                                .onChanged { value in
                                    micDragOffsetY = value.translation.height
                                }
                                .onEnded { value in
                                    let finalY = min(max(baseY + value.translation.height, minY), maxY)
                                    micLandscapeYFraction = Double((finalY - minY) / span)
                                    micDragOffsetY = 0
                                }
                        )
                        .transition(.opacity.combined(with: .scale(scale: 0.92)))
                } else {
                    liveMicPill
                        .padding(.top, max(edges.top, 8) + 6)
                        .padding(.trailing, max(edges.trailing, 10))
                        .transition(.opacity.combined(with: .scale(scale: 0.92)))
                }
            }
        }
        .allowsHitTesting(!showingOverview)
        .accessibilityHidden(showingOverview)
        .overlay {
            if showingOverview, let snapshot = displayChoices, let canvas = inputSession.canvas {
                DisplayOverview(snapshot: snapshot, generation: streamGeneration, canvas: canvas,
                                size: size, edges: edges, landscape: landscape,
                                closeHotspot: landscape ? dock.allDisplays : nil,
                                stage: overview, dismiss: closeOverview, select: selectDisplay)
            }
        }
        .overlay {
            if showingTutorial {
                let orbKey = "\(Int((dockOrbXFraction * 100).rounded()))_\(Int((dockOrbYFraction * 100).rounded()))"
                RemoteTutorialOverlay(
                    liveDock: dock,
                    liveSize: size,
                    landscape: landscape,
                    safeEdges: edges,
                    liveContext: TutorialLiveContext(
                        panel: panel,
                        touchMode: options.touchMode,
                        backdrop: backdrop,
                        fps: options.fps,
                        preset: options.preset,
                        bitrateKbps: options.bitrateKbps,
                        fitWindow: fitWindow,
                        dockFolded: dockFolded,
                        orbFractionKey: orbKey,
                        showingOverview: showingOverview,
                        zoom: currentZoom,
                        leftClickToken: tutorialLeftClickToken,
                        rightClickToken: tutorialRightClickToken,
                        scrollToken: tutorialScrollToken,
                        moveToken: tutorialMoveToken,
                        dragToken: tutorialDragToken,
                        filterToken: tutorialFilterToken,
                        keyboardToken: tutorialKeyboardToken,
                        threeFingerToken: tutorialThreeFingerToken,
                        measuredFrames: tutorialFrames
                    ),
                    onClosePanel: { closePanel() },
                    onRevealFilter: { tutorialScrollToFilterToken &+= 1 },
                    onRotate: { rotateStream(landscape: landscape) },
                    onSetTouchMode: { mode in
                        options.touchMode = mode
                        savedTouchMode = mode.rawValue
                    },
                    onFinish: {
                        tutorialCompleted = true
                        tutorialScrollToFilterToken = 0
                        withAnimation(.easeOut(duration: 0.2)) { showingTutorial = false }
                    }
                )
                .transition(.opacity)
                .zIndex(50)
            }
        }
    }

    // MARK: - Controls

    /// The bar beside the picture and the panel that belongs to it.
    @ViewBuilder
    private func controls(_ dock: DockLayout, landscape: Bool, typing: Bool, size: CGSize, edges: EdgeInsets) -> some View {
        let dockSpring: Animation? = accessibilityReduceMotion ? nil : .spring(response: 0.34, dampingFraction: 0.78)
        let expandedDock = landscape && !typing ? self.dock(in: size, landscape: true, edges: edges, folded: false, typing: false) : dock
        ZStack(alignment: .topLeading) {
            if panel != nil {
                PanelDismissBackdrop { closePanel() }.ignoresSafeArea()
            }
            if streamHasVideo, let key = dock.leftKey {
                SideMouseKey(button: 1, down: padLight.contains(.leftKey), padPlace: .sideLeftKey, isUpperHalf: true, backdrop: backdrop) { inputSession.canvas }
                    .tutorialAnchor("bezel.leftKey")
                    .modifier(Placed(key))
                    .allowsHitTesting(panel == nil)
            }
            if streamHasVideo, let rkey = dock.rightKey {
                SideMouseKey(button: 3, down: padLight.contains(.rightKey), padPlace: .sideRightKey, isUpperHalf: false, backdrop: backdrop) { inputSession.canvas }
                    .tutorialAnchor("bezel.rightKey")
                    .modifier(Placed(rkey))
                    .allowsHitTesting(panel == nil)
            }
            if streamHasVideo, let scrollBezel = dock.rightScroll {
                RightScrollBezel(
                    inUse: padLight.contains(.strip) && options.touchMode != .trackpadRelative,
                    stripY: stripY,
                    backdrop: backdrop,
                    canvas: { inputSession.canvas },
                    scroll: { delta in
                        handleCanvasInputEvents([.highResScroll(deltaV: delta, deltaH: 0)])
                    }
                )
                .tutorialAnchor("bezel.rightScroll")
                .modifier(Placed(scrollBezel))
                .allowsHitTesting(panel == nil)
            }
            if streamHasVideo, panel == nil, !showingOverview, let allRect = dock.allDisplays {
                Button {
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    releaseInputState()
                    if let fresh = RustCoreBridge.coreGetDisplays(), fresh.ok {
                        displayChoices = fresh
                    }
                    if (displayChoices?.visibleDisplays.count ?? 0) > 1 {
                        showingOverview = true
                    }
                } label: {
                    Image(systemName: "rectangle.split.2x1")
                        .font(.system(size: 17, weight: .medium))
                        .foregroundStyle(Color.primary)
                        .frame(width: allRect.width, height: allRect.height)
                        .remoteSurface(Capsule(), interactive: true)
                        .shadow(color: .black.opacity(0.16), radius: 4, y: 2)
                        .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .tutorialAnchor("dock.allDisplays")
                .modifier(Placed(allRect))
                .animation(dockSpring, value: allRect)
                .accessibilityLabel(mobileActionLabel("全部显示器", "All displays"))
                .accessibilityIdentifier("stream.allDisplays")
            }
            if landscape, streamHasVideo, panel == nil, !showingOverview, let rotateRect = dock.rotateKey {
                Button {
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    rotateStream(landscape: true)
                } label: {
                    Image(systemName: "rotate.right")
                        .font(.system(size: 17, weight: .medium))
                        .offset(x: -0.5, y: -0.5)
                        .foregroundStyle(Color.primary)
                        .frame(width: rotateRect.width, height: rotateRect.height)
                        .remoteSurface(Circle(), interactive: true)
                        .shadow(color: .black.opacity(0.16), radius: 4, y: 2)
                        .contentShape(Circle())
                }
                .buttonStyle(.plain)
                .tutorialAnchor("dock.rotate")
                .modifier(Placed(rotateRect))
                .animation(dockSpring, value: rotateRect)
                .accessibilityLabel(mobileActionLabel("旋转", "Rotate"))
                .accessibilityIdentifier("stream.rotate")
            }
            if landscape, streamHasVideo, panel == nil, !showingOverview, let kbRect = dock.keyboardKey {
                Button {
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    toggleNativeKeyboard()
                } label: {
                    Image(systemName: "keyboard")
                        .font(.system(size: 17, weight: .medium))
                        .foregroundStyle(Color.primary)
                        .frame(width: kbRect.width, height: kbRect.height)
                        .remoteSurface(Circle(), interactive: true)
                        .shadow(color: .black.opacity(0.16), radius: 4, y: 2)
                        .contentShape(Circle())
                }
                .buttonStyle(.plain)
                .tutorialAnchor("dock.keyboard")
                .modifier(Placed(kbRect))
                .animation(dockSpring, value: kbRect)
                .accessibilityLabel(mobileActionLabel("键盘", "Keyboard"))
                .accessibilityIdentifier("stream.keyboard")
            }
            if !landscape {
                if let bar = dock.bar {
                    StreamDock(landscape: false, ready: streamHasVideo, open: panel, toggle: togglePanel,
                               rotate: { rotateStream(landscape: false) }, keyboard: toggleNativeKeyboard)
                        .modifier(Placed(bar))
                        .transition(.opacity)
                }
            } else if !typing, let bar = expandedDock.bar, let fold = expandedDock.fold {
                // Anchor the transition INSIDE the bar's own pinned bounds so right-side bars unfold
                // straight out of the orb without ever scaling across the full-screen container.
                ZStack {
                    if !dockFolded {
                        StreamDock(landscape: true, ready: streamHasVideo, open: panel, toggle: togglePanel,
                                   rotate: { rotateStream(landscape: true) }, keyboard: toggleNativeKeyboard)
                            .transition(landscapeBarTransition(bar: bar, fold: fold))
                    }
                }
                .frame(width: bar.width, height: bar.height)
                .offset(x: bar.minX, y: bar.minY)
                .animation(dockSpring, value: dockFolded)

                let micAvoid: [CGRect] = (micActive && panel == nil && !showingOverview)
                    ? [landscapeMicFrame(dock, in: size, edges: edges)]
                    : []
                landscapeDockHandle(
                    expandedDock,
                    fold: fold,
                    avoidRects: [dock.allDisplays, dock.rotateKey].compactMap { $0 } + micAvoid,
                    in: size,
                    edges: edges
                )
            }
            if let panel {
                let openRight = (dock.bar.map { dock.panel.minX >= $0.minX }) ?? true
                let panelRect: CGRect = {
                    guard showingTutorial else { return dock.panel }
                    if dock.fold != nil {
                        let sideControls = [dock.bar, dock.fold].compactMap { $0 }
                        let leftEdge = ([dock.panel] + sideControls.filter { $0.maxX <= dock.panel.minX + 16 }).map(\.minX).min() ?? dock.panel.minX
                        let rightEdge = ([dock.panel] + sideControls.filter { $0.minX >= dock.panel.maxX - 16 }).map(\.maxX).max() ?? dock.panel.maxX
                        let leftCorr = leftEdge - max(edges.leading, 8) - 16
                        let rightCorr = size.width - max(edges.trailing, 8) - 16 - rightEdge
                        if max(leftCorr, rightCorr) < 120 {
                            let controlsMinX = sideControls.map(\.minX).min() ?? size.width
                            let controlsMaxX = sideControls.map(\.maxX).max() ?? 0
                            let orbLeftCorr = controlsMinX - max(edges.leading, 8) - 16
                            let orbRightCorr = size.width - max(edges.trailing, 8) - 16 - controlsMaxX
                            if dock.panel.height < 145 && max(orbLeftCorr, orbRightCorr) >= 160 {
                                return dock.panel
                            }
                            if dock.fold.map({ $0.minY >= dock.panel.maxY }) ?? false {
                                let topClear = max(edges.top, 6) + 52
                                let shift = min(max(0, topClear - dock.panel.minY), max(0, dock.panel.height - 44))
                                return CGRect(x: dock.panel.minX, y: dock.panel.minY + shift,
                                              width: dock.panel.width, height: max(44, dock.panel.height - shift))
                            }
                            let botClear = max(edges.bottom, 6) + 50
                            let maxY = size.height - botClear
                            let trim = max(0, dock.panel.maxY - maxY)
                            return CGRect(x: dock.panel.minX, y: dock.panel.minY,
                                          width: dock.panel.width, height: max(44, dock.panel.height - trim))
                        }
                        return dock.panel
                    }
                    let topClear = max(edges.top, 6) + 54
                    let shift = min(max(0, topClear - dock.panel.minY), max(0, dock.panel.height - 120))
                    return CGRect(x: dock.panel.minX, y: dock.panel.minY + shift,
                                  width: dock.panel.width, height: max(120, dock.panel.height - shift))
                }()
                let displayMaxHeight = min(panelRect.height, landscape ? 440 : min(460, max(320, size.height * 0.54)))
                PanelSurface(
                    maxHeight: panel == .display ? displayMaxHeight : nil,
                    scrollTargetId: panel == .display ? "display.filter" : nil,
                    scrollTrigger: panel == .display ? tutorialScrollToFilterToken : 0
                ) { content(of: panel, dock: dock, landscape: landscape) }
                    .tutorialAnchor("panel.open")
                    .frame(maxWidth: panelRect.width, maxHeight: panelRect.height,
                           alignment: landscape ? (openRight ? .topLeading : .topTrailing) : .bottom)
                    .transition(.opacity)
                    .id(panel)
                    .modifier(Placed(panelRect))
            }
        }
        .animation(.easeInOut(duration: 0.18), value: panel)
        .onChange(of: dockFolded) { _ in
            dockOrbDragOffset = .zero
            dockOrbDragging = false
        }
    }

    private func landscapeBarTransition(bar: CGRect, fold: CGRect) -> AnyTransition {
        if bar.minY >= fold.maxY {
            return .modifier(active: UnfoldTransitionModifier(x: 1, y: 0.12, anchor: .top, opacity: 0),
                             identity: UnfoldTransitionModifier(x: 1, y: 1, anchor: .top, opacity: 1))
        } else if bar.maxY <= fold.minY {
            return .modifier(active: UnfoldTransitionModifier(x: 1, y: 0.12, anchor: .bottom, opacity: 0),
                             identity: UnfoldTransitionModifier(x: 1, y: 1, anchor: .bottom, opacity: 1))
        } else if bar.minX >= fold.maxX {
            return .modifier(active: UnfoldTransitionModifier(x: 0.12, y: 1, anchor: .leading, opacity: 0),
                             identity: UnfoldTransitionModifier(x: 1, y: 1, anchor: .leading, opacity: 1))
        } else {
            return .modifier(active: UnfoldTransitionModifier(x: 0.12, y: 1, anchor: .trailing, opacity: 0),
                             identity: UnfoldTransitionModifier(x: 1, y: 1, anchor: .trailing, opacity: 1))
        }
    }

    private func collapseChevron(bar: CGRect?, fold: CGRect) -> String {
        guard let bar else { return "chevron.up" }
        if bar.minY >= fold.maxY { return "chevron.up" }
        if bar.maxY <= fold.minY { return "chevron.down" }
        if bar.minX >= fold.maxX { return "chevron.left" }
        return "chevron.right"
    }

    /// Single persistent tall tab control that serves as both the draggable Glacier light-blue handle
    /// (when folded) and the stationary collapse button (when expanded), eliminating ghost cross-screen transitions.
    @ViewBuilder
    private func landscapeDockHandle(_ expandedDock: DockLayout, fold: CGRect, avoidRects: [CGRect],
                                     in size: CGSize, edges: EdgeInsets) -> some View {
        let orbW = fold.width
        let orbH = fold.height
        let bounds = DockLayout.orbBounds(in: size, bottom: edges.bottom, orbHeight: orbH)
        let spanX = max(1, bounds.maxX - bounds.minX)
        let spanY = max(1, bounds.maxY - bounds.minY)
        let baseOrigin = fold.origin
        let isDragging = dockFolded && dockOrbGestureActive && dockOrbDragging
        let clampedDrag = CGPoint(
            x: min(max(baseOrigin.x + dockOrbDragOffset.width, bounds.minX), bounds.maxX),
            y: min(max(baseOrigin.y + dockOrbDragOffset.height, bounds.minY), bounds.maxY)
        )
        // Follow the finger 1:1 while dragging (no jarring mid-drag jump across the Dynamic Island);
        // snap smoothly into the nearest bezel pocket or clear of fixed right-column buttons on release.
        let position = isDragging ? clampedDrag : baseOrigin
        let symbol = dockFolded ? "switch.2" : collapseChevron(bar: expandedDock.bar, fold: fold)
        let label = dockFolded
            ? mobileActionLabel("展开控制栏", "Show the controls")
            : mobileActionLabel("收起控制栏", "Hide the controls")

        Button {
            if dockFolded {
                guard !dockOrbGestureActive, !dockOrbDragging else { return }
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                releaseInputState()
                withAnimation(accessibilityReduceMotion ? nil : .spring(response: 0.34, dampingFraction: 0.78)) {
                    dockFolded = false
                }
            } else {
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                closePanel()
                releaseInputState()
                withAnimation(accessibilityReduceMotion ? nil : .spring(response: 0.34, dampingFraction: 0.78)) {
                    dockFolded = true
                }
            }
        } label: {
            Image(systemName: symbol)
                .font(.system(size: dockFolded ? 17 : 15, weight: .semibold))
                .foregroundStyle(.white)
                .frame(width: orbW, height: orbH)
                .remoteAccentSurface(Capsule(), interactive: true)
                .scaleEffect(isDragging ? 1.08 : 1.0)
                .shadow(color: Color(red: 0.22, green: 0.64, blue: 1.0).opacity(isDragging ? 0.48 : 0.30),
                        radius: isDragging ? 12 : 6, y: 2)
                .animation(.easeOut(duration: 0.16), value: dockFolded)
                .animation(.easeOut(duration: 0.14), value: isDragging)
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .tutorialAnchor("dock.orb")
        .frame(width: orbW, height: orbH)
        .offset(x: position.x, y: position.y)
        .highPriorityGesture(
            DragGesture(minimumDistance: 5, coordinateSpace: .named("streamStage"))
                .updating($dockOrbGestureActive) { _, state, _ in
                    state = true
                }
                .onChanged { value in
                    guard dockFolded else { return }
                    dockOrbDragging = true
                    dockOrbDragOffset = value.translation
                }
                .onEnded { value in
                    guard dockFolded else { return }
                    let projX = baseOrigin.x + value.translation.width
                        + (value.predictedEndTranslation.width - value.translation.width) * 0.35
                    let projY = baseOrigin.y + value.translation.height
                        + (value.predictedEndTranslation.height - value.translation.height) * 0.35
                    let snapped = DockLayout.snapOrbOrigin(
                        projectedX: projX,
                        projectedY: projY,
                        in: size,
                        bottom: edges.bottom,
                        leftBezel: expandedDock.leftBezel,
                        rightBezel: expandedDock.rightBezel,
                        cutoutRect: expandedDock.cutoutRect,
                        orbHeight: orbH,
                        avoidRects: avoidRects
                    )
                    UIImpactFeedbackGenerator(style: .soft).impactOccurred()
                    let snapSpring: Animation? = accessibilityReduceMotion
                        ? nil
                        : .spring(response: 0.38, dampingFraction: 0.78, blendDuration: 0.08)
                    withAnimation(snapSpring) {
                        dockOrbXFraction = Double((snapped.x - bounds.minX) / spanX)
                        dockOrbYFraction = Double((snapped.y - bounds.minY) / spanY)
                        dockOrbDragOffset = .zero
                        dockOrbDragging = false
                    }
                }
        )
        .onChange(of: dockOrbGestureActive) { active in
            if !active && dockOrbDragging {
                dockOrbDragging = false
                dockOrbDragOffset = .zero
            }
        }
        .accessibilityLabel(label)
        .accessibilityIdentifier("stream.fold")
    }

    private func landscapeMicFrame(_ dock: DockLayout, in size: CGSize, edges: EdgeInsets) -> CGRect {
        let minTop = max(edges.top, 8)
        let maxTop = max(minTop, size.height - max(edges.bottom, 8) - 44)
        let span = max(1, maxTop - minTop)
        let desiredTop = min(max(minTop + span * CGFloat(min(max(micLandscapeYFraction, 0.0), 1.0)) + micDragOffsetY, minTop), maxTop)
        let micHit: CGFloat = 44
        let obstacles = [dock.rotateKey, dock.allDisplays, dock.fold, dock.bar, dock.keyboardKey, dock.cutoutRect]
            .compactMap { $0 }
        let leftX: CGFloat = dock.leftBezel >= micHit ? max(4, (dock.leftBezel - micHit) / 2) : 8
        let rightX: CGFloat = dock.rightBezel >= micHit ? (size.width - dock.rightBezel + max(4, (dock.rightBezel - micHit) / 2)) : max(8, size.width - micHit - 8)
        func clear(_ r: CGRect) -> Bool {
            !obstacles.contains(where: { r.intersects($0.insetBy(dx: -2, dy: -4)) })
        }
        // Sample free vertical slots on the left bezel first, then opposite bezel, picking nearest non-overlapping slot.
        let step: CGFloat = 8
        var best: CGRect?
        var bestScore = CGFloat.greatestFiniteMagnitude
        for (colIdx, colX) in [leftX, rightX].enumerated() {
            var y = minTop
            while y <= maxTop + 0.5 {
                let cy = min(y, maxTop)
                let cand = CGRect(x: colX, y: cy, width: micHit, height: micHit)
                if clear(cand) {
                    let score = abs(cy - desiredTop) + CGFloat(colIdx) * 180
                    if score < bestScore {
                        bestScore = score
                        best = cand
                    }
                }
                y += step
            }
        }
        if let best { return best }
        // Both bezels completely packed (e.g. 12 mini Zoom L-R with all controls open): tuck just inside left bezel top.
        let inwardX = min(max(dock.leftBezel + 6, 8), max(8, size.width - micHit - 8))
        return CGRect(x: inwardX, y: minTop, width: micHit, height: micHit)
    }

    @ViewBuilder
    private func content(of panel: StreamPanel, dock: DockLayout, landscape: Bool) -> some View {
        switch panel {
        case .display:
            DisplayPanel(
                peer: peer, core: streamStatus?.isCoreEngine == true, guest: activeLinkMode == "guest",
                activeDisplay: streamStatus?.active_display_id,
                canvas: desktopCanvas, landscape: landscape, zoom: currentZoom, switching: $switchingDisplay,
                baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken,
                options: $options, fitWindow: $fitWindow, snapshot: $displayChoices,
                setZoom: { inputSession.canvas?.setZoom($0) },
                fill: { inputSession.canvas?.fillVideoArea() },
                showAll: { closePanel(); showingOverview = true },
                select: selectDisplay, panelWidth: dock.panel.width, restart: retryManually, notice: { flash($0) })
        case .controls:
            ControlPanel(
                peer: peer, route: liveLinkBadgeText,
                line: streamStatus?.isCoreEngine == true && streamHasVideo && activeLinkMode != "guest" ? streamStatus?.line : nil,
                pick: pickLine, locked: streamStatus?.desktop_state == "lock_screen",
                options: $options, core: streamStatus?.isCoreEngine == true,
                micActive: micActive, micBusy: micBusy, micDevice: micDevice, micLevel: micLevel,
                toggleMic: { toggleMicrophone() },
                baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken,
                open: { closePanel(); tool = $0 },
                unlock: { closePanel(); unlock(askAgain: $0) },
                power: { closePanel(); pendingPower = $0 },
                disconnect: disconnect, notice: { flash($0) }, panelWidth: dock.panel.width)
        case .input:
            InputPanel(landscape: landscape, mode: $options.touchMode, zoomEnabled: $focusEnabled, zoomScale: $focusScale,
                       showGestures: { closePanel(); tool = .gestures },
                       showTutorial: { closePanel(); withAnimation(.easeOut(duration: 0.2)) { showingTutorial = true } },
                       panelWidth: dock.panel.width)
        }
    }

    private func pickLine(_ line: StreamLine) {
        guard line != streamStatus?.line?.line, RustCoreBridge.coreSetLine(line) else { return }
        // Shown at once. The next status tells what the phone core made of it.
        streamStatus?.line?.chosen = line.rawValue
        streamStatus?.line?.switching = true
    }

    /// The line this computer was last reached on is the first choice next time.
    private func remember(_ line: LineStatusModel) {
        guard !line.switching, let chosen = StreamLine(rawValue: line.chosen), chosen != StreamLine.saved(for: peer.id) else { return }
        UserDefaults.standard.set(chosen.rawValue, forKey: StreamLine.key(peer.id))
    }

    private func togglePanel(_ next: StreamPanel) {
        releaseInputState()
        offerCopy(at: nil)
        if panel != next {
            if next == .display, streamStatus?.isCoreEngine == true {
                displayChoices = RustCoreBridge.coreGetDisplays()
            } else if next == .controls, let fresh = RustCoreBridge.streamStatus() {
                streamStatus = fresh.presentation(route: true)
            }
        }
        panel = panel == next ? nil : next
    }

    @discardableResult
    private func closePanel() -> Bool {
        guard panel != nil else { return false }
        panel = nil
        tutorialScrollToFilterToken = 0
        return true
    }

    /// The computer does not say whether something is selected. A drag or a double tap usually does.
    private func offerCopy(at point: CGPoint?) {
        copyTask?.cancel()
        withAnimation(accessibilityReduceMotion ? nil : .easeOut(duration: 0.16)) { copyAt = point }
        guard point != nil else { return }
        copyTask = Task {
            try? await Task.sleep(nanoseconds: 4_000_000_000)
            if !Task.isCancelled { withAnimation(accessibilityReduceMotion ? nil : .easeOut(duration: 0.16)) { copyAt = nil } }
        }
    }

    private func copyButton(at point: CGPoint, in canvas: CGRect) -> some View {
        // Above the finger, or below it near the top edge.
        let y = point.y > 76 ? point.y - 52 : point.y + 52
        return Button {
            offerCopy(at: nil)
            copySelection()
        } label: {
            Text(mobileActionLabel("复制", "Copy"))
                .font(.subheadline.weight(.medium))
                .padding(.horizontal, 18)
                .frame(minWidth: 64, minHeight: 44)
                .contentShape(Capsule())
                .remoteSurface(Capsule(), interactive: true)
        }
        .buttonStyle(.plain)
        .fixedSize()
        .position(x: canvas.minX + min(max(point.x, min(canvas.width * 0.4, max(44, copyHalfWidth))),
                                        max(min(canvas.width * 0.4, max(44, copyHalfWidth)), canvas.width - min(canvas.width * 0.4, max(44, copyHalfWidth)))),
                  y: canvas.minY + min(max(y, 30), max(30, canvas.height - 30)))
        .transition(.opacity)
        .accessibilityIdentifier("stream.copy")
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
            let resting = EdgeInsets(top: 0, leading: edges.leading, bottom: localQuarterTurn ? 0 : safe.bottom, trailing: edges.trailing)
            let size = CGSize(width: bounds.size.width + edges.leading + edges.trailing,
                              height: max(1, bounds.size.height + edges.bottom - inset))
            let full = localQuarterTurn ? CGSize(width: bounds.size.height, height: bounds.size.width)
                : CGSize(width: size.width, height: bounds.size.height + safe.bottom)
            let landscape = physicalWide != localQuarterTurn
            let area = dock(in: full, landscape: landscape, edges: resting).canvas.size
            // The picture had this much room before the keyboard came up.
            let before = dock(in: full, landscape: landscape, edges: resting, folded: dockFolded).canvas.size
            streamLayers(size: localQuarterTurn ? CGSize(width: size.height, height: size.width) : size,
                         landscape: landscape, typingWindow: inset > 0 ? before : nil, edges: edges, above: localQuarterTurn ? 0 : safe.top)
                .onAppear { desktopWindow = full; desktopCanvas = area; desktopLandscape = landscape; findHousing() }
                .onChange(of: full) { desktopWindow = $0; desktopLandscape = landscape; findHousing() }
                .onChange(of: landscape) { desktopLandscape = $0 }
                .onChange(of: area) { desktopCanvas = $0 }
                .frame(width: localQuarterTurn ? size.height : size.width,
                       height: localQuarterTurn ? size.width : size.height)
                .rotationEffect(localQuarterTurn ? .degrees(90) : .zero)
                .position(x: size.width * 0.5 - edges.leading, y: size.height * 0.5)
                .onChange(of: physicalWide) { _ in
                    rotationRequest &+= 1
                    localQuarterTurn = false
                    if !systemKeyboardActive {
                        dockedKeyboardInset = 0
                    }
                    releaseInputState()
                }
                .onChange(of: systemKeyboardActive) { active in
                    if !active {
                        dockedKeyboardInset = 0
                    } else if localQuarterTurn {
                        localQuarterTurn = false
                    }
                }
        }
        .background {
            if systemKeyboardActive {
                DockedKeyboardInsetReader { dockedKeyboardInset = $0 }
                    .allowsHitTesting(false)
            }
        }
        .background(backdrop.color.ignoresSafeArea())
        .ignoresSafeArea(.keyboard)
        .statusBarHidden()
        .onReceive(NotificationCenter.default.publisher(for: UIDevice.orientationDidChangeNotification)) { _ in findHousing() }
        .onReceive(NotificationCenter.default.publisher(for: PictureFilter.changed)) { _ in tutorialFilterToken &+= 1 }
        .onAppear {
            options.touchMode = TouchControlMode(rawValue: savedTouchMode) ?? .directTouch
        }
        .task(id: resizeKey) { await syncDesktopSize() }
        .task(id: "\(streamHasVideo)-\(streamGeneration)-\(streamStatus?.active_display_id ?? "")-\(options.displayMode.rawValue)") {
            guard streamHasVideo, streamStatus?.isCoreEngine == true else { return }
            if let next = RustCoreBridge.coreGetDisplays(), next.ok {
                displayChoices = next
            }
        }
        .task(id: streamRetryToken) {
            await runStream(retryToken: streamRetryToken)
        }
        .onDisappear {
            copyTask?.cancel()
            streamRequested = false
            stopLiveStream()
            if !isLeaving {
                let forced = didForceLandscape
                didForceLandscape = false
                rememberLandscapeInBackground = false
                AppOrientationDelegate.restorePortraitIfNeeded(forcedLandscape: forced)
                streamStatus = nil
                reconnecting = false
                streamStartError = streamStartError ?? mobileActionLabel("画面已停止", "The picture stopped")
            }
        }
        .onChange(of: streamStatus?.active_display_id) { _ in if !overview.leaving { showingOverview = false } }
        .onChange(of: streamGeneration) { _ in showingOverview = false; copyAt = nil }
        .onChange(of: streamHasVideo) { ready in
            if !ready {
                showingOverview = false
                copyAt = nil
                if panel != .controls { closePanel() }
            }
        }
        .onChange(of: anyModalSheetPresented) { presented in
            if presented {
                releaseInputState()
                systemKeyboardActive = false
            } else {
                focusTriggerToken &+= 1
            }
        }
        .onChange(of: streamStatus?.desktop_state) { state in
            guard let state else { return }
            let locked = state == "lock_screen"
            if locked { lockedMeanwhile = sawDesktop } else { sawDesktop = true; lockedMeanwhile = false }
        }
        .task(id: streamHasVideo && streamStatus?.desktop_state == "lock_screen") { await askForPassword() }
        .task(id: streamHasVideo && !tutorialCompleted && !showingOverview && panel == nil) {
            guard streamHasVideo, !tutorialCompleted, !showingOverview, panel == nil else { return }
            try? await Task.sleep(nanoseconds: 350_000_000)
            guard !Task.isCancelled, streamHasVideo, !tutorialCompleted, !showingOverview, panel == nil else { return }
            withAnimation(.easeOut(duration: 0.24)) { showingTutorial = true }
        }
        .onChange(of: scenePhase) { phase in
            updateStreamAudioMute()
            if phase != .active {
                trace.backdrop = nil
                showingOverview = false
                dockOrbDragging = false
                dockOrbDragOffset = .zero
            }
            if phase == .active {
                focusTriggerToken &+= 1
                if !isLeaving && (didForceLandscape || rememberLandscapeInBackground) {
                    let releaseAfterSettle = !didForceLandscape
                    AppOrientationDelegate.reapplyLandscapeIfLocked()
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) {
                        guard !isLeaving, didForceLandscape || rememberLandscapeInBackground else { return }
                        AppOrientationDelegate.reapplyLandscapeIfLocked()
                    }
                    if releaseAfterSettle {
                        DispatchQueue.main.asyncAfter(deadline: .now() + 0.45) {
                            guard !isLeaving, !didForceLandscape else { return }
                            rememberLandscapeInBackground = false
                            AppOrientationDelegate.lockLandscape(false)
                        }
                    }
                }
                if micResumeOnActive && !micActive && !micBusy && streamHasVideo && streamStatus?.isCoreEngine == true {
                    resumeMicrophoneIfWanted()
                }
            } else {
                if !isLeaving {
                    let sceneLandscape = inputSession.canvas?.window?.windowScene?.interfaceOrientation.isLandscape == true
                    if didForceLandscape || sceneLandscape {
                        rememberLandscapeInBackground = true
                        AppOrientationDelegate.lockLandscape(true)
                    }
                }
                releaseInputState()
                if phase == .background && micActive {
                    micResumeOnActive = true
                    turnOffMicrophone(notifyHost: true, clearResume: false)
                }
            }
        }
        .onChange(of: options.localAudioMuted) { _ in updateStreamAudioMute() }
        .onChange(of: options.effectiveBitrateKbps(on: link.kind)) { kbps in
            // Also while it connects: the core keeps the limit for the session that starts.
            Task { try? await RustCoreBridge.coreSetBitrate(bitrateKbps: kbps) }
        }
        .onChange(of: systemKeyboardActive) { active in
            if !active { releaseInputState() }
        }
        .onChange(of: options.touchMode) { mode in
            savedTouchMode = mode.rawValue
            releaseInputState()
            inputSession.canvas?.resetZoom()
        }
        .sheet(item: $tool, content: sheet)
        .sheet(isPresented: $askingPassword) {
            UnlockSheet(refused: savedPasswordFailed) { password, save in unlock(with: password, save: save) }
        }
        .alert(pendingPower?.title ?? "", isPresented: Binding(get: { pendingPower != nil }, set: { if !$0 { pendingPower = nil } }),
               presenting: pendingPower) { action in
            Button(mobileActionLabel("取消", "Cancel"), role: .cancel) {}
            Button(action.button, role: .destructive) { run(action) }
        } message: { Text($0.message) }
    }

    @ViewBuilder
    private func sheet(_ tool: StreamTool) -> some View {
        switch tool {
        case .terminal:
            TerminalView(hostName: peer.hostname, hostOS: peer.os, baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken)
        case .files:
            FileTransferSheet(hostName: peer.hostname, baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken)
        case .clipboard:
            ClipboardSyncSheet(
                hostName: peer.hostname, baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken,
                coreGeneration: streamStatus?.isCoreEngine == true ? streamGeneration : nil,
                sessionReady: streamGeneration > 0 && streamStatus?.connected == true)
        case .gestures:
            NavigationStack {
                GestureGuide().toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button(mobileActionLabel("完成", "Done")) { self.tool = nil }
                    }
                }
            }
        }
    }

    private func findHousing() {
        // Re-check immediately and after transition settles so 180-degree flips never stick on stale orientation.
        func sample() {
            guard let scene = inputSession.canvas?.window?.windowScene else { return }
            housingLeft = scene.interfaceOrientation != .landscapeLeft
        }
        DispatchQueue.main.async { sample() }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.12) { sample() }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.40) { sample() }
    }

    private func rotateStream(landscape: Bool) {
        closePanel()
        offerCopy(at: nil)
        releaseInputState()
        systemKeyboardActive = false
        rotationRequest &+= 1
        let request = rotationRequest
        if localQuarterTurn {
            localQuarterTurn = false
            return
        }
        guard let scene = inputSession.canvas?.window?.windowScene else { return }
        if !landscape {
            didForceLandscape = true
            rememberLandscapeInBackground = true
            AppOrientationDelegate.lockLandscape(true, requestUpdate: false)
        } else {
            didForceLandscape = false
            rememberLandscapeInBackground = false
            AppOrientationDelegate.lockLandscape(false, requestUpdate: false)
        }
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

    private func closeOverview() {
        Task {
            await overview.close()
            showingOverview = false
        }
    }

    private func selectDisplay(_ display: RemoteDisplayInfo) {
        guard display.id != displayChoices?.active_display_id else { return closeOverview() }
        Task {
            // The chosen picture grows to full size and stays there until the computer sends
            // that display as the main picture with the matching aspect ratio.
            let before = inputSession.canvas?.decoder.keyframes ?? 0
            let oldAspect = videoSize.height > 0 ? videoSize.width / videoSize.height : 0
            let newAspect = display.height > 0 ? CGFloat(display.width) / CGFloat(display.height) : 0
            let aspectChanged = oldAspect > 0 && newAspect > 0 && abs(oldAspect - newAspect) / max(oldAspect, newAspect) > 0.03
            async let grown: Void = showingOverview ? overview.close(on: display.id) : ()
            let switched = await switchDisplay(display)
            await grown
            if showingOverview {
                for step in 0..<90 {
                    guard switched else { break }
                    let keyframes = inputSession.canvas?.decoder.keyframes ?? before
                    if keyframes > before {
                        if !aspectChanged || step >= 25 {
                            break
                        }
                        if let dim = inputSession.canvas?.decoder.decodedDimensions, dim.height > 0 {
                            let decodedAspect = dim.width / dim.height
                            if abs(decodedAspect - newAspect) / max(decodedAspect, newAspect) <= 0.05 {
                                break
                            }
                        }
                    }
                    try? await Task.sleep(nanoseconds: 16_000_000)
                }
                await overview.finish()
                showingOverview = false
            }
            if !switched {
                flash(mobileActionLabel("显示器没有切换，请重试", "The display did not change. Try again."))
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
        releaseInputState()
        do {
            try await RustCoreBridge.switchDisplay(generation: generation, id: display.id)
            guard generation == streamGeneration, !isLeaving else { return false }
            let route = panel == .controls
            let (freshStatus, freshDisplays) = await Task.detached(priority: .userInitiated) {
                (RustCoreBridge.streamStatus(), RustCoreBridge.coreGetDisplays())
            }.value
            guard generation == streamGeneration, !isLeaving else { return false }
            if let freshStatus {
                let next = freshStatus.presentation(route: route)
                if streamStatus != next { streamStatus = next }
            }
            if let freshDisplays, freshDisplays.ok {
                displayChoices = freshDisplays
            }
            let targetW = Int(freshStatus?.width ?? 0) > 0 ? Int(freshStatus!.width!) : Int(display.width)
            let targetH = Int(freshStatus?.height ?? 0) > 0 ? Int(freshStatus!.height!) : Int(display.height)
            if targetW > 0 && targetH > 0 {
                inputSession.canvas?.streamSize = CGSize(width: targetW, height: targetH)
            }
            options.targetDisplayId = display.id
            resetViewport()
            return true
        } catch {
            return false
        }
    }

    private func resetViewport() {
        inputSession.canvas?.resetZoom()
    }

    private var takenOver: String? {
        streamStatus?.taken_over_by.map { name in
            name.isEmpty ? mobileActionLabel("已被另一台设备接手", "Taken over by another device")
                         : mobileActionLabel("已被 \(name) 接手", "Taken over by \(name)")
        }
    }

    /// Centered over the last picture while the connection returns.
    private var reconnectingBar: some View {
        ZStack {
            Color.black.opacity(0.28).allowsHitTesting(false)
            HStack(spacing: 4) {
                ProgressView().tint(.primary).controlSize(.small)
                Text(link.online ? mobileActionLabel("正在重新连接", "Reconnecting")
                                 : mobileActionLabel("没有网络", "No network"))
                    .font(.subheadline.weight(.medium))
                    .padding(.leading, 6)
                Button(action: link.nudge) {
                    Image(systemName: "arrow.clockwise").frame(width: 44, height: 44).contentShape(Rectangle())
                }
                .accessibilityLabel(mobileActionLabel("立即重试", "Try now"))
                Button(action: cancelReconnect) {
                    Image(systemName: "xmark").frame(width: 44, height: 44).contentShape(Rectangle())
                }
                .accessibilityLabel(mobileActionLabel("取消重连", "Stop reconnecting"))
            }
            .buttonStyle(.plain)
            .padding(.leading, 16)
            .remoteSurface(Capsule())
            .padding(.horizontal, 24)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .center)
    }

    @ScaledMetric(relativeTo: .subheadline) private var copyHalfWidth: CGFloat = 48

    private var streamLoadingOverlay: some View {
        let raw = streamStartError ?? takenOver ?? streamStatus?.status_text
        let message = raw.map(Self.localizeStreamError) ?? mobileActionLabel("没有连上", "Could not connect")
        return GeometryReader { geo in
            ZStack {
                Color.black.opacity(0.28).allowsHitTesting(false)
                ScrollView(.vertical, showsIndicators: true) {
                    VStack(spacing: 12) {
                        if streamEnded {
                            Image(systemName: takenOver == nil ? "exclamationmark.triangle.fill" : "rectangle.2.swap")
                                .font(.title2)
                                .foregroundColor(.orange)
                            Text(message)
                                .font(.subheadline.weight(.medium))
                                .foregroundStyle(.primary)
                                .multilineTextAlignment(.center)
                            if dynamicTypeSize.isAccessibilitySize {
                                VStack(spacing: 8) {
                                    Button(takenOver == nil ? mobileActionLabel("重试连接", "Try again") : mobileActionLabel("接回", "Take back"),
                                           action: retryManually)
                                    .mobileButton(prominent: true)
                                    .controlSize(.small)
                                    .frame(maxWidth: .infinity)

                                    Button(mobileActionLabel("打开终端", "Open terminal")) {
                                        tool = .terminal
                                    }
                                    .mobileButton()
                                    .tint(.primary)
                                    .controlSize(.small)
                                    .frame(maxWidth: .infinity)

                                    Button(mobileActionLabel("返回", "Back"), action: disconnect)
                                    .mobileButton()
                                    .tint(.primary)
                                    .controlSize(.small)
                                    .frame(maxWidth: .infinity)
                                }
                            } else {
                                ViewThatFits(in: .horizontal) {
                                    HStack(spacing: 12) {
                                        Button(takenOver == nil ? mobileActionLabel("重试连接", "Try again") : mobileActionLabel("接回", "Take back"),
                                               action: retryManually)
                                        .mobileButton(prominent: true)
                                        .controlSize(.small)
                                        .lineLimit(1)

                                        Button(mobileActionLabel("打开终端", "Open terminal")) {
                                            tool = .terminal
                                        }
                                        .mobileButton()
                                        .tint(.primary)
                                        .controlSize(.small)
                                        .lineLimit(1)

                                        Button(mobileActionLabel("返回", "Back"), action: disconnect)
                                        .mobileButton()
                                        .tint(.primary)
                                        .controlSize(.small)
                                        .lineLimit(1)
                                    }
                                    VStack(spacing: 8) {
                                        Button(takenOver == nil ? mobileActionLabel("重试连接", "Try again") : mobileActionLabel("接回", "Take back"),
                                               action: retryManually)
                                        .mobileButton(prominent: true)
                                        .controlSize(.small)
                                        .frame(maxWidth: .infinity)

                                        HStack(spacing: 8) {
                                            Button(mobileActionLabel("打开终端", "Open terminal")) {
                                                tool = .terminal
                                            }
                                            .mobileButton()
                                            .tint(.primary)
                                            .controlSize(.small)

                                            Button(mobileActionLabel("返回", "Back"), action: disconnect)
                                            .mobileButton()
                                            .tint(.primary)
                                            .controlSize(.small)
                                        }
                                    }
                                }
                            }
                        }
                    }
                    .padding(.horizontal, 20)
                    .padding(.vertical, 18)
                    .frame(maxWidth: .infinity)
                }
                .frame(maxWidth: 380, maxHeight: max(140, geo.size.height - 32))
                .fixedSize(horizontal: false, vertical: true)
                .remoteSurface(RoundedRectangle(cornerRadius: Corner.large, style: .continuous))
                .padding(.horizontal, 16)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .center)
        }
    }

    static func localizeStreamError(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return mobileActionLabel("没有连上", "Could not connect") }
        let lower = trimmed.lowercased()
        if trimmed.contains("屏幕录制") {
            return mobileActionLabel(
                "目标 Mac 未授予「屏幕录制」权限，请在系统设置 → 隐私与安全性 → 屏幕录制中重新勾选 FastDesk 并重启",
                "Screen Recording permission is not enabled for FastDesk on this Mac. Re-enable it in System Settings → Privacy & Security → Screen Recording, then restart FastDesk."
            )
        }
        if trimmed.contains("工作区鉴权失败") {
            return mobileActionLabel("工作区密钥不匹配或版本不兼容", "Workspace key mismatch or incompatible version.")
        }
        if trimmed.contains("设备未获授权") {
            return mobileActionLabel("此设备未获授权，请更新设备列表后重试", "This device is not authorized. Refresh the device list and try again.")
        }
        if trimmed.contains("还没核对完设备列表") {
            return mobileActionLabel("电脑正在核对设备列表，请稍后再试", "The computer is still checking the device list. Try again in a moment.")
        }
        if trimmed.contains("另一台设备正在控制") {
            return mobileActionLabel("另一台设备正在控制这台电脑", "Another device is controlling this computer.")
        }
        if lower.contains("read control") || lower.contains("write control") || lower.contains("connection lost")
            || lower.contains("connection closed") || lower.contains("backend_start_failed") {
            return mobileActionLabel("连接已中断，请重试", "Connection lost. Try again.")
        }
        if lower.contains("timeout") || lower.contains("timed out") {
            return mobileActionLabel("连接超时，请检查网络或电脑端状态", "Connection timed out. Check the network or computer.")
        }
        if lower.contains("rejected fastdesk core") {
            return mobileActionLabel("电脑拒绝了连接，请重试", "The computer refused the connection. Try again.")
        }
        return trimmed
    }

    // MARK: - Native Keyboard Input Routing & Sticky Modifier Handling

    private func toggleNativeKeyboard() {
        guard streamHasVideo else { return }
        tutorialKeyboardToken &+= 1
        closePanel()
        offerCopy(at: nil)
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

    private func sendSoftKey(vk: Int16, extended: Bool, modifiers: UInt8 = 0) {
        guard inputSession.acceptsInput else { return }
        let stickyMask = stickyModifiers.activeMask
        let events = HardwareKeyMapper.wrapKeyPress(vk: vk, extended: extended, modifiers: stickyMask | modifiers)
        inputSession.sendTextOrdered(events)
        if stickyMask != 0 {
            _ = stickyModifiers.consumeOneShots()
        }
    }

    /// Ctrl+C would stop the running program in a terminal without a selection.
    /// Ctrl+Insert only ever copies.
    private func copySelection() {
        guard inputSession.acceptsInput else { return }
        // Paste now means this copy, also when it is a file that never reaches this device.
        sharedPasteboard = UIPasteboard.general.changeCount
        inputSession.sendTextOrdered(peer.isMacOS
            ? HardwareKeyMapper.wrapKeyPress(vk: 0x43, extended: false, modifiers: HardwareKeyMapper.modMeta)
            : HardwareKeyMapper.wrapKeyPress(vk: 0x2D, extended: true, modifiers: HardwareKeyMapper.modCtrl))
    }

    /// Bring over what was copied on this device, then paste it on the computer. Nothing is read
    /// again while both already hold the same content, so iOS asks for permission less often.
    private func paste() {
        guard inputSession.acceptsInput else { return }
        let board = UIPasteboard.general
        guard board.changeCount != sharedPasteboard, board.hasStrings || board.hasImages else { return pressPaste() }
        let change = board.changeCount
        let core = streamStatus?.isCoreEngine == true ? streamGeneration : nil
        Task {
            do {
                if let text = board.string, !text.isEmpty {
                    try await RustCoreBridge.pushClipboardText(baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken,
                                                               text: text, coreGeneration: core)
                } else if let png = board.image?.pngData() {
                    try await RustCoreBridge.pushClipboardPNG(baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken, data: png)
                } else {
                    return flash(mobileActionLabel("没有可以粘贴的内容", "Nothing to paste"))
                }
                sharedPasteboard = change
                pressPaste()
            } catch {
                flash(mobileActionLabel("没有粘贴：\(error.localizedDescription)", "Could not paste: \(error.localizedDescription)"))
            }
        }
    }

    private func pressPaste() {
        guard inputSession.acceptsInput else { return }
        inputSession.sendTextOrdered(HardwareKeyMapper.wrapKeyPress(
            vk: 0x56, extended: false, modifiers: peer.isMacOS ? HardwareKeyMapper.modMeta : HardwareKeyMapper.modCtrl))
    }

    /// Text or an image copied on the computer is ready to paste on this device.
    private func receiveCopied() async {
        guard scenePhase == .active,
              let copied = await RustCoreBridge.takeCopied(generation: streamGeneration),
              copied.putOnPasteboard(localOnly: true) else { return }
        sharedPasteboard = UIPasteboard.general.changeCount
        flash(mobileActionLabel("已复制到这台设备", "Copied to this device"))
    }

    private func sendUnicodeText(_ text: String) {
        inputSession.sendUnicodeText(
            text,
            baseURL: tunnel.sidecarBaseURL,
            trustToken: config.trustToken,
            failed: { flash(Self.notTyped(text, because: $0)) }
        )
    }

    /// The core has already tried again for a while.
    private static func notTyped(_ text: String, because reason: String) -> String {
        let line = text.replacingOccurrences(of: "\n", with: " ")
        let what = line.count > 16 ? line.prefix(15) + "…" : line
        switch reason {
        case "connection_lost":
            return mobileActionLabel("连接中断，“\(what)”没有输入到电脑", "The connection was lost. “\(what)” was not typed.")
        case "desktop_blocked":
            return mobileActionLabel("电脑已锁屏，或正在显示管理员窗口，现在不能输入文字", "The computer is locked or shows an administrator window. It accepts no text now.")
        default:
            return mobileActionLabel("“\(what)”没有输入到电脑：\(reason)", "“\(what)” was not typed: \(reason)")
        }
    }

    private func handleCanvasInputEvents(_ events: [DecodedInputEvent]) {
        guard inputSession.acceptsInput else { return }
        if showingTutorial {
            for ev in events {
                switch ev {
                case .mouseButton(let pressed, let button):
                    if button == 1 {
                        tutorialLeftHeld = pressed
                        if pressed { tutorialLeftClickToken &+= 1 }
                    } else if button == 3 && pressed {
                        tutorialRightClickToken &+= 1
                    }
                case .mouseMoveRel(let dx, let dy) where dx != 0 || dy != 0:
                    tutorialMoveToken &+= 1
                    if tutorialLeftHeld { tutorialDragToken &+= 1 }
                case .mouseMoveAbs:
                    tutorialMoveToken &+= 1
                    if tutorialLeftHeld { tutorialDragToken &+= 1 }
                case .highResScroll(let dv, let dh) where dv != 0 || dh != 0:
                    tutorialScrollToken &+= 1
                case .keyboard(_, let down, _) where down && !systemKeyboardActive:
                    tutorialThreeFingerToken &+= 1
                default:
                    break
                }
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
        reconnecting = false
        streamStartError = nil
        streamRequested = true
        streamRetryToken &+= 1
    }

    private func cancelReconnect() {
        streamRequested = false
        streamRetryToken &+= 1
        stopLiveStream()
        reconnecting = false
        streamStartError = mobileActionLabel("已取消自动重连", "Reconnecting was stopped")
    }

    private func disconnect() {
        guard !isLeaving else { return }
        isLeaving = true
        streamRequested = false
        streamRetryToken &+= 1
        stopLiveStream()
        closePanel()
        let forced = didForceLandscape
        didForceLandscape = false
        rememberLandscapeInBackground = false
        AppOrientationDelegate.restorePortraitIfNeeded(forcedLandscape: forced)
        onDisconnect()
    }

    private func stopLiveStream(keepPicture: Bool = false) {
        if micActive {
            turnOffMicrophone(notifyHost: false, clearResume: !keepPicture)
        } else if !keepPicture {
            micResumeOnActive = false
        }
        syncStreamAudio(active: false)
        releaseInputState()
        inputSession.suspend()
        systemKeyboardActive = false
        if ownsStream {
            streamGeneration = 0
            if tool == .clipboard { tool = nil }
            RustCoreBridge.stopStream()
            ownsStream = false
        }
        inputSession.canvas?.resetVideoDecoder(keepPicture: keepPicture)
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

    private var liveMicPill: some View {
        Button {
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            toggleMicrophone()
        } label: {
            ZStack(alignment: .topTrailing) {
                Image(systemName: "mic.fill")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(Color.red)
                    .frame(width: 28, height: 28)
                    .remoteSurface(Circle(), interactive: true)
                Circle()
                    .fill(Color.red)
                    .frame(width: 5.5, height: 5.5)
                    .scaleEffect(1.0 + CGFloat(micLevel) * 0.45)
                    .animation(.easeOut(duration: 0.1), value: micLevel)
                    .offset(x: -1, y: 1)
            }
            .frame(width: 36, height: 36)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(micBusy)
        .accessibilityLabel(mobileActionLabel("关闭远程麦克风", "Stop remote microphone"))
        .accessibilityIdentifier("stream.mic.pill")
    }

    private func toggleMicrophone() {
        guard !micBusy else { return }
        if micActive {
            turnOffMicrophone(notifyHost: true, clearResume: true)
            return
        }
        startMicrophone(resuming: false)
    }

    private func resumeMicrophoneIfWanted() {
        guard micResumeOnActive, !micActive, !micBusy, !isLeaving,
              scenePhase == .active, streamHasVideo, streamStatus?.isCoreEngine == true else { return }
        startMicrophone(resuming: true)
    }

    private func startMicrophone(resuming: Bool) {
        micBusy = true
        Task { @MainActor in
            let granted = await withCheckedContinuation { cont in
                AVAudioSession.sharedInstance().requestRecordPermission { ok in
                    cont.resume(returning: ok)
                }
            }
            guard granted else {
                micBusy = false
                micResumeOnActive = false
                if !resuming {
                    flash(mobileActionLabel("请在系统设置中允许 FastDesk 使用麦克风", "Allow FastDesk to use the microphone in Settings"), warning: true)
                }
                return
            }
            do {
                let res = try await RustCoreBridge.coreSetMicrophone(enabled: true)
                micBusy = false
                if res.active {
                    micActive = true
                    micResumeOnActive = true
                    micDevice = res.deviceName
                    let gen = audioGeneration ?? RustCoreBridge.coreAudioGeneration()
                    StreamAudioPlayer.shared.setMicEnabled(true, generation: gen) { level in
                        Task { @MainActor in micLevel = level }
                    }
                    let label = resuming
                        ? mobileActionLabel("已恢复电脑麦克风", "Computer microphone resumed")
                        : (res.deviceName.isEmpty
                            ? mobileActionLabel("已接管电脑麦克风", "Computer microphone active")
                            : mobileActionLabel("已接管电脑麦克风（\(res.deviceName)）", "Using \(res.deviceName)"))
                    flash(label, warning: false)
                } else {
                    micResumeOnActive = false
                    let msg = res.message.isEmpty
                        ? mobileActionLabel("电脑端未就绪，无法接管麦克风", "Computer virtual microphone is not ready")
                        : Self.localizeMicMessage(res.message)
                    flash(msg, warning: true)
                }
            } catch {
                micBusy = false
                if !resuming {
                    flash(Self.localizeMicMessage(error.localizedDescription), warning: true)
                }
            }
        }
    }

    private func turnOffMicrophone(notifyHost: Bool, clearResume: Bool) {
        if clearResume { micResumeOnActive = false }
        let gen = audioGeneration ?? 0
        StreamAudioPlayer.shared.setMicEnabled(false, generation: gen)
        micActive = false
        micDevice = ""
        micLevel = 0
        guard notifyHost else { return }
        micBusy = true
        Task { @MainActor in
            _ = try? await RustCoreBridge.coreSetMicrophone(enabled: false)
            micBusy = false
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
        var plan = ReconnectPlan()
        var launchFailed = !startLiveStream(automatic: false)

        while canContinue() {
            let status = launchFailed ? nil : await Task.detached(priority: .utility) {
                RustCoreBridge.streamStatus()
            }.value
            guard canContinue() else { return }
            if let status {
                trace.observe(status)
                if status.clipboard_waiting == true { await receiveCopied() }
                if let line = status.line { remember(line) }
                let route = panel == .controls || (status.frames_received ?? 0) == 0
                let next = status.presentation(route: route)
                if streamStatus != next { streamStatus = next }
            }
            let terminal = launchFailed || status?.stage == "error" || status?.stage == "stopped"
            if terminal { trace.failed() }
            if terminal && tunnel.link_mode == "guest" { break }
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
                }
                if reconnecting { reconnecting = false }
                if micResumeOnActive && !micActive && !micBusy && scenePhase == .active && isCore {
                    resumeMicrophoneIfWanted()
                }
            }
            if healthy && isCore {
                if let since = healthySince {
                    if since.duration(to: clock.now) >= .seconds(5) { plan.reset() }
                } else {
                    healthySince = clock.now
                }
            } else {
                healthySince = nil
            }

            if terminal {
                stopLiveStream(keepPicture: sawCoreVideo)
                guard launchFailed ? sawCoreVideo : isCore, status?.host_refused != true,
                      status?.taken_over_by == nil,
                      let delay = plan.next(opened: sawCoreVideo) else {
                    reconnecting = false
                    return
                }

                // Until the first picture, keep showing the connection steps.
                reconnecting = sawCoreVideo
                if !sawCoreVideo { streamStatus = nil }
                do {
                    if try await link.wait(delay) { plan.reset() }
                } catch {
                    return
                }
                guard canContinue() else { return }
                streamStartError = nil
                streamStatus = nil
                launchFailed = !startLiveStream(automatic: sawCoreVideo)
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
        guard fitWindow, options.displayMode.usesVirtualDisplay,
              displayChoices?.supports_virtual_display != false else { return nil }
        return DesktopSize.matching(canvas: desktopCanvas, landscape: desktopLandscape,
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
        guard key.generation != 0, fitWindow, key.mode.usesVirtualDisplay, let target = key.size else {
            if !fitWindow || !key.mode.usesVirtualDisplay { requestedFit = nil }
            return
        }
        // Coalesce intermediate rotation and window-resize layouts. Keyboard
        // insets, pinch zoom and the floating toolbar never participate.
        do { try await Task.sleep(nanoseconds: 350_000_000) } catch { return }
        guard key == resizeKey, !isLeaving, !switchingDisplay else { return }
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
            flash(mobileActionLabel("电脑保留了原来的分辨率", "The computer kept its resolution"))
        }
    }

    private func startLiveStream(automatic: Bool) -> Bool {
        trace.beginStream()
        let supportsHEVC = VTIsHardwareDecodeSupported(kCMVideoCodecType_HEVC)
        if !supportsHEVC { options.chroma444 = false }

        let effectiveRelay: String? = {
            let cfgRelay = config.relayURL.trimmingCharacters(in: .whitespacesAndNewlines)
            if !cfgRelay.isEmpty { return cfgRelay }
            let peerRelay = peer.relay_url.trimmingCharacters(in: .whitespacesAndNewlines)
            return peerRelay.isEmpty ? nil : peerRelay
        }()

        let trimmedInvite = config.inviteCode.trimmingCharacters(in: .whitespacesAndNewlines)
        // A wrong password must not go out with every retry: too many lock the account.
        let savedUnlockPw = canUnlock && !lockedMeanwhile && (!automatic || sawDesktop) ? KeychainPasswordStore.load(for: peer.endpoint_id) : nil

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
            bitrate_kbps: options.effectiveBitrateKbps(on: link.kind),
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
            automatic: automatic,
            network: link.kind,
            line: StreamLine.saved(for: peer.id).rawValue,
            fallback_moonlight: nil
        )

        inputSession.canvas?.resetVideoDecoder(keepPicture: automatic)

        do {
            streamGeneration = try RustCoreBridge.coreStartStream(coreReq)
            ownsStream = true
            return true
        } catch {
            streamStartError = automatic
                ? mobileActionLabel("重新连接失败: \(error.localizedDescription)", "Could not reconnect: \(error.localizedDescription)")
                : mobileActionLabel("画面没有启动：\(error.localizedDescription)", "Could not start the picture: \(error.localizedDescription)")
            return false
        }
    }

    private func run(_ action: PowerAction) {
        Task {
            do {
                try await RustCoreBridge.sendSystemAction(baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken,
                                                          action: action.rawValue, enabled: nil)
                flash(action == .sleep ? mobileActionLabel("电脑正在睡眠", "Going to sleep") : mobileActionLabel("电脑正在重启", "Restarting"))
            } catch {
                flash(mobileActionLabel("没有成功：\(error.localizedDescription)", "That did not work: \(error.localizedDescription)"))
            }
        }
    }

    private var canUnlock: Bool { peer.isWindows && tunnel.link_mode != "guest" }

    /// The computer is still locked after connecting: ask for the password instead of leaving
    /// the user to find out how. A saved one was already sent and needs a moment to work.
    private func askForPassword() async {
        guard canUnlock, streamHasVideo, streamStatus?.desktop_state == "lock_screen",
              !askedPassword, !lockedMeanwhile else { return }
        let saved = KeychainPasswordStore.hasSavedPassword(for: peer.endpoint_id)
        do { try await Task.sleep(nanoseconds: saved ? 10_000_000_000 : 800_000_000) } catch { return }
        guard !askedPassword, !lockedMeanwhile, !anyModalSheetPresented, !systemKeyboardActive, !isLeaving else { return }
        askedPassword = true
        savedPasswordFailed = saved
        askingPassword = true
    }

    private func unlock(askAgain: Bool) {
        savedPasswordFailed = false
        guard !askAgain, let saved = KeychainPasswordStore.load(for: peer.endpoint_id), !saved.isEmpty else {
            askingPassword = true
            return
        }
        unlock(with: saved, save: false)
    }

    private func unlock(with password: String, save: Bool) {
        askedPassword = true
        let core = streamStatus?.isCoreEngine == true
        flash(mobileActionLabel("正在解锁", "Unlocking"))
        Task {
            do {
                // A second try with the same wrong password could lock the account, so there is
                // only one. The helper service is for sessions without the core connection.
                if core {
                    try await RustCoreBridge.coreUnlockDesktop(password: password)
                } else {
                    _ = try await RustCoreBridge.sidecarUnlockDesktop(
                        baseURL: tunnel.sidecarBaseURL, trustToken: config.trustToken, password: password)
                }
                if save, !KeychainPasswordStore.save(password: password, for: peer.endpoint_id) {
                    flash(mobileActionLabel("已解锁，但密码没有保存", "Unlocked, but the password was not saved"))
                } else {
                    flash(save ? mobileActionLabel("已解锁，密码已保存", "Unlocked. Password saved.") : mobileActionLabel("已解锁", "Unlocked"))
                }
            } catch {
                flash(mobileActionLabel("没有解锁：\(error.localizedDescription)", "Could not unlock: \(error.localizedDescription)"))
            }
        }
    }

    private static func localizeMicMessage(_ raw: String) -> String {
        if raw.contains("电脑端版本较旧") {
            return mobileActionLabel(
                "电脑端版本较旧，请先更新电脑端 FastDesk 后再使用麦克风",
                "The computer’s FastDesk is out of date. Update it to use the microphone."
            )
        }
        if raw.contains("电脑端未响应麦克风切换") {
            return mobileActionLabel(
                "电脑端未响应麦克风切换",
                "The computer did not respond to the microphone switch."
            )
        }
        return raw
    }

    private func flash(_ text: String, warning: Bool? = nil) {
        let isWarn = warning ?? (
            text.contains("版本较旧") || text.contains("out of date")
            || text.contains("未就绪") || text.contains("not ready")
            || text.contains("未检测到") || text.contains("未响应")
            || text.contains("没有") || text.contains("Could not")
            || text.contains("did not") || text.contains("保留了原来的分辨率")
            || text.contains("kept its resolution") || text.contains("允许 FastDesk")
            || text.contains("Allow FastDesk")
        )
        toastToken += 1
        let token = toastToken
        withAnimation(accessibilityReduceMotion ? nil : .default) {
            toastWarning = isWarn
            toastMessage = text
        }
        if UIAccessibility.isVoiceOverRunning { UIAccessibility.post(notification: .announcement, argument: text) }
        DispatchQueue.main.asyncAfter(deadline: .now() + (isWarn ? 3.4 : 1.8)) {
            if toastToken == token {
                withAnimation(accessibilityReduceMotion ? nil : .default) {
                    toastMessage = nil
                    toastWarning = false
                }
            }
        }
    }
}

/// Puts a view into a rectangle of the enclosing window.
private struct UnfoldTransitionModifier: ViewModifier {
    let x: CGFloat
    let y: CGFloat
    let anchor: UnitPoint
    let opacity: Double
    func body(content: Content) -> some View {
        content
            .scaleEffect(x: x, y: y, anchor: anchor)
            .opacity(opacity)
    }
}

private struct Placed: ViewModifier {
    let rect: CGRect
    init(_ rect: CGRect) { self.rect = rect }
    func body(content: Content) -> some View {
        content.frame(width: rect.width, height: rect.height)
            .padding(.leading, rect.minX).padding(.top, rect.minY)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

/// The backdrop absorbs touches and trackpad scrolling outside the panel.
private struct PanelDismissBackdrop: UIViewRepresentable {
    var onDismiss: () -> Void

    func makeUIView(context: Context) -> PanelDismissUIView {
        let view = PanelDismissUIView(frame: .zero)
        view.onDismiss = onDismiss
        return view
    }

    func updateUIView(_ uiView: PanelDismissUIView, context: Context) {
        uiView.onDismiss = onDismiss
    }
}

private final class PanelDismissUIView: UIView {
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
