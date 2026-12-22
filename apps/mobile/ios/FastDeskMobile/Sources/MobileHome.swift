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
    @AppStorage("remote.quality") private var quality = StreamPreset.balanced.rawValue
    var body: some View {
        VStack(alignment: .leading, spacing: compact ? 4 : 12) {
            Divider().padding(.bottom, 2)
            if !compact {
                Text(mobileActionLabel("常用设置", "Quick settings")).font(.headline).padding(.leading, 4)
            }
            VStack(spacing: 0) {
                Menu {
                    Picker(mobileActionLabel("操作方式", "Input mode"), selection: $touch) {
                        ForEach(TouchControlMode.allCases, id: \.rawValue) { mode in Text(mode.title).tag(mode.rawValue) }
                    }
                } label: {
                    preference("hand.point.up.left", mobileActionLabel("操作方式", "Input mode"),
                               (TouchControlMode(rawValue: touch) ?? .directTouch).title)
                }
                Divider()
                Menu {
                    Picker(mobileActionLabel("画质预设", "Video quality"), selection: $quality) {
                        ForEach(StreamPreset.allCases) { preset in Text(preset.title).tag(preset.rawValue) }
                    }
                } label: {
                    preference("slider.horizontal.3", mobileActionLabel("画质预设", "Video quality"),
                               (StreamPreset(rawValue: quality) ?? .balanced).title)
                }
            }
            .padding(.horizontal, 4)
        }
    }

    private func preference(_ symbol: String, _ label: String, _ value: String) -> some View {
        HStack(spacing: 10) {
            Image(systemName: symbol).foregroundStyle(Color.accentColor).frame(width: 24)
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    Text(label).foregroundStyle(Color.primary).fixedSize()
                    Spacer(minLength: 4)
                    Text(value).foregroundStyle(Color.secondary).fixedSize()
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(label).foregroundStyle(Color.primary)
                    Text(value).foregroundStyle(Color.secondary)
                }.frame(maxWidth: .infinity, alignment: .leading)
            }
            Image(systemName: "chevron.up.chevron.down").font(.caption).foregroundStyle(Color.secondary)
        }
        .font(.body)
        .frame(minHeight: compact ? 46 : 54)
        .contentShape(Rectangle())
    }
}
