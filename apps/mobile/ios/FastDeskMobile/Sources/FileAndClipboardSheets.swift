import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct FileTransferSheet: View {
    let hostName: String
    let baseURL: String
    let trustToken: String

    @Environment(\.dismiss) private var dismiss
    var voiceSearch: VoiceFileQuery? = nil
    @State private var filter: VoiceFileQuery?
    @State private var currentPath: String = "::desktop"
    @State private var listing: RemoteDirListing?
    @State private var isLoading: Bool = false
    @State private var statusText: String?
    @State private var showImporter: Bool = false
    @State private var selectedPhotoItems: [PhotosPickerItem] = []
    @State private var isUploading: Bool = false
    @State private var uploadProgress: Double = 0
    @State private var uploadLabel: String = ""
    @State private var exportedURL: URL?
    @State private var showExporter: Bool = false

    private var visibleEntries: [RemoteFileEntry] {
        let entries = listing?.entries ?? []
        guard let filter else { return entries }
        return entries.filter { !$0.is_dir && filter.matches(name: $0.name, modified: $0.modified_ts) }
            .sorted { $0.modified_ts > $1.modified_ts }
    }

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

                // Quick upload action bar (Photos Album + iOS Files)
                HStack(spacing: 10) {
                    PhotosPicker(
                        selection: $selectedPhotoItems,
                        maxSelectionCount: 10,
                        matching: .images
                    ) {
                        Label("上传相册图片", systemImage: "photo.on.rectangle.angled")
                            .font(.caption.weight(.semibold))
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .disabled(isUploading)

                    Button {
                        showImporter = true
                    } label: {
                        Label("上传手机文件", systemImage: "doc.badge.plus")
                            .font(.caption.weight(.semibold))
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(isUploading)
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
                .background(Color(.secondarySystemGroupedBackground).opacity(0.6))

                if isUploading {
                    VStack(alignment: .leading, spacing: 6) {
                        HStack {
                            ProgressView()
                                .controlSize(.mini)
                            Text(uploadLabel)
                                .font(.caption.weight(.medium))
                                .lineLimit(1)
                            Spacer()
                            Text("\(Int(uploadProgress * 100))%")
                                .font(.system(.caption2, design: .monospaced))
                                .foregroundColor(.secondary)
                        }
                        ProgressView(value: uploadProgress)
                            .tint(.accentColor)
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 8)
                    .background(Color.accentColor.opacity(0.08))
                }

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
                        if let filter {
                            HStack {
                                let prefix = filter.yesterday ? mobileActionLabel("昨天 · ", "Yesterday · ") : ""
                                Text(prefix + filter.term).font(.subheadline.weight(.medium))
                                Spacer()
                                Button(mobileActionLabel("全部文件", "All files")) { self.filter = nil }
                            }
                            if visibleEntries.isEmpty {
                                Text(mobileActionLabel("当前列表没有匹配项", "No matches in this listing"))
                                    .foregroundStyle(.secondary)
                            }
                        }
                        ForEach(visibleEntries) { entry in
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
                                        if filter != nil {
                                            Text(Date(timeIntervalSince1970: TimeInterval(entry.modified_ts)),
                                                 format: .dateTime.month().day().hour().minute())
                                                .font(.caption).foregroundStyle(.secondary)
                                        }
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
                ToolbarItemGroup(placement: .topBarTrailing) {
                    PhotosPicker(
                        selection: $selectedPhotoItems,
                        maxSelectionCount: 10,
                        matching: .images
                    ) {
                        Image(systemName: "photo.on.rectangle.angled")
                    }
                    .disabled(isUploading)

                    Button {
                        showImporter = true
                    } label: {
                        Image(systemName: "square.and.arrow.up")
                    }
                    .disabled(isUploading)
                }
            }
            .task {
                if let voiceSearch {
                    filter = voiceSearch
                    await loadDir("::downloads")
                } else {
                    await loadDir(currentPath)
                }
            }
            .onChange(of: selectedPhotoItems) { items in
                guard !items.isEmpty else { return }
                let picked = items
                selectedPhotoItems = []
                Task { await uploadPhotos(items: picked) }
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
        if path != "::downloads" { filter = nil }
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

    private func uploadPhotos(items: [PhotosPickerItem]) async {
        guard !items.isEmpty else { return }
        let targetDir = listing?.current_dir ?? "::desktop"
        isUploading = true
        uploadProgress = 0
        defer { isUploading = false }

        let df = DateFormatter()
        df.dateFormat = "yyyyMMdd_HHmmss"
        let stamp = df.string(from: Date())

        var succeeded = 0
        for (idx, item) in items.enumerated() {
            let seq = idx + 1
            uploadLabel = "正在读取相册图片 (\(seq)/\(items.count))..."
            uploadProgress = Double(idx) / Double(items.count)
            do {
                guard let rawData = try await item.loadTransferable(type: Data.self), !rawData.isEmpty else {
                    statusText = "第 \(seq) 张图片无法读取"
                    continue
                }
                let ext = inferPhotoExtension(item: item, data: rawData)
                let filename = "IMG_\(stamp)_\(seq).\(ext)"
                uploadLabel = "正在上传 \(filename) (\(seq)/\(items.count))..."
                try await RustCoreBridge.uploadFile(
                    baseURL: baseURL,
                    trustToken: trustToken,
                    remoteDir: targetDir,
                    filename: filename,
                    data: rawData
                )
                succeeded += 1
                uploadProgress = Double(seq) / Double(items.count)
                statusText = "已上传 \(filename) (\(seq)/\(items.count))"
            } catch {
                statusText = "上传图片失败: \(error.localizedDescription)"
            }
        }

        if succeeded > 0 {
            statusText = "已上传 \(succeeded) 张相册图片到当前目录"
            await loadDir(targetDir)
        }
    }

    private func inferPhotoExtension(item: PhotosPickerItem, data: Data) -> String {
        if let ut = item.supportedContentTypes.first,
           let ext = ut.preferredFilenameExtension,
           !ext.isEmpty
        {
            return ext.lowercased()
        }
        if data.count >= 4 {
            let b0 = data[data.startIndex]
            let b1 = data[data.index(data.startIndex, offsetBy: 1)]
            let b2 = data[data.index(data.startIndex, offsetBy: 2)]
            let b3 = data[data.index(data.startIndex, offsetBy: 3)]
            if b0 == 0x89 && b1 == 0x50 && b2 == 0x4E && b3 == 0x47 {
                return "png"
            }
            if b0 == 0xFF && b1 == 0xD8 {
                return "jpg"
            }
            if b0 == 0x47 && b1 == 0x49 && b2 == 0x46 {
                return "gif"
            }
        }
        return "jpg"
    }

    private func upload(urls: [URL]) async {
        guard !urls.isEmpty else { return }
        let targetDir = listing?.current_dir ?? "::desktop"
        isUploading = true
        uploadProgress = 0
        defer { isUploading = false }

        var succeeded = 0
        for (idx, url) in urls.enumerated() {
            let seq = idx + 1
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            do {
                let data = try Data(contentsOf: url)
                uploadLabel = "正在上传 \(url.lastPathComponent) (\(seq)/\(urls.count))..."
                uploadProgress = Double(idx) / Double(urls.count)
                statusText = "正在上传 \(url.lastPathComponent)..."
                try await RustCoreBridge.uploadFile(
                    baseURL: baseURL,
                    trustToken: trustToken,
                    remoteDir: targetDir,
                    filename: url.lastPathComponent,
                    data: data
                )
                succeeded += 1
                uploadProgress = Double(seq) / Double(urls.count)
                statusText = "已上传 \(url.lastPathComponent)"
            } catch {
                statusText = "上传失败: \(error.localizedDescription)"
            }
        }
        if succeeded > 0 {
            statusText = "已上传 \(succeeded) 个文件"
            await loadDir(targetDir)
        }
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

@MainActor
struct ClipboardSyncSheet: View {
    let hostName: String
    let baseURL: String
    let trustToken: String
    var coreGeneration: UInt64? = nil
    var sessionReady = true

    @Environment(\.dismiss) private var dismiss
    @State private var composeText: String = ""
    @State private var history: [ClipHistoryRecord] = []
    @State private var statusText: String?
    @State private var busy = false

    var body: some View {
        NavigationStack {
            List {
                Section("即时双向同步") {
                    if !sessionReady {
                        Text("等待串流连接…").font(.caption)
                    } else if busy {
                        ProgressView("正在同步…")
                    }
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
                            Task { await pushText(txt, clearEditor: true) }
                        }
                        .disabled(composeText.isEmpty)
                    }
                }
                .disabled(!sessionReady || busy)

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
            .navigationTitle("剪贴板 · \(hostName)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("完成") { dismiss() }
                }
            }
        }
    }

    private func pushFromPasteboard() async {
        guard sessionReady, !busy else { return }
        if let txt = UIPasteboard.general.string, !txt.isEmpty {
            await pushText(txt)
            return
        }
        if let img = UIPasteboard.general.image, let png = img.pngData() {
            busy = true
            defer { busy = false }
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

    private func pushText(_ txt: String, clearEditor: Bool = false) async {
        guard sessionReady, !busy else { return }
        busy = true
        defer { busy = false }
        do {
            try await RustCoreBridge.pushClipboardText(
                baseURL: baseURL, trustToken: trustToken, text: txt, coreGeneration: coreGeneration
            )
            if clearEditor, composeText == txt { composeText = "" }
            record(dir: "手机 → 桌面", kind: "text", preview: txt)
            statusText = "已推送文本到桌面剪贴板"
        } catch {
            statusText = error.localizedDescription
        }
    }

    private func pullFromHost() async {
        guard sessionReady, !busy else { return }
        busy = true
        defer { busy = false }
        do {
            let res = try await RustCoreBridge.getClipboard(
                baseURL: baseURL,
                trustToken: trustToken,
                sinceSha: ""
            )
            guard res.changed == true, let payload = res.payload else {
                statusText = "远端剪贴板无更新"
                return
            }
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
            } else {
                statusText = "远端剪贴板内容无法解析或暂不支持"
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
