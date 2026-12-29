import CoreVideo
import Foundation

enum RustBridgeError: LocalizedError {
    case message(String)
    case decodeFailed(String)

    var errorDescription: String? {
        switch self {
        case .message(let m): return m
        case .decodeFailed(let m): return mobileActionLabel("数据解析失败: \(m)", "Unexpected answer: \(m)")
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
    var device_group_id: String?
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

    static func generatePassphrase() -> String {
        consumeString(fastdesk_mobile_generate_passphrase())
    }

    static func newDeviceIdentity() -> String {
        consumeString(fastdesk_mobile_generate_device_identity())
    }

    static func configureDeviceIdentity(_ identity: String) -> Bool {
        identity.withCString { fastdesk_mobile_set_device_identity($0) }
    }

    static func deviceGroupAction(_ request: String) async -> String {
        await Task.detached(priority: .userInitiated) {
            request.withCString { consumeString(fastdesk_mobile_device_group_action($0)) }
        }.value
    }

    static func deriveNamespaceId(passphrase: String) throws -> String {
        let raw = passphrase.withCString { cPass in
            consumeString(fastdesk_mobile_derive_workspace_json(cPass))
        }
        let resp = try decodeJSON(raw, as: DeriveResp.self)
        guard resp.ok, let ns = resp.namespace_id else {
            throw RustBridgeError.message(resp.error ?? "derive failed")
        }
        return ns
    }

    static func deriveNamespaceIdAsync(passphrase: String) async throws -> String {
        try await Task.detached(priority: .userInitiated) {
            try deriveNamespaceId(passphrase: passphrase)
        }.value
    }

    static func parseQrURI(_ uri: String) throws -> QrPayloadModel {
        let raw = uri.withCString { cUri in
            consumeString(fastdesk_mobile_parse_qr_uri(cUri))
        }
        let resp = try decodeJSON(raw, as: ParseQrResp.self)
        guard resp.ok, let pass = resp.passphrase else {
            throw RustBridgeError.message(resp.error ?? mobileActionLabel("二维码解析失败", "Could not read the code"))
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
            peer_sidecar_port: resp.peer_sidecar_port,
            device_group_id: resp.device_group_id
        )
    }

    static func parseRelayURI(_ uri: String) throws -> RelayConfigModel {
        let raw = uri.withCString { cUri in
            consumeString(fastdesk_mobile_parse_relay_uri(cUri))
        }
        let resp = try decodeJSON(raw, as: ParseRelayResp.self)
        guard resp.ok, let relay = resp.relay_url else {
            throw RustBridgeError.message(resp.error ?? mobileActionLabel("中继配置链接解析失败", "Could not read the relay link"))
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
            throw RustBridgeError.message(resp.error ?? mobileActionLabel("生成二维码失败", "Could not create the code"))
        }
        return uri
    }

    static func fetchPeers(config: WorkspaceConfig, selfDeviceId: String) async throws -> [PeerDevice] {
        try await Task.detached(priority: .userInitiated) {
            let raw = config.rendezvousURL.withCString { cRv in
                config.inviteCode.withCString { cInv in
                    config.passphrase.withCString { cPass in
                        selfDeviceId.withCString { cSelf in
                            consumeString(fastdesk_mobile_rendezvous_peers(cRv, cInv, cPass, cSelf))
                        }
                    }
                }
            }
            let resp = try decodeJSON(raw, as: PeersResp.self)
            guard resp.ok else {
                throw RustBridgeError.message(resp.error ?? mobileActionLabel("获取设备列表失败", "Could not load the devices"))
            }
            return resp.peers ?? []
        }.value
    }

    static func connectPeer(
        passphrase: String,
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
                    consumeString(fastdesk_mobile_connect_peer(cPass, cPeer))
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
                throw RustBridgeError.message(resp.error ?? mobileActionLabel("没有连上", "Could not connect"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("没有读到电脑的状态", "Could not read the computer’s status"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("获取预览图失败", "Could not load the preview"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("没有读到电脑的剪贴板", "Could not read the computer’s clipboard"))
            }
            return res
        }.value
    }

    /// Types text on the computer. Nil when it arrived.
    static func inputTextError(_ base: UnsafePointer<CChar>, _ token: UnsafePointer<CChar>,
                               _ text: UnsafePointer<CChar>) -> String? {
        let raw = consumeString(fastdesk_mobile_sidecar_input_text(base, token, text))
        guard let reply = try? decodeJSON(raw, as: GenericOkResp.self) else { return nil }
        return reply.ok ? nil : reply.error ?? ""
    }

    /// What was copied on the computer since the last call, once.
    static func takeCopied(generation: UInt64) async -> ClipboardPayloadItem? {
        await Task.detached(priority: .utility) {
            try? decodeJSON(consumeString(fastdesk_mobile_stream_take_clipboard(generation)),
                            as: ClipboardFetchResponse.self).payload
        }.value
    }

    static func pushClipboardText(baseURL: String, trustToken: String, text: String, coreGeneration: UInt64? = nil) async throws {
        guard !text.isEmpty, !text.utf8.contains(0) else {
            throw RustBridgeError.message(mobileActionLabel("请提供有效的纯文本", "Enter plain text"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("文字没有发送", "Could not send the text"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("图片没有发送", "Could not send the image"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("文件夹打不开", "Could not open the folder"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("上传文件失败", "Could not upload the file"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("防窥设置失败", "Could not change the privacy screen"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("系统指令失败", "The system command failed"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("没有读到文字大小", "Could not read the text size"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("文字大小没有切换", "Could not change the text size"))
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
            throw RustBridgeError.message(resp.error ?? mobileActionLabel("画面没有启动", "Could not start the picture"))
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
            throw RustBridgeError.message(resp.error ?? mobileActionLabel("画面没有启动", "Could not start the picture"))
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
                    consumeString(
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("切换显示模式失败", "Could not change the display mode"))
            }
        }.value
    }

    static func resizeVirtualDisplay(generation: UInt64, size: DesktopSize) async -> Bool {
        await Task.detached(priority: .userInitiated) {
            let raw = consumeString(fastdesk_mobile_resize_virtual_display(
                generation, UInt32(size.width), UInt32(size.height)))
            return (try? decodeJSON(raw, as: GenericOkResp.self))?.ok == true
        }.value
    }

    static func switchDisplay(generation: UInt64, id: String) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = id.withCString { consumeString(fastdesk_mobile_core_switch_display(generation, $0)) }
            let result = try decodeJSON(raw, as: GenericOkResp.self)
            guard result.ok else {
                throw RustBridgeError.message(result.error ?? "Display switch was not confirmed")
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("切换显示器开关失败", "Could not change the display"))
            }
        }.value
    }

    static func coreSetPrivacy(enabled: Bool) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = consumeString(fastdesk_mobile_core_set_privacy(enabled))
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? mobileActionLabel("防窥没有切换", "Could not change privacy"))
            }
        }.value
    }

    static func coreSetBitrate(bitrateKbps: UInt32) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = consumeString(fastdesk_mobile_core_set_bitrate(bitrateKbps))
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? mobileActionLabel("调整码率失败", "Could not change the bit rate"))
            }
        }.value
    }

    /// The stream status tells how the switch went.
    static func coreSetLine(_ line: StreamLine) -> Bool {
        fastdesk_mobile_core_set_line(line.rawValue)
    }

    static func coreForceIdr() async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = consumeString(fastdesk_mobile_core_force_idr())
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? mobileActionLabel("画面没有刷新", "Could not refresh the picture"))
            }
        }.value
    }

    static func coreGetDisplays() -> CoreDisplaysSnapshotModel? {
        let raw = consumeString(fastdesk_mobile_core_get_displays())
        return try? decodeJSON(raw, as: CoreDisplaysSnapshotModel.self)
    }

    /// Where the computer says the mouse and the text caret are, as fractions of the desktop.
    struct RemotePointer: Equatable {
        let mouse: CGPoint
        let caret: CGPoint?
    }

    static func watchPointer(_ enabled: Bool) { _ = fastdesk_mobile_core_watch_pointer(enabled) }

    static func coreSetMicrophone(enabled: Bool) async throws -> (active: Bool, deviceName: String, message: String) {
        try await Task.detached(priority: .userInitiated) {
            let raw = consumeString(fastdesk_mobile_core_set_microphone(enabled))
            let res = try decodeJSON(raw, as: CoreMicResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? mobileActionLabel("无法切换远程麦克风", "Could not toggle remote microphone"))
            }
            return (res.active ?? false, res.device_name ?? "", res.message ?? "")
        }.value
    }

    @discardableResult
    static func coreSendMicPcm(_ samples: UnsafePointer<Int16>, count: Int, sampleRate: UInt32) -> Bool {
        fastdesk_mobile_core_send_mic_pcm(samples, count, sampleRate)
    }

    static func remotePointer() -> RemotePointer? {
        var at: [Float] = [0, 0, -1, -1]
        guard fastdesk_mobile_core_pointer(&at) else { return nil }
        return RemotePointer(mouse: CGPoint(x: CGFloat(at[0]), y: CGFloat(at[1])),
                             caret: at[2] < 0 ? nil : CGPoint(x: CGFloat(at[2]), y: CGFloat(at[3])))
    }

    /// The mouse of the computer, as a fraction of the desktop.
    static func remoteCursor() -> CGPoint {
        var at = [0.5, 0.5]
        _ = fastdesk_mobile_cursor(&at)
        return CGPoint(x: at[0], y: at[1])
    }

    static func coreUnlockDesktop(password: String) async throws {
        try await Task.detached(priority: .userInitiated) {
            let raw = password.withCString { cPw in
                consumeString(fastdesk_mobile_core_unlock_desktop(cPw))
            }
            let res = try decodeJSON(raw, as: GenericOkResp.self)
            if !res.ok {
                throw RustBridgeError.message(res.error ?? mobileActionLabel("没有解锁", "Could not unlock"))
            }
        }.value
    }

    // MARK: - v0.3.0 LAN mDNS Discovery & Wake-on-LAN

    static func discoverLanPeers(
        passphrase: String,
        selfDeviceId: String,
        timeoutMs: UInt64 = 1500
    ) async throws -> [PeerDevice] {
        try await Task.detached(priority: .userInitiated) {
            let raw = passphrase.withCString { cPass in
                selfDeviceId.withCString { cSelf in
                    consumeString(fastdesk_mobile_discover_lan_peers(cPass, cSelf, timeoutMs))
                }
            }
            let resp = try decodeJSON(raw, as: PeersResp.self)
            guard resp.ok else {
                throw RustBridgeError.message(resp.error ?? mobileActionLabel("局域网扫描失败", "Could not search the local network"))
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
                throw RustBridgeError.message(resp.error ?? mobileActionLabel("唤醒请求没有发出", "Could not send the wake request"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("获取终端会话列表失败", "Could not load the terminals"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("创建终端会话失败", "Could not open a terminal"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("发送终端输入失败", "Could not send the input"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("调整终端尺寸失败", "Could not resize the terminal"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("没有读到终端输出", "Could not read the output"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("终止终端会话失败", "Could not end the terminal"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("发送中文/Unicode 文本失败", "Could not send the text"))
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
                throw RustBridgeError.message(res.error ?? res.message ?? mobileActionLabel("没有解锁", "Could not unlock"))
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
                throw RustBridgeError.message(res.error ?? mobileActionLabel("局域网代理唤醒失败", "Could not wake the computer"))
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
        var out = Array(repeating: FdInputEvent(), count: 8)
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

    func configureGesture(hold: TimeInterval, slop: CGFloat, edge: CGFloat, wheel: CGFloat,
                          displayScale: CGFloat, inputSize: CGSize) {
        guard let handle else { return }
        fastdesk_mobile_touch_set_input_size(handle, Float(inputSize.width), Float(inputSize.height))
        fastdesk_mobile_touch_configure_ios(handle, UInt64(hold * 1000), Float(slop), Float(edge), Float(wheel),
                                           Float(displayScale), Float(inputSize.height))
    }

    func setPointerSpeed(_ speed: Double) {
        guard let handle else { return }
        fastdesk_mobile_touch_set_pointer_speed(handle, Float(speed))
    }

    /// Swipes with three fingers do what the trackpad of that computer does.
    func setRemoteMac(_ mac: Bool) {
        guard let handle else { return }
        fastdesk_mobile_touch_set_remote_mac(handle, mac)
    }

    /// Call before a finger begins on a mouse key or on the scroll strip.
    func land(_ id: UInt32, on place: PadPlace) {
        guard let handle else { return }
        fastdesk_mobile_touch_land(handle, id, place.rawValue)
    }

    /// Which parts of the pad are in use, whether left-button drag lock is engaged (bit 3),
    /// and how many fingers move the pointer, the page or the picture.
    var state: (light: PadLight, dragging: Bool, fingers: Int) {
        guard let handle else { return ([], false, 0) }
        let code = fastdesk_mobile_touch_state(handle)
        return (PadLight(rawValue: UInt8(code & 7)), (code & 8) != 0, Int(code >> 8))
    }

    var needsReleaseTick: Bool {
        guard let handle else { return false }
        return fastdesk_mobile_touch_pending_release(handle)
    }

    func tickLongPress(nowMs: UInt64) -> [DecodedInputEvent] {
        guard let handle else { return [] }
        var out = Array(repeating: FdInputEvent(), count: 8)
        let count = out.withUnsafeMutableBufferPointer { outBuf in
            fastdesk_mobile_touch_tick_long_press(handle, nowMs, outBuf.baseAddress, outBuf.count)
        }
        return out.prefix(count).compactMap(RustCoreBridge.decodeCEvent)
    }

    /// Call before the only finger lifts. Sends its tap to a small target right beside it.
    func aimTap(at point: CGPoint, picture: () -> CVPixelBuffer?) {
        var ahead: [Float] = [0, 0, 0]
        guard let handle, fastdesk_mobile_touch_tap_ahead(handle, Float(point.x), Float(point.y), &ahead),
              let picture = picture() else { return }
        let (w, h) = (Float(CVPixelBufferGetWidth(picture)), Float(CVPixelBufferGetHeight(picture)))
        let reach = ahead[2] * w
        let (x, y) = (Int(min(ahead[0] * w, w - 1)), Int(min(ahead[1] * h, h - 1)))
        guard let patch = TapMagnet.patch(of: picture, x: x, y: y, radius: Int((reach * 4).rounded(.up))) else { return }
        var (toX, toY) = (x - patch.left, y - patch.top)
        if fastdesk_mobile_tap_attract(patch.luma, patch.width, patch.height, reach, &toX, &toY) {
            fastdesk_mobile_touch_aim_tap(handle, (Float(toX + patch.left) + 0.5) / w, (Float(toY + patch.top) + 0.5) / h)
        }
    }

    /// Continues a one-finger slide on the picture after the finger lifts.
    func slidePicture(by delta: CGPoint) -> [DecodedInputEvent] {
        guard let handle else { return [] }
        var out = Array(repeating: FdInputEvent(), count: 4)
        let count = out.withUnsafeMutableBufferPointer { outBuf in
            fastdesk_mobile_touch_slide_picture(handle, Float(delta.x), Float(delta.y), outBuf.baseAddress, outBuf.count)
        }
        return out.prefix(count).compactMap(RustCoreBridge.decodeCEvent)
    }

    /// Moves an enlarged picture along with the mouse. Unlike fingers this may go past its border.
    func follow(to pan: CGPoint) -> DecodedInputEvent? {
        guard let handle else { return nil }
        return RustCoreBridge.decodeCEvent(fastdesk_mobile_touch_follow(handle, Float(pan.x), Float(pan.y)))
    }

    /// Continues after two fingers let go of an enlarged picture. Nil when it is at its border.
    func coastPicture(by delta: CGPoint) -> DecodedInputEvent? {
        var event = FdInputEvent()
        guard let handle, fastdesk_mobile_touch_coast_picture(handle, Float(delta.x), Float(delta.y), &event) else { return nil }
        return RustCoreBridge.decodeCEvent(event)
    }

    func pinch(scale: CGFloat, dx: CGFloat, dy: CGFloat) -> DecodedInputEvent? {
        guard let handle else { return nil }
        return RustCoreBridge.decodeCEvent(
            fastdesk_mobile_touch_apply_pinch_pan(handle, Float(scale), Float(dx), Float(dy))
        )
    }

    func resetZoom() -> DecodedInputEvent? {
        guard let handle else { return nil }
        return RustCoreBridge.decodeCEvent(fastdesk_mobile_touch_reset_zoom(handle))
    }
}
