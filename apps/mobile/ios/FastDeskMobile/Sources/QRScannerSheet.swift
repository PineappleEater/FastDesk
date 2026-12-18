import AVFoundation
import CoreImage.CIFilterBuiltins
import SwiftUI

struct QRScannerSheet: View {
    let onScannedURI: (String) -> String?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL

    @State private var pasteInput: String = ""
    @State private var torchOn: Bool = false
    @State private var cameraError: String?
    @State private var importError: String?
    @State private var showManualEntry: Bool = false
    @State private var scanAttempt = 0

    var body: some View {
        NavigationStack {
            Group {
                if showManualEntry {
                    Form {
                        Section("桌面生成的配对或中继链接") {
                            TextField("fastdesk://…", text: $pasteInput)
                                .keyboardType(.URL)
                                .autocorrectionDisabled()
                                .textInputAutocapitalization(.never)
                            Button("导入链接") {
                                _ = importLink(pasteInput)
                            }
                            .disabled(pasteInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                            if let importError {
                                Text(importError)
                                    .foregroundColor(.red)
                            }
                        }
                        Button("返回扫码") {
                            importError = nil
                            showManualEntry = false
                        }
                    }
                } else if let cameraError {
                    Form {
                        Section {
                            Text(cameraError)
                            Button("粘贴配对链接", action: enterLinkManually)
                            Button("打开应用设置") {
                                if let url = URL(string: UIApplication.openSettingsURLString) {
                                    openURL(url)
                                }
                            }
                            Button("重试相机") {
                                self.cameraError = nil
                                torchOn = false
                            }
                        }
                    }
                } else {
                    cameraScanner
                }
            }
            .navigationTitle(showManualEntry ? "粘贴配对链接" : "扫描工作区二维码")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("取消") { dismiss() }
                }
            }
        }
    }

    private var cameraScanner: some View {
        ZStack {
            Color.black
            CameraQRPreviewView(
                torchOn: torchOn,
                scanAttempt: scanAttempt,
                onDetect: importLink,
                onError: { cameraError = $0 }
            )
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .strokeBorder(.white.opacity(0.85), lineWidth: 2)
                .aspectRatio(1, contentMode: .fit)
                .frame(maxWidth: 244)
                .padding(16)
                .allowsHitTesting(false)
                .accessibilityHidden(true)
        }
        .safeAreaInset(edge: .bottom) {
            VStack(spacing: 10) {
                Text(importError ?? "将 FastDesk 桌面端生成的配对二维码放入取景框。")
                    .font(.footnote)
                    .multilineTextAlignment(.center)
                if importError != nil {
                    Button("重新扫码") {
                        importError = nil
                        scanAttempt += 1
                    }
                    .buttonStyle(.borderedProminent)
                } else {
                    Button {
                        torchOn.toggle()
                    } label: {
                        Label(torchOn ? "关闭照明" : "打开照明", systemImage: "flashlight.on.fill")
                    }
                }
                Button("粘贴配对链接", action: enterLinkManually)
            }
            .frame(maxWidth: .infinity)
            .padding(12)
            .background(.regularMaterial)
        }
    }

    private func enterLinkManually() {
        importError = nil
        torchOn = false
        showManualEntry = true
    }

    private func importLink(_ code: String) -> Bool {
        importError = onScannedURI(code)
        guard importError == nil else { return false }
        dismiss()
        return true
    }
}

private struct CameraQRPreviewView: UIViewControllerRepresentable {
    var torchOn: Bool
    var scanAttempt: Int
    var onDetect: (String) -> Bool
    var onError: (String) -> Void

    func makeUIViewController(context: Context) -> ScannerViewController {
        let vc = ScannerViewController()
        vc.onDetect = onDetect
        vc.onError = onError
        return vc
    }

    func updateUIViewController(_ uiViewController: ScannerViewController, context: Context) {
        uiViewController.onDetect = onDetect
        uiViewController.onError = onError
        uiViewController.updateScanAttempt(scanAttempt)
        uiViewController.setTorch(torchOn)
    }
}

private final class ScannerViewController: UIViewController, AVCaptureMetadataOutputObjectsDelegate {
    var onDetect: ((String) -> Bool)?
    var onError: ((String) -> Void)?

    private let session = AVCaptureSession()
    private let sessionQueue = DispatchQueue(label: "com.fastdesk.mobile.qr.session")
    private var previewLayer: AVCaptureVideoPreviewLayer?
    private var handled = false
    private var scanAttempt = 0
    private var lastTorchOn: Bool = false

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black

        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized:
            configureSession()
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .video) { granted in
                DispatchQueue.main.async {
                    if granted {
                        self.configureSession()
                    } else {
                        self.onError?("未获得相机权限，请在系统设置中开启或手动粘贴 URI。")
                    }
                }
            }
        default:
            DispatchQueue.main.async { [weak self] in
                self?.onError?("请在系统设置中允许使用相机，或粘贴配对链接。")
            }
        }
    }

    private func configureSession() {
        sessionQueue.async { [weak self] in
            guard let self else { return }
            guard let device = AVCaptureDevice.default(for: .video) else {
                DispatchQueue.main.async {
                    self.onError?("当前设备无可用摄像头（如模拟器），请点击下方粘贴链接。")
                }
                return
            }
            do {
                self.session.beginConfiguration()
                let input = try AVCaptureDeviceInput(device: device)
                let output = AVCaptureMetadataOutput()
                guard self.session.canAddInput(input), self.session.canAddOutput(output) else {
                    self.session.commitConfiguration()
                    DispatchQueue.main.async {
                        self.onError?("相机不可用。请重试或粘贴配对链接。")
                    }
                    return
                }
                self.session.addInput(input)
                self.session.addOutput(output)
                guard output.availableMetadataObjectTypes.contains(.qr) else {
                    self.session.commitConfiguration()
                    DispatchQueue.main.async {
                        self.onError?("相机无法读取二维码。请粘贴配对链接。")
                    }
                    return
                }
                output.setMetadataObjectsDelegate(self, queue: .main)
                output.metadataObjectTypes = [.qr]
                self.session.commitConfiguration()
                DispatchQueue.main.async {
                    let layer = AVCaptureVideoPreviewLayer(session: self.session)
                    layer.videoGravity = .resizeAspectFill
                    layer.frame = self.view.bounds
                    self.view.layer.addSublayer(layer)
                    self.previewLayer = layer
                }
                self.session.startRunning()
            } catch {
                self.session.commitConfiguration()
                DispatchQueue.main.async {
                    self.onError?("相机初始化失败: \(error.localizedDescription)")
                }
            }
        }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        previewLayer?.frame = view.bounds
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        setTorch(false)
        sessionQueue.async { [weak self] in
            guard let self else { return }
            if self.session.isRunning {
                self.session.stopRunning()
            }
        }
    }

    func setTorch(_ on: Bool) {
        guard on != lastTorchOn else { return }
        lastTorchOn = on
        sessionQueue.async {
            guard let dev = AVCaptureDevice.default(for: .video), dev.hasTorch else { return }
            guard (try? dev.lockForConfiguration()) != nil else { return }
            dev.torchMode = on ? .on : .off
            dev.unlockForConfiguration()
        }
    }

    func updateScanAttempt(_ attempt: Int) {
        guard attempt != scanAttempt else { return }
        scanAttempt = attempt
        handled = false
    }

    func metadataOutput(
        _ output: AVCaptureMetadataOutput,
        didOutput metadataObjects: [AVMetadataObject],
        from connection: AVCaptureConnection
    ) {
        guard !handled else { return }
        let codes = metadataObjects.compactMap {
            ($0 as? AVMetadataMachineReadableCodeObject)?
                .stringValue?
                .trimmingCharacters(in: .whitespacesAndNewlines)
        }.filter { !$0.isEmpty }
        guard let trimmed = codes.first(where: {
            URLComponents(string: $0)?.scheme?.caseInsensitiveCompare("fastdesk") == .orderedSame
        }) ?? codes.first else { return }
        handled = true
        let gen = UINotificationFeedbackGenerator()
        gen.notificationOccurred(onDetect?(trimmed) == true ? .success : .warning)
    }
}

struct QRGeneratorSheet: View {
    let config: WorkspaceConfig
    @Environment(\.dismiss) private var dismiss

    @State private var uriString: String = ""
    @State private var copied: Bool = false
    @State private var errorMsg: String?

    private let context = CIContext()
    private let filter = CIFilter.qrCodeGenerator()

    var body: some View {
        NavigationStack {
            VStack(spacing: 20) {
                if let qrImage = renderQRImage(from: uriString) {
                    Image(uiImage: qrImage)
                        .interpolation(.none)
                        .resizable()
                        .scaledToFit()
                        .frame(width: 230, height: 230)
                        .padding(16)
                        .background(Color.white, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                        .overlay(
                            RoundedRectangle(cornerRadius: 18, style: .continuous)
                                .stroke(Color.primary.opacity(0.08), lineWidth: 0.5)
                        )
                } else if let errorMsg {
                    Text(errorMsg)
                        .foregroundColor(.red)
                        .font(.subheadline)
                }

                VStack(spacing: 6) {
                    Text("端到端工作区配对二维码")
                        .font(.headline)
                    Text("仅包含本地零知识密语与中继地址，扫码即可加入同一加密房间。")
                        .font(.caption)
                        .foregroundColor(.secondary)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 24)
                }

                if !uriString.isEmpty {
                    Text(uriString)
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundColor(.secondary)
                        .lineLimit(2)
                        .truncationMode(.middle)
                        .padding(12)
                        .frame(maxWidth: .infinity)
                        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 10))
                        .padding(.horizontal)
                }

                HStack(spacing: 12) {
                    Button {
                        UIPasteboard.general.string = uriString
                        copied = true
                        DispatchQueue.main.asyncAfter(deadline: .now() + 1.8) { copied = false }
                    } label: {
                        Label(copied ? "已复制链接" : "复制配对链接", systemImage: copied ? "checkmark" : "doc.on.doc")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(uriString.isEmpty)

                    if !uriString.isEmpty {
                        ShareLink(item: uriString) {
                            Label("分享", systemImage: "square.and.arrow.up")
                        }
                        .buttonStyle(.bordered)
                    }
                }
                .padding(.horizontal)

                Spacer()
            }
            .padding(.top, 24)
            .background(Color(.systemGroupedBackground))
            .navigationTitle("我的端到端二维码")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("完成") { dismiss() }
                }
            }
            .onAppear {
                do {
                    let payload = QrPayloadModel(
                        v: config.kdfVersion,
                        passphrase: config.passphrase,
                        rendezvous_url: config.rendezvousURL,
                        relay_url: config.relayURL,
                        invite_code: config.inviteCode
                    )
                    uriString = try RustCoreBridge.buildQrURI(payload)
                } catch {
                    errorMsg = error.localizedDescription
                }
            }
        }
    }

    private func renderQRImage(from string: String) -> UIImage? {
        guard !string.isEmpty, let data = string.data(using: .utf8) else { return nil }
        filter.message = data
        filter.correctionLevel = "M"
        guard let outputImage = filter.outputImage else { return nil }
        let scaled = outputImage.transformed(by: CGAffineTransform(scaleX: 10, y: 10))
        guard let cgImage = context.createCGImage(scaled, from: scaled.extent) else { return nil }
        return UIImage(cgImage: cgImage)
    }
}
