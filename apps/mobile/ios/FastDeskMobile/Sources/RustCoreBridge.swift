import Foundation

enum RustBridgeError: LocalizedError {
    case message(String)
    case decodeFailed(String)

    var errorDescription: String? {
        switch self {
        case .message(let m): return m
        case .decodeFailed(let m): return "数据解析失败: \(m)"
        }
    }
}

private struct GenericOkResp: Codable {
    var ok: Bool
    var error: String?
}

private struct DeriveResp: Codable {
    var ok: Bool
    var namespace_id: String?
    var meta_key_hex: String?
    var auth_key_hex: String?
    var error: String?
}

private struct ParseQrResp: Codable {
    var ok: Bool
    var v: Int?
    var passphrase: String?
    var rendezvous_url: String?
    var relay_url: String?
    var invite_code: String?
    var peer_endpoint_id: String?
    var peer_name: String?
    var peer_os: String?
    var peer_direct_addrs: [String]?
    var peer_media_port: UInt16?
    var peer_sidecar_port: UInt16?
    var error: String?
}

private struct ParseRelayResp: Codable {
    var ok: Bool
    var v: Int?
    var relay_url: String?
    var rendezvous_url: String?
    var access_token: String?
    var region_label: String?
    var error: String?
}

private struct BuildQrResp: Codable {
    var ok: Bool
    var uri: String?
    var error: String?
}

private struct PeersResp: Codable {
    var ok: Bool
    var peers: [PeerDevice]?
    var error: String?
}

private struct ConnectResp: Codable {
    var ok: Bool
    var session_id: UInt64?
    var peer_endpoint_id: String?
    var link_mode: String?
    var rtt_ms: UInt32?
    var local_sidecar_port: UInt16?
    var local_media_http_port: UInt16?
    var local_media_https_port: UInt16?
    var local_rtsp_port: UInt16?
    var local_video_udp_port: UInt16?
    var local_control_udp_port: UInt16?
    var local_audio_udp_port: UInt16?
    var error: String?
}

enum RustCoreBridge {
    private static func consumeString(_ ptr: UnsafeMutablePointer<CChar>?) -> String {
        guard let ptr else { return "" }
        defer { fastdesk_mobile_free_string(ptr) }
        return String(cString: ptr)
    }

    private static func withOptionalCString<R>(_ value: String?, _ body: (UnsafePointer<CChar>?) -> R) -> R {
        if let value {
            return value.withCString { body($0) }
        }
        return body(nil)
    }

    private static func decodeJSON<T: Decodable>(_ raw: String, as type: T.Type) throws -> T {
        guard let data = raw.data(using: .utf8) else {
            throw RustBridgeError.decodeFailed("invalid utf-8")
        }
        return try JSONDecoder().decode(T.self, from: data)
    }

    static func agentIdentity(secret: String) throws -> (secret: String, publicID: String) {
        struct Response: Decodable {
            let secret: String
            let public_id: String
        }

        let raw = secret.withCString { consumeString(fastdesk_mobile_agent_identity($0)) }
        let response = try decodeMobileResponse(raw, as: Response.self)
        guard MobileAgentIdentityStore.isIdentityHex(response.secret),
              MobileAgentIdentityStore.isIdentityHex(response.public_id),
              secret.isEmpty || response.secret.caseInsensitiveCompare(secret) == .orderedSame else {
            throw RustBridgeError.message(mobileActionLabel("助手身份格式有误", "Invalid assistant identity"))
        }
        return (response.secret, response.public_id)
    }

    static func agentGeneration() -> String? {
        let generation = consumeString(fastdesk_mobile_agent_generation()).trimmingCharacters(in: .whitespacesAndNewlines)
        return generation.isEmpty ? nil : generation
    }

    static func mobileAction<Payload: Encodable, Result: Decodable & Sendable>(
        baseURL: String,
        trustToken: String,
        operation: String,
        payload: Payload,
        as type: Result.Type
    ) async throws -> Result {
        let request = String(decoding: try JSONEncoder().encode(payload), as: UTF8.self)
        return try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { base in
                trustToken.withCString { token in
                    operation.withCString { action in
                        request.withCString { body in
                            consumeString(fastdesk_mobile_action(base, token, action, body))
                        }
                    }
                }
            }
            return try decodeMobileResponse(raw, as: type)
        }.value
    }

    static func precisionUpdate(_ handle: UnsafeMutableRawPointer, event: MobilePrecisionEvent) -> MobilePrecisionResult? {
        guard let data = try? JSONEncoder().encode(event) else { return nil }
        let raw = String(decoding: data, as: UTF8.self).withCString {
            consumeString(fastdesk_mobile_precision_process(handle, $0))
        }
        return try? decodeMobileResponse(raw, as: MobilePrecisionResult.self)
    }

    private static func decodeMobileResponse<Result: Decodable>(_ raw: String, as type: Result.Type) throws -> Result {
        if let problem = try? decodeJSON(raw, as: MobileActionFailure.self), let error = problem.error {
            throw RustBridgeError.message(error)
        }
        return try decodeJSON(raw, as: type)
    }

    static func generatePassphrase() -> String {
        consumeString(fastdesk_mobile_generate_passphrase())
    }

    static func deriveNamespaceId(passphrase: String, kdfVersion: Int) throws -> String {
        let raw = passphrase.withCString { cPass in
            consumeString(fastdesk_mobile_derive_workspace_json_with_kdf(cPass, Int32(clamping: kdfVersion)))
        }
        let resp = try decodeJSON(raw, as: DeriveResp.self)
        guard resp.ok, let ns = resp.namespace_id else {
            throw RustBridgeError.message(resp.error ?? "derive failed")
        }
        return ns
    }

    static func deriveNamespaceIdAsync(passphrase: String, kdfVersion: Int) async throws -> String {
        try await Task.detached(priority: .userInitiated) {
            try deriveNamespaceId(passphrase: passphrase, kdfVersion: kdfVersion)
        }.value
    }

    static func parseQrURI(_ uri: String) throws -> QrPayloadModel {
        let raw = uri.withCString { cUri in
            consumeString(fastdesk_mobile_parse_qr_uri(cUri))
        }
        let resp = try decodeJSON(raw, as: ParseQrResp.self)
        guard resp.ok, let pass = resp.passphrase else {
            throw RustBridgeError.message(resp.error ?? "二维码解析失败")
        }
        return QrPayloadModel(
            v: resp.v ?? 1,
            passphrase: pass,
            rendezvous_url: resp.rendezvous_url ?? "",
            relay_url: resp.relay_url ?? "",
            invite_code: resp.invite_code ?? "",
            peer_endpoint_id: resp.peer_endpoint_id,
            peer_name: resp.peer_name,
            peer_os: resp.peer_os,
            peer_direct_addrs: resp.peer_direct_addrs,
            peer_media_port: resp.peer_media_port,
            peer_sidecar_port: resp.peer_sidecar_port
        )
    }

    static func parseRelayURI(_ uri: String) throws -> RelayConfigModel {
        let raw = uri.withCString { cUri in
            consumeString(fastdesk_mobile_parse_relay_uri(cUri))
        }
        let resp = try decodeJSON(raw, as: ParseRelayResp.self)
        guard resp.ok, let relay = resp.relay_url else {
            throw RustBridgeError.message(resp.error ?? "中继配置链接解析失败")
        }
        return RelayConfigModel(
            v: resp.v ?? 1,
            relay_url: relay,
            rendezvous_url: resp.rendezvous_url ?? "",
            access_token: resp.access_token ?? "",
            region_label: resp.region_label ?? ""
        )
    }

    static func buildQrURI(_ payload: QrPayloadModel) throws -> String {
        let encoded = try JSONEncoder().encode(payload)
        guard let jsonStr = String(data: encoded, encoding: .utf8) else {
            throw RustBridgeError.decodeFailed("encode qr json")
        }
        let raw = jsonStr.withCString { cJson in
            consumeString(fastdesk_mobile_build_qr_uri(cJson))
        }
        let resp = try decodeJSON(raw, as: BuildQrResp.self)
        guard resp.ok, let uri = resp.uri else {
            throw RustBridgeError.message(resp.error ?? "生成二维码失败")
        }
        return uri
    }

    static func fetchPeers(config: WorkspaceConfig, selfDeviceId: String) async throws -> [PeerDevice] {
        try await Task.detached(priority: .userInitiated) {
            let raw = config.rendezvousURL.withCString { cRv in
                config.inviteCode.withCString { cInv in
                    config.passphrase.withCString { cPass in
                        selfDeviceId.withCString { cSelf in
                            consumeString(fastdesk_mobile_rendezvous_peers_with_kdf(cRv, cInv, cPass, cSelf, Int32(clamping: config.kdfVersion)))
                        }
                    }
                }
            }
            let resp = try decodeJSON(raw, as: PeersResp.self)
            guard resp.ok else {
                throw RustBridgeError.message(resp.error ?? "获取设备列表失败")
            }
            return resp.peers ?? []
        }.value
    }

    static func connectPeer(
        passphrase: String,
        kdfVersion: Int,
        peer: PeerDevice,
        inviteCode: String = "",
        workspaceRelayURL: String = ""
    ) async throws -> TunnelConnectionInfo {
        let peerData = try JSONEncoder().encode(peer)
        var obj = (try JSONSerialization.jsonObject(with: peerData) as? [String: Any]) ?? [:]
        let trimmedInvite = inviteCode.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedInvite.isEmpty {
            obj["invite_code"] = trimmedInvite
        }
        let trimmedRelay = workspaceRelayURL.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedRelay.isEmpty {
            obj["workspace_relay_url"] = trimmedRelay
        }
        let envelopeData = try JSONSerialization.data(withJSONObject: obj)
        guard let peerJson = String(data: envelopeData, encoding: .utf8) else {
            throw RustBridgeError.decodeFailed("encode peer")
        }
        return try await Task.detached(priority: .userInitiated) {
            let raw = passphrase.withCString { cPass in
                peerJson.withCString { cPeer in
                    consumeString(fastdesk_mobile_connect_peer_with_kdf(cPass, cPeer, Int32(clamping: kdfVersion)))
                }
            }
            let resp = try decodeJSON(raw, as: ConnectResp.self)
            guard resp.ok,
                  let sid = resp.session_id,
                  let ep = resp.peer_endpoint_id,
                  let lm = resp.link_mode,
                  let sidecar = resp.local_sidecar_port,
                  let httpPort = resp.local_media_http_port,
                  let httpsPort = resp.local_media_https_port,
                  let rtspPort = resp.local_rtsp_port,
                  let vPort = resp.local_video_udp_port,
                  let cPort = resp.local_control_udp_port,
                  let aPort = resp.local_audio_udp_port
            else {
                throw RustBridgeError.message(resp.error ?? "隧道握手失败")
            }
            return TunnelConnectionInfo(
                session_id: sid,
                peer_endpoint_id: ep,
                link_mode: lm,
                rtt_ms: resp.rtt_ms ?? 0,
                local_sidecar_port: sidecar,
                local_media_http_port: httpPort,
                local_media_https_port: httpsPort,
                local_rtsp_port: rtspPort,
                local_video_udp_port: vPort,
                local_control_udp_port: cPort,
                local_audio_udp_port: aPort
            )
        }.value
    }

    static func fetchHealth(baseURL: String, trustToken: String) async throws -> SidecarHealthModel {
        try await Task.detached(priority: .utility) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    consumeString(fastdesk_mobile_sidecar_health(cBase, cTok))
                }
            }
            let res = try decodeJSON(raw, as: SidecarHealthModel.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "读取远端状态失败")
            }
            return res
        }.value
    }

    static func disconnectPeer(sessionId: UInt64) {
        Task.detached(priority: .utility) {
            _ = fastdesk_mobile_disconnect_peer(sessionId)
        }
    }

    static func fetchPreview(baseURL: String, trustToken: String, refresh: Bool, maxWidth: UInt32 = 640) async throws -> PreviewPayload {
        try await Task.detached(priority: .utility) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    consumeString(fastdesk_mobile_sidecar_preview(cBase, cTok, refresh, maxWidth))
                }
            }
            let res = try decodeJSON(raw, as: PreviewPayload.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "获取预览图失败")
            }
            return res
        }.value
    }

    static func getClipboard(baseURL: String, trustToken: String, sinceSha: String) async throws -> ClipboardFetchResponse {
        try await Task.detached(priority: .utility) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    sinceSha.withCString { cSha in
                        consumeString(fastdesk_mobile_sidecar_get_clipboard(cBase, cTok, cSha))
                    }
                }
            }
            let res = try decodeJSON(raw, as: ClipboardFetchResponse.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "读取远端剪贴板失败")
            }
            return res
        }.value
    }

    static func pushClipboardText(baseURL: String, trustToken: String, text: String, coreGeneration: UInt64? = nil) async throws {
        guard !text.isEmpty, !text.utf8.contains(0) else {
            throw RustBridgeError.message("请提供有效的纯文本")
        }
        try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    text.withCString { cTxt in
                        if let generation = coreGeneration {
                            return consumeString(fastdesk_mobile_stream_push_clipboard_text(generation, cBase, cTok, cTxt))
                        }
                        return consumeString(fastdesk_mobile_sidecar_push_clipboard_text(cBase, cTok, cTxt))
                    }
                }
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "推送文本剪贴板失败")
            }
        }.value
    }

    static func pushClipboardPNG(baseURL: String, trustToken: String, data: Data) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = data.withUnsafeBytes { rawBuf in
                baseURL.withCString { cBase in
                    trustToken.withCString { cTok in
                        let ptr = rawBuf.bindMemory(to: UInt8.self).baseAddress
                        return consumeString(
                            fastdesk_mobile_sidecar_push_clipboard_png(cBase, cTok, ptr, data.count)
                        )
                    }
                }
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "推送图片剪贴板失败")
            }
        }.value
    }

    static func listFiles(baseURL: String, trustToken: String, path: String) async throws -> RemoteDirListing {
        try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    path.withCString { cPath in
                        consumeString(fastdesk_mobile_sidecar_list_files(cBase, cTok, cPath))
                    }
                }
            }
            let res = try decodeJSON(raw, as: RemoteDirListing.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "列远端目录失败")
            }
            return res
        }.value
    }

    static func uploadFile(baseURL: String, trustToken: String, remoteDir: String, filename: String, data: Data) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = data.withUnsafeBytes { rawBuf in
                baseURL.withCString { cBase in
                    trustToken.withCString { cTok in
                        remoteDir.withCString { cDir in
                            filename.withCString { cName in
                                let ptr = rawBuf.bindMemory(to: UInt8.self).baseAddress
                                return consumeString(
                                    fastdesk_mobile_sidecar_upload_file(cBase, cTok, cDir, cName, ptr, data.count)
                                )
                            }
                        }
                    }
                }
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "上传文件失败")
            }
        }.value
    }

    static func downloadFile(baseURL: String, trustToken: String, remotePath: String) async throws -> Data {
        try await Task.detached(priority: .userInitiated) {
            let buf = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    remotePath.withCString { cPath in
                        fastdesk_mobile_sidecar_download_file(cBase, cTok, cPath)
                    }
                }
            }
            defer { fastdesk_mobile_free_bytes(buf) }
            if let errPtr = buf.error {
                throw RustBridgeError.message(String(cString: errPtr))
            }
            guard let ptr = buf.ptr, buf.len > 0 else {
                return Data()
            }
            return Data(bytes: ptr, count: buf.len)
        }.value
    }

    static func setPrivacy(baseURL: String, trustToken: String, enabled: Bool) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    consumeString(fastdesk_mobile_sidecar_set_privacy(cBase, cTok, enabled))
                }
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "隐私屏设置失败")
            }
        }.value
    }

    static func sendSystemAction(baseURL: String, trustToken: String, action: String, enabled: Bool?) async throws {
        let tri: Int32 = enabled.map { $0 ? 1 : 0 } ?? -1
        try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    action.withCString { cAct in
                        consumeString(fastdesk_mobile_sidecar_system_action(cBase, cTok, cAct, tri))
                    }
                }
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "系统指令失败")
            }
        }.value
    }

    static func getDisplayScale(baseURL: String, trustToken: String) async throws -> DisplayScaleInfo {
        try await Task.detached(priority: .utility) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    consumeString(fastdesk_mobile_sidecar_get_display_scale(cBase, cTok))
                }
            }
            let res = try decodeJSON(raw, as: DisplayScaleInfo.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "读取远端缩放失败")
            }
            return res
        }.value
    }

    static func setDisplayScale(baseURL: String, trustToken: String, percent: UInt32) async throws -> DisplayScaleInfo {
        try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    consumeString(fastdesk_mobile_sidecar_set_display_scale(cBase, cTok, percent))
                }
            }
            let res = try decodeJSON(raw, as: DisplayScaleInfo.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "设置远端缩放失败")
            }
            return res
        }.value
    }

    static func shortcutEvents(name: String) -> [DecodedInputEvent] {
        var buffer = Array(repeating: FdInputEvent(), count: 12)
        let count = name.withCString { cName in
            buffer.withUnsafeMutableBufferPointer { ptr in
                fastdesk_mobile_shortcut_events(cName, ptr.baseAddress, ptr.count)
            }
        }
        return buffer.prefix(count).compactMap(decodeCEvent)
    }

    static func decodeCEvent(_ ev: FdInputEvent) -> DecodedInputEvent? {
        switch ev.kind {
        case UInt8(FD_INPUT_MOUSE_MOVE_REL):
            return .mouseMoveRel(dx: ev.a, dy: ev.b)
        case UInt8(FD_INPUT_MOUSE_MOVE_ABS):
            return .mouseMoveAbs(x: ev.a, y: ev.b, refW: ev.c, refH: ev.d)
        case UInt8(FD_INPUT_MOUSE_BUTTON):
            return .mouseButton(pressed: ev.u8_a == 0x07, button: ev.u8_b)
        case UInt8(FD_INPUT_HIGH_RES_SCROLL):
            return .highResScroll(deltaV: ev.a, deltaH: ev.b)
        case UInt8(FD_INPUT_KEYBOARD):
            return .keyboard(vk: ev.a, down: ev.u8_a != 0, modifiers: ev.u8_b)
        case UInt8(FD_INPUT_VIEWPORT_CHANGED):
            return .viewportChanged(zoom: ev.f_a, panX: ev.f_b, panY: ev.f_c)
        default:
            return nil
        }
    }

    static func encodeCEvent(_ ev: DecodedInputEvent) -> FdInputEvent? {
        switch ev {
        case .mouseMoveRel(let dx, let dy):
            return FdInputEvent(kind: UInt8(FD_INPUT_MOUSE_MOVE_REL), a: dx, b: dy, c: 0, d: 0, u8_a: 0, u8_b: 0, f_a: 0, f_b: 0, f_c: 0)
        case .mouseMoveAbs(let x, let y, let refW, let refH):
            return FdInputEvent(kind: UInt8(FD_INPUT_MOUSE_MOVE_ABS), a: x, b: y, c: refW, d: refH, u8_a: 0, u8_b: 0, f_a: 0, f_b: 0, f_c: 0)
        case .mouseButton(let pressed, let button):
            return FdInputEvent(kind: UInt8(FD_INPUT_MOUSE_BUTTON), a: 0, b: 0, c: 0, d: 0, u8_a: pressed ? 0x07 : 0x08, u8_b: button, f_a: 0, f_b: 0, f_c: 0)
        case .highResScroll(let dv, let dh):
            return FdInputEvent(kind: UInt8(FD_INPUT_HIGH_RES_SCROLL), a: dv, b: dh, c: 0, d: 0, u8_a: 0, u8_b: 0, f_a: 0, f_b: 0, f_c: 0)
        case .keyboard(let vk, let down, let mods):
            return FdInputEvent(kind: UInt8(FD_INPUT_KEYBOARD), a: vk, b: 0, c: 0, d: 0, u8_a: down ? 1 : 0, u8_b: mods, f_a: 0, f_b: 0, f_c: 0)
        case .viewportChanged:
            return nil
        }
    }

    private static let inputQueue = DispatchQueue(label: "com.fastdesk.mobile.input", qos: .userInteractive)

    static var identityStorageDir: String? {
        guard let url = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first else {
            return nil
        }
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url.path
    }

    static func setVideoFrameCallback(_ cb: FdVideoFrameCallback?, userData: UnsafeMutableRawPointer?) {
        fastdesk_mobile_stream_set_video_callback(cb, userData)
    }

    @discardableResult
    static func startStream(_ request: StreamStartRequestModel) throws -> UInt64 {
        let data = try JSONEncoder().encode(request)
        guard let jsonStr = String(data: data, encoding: .utf8) else {
            throw RustBridgeError.decodeFailed("encode StreamStartRequestModel")
        }
        let raw = jsonStr.withCString { cJson in
            consumeString(fastdesk_mobile_stream_start(cJson))
        }
        struct StartResp: Codable {
            var ok: Bool
            var session_gen: UInt64?
            var error: String?
        }
        let resp = try decodeJSON(raw, as: StartResp.self)
        guard resp.ok else {
            throw RustBridgeError.message(resp.error ?? "启动串流失败")
        }
        return resp.session_gen ?? 0
    }

    static func stopStream() {
        fastdesk_mobile_stream_stop()
    }

    static func requestIdrFrame() {
        fastdesk_mobile_stream_request_idr()
    }

    static func streamStatus() -> StreamStatusModel? {
        let raw = consumeString(fastdesk_mobile_stream_status())
        return try? decodeJSON(raw, as: StreamStatusModel.self)
    }

    static func sendStreamInput(_ events: [DecodedInputEvent]) {
        let encoded = events.compactMap(encodeCEvent)
        guard !encoded.isEmpty else { return }
        inputQueue.async {
            encoded.withUnsafeBufferPointer { buf in
                _ = fastdesk_mobile_stream_send_input(buf.baseAddress, buf.count)
            }
        }
    }

    // MARK: - v0.3.0 Native FastDesk Core (fastdesk-core/1) Streaming & Controls

    static func coreAudioGeneration() -> UInt64 {
        fastdesk_mobile_core_audio_generation()
    }

    static func pollCoreAudio(generation: UInt64, into buffer: UnsafeMutableBufferPointer<UInt8>) -> Int {
        fastdesk_mobile_core_audio_poll(generation, 0, buffer.baseAddress, buffer.count)
    }

    @discardableResult
    static func coreStartStream(_ request: CoreStreamStartRequestModel) throws -> UInt64 {
        let data = try JSONEncoder().encode(request)
        guard let jsonStr = String(data: data, encoding: .utf8) else {
            throw RustBridgeError.decodeFailed("encode CoreStreamStartRequestModel")
        }
        let raw = jsonStr.withCString { cJson in
            consumeString(fastdesk_mobile_core_start_stream(cJson))
        }
        struct StartResp: Codable {
            var ok: Bool
            var session_gen: UInt64?
            var error: String?
        }
        let resp = try decodeJSON(raw, as: StartResp.self)
        guard resp.ok else {
            throw RustBridgeError.message(resp.error ?? "启动 FastDesk Core 串流失败")
        }
        return resp.session_gen ?? 0
    }

    static func coreConnect(_ request: CoreStreamStartRequestModel) async throws -> CoreConnectResult {
        let data = try JSONEncoder().encode(request)
        guard let jsonStr = String(data: data, encoding: .utf8) else {
            throw RustBridgeError.decodeFailed("encode CoreStreamStartRequestModel")
        }
        return try await Task.detached(priority: .userInitiated) {
            let raw = jsonStr.withCString { cJson in
                consumeString(fastdesk_mobile_core_connect(cJson))
            }
            return try decodeJSON(raw, as: CoreConnectResult.self)
        }.value
    }

    static func coreSetDisplay(
        generation: UInt64? = nil,
        displayMode: String,
        targetDisplayId: String? = nil,
        width: UInt32 = 0,
        height: UInt32 = 0,
        fps: UInt32 = 0,
        dpiPercent: Int32 = 0
    ) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = displayMode.withCString { cMode in
                withOptionalCString(targetDisplayId) { cTarget in
                    if let generation {
                        return consumeString(fastdesk_mobile_core_set_display_for_generation(
                            generation, cMode, cTarget, width, height, fps, dpiPercent
                        ))
                    }
                    return consumeString(
                        fastdesk_mobile_core_set_display(
                            cMode,
                            cTarget,
                            width,
                            height,
                            fps,
                            dpiPercent
                        )
                    )
                }
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "切换显示模式失败")
            }
        }.value
    }

    static func coreSetDisplayEnabled(displayId: String, enabled: Bool) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = displayId.withCString { cId in
                consumeString(fastdesk_mobile_core_set_display_enabled(cId, enabled))
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "切换显示器开关失败")
            }
        }.value
    }

    static func coreSetPrivacy(enabled: Bool) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = consumeString(fastdesk_mobile_core_set_privacy(enabled))
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "切换 Core 防窥屏失败")
            }
        }.value
    }

    static func coreSetBitrate(bitrateKbps: UInt32) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = consumeString(fastdesk_mobile_core_set_bitrate(bitrateKbps))
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "调整码率失败")
            }
        }.value
    }

    static func coreForceIdr() async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = consumeString(fastdesk_mobile_core_force_idr())
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "请求关键帧失败")
            }
        }.value
    }

    static func coreGetDisplays() -> CoreDisplaysSnapshotModel? {
        let raw = consumeString(fastdesk_mobile_core_get_displays())
        return try? decodeJSON(raw, as: CoreDisplaysSnapshotModel.self)
    }

    static func coreUnlockDesktop(password: String) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = password.withCString { cPw in
                consumeString(fastdesk_mobile_core_unlock_desktop(cPw))
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "Core 远端解锁失败")
            }
        }.value
    }

    // MARK: - v0.3.0 LAN mDNS Discovery & Wake-on-LAN

    static func discoverLanPeers(
        passphrase: String,
        kdfVersion: Int,
        selfDeviceId: String,
        timeoutMs: UInt64 = 1500
    ) async throws -> [PeerDevice] {
        try await Task.detached(priority: .userInitiated) {
            let raw = passphrase.withCString { cPass in
                selfDeviceId.withCString { cSelf in
                    consumeString(fastdesk_mobile_discover_lan_peers_with_kdf(cPass, cSelf, timeoutMs, Int32(clamping: kdfVersion)))
                }
            }
            let resp = try decodeJSON(raw, as: PeersResp.self)
            guard resp.ok else {
                throw RustBridgeError.message(resp.error ?? "局域网扫描失败")
            }
            return resp.peers ?? []
        }.value
    }

    @discardableResult
    static func sendWol(macAddr: String, broadcastAddr: String? = nil) async throws -> Int {
        try await Task.detached(priority: .userInitiated) {
            let raw = macAddr.withCString { cMac in
                withOptionalCString(broadcastAddr) { cBcast in
                    consumeString(fastdesk_mobile_send_wol(cMac, cBcast))
                }
            }
            struct WolResp: Codable {
                var ok: Bool
                var bytes_sent: Int?
                var error: String?
            }
            let resp = try decodeJSON(raw, as: WolResp.self)
            guard resp.ok else {
                throw RustBridgeError.message(resp.error ?? "发送 WOL 魔术包失败")
            }
            return resp.bytes_sent ?? 0
        }.value
    }

    // MARK: - v0.3.0 Shared Persistent Terminal

    static func terminalListSessions(baseURL: String, trustToken: String) async throws -> TerminalListResponse {
        try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    consumeString(fastdesk_mobile_terminal_list_sessions(cBase, cTok))
                }
            }
            let res = try decodeJSON(raw, as: TerminalListResponse.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "获取终端会话列表失败")
            }
            return res
        }.value
    }

    static func terminalCreateSession(
        baseURL: String,
        trustToken: String,
        shell: String? = nil,
        title: String? = nil,
        cols: UInt16 = 80,
        rows: UInt16 = 24
    ) async throws -> TerminalSessionInfo {
        try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    withOptionalCString(shell) { cShell in
                        withOptionalCString(title) { cTitle in
                            consumeString(
                                fastdesk_mobile_terminal_create_session(
                                    cBase,
                                    cTok,
                                    cShell,
                                    cTitle,
                                    cols,
                                    rows
                                )
                            )
                        }
                    }
                }
            }
            struct CreateResp: Codable {
                var ok: Bool
                var id: String?
                var session: TerminalSessionInfo?
                var error: String?
            }
            let res = try decodeJSON(raw, as: CreateResp.self)
            guard res.ok, let session = res.session else {
                throw RustBridgeError.message(res.error ?? "创建终端会话失败")
            }
            return session
        }.value
    }

    static func terminalSendInput(
        baseURL: String,
        trustToken: String,
        sessionId: String,
        data: String
    ) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    sessionId.withCString { cSid in
                        data.withCString { cData in
                            consumeString(fastdesk_mobile_terminal_send_input(cBase, cTok, cSid, cData))
                        }
                    }
                }
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "发送终端输入失败")
            }
        }.value
    }

    static func terminalResize(
        baseURL: String,
        trustToken: String,
        sessionId: String,
        cols: UInt16,
        rows: UInt16
    ) async throws {
        try await Task.detached(priority: .utility) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    sessionId.withCString { cSid in
                        consumeString(fastdesk_mobile_terminal_resize(cBase, cTok, cSid, cols, rows))
                    }
                }
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "调整终端尺寸失败")
            }
        }.value
    }

    static func terminalPollOutput(
        baseURL: String,
        trustToken: String,
        sessionId: String,
        offset: UInt64
    ) async throws -> TerminalOutputPage {
        try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    sessionId.withCString { cSid in
                        consumeString(fastdesk_mobile_terminal_poll_output(cBase, cTok, cSid, offset))
                    }
                }
            }
            let res = try decodeJSON(raw, as: TerminalOutputPage.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "拉取终端输出失败")
            }
            return res
        }.value
    }

    static func terminalDeleteSession(
        baseURL: String,
        trustToken: String,
        sessionId: String
    ) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    sessionId.withCString { cSid in
                        consumeString(fastdesk_mobile_terminal_delete_session(cBase, cTok, cSid))
                    }
                }
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "终止终端会话失败")
            }
        }.value
    }

    // MARK: - v0.3.0 Sidecar Unicode IME Input, Win11 Unlock & Remote WOL

    static func sidecarInputText(baseURL: String, trustToken: String, text: String) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    text.withCString { cText in
                        consumeString(fastdesk_mobile_sidecar_input_text(cBase, cTok, cText))
                    }
                }
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "发送中文/Unicode 文本失败")
            }
        }.value
    }

    @discardableResult
    static func sidecarUnlockDesktop(
        baseURL: String,
        trustToken: String,
        password: String
    ) async throws -> UnlockDesktopResult {
        try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    password.withCString { cPw in
                        consumeString(fastdesk_mobile_sidecar_unlock_desktop(cBase, cTok, cPw))
                    }
                }
            }
            let res = try decodeJSON(raw, as: UnlockDesktopResult.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? res.message ?? "远端桌面解锁失败")
            }
            return res
        }.value
    }

    static func sidecarWol(baseURL: String, trustToken: String, macAddrs: [String]) async throws {
        let encoded = try JSONEncoder().encode(macAddrs)
        guard let jsonStr = String(data: encoded, encoding: .utf8) else {
            throw RustBridgeError.decodeFailed("encode mac_addrs")
        }
        try await Task.detached(priority: .userInitiated) {
            let raw = baseURL.withCString { cBase in
                trustToken.withCString { cTok in
                    jsonStr.withCString { cMacs in
                        consumeString(fastdesk_mobile_sidecar_wol(cBase, cTok, cMacs))
                    }
                }
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? "局域网代理唤醒失败")
            }
        }.value
    }
}

final class TouchTranslatorWrapper {
    private var handle: OpaquePointer?

    init(mode: TouchControlMode, viewSize: CGSize, streamSize: CGSize) {
        self.handle = fastdesk_mobile_touch_create(
            UInt8(mode.rawValue),
            Float(max(viewSize.width, 1)),
            Float(max(viewSize.height, 1)),
            UInt16(max(streamSize.width, 1)),
            UInt16(max(streamSize.height, 1))
        )
    }

    deinit {
        if let handle {
            fastdesk_mobile_touch_destroy(handle)
        }
    }

    @discardableResult
    func setMode(_ mode: TouchControlMode) -> [DecodedInputEvent] {
        guard let handle else { return [] }
        var out = Array(repeating: FdInputEvent(), count: 4)
        let count = out.withUnsafeMutableBufferPointer { outBuf in
            fastdesk_mobile_touch_set_mode_releasing(handle, UInt8(mode.rawValue), outBuf.baseAddress, outBuf.count)
        }
        return out.prefix(count).compactMap(RustCoreBridge.decodeCEvent)
    }

    func setViewport(viewSize: CGSize, streamSize: CGSize) {
        guard let handle else { return }
        fastdesk_mobile_touch_set_viewport(
            handle,
            Float(max(viewSize.width, 1)),
            Float(max(viewSize.height, 1)),
            UInt16(max(streamSize.width, 1)),
            UInt16(max(streamSize.height, 1))
        )
    }

    func process(points: [FdTouchPoint], nowMs: UInt64) -> [DecodedInputEvent] {
        guard let handle else { return [] }
        var out = Array(repeating: FdInputEvent(), count: 32)
        let count = points.withUnsafeBufferPointer { ptBuf in
            out.withUnsafeMutableBufferPointer { outBuf in
                fastdesk_mobile_touch_process(
                    handle,
                    ptBuf.baseAddress,
                    ptBuf.count,
                    nowMs,
                    outBuf.baseAddress,
                    outBuf.count
                )
            }
        }
        return out.prefix(count).compactMap(RustCoreBridge.decodeCEvent)
    }

    func tickLongPress(nowMs: UInt64) -> [DecodedInputEvent] {
        guard let handle else { return [] }
        var out = Array(repeating: FdInputEvent(), count: 8)
        let count = out.withUnsafeMutableBufferPointer { outBuf in
            fastdesk_mobile_touch_tick_long_press(handle, nowMs, outBuf.baseAddress, outBuf.count)
        }
        return out.prefix(count).compactMap(RustCoreBridge.decodeCEvent)
    }

    func setDragLock(_ enabled: Bool) -> [DecodedInputEvent] {
        guard let handle else { return [] }
        var out = Array(repeating: FdInputEvent(), count: 4)
        let count = out.withUnsafeMutableBufferPointer { outBuf in
            fastdesk_mobile_touch_set_drag_lock(handle, enabled, outBuf.baseAddress, outBuf.count)
        }
        return out.prefix(count).compactMap(RustCoreBridge.decodeCEvent)
    }

    func resetZoom() -> DecodedInputEvent? {
        guard let handle else { return nil }
        return RustCoreBridge.decodeCEvent(fastdesk_mobile_touch_reset_zoom(handle))
    }
}
