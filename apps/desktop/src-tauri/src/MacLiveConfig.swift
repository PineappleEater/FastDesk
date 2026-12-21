import Foundation

// This configuration points to an existing private env file. Never import the
// shell environment, send a long-lived key across IPC, or include it in errors.
enum MacLiveConfig {
    enum Failure: Error { case missingKey, denied, quota, network, microphone, timeout }

    private struct Source: Decodable {
        let file: String
        let variable: String
    }

    private static func privateData(_ url: URL) throws -> Data {
        let attr = try FileManager.default.attributesOfItem(atPath: url.path)
        guard attr[.type] as? FileAttributeType == .typeRegular,
              (attr[.ownerAccountID] as? NSNumber)?.uint32Value == getuid(),
              let mode = (attr[.posixPermissions] as? NSNumber)?.intValue,
              mode & 0o077 == 0, (attr[.size] as? NSNumber)?.intValue ?? Int.max < 1_048_576
        else { throw Failure.missingKey }
        return try Data(contentsOf: url)
    }

    static func literal(_ text: String, variable: String) -> String? {
        guard variable.range(of: #"^[A-Za-z_][A-Za-z0-9_]*$"#, options: .regularExpression) != nil else { return nil }
        for raw in text.split(whereSeparator: \.isNewline) {
            var line = raw.trimmingCharacters(in: .whitespaces)
            if line.hasPrefix("export ") { line = String(line.dropFirst(7)).trimmingCharacters(in: .whitespaces) }
            guard let eq = line.firstIndex(of: "="),
                  line[..<eq].trimmingCharacters(in: .whitespaces) == variable else { continue }
            var value = line[line.index(after: eq)...].trimmingCharacters(in: .whitespaces)
            if let quote = value.first, quote == "\"" || quote == "'", value.last == quote, value.count > 1 {
                value = String(value.dropFirst().dropLast())
            }
            if value.range(of: #"^sk-[A-Za-z0-9_-]{20,1024}$"#, options: .regularExpression) != nil { return value }
        }
        return nil
    }

    private static let config = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent(".config/fastdesk/voice-source.json")

    static var configured: Bool {
        FileManager.default.fileExists(atPath: config.path)
            || ProcessInfo.processInfo.environment["OPENAI_API_KEY"] != nil
    }

    private static func key() throws -> String {
        if FileManager.default.fileExists(atPath: config.path) {
            guard let data = try? privateData(config),
                  let source = try? JSONDecoder().decode(Source.self, from: data),
                  source.file.hasPrefix("/"),
                  let bytes = try? privateData(URL(fileURLWithPath: source.file)),
                  let key = literal(String(decoding: bytes, as: UTF8.self), variable: source.variable)
            else { throw Failure.missingKey }
            return key
        }
        guard let key = ProcessInfo.processInfo.environment["OPENAI_API_KEY"], key.hasPrefix("sk-")
        else { throw Failure.missingKey }
        return key
    }

    final class NoRedirect: NSObject, URLSessionTaskDelegate {
        func urlSession(_ session: URLSession, task: URLSessionTask,
                        willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
                        completionHandler: @escaping (URLRequest?) -> Void) {
            completionHandler(nil)
        }
    }

    static func transport() -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.urlCache = nil
        config.httpCookieStorage = nil
        config.urlCredentialStorage = nil
        return URLSession(configuration: config, delegate: NoRedirect(), delegateQueue: nil)
    }

    static let model = "gpt-realtime-2.1"

    static func connect(_ network: URLSession) async throws -> URLSessionWebSocketTask {
        var request = URLRequest(url: URL(string: "https://api.openai.com/v1/realtime/client_secrets")!,
                                 timeoutInterval: 12)
        request.httpMethod = "POST"
        request.setValue("Bearer " + (try key()), forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: [
            "expires_after": ["anchor": "created_at", "seconds": 60] as [String: Any],
            "session": ["type": "realtime", "model": model]
        ])
        let (data, response) = try await network.data(for: request)
        try Task.checkCancellation()
        switch (response as? HTTPURLResponse)?.statusCode ?? 0 {
        case 200...299: break
        case 401, 403: throw Failure.denied
        case 429: throw Failure.quota
        default: throw Failure.network
        }
        struct Secret: Decodable { let value: String }
        let secret = try JSONDecoder().decode(Secret.self, from: data)
        guard await VoiceRealtime.validSecret(secret.value) else { throw Failure.denied }
        var socket = URLRequest(url: URL(string: "wss://api.openai.com/v1/realtime?model=\(model)")!,
                                timeoutInterval: 15)
        socket.setValue("Bearer " + secret.value, forHTTPHeaderField: "Authorization")
        let task = network.webSocketTask(with: socket)
        task.maximumMessageSize = 1_048_576
        task.resume()
        return task
    }
}
