import SwiftUI

struct HomeMark: View {
    let size: CGFloat
    var body: some View {
        Image("FastDeskMark").resizable().scaledToFit()
            .frame(width: size, height: size)
            .clipShape(RoundedRectangle(cornerRadius: size * 0.24, style: .continuous))
            .accessibilityHidden(true)
    }
}

struct UpdateAction: View {
    @Environment(\.openURL) private var openURL
    @State private var busy = false
    @State private var result = ""
    @State private var showing = false
    private struct Release: Decodable { let version: String }
    private let releases = URL(string: "https://github.com/PineappleEater/FastDesk/releases/latest")!

    var body: some View {
        Button {
            busy = true
            Task {
                defer { busy = false; showing = true }
                do {
                    let url = releases.appendingPathComponent("download/latest.json")
                    let (data, response) = try await URLSession.shared.data(for:
                        URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 12))
                    guard (response as? HTTPURLResponse)?.statusCode == 200, data.count <= 65536 else {
                        throw URLError(.badServerResponse)
                    }
                    let version = try JSONDecoder().decode(Release.self, from: data).version
                    let current = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? ""
                    guard version.range(of: #"^[0-9]+\.[0-9]+\.[0-9]+$"#, options: .regularExpression) != nil else {
                        throw URLError(.cannotParseResponse)
                    }
                    result = version.compare(current, options: .numeric) == .orderedDescending
                        ? mobileActionLabel("最新版本 \(version)，当前版本 \(current)。", "FastDesk \(version) is available. You have \(current).")
                        : mobileActionLabel("FastDesk \(current) 已是最新版本。", "FastDesk \(current) is up to date.")
                } catch {
                    result = mobileActionLabel("暂时无法检查更新，可打开发布页查看。", "Unable to check for updates. Open the release page to try again.")
                }
            }
        } label: {
            if busy { ProgressView() } else { Image(systemName: "arrow.up.circle") }
        }
        .accessibilityLabel(mobileActionLabel("检查更新", "Check for updates"))
        .disabled(busy)
        .alert(mobileActionLabel("检查更新", "Check for updates"), isPresented: $showing) {
            Button(mobileActionLabel("查看发布页", "View releases")) { openURL(releases) }
            Button(mobileActionLabel("好", "OK"), role: .cancel) {}
        } message: { Text(result) }
    }
}

struct HomePreferences: View {
    var compact = false
    @AppStorage("remote.touch.layout") private var touch = TouchControlMode.directTouch.rawValue
    @AppStorage("remote.fitWindow") private var fitWindow = false
    @AppStorage("remote.quality") private var quality = StreamPreset.balanced.rawValue
    @Environment(\.dynamicTypeSize) private var typeSize

    private var currentPreset: StreamPreset { StreamPreset(rawValue: quality) ?? .balanced }

    var body: some View {
        VStack(alignment: .leading, spacing: compact ? 6 : 12) {
            Divider()
            if typeSize.isAccessibilitySize || typeSize >= .xxLarge {
                Picker(mobileActionLabel("操作方式", "Input mode"), selection: $touch) {
                    ForEach(TouchControlMode.allCases, id: \.rawValue) { mode in
                        Text(mode.title).tag(mode.rawValue)
                    }
                }
                .pickerStyle(.menu)
                .frame(minHeight: 44)
            } else {
                VStack(alignment: .leading, spacing: 4) {
                    Text(mobileActionLabel("操作方式", "Input mode"))
                        .font(.subheadline.weight(.semibold))
                    Picker(mobileActionLabel("操作方式", "Input mode"), selection: $touch) {
                        ForEach(TouchControlMode.allCases, id: \.rawValue) { mode in
                            Text(mobileActionLabel(mode.title, mode.shortTitle))
                                .accessibilityLabel(mode.title).tag(mode.rawValue)
                        }
                    }
                    .pickerStyle(.segmented)
                    .frame(minHeight: 44)
                }
            }
            Menu {
                Picker(mobileActionLabel("画质预设", "Video quality"), selection: $quality) {
                    ForEach(StreamPreset.allCases) { preset in
                        Text(preset.title).tag(preset.rawValue)
                    }
                }
            } label: {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 12) {
                        qualityLabel.fixedSize()
                        Spacer(minLength: 0)
                        presetValue.fixedSize()
                    }
                    VStack(alignment: .leading, spacing: 6) {
                        qualityLabel
                        presetValue
                    }.frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            Toggle(mobileActionLabel("虚拟屏适应窗口", "Fit virtual display to window"), isOn: $fitWindow)
                .font(.subheadline)
                .frame(minHeight: 44)
            ScrollSpeedRow().font(.subheadline)
        }
        .padding(.horizontal, 4)
    }

    private var qualityLabel: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(mobileActionLabel("画质预设", "Video quality"))
                .font(.subheadline.weight(.semibold))
            let resolution = currentPreset.resolution
            Text(verbatim: fitWindow
                 ? mobileActionLabel("自适应", "Adaptive") + " · \(currentPreset.defaultFps) Hz"
                 : "\(resolution.width) × \(resolution.height) · \(currentPreset.defaultFps) Hz")
                .font(.caption.monospacedDigit())
                .foregroundStyle(.secondary)
        }
    }

    private var presetValue: some View {
        HStack(spacing: 6) {
            Text(currentPreset.title)
            Image(systemName: "chevron.up.chevron.down").font(.caption)
        }
        .font(.subheadline).foregroundStyle(Color.accentColor)
    }
}
