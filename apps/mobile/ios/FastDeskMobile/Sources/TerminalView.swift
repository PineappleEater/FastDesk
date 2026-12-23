import Foundation
import SwiftUI
import UIKit

// MARK: - Streaming UTF-8 Decoder (Handles Multi-Byte CJK / Emoji Split Across WS Frames)

private final class StreamingUTF8Decoder {
    private var pending: [UInt8] = []

    func reset() {
        pending.removeAll(keepingCapacity: true)
    }

    func decode(_ data: Data) -> String {
        guard !data.isEmpty else { return "" }
        var bytes: [UInt8]
        if pending.isEmpty {
            bytes = Array(data)
        } else {
            bytes = pending
            bytes.append(contentsOf: data)
            pending.removeAll(keepingCapacity: true)
        }

        let count = bytes.count
        var cut = count
        let searchStart = max(0, count - 3)
        var i = count - 1
        while i >= searchStart {
            let b = bytes[i]
            if (b & 0x80) == 0 {
                break
            }
            if (b & 0xC0) == 0xC0 {
                let expectedLen: Int
                if (b & 0xE0) == 0xC0 {
                    expectedLen = 2
                } else if (b & 0xF0) == 0xE0 {
                    expectedLen = 3
                } else if (b & 0xF8) == 0xF0 {
                    expectedLen = 4
                } else {
                    break
                }
                if count - i < expectedLen {
                    cut = i
                }
                break
            }
            i -= 1
        }

        if cut < count {
            pending.append(contentsOf: bytes[cut..<count])
        }
        if cut == 0 {
            return ""
        }
        return String(decoding: bytes[0..<cut], as: UTF8.self)
    }
}

// MARK: - ANSI Terminal Parser & Bounded Scrollback Buffer

private struct AnsiStyle: Equatable {
    var fg: Color? = nil
    var bg: Color? = nil
    var bold: Bool = false
    var dim: Bool = false
    var underline: Bool = false
    var inverse: Bool = false

    static let defaultFg = Color(red: 0.92, green: 0.92, blue: 0.93)
    static let defaultBg = Color.black

    var isDefault: Bool {
        fg == nil && bg == nil && !bold && !dim && !underline && !inverse
    }

    func toContainer(fontSize: CGFloat) -> AttributeContainer {
        var c = AttributeContainer()
        let rawFg = fg ?? Self.defaultFg
        let resolvedFg = inverse ? (bg ?? Self.defaultBg) : rawFg
        let resolvedBg: Color? = inverse ? rawFg : bg
        c.foregroundColor = dim ? resolvedFg.opacity(0.60) : resolvedFg
        if let resolvedBg {
            c.backgroundColor = resolvedBg
        }
        c.font = .system(size: fontSize, weight: bold ? .semibold : .regular, design: .monospaced)
        if underline {
            c.underlineStyle = .single
        }
        return c
    }
}

private struct StyledSpan: Equatable {
    var text: String
    var style: AnsiStyle
}

private struct StyledCell {
    var scalar: UnicodeScalar
    var style: AnsiStyle
}

private final class TerminalLine {
    let spans: [StyledSpan]
    let charCount: Int
    private var cachedAttr: AttributedString?
    private var cachedFontSize: CGFloat = 0

    init(spans: [StyledSpan], charCount: Int) {
        self.spans = spans
        self.charCount = charCount
    }

    var plainText: String {
        spans.map(\.text).joined()
    }

    func attributedString(fontSize: CGFloat) -> AttributedString {
        if let cachedAttr, cachedFontSize == fontSize {
            return cachedAttr
        }
        var out = AttributedString()
        for span in spans {
            out.append(AttributedString(span.text, attributes: span.style.toContainer(fontSize: fontSize)))
        }
        cachedAttr = out
        cachedFontSize = fontSize
        return out
    }
}

private final class AnsiTerminalBuffer {
    private static let maxLines = 360
    private static let maxLinesHysteresis = 400
    private static let maxDisplayChars = 36_864
    private static let maxDisplayCharsHysteresis = 40_960
    private static let maxActiveLineCells = 1024

    private var completedLines: [TerminalLine] = []
    private var completedCharCount: Int = 0
    private var cachedCompletedAttr = AttributedString()
    private var cachedCompletedCount: Int = 0
    private var cachedCompletedFontSize: CGFloat = 0
    private var cachedCompletedValid: Bool = false

    private var activeCells: [StyledCell] = []
    private var cursorCol: Int = 0
    private var currentStyle = AnsiStyle()
    private var pendingEscape: String = ""

    func reset() {
        completedLines.removeAll(keepingCapacity: true)
        completedCharCount = 0
        cachedCompletedAttr = AttributedString()
        cachedCompletedCount = 0
        cachedCompletedValid = false
        activeCells.removeAll(keepingCapacity: true)
        cursorCol = 0
        currentStyle = AnsiStyle()
        pendingEscape = ""
    }

    var plainText: String {
        var parts = completedLines.map(\.plainText)
        parts.append(activePlainText())
        return parts.joined(separator: "\n")
    }

    func append(rawChunk: String) {
        guard !rawChunk.isEmpty else { return }
        let combined = pendingEscape.isEmpty ? rawChunk : (pendingEscape + rawChunk)
        pendingEscape = ""

        let scalars = Array(combined.unicodeScalars)
        let count = scalars.count
        var i = 0

        while i < count {
            let sc = scalars[i]
            let v = sc.value

            if v == 0x1B { // ESC
                if i + 1 >= count {
                    pendingEscape = "\u{1B}"
                    break
                }
                let next = scalars[i + 1].value
                if next == 0x5B { // CSI: ESC [
                    var j = i + 2
                    var foundFinal = false
                    while j < count {
                        let ch = scalars[j].value
                        if ch >= 0x40 && ch <= 0x7E {
                            foundFinal = true
                            break
                        }
                        if j - i > 128 {
                            break
                        }
                        j += 1
                    }
                    if !foundFinal {
                        if count - i <= 128 {
                            pendingEscape = String(String.UnicodeScalarView(scalars[i..<count]))
                        }
                        break
                    }
                    let finalByte = scalars[j].value
                    let params = String(String.UnicodeScalarView(scalars[(i + 2)..<j]))
                    handleCSI(params: params, finalByte: finalByte)
                    i = j + 1
                    continue
                } else if next == 0x5D { // OSC: ESC ] ... BEL or ST (ESC \)
                    let (terminated, endIdx) = scanStringTerminated(scalars: scalars, start: i + 2, allowBEL: true)
                    if !terminated {
                        if count - i <= 1024 {
                            pendingEscape = String(String.UnicodeScalarView(scalars[i..<count]))
                        }
                        break
                    }
                    i = endIdx
                    continue
                } else if next == 0x50 || next == 0x5F || next == 0x5E || next == 0x58 {
                    // DCS (P), APC (_), PM (^), SOS (X) ... ST
                    let (terminated, endIdx) = scanStringTerminated(scalars: scalars, start: i + 2, allowBEL: true)
                    if !terminated {
                        if count - i <= 1024 {
                            pendingEscape = String(String.UnicodeScalarView(scalars[i..<count]))
                        }
                        break
                    }
                    i = endIdx
                    continue
                } else if next == 0x28 || next == 0x29 || next == 0x2A || next == 0x2B || next == 0x23 {
                    // Charset designation / DEC line attributes: ESC ( X
                    if i + 2 >= count {
                        pendingEscape = String(String.UnicodeScalarView(scalars[i..<count]))
                        break
                    }
                    i += 3
                    continue
                } else {
                    i += 2
                    continue
                }
            } else if v == 0x0D { // \r
                if i + 1 < count && scalars[i + 1].value == 0x0A {
                    commitActiveLine()
                    i += 2
                } else {
                    cursorCol = 0
                    i += 1
                }
                continue
            } else if v == 0x0A { // \n
                commitActiveLine()
                i += 1
                continue
            } else if v == 0x08 { // BS
                if cursorCol > 0 {
                    cursorCol -= 1
                }
                i += 1
                continue
            } else if v == 0x09 { // TAB (8-column stop)
                let spaces = 8 - (cursorCol % 8)
                for _ in 0..<spaces {
                    writeScalar(UnicodeScalar(0x20)!)
                }
                i += 1
                continue
            } else if v < 0x20 || v == 0x7F {
                i += 1
                continue
            } else {
                writeScalar(sc)
                i += 1
            }
        }
    }

    private func scanStringTerminated(
        scalars: [UnicodeScalar],
        start: Int,
        allowBEL: Bool
    ) -> (terminated: Bool, endIndex: Int) {
        let count = scalars.count
        var j = start
        while j < count {
            if allowBEL && scalars[j].value == 0x07 {
                return (true, j + 1)
            }
            if scalars[j].value == 0x1B && j + 1 < count && scalars[j + 1].value == 0x5C {
                return (true, j + 2)
            }
            if j - start > 1024 {
                return (true, j + 1)
            }
            j += 1
        }
        return (false, count)
    }

    private func writeScalar(_ sc: UnicodeScalar) {
        if cursorCol >= Self.maxActiveLineCells {
            commitActiveLine()
        }
        if cursorCol > activeCells.count {
            let padCount = min(cursorCol - activeCells.count, 256)
            let spaceCell = StyledCell(scalar: UnicodeScalar(0x20)!, style: AnsiStyle())
            activeCells.append(contentsOf: repeatElement(spaceCell, count: padCount))
            cursorCol = activeCells.count
        }
        let cell = StyledCell(scalar: sc, style: currentStyle)
        if cursorCol < activeCells.count {
            activeCells[cursorCol] = cell
        } else {
            activeCells.append(cell)
        }
        cursorCol += 1
    }

    private func commitActiveLine() {
        let trimmed = trimmedActiveCells()
        let spans = Self.cellsToSpans(trimmed)
        let line = TerminalLine(spans: spans, charCount: trimmed.count + 1)
        completedLines.append(line)
        completedCharCount += line.charCount
        activeCells.removeAll(keepingCapacity: true)
        cursorCol = 0
        trimCompletedIfNeeded()
    }

    private func trimCompletedIfNeeded() {
        if completedLines.count <= Self.maxLinesHysteresis && completedCharCount <= Self.maxDisplayCharsHysteresis {
            return
        }
        var dropCount = 0
        var remainingLines = completedLines.count
        var remainingChars = completedCharCount
        while dropCount < completedLines.count &&
                (remainingLines > Self.maxLines || remainingChars > Self.maxDisplayChars) {
            remainingChars -= completedLines[dropCount].charCount
            remainingLines -= 1
            dropCount += 1
        }
        if dropCount > 0 {
            completedLines.removeFirst(dropCount)
            completedCharCount = max(0, remainingChars)
            cachedCompletedValid = false
        }
    }

    private func trimmedActiveCells() -> [StyledCell] {
        var end = activeCells.count
        while end > cursorCol {
            let cell = activeCells[end - 1]
            if cell.scalar.value == 0x20 && cell.style.isDefault {
                end -= 1
            } else {
                break
            }
        }
        if end == activeCells.count {
            return activeCells
        }
        return Array(activeCells[0..<end])
    }

    private func activePlainText() -> String {
        let cells = trimmedActiveCells()
        var view = String.UnicodeScalarView()
        view.reserveCapacity(cells.count)
        for c in cells {
            view.append(c.scalar)
        }
        return String(view)
    }

    private static func cellsToSpans(_ cells: [StyledCell]) -> [StyledSpan] {
        guard !cells.isEmpty else { return [] }
        var spans: [StyledSpan] = []
        var curStyle = cells[0].style
        var curScalars = String.UnicodeScalarView()
        for cell in cells {
            if cell.style == curStyle {
                curScalars.append(cell.scalar)
            } else {
                spans.append(StyledSpan(text: String(curScalars), style: curStyle))
                curScalars = String.UnicodeScalarView()
                curScalars.append(cell.scalar)
                curStyle = cell.style
            }
        }
        if !curScalars.isEmpty {
            spans.append(StyledSpan(text: String(curScalars), style: curStyle))
        }
        return spans
    }

    private func handleCSI(params: String, finalByte: UInt32) {
        // Private mode sequences (e.g. ?25l, ?25h, ?1049h, ?2004h) do not mutate text buffer.
        if params.hasPrefix("?") || params.hasPrefix(">") || params.hasPrefix("!") {
            return
        }

        switch finalByte {
        case 0x6D: // 'm' SGR
            applySGR(params)

        case 0x4A: // 'J' Erase Display
            let mode = Int(params.trimmingCharacters(in: .whitespaces)) ?? 0
            if mode == 2 || mode == 3 {
                completedLines.removeAll(keepingCapacity: true)
                completedCharCount = 0
                cachedCompletedAttr = AttributedString()
                cachedCompletedCount = 0
                cachedCompletedValid = false
                activeCells.removeAll(keepingCapacity: true)
                cursorCol = 0
            } else if mode == 0 {
                if cursorCol < activeCells.count {
                    activeCells.removeSubrange(cursorCol...)
                }
            }

        case 0x4B: // 'K' Erase in Line
            let mode = Int(params.trimmingCharacters(in: .whitespaces)) ?? 0
            if mode == 0 {
                if cursorCol < activeCells.count {
                    activeCells.removeSubrange(cursorCol...)
                }
            } else if mode == 1 {
                let limit = min(cursorCol + 1, activeCells.count)
                let blank = StyledCell(scalar: UnicodeScalar(0x20)!, style: AnsiStyle())
                for idx in 0..<limit {
                    activeCells[idx] = blank
                }
            } else if mode == 2 {
                activeCells.removeAll(keepingCapacity: true)
                cursorCol = 0
            }

        case 0x44: // 'D' CUB Cursor Backward
            let n = max(1, Int(params) ?? 1)
            cursorCol = max(0, cursorCol - n)

        case 0x43: // 'C' CUF Cursor Forward
            let n = max(1, Int(params) ?? 1)
            cursorCol = min(cursorCol + n, Self.maxActiveLineCells)

        case 0x47: // 'G' CHA Cursor Horizontal Absolute (1-based)
            let col = max(1, Int(params) ?? 1)
            cursorCol = min(col - 1, Self.maxActiveLineCells)

        case 0x48, 0x66: // 'H' / 'f' CUP Cursor Position
            let parts = params.split(separator: ";", omittingEmptySubsequences: false)
            if parts.isEmpty || params.isEmpty {
                cursorCol = 0
            } else if parts.count >= 2, let col = Int(parts[1]), col >= 1 {
                cursorCol = min(col - 1, activeCells.count)
            } else {
                cursorCol = 0
            }

        case 0x50: // 'P' DCH Delete Characters
            let n = max(1, Int(params) ?? 1)
            if cursorCol < activeCells.count {
                let end = min(cursorCol + n, activeCells.count)
                activeCells.removeSubrange(cursorCol..<end)
            }

        case 0x58: // 'X' ECH Erase Characters
            let n = max(1, Int(params) ?? 1)
            let blank = StyledCell(scalar: UnicodeScalar(0x20)!, style: AnsiStyle())
            if cursorCol < activeCells.count {
                let end = min(cursorCol + n, activeCells.count)
                for idx in cursorCol..<end {
                    activeCells[idx] = blank
                }
            }

        case 0x40: // '@' ICH Insert Blank Characters
            let n = min(max(1, Int(params) ?? 1), 128)
            let blank = StyledCell(scalar: UnicodeScalar(0x20)!, style: AnsiStyle())
            let insertAt = min(cursorCol, activeCells.count)
            activeCells.insert(contentsOf: repeatElement(blank, count: n), at: insertAt)
            if activeCells.count > Self.maxActiveLineCells {
                activeCells.removeSubrange(Self.maxActiveLineCells...)
            }

        default:
            break
        }
    }

    private func applySGR(_ rawParams: String) {
        let trimmed = rawParams.trimmingCharacters(in: .whitespaces)
        if trimmed.isEmpty {
            currentStyle = AnsiStyle()
            return
        }
        // Normalize colon-delimited subparameters (e.g. 38:2:r:g:b / 38:5:n) to semicolons.
        let normalized = trimmed.replacingOccurrences(of: "::", with: ":").replacingOccurrences(of: ":", with: ";")
        let codes = normalized.split(separator: ";").compactMap { Int($0) }
        if codes.isEmpty {
            currentStyle = AnsiStyle()
            return
        }
        var idx = 0
        while idx < codes.count {
            let code = codes[idx]
            switch code {
            case 0:
                currentStyle = AnsiStyle()
            case 1:
                currentStyle.bold = true
            case 2:
                currentStyle.dim = true
            case 4:
                currentStyle.underline = true
            case 7:
                currentStyle.inverse = true
            case 22:
                currentStyle.bold = false
                currentStyle.dim = false
            case 24:
                currentStyle.underline = false
            case 27:
                currentStyle.inverse = false
            case 30...37:
                currentStyle.fg = Self.ansiColor(index: code - 30, bright: false)
            case 39:
                currentStyle.fg = nil
            case 40...47:
                currentStyle.bg = Self.ansiColor(index: code - 40, bright: false)
            case 49:
                currentStyle.bg = nil
            case 90...97:
                currentStyle.fg = Self.ansiColor(index: code - 90, bright: true)
            case 100...107:
                currentStyle.bg = Self.ansiColor(index: code - 100, bright: true)
            case 38, 48:
                let isBg = (code == 48)
                if idx + 2 < codes.count && codes[idx + 1] == 5 {
                    let color = Self.xterm256Color(codes[idx + 2])
                    if isBg { currentStyle.bg = color } else { currentStyle.fg = color }
                    idx += 2
                } else if idx + 4 < codes.count && codes[idx + 1] == 2 {
                    let r = Double(min(max(codes[idx + 2], 0), 255)) / 255.0
                    let g = Double(min(max(codes[idx + 3], 0), 255)) / 255.0
                    let b = Double(min(max(codes[idx + 4], 0), 255)) / 255.0
                    let color = Color(red: r, green: g, blue: b)
                    if isBg { currentStyle.bg = color } else { currentStyle.fg = color }
                    idx += 4
                }
            default:
                break
            }
            idx += 1
        }
    }

    private static func ansiColor(index: Int, bright: Bool) -> Color {
        if !bright {
            switch index {
            case 0: return Color(red: 0.32, green: 0.33, blue: 0.36)
            case 1: return Color(red: 0.96, green: 0.36, blue: 0.35)
            case 2: return Color(red: 0.25, green: 0.78, blue: 0.38)
            case 3: return Color(red: 0.92, green: 0.74, blue: 0.24)
            case 4: return Color(red: 0.33, green: 0.62, blue: 0.98)
            case 5: return Color(red: 0.80, green: 0.48, blue: 0.96)
            case 6: return Color(red: 0.26, green: 0.80, blue: 0.86)
            default: return Color(red: 0.82, green: 0.83, blue: 0.85)
            }
        } else {
            switch index {
            case 0: return Color(red: 0.48, green: 0.49, blue: 0.53)
            case 1: return Color(red: 1.00, green: 0.50, blue: 0.48)
            case 2: return Color(red: 0.36, green: 0.88, blue: 0.48)
            case 3: return Color(red: 0.98, green: 0.84, blue: 0.38)
            case 4: return Color(red: 0.48, green: 0.73, blue: 1.00)
            case 5: return Color(red: 0.88, green: 0.62, blue: 1.00)
            case 6: return Color(red: 0.42, green: 0.89, blue: 0.95)
            default: return Color(red: 0.98, green: 0.98, blue: 0.99)
            }
        }
    }

    private static func xterm256Color(_ n: Int) -> Color {
        if n < 8 { return ansiColor(index: n, bright: false) }
        if n < 16 { return ansiColor(index: n - 8, bright: true) }
        if n >= 16 && n <= 231 {
            let idx = n - 16
            let r = idx / 36
            let g = (idx % 36) / 6
            let b = idx % 6
            let scale: [Double] = [0.0, 95.0 / 255.0, 135.0 / 255.0, 175.0 / 255.0, 215.0 / 255.0, 1.0]
            return Color(red: scale[r], green: scale[g], blue: scale[b])
        }
        let gray = Double(8 + (min(max(n, 232), 255) - 232) * 10) / 255.0
        return Color(red: gray, green: gray, blue: gray)
    }

    func buildAttributedString(
        fontSize: CGFloat,
        showCursor: Bool,
        exitNotice: String? = nil
    ) -> AttributedString {
        let nlAttr = AttributedString("\n", attributes: AnsiStyle().toContainer(fontSize: fontSize))

        if !cachedCompletedValid || cachedCompletedFontSize != fontSize || cachedCompletedCount > completedLines.count {
            var rebuilt = AttributedString()
            for line in completedLines {
                rebuilt.append(line.attributedString(fontSize: fontSize))
                rebuilt.append(nlAttr)
            }
            cachedCompletedAttr = rebuilt
            cachedCompletedCount = completedLines.count
            cachedCompletedFontSize = fontSize
            cachedCompletedValid = true
        } else if cachedCompletedCount < completedLines.count {
            for idx in cachedCompletedCount..<completedLines.count {
                cachedCompletedAttr.append(completedLines[idx].attributedString(fontSize: fontSize))
                cachedCompletedAttr.append(nlAttr)
            }
            cachedCompletedCount = completedLines.count
        }

        var result = cachedCompletedAttr

        let active = trimmedActiveCells()
        if showCursor && cursorCol < active.count {
            let before = Self.cellsToSpans(Array(active[0..<cursorCol]))
            for span in before {
                result.append(AttributedString(span.text, attributes: span.style.toContainer(fontSize: fontSize)))
            }
            var cursorContainer = AttributeContainer()
            cursorContainer.font = .system(size: fontSize, weight: .regular, design: .monospaced)
            cursorContainer.foregroundColor = .black
            cursorContainer.backgroundColor = Color.white.opacity(0.82)
            result.append(AttributedString(String(active[cursorCol].scalar), attributes: cursorContainer))

            if cursorCol + 1 < active.count {
                let after = Self.cellsToSpans(Array(active[(cursorCol + 1)...]))
                for span in after {
                    result.append(AttributedString(span.text, attributes: span.style.toContainer(fontSize: fontSize)))
                }
            }
        } else {
            let activeSpans = Self.cellsToSpans(active)
            for span in activeSpans {
                result.append(AttributedString(span.text, attributes: span.style.toContainer(fontSize: fontSize)))
            }
            if showCursor {
                var cursorContainer = AttributeContainer()
                cursorContainer.font = .system(size: fontSize, weight: .regular, design: .monospaced)
                cursorContainer.foregroundColor = .black
                cursorContainer.backgroundColor = Color.white.opacity(0.72)
                result.append(AttributedString(" ", attributes: cursorContainer))
            }
        }

        if let exitNotice {
            var noticeContainer = AttributeContainer()
            noticeContainer.font = .system(size: fontSize, weight: .regular, design: .monospaced)
            noticeContainer.foregroundColor = Color(white: 0.48)
            result.append(AttributedString("\n\(exitNotice)", attributes: noticeContainer))
        }

        return result
    }
}

private final class TerminalSessionBufferStore {
    var offset: UInt64 = 0
    let utf8 = StreamingUTF8Decoder()
    let parser = AnsiTerminalBuffer()
}

// MARK: - WebSocket Protocol Models & Delegate

private struct TerminalWSControlMessage: Decodable {
    var type: String
    var session: TerminalSessionInfo?
    var exit_code: Int32?
}

private final class TerminalWebSocketDelegate: NSObject, URLSessionWebSocketDelegate {
    var onOpen: ((URLSessionWebSocketTask) -> Void)?
    var onComplete: ((URLSessionTask, Error?, Int?) -> Void)?

    func urlSession(
        _ session: URLSession,
        webSocketTask: URLSessionWebSocketTask,
        didOpenWithProtocol protocol: String?
    ) {
        onOpen?(webSocketTask)
    }

    func urlSession(
        _ session: URLSession,
        webSocketTask: URLSessionWebSocketTask,
        didCloseWith closeCode: URLSessionWebSocketTask.CloseCode,
        reason: Data?
    ) {
        // Close is observed by the active receive() loop.
    }

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        didCompleteWithError error: Error?
    ) {
        let status = (task.response as? HTTPURLResponse)?.statusCode
        onComplete?(task, error, status)
    }
}

// MARK: - Native Real-Time Terminal Controller

@MainActor
private final class TerminalController: ObservableObject {
    @Published var sessions: [TerminalSessionInfo] = []
    @Published var availableShells: [String] = []
    @Published var activeSessionId: String?
    @Published var renderedOutput: AttributedString = AttributedString()
    @Published var outputVersion: Int = 0
    @Published var isLoading: Bool = true
    @Published var errorMessage: String?

    private var baseURL: String = ""
    private var trustToken: String = ""
    private var hostOS: String = ""
    private var defaultShell: String = ""
    private var fontSize: CGFloat = 13.0
    private var lastCols: UInt16 = 80
    private var lastRows: UInt16 = 24
    private var isKeyboardFocused: Bool = true

    private var stores: [String: TerminalSessionBufferStore] = [:]
    private var urlSession: URLSession?
    private var wsDelegate: TerminalWebSocketDelegate?
    private var activeWSTask: URLSessionWebSocketTask?
    private var wsIsOpen: Bool = false
    private var wsConfirmedSupported: Bool = false
    private var forceHTTPPolling: Bool = false
    private var lastCompletedHTTPStatus: Int?

    private var streamTask: Task<Void, Never>?
    private var pingTask: Task<Void, Never>?
    private var flushTask: Task<Void, Never>?
    private var lastFlushUptimeNs: UInt64 = 0
    private var renderDirty: Bool = false
    private var connectionGen: UInt64 = 0
    private var started: Bool = false
    private var tornDown: Bool = false

    private static let minFrameIntervalNs: UInt64 = 16_000_000 // 60Hz cap during flood, 0ms when idle
    private static let rfc3986Unreserved = CharacterSet(
        charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~"
    )

    var activeSession: TerminalSessionInfo? {
        sessions.first { $0.id == activeSessionId }
    }

    var shellMenuOptions: [String] {
        if !availableShells.isEmpty { return availableShells }
        if isWindowsDesktop(hostOS) {
            return ["powershell", "wsl2", "cmd"]
        }
        return ["zsh", "bash"]
    }

    func start(baseURL: String, trustToken: String, hostOS: String, fontSize: CGFloat) async {
        self.baseURL = baseURL
        self.trustToken = trustToken
        self.hostOS = hostOS
        self.fontSize = fontSize
        self.tornDown = false
        if started { return }
        started = true
        await bootstrapSessions()
    }

    func teardown() {
        tornDown = true
        connectionGen &+= 1
        streamTask?.cancel()
        streamTask = nil
        pingTask?.cancel()
        pingTask = nil
        flushTask?.cancel()
        flushTask = nil
        activeWSTask?.cancel(with: .goingAway, reason: nil)
        activeWSTask = nil
        wsIsOpen = false
        wsDelegate?.onOpen = nil
        wsDelegate?.onComplete = nil
        urlSession?.invalidateAndCancel()
        urlSession = nil
        wsDelegate = nil
    }

    func setFontSize(_ size: CGFloat) {
        guard fontSize != size else { return }
        fontSize = size
        flushRenderNow(scroll: false)
    }

    func setKeyboardFocused(_ focused: Bool) {
        guard isKeyboardFocused != focused else { return }
        isKeyboardFocused = focused
        flushRenderNow(scroll: false)
    }

    func handleSceneActive() {
        guard started, !tornDown, let sid = activeSessionId else { return }
        if !forceHTTPPolling && !wsIsOpen {
            if let sess = sessions.first(where: { $0.id == sid }), sess.isAlive {
                attachToSession(sid)
            }
        }
        Task { await refreshSessionList() }
    }

    func plainText(for sessionId: String) -> String? {
        stores[sessionId]?.parser.plainText
    }

    func bootstrapSessions() async {
        isLoading = true
        defer { isLoading = false }
        do {
            let list = try await RustCoreBridge.terminalListSessions(baseURL: baseURL, trustToken: trustToken)
            if let avail = list.available_shells, !avail.isEmpty {
                availableShells = avail
            }
            if let def = list.default_shell, !def.isEmpty {
                defaultShell = def
            }
            let existing = list.sessions ?? []
            sessions = existing
            if let firstLive = existing.first(where: { $0.isAlive }) ?? existing.first {
                selectSession(firstLive.id)
            } else {
                await createNewSession(shell: defaultShell.isEmpty ? nil : defaultShell)
            }
            errorMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func refreshSessionList() async {
        do {
            let list = try await RustCoreBridge.terminalListSessions(baseURL: baseURL, trustToken: trustToken)
            if let avail = list.available_shells, !avail.isEmpty {
                availableShells = avail
            }
            let updated = list.sessions ?? []
            sessions = updated
            if let cur = activeSessionId, !updated.contains(where: { $0.id == cur }) {
                if let next = updated.first?.id {
                    selectSession(next)
                } else {
                    disconnectCurrentStream()
                    activeSessionId = nil
                    renderedOutput = AttributedString()
                }
            }
        } catch {
            // Silent background refresh
        }
    }

    func createNewSession(shell: String?) async {
        do {
            let created = try await RustCoreBridge.terminalCreateSession(
                baseURL: baseURL,
                trustToken: trustToken,
                shell: shell,
                title: nil,
                cols: lastCols,
                rows: lastRows
            )
            if !sessions.contains(where: { $0.id == created.id }) {
                sessions.append(created)
            }
            selectSession(created.id)
            errorMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func killSession(_ target: TerminalSessionInfo) async {
        do {
            try await RustCoreBridge.terminalDeleteSession(
                baseURL: baseURL,
                trustToken: trustToken,
                sessionId: target.id
            )
            sessions.removeAll { $0.id == target.id }
            stores.removeValue(forKey: target.id)
            if activeSessionId == target.id {
                if let next = sessions.first?.id {
                    selectSession(next)
                } else {
                    disconnectCurrentStream()
                    activeSessionId = nil
                    renderedOutput = AttributedString()
                }
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func selectSession(_ sid: String) {
        let changing = (activeSessionId != sid)
        _ = storeFor(sid)
        activeSessionId = sid
        if changing || (streamTask == nil && (sessions.first(where: { $0.id == sid })?.isAlive ?? true)) {
            flushRenderNow(scroll: true)
            attachToSession(sid)
        }
    }

    func updateDimensions(size: CGSize) {
        guard size.width > 80, size.height > 80 else { return }
        let uiFont = UIFont.monospacedSystemFont(ofSize: fontSize, weight: .regular)
        let sampleSize = ("M" as NSString).size(withAttributes: [.font: uiFont])
        let charWidth = max(sampleSize.width, fontSize * 0.6)
        let lineHeight = max(uiFont.lineHeight + 1.5, fontSize * 1.28)
        let cols = UInt16(min(max(Int(floor((size.width - 16) / charWidth)), 32), 200))
        let rows = UInt16(min(max(Int(floor((size.height - 14) / lineHeight)), 10), 80))
        guard cols != lastCols || rows != lastRows else { return }
        lastCols = cols
        lastRows = rows
        guard let sid = activeSessionId else { return }
        sendResize(sid: sid, cols: cols, rows: rows)
    }

    func sendInput(_ data: String) {
        guard let sid = activeSessionId, !data.isEmpty else { return }
        if let ws = activeWSTask, wsIsOpen {
            let payload = Data(data.utf8)
            // Enqueue directly on URLSessionWebSocketTask's internal FIFO queue for ~2-5ms echo.
            ws.send(.data(payload)) { [weak self] error in
                guard error != nil else { return }
                Task { @MainActor [weak self] in
                    guard let self, self.activeWSTask === ws else { return }
                    self.wsIsOpen = false
                }
            }
        } else {
            let base = baseURL
            let tok = trustToken
            Task {
                do {
                    try await RustCoreBridge.terminalSendInput(
                        baseURL: base,
                        trustToken: tok,
                        sessionId: sid,
                        data: data
                    )
                } catch {
                    await MainActor.run {
                        self.errorMessage = error.localizedDescription
                    }
                }
            }
        }
    }

    // MARK: - WebSocket Stream & Silent HTTP Polling Fallback

    private func storeFor(_ sid: String) -> TerminalSessionBufferStore {
        if let existing = stores[sid] { return existing }
        let created = TerminalSessionBufferStore()
        stores[sid] = created
        return created
    }

    private func ensureURLSession() -> URLSession {
        if let existing = urlSession { return existing }
        let delegate = TerminalWebSocketDelegate()
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 15
        config.timeoutIntervalForResource = 0
        config.waitsForConnectivity = false
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        let session = URLSession(configuration: config, delegate: delegate, delegateQueue: .main)
        self.wsDelegate = delegate
        self.urlSession = session
        return session
    }

    private func disconnectCurrentStream() {
        connectionGen &+= 1
        streamTask?.cancel()
        streamTask = nil
        pingTask?.cancel()
        pingTask = nil
        activeWSTask?.cancel(with: .goingAway, reason: nil)
        activeWSTask = nil
        wsIsOpen = false
    }

    private func cleanupActiveWebSocket(expected: URLSessionWebSocketTask) {
        pingTask?.cancel()
        pingTask = nil
        if activeWSTask === expected {
            activeWSTask = nil
            wsIsOpen = false
        }
        expected.cancel(with: .goingAway, reason: nil)
    }

    private func attachToSession(_ sid: String) {
        disconnectCurrentStream()
        let gen = connectionGen
        streamTask = Task { @MainActor [weak self] in
            await self?.runSessionStream(sid: sid, gen: gen)
        }
    }

    private func makeWebSocketRequest(sessionId: String) -> URLRequest? {
        var trimmedBase = baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        while trimmedBase.hasSuffix("/") {
            trimmedBase.removeLast()
        }
        let lower = trimmedBase.lowercased()
        let wsBase: String
        if lower.hasPrefix("https://") {
            wsBase = "wss://" + trimmedBase.dropFirst("https://".count)
        } else if lower.hasPrefix("http://") {
            wsBase = "ws://" + trimmedBase.dropFirst("http://".count)
        } else if lower.hasPrefix("ws://") || lower.hasPrefix("wss://") {
            wsBase = trimmedBase
        } else {
            return nil
        }

        let encodedSid = Self.percentEncode(sessionId)
        var urlString = "\(wsBase)/v1/terminal/sessions/\(encodedSid)/ws"
        let trimmedToken = trustToken.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedToken.isEmpty {
            urlString += "?token=\(Self.percentEncode(trimmedToken))"
        }
        guard let url = URL(string: urlString) else { return nil }

        var request = URLRequest(url: url)
        request.timeoutInterval = 15
        if !trimmedToken.isEmpty {
            request.setValue(trimmedToken, forHTTPHeaderField: "X-FastDesk-Token")
        }
        return request
    }

    private static func percentEncode(_ raw: String) -> String {
        raw.addingPercentEncoding(withAllowedCharacters: rfc3986Unreserved) ?? raw
    }

    private func sendResize(sid: String, cols: UInt16, rows: UInt16) {
        if let ws = activeWSTask, wsIsOpen, activeSessionId == sid {
            let payload = "{\"type\":\"resize\",\"cols\":\(cols),\"rows\":\(rows)}"
            ws.send(.string(payload)) { _ in }
        } else {
            let base = baseURL
            let tok = trustToken
            Task {
                try? await RustCoreBridge.terminalResize(
                    baseURL: base,
                    trustToken: tok,
                    sessionId: sid,
                    cols: cols,
                    rows: rows
                )
            }
        }
    }

    private func runSessionStream(sid: String, gen: UInt64) async {
        if forceHTTPPolling {
            await runHTTPPollFallback(sid: sid, gen: gen)
            return
        }

        var consecutiveHandshakeFailures = 0
        var reconnectDelayNs: UInt64 = 400_000_000
        var everOpenedForSession = false

        while !Task.isCancelled && !tornDown && connectionGen == gen && activeSessionId == sid {
            if let sess = sessions.first(where: { $0.id == sid }), !sess.isAlive, everOpenedForSession {
                break
            }

            guard let request = makeWebSocketRequest(sessionId: sid) else {
                await runHTTPPollFallback(sid: sid, gen: gen)
                return
            }

            let session = ensureURLSession()
            let wsTask = session.webSocketTask(with: request)
            wsTask.maximumMessageSize = 4 * 1024 * 1024
            activeWSTask = wsTask
            wsIsOpen = false
            lastCompletedHTTPStatus = nil

            wsDelegate?.onOpen = { [weak self] openedTask in
                guard let self, self.connectionGen == gen, self.activeWSTask === openedTask else { return }
                self.wsIsOpen = true
                self.wsConfirmedSupported = true
                self.errorMessage = nil
            }
            wsDelegate?.onComplete = { [weak self] completedTask, _, status in
                guard let self, self.connectionGen == gen, self.activeWSTask === completedTask else { return }
                if let status {
                    self.lastCompletedHTTPStatus = status
                }
            }

            wsTask.resume()

            // Keepalive JSON ping every 20s per sidecar terminal WS contract.
            pingTask?.cancel()
            pingTask = Task { @MainActor [weak self] in
                while !Task.isCancelled {
                    try? await Task.sleep(nanoseconds: 20_000_000_000)
                    guard !Task.isCancelled,
                          let self,
                          self.connectionGen == gen,
                          self.activeWSTask === wsTask else {
                        break
                    }
                    if self.wsIsOpen {
                        wsTask.send(.string("{\"type\":\"ping\"}")) { _ in }
                    }
                }
            }

            var receivedMeta = false
            var sawExitEvent = false
            let store = storeFor(sid)

            do {
                try await withTaskCancellationHandler {
                    while !Task.isCancelled && !tornDown && connectionGen == gen && activeSessionId == sid {
                        let message = try await wsTask.receive()
                        guard !Task.isCancelled, !tornDown, connectionGen == gen, activeSessionId == sid else {
                            break
                        }

                        wsIsOpen = true
                        wsConfirmedSupported = true
                        everOpenedForSession = true
                        consecutiveHandshakeFailures = 0
                        reconnectDelayNs = 400_000_000
                        errorMessage = nil

                        switch message {
                        case .data(let data):
                            if !receivedMeta {
                                // Initial 256 KiB scrollback snapshot arrives before `meta`.
                                store.parser.reset()
                                store.utf8.reset()
                            }
                            let text = store.utf8.decode(data)
                            if !text.isEmpty {
                                store.parser.append(rawChunk: text)
                                scheduleRender(immediate: !receivedMeta)
                            }

                        case .string(let text):
                            handleWSControlMessage(
                                text,
                                sid: sid,
                                wsTask: wsTask,
                                store: store,
                                receivedMeta: &receivedMeta,
                                sawExitEvent: &sawExitEvent
                            )

                        @unknown default:
                            break
                        }

                        if sawExitEvent {
                            break
                        }
                    }
                } onCancel: {
                    wsTask.cancel(with: .goingAway, reason: nil)
                }
            } catch {
                let status = (wsTask.response as? HTTPURLResponse)?.statusCode ?? lastCompletedHTTPStatus
                if let status {
                    if status == 404 && wsConfirmedSupported {
                        cleanupActiveWebSocket(expected: wsTask)
                        await refreshSessionList()
                        return
                    }
                    if status == 404 || status == 405 || status == 426 || status == 501 {
                        cleanupActiveWebSocket(expected: wsTask)
                        forceHTTPPolling = true
                        await runHTTPPollFallback(sid: sid, gen: gen)
                        return
                    }
                }
                if !receivedMeta && !everOpenedForSession {
                    consecutiveHandshakeFailures += 1
                }
            }

            cleanupActiveWebSocket(expected: wsTask)

            guard !Task.isCancelled && !tornDown && connectionGen == gen && activeSessionId == sid else {
                return
            }
            if sawExitEvent {
                return
            }

            // If WS upgrade never succeeded on this server, fall back silently to HTTP polling.
            if !everOpenedForSession && !wsConfirmedSupported && consecutiveHandshakeFailures >= 2 {
                await runHTTPPollFallback(sid: sid, gen: gen)
                return
            }

            try? await Task.sleep(nanoseconds: reconnectDelayNs)
            reconnectDelayNs = min(reconnectDelayNs * 2, 3_000_000_000)
        }
    }

    private func handleWSControlMessage(
        _ rawText: String,
        sid: String,
        wsTask: URLSessionWebSocketTask,
        store: TerminalSessionBufferStore,
        receivedMeta: inout Bool,
        sawExitEvent: inout Bool
    ) {
        guard let data = rawText.data(using: .utf8),
              let msg = try? JSONDecoder().decode(TerminalWSControlMessage.self, from: data) else {
            return
        }

        switch msg.type {
        case "meta":
            receivedMeta = true
            if let info = msg.session {
                if let idx = sessions.firstIndex(where: { $0.id == sid }) {
                    sessions[idx] = info
                }
                if let totalBytes = info.total_bytes {
                    store.offset = totalBytes
                }
            }
            // Immediately sync PTY dimensions over the live WebSocket.
            let resizeJSON = "{\"type\":\"resize\",\"cols\":\(lastCols),\"rows\":\(lastRows)}"
            wsTask.send(.string(resizeJSON)) { _ in }
            flushRenderNow(scroll: true)

        case "exit":
            if let idx = sessions.firstIndex(where: { $0.id == sid }) {
                sessions[idx].alive = false
                if let code = msg.exit_code {
                    sessions[idx].exit_code = code
                }
            }
            sawExitEvent = true
            flushRenderNow(scroll: true)

        case "pong":
            break

        default:
            break
        }
    }

    private func runHTTPPollFallback(sid: String, gen: UInt64) async {
        sendResize(sid: sid, cols: lastCols, rows: lastRows)
        var idleTicks = 0
        while !Task.isCancelled && !tornDown && connectionGen == gen && activeSessionId == sid {
            let store = storeFor(sid)
            do {
                let page = try await RustCoreBridge.terminalPollOutput(
                    baseURL: baseURL,
                    trustToken: trustToken,
                    sessionId: sid,
                    offset: store.offset
                )
                guard !Task.isCancelled && !tornDown && connectionGen == gen && activeSessionId == sid else {
                    return
                }
                if page.truncated == true && store.offset > 0 {
                    store.parser.reset()
                    store.utf8.reset()
                }
                let text = page.decodedText
                if let next = page.next_offset {
                    store.offset = next
                }
                if let idx = sessions.firstIndex(where: { $0.id == sid }) {
                    if let alive = page.alive {
                        sessions[idx].alive = alive
                    }
                    if let code = page.exit_code {
                        sessions[idx].exit_code = code
                    }
                }
                if !text.isEmpty {
                    store.parser.append(rawChunk: text)
                    scheduleRender(immediate: false)
                    idleTicks = 0
                    try? await Task.sleep(nanoseconds: 70_000_000)
                } else {
                    idleTicks += 1
                    if idleTicks % 25 == 0 {
                        await refreshSessionList()
                    }
                    try? await Task.sleep(nanoseconds: 220_000_000)
                }
            } catch {
                try? await Task.sleep(nanoseconds: 450_000_000)
            }
        }
    }

    // MARK: - Frame-Coalesced ANSI Rendering

    private func scheduleRender(immediate: Bool) {
        renderDirty = true
        if immediate {
            flushRenderNow(scroll: true)
            return
        }
        let now = DispatchTime.now().uptimeNanoseconds
        let nextAllowed = lastFlushUptimeNs &+ Self.minFrameIntervalNs
        if flushTask == nil && now >= nextAllowed {
            flushRenderNow(scroll: true)
            return
        }
        if flushTask == nil {
            let delay = nextAllowed > now ? (nextAllowed - now) : Self.minFrameIntervalNs
            flushTask = Task { @MainActor [weak self] in
                try? await Task.sleep(nanoseconds: delay)
                guard let self, !Task.isCancelled, !self.tornDown else { return }
                self.flushTask = nil
                if self.renderDirty {
                    self.flushRenderNow(scroll: true)
                }
            }
        }
    }

    private func flushRenderNow(scroll: Bool) {
        flushTask?.cancel()
        flushTask = nil
        renderDirty = false
        lastFlushUptimeNs = DispatchTime.now().uptimeNanoseconds

        guard let sid = activeSessionId, let store = stores[sid] else {
            renderedOutput = AttributedString()
            return
        }
        let sess = sessions.first { $0.id == sid }
        let alive = sess?.isAlive ?? true
        let exitNotice: String? = alive ? nil : mobileActionLabel("[进程已退出: \(sess?.exit_code ?? 0)]", "[Ended: \(sess?.exit_code ?? 0)]")
        renderedOutput = store.parser.buildAttributedString(
            fontSize: fontSize,
            showCursor: alive && isKeyboardFocused,
            exitNotice: exitNotice
        )
        if scroll {
            outputVersion &+= 1
        }
    }
}

// MARK: - Native UITextField IME + iPad Hardware Keyboard Bridge (Marked-Text Safe)

private final class TerminalKeyCaptureView: UITextField, UITextFieldDelegate {
    var stickyCtrl: Bool = false
    var shouldBeFocused: Bool = false
    var onText: ((_ data: String, _ consumedCtrl: Bool) -> Void)?
    var onResign: (() -> Void)?

    private var isResettingSentinel: Bool = false
    private var interceptedUsages: Set<UIKeyboardHIDUsage> = []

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
        keyboardType = .default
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

    private func resetSentinel() {
        isResettingSentinel = true
        text = " "
        moveCaretToEnd()
        isResettingSentinel = false
    }

    private func moveCaretToEnd() {
        let end = endOfDocument
        selectedTextRange = textRange(from: end, to: end)
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil && shouldBeFocused && !isFirstResponder {
            DispatchQueue.main.async { [weak self] in
                guard let self, self.window != nil, self.shouldBeFocused, !self.isFirstResponder else { return }
                _ = self.becomeFirstResponder()
            }
        }
    }

    override func becomeFirstResponder() -> Bool {
        let ok = super.becomeFirstResponder()
        if ok {
            resetSentinel()
        }
        return ok
    }

    override func resignFirstResponder() -> Bool {
        interceptedUsages.removeAll()
        let ok = super.resignFirstResponder()
        if ok {
            onResign?()
        }
        return ok
    }

    override func deleteBackward() {
        // Let native Chinese/Japanese IME delete syllables while composing.
        if markedTextRange != nil {
            super.deleteBackward()
            return
        }
        let current = text ?? ""
        if current.isEmpty {
            onText?("\u{7F}", false)
            resetSentinel()
            return
        }
        if let sel = selectedTextRange, sel.isEmpty, sel.start == beginningOfDocument {
            onText?("\u{7F}", false)
            moveCaretToEnd()
            return
        }
        super.deleteBackward()
    }

    @objc private func editingDidChange() {
        guard !isResettingSentinel else { return }
        // Wait for native IME composition (Pinyin / Shuangpin / Japanese / etc.) to commit.
        if markedTextRange != nil {
            return
        }
        let current = text ?? ""
        if current.isEmpty {
            onText?("\u{7F}", false)
            resetSentinel()
            return
        }
        if current == " " {
            moveCaretToEnd()
            return
        }
        let committed: String = current.hasPrefix(" ") ? String(current.dropFirst()) : current
        resetSentinel()
        guard !committed.isEmpty else { return }
        emitCommittedText(committed)
    }

    private func emitCommittedText(_ text: String) {
        if stickyCtrl, text.unicodeScalars.count == 1, let scalar = text.unicodeScalars.first {
            let v = scalar.value
            if (65...90).contains(v) {
                onText?(String(UnicodeScalar(v - 64)!), true)
                return
            } else if (97...122).contains(v) {
                onText?(String(UnicodeScalar(v - 96)!), true)
                return
            } else if (91...95).contains(v) {
                // Ctrl+[ (Esc), Ctrl+\, Ctrl+], Ctrl+^, Ctrl+_
                onText?(String(UnicodeScalar(v - 64)!), true)
                return
            }
        }
        if text == "\n" {
            onText?("\r", false)
        } else {
            let normalized = text
                .replacingOccurrences(of: "\r\n", with: "\r")
                .replacingOccurrences(of: "\n", with: "\r")
            onText?(normalized, false)
        }
    }

    // MARK: UITextFieldDelegate

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        if textField.markedTextRange != nil {
            return true
        }
        onText?("\r", false)
        return false
    }

    // MARK: iPad / Bluetooth Hardware Keyboard ANSI Translation

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        // When composing in Pinyin/Japanese IME, let UIKit handle navigation/confirmation.
        guard markedTextRange == nil else {
            super.pressesBegan(presses, with: event)
            return
        }

        var unhandled = Set<UIPress>()
        for press in presses {
            guard let key = press.key else {
                unhandled.insert(press)
                continue
            }
            if let (seq, consumedCtrl) = translateHardwareKey(key) {
                interceptedUsages.insert(key.keyCode)
                onText?(seq, consumedCtrl)
            } else {
                unhandled.insert(press)
            }
        }
        if !unhandled.isEmpty {
            super.pressesBegan(unhandled, with: event)
        }
    }

    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        var unhandled = Set<UIPress>()
        for press in presses {
            if let code = press.key?.keyCode, interceptedUsages.remove(code) != nil {
                continue
            }
            unhandled.insert(press)
        }
        if !unhandled.isEmpty {
            super.pressesEnded(unhandled, with: event)
        }
    }

    override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        var unhandled = Set<UIPress>()
        for press in presses {
            if let code = press.key?.keyCode, interceptedUsages.remove(code) != nil {
                continue
            }
            unhandled.insert(press)
        }
        if !unhandled.isEmpty {
            super.pressesCancelled(unhandled, with: event)
        }
    }

    private func translateHardwareKey(_ key: UIKey) -> (seq: String, consumedCtrl: Bool)? {
        let flags = key.modifierFlags
        let usage = key.keyCode

        // Cmd+V pastes clipboard directly into the PTY
        if flags.contains(.command) {
            if usage == .keyboardV, let paste = UIPasteboard.general.string, !paste.isEmpty {
                let normalized = paste
                    .replacingOccurrences(of: "\r\n", with: "\r")
                    .replacingOccurrences(of: "\n", with: "\r")
                return (normalized, false)
            }
            return nil
        }

        // Hardware Ctrl+A..Z (or sticky Ctrl latched)
        let ctrlActive = flags.contains(.control) || stickyCtrl
        if ctrlActive {
            if let ctrlByte = Self.ctrlByte(for: usage) {
                return (String(UnicodeScalar(ctrlByte)!), stickyCtrl && !flags.contains(.control))
            }
        }

        // Hardware Option/Alt + printable ASCII -> ESC + char (readline/bash word nav)
        if flags.contains(.alternate) && !flags.contains(.control) {
            let chars = key.charactersIgnoringModifiers
            if chars.unicodeScalars.count == 1, let sc = chars.unicodeScalars.first, sc.isASCII, sc.value >= 0x20 {
                return ("\u{1B}" + chars, false)
            }
        }

        // Standard terminal control & navigation keys
        switch usage {
        case .keyboardEscape, .keyboardCapsLock:
            return ("\u{1B}", false)
        case .keyboardTab:
            return (flags.contains(.shift) ? "\u{1B}[Z" : "\t", false)
        case .keyboardUpArrow:
            return ("\u{1B}[A", false)
        case .keyboardDownArrow:
            return ("\u{1B}[B", false)
        case .keyboardRightArrow:
            return ("\u{1B}[C", false)
        case .keyboardLeftArrow:
            return ("\u{1B}[D", false)
        case .keyboardHome:
            return ("\u{1B}[H", false)
        case .keyboardEnd:
            return ("\u{1B}[F", false)
        case .keyboardPageUp:
            return ("\u{1B}[5~", false)
        case .keyboardPageDown:
            return ("\u{1B}[6~", false)
        case .keyboardDeleteForward:
            return ("\u{1B}[3~", false)
        case .keyboardDeleteOrBackspace:
            return ("\u{7F}", false)
        case .keyboardReturnOrEnter, .keypadEnter:
            return ("\r", false)
        default:
            return nil
        }
    }

    private static func ctrlByte(for usage: UIKeyboardHIDUsage) -> UInt32? {
        switch usage {
        case .keyboardA: return 0x01
        case .keyboardB: return 0x02
        case .keyboardC: return 0x03
        case .keyboardD: return 0x04
        case .keyboardE: return 0x05
        case .keyboardF: return 0x06
        case .keyboardG: return 0x07
        case .keyboardH: return 0x08
        case .keyboardI: return 0x09
        case .keyboardJ: return 0x0A
        case .keyboardK: return 0x0B
        case .keyboardL: return 0x0C
        case .keyboardM: return 0x0D
        case .keyboardN: return 0x0E
        case .keyboardO: return 0x0F
        case .keyboardP: return 0x10
        case .keyboardQ: return 0x11
        case .keyboardR: return 0x12
        case .keyboardS: return 0x13
        case .keyboardT: return 0x14
        case .keyboardU: return 0x15
        case .keyboardV: return 0x16
        case .keyboardW: return 0x17
        case .keyboardX: return 0x18
        case .keyboardY: return 0x19
        case .keyboardZ: return 0x1A
        case .keyboardOpenBracket: return 0x1B
        case .keyboardBackslash: return 0x1C
        case .keyboardCloseBracket: return 0x1D
        case .keyboard6: return 0x1E
        case .keyboardHyphen: return 0x1F
        case .keyboardSpacebar: return 0x00
        default: return nil
        }
    }
}

private struct TerminalKeyboardProxy: UIViewRepresentable {
    @Binding var isFocused: Bool
    var stickyCtrl: Bool
    var onText: (_ data: String, _ consumedCtrl: Bool) -> Void

    func makeUIView(context: Context) -> TerminalKeyCaptureView {
        let view = TerminalKeyCaptureView(frame: CGRect(x: 0, y: 0, width: 1, height: 1))
        view.stickyCtrl = stickyCtrl
        view.shouldBeFocused = isFocused
        view.onText = onText
        view.onResign = {
            DispatchQueue.main.async {
                if isFocused {
                    isFocused = false
                }
            }
        }
        return view
    }

    func updateUIView(_ uiView: TerminalKeyCaptureView, context: Context) {
        uiView.stickyCtrl = stickyCtrl
        uiView.shouldBeFocused = isFocused
        uiView.onText = onText
        if isFocused && !uiView.isFirstResponder {
            DispatchQueue.main.async {
                if uiView.window != nil && uiView.shouldBeFocused && !uiView.isFirstResponder {
                    _ = uiView.becomeFirstResponder()
                }
            }
        } else if !isFocused && uiView.isFirstResponder {
            DispatchQueue.main.async {
                if !uiView.shouldBeFocused && uiView.isFirstResponder {
                    _ = uiView.resignFirstResponder()
                }
            }
        }
    }
}

// MARK: - Native Minimal Terminal View

struct TerminalView: View {
    let hostName: String
    let hostOS: String
    let baseURL: String
    let trustToken: String

    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var scenePhase
    @AppStorage("fd_terminal_font_size") private var fontSizeRaw: Double = 13.0

    @StateObject private var controller = TerminalController()
    @State private var keyboardFocused: Bool = true
    @State private var stickyCtrl: Bool = false
    @State private var sessionPendingKill: TerminalSessionInfo?

    private let canvasBg = Color.black
    private let keyCapBg = Color(red: 0.21, green: 0.21, blue: 0.23)
    private let separatorColor = Color.white.opacity(0.12)
    private let statusGreen = Color(red: 0.19, green: 0.82, blue: 0.35)

    private var fontSize: CGFloat {
        CGFloat(min(max(fontSizeRaw, 11.0), 17.0))
    }

    var body: some View {
        VStack(spacing: 0) {
            minimalTopBar

            ZStack(alignment: .center) {
                terminalCanvas

                TerminalKeyboardProxy(
                    isFocused: $keyboardFocused,
                    stickyCtrl: stickyCtrl
                ) { data, consumedCtrl in
                    if consumedCtrl {
                        stickyCtrl = false
                    }
                    controller.sendInput(data)
                }
                .frame(width: 1, height: 1)
                .opacity(0.01)

                if controller.isLoading && controller.sessions.isEmpty {
                    ProgressView()
                        .tint(.white.opacity(0.75))
                }
            }
            .background(canvasBg)

            if let errorMessage = controller.errorMessage {
                HStack(spacing: 8) {
                    Text(errorMessage)
                        .font(.system(size: 12))
                        .foregroundColor(.white.opacity(0.82))
                        .lineLimit(1)
                    Spacer()
                    Button(mobileActionLabel("重试", "Try again")) {
                        controller.errorMessage = nil
                        Task { await controller.bootstrapSessions() }
                    }
                    .font(.system(size: 12, weight: .medium))
                    .foregroundColor(.white)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(Color(red: 0.24, green: 0.10, blue: 0.10))
            }

            accessoryKeyBar
        }
        .background(canvasBg.ignoresSafeArea())
        .preferredColorScheme(.dark)
        .task {
            await controller.start(
                baseURL: baseURL,
                trustToken: trustToken,
                hostOS: hostOS,
                fontSize: fontSize
            )
        }
        .onDisappear {
            keyboardFocused = false
            controller.teardown()
        }
        .onChange(of: fontSizeRaw) { _ in
            controller.setFontSize(fontSize)
        }
        .onChange(of: keyboardFocused) { focused in
            controller.setKeyboardFocused(focused)
        }
        .onChange(of: scenePhase) { phase in
            if phase == .active {
                controller.handleSceneActive()
            }
        }
        .alert(
            mobileActionLabel("终止会话？", "End this terminal?"),
            isPresented: Binding(
                get: { sessionPendingKill != nil },
                set: { if !$0 { sessionPendingKill = nil } }
            ),
            presenting: sessionPendingKill
        ) { target in
            Button(mobileActionLabel("取消", "Cancel"), role: .cancel) {}
            Button(mobileActionLabel("终止", "End"), role: .destructive) {
                Task { await controller.killSession(target) }
            }
        } message: { target in
            Text(mobileActionLabel("将结束 \(hostName) 上的「\(tabTitle(for: target))」进程。", "This ends “\(tabTitle(for: target))” on \(hostName)."))
        }
    }

    // MARK: - Minimal Single-Row Top Bar

    private var minimalTopBar: some View {
        HStack(spacing: 6) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    if controller.sessions.isEmpty {
                        Text(hostName)
                            .font(.system(size: 13, weight: .medium, design: .monospaced))
                            .foregroundColor(.white.opacity(0.55))
                            .lineLimit(1)
                            .padding(.horizontal, 6)
                    } else {
                        ForEach(controller.sessions) { sess in
                            let selected = sess.id == controller.activeSessionId
                            Button {
                                controller.selectSession(sess.id)
                            } label: {
                                HStack(spacing: 5) {
                                    Circle()
                                        .fill(sess.isAlive ? statusGreen : Color(white: 0.42))
                                        .frame(width: 6, height: 6)
                                    Text(tabTitle(for: sess))
                                        .font(.system(size: 12.5, weight: selected ? .medium : .regular, design: .monospaced))
                                        .foregroundColor(selected ? .white : .white.opacity(0.55))
                                        .lineLimit(1)
                                }
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                                .background(
                                    selected ? Color.white.opacity(0.14) : Color.clear,
                                    in: RoundedRectangle(cornerRadius: Corner.small, style: .continuous)
                                )
                            }
                            .buttonStyle(.plain)
                            .contextMenu {
                                Button {
                                    if let text = controller.plainText(for: sess.id) {
                                        UIPasteboard.general.string = text
                                    }
                                } label: {
                                    Label(mobileActionLabel("复制输出", "Copy output"), systemImage: "doc.on.doc")
                                }
                                Button(role: .destructive) {
                                    sessionPendingKill = sess
                                } label: {
                                    Label(mobileActionLabel("终止会话", "End terminal"), systemImage: "xmark.circle")
                                }
                            }
                        }
                    }
                }
                .padding(.leading, 10)
                .padding(.vertical, 6)
            }

            Menu {
                ForEach(controller.shellMenuOptions, id: \.self) { shell in
                    Button {
                        Task { await controller.createNewSession(shell: shell) }
                    } label: {
                        Text(shellDisplayName(shell))
                    }
                }
                Divider()
                Button {
                    fontSizeRaw = min(17.0, fontSizeRaw + 1.0)
                } label: {
                    Label(mobileActionLabel("增大字号", "Larger text"), systemImage: "textformat.size.larger")
                }
                Button {
                    fontSizeRaw = max(11.0, fontSizeRaw - 1.0)
                } label: {
                    Label(mobileActionLabel("减小字号", "Smaller text"), systemImage: "textformat.size.smaller")
                }
                Button {
                    Task { await controller.refreshSessionList() }
                } label: {
                    Label(mobileActionLabel("刷新会话", "Refresh"), systemImage: "arrow.clockwise")
                }
            } label: {
                Image(systemName: "plus")
                    .font(.system(size: 15, weight: .medium))
                    .foregroundColor(.white.opacity(0.82))
                    .frame(width: 32, height: 32)
                    .contentShape(Rectangle())
            }

            Button {
                keyboardFocused = false
                dismiss()
            } label: {
                Text(mobileActionLabel("完成", "Done"))
                    .font(.system(size: 14, weight: .regular))
                    .foregroundColor(.white.opacity(0.75))
                    .padding(.horizontal, 8)
                    .padding(.vertical, 6)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .padding(.trailing, 6)
        }
        .frame(height: 42)
        .remoteSurface(RoundedRectangle(cornerRadius: Corner.large, style: .continuous))
        .environment(\.colorScheme, .dark)
        .overlay(alignment: .bottom) {
            Rectangle().fill(separatorColor).frame(height: 0.5)
        }
    }

    // MARK: - Full-Bleed Terminal Canvas

    private var terminalCanvas: some View {
        GeometryReader { geo in
            ScrollViewReader { proxy in
                ScrollView(.vertical, showsIndicators: true) {
                    VStack(alignment: .leading, spacing: 0) {
                        Text(controller.renderedOutput)
                            .lineSpacing(1.5)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .textSelection(.enabled)
                            .padding(.horizontal, 8)
                            .padding(.top, 6)
                            .padding(.bottom, 12)

                        Color.clear
                            .frame(height: 1)
                            .id("terminal_bottom_anchor")
                    }
                    .frame(minHeight: geo.size.height, alignment: .topLeading)
                }
                .contentShape(Rectangle())
                .simultaneousGesture(
                    TapGesture().onEnded {
                        keyboardFocused = true
                    }
                )
                .onChange(of: controller.outputVersion) { _ in
                    proxy.scrollTo("terminal_bottom_anchor", anchor: .bottom)
                }
            }
            .onAppear {
                controller.updateDimensions(size: geo.size)
            }
            .onChange(of: geo.size) { newSize in
                controller.updateDimensions(size: newSize)
            }
            .onChange(of: fontSizeRaw) { _ in
                controller.updateDimensions(size: geo.size)
            }
        }
        .background(canvasBg)
    }

    // MARK: - Single-Row Native Keyboard Accessory Bar

    private var accessoryKeyBar: some View {
        VStack(spacing: 0) {
            Rectangle().fill(separatorColor).frame(height: 0.5)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    keyCap("Esc") { controller.sendInput("\u{1B}") }
                    keyCap("Tab") { controller.sendInput("\t") }

                    Button {
                        stickyCtrl.toggle()
                    } label: {
                        Text("Ctrl")
                            .font(.system(size: 13, weight: .medium, design: .monospaced))
                            .foregroundColor(stickyCtrl ? .black : .white)
                            .frame(minWidth: 38, minHeight: 32)
                            .padding(.horizontal, 8)
                            .background(
                                stickyCtrl ? Color.white : keyCapBg,
                                in: RoundedRectangle(cornerRadius: Corner.small, style: .continuous)
                            )
                    }
                    .buttonStyle(.plain)

                    keyCap("^C") { controller.sendInput("\u{03}") }

                    keyCap("←") { controller.sendInput("\u{1B}[D") }
                    keyCap("↑") { controller.sendInput("\u{1B}[A") }
                    keyCap("↓") { controller.sendInput("\u{1B}[B") }
                    keyCap("→") { controller.sendInput("\u{1B}[C") }

                    keyCap("/") { controller.sendInput("/") }
                    keyCap("|") { controller.sendInput("|") }
                    keyCap("~") { controller.sendInput("~") }

                    Button {
                        if let paste = UIPasteboard.general.string, !paste.isEmpty {
                            let normalized = paste
                                .replacingOccurrences(of: "\r\n", with: "\r")
                                .replacingOccurrences(of: "\n", with: "\r")
                            controller.sendInput(normalized)
                        }
                    } label: {
                        Text(mobileActionLabel("粘贴", "Paste"))
                            .font(.system(size: 12.5, weight: .medium))
                            .foregroundColor(.white)
                            .frame(minWidth: 40, minHeight: 32)
                            .padding(.horizontal, 8)
                            .background(
                                keyCapBg,
                                in: RoundedRectangle(cornerRadius: Corner.small, style: .continuous)
                            )
                    }
                    .buttonStyle(.plain)

                    Button {
                        keyboardFocused.toggle()
                    } label: {
                        Image(systemName: keyboardFocused ? "keyboard.chevron.compact.down" : "keyboard")
                            .font(.system(size: 14, weight: .regular))
                            .foregroundColor(.white.opacity(0.9))
                            .frame(width: 36, height: 32)
                            .background(
                                keyCapBg,
                                in: RoundedRectangle(cornerRadius: Corner.small, style: .continuous)
                            )
                    }
                    .buttonStyle(.plain)
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 6)
            }
            .remoteSurface(RoundedRectangle(cornerRadius: Corner.large, style: .continuous))
            .environment(\.colorScheme, .dark)
        }
    }

    private func keyCap(_ label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(label)
                .font(.system(size: 13, weight: .medium, design: .monospaced))
                .foregroundColor(.white)
                .frame(minWidth: 32, minHeight: 32)
                .padding(.horizontal, 7)
                .background(
                    keyCapBg,
                    in: RoundedRectangle(cornerRadius: Corner.small, style: .continuous)
                )
        }
        .buttonStyle(.plain)
    }

    // MARK: - Formatting Helpers

    private func tabTitle(for session: TerminalSessionInfo) -> String {
        let raw = session.displayTitle
        return shellDisplayName(raw)
    }

    private func shellDisplayName(_ shell: String) -> String {
        switch shell.lowercased() {
        case "powershell", "pwsh": return "PowerShell"
        case "wsl2", "wsl": return "WSL2"
        case "cmd": return "CMD"
        case "zsh": return "zsh"
        case "bash": return "bash"
        default: return shell
        }
    }
}
