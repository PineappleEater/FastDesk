import AppIntents
import SwiftUI

/// Say a task, and Codex on the user's Mac does it on their other computers.
struct TaskView: View {
    let config: WorkspaceConfig
    let peers: [PeerDevice]
    @StateObject private var session = TaskSession()
    @AppStorage("voice.locale") private var locale = mobileActionLabel("zh-CN", "en-US")
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                ScrollViewReader { scroll in
                    ScrollView {
                        VStack(alignment: .leading, spacing: 18) {
                            if session.lines.isEmpty { hint }
                            ForEach(session.lines) { line in
                                Text(verbatim: line.text)
                                    .font(line.mine ? .body : .title3)
                                    .foregroundStyle(line.mine ? .secondary : .primary)
                                    .textSelection(.enabled)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .id(line.id)
                            }
                        }
                        .padding(20)
                    }
                    .onChange(of: session.lines) { lines in
                        withAnimation { scroll.scrollTo(lines.last?.id, anchor: .bottom) }
                    }
                }
                footer
            }
            .navigationTitle(session.macName.isEmpty ? mobileActionLabel("说一件事", "Say a task") : session.macName)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(mobileActionLabel("关闭", "Close")) { dismiss() }
                }
            }
        }
        .onAppear { start() }
        .onDisappear { session.close() }
        .onChange(of: scenePhase) { phase in
            if phase == .background { session.close() }
            if phase == .active, session.phase != .listening { start() }
        }
    }

    private func start() {
        session.open(config: config, peers: peers, locale: locale)
        #if DEBUG
        // The simulator cannot recognize speech on the device.
        if let text = ProcessInfo.processInfo.environment["FD_TASK_SAY"] {
            Task { try? await Task.sleep(nanoseconds: 6_000_000_000); session.say(text) }
        }
        #endif
    }

    @ViewBuilder private var hint: some View {
        if case .failed(let reason) = session.phase {
            VStack(alignment: .leading, spacing: 14) {
                Text(verbatim: reason).font(.title3)
                Button(mobileActionLabel("重试", "Try again")) { start() }.mobileButton()
            }
        } else {
            Text(mobileActionLabel("直接说要做的事，例如「把电脑上最新的报告找出来，告诉我讲了什么」。说「停」随时停下。",
                                   "Say what you need, for example “Find the latest report on my PC and tell me what it says”. Say “Stop” at any time."))
                .font(.title3).foregroundStyle(.secondary)
        }
    }

    private var status: String {
        if !session.heard.isEmpty { return session.heard }
        if !session.step.isEmpty { return session.step }
        switch session.phase {
        case .connecting: return mobileActionLabel("正在连接 Mac", "Connecting to your Mac")
        case .listening: return mobileActionLabel("在听", "Listening")
        case .failed: return ""
        }
    }

    private var footer: some View {
        HStack(spacing: 14) {
            if session.running || session.phase == .connecting { ProgressView() }
            else if session.phase == .listening { Image(systemName: "mic.fill").foregroundStyle(Color.accentColor) }
            Text(verbatim: status).font(.body).lineLimit(3)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityAddTraits(.updatesFrequently)
            if session.running || session.speaking {
                Button { session.stop() } label: {
                    Image(systemName: "stop.fill").font(.title2).frame(width: 60, height: 60)
                }
                .buttonStyle(.plain)
                .remoteSurface(Circle(), interactive: true)
                .accessibilityLabel(mobileActionLabel("停下", "Stop"))
            }
        }
        .frame(minHeight: 64)
        .padding(.horizontal, 20).padding(.vertical, 10)
        .background(.bar)
    }
}

/// Opens the page from Siri, the Action button or Shortcuts without touching the screen.
struct TalkIntent: AppIntent {
    static var title: LocalizedStringResource = "Talk to FastDesk"
    static var openAppWhenRun = true
    static let asked = Notification.Name("fastdesk.talk")
    /// Set when the app was not running yet and nobody could receive the notification.
    @MainActor static var pending = false

    @MainActor func perform() async throws -> some IntentResult {
        Self.pending = true
        NotificationCenter.default.post(name: Self.asked, object: nil)
        return .result()
    }
}

struct TalkShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: TalkIntent(), phrases: [
            "Talk to \(.applicationName)", "Start \(.applicationName)",
            "打开\(.applicationName)说话", "让\(.applicationName)做事"
        ], shortTitle: "Say a task", systemImageName: "mic")
    }
}
