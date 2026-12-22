import SwiftUI

/// The language the user speaks. Somebody who reads English menus may still speak
/// Chinese, so every preferred language counts, not only the first.
enum VoiceLanguage {
    static let key = "voice.locale"

    static var automatic: String {
        Locale.preferredLanguages.contains { $0.hasPrefix("zh") } ? "zh-CN" : "en-US"
    }

    static var current: String {
        let saved = UserDefaults.standard.string(forKey: key) ?? ""
        return saved.isEmpty ? automatic : saved
    }
}

struct VoiceLanguagePicker: View {
    @AppStorage(VoiceLanguage.key) private var language = ""

    var body: some View {
        Picker(selection: $language) {
            Text(mobileActionLabel("自动（\(name(VoiceLanguage.automatic))）", "Automatic (\(name(VoiceLanguage.automatic)))")).tag("")
            Text(verbatim: name("zh-CN")).tag("zh-CN")
            Text(verbatim: name("en-US")).tag("en-US")
        } label: { Label(mobileActionLabel("说话的语言", "Spoken language"), systemImage: "mic") }
    }

    private func name(_ code: String) -> String { code == "zh-CN" ? "普通话" : "English" }
}

struct VoiceOptionsSheet: View {
    @ObservedObject var session: VoiceSession
    @Environment(\.dismiss) private var dismiss
    @AppStorage("voice.askBeforeReturn") private var askBeforeReturn = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    VoiceLanguagePicker()
                    Toggle(mobileActionLabel("发送前确认", "Confirm before sending"), isOn: $askBeforeReturn)
                } footer: {
                    Text(mobileActionLabel("看过内容后说「发送」就会发出。打开后，每次发送前都再问一次。",
                                           "Once you have seen the text, “Send” sends it. With this on, you are asked every time."))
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
            }
            .navigationTitle(mobileActionLabel("语音与聚焦", "Voice and focus"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(mobileActionLabel("完成", "Done")) { dismiss() }
                }
            }
        }
    }
}

/// One line for everything voice does: what was heard, what is being done and the answer.
struct VoiceBar: View {
    @ObservedObject var session: VoiceSession
    @ObservedObject var task: StreamTask
    let listen: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduced

    private var listening: Bool { session.phase == .listening }

    private var text: String {
        if session.input.pending != nil || !session.heard.isEmpty || !task.visible { return session.status }
        return task.line.isEmpty ? session.status : task.line
    }

    var body: some View {
        HStack(spacing: 0) {
            symbol.frame(width: 40, height: 44)
            VStack(alignment: .leading, spacing: 2) {
                if case .text = session.input.pending {
                    Text(mobileActionLabel("确认输入？", "Insert text?")).font(.caption).foregroundStyle(.secondary)
                }
                Text(verbatim: text).font(.subheadline).lineLimit(3).minimumScaleFactor(0.85)
                    .multilineTextAlignment(.leading).privacySensitive()
                    .accessibilityAddTraits(.updatesFrequently)
            }
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            if session.input.pending != nil {
                button("checkmark", mobileActionLabel("确认", "Confirm")) { session.confirm() }
                button("xmark", mobileActionLabel("取消", "Cancel")) { session.cancelPrompt() }
            } else if task.running {
                button("stop.fill", mobileActionLabel("停下", "Stop")) { task.stop() }
            } else {
                if !session.visible { button("mic", mobileActionLabel("说话", "Speak"), action: listen) }
                button("xmark", mobileActionLabel("关闭", "Close")) { session.stop(); task.dismiss() }
            }
        }
        .buttonStyle(.plain)
        .padding(.leading, 6).padding(3)
        .remoteSurface(RoundedRectangle(cornerRadius: 25, style: .continuous))
        .frame(maxWidth: 470)
        .padding(.horizontal, 10)
    }

    @ViewBuilder private var symbol: some View {
        if task.running && session.heard.isEmpty {
            ProgressView()
        } else if listening && !reduced {
            TimelineView(.animation(minimumInterval: 1 / 24)) { time in
                let t = time.date.timeIntervalSinceReferenceDate * 6
                HStack(spacing: 2) {
                    ForEach(0..<5) { i in
                        Capsule().frame(width: 3, height: 5 + (session.heard.isEmpty ? 5 : 14) * abs(sin(t + Double(i) * 0.85)))
                    }
                }
            }
            .foregroundStyle(Color.accentColor)
            .accessibilityHidden(true)
        } else {
            Image(systemName: session.phase == .failed ? "exclamationmark.circle" : task.answered ? "text.bubble" : "mic")
                .foregroundStyle(listening ? Color.accentColor : Color.primary)
        }
    }

    private func button(_ icon: String, _ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) { Image(systemName: icon).frame(width: 44, height: 44).contentShape(Rectangle()) }
            .accessibilityLabel(title)
    }
}
