import SwiftUI

@MainActor
final class MobileAgentSession: ObservableObject {
    @Published private(set) var isAvailable = false
    @Published private(set) var response: MobileAgentResponse?
    @Published private(set) var busy = false
    @Published private(set) var lastPrompt: String?
    @Published private(set) var error: String?
    @Published private(set) var history: [Exchange] = []

    struct Exchange: Identifiable {
        let id = UUID()
        let prompt: String
        let reply: String
    }

    private struct Connection: Sendable {
        let baseURL: String
        let trustToken: String
        let generation: String

        func send(_ command: MobileActionCommand) async throws -> MobileAgentResponse {
            var bound = command
            bound.generation = generation
            return try await RustCoreBridge.mobileAction(
                baseURL: baseURL, trustToken: trustToken, operation: "agent",
                payload: bound, as: MobileAgentResponse.self
            )
        }
    }

    private var connection: Connection?
    private var pollTask: Task<Void, Never>?
    private var pauseTask: Task<Void, Never>?
    private var commandRevision = 0
    private var lastReplySequence: UInt64?
    private var startPending = false
    private var pausePending = false

    var controlsDesktop: Bool {
        startPending || pausePending || response?.state == .running
    }

    func attach(generation: String?, baseURL: String, trustToken: String) {
        guard connection == nil, let generation, !generation.isEmpty else { return }
        connection = Connection(baseURL: baseURL, trustToken: trustToken, generation: generation)
        isAvailable = true
    }

    func ask(_ text: String, quote: String?, anchor: CGPoint?) {
        guard isAvailable, !busy, !controlsDesktop, response?.state != .confirm, response?.state != .thinking else { return }
        if let lastPrompt, let response {
            history.append(Exchange(prompt: lastPrompt, reply: response.message))
        }
        lastPrompt = text
        response = nil
        request(MobileActionCommand(action: "ask", x: anchor?.x, y: anchor?.y, text: text, quote: quote))
    }

    func perform(_ action: String) {
        guard isAvailable, let response, !busy else { return }
        switch (action, response.state) {
        case ("start", .ready), ("start", .paused), ("allow", .confirm):
            startPending = true
        case ("manual", .confirm), ("cancel", .confirm):
            break
        default:
            return
        }
        request(MobileActionCommand(action: action, id: response.id))
    }

    func pauseForTouch() {
        guard controlsDesktop else { return }
        beginPause()
    }

    func end() {
        let priorConnection = connection
        let id = response?.id
        reset()
        if let priorConnection, let id {
            Task {
                let paused = try? await priorConnection.send(MobileActionCommand(action: "pause", id: id))
                _ = try? await priorConnection.send(MobileActionCommand(action: "cancel", id: paused?.id ?? id))
            }
        }
    }

    private func reset() {
        connection = nil
        isAvailable = false
        commandRevision &+= 1
        pollTask?.cancel()
        pollTask = nil
        pauseTask?.cancel()
        pauseTask = nil
        startPending = false
        pausePending = false
        lastReplySequence = nil
        busy = false
        response = nil
        error = nil
        lastPrompt = nil
        history = []
    }

    private func expireIfConnectionChanged(_ failure: Error) -> Bool {
        guard failure.localizedDescription == "连接已切换，请重新开启助手" else { return false }
        reset()
        error = failure.localizedDescription
        return true
    }

    private func accept(_ next: MobileAgentResponse) -> Bool {
        guard let sequence = next.seq, !next.id.isEmpty,
              lastReplySequence.map({ sequence > $0 }) ?? true else { return false }
        lastReplySequence = sequence
        response = next
        return true
    }

    private func beginPause() {
        guard !pausePending, let connection, let id = response?.id else { return }
        commandRevision &+= 1
        let revision = commandRevision
        pollTask?.cancel()
        pollTask = nil
        startPending = false
        pausePending = true
        busy = true

        // A touch bypasses the in-flight start/allow response. The host renews the
        // action ID on pause, so neither a late request nor its reply can resume it.
        pauseTask = Task(priority: .userInitiated) {
            let command = MobileActionCommand(action: "pause", id: id)
            while !Task.isCancelled, revision == commandRevision {
                do {
                    let next = try await connection.send(command)
                    guard !Task.isCancelled, revision == commandRevision else { return }
                    if (next.state == .paused || next.state == .done), accept(next) {
                        pausePending = false
                        busy = false
                        error = nil
                        pauseTask = nil
                        return
                    }
                } catch {
                    guard !Task.isCancelled, revision == commandRevision else { return }
                    if expireIfConnectionChanged(error) { return }
                    self.error = error.localizedDescription
                }
                try? await Task.sleep(nanoseconds: 300_000_000)
            }
        }
    }

    private func request(_ command: MobileActionCommand) {
        guard let connection else { return }
        commandRevision &+= 1
        let revision = commandRevision
        pollTask?.cancel()
        pollTask = nil
        busy = true
        error = nil
        Task {
            guard revision == commandRevision else { return }
            let mightStart = command.action == "start" || command.action == "allow"
            do {
                let next = try await connection.send(command)
                guard revision == commandRevision else {
                    if command.action == "ask" {
                        _ = try? await connection.send(MobileActionCommand(action: "cancel", id: next.id))
                    }
                    return
                }
                guard accept(next) else {
                    if mightStart {
                        beginPause()
                    } else {
                        busy = false
                        error = mobileActionLabel("助手响应已过期", "The assistant response expired")
                    }
                    return
                }
                startPending = false
                busy = false
                if next.state == .running || next.state == .thinking { beginPolling() }
            } catch {
                guard revision == commandRevision else { return }
                if expireIfConnectionChanged(error) { return }
                self.error = error.localizedDescription
                if mightStart {
                    // The host can receive the operation even when its reply is lost.
                    beginPause()
                } else {
                    busy = false
                }
            }
        }
    }

    private func beginPolling() {
        guard let connection, response?.id != nil else { return }
        let revision = commandRevision
        pollTask?.cancel()
        pollTask = Task {
            while !Task.isCancelled {
                do {
                    try await Task.sleep(nanoseconds: 300_000_000)
                    guard !Task.isCancelled, revision == commandRevision, let id = response?.id else { return }
                    let next = try await connection.send(MobileActionCommand(action: "poll", id: id))
                    guard !Task.isCancelled, revision == commandRevision else { return }
                    guard accept(next) else { continue }
                    if next.state != .running && next.state != .thinking { return }
                } catch {
                    guard !Task.isCancelled, revision == commandRevision else { return }
                    if expireIfConnectionChanged(error) { return }
                    self.error = error.localizedDescription
                    try? await Task.sleep(nanoseconds: 700_000_000)
                }
            }
        }
    }
}


struct MobileAgentPanel: View {
    @ObservedObject var session: MobileAgentSession
    @Binding var prompt: String
    let quote: String?
    let anchor: CGPoint?
    var ask: () -> Void
    var start: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(session.history) { exchange in
                        Text(exchange.prompt)
                            .font(.callout.weight(.semibold))
                            .frame(maxWidth: .infinity, alignment: .trailing)
                        Text(exchange.reply)
                            .textSelection(.enabled)
                    }
                    if let quote, !quote.isEmpty {
                        Text(quote)
                            .font(.system(.footnote, design: .monospaced))
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(10)
                            .background(.blue.opacity(0.14), in: RoundedRectangle(cornerRadius: 10))
                    }
                    if anchor != nil {
                        Label(mobileActionLabel("已标记画面位置", "Location attached"), systemImage: "location.circle")
                            .font(.footnote)
                            .foregroundStyle(.cyan)
                    }
                    if let lastPrompt = session.lastPrompt {
                        Text(lastPrompt)
                            .font(.callout.weight(.semibold))
                            .frame(maxWidth: .infinity, alignment: .trailing)
                    }
                    if let message = session.response?.message, !message.isEmpty {
                        Text(message)
                            .font(.body)
                            .textSelection(.enabled)
                    }
                    if let error = session.error {
                        Text(error).font(.footnote).foregroundStyle(.orange)
                    }
                    if session.busy || session.response?.state == .thinking { ProgressView() }
                    if let state = session.response?.state, state == .ready || state == .paused {
                        Button(action: start) {
                            Label(
                                state == .paused ? mobileActionLabel("继续执行", "Resume") : mobileActionLabel("回到画面并执行", "Return to screen and run"),
                                systemImage: "play.fill"
                            )
                        }
                        .buttonStyle(.borderedProminent)
                        .disabled(session.busy)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack(alignment: .bottom) {
                TextField(mobileActionLabel("告诉 AI 要做什么", "Ask AI to do something"), text: $prompt, axis: .vertical)
                    .textFieldStyle(.roundedBorder)
                    .lineLimit(1...3)
                Button(action: ask) {
                    Image(systemName: "arrow.up.circle.fill").font(.title2)
                }
                .accessibilityLabel(mobileActionLabel("发送", "Send"))
                .disabled(session.busy || session.controlsDesktop || session.response?.state == .confirm
                          || session.response?.state == .thinking || prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(12)
        .background(Color(uiColor: .secondarySystemBackground), in: RoundedRectangle(cornerRadius: 16))
    }
}

struct MobileAgentConfirmationCard: View {
    let message: String
    let busy: Bool
    let perform: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label(mobileActionLabel("需要你确认", "Confirmation required"), systemImage: "hand.raised.fill")
                .font(.headline)
                .foregroundStyle(.orange)
            ScrollView {
                Text(message)
                    .font(.callout)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxHeight: 110)
            HStack {
                Button(mobileActionLabel("允许执行", "Allow"), role: .destructive) { perform("allow") }
                    .buttonStyle(.borderedProminent)
                    .tint(.red)
                Button(mobileActionLabel("我自己改", "Take over")) { perform("manual") }
                    .buttonStyle(.bordered)
                Button(mobileActionLabel("取消", "Cancel"), role: .cancel) { perform("cancel") }
                    .buttonStyle(.bordered)
            }
            .font(.callout)
            .disabled(busy)
        }
        .padding(16)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))
        .accessibilityElement(children: .contain)
    }
}
