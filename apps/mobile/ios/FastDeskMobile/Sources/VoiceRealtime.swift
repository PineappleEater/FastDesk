import Foundation

// The model receives only microphone audio. Treat all output as untrusted:
// accept one name from our allowlist for the most recent completed utterance.
struct VoiceRealtimeTurn {
    private var speaking: String?
    private var waiting: String?
    private var deadline: TimeInterval = 0

    static let configuration: [String: Any] = [
        "type": "session.update",
        "session": [
            "type": "realtime", "output_modalities": ["text"],
            "audio": ["input": [
                "format": ["type": "audio/pcm", "rate": 24000],
                "turn_detection": [
                    "type": "server_vad", "create_response": false, "interrupt_response": false,
                    "silence_duration_ms": 320, "prefix_padding_ms": 300
                ] as [String: Any]
            ] as [String: Any]],
            "instructions": """
                You classify spoken remote controls. Classify the speaker's last deliberate instruction in
                Chinese or English. Output exactly one of: up, down, slower, faster, pause, resume,
                zoomIn, zoomOut, zoomHere, resetZoom, finish, none.
                up/down mean continuous scrolling. zoomHere means ask the user to point.
                pause stops motion, finish exits voice control. Ignore ambient conversation.
                For ambiguity, negation, unsafe or unsupported commands output none.
                """
        ] as [String: Any]
    ]

    mutating func began(id: String) {
        waiting = nil
        speaking = id
    }

    mutating func commit(id: String, now: TimeInterval) -> [String: Any]? {
        guard id == speaking else { return nil }
        speaking = nil
        waiting = id
        deadline = now + 3
        return [
            "type": "response.create",
            "response": [
                "conversation": "none", "metadata": ["turn": id],
                "input": [["type": "item_reference", "id": id]],
                "max_output_tokens": 32
            ] as [String: Any]
        ]
    }

    mutating func result(_ response: [String: Any], now: TimeInterval) -> VoiceCommand? {
        guard let id = waiting, (response["metadata"] as? [String: String])?["turn"] == id else { return nil }
        waiting = nil
        guard now <= deadline, response["status"] as? String == "completed",
              let output = response["output"] as? [[String: Any]], output.count == 1,
              output[0]["type"] as? String == "message",
              let content = output[0]["content"] as? [[String: Any]], content.count == 1,
              content[0]["type"] as? String == "output_text",
              let text = content[0]["text"] as? String,
              let command = VoiceCommand(rawValue: text.trimmingCharacters(in: .whitespacesAndNewlines))
        else { return nil }
        switch command {
        case .up, .down, .slower, .faster, .pause, .resume, .zoomIn, .zoomOut, .zoomHere, .resetZoom, .finish: return command
        default: return nil
        }
    }
}

@MainActor
final class VoiceRealtime {
    private let session = URLSession(configuration: .ephemeral)
    private var socket: URLSessionWebSocketTask?
    private var sendTask: Task<Void, Never>?
    private var turn = VoiceRealtimeTurn()
    private var reader: Task<Void, Never>?
    private var watchdog: Task<Void, Never>?

    enum Event { case ready, speaking, command(VoiceCommand), error }

    static func validSecret(_ key: String) -> Bool {
        key.hasPrefix("ek_") && key.count > 12 && key.count < 2048 && !key.contains(where: { $0.isWhitespace })
    }

    func open(secret: String, audio: AsyncStream<Data>, notify: @escaping (Event) -> Void) {
        guard Self.validSecret(secret),
              let url = URL(string: "wss://api.openai.com/v1/realtime?model=gpt-realtime-2.1")
        else { notify(.error); return }
        var request = URLRequest(url: url, timeoutInterval: 12)
        request.setValue("Bearer " + secret, forHTTPHeaderField: "Authorization")
        let ws = session.webSocketTask(with: request)
        ws.maximumMessageSize = 256 * 1024
        socket = ws
        ws.resume()
        watchdog = Task {
            try? await Task.sleep(nanoseconds: 12_000_000_000)
            if !Task.isCancelled { notify(.error) }
        }
        reader = Task { [weak self] in
            do {
                while !Task.isCancelled {
                    let message = try await ws.receive()
                    guard let self, self.socket === ws, !Task.isCancelled else { return }
                    let data: Data
                    switch message {
                    case .data(let d): data = d
                    case .string(let s): data = Data(s.utf8)
                    @unknown default: continue
                    }
                    guard let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any] else { continue }
                    let id = obj["item_id"] as? String
                    switch obj["type"] as? String {
                    case "session.created":
                        try await Self.send(VoiceRealtimeTurn.configuration, to: ws)
                    case "session.updated" where sendTask == nil:
                        watchdog?.cancel()
                        notify(.ready)
                        guard !Task.isCancelled else { return }
                        sendTask = Task {
                            do {
                                for await chunk in audio {
                                    guard !Task.isCancelled else { return }
                                    try await Self.send(["type": "input_audio_buffer.append",
                                                         "audio": chunk.base64EncodedString()], to: ws)
                                }
                            } catch { if !Task.isCancelled { notify(.error) } }
                        }
                    case "input_audio_buffer.speech_started":
                        if let id {
                            turn.began(id: id)
                            notify(.speaking)
                        }
                    case "input_audio_buffer.committed":
                        if let id, let event = turn.commit(id: id, now: ProcessInfo.processInfo.systemUptime) {
                            try await Self.send(event, to: ws)
                        }
                    case "response.done":
                        if let response = obj["response"] as? [String: Any],
                           let command = turn.result(response, now: ProcessInfo.processInfo.systemUptime) {
                            notify(.command(command))
                        }
                    case "error": notify(.error); return
                    default: break
                    }
                }
            } catch { if !Task.isCancelled { notify(.error) } }
        }
    }

    private static func send(_ object: [String: Any], to socket: URLSessionWebSocketTask) async throws {
        let data = try JSONSerialization.data(withJSONObject: object)
        try await socket.send(.string(String(decoding: data, as: UTF8.self)))
    }

    func discardPending() { turn = VoiceRealtimeTurn() }

    func close() {
        reader?.cancel()
        sendTask?.cancel()
        watchdog?.cancel()
        socket?.cancel(with: .normalClosure, reason: nil)
        socket = nil
        session.invalidateAndCancel()
    }
}
