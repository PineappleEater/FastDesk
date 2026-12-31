import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct FileTransferSheet: View {
    let hostName: String
    let baseURL: String
    let trustToken: String
    /// Part of the home screen instead of a sheet of its own.
    var page = false

    @Environment(\.dismiss) private var dismiss
    @Environment(\.verticalSizeClass) private var verticalSizeClass
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var currentPath: String = "::desktop"
    @State private var listing: RemoteDirListing?
    @State private var isLoading: Bool = false
    @State private var statusText: String?
    @State private var showImporter: Bool = false
    @State private var showPhotos = false
    @State private var selectedPhotoItems: [PhotosPickerItem] = []
    @State private var isUploading: Bool = false
    @State private var uploadProgress: Double = 0
    @State private var uploadLabel: String = ""
    @State private var exportedURL: URL?
    @State private var showExporter: Bool = false

    var body: some View {
        if page {
            content
                .photosPicker(isPresented: $showPhotos, selection: $selectedPhotoItems, maxSelectionCount: 10, matching: .images)
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Menu {
                            Button { showPhotos = true } label: { Label(mobileActionLabel("照片", "Photos"), systemImage: "photo") }
                            Button { showImporter = true } label: { Label(mobileActionLabel("文件", "Files"), systemImage: "doc") }
                        } label: { Image(systemName: "square.and.arrow.up") }
                        .disabled(isUploading)
                        .accessibilityLabel(mobileActionLabel("上传", "Upload"))
                    }
                }
        } else {
            NavigationStack {
                content
                .navigationTitle(mobileActionLabel("文件传输 · \(hostName)", "Files · \(hostName)"))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(mobileActionLabel("完成", "Done")) { dismiss() }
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
            }
        }
    }

    private var content: some View {
        GeometryReader { geo in
            let dirBar = ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    dirChip(mobileActionLabel("桌面", "Desktop"), path: "::desktop")
                    dirChip(mobileActionLabel("下载", "Downloads"), path: "::downloads")
                    dirChip(mobileActionLabel("文档", "Documents"), path: "::documents")
                    dirChip(mobileActionLabel("主目录", "Home"), path: "::home")
                    if let parent = listing?.parent_dir {
                        Button {
                            Task { await loadDir(parent) }
                        } label: {
                            Label(mobileActionLabel("上一级", "Up"), systemImage: "arrow.up.left")
                                .font(.caption.weight(.medium))
                        }
                        .mobileButton()
                        .controlSize(.small)
                    }
                }
                .padding(.horizontal, geo.size.height < 200 ? 0 : 16)
                .padding(.vertical, geo.size.height < 360 ? 6 : 10)
            }
            VStack(spacing: 0) {
            if geo.size.height >= 200 {
                // Quick directory shortcuts
                dirBar
                    .modifier(BarSurface(on: !page))
                    .dynamicTypeSize(geo.size.height < 360 ? ...DynamicTypeSize.large : (geo.size.height < 420 ? ...DynamicTypeSize.accessibility1 : ...DynamicTypeSize.accessibility5))
            }

            if !page && geo.size.height >= 340 && !typeSize.isAccessibilitySize {
                // Quick upload action bar (Photos Album + iOS Files)
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 10) {
                        PhotosPicker(
                            selection: $selectedPhotoItems,
                            maxSelectionCount: 10,
                            matching: .images
                        ) {
                            Label(mobileActionLabel("上传相册图片", "Upload photos"), systemImage: "photo.on.rectangle.angled")
                                .font(.caption.weight(.semibold))
                                .lineLimit(1)
                                .frame(maxWidth: .infinity)
                        }
                        .mobileButton(prominent: true)
                        .controlSize(.small)
                        .disabled(isUploading)

                        Button {
                            showImporter = true
                        } label: {
                            Label(mobileActionLabel("上传手机文件", "Upload files"), systemImage: "doc.badge.plus")
                                .font(.caption.weight(.semibold))
                                .lineLimit(1)
                                .frame(maxWidth: .infinity)
                        }
                        .mobileButton()
                        .controlSize(.small)
                        .disabled(isUploading)
                    }
                    VStack(spacing: 8) {
                        PhotosPicker(
                            selection: $selectedPhotoItems,
                            maxSelectionCount: 10,
                            matching: .images
                        ) {
                            Label(mobileActionLabel("上传相册图片", "Upload photos"), systemImage: "photo.on.rectangle.angled")
                                .font(.caption.weight(.semibold))
                                .lineLimit(2)
                                .frame(maxWidth: .infinity)
                        }
                        .mobileButton(prominent: true)
                        .controlSize(.small)
                        .disabled(isUploading)

                        Button {
                            showImporter = true
                        } label: {
                            Label(mobileActionLabel("上传手机文件", "Upload files"), systemImage: "doc.badge.plus")
                                .font(.caption.weight(.semibold))
                                .lineLimit(2)
                                .frame(maxWidth: .infinity)
                        }
                        .mobileButton()
                        .controlSize(.small)
                        .disabled(isUploading)
                    }
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
                .remoteSurface(RoundedRectangle(cornerRadius: Corner.medium, style: .continuous))
            }

            if isUploading && geo.size.height >= 260 {
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        ProgressView()
                            .controlSize(.mini)
                        Text(uploadLabel)
                            .font(.caption.weight(.medium))
                            .lineLimit(1)
                        Spacer()
                        Text("\(Int(uploadProgress * 100))%")
                            .font(.system(.caption, design: .monospaced))
                            .foregroundColor(.secondary)
                    }
                    ProgressView(value: uploadProgress)
                        .tint(.accentColor)
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
                .background(Color.accentColor.opacity(0.08))
                .dynamicTypeSize(geo.size.height < 360 ? ...DynamicTypeSize.large : (geo.size.height < 420 ? ...DynamicTypeSize.accessibility1 : ...DynamicTypeSize.accessibility5))
            }

            if let cur = listing?.current_dir, geo.size.height >= 360 {
                HStack {
                    Text(cur)
                        .font(.system(.caption, design: .monospaced))
                        .foregroundColor(.secondary)
                        .lineLimit(1)
                        .truncationMode(.head)
                    Spacer()
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 6)
                .dynamicTypeSize(geo.size.height < 420 ? ...DynamicTypeSize.accessibility1 : ...DynamicTypeSize.accessibility5)
            }

            if isLoading {
                Spacer()
                ProgressView(mobileActionLabel("正在读取文件夹…", "Loading…"))
                Spacer()
            } else {
                List {
                    if geo.size.height < 200 {
                        Section {
                            dirBar
                                .dynamicTypeSize(...DynamicTypeSize.large)
                                .listRowInsets(EdgeInsets(top: 2, leading: 12, bottom: 2, trailing: 12))
                        }
                    }
                    if isUploading && geo.size.height < 260 {
                        Section {
                            VStack(alignment: .leading, spacing: 6) {
                                HStack {
                                    ProgressView()
                                        .controlSize(.mini)
                                    Text(uploadLabel)
                                        .font(.caption.weight(.medium))
                                        .lineLimit(1)
                                    Spacer()
                                    Text("\(Int(uploadProgress * 100))%")
                                        .font(.system(.caption, design: .monospaced))
                                        .foregroundColor(.secondary)
                                }
                                ProgressView(value: uploadProgress)
                                    .tint(.accentColor)
                            }
                            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
                        }
                    }
                    if let cur = listing?.current_dir, geo.size.height < 360 {
                        Section {
                            Text(cur)
                                .font(.system(.caption, design: .monospaced))
                                .foregroundColor(.secondary)
                                .lineLimit(2)
                        }
                    }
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
                                        .font(.caption)
                                        .foregroundColor(.secondary)
                                }
                                Spacer()
                                Image(systemName: entry.is_dir ? "chevron.right" : "arrow.down.circle")
                                    .font(.caption)
                                    .foregroundColor(.secondary)
                            }
                        }
                    }
                    if let statusText, geo.size.height < 360 {
                        Section {
                            Text(statusText)
                                .font(.caption)
                                .foregroundColor(.secondary)
                        }
                    }
                }
                .listStyle(.insetGrouped)
                .dynamicTypeSize(geo.size.height < 200 ? ...DynamicTypeSize.accessibility3 : ...DynamicTypeSize.accessibility5)
            }

            if let statusText, geo.size.height >= 360 {
                Text(statusText)
                    .font(.caption)
                    .foregroundColor(.secondary)
                    .lineLimit(geo.size.height < 420 ? 2 : nil)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 8)
                    .dynamicTypeSize(geo.size.height < 420 ? ...DynamicTypeSize.accessibility1 : ...DynamicTypeSize.accessibility5)
            }
        }
        .task {
            await loadDir(currentPath)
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
        .font(.caption.weight(.medium))
        .mobileButton()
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
            uploadLabel = mobileActionLabel("正在读取相册图片 (\(seq)/\(items.count))...", "Reading photo \(seq) of \(items.count)…")
            uploadProgress = Double(idx) / Double(items.count)
            do {
                guard let rawData = try await item.loadTransferable(type: Data.self), !rawData.isEmpty else {
                    statusText = mobileActionLabel("第 \(seq) 张图片无法读取", "Could not read photo \(seq)")
                    continue
                }
                let ext = inferPhotoExtension(item: item, data: rawData)
                let filename = "IMG_\(stamp)_\(seq).\(ext)"
                uploadLabel = mobileActionLabel("正在上传 \(filename) (\(seq)/\(items.count))...", "Uploading \(filename) (\(seq)/\(items.count))…")
                try await RustCoreBridge.uploadFile(
                    baseURL: baseURL,
                    trustToken: trustToken,
                    remoteDir: targetDir,
                    filename: filename,
                    data: rawData
                )
                succeeded += 1
                uploadProgress = Double(seq) / Double(items.count)
                statusText = mobileActionLabel("已上传 \(filename) (\(seq)/\(items.count))", "Uploaded \(filename) (\(seq)/\(items.count))")
            } catch {
                statusText = mobileActionLabel("上传图片失败: \(error.localizedDescription)", "Could not upload the photo: \(error.localizedDescription)")
            }
        }

        if succeeded > 0 {
            statusText = mobileActionLabel("已上传 \(succeeded) 张相册图片到当前目录", "Uploaded \(succeeded) photos to this folder")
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
                uploadLabel = mobileActionLabel("正在上传 \(url.lastPathComponent) (\(seq)/\(urls.count))...", "Uploading \(url.lastPathComponent) (\(seq)/\(urls.count))…")
                uploadProgress = Double(idx) / Double(urls.count)
                statusText = mobileActionLabel("正在上传 \(url.lastPathComponent)...", "Uploading \(url.lastPathComponent)…")
                try await RustCoreBridge.uploadFile(
                    baseURL: baseURL,
                    trustToken: trustToken,
                    remoteDir: targetDir,
                    filename: url.lastPathComponent,
                    data: data
                )
                succeeded += 1
                uploadProgress = Double(seq) / Double(urls.count)
                statusText = mobileActionLabel("已上传 \(url.lastPathComponent)", "Uploaded \(url.lastPathComponent)")
            } catch {
                statusText = mobileActionLabel("上传失败: \(error.localizedDescription)", "Upload failed: \(error.localizedDescription)")
            }
        }
        if succeeded > 0 {
            statusText = mobileActionLabel("已上传 \(succeeded) 个文件", "Uploaded \(succeeded) files")
            await loadDir(targetDir)
        }
    }

    private func download(_ entry: RemoteFileEntry) async {
        do {
            statusText = mobileActionLabel("正在下载 \(entry.name)…", "Downloading \(entry.name)…")
            let data = try await RustCoreBridge.downloadFile(
                baseURL: baseURL,
                trustToken: trustToken,
                remotePath: entry.path
            )
            let tmp = FileManager.default.temporaryDirectory.appendingPathComponent(entry.name)
            try data.write(to: tmp)
            exportedURL = tmp
            showExporter = true
            statusText = mobileActionLabel("已下载 \(entry.name) (\(entry.formattedSize))", "Downloaded \(entry.name) (\(entry.formattedSize))")
        } catch {
            statusText = mobileActionLabel("下载失败: \(error.localizedDescription)", "Download failed: \(error.localizedDescription)")
        }
    }
}

private struct BarSurface: ViewModifier {
    let on: Bool
    func body(content: Content) -> some View {
        if on { content.remoteSurface(RoundedRectangle(cornerRadius: Corner.medium, style: .continuous)) } else { content }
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
extension ClipboardPayloadItem {
    var png: Data? { png_base64.flatMap { Data(base64Encoded: $0) } }

    /// With `localOnly`, the content does not travel on to the user's other Apple devices,
    /// where it could replace what they just copied.
    func putOnPasteboard(localOnly: Bool = false) -> Bool {
        let item: [String: Any]
        if kind == "text", let text {
            item = [UTType.utf8PlainText.identifier: text]
        } else if kind == "image", let png {
            item = [UTType.png.identifier: png]
        } else {
            return false
        }
        UIPasteboard.general.setItems([item], options: [.localOnly: localOnly])
        return true
    }
}

struct ClipboardSyncSheet: View {
    let hostName: String
    let baseURL: String
    let trustToken: String
    var coreGeneration: UInt64? = nil
    var sessionReady = true

    @Environment(\.dismiss) private var dismiss
    @Environment(\.verticalSizeClass) private var verticalSizeClass
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var composeText: String = ""
    @State private var history: [ClipHistoryRecord] = []
    @State private var statusText: String?
    @State private var busy = false

    var body: some View {
        NavigationStack {
            List {
                Section(mobileActionLabel("剪贴板", "Clipboard")) {
                    if !sessionReady {
                        Text(mobileActionLabel("等待连接…", "Waiting for the connection…")).font(.caption)
                    } else if busy {
                        ProgressView(mobileActionLabel("正在同步…", "Syncing…"))
                    }
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: 10) {
                            Button {
                                Task { await pushFromPasteboard() }
                            } label: {
                                Label(mobileActionLabel("发送到电脑", "Send to computer"), systemImage: "arrow.up.doc")
                                    .font(.caption.weight(.medium))
                                    .lineLimit(1)
                                    .frame(maxWidth: .infinity)
                            }
                            .mobileButton(prominent: true)
                            .controlSize(.small)

                            Button {
                                Task { await pullFromHost() }
                            } label: {
                                Label(mobileActionLabel("复制电脑的剪贴板", "Copy from computer"), systemImage: "arrow.down.doc")
                                    .font(.caption.weight(.medium))
                                    .lineLimit(1)
                                    .frame(maxWidth: .infinity)
                            }
                            .mobileButton()
                            .controlSize(.small)
                        }
                        VStack(spacing: 8) {
                            Button {
                                Task { await pushFromPasteboard() }
                            } label: {
                                Label(mobileActionLabel("发送到电脑", "Send to computer"), systemImage: "arrow.up.doc")
                                    .font(.caption.weight(.medium))
                                    .frame(maxWidth: .infinity)
                            }
                            .mobileButton(prominent: true)
                            .controlSize(.small)

                            Button {
                                Task { await pullFromHost() }
                            } label: {
                                Label(mobileActionLabel("复制电脑的剪贴板", "Copy from computer"), systemImage: "arrow.down.doc")
                                    .font(.caption.weight(.medium))
                                    .frame(maxWidth: .infinity)
                            }
                            .mobileButton()
                            .controlSize(.small)
                        }
                    }
                    .padding(.vertical, 4)

                    HStack {
                        TextField(mobileActionLabel("输入要发送的文字…", "Type text to send…"), text: $composeText)
                        Button(mobileActionLabel("发送", "Send")) {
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

                Section(mobileActionLabel("这次连接的记录", "This connection")) {
                    if history.isEmpty {
                        Text(mobileActionLabel("还没有记录", "Nothing yet"))
                            .font(.caption)
                            .foregroundColor(.secondary)
                    } else {
                        ForEach(history) { item in
                            VStack(alignment: .leading, spacing: 4) {
                                HStack {
                                    Text(item.direction)
                                        .font(.caption.weight(.semibold))
                                        .foregroundColor(.accentColor)
                                    Spacer()
                                    Text(item.timeString)
                                        .font(.caption)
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
            .navigationTitle(mobileActionLabel("剪贴板 · \(hostName)", "Clipboard · \(hostName)"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(mobileActionLabel("完成", "Done")) { dismiss() }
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
                record(dir: mobileActionLabel("手机 → 电脑", "Phone → Computer"), kind: "image", preview: mobileActionLabel("[图片 · \(png.count / 1024) KB]", "[Image · \(png.count / 1024) KB]"))
                statusText = mobileActionLabel("图片已发送到电脑", "Image sent to the computer")
            } catch {
                statusText = error.localizedDescription
            }
            return
        }
        statusText = mobileActionLabel("这台设备的剪贴板是空的", "This clipboard is empty")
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
            record(dir: mobileActionLabel("手机 → 电脑", "Phone → Computer"), kind: "text", preview: txt)
            statusText = mobileActionLabel("文字已发送到电脑", "Text sent to the computer")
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
                statusText = mobileActionLabel("电脑的剪贴板没有新内容", "Nothing new on the computer")
                return
            }
            guard payload.putOnPasteboard() else {
                statusText = mobileActionLabel("不支持电脑剪贴板里的这种内容", "This clipboard content is not supported")
                return
            }
            if let txt = payload.text {
                record(dir: mobileActionLabel("电脑 → 手机", "Computer → Phone"), kind: "text", preview: txt)
                statusText = mobileActionLabel("文字已复制到这台设备", "Text copied to this device")
            } else {
                let data = payload.png ?? Data()
                record(dir: mobileActionLabel("电脑 → 手机", "Computer → Phone"), kind: "image", preview: mobileActionLabel("[截图 · \(data.count / 1024) KB]", "[Image · \(data.count / 1024) KB]"))
                statusText = mobileActionLabel("图片已复制到这台设备", "Image copied to this device")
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
