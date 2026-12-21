import SwiftUI

struct VoiceOptionsSheet: View {
    @ObservedObject var session: VoiceSession
    let start: (VoiceStart) -> Void
    @Environment(\.dismiss) private var dismiss
    @AppStorage("voice.locale") private var locale = mobileActionLabel("zh-CN", "en-US")
    @State private var key = ""
    @State private var expanded = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Picker(mobileActionLabel("识别语言", "Recognition language"), selection: $locale) {
                        Text("普通话").tag("zh-CN")
                        Text("English").tag("en-US")
                    }
                    Button {
                        start(VoiceStart(locale: locale))
                    } label: {
                        Label(mobileActionLabel("开始语音控制", "Start voice control"), systemImage: "waveform")
                    }
                } footer: {
                    Text(mobileActionLabel("说「点击设置」或「打开控制中心」。本机识别画面文字，录音时暂停远端声音。", "Say “Click Settings” or “Open control center”. Text recognition stays on device. Remote audio pauses while listening."))
                }
                Section {
                    Toggle(mobileActionLabel("自动聚焦", "Auto Focus"), isOn: $session.focusEnabled)
                    if session.focusEnabled {
                        Picker(mobileActionLabel("放大倍数", "Magnification"), selection: $session.focusScale) {
                            ForEach(VoiceFocus.scales, id: \.self) { value in
                                Text(value.formatted() + "×").tag(value)
                            }
                        }.pickerStyle(.segmented)
                    }
                } footer: {
                    Text(mobileActionLabel("跟随鼠标和输入，停下两秒后恢复全屏。", "Follow the pointer and typing. Zoom out after two seconds."))
                }
                Section {
                    Toggle(mobileActionLabel("完全访问", "Full Access"), isOn: $session.fullAccess)
                    if session.fullAccess {
                        Toggle(mobileActionLabel("发送前确认", "Confirm before sending"), isOn: $session.askBeforeReturn)
                    }
                } footer: {
                    Text(mobileActionLabel("仅本次连接。说「输入」直接写入，说「发送」按回车。",
                                           "This connection only. “Type” inserts directly. “Send” presses Return."))
                }
                Section {
                    DisclosureGroup(isExpanded: $expanded) {
                        Text(mobileActionLabel("此模式将麦克风原声发送到 OpenAI，可能产生费用。不发送屏幕画面。仅支持滚动、缩放和停止。临时凭据仅供本次连接，请勿输入长期密钥。",
                                               "This mode sends microphone audio to OpenAI and may incur charges. No screen images are sent. Scroll, zoom and stop only. Use a temporary client secret for this connection. Never enter a permanent API key."))
                            .font(.footnote).foregroundStyle(.secondary)
                        SecureField(mobileActionLabel("临时凭据 ek_…", "Temporary key ek_…"), text: $key)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        Button(mobileActionLabel("同意并连接 OpenAI", "Agree and connect to OpenAI")) {
                            start(VoiceStart(locale: locale, secret: key))
                            key = ""
                        }
                        .disabled(!VoiceRealtime.validSecret(key))
                    } label: {
                        Label(mobileActionLabel("原声模式（试验）", "Live audio (preview)"), systemImage: "waveform.and.mic")
                    }
                }
            }
            .onChange(of: expanded) { value in
                if !value { key = "" }
            }
            .navigationTitle(mobileActionLabel("语音控制", "Voice control"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(mobileActionLabel("完成", "Done")) { dismiss() }
                }
            }
        }
    }
}

struct VoiceBar: View {
    @ObservedObject var session: VoiceSession

    let settings: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduced

    var body: some View {
        HStack(spacing: 0) {
            if session.phase == .listening && !session.cloud && !reduced {
                TimelineView(.animation(minimumInterval: 1 / 24)) { time in
                    let t = time.date.timeIntervalSinceReferenceDate * 6
                    HStack(spacing: 2) {
                        ForEach(0..<5) { i in
                            Capsule().frame(width: 3, height: 5 + (session.heard.isEmpty ? 5 : 14) *
                                abs(sin(t + Double(i) * 0.85)))
                        }
                    }
                }
                .foregroundStyle(Color.accentColor)
                .frame(width: 36, height: 26)
                .accessibilityHidden(true)
            } else {
                Image(systemName: session.cloud ? "cloud" : session.phase == .failed ? "exclamationmark.circle" : "mic")
                    .frame(width: 36)
            }
            VStack(alignment: .leading, spacing: 2) {
                if case .text = session.input.pending {
                    Text(mobileActionLabel("确认输入？", "Insert text?")).font(.caption).foregroundStyle(.secondary)
                }
                Text(verbatim: session.status).font(.subheadline).lineLimit(3)
                    .multilineTextAlignment(.leading).privacySensitive()
            }
            .frame(minWidth: 76, minHeight: 44, alignment: .leading)
            if session.input.pending != nil {
                Button { session.confirm() } label: {
                    Image(systemName: "checkmark").foregroundStyle(Color.accentColor).frame(width: 44, height: 44)
                }.accessibilityLabel(mobileActionLabel("确认", "Confirm"))
            } else {
                Button(action: settings) {
                    Image(systemName: !session.askBeforeReturn ? "bolt.fill" : session.fullAccess ? "checkmark.shield.fill" : "gearshape")
                        .foregroundStyle(session.fullAccess ? Color.accentColor : Color.primary)
                        .frame(width: 44, height: 44)
                }.accessibilityLabel(mobileActionLabel("语音与聚焦", "Voice and focus"))
            }
            Button {
                if session.input.pending != nil { session.cancelPrompt() } else { session.stop() }
            } label: {
                Image(systemName: "xmark").frame(width: 44, height: 44)
            }
            .accessibilityLabel(session.input.pending == nil ? mobileActionLabel("退出语音", "Stop voice control")
                                : mobileActionLabel("取消", "Cancel"))
        }
        .buttonStyle(.plain)
        .padding(.leading, 8).padding(3)
        .remoteSurface(RoundedRectangle(cornerRadius: 25, style: .continuous))
        .frame(maxWidth: 470)
        .padding(.horizontal, 10)
        .padding(.bottom, 8)
    }
}
