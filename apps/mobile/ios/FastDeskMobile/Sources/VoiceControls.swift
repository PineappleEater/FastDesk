import SwiftUI

struct VoiceOptionsSheet: View {
    let start: (VoiceStart) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var locale = mobileActionLabel("zh-CN", "en-US")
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
                    Button {
                        start(VoiceStart(locale: locale, dictation: true))
                    } label: {
                        Label(mobileActionLabel("听写文字", "Dictate text"), systemImage: "text.cursor")
                    }
                } header: {
                    Text(mobileActionLabel("本机识别", "On device"))
                } footer: {
                    Text(mobileActionLabel("录音时暂停远端声音。听写需手动确认，不会自动按回车。",
                                           "Remote audio pauses while listening. Review dictation before inserting. No Return key is sent."))
                }
                Section {
                    Text(locale == "zh-CN"
                         ? "往下翻、慢一点、停、继续、上一页、放大这里、恢复大小、查找、打开键盘、找昨天的周报、退出语音"
                         : "Scroll down, slower, stop, continue, previous page, zoom here, reset zoom, find, show keyboard, search downloads for report, stop listening")
                        .font(.subheadline)
                } header: {
                    Text(mobileActionLabel("试试这些说法", "Try saying"))
                } footer: {
                    Text(mobileActionLabel("说「放大这里」后点选位置。平时触摸桌面会退出语音，交给你操作。",
                                           "Say “Zoom here”, then tap a point. Other desktop touches end voice control."))
                }
                Section {
                    DisclosureGroup(isExpanded: $expanded) {
                        Text(mobileActionLabel("此模式将麦克风原声发送到 OpenAI，可能产生费用。不发送屏幕画面。仅支持滚动、翻页、缩放和停止。临时凭据仅供本次连接，请勿输入长期密钥。",
                                               "This mode sends microphone audio to OpenAI and may incur charges. No screen images are sent. Scroll, page, zoom and stop only. Use a temporary client secret for this connection. Never enter a permanent API key."))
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
                    Button(mobileActionLabel("取消", "Cancel")) { dismiss() }
                }
            }
        }
    }
}

struct VoiceBar: View {
    @ObservedObject var session: VoiceSession

    private var draftText: some View {
        Text(verbatim: session.draft)
            .frame(maxWidth: .infinity, alignment: .leading)
            .font(.body)
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .privacySensitive()
    }

    var body: some View {
        VStack(spacing: 0) {
            if session.phase == .review || (session.phase == .dictating && !session.draft.isEmpty) {
                ViewThatFits(in: .vertical) {
                    draftText.fixedSize(horizontal: false, vertical: true)
                    ScrollView { draftText }
                }
                .frame(maxHeight: 96)
            }
            HStack(spacing: 0) {
                Image(systemName: session.cloud ? "cloud" : session.phase == .failed ? "exclamationmark.circle" : "waveform")
                    .frame(width: 32)
                    .accessibilityLabel(session.cloud ? "OpenAI" : mobileActionLabel("本机", "On device"))
                if session.phase == .dictating {
                    Button(mobileActionLabel("结束听写", "Review text")) { session.review() }
                        .disabled(session.draft.isEmpty).frame(minHeight: 44)
                } else if session.phase == .review {
                    Button(mobileActionLabel("输入到远端", "Insert on host")) { session.confirm() }
                        .fontWeight(.semibold).frame(minHeight: 44)
                } else {
                    Text(session.message).font(.subheadline)
                        .lineLimit(3).multilineTextAlignment(.leading)
                        .frame(minHeight: 44)
                    if session.phase == .listening {
                        Button { session.pointNext() } label: {
                            Image(systemName: "scope")
                                .foregroundStyle(session.pointing ? Color.accentColor : .primary)
                                .frame(width: 44, height: 44).contentShape(Rectangle())
                        }
                        .accessibilityLabel(mobileActionLabel("指一个位置", "Mark a point"))
                    }
                }
                Button { session.stop() } label: {
                    Image(systemName: "xmark").font(.body.weight(.medium))
                        .frame(width: 44, height: 44).contentShape(Rectangle())
                }
                .accessibilityLabel(mobileActionLabel("退出语音", "Stop voice control"))
            }
            .padding(.leading, 6)
        }
        .buttonStyle(.plain)
        .padding(4)
        .remoteSurface(RoundedRectangle(cornerRadius: 26, style: .continuous))
        .frame(maxWidth: 470)
        .padding(.horizontal, 10)
        .padding(.bottom, 8)
    }
}
