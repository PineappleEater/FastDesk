import AVFoundation
import CoreImage.CIFilterBuiltins
import SwiftUI

struct QRScannerSheet: View {
    let onScannedURI: (String) -> String?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @Environment(\.verticalSizeClass) private var verticalSizeClass
    @Environment(\.dynamicTypeSize) private var typeSize

    @State private var pasteInput: String = ""
    @State private var torchOn: Bool = false
    @State private var cameraError: String?
    @State private var importError: String?
    @State private var showManualEntry: Bool = false
    @State private var scanAttempt = 0
    @FocusState private var codeFocused: Bool

    init(manualEntry: Bool = false, onScannedURI: @escaping (String) -> String?) {
        self.onScannedURI = onScannedURI
        _showManualEntry = State(initialValue: manualEntry)
    }

    var body: some View {
        NavigationStack {
            Group {
                if showManualEntry {
                    Form {
                        Section(mobileActionLabel("连接码或中继链接", "Connection code or relay link")) {
                            TextField("fastdesk://…", text: $pasteInput)
                                .focused($codeFocused)
                                .onAppear { codeFocused = true }
                                .keyboardType(.URL)
                                .autocorrectionDisabled()
                                .textInputAutocapitalization(.never)
                            Button(mobileActionLabel("导入", "Import")) {
                                _ = importLink(pasteInput)
                            }
                            .disabled(pasteInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                            if let importError {
                                Text(importError)
                                    .foregroundColor(.red)
                            }
                        }
                        Button(mobileActionLabel("扫码配对", "Scan QR code")) {
                            importError = nil
                            showManualEntry = false
                        }
                    }
                } else if let cameraError {
                    Form {
                        Section {
                            Text(cameraError)
                            Button(mobileActionLabel("粘贴连接码", "Paste connection code"), action: enterLinkManually)
                            Button(mobileActionLabel("打开应用设置", "Open app settings")) {
                                if let url = URL(string: UIApplication.openSettingsURLString) {
                                    openURL(url)
                                }
                            }
                            Button(mobileActionLabel("重试相机", "Try the camera again")) {
                                self.cameraError = nil
                                torchOn = false
                            }
                        }
                    }
                } else {
                    cameraScanner
                }
            }
            .navigationTitle(showManualEntry ? mobileActionLabel("粘贴连接码", "Paste connection code") : mobileActionLabel("扫码配对", "Scan QR code"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(mobileActionLabel("取消", "Cancel")) { dismiss() }
                }
            }
        }
    }

    private var cameraScanner: some View {
        GeometryReader { geo in
            let compact = verticalSizeClass == .compact || geo.size.height < 520
            ZStack {
                Color.black
                CameraQRPreviewView(
                    torchOn: torchOn,
                    scanAttempt: scanAttempt,
                    onDetect: importLink,
                    onError: { cameraError = $0 }
                )
                RoundedRectangle(cornerRadius: Corner.large, style: .continuous)
                    .strokeBorder(.white.opacity(0.85), lineWidth: 2)
                    .aspectRatio(1, contentMode: .fit)
                    .frame(maxWidth: 244)
                    .padding(16)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
            .safeAreaInset(edge: .bottom) {
                let tight = compact || typeSize >= .xxLarge
                ScrollView(.vertical, showsIndicators: false) {
                    VStack(spacing: tight ? 6 : 10) {
                        Text(importError ?? mobileActionLabel("把电脑上 FastDesk 显示的二维码放进取景框。", "Point the camera at the code FastDesk shows on your computer."))
                            .font(tight ? .caption : .footnote)
                            .lineLimit(2)
                            .minimumScaleFactor(0.85)
                            .multilineTextAlignment(.center)
                        if compact {
                            HStack(spacing: 12) {
                                if importError != nil {
                                    Button(mobileActionLabel("重新扫码", "Scan again")) {
                                        importError = nil
                                        scanAttempt += 1
                                    }
                                    .mobileButton(prominent: true)
                                } else {
                                    Button {
                                        torchOn.toggle()
                                    } label: {
                                        Label(torchOn ? mobileActionLabel("关灯", "Off") : mobileActionLabel("照明", "Light"), systemImage: "flashlight.on.fill")
                                            .lineLimit(1)
                                    }
                                }
                                Button(mobileActionLabel("粘贴连接码", "Paste code"), action: enterLinkManually)
                                    .lineLimit(1)
                            }
                            .font(.caption.weight(.medium))
                        } else {
                            if importError != nil {
                                Button(mobileActionLabel("重新扫码", "Scan again")) {
                                    importError = nil
                                    scanAttempt += 1
                                }
                                .mobileButton(prominent: true)
                            } else {
                                Button {
                                    torchOn.toggle()
                                } label: {
                                    Label(torchOn ? mobileActionLabel("关闭照明", "Light off") : mobileActionLabel("打开照明", "Light on"), systemImage: "flashlight.on.fill")
                                }
                            }
                            Button(mobileActionLabel("粘贴连接码", "Paste connection code"), action: enterLinkManually)
                        }
                    }
                    .frame(maxWidth: .infinity)
                    .padding(tight ? 8 : 12)
                }
                .frame(maxHeight: max(96, geo.size.height * 0.42))
                .fixedSize(horizontal: false, vertical: true)
                .dynamicTypeSize(compact ? ...DynamicTypeSize.accessibility1 : ...DynamicTypeSize.accessibility5)
                .remoteSurface(RoundedRectangle(cornerRadius: Corner.large, style: .continuous))
                .padding(.horizontal, 12)
            }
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

    deinit {
        NotificationCenter.default.removeObserver(self)
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(deviceOrientationChanged),
            name: UIDevice.orientationDidChangeNotification,
            object: nil
        )

        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized:
            configureSession()
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .video) { granted in
                DispatchQueue.main.async {
                    if granted {
                        self.configureSession()
                    } else {
                        self.onError?(mobileActionLabel("未获得相机权限，请在系统设置中开启或粘贴连接码。", "No camera access. Allow it in Settings or paste the link."))
                    }
                }
            }
        default:
            DispatchQueue.main.async { [weak self] in
                self?.onError?(mobileActionLabel("请在系统设置中允许使用相机，或粘贴连接码。", "Allow the camera in Settings, or paste the link."))
            }
        }
    }

    private func configureSession() {
        sessionQueue.async { [weak self] in
            guard let self else { return }
            guard let device = AVCaptureDevice.default(for: .video) else {
                DispatchQueue.main.async {
                    self.onError?(mobileActionLabel("相机不可用，请粘贴连接码。", "The camera is not available. Paste the link."))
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
                        self.onError?(mobileActionLabel("相机不可用。请重试或粘贴连接码。", "The camera is not available. Try again or paste the link."))
                    }
                    return
                }
                self.session.addInput(input)
                self.session.addOutput(output)
                guard output.availableMetadataObjectTypes.contains(.qr) else {
                    self.session.commitConfiguration()
                    DispatchQueue.main.async {
                        self.onError?(mobileActionLabel("相机无法读取二维码。请粘贴连接码。", "The camera cannot read codes. Paste the link."))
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
                    self.view.setNeedsLayout()
                }
                self.session.startRunning()
            } catch {
                self.session.commitConfiguration()
                DispatchQueue.main.async {
                    self.onError?(mobileActionLabel("相机初始化失败: \(error.localizedDescription)", "The camera did not start: \(error.localizedDescription)"))
                }
            }
        }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        previewLayer?.frame = view.bounds
        updateVideoOrientation()
    }

    override func viewWillTransition(to size: CGSize, with coordinator: UIViewControllerTransitionCoordinator) {
        super.viewWillTransition(to: size, with: coordinator)
        coordinator.animate(alongsideTransition: { [weak self] _ in
            self?.updateVideoOrientation()
        }) { [weak self] _ in
            self?.updateVideoOrientation()
        }
    }

    @objc private func deviceOrientationChanged() {
        updateVideoOrientation()
    }

    private func updateVideoOrientation() {
        guard let connection = previewLayer?.connection,
              let orientation = view.window?.windowScene?.interfaceOrientation else { return }
        let angle: CGFloat
        switch orientation {
        case .portrait: angle = 90
        case .portraitUpsideDown: angle = 270
        case .landscapeLeft: angle = 180
        case .landscapeRight: angle = 0
        default: return
        }
        if #available(iOS 17, *) {
            if connection.isVideoRotationAngleSupported(angle) { connection.videoRotationAngle = angle }
        } else if connection.isVideoOrientationSupported,
                  let direction = AVCaptureVideoOrientation(rawValue: orientation.rawValue) {
            connection.videoOrientation = direction
        }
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
            ScrollView {
                VStack(spacing: 20) {
                    if let qrImage = renderQRImage(from: uriString) {
                        Image(uiImage: qrImage)
                            .interpolation(.none)
                            .resizable()
                            .scaledToFit()
                            .frame(maxWidth: 264)
                            .padding(16)
                            .background(Color.white, in: RoundedRectangle(cornerRadius: Corner.medium, style: .continuous))
                            .accessibilityLabel(Text(mobileActionLabel("配对二维码", "Pairing QR code")))
                    } else if let errorMsg {
                        Text(errorMsg).foregroundStyle(.red)
                    }

                    Text(mobileActionLabel(
                        "用另一台设备扫码即可加入工作区。二维码和连接码包含工作区密钥，请仅分享给信任的人。",
                        "Scan with another device to join. The code and link contain your workspace key. Share only with people you trust."
                    ))
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)

                    Button {
                        UIPasteboard.general.string = uriString
                        copied = true
                        DispatchQueue.main.asyncAfter(deadline: .now() + 1.8) { copied = false }
                    } label: {
                        Label(copied ? mobileActionLabel("已复制", "Copied") : mobileActionLabel("复制连接码", "Copy link"),
                              systemImage: copied ? "checkmark" : "doc.on.doc")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .mobileButton(prominent: true)
                    .disabled(uriString.isEmpty)

                    if !uriString.isEmpty {
                        ShareLink(item: uriString) {
                            Label(mobileActionLabel("分享", "Share"), systemImage: "square.and.arrow.up")
                                .frame(minHeight: 44)
                        }
                    }
                }
                .frame(maxWidth: 380)
                .padding(24)
                .frame(maxWidth: .infinity)
            }
            .background(Color(.systemGroupedBackground))
            .navigationTitle(mobileActionLabel("配对二维码", "Pairing QR code"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(mobileActionLabel("完成", "Done")) { dismiss() }
                }
            }
            .onAppear {
                do {
                    let payload = QrPayloadModel(
                        v: 1,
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
