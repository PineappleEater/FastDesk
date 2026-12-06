import AVFoundation
import CoreImage.CIFilterBuiltins
import SwiftUI

struct QRScannerSheet: View {
    let onScannedURI: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var pasteInput: String = ""
    @State private var torchOn: Bool = false
    @State private var cameraError: String?
    @State private var showManualEntry: Bool = false

    var body: some View {
        NavigationStack {
            ZStack {
                Color.black.ignoresSafeArea()

                if let cameraError {
                    VStack(spacing: 14) {
                        Image(systemName: "camera.fill")
                            .font(.system(size: 36))
                            .foregroundColor(.white.opacity(0.75))
                        Text(cameraError)
                            .font(.subheadline)
                            .foregroundColor(.white.opacity(0.85))
                            .multilineTextAlignment(.center)
                            .padding(.horizontal, 28)
                        Button("手动粘贴配对链接") {
                            showManualEntry = true
                        }
                        .buttonStyle(.borderedProminent)
                    }
                } else {
                    CameraQRPreviewView(
                        torchOn: torchOn,
                        onDetect: { code in
                            if code.trimmingCharacters(in: .whitespacesAndNewlines)
                                .hasPrefix("fastdesk://")
                            {
                                onScannedURI(code)
                                dismiss()
                            }
                        },
                        onError: { err in
                            cameraError = err
                        }
                    )
                    .ignoresSafeArea()

                    // Restrained Apple-style viewfinder overlay
                    VStack {
                        Spacer()
                        RoundedRectangle(cornerRadius: 20, style: .continuous)
                            .strokeBorder(.white.opacity(0.85), lineWidth: 2)
                            .frame(width: 244, height: 244)
                            .background(Color.black.opacity(0.001))
                        Text("将桌面对端生成的 FastDesk 工作区二维码置于框内")
                            .font(.footnote.weight(.medium))
                            .foregroundColor(.white.opacity(0.9))
                            .padding(.top, 16)
                        Spacer()
                        HStack(spacing: 16) {
                            Button {
                                torchOn.toggle()
                            } label: {
                                Label(torchOn ? "关闭照明" : "照明", systemImage: torchOn ? "flashlight.on.fill" : "flashlight.off.fill")
                                    .font(.subheadline.weight(.medium))
                                    .padding(.horizontal, 16)
                                    .padding(.vertical, 10)
                                    .background(.ultraThinMaterial, in: Capsule())
                            }
                            Button {
                                showManualEntry = true
                            } label: {
                                Label("粘贴 URI", systemImage: "doc.on.clipboard")
                                    .font(.subheadline.weight(.medium))
                                    .padding(.horizontal, 16)
                                    .padding(.vertical, 10)
                                    .background(.ultraThinMaterial, in: Capsule())
                            }
                        }
                        .foregroundColor(.white)
                        .padding(.bottom, 28)
                    }
                }
            }
            .navigationTitle("扫描工作区二维码")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("取消") { dismiss() }
                        .foregroundColor(.white)
                }
            }
            .alert("粘贴 fastdesk://join 或 relay 链接", isPresented: $showManualEntry) {
                TextField("fastdesk://join?data=... 或 fastdesk://relay?data=...", text: $pasteInput)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                Button("导入") {
                    onScannedURI(pasteInput)
                    dismiss()
                }
                Button("取消", role: .cancel) {}
            }
        }
    }
}

private struct CameraQRPreviewView: UIViewControllerRepresentable {
    var torchOn: Bool
    var onDetect: (String) -> Void
    var onError: (String) -> Void

    func makeUIViewController(context: Context) -> ScannerViewController {
        let vc = ScannerViewController()
        vc.onDetect = onDetect
        vc.onError = onError
        return vc
    }

    func updateUIViewController(_ uiViewController: ScannerViewController, context: Context) {
        uiViewController.setTorch(torchOn)
    }
}

private final class ScannerViewController: UIViewController, AVCaptureMetadataOutputObjectsDelegate {
    var onDetect: ((String) -> Void)?
    var onError: ((String) -> Void)?

    private let session = AVCaptureSession()
    private let sessionQueue = DispatchQueue(label: "com.fastdesk.mobile.qr.session")
    private var previewLayer: AVCaptureVideoPreviewLayer?
    private var handled = false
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
            onError?("未获得相机权限，请在系统设置中开启或手动粘贴 URI。")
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
                if self.session.canAddInput(input) {
                    self.session.addInput(input)
                }
                let output = AVCaptureMetadataOutput()
                if self.session.canAddOutput(output) {
                    self.session.addOutput(output)
                    output.setMetadataObjectsDelegate(self, queue: .main)
                    output.metadataObjectTypes = [.qr]
                }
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
            try? dev.lockForConfiguration()
            dev.torchMode = on ? .on : .off
            dev.unlockForConfiguration()
        }
    }

    func metadataOutput(
        _ output: AVCaptureMetadataOutput,
        didOutput metadataObjects: [AVMetadataObject],
        from connection: AVCaptureConnection
    ) {
        guard !handled,
              let obj = metadataObjects.first as? AVMetadataMachineReadableCodeObject,
              let str = obj.stringValue
        else { return }
        let trimmed = str.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix("fastdesk://") else { return }
        handled = true
        let gen = UINotificationFeedbackGenerator()
        gen.notificationOccurred(.success)
        onDetect?(trimmed)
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
