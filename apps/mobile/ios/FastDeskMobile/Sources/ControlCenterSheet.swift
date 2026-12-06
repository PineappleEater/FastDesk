import SwiftUI

struct ControlCenterSheet: View {
    let hostName: String
    let hostOS: String
    let linkBadge: String
    let sidecarBaseURL: String
    let trustToken: String
    @Binding var options: StreamSessionOptions
    let onDisconnect: () -> Void
    let onSendShortcut: (String) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var dpiAvailable: [UInt32] = [100, 125, 150, 175, 200]
    @State private var statusNotice: String?

    private let resolutions: [(label: String, w: Int, h: Int)] = [
        ("2560×1600", 2560, 1600),
        ("1920×1200", 1920, 1200),
        ("1920×1080", 1920, 1080),
        ("3024×1890", 3024, 1890),
    ]

    var body: some View {
        NavigationStack {
            List {
                Section {
                    HStack {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(hostName)
                                .font(.headline)
                            Text("\(hostOS) · \(linkBadge)")
                                .font(.caption)
                                .foregroundColor(.secondary)
                        }
                        Spacer()
                        Button(role: .destructive) {
                            dismiss()
                            onDisconnect()
                        } label: {
                            Label("断开", systemImage: "power")
                                .font(.subheadline.weight(.semibold))
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(.red)
                        .controlSize(.small)
                    }
                }

                Section("画质预设与编码") {
                    Picker("预设模式", selection: $options.preset) {
                        ForEach(StreamPreset.allCases) { p in
                            Text(p.title).tag(p)
                        }
                    }
                    .onChange(of: options.preset) { next in
                        options.fps = next.defaultFps
                        options.chroma444 = next.defaultChroma444
                    }

                    Picker("目标分辨率", selection: Binding(
                        get: { "\(options.resolutionWidth)x\(options.resolutionHeight)" },
                        set: { raw in
                            let parts = raw.split(separator: "x").compactMap { Int($0) }
                            if parts.count == 2 {
                                options.resolutionWidth = parts[0]
                                options.resolutionHeight = parts[1]
                            }
                        }
                    )) {
                        ForEach(resolutions, id: \.label) { item in
                            Text(item.label).tag("\(item.w)x\(item.h)")
                        }
                    }

                    Picker("帧率上限", selection: $options.fps) {
                        Text("60 Hz").tag(60)
                        Text("120 Hz").tag(120)
                    }
                    .pickerStyle(.segmented)

                    Toggle("HEVC 10-bit 4:4:4 无损文字", isOn: $options.chroma444)
                }

                Section("显示与安全") {
                    Toggle("远端隐私屏 (黑屏防窥)", isOn: Binding(
                        get: { options.privacyScreen },
                        set: { val in
                            let prev = options.privacyScreen
                            options.privacyScreen = val
                            Task {
                                do {
                                    try await RustCoreBridge.setPrivacy(
                                        baseURL: sidecarBaseURL,
                                        trustToken: trustToken,
                                        enabled: val
                                    )
                                    statusNotice = val ? "已开启远端隐私屏" : "已恢复远端显示器"
                                } catch {
                                    options.privacyScreen = prev
                                    statusNotice = "隐私屏切换失败: \(error.localizedDescription)"
                                }
                            }
                        }
                    ))

                    Toggle("静音本机播放", isOn: $options.localAudioMuted)

                    Toggle("静音被控主机扬声器", isOn: Binding(
                        get: { options.hostAudioMuted },
                        set: { val in
                            let prev = options.hostAudioMuted
                            options.hostAudioMuted = val
                            Task {
                                do {
                                    try await RustCoreBridge.sendSystemAction(
                                        baseURL: sidecarBaseURL,
                                        trustToken: trustToken,
                                        action: "mute_host",
                                        enabled: val
                                    )
                                    statusNotice = val ? "已静音被控主机扬声器" : "已恢复被控主机扬声器"
                                } catch {
                                    options.hostAudioMuted = prev
                                    statusNotice = "主机静音切换失败: \(error.localizedDescription)"
                                }
                            }
                        }
                    ))

                    if hostOS.lowercased() == "windows" {
                        Picker("Windows DPI 缩放", selection: Binding(
                            get: { options.dpiPercent },
                            set: { val in
                                let prev = options.dpiPercent
                                options.dpiPercent = val
                                Task {
                                    do {
                                        let updated = try await RustCoreBridge.setDisplayScale(
                                            baseURL: sidecarBaseURL,
                                            trustToken: trustToken,
                                            percent: val
                                        )
                                        options.dpiPercent = updated.percent ?? val
                                        statusNotice = "远端 DPI 已切换至 \(options.dpiPercent)%"
                                    } catch {
                                        options.dpiPercent = prev
                                        statusNotice = "设置远端 DPI 失败: \(error.localizedDescription)"
                                    }
                                }
                            }
                        )) {
                            ForEach(dpiAvailable, id: \.self) { pct in
                                Text("\(pct)%").tag(pct)
                            }
                        }
                    }
                }

                Section("远端系统快捷指令") {
                    HStack(spacing: 10) {
                        Button {
                            onSendShortcut("ctrl_alt_del")
                            dismiss()
                        } label: {
                            Label("Ctrl+Alt+Del", systemImage: "keyboard")
                                .font(.caption.weight(.medium))
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)

                        Button {
                            Task {
                                do {
                                    try await RustCoreBridge.sendSystemAction(
                                        baseURL: sidecarBaseURL,
                                        trustToken: trustToken,
                                        action: "taskmgr",
                                        enabled: nil
                                    )
                                    statusNotice = "已唤起远端任务管理器"
                                } catch {
                                    statusNotice = "任务管理器指令失败: \(error.localizedDescription)"
                                }
                            }
                        } label: {
                            Label("任务管理器", systemImage: "cpu")
                                .font(.caption.weight(.medium))
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)

                        Button {
                            Task {
                                do {
                                    try await RustCoreBridge.sendSystemAction(
                                        baseURL: sidecarBaseURL,
                                        trustToken: trustToken,
                                        action: "lock",
                                        enabled: nil
                                    )
                                    statusNotice = "已锁屏"
                                } catch {
                                    statusNotice = "锁屏指令失败: \(error.localizedDescription)"
                                }
                            }
                        } label: {
                            Label("锁屏", systemImage: "lock.fill")
                                .font(.caption.weight(.medium))
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)
                    }
                    .padding(.vertical, 4)
                }

                if let statusNotice {
                    Section {
                        Text(statusNotice)
                            .font(.caption)
                            .foregroundColor(.secondary)
                    }
                }
            }
            .navigationTitle("控制中心")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("完成") { dismiss() }
                }
            }
            .task {
                if hostOS.lowercased() == "windows",
                   let scale = try? await RustCoreBridge.getDisplayScale(
                       baseURL: sidecarBaseURL,
                       trustToken: trustToken
                   )
                {
                    if let pct = scale.percent { options.dpiPercent = pct }
                    if let avail = scale.available, !avail.isEmpty {
                        dpiAvailable = avail.filter { $0 >= 100 && $0 <= 250 }
                    }
                }
            }
        }
        .presentationDetents([.medium, .large])
    }
}
