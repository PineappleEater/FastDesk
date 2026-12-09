import SwiftUI
import UIKit

/// Hidden UIKeyInput bridge allowing the native iOS keyboard (including Chinese/Unicode IME)
/// to stream ASCII virtual keys over the low-latency input channel and non-ASCII Unicode / CJK
/// text directly via Sidecar `/v1/input/text`.
private struct RemoteKeyboardProxy: UIViewRepresentable {
    @Binding var isActive: Bool
    var onKey: (_ vk: Int16, _ modifiers: UInt8) -> Void
    var onUnicodeText: (_ text: String) -> Void

    final class KeyCaptureView: UIView, UIKeyInput {
        var onKey: ((_ vk: Int16, _ modifiers: UInt8) -> Void)?
        var onUnicodeText: ((_ text: String) -> Void)?
        var onResign: (() -> Void)?

        var hasText: Bool { true }
        override var canBecomeFirstResponder: Bool { true }

        var autocorrectionType: UITextAutocorrectionType = .no
        var spellCheckingType: UITextSpellCheckingType = .no
        var smartQuotesType: UITextSmartQuotesType = .no
        var smartDashesType: UITextSmartDashesType = .no
        var smartInsertDeleteType: UITextSmartInsertDeleteType = .no

        override func resignFirstResponder() -> Bool {
            let ok = super.resignFirstResponder()
            if ok { onResign?() }
            return ok
        }

        func insertText(_ text: String) {
            guard !text.isEmpty else { return }
            let hasNonASCII = text.unicodeScalars.contains { !$0.isASCII }
            if hasNonASCII {
                onUnicodeText?(text)
                return
            }

            // Fast ASCII VK path for single characters, Return, Tab, Space, and Ctrl+Key combos.
            var unmappedFound = false
            var mapped: [(Int16, UInt8)] = []
            mapped.reserveCapacity(text.unicodeScalars.count)
            for scalar in text.unicodeScalars {
                if let pair = Self.mapUnicodeScalar(scalar) {
                    mapped.append(pair)
                } else {
                    unmappedFound = true
                    break
                }
            }
            if unmappedFound {
                onUnicodeText?(text)
            } else {
                for (vk, mods) in mapped {
                    onKey?(vk, mods)
                }
            }
        }

        func deleteBackward() {
            onKey?(0x08, 0)
        }

        private static func mapUnicodeScalar(_ s: UnicodeScalar) -> (Int16, UInt8)? {
            switch s.value {
            case 10, 13: return (0x0D, 0)
            case 9: return (0x09, 0)
            case 32: return (0x20, 0)
            case 65...90: return (Int16(s.value), 0x01)
            case 97...122: return (Int16(s.value - 32), 0)
            case 48...57: return (Int16(s.value), 0)
            // Shifted number row !@#$%^&*()
            case 33: return (0x31, 0x01) // !
            case 64: return (0x32, 0x01) // @
            case 35: return (0x33, 0x01) // #
            case 36: return (0x34, 0x01) // $
            case 37: return (0x35, 0x01) // %
            case 94: return (0x36, 0x01) // ^
            case 38: return (0x37, 0x01) // &
            case 42: return (0x38, 0x01) // *
            case 40: return (0x39, 0x01) // (
            case 41: return (0x30, 0x01) // )
            // OEM punctuation
            case 96: return (0xC0, 0)    // `
            case 126: return (0xC0, 0x01) // ~
            case 45: return (0xBD, 0)    // -
            case 95: return (0xBD, 0x01) // _
            case 61: return (0xBB, 0)    // =
            case 43: return (0xBB, 0x01) // +
            case 91: return (0xDB, 0)    // [
            case 123: return (0xDB, 0x01) // {
            case 93: return (0xDD, 0)    // ]
            case 125: return (0xDD, 0x01) // }
            case 92: return (0xDC, 0)    // \
            case 124: return (0xDC, 0x01) // |
            case 59: return (0xBA, 0)    // ;
            case 58: return (0xBA, 0x01) // :
            case 39: return (0xDE, 0)    // '
            case 34: return (0xDE, 0x01) // "
            case 44: return (0xBC, 0)    // ,
            case 60: return (0xBC, 0x01) // <
            case 46: return (0xBE, 0)    // .
            case 62: return (0xBE, 0x01) // >
            case 47: return (0xBF, 0)    // /
            case 63: return (0xBF, 0x01) // ?
            default: return nil
            }
        }
    }

    func makeUIView(context: Context) -> KeyCaptureView {
        let v = KeyCaptureView(frame: .zero)
        v.onKey = onKey
        v.onUnicodeText = onUnicodeText
        v.onResign = { DispatchQueue.main.async { isActive = false } }
        return v
    }

    func updateUIView(_ uiView: KeyCaptureView, context: Context) {
        uiView.onKey = onKey
        uiView.onUnicodeText = onUnicodeText
        if isActive && !uiView.isFirstResponder {
            DispatchQueue.main.async { uiView.becomeFirstResponder() }
        } else if !isActive && uiView.isFirstResponder {
            DispatchQueue.main.async { uiView.resignFirstResponder() }
        }
    }
}

struct StreamView: View {
    let peer: PeerDevice
    let tunnel: TunnelConnectionInfo
    let config: WorkspaceConfig
    let onDisconnect: () -> Void

    @State private var options = StreamSessionOptions()
    @State private var currentZoom: CGFloat = 1.0
    @State private var resetZoomToken: Int = 0
    @State private var showHUD: Bool = true
    @State private var showKeyboardBar: Bool = false
    @State private var systemKeyboardActive: Bool = false

    @State private var stickyCtrl: Bool = false
    @State private var stickyAlt: Bool = false
    @State private var stickyWin: Bool = false

    @State private var customMacros: [CustomMacro] = MacroStore.load()
    @State private var showMacroManager: Bool = false

    @State private var showControlCenter: Bool = false
    @State private var showTerminal: Bool = false
    @State private var showFiles: Bool = false
    @State private var showClipboard: Bool = false
    @State private var toastMessage: String?

    @State private var streamStatus: StreamStatusModel?
    @State private var streamRetryToken: Int = 0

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

            RemoteKeyboardProxy(
                isActive: $systemKeyboardActive,
                onKey: { vk, mods in
                    let combinedMods = mods | activeStickyMask()
                    RustCoreBridge.sendStreamInput([
                        .keyboard(vk: vk, down: true, modifiers: combinedMods),
                        .keyboard(vk: vk, down: false, modifiers: 0),
                    ])
                },
                onUnicodeText: { text in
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
            )
            .frame(width: 1, height: 1)
            .opacity(0.01)

            MetalVideoCanvas(
                touchMode: options.touchMode,
                streamSize: CGSize(
                    width: Int(streamStatus?.width ?? 0) > 0 ? Int(streamStatus?.width ?? 0) : options.resolutionWidth,
                    height: Int(streamStatus?.height ?? 0) > 0 ? Int(streamStatus?.height ?? 0) : options.resolutionHeight
                ),
                dragLock: options.dragLock,
                resetZoomToken: resetZoomToken,
                onInputEvents: { events in
                    let modified = applyStickyModifiers(events)
                    RustCoreBridge.sendStreamInput(modified)
                },
                onZoomChanged: { zoom in
                    currentZoom = zoom
                }
            )
            .ignoresSafeArea()

            if (streamStatus?.frames_received ?? 0) == 0 {
                streamLoadingOverlay
            }

            // Top floating HUD bar
            VStack {
                if showHUD {
                    topOverlayBar
                } else {
                    HStack {
                        Spacer()
                        Button {
                            withAnimation(.easeOut(duration: 0.2)) { showHUD = true }
                        } label: {
                            Image(systemName: "chevron.down")
                                .font(.caption.weight(.bold))
                                .foregroundColor(.white)
                                .padding(9)
                                .background(.ultraThinMaterial, in: Circle())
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
                    .padding(.top, 4)
                }

                if let toastMessage {
                    Text(toastMessage)
                        .font(.caption.weight(.medium))
                        .foregroundColor(.white)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(.black.opacity(0.75), in: Capsule())
                        .padding(.top, 6)
                        .transition(.opacity)
                }

                Spacer()

                // Bottom floating touch mode + virtual modifier / macro bar
                VStack(spacing: 8) {
                    bottomControlPill
                    if showKeyboardBar {
                        virtualShortcutBar
                    }
                }
                .padding(.bottom, 10)
            }
        }
        .statusBarHidden(!showHUD)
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
            RustCoreBridge.stopStream()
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
        .sheet(isPresented: $showMacroManager) {
            MacroManagerSheet(macros: $customMacros)
        }
    }

    // MARK: - Top Overlay HUD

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
                withAnimation(.easeOut(duration: 0.2)) { showHUD = false }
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

    // MARK: - Bottom Control Pill & Coder Macro Shortcut Bar

    private var bottomControlPill: some View {
        HStack(spacing: 8) {
            Button {
                withAnimation(.easeInOut(duration: 0.18)) {
                    let next = !(showKeyboardBar || systemKeyboardActive)
                    showKeyboardBar = next
                    systemKeyboardActive = next
                }
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: "keyboard")
                        .font(.caption.weight(.semibold))
                    Text("键盘")
                        .font(.caption2.weight(.semibold))
                }
                .foregroundColor(.white)
                .padding(.horizontal, 12)
                .padding(.vertical, 7)
                .background(
                    (showKeyboardBar || systemKeyboardActive)
                        ? Color.accentColor.opacity(0.90)
                        : Color.white.opacity(0.14),
                    in: Capsule()
                )
            }

            Button {
                withAnimation(.easeInOut(duration: 0.18)) {
                    if options.touchMode == .directTouch {
                        options.touchMode = .trackpadRelative
                        flash("已切换为触控板鼠标")
                    } else {
                        options.touchMode = .directTouch
                        options.dragLock = false
                        flash("已恢复触摸控制")
                    }
                }
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: options.touchMode == .directTouch ? "hand.point.up.left" : "computermouse")
                        .font(.caption.weight(.semibold))
                    Text(options.touchMode.title)
                        .font(.caption2.weight(.semibold))
                }
                .foregroundColor(.white)
                .padding(.horizontal, 12)
                .padding(.vertical, 7)
                .background(
                    options.touchMode == .trackpadRelative
                        ? Color.accentColor.opacity(0.85)
                        : Color.white.opacity(0.14),
                    in: Capsule()
                )
            }

            if options.touchMode == .trackpadRelative {
                Button {
                    options.dragLock.toggle()
                    flash(options.dragLock ? "拖拽锁定已开启" : "拖拽锁定已关闭")
                } label: {
                    Label("拖拽", systemImage: options.dragLock ? "hand.tap.fill" : "hand.tap")
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 10)
                        .padding(.vertical, 7)
                        .background(
                            options.dragLock ? Color.accentColor : Color.white.opacity(0.14),
                            in: Capsule()
                        )
                        .foregroundColor(.white)
                }
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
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
        .shadow(color: .black.opacity(0.32), radius: 18, y: 6)
    }

    private var virtualShortcutBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                Button {
                    systemKeyboardActive.toggle()
                } label: {
                    Label(systemKeyboardActive ? "收起键盘" : "系统键盘", systemImage: "keyboard.chevron.compact.down")
                        .font(.caption2.weight(.semibold))
                        .foregroundColor(.white)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(
                            systemKeyboardActive ? Color.accentColor : Color.white.opacity(0.16),
                            in: Capsule()
                        )
                }

                Divider()
                    .frame(height: 18)
                    .background(.white.opacity(0.25))

                stickyModButton("Ctrl", active: $stickyCtrl)
                stickyModButton("Alt", active: $stickyAlt)
                stickyModButton(peer.isMacOS ? "Cmd" : "Win", active: $stickyWin)

                Divider()
                    .frame(height: 18)
                    .background(.white.opacity(0.25))

                shortcutChip("Esc", key: "esc")
                shortcutChip("Tab", key: "tab")
                rawKeyChip("←", vk: 0x25)
                rawKeyChip("↑", vk: 0x26)
                rawKeyChip("↓", vk: 0x28)
                rawKeyChip("→", vk: 0x27)
                shortcutChip("Del", key: "del")

                Divider()
                    .frame(height: 18)
                    .background(.white.opacity(0.25))

                ForEach(customMacros) { macro in
                    Button {
                        sendCustomMacro(macro)
                    } label: {
                        Text(macro.label)
                            .font(.system(size: 11, weight: .semibold, design: .monospaced))
                            .foregroundColor(.white)
                            .padding(.horizontal, 9)
                            .padding(.vertical, 6)
                            .background(Color.indigo.opacity(0.42), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                    }
                }

                Button {
                    showMacroManager = true
                } label: {
                    Label("宏", systemImage: "plus.circle")
                        .font(.caption2.weight(.semibold))
                        .foregroundColor(.white.opacity(0.9))
                        .padding(.horizontal, 9)
                        .padding(.vertical, 6)
                        .background(Color.white.opacity(0.14), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
        }
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .strokeBorder(
                    LinearGradient(
                        colors: [.white.opacity(0.40), .white.opacity(0.08)],
                        startPoint: .top,
                        endPoint: .bottom
                    ),
                    lineWidth: 0.75
                )
        )
        .shadow(color: .black.opacity(0.28), radius: 14, y: 5)
        .padding(.horizontal, 12)
    }

    private func stickyModButton(_ title: String, active: Binding<Bool>) -> some View {
        Button {
            active.wrappedValue.toggle()
        } label: {
            Text(title)
                .font(.caption2.weight(.semibold))
                .foregroundColor(.white)
                .padding(.horizontal, 9)
                .padding(.vertical, 6)
                .background(
                    active.wrappedValue ? Color.accentColor : Color.white.opacity(0.16),
                    in: RoundedRectangle(cornerRadius: 8, style: .continuous)
                )
        }
    }

    private func shortcutChip(_ title: String, key: String) -> some View {
        Button {
            sendShortcut(key, label: title)
        } label: {
            Text(title)
                .font(.caption2.weight(.medium))
                .foregroundColor(.white)
                .padding(.horizontal, 9)
                .padding(.vertical, 6)
                .background(Color.white.opacity(0.14), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        }
    }

    private func rawKeyChip(_ title: String, vk: Int16) -> some View {
        Button {
            let mods = activeStickyMask()
            RustCoreBridge.sendStreamInput([
                .keyboard(vk: vk, down: true, modifiers: mods),
                .keyboard(vk: vk, down: false, modifiers: 0),
            ])
        } label: {
            Text(title)
                .font(.caption2.weight(.semibold))
                .foregroundColor(.white)
                .padding(.horizontal, 8)
                .padding(.vertical, 6)
                .background(Color.white.opacity(0.14), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        }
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
        let evs = applyStickyModifiers(RustCoreBridge.shortcutEvents(name: name))
        RustCoreBridge.sendStreamInput(evs)
        flash("已发送 \(label)")
    }

    private func sendCustomMacro(_ macro: CustomMacro) {
        let evs = applyStickyModifiers(macro.toInputEvents(isMacHost: peer.isMacOS))
        RustCoreBridge.sendStreamInput(evs)
        flash("已发送 \(macro.label)")
    }

    private func activeStickyMask() -> UInt8 {
        var modMask: UInt8 = 0
        if stickyCtrl { modMask |= 0x02 }
        if stickyAlt { modMask |= 0x04 }
        if stickyWin { modMask |= 0x08 }
        return modMask
    }

    private func applyStickyModifiers(_ events: [DecodedInputEvent]) -> [DecodedInputEvent] {
        let modMask = activeStickyMask()
        guard modMask != 0 else { return events }
        return events.map { ev in
            if case .keyboard(let vk, let down, let mods) = ev {
                return .keyboard(vk: vk, down: down, modifiers: mods | modMask)
            }
            return ev
        }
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

// MARK: - Editable Custom Macro Manager Sheet

private struct MacroManagerSheet: View {
    @Binding var macros: [CustomMacro]
    @Environment(\.dismiss) private var dismiss

    @State private var newLabel: String = ""
    @State private var useCtrl: Bool = true
    @State private var useShift: Bool = false
    @State private var useAlt: Bool = false
    @State private var useWin: Bool = false
    @State private var adaptCmdOnMac: Bool = true
    @State private var selectedKeyIndex: Int = 0

    private let keyChoices: [(name: String, vk: Int16)] = {
        var list: [(String, Int16)] = []
        for ascii in UInt8(65)...UInt8(90) {
            list.append((String(UnicodeScalar(ascii)), Int16(ascii)))
        }
        for digit in UInt8(48)...UInt8(57) {
            list.append((String(UnicodeScalar(digit)), Int16(digit)))
        }
        list.append(contentsOf: [
            ("Tab", 0x09),
            ("Enter", 0x0D),
            ("Esc", 0x1B),
            ("Space", 0x20),
            ("Backspace", 0x08),
            ("Del", 0x2E),
            ("←", 0x25),
            ("↑", 0x26),
            ("→", 0x27),
            ("↓", 0x28),
            ("F1", 0x70), ("F2", 0x71), ("F3", 0x72), ("F4", 0x73),
            ("F5", 0x74), ("F6", 0x75), ("F7", 0x76), ("F8", 0x77),
            ("F9", 0x78), ("F10", 0x79), ("F11", 0x7A), ("F12", 0x7B),
        ])
        return list
    }()

    var body: some View {
        NavigationStack {
            List {
                Section("新建快捷键宏") {
                    TextField("按钮名称（留空自动生成）", text: $newLabel)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)

                    HStack(spacing: 8) {
                        modToggle("Ctrl", isOn: $useCtrl)
                        modToggle("Shift", isOn: $useShift)
                        modToggle("Alt", isOn: $useAlt)
                        modToggle("Win", isOn: $useWin)
                    }
                    .padding(.vertical, 2)

                    Picker("主键", selection: $selectedKeyIndex) {
                        ForEach(0..<keyChoices.count, id: \.self) { idx in
                            Text(keyChoices[idx].name).tag(idx)
                        }
                    }

                    Toggle("连接 macOS 主机时自动将 Ctrl 映射为 Cmd", isOn: $adaptCmdOnMac)

                    Button {
                        addMacro()
                    } label: {
                        Label("添加到快捷栏", systemImage: "plus.circle.fill")
                    }
                }

                Section("已保存快捷键（左滑删除）") {
                    ForEach(macros) { macro in
                        HStack {
                            Text(macro.label)
                                .font(.system(.subheadline, design: .monospaced).weight(.semibold))
                            Spacer()
                            Text(modifierSummary(macro.modifiers))
                                .font(.caption2)
                                .foregroundColor(.secondary)
                        }
                    }
                    .onDelete { offsets in
                        macros.remove(atOffsets: offsets)
                        MacroStore.save(macros)
                    }
                }

                Section {
                    Button(role: .destructive) {
                        macros = MacroStore.reset()
                    } label: {
                        Label("恢复默认开发者快捷键", systemImage: "arrow.counterclockwise")
                    }
                }
            }
            .navigationTitle("自定义快捷键宏")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("完成") { dismiss() }
                }
            }
        }
        .presentationDetents([.medium, .large])
    }

    private func modToggle(_ title: String, isOn: Binding<Bool>) -> some View {
        Button {
            isOn.wrappedValue.toggle()
        } label: {
            Text(title)
                .font(.caption.weight(.semibold))
                .frame(maxWidth: .infinity)
                .padding(.vertical, 6)
                .background(
                    isOn.wrappedValue ? Color.accentColor : Color(.tertiarySystemFill),
                    in: RoundedRectangle(cornerRadius: 8)
                )
                .foregroundColor(isOn.wrappedValue ? .white : .primary)
        }
        .buttonStyle(.plain)
    }

    private func addMacro() {
        let key = keyChoices[selectedKeyIndex]
        var mask: UInt8 = 0
        if useShift { mask |= CustomMacro.modShift }
        if useCtrl { mask |= CustomMacro.modCtrl }
        if useAlt { mask |= CustomMacro.modAlt }
        if useWin { mask |= CustomMacro.modMeta }

        let macMask: UInt8?
        if adaptCmdOnMac && (mask & CustomMacro.modCtrl) != 0 {
            macMask = (mask & ~CustomMacro.modCtrl) | CustomMacro.modMeta
        } else {
            macMask = nil
        }

        let trimmedLabel = newLabel.trimmingCharacters(in: .whitespacesAndNewlines)
        let autoLabel: String = {
            var parts: [String] = []
            if useCtrl { parts.append("Ctrl") }
            if useShift { parts.append("Shift") }
            if useAlt { parts.append("Alt") }
            if useWin { parts.append("Win") }
            parts.append(key.name)
            return parts.joined(separator: "+")
        }()

        let created = CustomMacro(
            id: UUID().uuidString,
            label: trimmedLabel.isEmpty ? autoLabel : trimmedLabel,
            vk: key.vk,
            modifiers: mask,
            macModifiers: macMask
        )
        macros.append(created)
        MacroStore.save(macros)
        newLabel = ""
    }

    private func modifierSummary(_ mask: UInt8) -> String {
        var parts: [String] = []
        if (mask & CustomMacro.modCtrl) != 0 { parts.append("Ctrl") }
        if (mask & CustomMacro.modShift) != 0 { parts.append("Shift") }
        if (mask & CustomMacro.modAlt) != 0 { parts.append("Alt") }
        if (mask & CustomMacro.modMeta) != 0 { parts.append("Win/Cmd") }
        return parts.isEmpty ? "单键" : parts.joined(separator: "+")
    }
}
