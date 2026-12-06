import SwiftUI
import UniformTypeIdentifiers

struct FileTransferSheet: View {
    let hostName: String
    let baseURL: String
    let trustToken: String

    @Environment(\.dismiss) private var dismiss
    @State private var currentPath: String = "::desktop"
    @State private var listing: RemoteDirListing?
    @State private var isLoading: Bool = false
    @State private var statusText: String?
    @State private var showImporter: Bool = false
    @State private var exportedURL: URL?
    @State private var showExporter: Bool = false

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                // Quick directory shortcuts
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        dirChip("桌面", path: "::desktop")
                        dirChip("下载", path: "::downloads")
                        dirChip("文档", path: "::documents")
                        dirChip("主目录", path: "::home")
                        if let parent = listing?.parent_dir {
                            Button {
                                Task { await loadDir(parent) }
                            } label: {
                                Label("上一级", systemImage: "arrow.up.left")
                                    .font(.caption.weight(.medium))
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                }
                .background(Color(.secondarySystemGroupedBackground))

                if let cur = listing?.current_dir {
                    HStack {
                        Text(cur)
                            .font(.system(.caption2, design: .monospaced))
                            .foregroundColor(.secondary)
                            .lineLimit(1)
                            .truncationMode(.head)
                        Spacer()
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 6)
                }

                if isLoading {
                    Spacer()
                    ProgressView("正在读取远端目录...")
                    Spacer()
                } else {
                    List {
                        ForEach(listing?.entries ?? []) { entry in
                            Button {
                                if entry.is_dir {
                                    Task { await loadDir(entry.path) }
                                } else {
                                    Task { await download(entry) }
                                }
                            } label: {
                                HStack(spacing: 12) {
                                    Image(systemName: entry.is_dir ? "folder.fill" : "doc.text.fill")
                                        .foregroundColor(entry.is_dir ? .accentColor : .secondary)
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(entry.name)
                                            .font(.subheadline)
                                            .foregroundColor(.primary)
                                            .lineLimit(1)
                                        Text(entry.formattedSize)
                                            .font(.caption2)
                                            .foregroundColor(.secondary)
                                    }
                                    Spacer()
                                    Image(systemName: entry.is_dir ? "chevron.right" : "arrow.down.circle")
                                        .font(.caption)
                                        .foregroundColor(.secondary)
                                }
                            }
                        }
                    }
                    .listStyle(.insetGrouped)
                }

                if let statusText {
                    Text(statusText)
                        .font(.caption)
                        .foregroundColor(.secondary)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 8)
                }
            }
            .navigationTitle("文件传输 · \(hostName)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("关闭") { dismiss() }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        showImporter = true
                    } label: {
                        Label("上传", systemImage: "square.and.arrow.up")
                    }
                }
            }
            .task {
                await loadDir(currentPath)
            }
            .fileImporter(
                isPresented: $showImporter,
                allowedContentTypes: [.item],
                allowsMultipleSelection: true
            ) { result in
                if case .success(let urls) = result {
                    Task { await upload(urls: urls) }
                }
            }
            .sheet(isPresented: $showExporter) {
                if let url = exportedURL {
                    ShareFileActivityView(fileURL: url)
                }
            }
        }
    }

    private func dirChip(_ title: String, path: String) -> some View {
        Button(title) {
            Task { await loadDir(path) }
        }
        .buttonStyle(.bordered)
        .controlSize(.small)
        .tint(currentPath == path ? .accentColor : .secondary)
    }

    private func loadDir(_ path: String) async {
        currentPath = path
        isLoading = true
        defer { isLoading = false }
        do {
            listing = try await RustCoreBridge.listFiles(baseURL: baseURL, trustToken: trustToken, path: path)
            statusText = nil
        } catch {
            statusText = error.localizedDescription
        }
    }

    private func upload(urls: [URL]) async {
        let targetDir = listing?.current_dir ?? "::desktop"
        for url in urls {
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            do {
                let data = try Data(contentsOf: url)
                statusText = "正在上传 \(url.lastPathComponent)..."
                try await RustCoreBridge.uploadFile(
                    baseURL: baseURL,
                    trustToken: trustToken,
                    remoteDir: targetDir,
                    filename: url.lastPathComponent,
                    data: data
                )
                statusText = "已上传 \(url.lastPathComponent)"
            } catch {
                statusText = "上传失败: \(error.localizedDescription)"
            }
        }
        await loadDir(targetDir)
    }

    private func download(_ entry: RemoteFileEntry) async {
        do {
            statusText = "正在拉取 \(entry.name)..."
            let data = try await RustCoreBridge.downloadFile(
                baseURL: baseURL,
                trustToken: trustToken,
                remotePath: entry.path
            )
            let tmp = FileManager.default.temporaryDirectory.appendingPathComponent(entry.name)
            try data.write(to: tmp)
            exportedURL = tmp
            showExporter = true
            statusText = "已下载 \(entry.name) (\(entry.formattedSize))"
        } catch {
            statusText = "下载失败: \(error.localizedDescription)"
        }
    }
}

private struct ShareFileActivityView: UIViewControllerRepresentable {
    let fileURL: URL

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: [fileURL], applicationActivities: nil)
    }

    func updateUIViewController(_ uiViewController: UIActivityViewController, context: Context) {}
}

struct ClipboardSyncSheet: View {
    let hostName: String
    let baseURL: String
    let trustToken: String

    @Environment(\.dismiss) private var dismiss
    @State private var composeText: String = ""
    @State private var history: [ClipHistoryRecord] = []
    @State private var statusText: String?
    @State private var lastSha: String = ""

    var body: some View {
        NavigationStack {
            List {
                Section("即时双向同步") {
                    HStack(spacing: 10) {
                        Button {
                            Task { await pushFromPasteboard() }
                        } label: {
                            Label("发送本机剪贴板", systemImage: "arrow.up.doc")
                                .font(.caption.weight(.medium))
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)

                        Button {
                            Task { await pullFromHost() }
                        } label: {
                            Label("拉取桌面剪贴板", systemImage: "arrow.down.doc")
                                .font(.caption.weight(.medium))
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }
                    .padding(.vertical, 4)

                    HStack {
                        TextField("直接输入文本推送到远端...", text: $composeText)
                        Button("推送") {
                            let txt = composeText
                            composeText = ""
                            Task { await pushText(txt) }
                        }
                        .disabled(composeText.isEmpty)
                    }
                }

                if let statusText {
                    Section {
                        Text(statusText)
                            .font(.caption)
                            .foregroundColor(.secondary)
                    }
                }

                Section("本次会话同步记录") {
                    if history.isEmpty {
                        Text("暂无同步记录")
                            .font(.caption)
                            .foregroundColor(.secondary)
                    } else {
                        ForEach(history) { item in
                            VStack(alignment: .leading, spacing: 4) {
                                HStack {
                                    Text(item.direction)
                                        .font(.caption2.weight(.semibold))
                                        .foregroundColor(.accentColor)
                                    Spacer()
                                    Text(item.timeString)
                                        .font(.caption2)
                                        .foregroundColor(.secondary)
                                }
                                Text(item.preview)
                                    .font(.subheadline)
                                    .lineLimit(3)
                            }
                            .padding(.vertical, 2)
                        }
                    }
                }
            }
            .navigationTitle("剪贴板同步 · \(hostName)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("完成") { dismiss() }
                }
            }
        }
    }

    private func pushFromPasteboard() async {
        if let txt = UIPasteboard.general.string, !txt.isEmpty {
            await pushText(txt)
            return
        }
        if let img = UIPasteboard.general.image, let png = img.pngData() {
            do {
                try await RustCoreBridge.pushClipboardPNG(baseURL: baseURL, trustToken: trustToken, data: png)
                record(dir: "手机 → 桌面", kind: "image", preview: "[图片 · \(png.count / 1024) KB]")
                statusText = "已推送本机图片到桌面剪贴板"
            } catch {
                statusText = error.localizedDescription
            }
            return
        }
        statusText = "本机剪贴板为空"
    }

    private func pushText(_ txt: String) async {
        do {
            try await RustCoreBridge.pushClipboardText(baseURL: baseURL, trustToken: trustToken, text: txt)
            record(dir: "手机 → 桌面", kind: "text", preview: txt)
            statusText = "已推送文本到桌面剪贴板"
        } catch {
            statusText = error.localizedDescription
        }
    }

    private func pullFromHost() async {
        do {
            let res = try await RustCoreBridge.getClipboard(
                baseURL: baseURL,
                trustToken: trustToken,
                sinceSha: lastSha
            )
            guard res.changed == true, let payload = res.payload else {
                statusText = "远端剪贴板无更新"
                return
            }
            lastSha = payload.sha256
            if payload.kind == "text", let txt = payload.text {
                UIPasteboard.general.string = txt
                record(dir: "桌面 → 手机", kind: "text", preview: txt)
                statusText = "已拉取文本到本机剪贴板"
            } else if payload.kind == "image",
                      let b64 = payload.png_base64,
                      let data = Data(base64Encoded: b64),
                      let img = UIImage(data: data)
            {
                UIPasteboard.general.image = img
                record(dir: "桌面 → 手机", kind: "image", preview: "[截图 · \(data.count / 1024) KB]")
                statusText = "已拉取图片到本机剪贴板"
            }
        } catch {
            statusText = error.localizedDescription
        }
    }

    private func record(dir: String, kind: String, preview: String) {
        let df = DateFormatter()
        df.dateFormat = "HH:mm:ss"
        history.insert(
            ClipHistoryRecord(
                id: UUID().uuidString,
                direction: dir,
                kind: kind,
                preview: preview,
                timeString: df.string(from: Date())
            ),
            at: 0
        )
        if history.count > 16 { history.removeLast() }
    }
}
