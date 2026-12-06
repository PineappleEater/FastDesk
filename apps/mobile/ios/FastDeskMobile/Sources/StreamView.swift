import Network
import SwiftUI

/// Lightweight UDP loopback sender forwarding translated `DecodedInputEvent`s
/// into the Rust core's `local_control_udp_port` (`channel_id = 2` -> iroh datagram).
final class LoopbackControlChannel {
    private var connection: NWConnection?

    init(port: UInt16) {
        guard port > 0, let nwPort = NWEndpoint.Port(rawValue: port) else { return }
        let conn = NWConnection(host: .ipv4(.loopback), port: nwPort, using: .udp)
        conn.start(queue: .global(qos: .userInteractive))
        self.connection = conn
    }

    deinit {
        connection?.cancel()
    }

    func send(_ events: [DecodedInputEvent]) {
        guard let conn = connection, !events.isEmpty else { return }
        for ev in events {
            let packet = encodeWirePacket(ev)
            conn.send(content: packet, completion: .idempotent)
        }
    }

    private func encodeWirePacket(_ ev: DecodedInputEvent) -> Data {
        var data = Data()
        switch ev {
        case .mouseMoveRel(let dx, let dy):
            data.append(0x01)
            withUnsafeBytes(of: dx.bigEndian) { data.append(contentsOf: $0) }
            withUnsafeBytes(of: dy.bigEndian) { data.append(contentsOf: $0) }
        case .mouseMoveAbs(let x, let y, let refW, let refH):
            data.append(0x02)
            withUnsafeBytes(of: x.bigEndian) { data.append(contentsOf: $0) }
            withUnsafeBytes(of: y.bigEndian) { data.append(contentsOf: $0) }
            withUnsafeBytes(of: refW.bigEndian) { data.append(contentsOf: $0) }
            withUnsafeBytes(of: refH.bigEndian) { data.append(contentsOf: $0) }
        case .mouseButton(let pressed, let button):
            data.append(0x03)
            data.append(pressed ? 0x07 : 0x08)
            data.append(button)
        case .highResScroll(let dv, let dh):
            data.append(0x04)
            withUnsafeBytes(of: dv.bigEndian) { data.append(contentsOf: $0) }
            withUnsafeBytes(of: dh.bigEndian) { data.append(contentsOf: $0) }
        case .keyboard(let vk, let down, let mods):
            data.append(0x05)
            withUnsafeBytes(of: vk.bigEndian) { data.append(contentsOf: $0) }
            data.append(down ? 0x03 : 0x04)
            data.append(mods)
        case .viewportChanged:
            break
        }
        return data
    }
}

struct StreamView: View {
    let peer: PeerDevice
    let tunnel: TunnelConnectionInfo
    let trustToken: String
    let onDisconnect: () -> Void

    @State private var options = StreamSessionOptions()
    @State private var currentZoom: CGFloat = 1.0
    @State private var resetZoomToken: Int = 0
    @State private var showHUD: Bool = true
    @State private var showKeyboardBar: Bool = true

    @State private var stickyCtrl: Bool = false
    @State private var stickyAlt: Bool = false
    @State private var stickyWin: Bool = false

    @State private var showControlCenter: Bool = false
    @State private var showFiles: Bool = false
    @State private var showClipboard: Bool = false
    @State private var toastMessage: String?

    @State private var controlChannel: LoopbackControlChannel?

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()

            MetalVideoCanvas(
                touchMode: options.touchMode,
                streamSize: CGSize(
                    width: options.resolutionWidth,
                    height: options.resolutionHeight
                ),
                dragLock: options.dragLock,
                resetZoomToken: resetZoomToken,
                onInputEvents: { events in
                    let modified = applyStickyModifiers(events)
                    controlChannel?.send(modified)
                },
                onZoomChanged: { zoom in
                    currentZoom = zoom
                }
            )
            .ignoresSafeArea()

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

                // Bottom floating touch mode + virtual modifier / shortcut bar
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
        .onAppear {
            controlChannel = LoopbackControlChannel(port: tunnel.local_control_udp_port)
        }
        .onDisappear {
            controlChannel = nil
        }
        .sheet(isPresented: $showControlCenter) {
            ControlCenterSheet(
                hostName: peer.hostname,
                hostOS: peer.os,
                linkBadge: peer.linkBadgeText,
                sidecarBaseURL: tunnel.sidecarBaseURL,
                trustToken: trustToken,
                options: $options,
                onDisconnect: onDisconnect,
                onSendShortcut: { name in
                    sendShortcut(name, label: name.uppercased())
                }
            )
        }
        .sheet(isPresented: $showFiles) {
            FileTransferSheet(
                hostName: peer.hostname,
                baseURL: tunnel.sidecarBaseURL,
                trustToken: trustToken
            )
        }
        .sheet(isPresented: $showClipboard) {
            ClipboardSyncSheet(
                hostName: peer.hostname,
                baseURL: tunnel.sidecarBaseURL,
                trustToken: trustToken
            )
        }
    }

    private var topOverlayBar: some View {
        HStack(spacing: 10) {
            Button {
                onDisconnect()
            } label: {
                Image(systemName: "xmark")
                    .font(.caption.weight(.bold))
                    .frame(width: 28, height: 28)
                    .background(.white.opacity(0.14), in: Circle())
            }

            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 6) {
                    Text(peer.hostname)
                        .font(.caption.weight(.semibold))
                    Text(peer.linkBadgeText)
                        .font(.system(size: 10, weight: .semibold))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(peer.linkBadgeColor.opacity(0.85), in: Capsule())
                }
                Text("\(options.resolutionWidth)×\(options.resolutionHeight) · \(options.fps)Hz · \(options.chroma444 ? "4:4:4 10-bit" : "4:2:0")")
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundColor(.white.opacity(0.72))
            }

            Spacer()

            if currentZoom > 1.02 {
                Button {
                    resetZoomToken += 1
                    flash("已重置画面缩放")
                } label: {
                    Text(String(format: "%.1f×", currentZoom))
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 5)
                        .background(.white.opacity(0.16), in: Capsule())
                }
            }

            Button {
                showFiles = true
            } label: {
                Image(systemName: "folder")
                    .font(.caption.weight(.semibold))
                    .frame(width: 30, height: 30)
                    .background(.white.opacity(0.12), in: Circle())
            }

            Button {
                showClipboard = true
            } label: {
                Image(systemName: "doc.on.clipboard")
                    .font(.caption.weight(.semibold))
                    .frame(width: 30, height: 30)
                    .background(.white.opacity(0.12), in: Circle())
            }

            Button {
                showControlCenter = true
            } label: {
                Image(systemName: "slider.horizontal.3")
                    .font(.caption.weight(.semibold))
                    .frame(width: 30, height: 30)
                    .background(Color.accentColor.opacity(0.85), in: Circle())
            }

            Button {
                withAnimation(.easeOut(duration: 0.2)) { showHUD = false }
            } label: {
                Image(systemName: "chevron.up")
                    .font(.caption2.weight(.bold))
                    .frame(width: 26, height: 26)
                    .background(.white.opacity(0.1), in: Circle())
            }
        }
        .foregroundColor(.white)
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .padding(.horizontal, 12)
        .padding(.top, 6)
    }

    private var bottomControlPill: some View {
        HStack(spacing: 8) {
            Picker("触控模式", selection: $options.touchMode) {
                ForEach(TouchControlMode.allCases, id: \.self) { m in
                    Text(m.title).tag(m)
                }
            }
            .pickerStyle(.segmented)
            .frame(maxWidth: 220)

            if options.touchMode == .trackpadRelative {
                Button {
                    options.dragLock.toggle()
                    flash(options.dragLock ? "拖拽锁定已开启" : "拖拽锁定已关闭")
                } label: {
                    Label("拖拽", systemImage: options.dragLock ? "hand.tap.fill" : "hand.tap")
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(
                            options.dragLock ? Color.accentColor : Color.white.opacity(0.15),
                            in: Capsule()
                        )
                        .foregroundColor(.white)
                }
            }

            Button {
                withAnimation(.easeInOut(duration: 0.18)) {
                    showKeyboardBar.toggle()
                }
            } label: {
                Image(systemName: "keyboard")
                    .font(.caption.weight(.semibold))
                    .foregroundColor(.white)
                    .padding(8)
                    .background(
                        showKeyboardBar ? Color.accentColor.opacity(0.85) : Color.white.opacity(0.15),
                        in: Circle()
                    )
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(.ultraThinMaterial, in: Capsule())
    }

    private var virtualShortcutBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                stickyModButton("Ctrl", active: $stickyCtrl)
                stickyModButton("Alt", active: $stickyAlt)
                stickyModButton("Win", active: $stickyWin)

                Divider()
                    .frame(height: 18)
                    .background(.white.opacity(0.25))

                shortcutChip("Esc", key: "esc")
                shortcutChip("Tab", key: "tab")
                shortcutChip("Del", key: "del")
                shortcutChip("复制", key: "copy")
                shortcutChip("粘贴", key: "paste")
                shortcutChip("任务管理器", key: "taskmgr")
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
        }
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .padding(.horizontal, 12)
    }

    private func stickyModButton(_ title: String, active: Binding<Bool>) -> some View {
        Button {
            active.wrappedValue.toggle()
        } label: {
            Text(title)
                .font(.caption2.weight(.semibold))
                .foregroundColor(.white)
                .padding(.horizontal, 10)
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
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(Color.white.opacity(0.14), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        }
    }

    private func sendShortcut(_ name: String, label: String) {
        let evs = RustCoreBridge.shortcutEvents(name: name)
        controlChannel?.send(evs)
        flash("已发送 \(label)")
    }

    private func applyStickyModifiers(_ events: [DecodedInputEvent]) -> [DecodedInputEvent] {
        var modMask: UInt8 = 0
        if stickyCtrl { modMask |= 0x02 }
        if stickyAlt { modMask |= 0x04 }
        if stickyWin { modMask |= 0x08 }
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
