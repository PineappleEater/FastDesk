import SwiftUI
import UIKit

enum RemoteTutorial {
    static let completedKey = "remote.tutorial.completed"
}

private struct CurvedArrowShape: Shape {
    let from: CGPoint
    let to: CGPoint
    let bend: CGFloat

    static func controlPoint(from: CGPoint, to: CGPoint, bend: CGFloat) -> CGPoint {
        let dx = to.x - from.x
        let dy = to.y - from.y
        let len = max(1, hypot(dx, dy))
        let nx = -dy / len
        let ny = dx / len
        return CGPoint(
            x: (from.x + to.x) * 0.5 + nx * bend,
            y: (from.y + to.y) * 0.5 + ny * bend
        )
    }

    func path(in rect: CGRect) -> Path {
        var path = Path()
        let control = Self.controlPoint(from: from, to: to, bend: bend)
        path.move(to: from)
        path.addQuadCurve(to: to, control: control)
        return path
    }
}

private struct ArrowheadShape: Shape {
    let control: CGPoint
    let tip: CGPoint
    let armLength: CGFloat

    func path(in rect: CGRect) -> Path {
        let dx = tip.x - control.x
        let dy = tip.y - control.y
        let angle = atan2(dy, dx)
        let spread: CGFloat = 0.52
        let p1 = CGPoint(
            x: tip.x - armLength * cos(angle - spread),
            y: tip.y - armLength * sin(angle - spread)
        )
        let p2 = CGPoint(
            x: tip.x - armLength * cos(angle + spread),
            y: tip.y - armLength * sin(angle + spread)
        )
        var path = Path()
        path.move(to: p1)
        path.addLine(to: tip)
        path.addLine(to: p2)
        return path
    }
}

private struct CurvedArrowView: View {
    let from: CGPoint
    let to: CGPoint
    let bend: CGFloat
    var color: Color = Color(red: 0.44, green: 0.78, blue: 1.0)
    var progress: CGFloat = 1
    var pulse: Bool = false

    var body: some View {
        let control = CurvedArrowShape.controlPoint(from: from, to: to, bend: bend)
        ZStack {
            CurvedArrowShape(from: from, to: to, bend: bend)
                .trim(from: 0, to: progress)
                .stroke(
                    color.opacity(0.32),
                    style: StrokeStyle(lineWidth: 7, lineCap: .round, lineJoin: .round)
                )
            CurvedArrowShape(from: from, to: to, bend: bend)
                .trim(from: 0, to: progress)
                .stroke(
                    color,
                    style: StrokeStyle(lineWidth: 2.6, lineCap: .round, lineJoin: .round)
                )
            if progress > 0.78 {
                ArrowheadShape(control: control, tip: to, armLength: 11)
                    .stroke(
                        color,
                        style: StrokeStyle(lineWidth: 2.6, lineCap: .round, lineJoin: .round)
                    )
                    .opacity(min(1, Double((progress - 0.78) / 0.22)))
            }
            Circle()
                .strokeBorder(color.opacity(pulse ? 0.85 : 0.35), lineWidth: 1.8)
                .frame(width: pulse ? 24 : 14, height: pulse ? 24 : 14)
                .position(to)
                .opacity(progress > 0.65 ? 1 : 0)
            Circle()
                .fill(color)
                .frame(width: 6, height: 6)
                .position(to)
                .opacity(progress > 0.65 ? 1 : 0)
        }
        .allowsHitTesting(false)
    }
}

private struct SpotlightBox: View {
    let rect: CGRect
    var color: Color = Color(red: 0.44, green: 0.78, blue: 1.0)
    var cornerRadius: CGFloat = 12

    var body: some View {
        RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
            .fill(color.opacity(0.14))
            .overlay(
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .strokeBorder(color.opacity(0.85), lineWidth: 2)
            )
            .shadow(color: color.opacity(0.45), radius: 10)
            .frame(width: max(8, rect.width), height: max(8, rect.height))
            .position(x: rect.midX, y: rect.midY)
            .allowsHitTesting(false)
    }
}

/// Visual first-time tutorial with animated curved arrows and gesture diagrams.
/// Works both directly over a live remote session (`liveDock != nil`) and as a standalone
/// stylized phone/tablet showcase launched from Home Settings (`liveDock == nil`).
struct RemoteTutorialOverlay: View {
    let liveDock: DockLayout?
    let liveSize: CGSize
    let landscape: Bool
    let onFinish: () -> Void

    @State private var step = 0
    @State private var arrowProgress: CGFloat = 0
    @State private var pulse = false
    @State private var scrollOffset: CGFloat = -1
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private let totalSteps = 4
    private var isPad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    var body: some View {
        GeometryReader { proxy in
            let bounds = proxy.size
            let useLive = liveDock != nil && liveSize.width > 1 && liveSize.height > 1
            ZStack {
                if useLive, let dock = liveDock {
                    Color.black.opacity(0.64).ignoresSafeArea()
                    liveAnnotations(dock: dock, size: liveSize)
                } else {
                    LinearGradient(
                        colors: [
                            Color(red: 0.06, green: 0.09, blue: 0.14),
                            Color(red: 0.08, green: 0.12, blue: 0.20)
                        ],
                        startPoint: .topLeading,
                        endPoint: .bottomTrailing
                    )
                    .ignoresSafeArea()
                    previewStage(in: bounds)
                }

                VStack(spacing: 0) {
                    topBar
                        .padding(.horizontal, max(16, proxy.safeAreaInsets.leading + 12))
                        .padding(.top, max(12, proxy.safeAreaInsets.top + 6))
                    Spacer()
                    if step == 3 {
                        gestureCardsGrid
                            .padding(.horizontal, 18)
                            .padding(.bottom, 12)
                    }
                    bottomCard
                        .padding(.horizontal, 18)
                        .padding(.bottom, max(14, proxy.safeAreaInsets.bottom + 8))
                }
            }
        }
        .statusBarHidden(liveDock != nil)
        .onAppear {
            triggerStepAnimation()
            if !reduceMotion {
                withAnimation(.easeInOut(duration: 1.05).repeatForever(autoreverses: true)) {
                    pulse = true
                }
                withAnimation(.easeInOut(duration: 1.25).repeatForever(autoreverses: true)) {
                    scrollOffset = 1
                }
            } else {
                scrollOffset = 0
            }
        }
        .onChange(of: step) { _ in
            triggerStepAnimation()
        }
        .accessibilityElement(children: .contain)
    }

    private func triggerStepAnimation() {
        if reduceMotion {
            arrowProgress = 1
            return
        }
        arrowProgress = 0
        withAnimation(.easeOut(duration: 0.48).delay(0.05)) {
            arrowProgress = 1
        }
    }

    // MARK: - Chrome

    private var topBar: some View {
        HStack {
            HStack(spacing: 6) {
                ForEach(0..<totalSteps, id: \.self) { idx in
                    Capsule()
                        .fill(idx == step ? Color(red: 0.44, green: 0.78, blue: 1.0) : Color.white.opacity(0.28))
                        .frame(width: idx == step ? 22 : 7, height: 7)
                        .animation(.easeOut(duration: 0.2), value: step)
                }
            }
            .accessibilityLabel(mobileActionLabel("第 \(step + 1) 步，共 \(totalSteps) 步", "Step \(step + 1) of \(totalSteps)"))
            Spacer()
            Button(action: onFinish) {
                Text(mobileActionLabel("跳过", "Skip"))
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Color.white)
                    .padding(.horizontal, 16)
                    .frame(minHeight: 38)
                    .background(Color.white.opacity(0.16), in: Capsule())
                    .overlay(Capsule().strokeBorder(Color.white.opacity(0.25), lineWidth: 1))
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("tutorial.skip")
        }
    }

    private var bottomCard: some View {
        let info = stepContent(step)
        return VStack(alignment: .leading, spacing: 10) {
            Text(info.title)
                .font(.headline.weight(.semibold))
                .foregroundStyle(Color.white)
            Text(info.detail)
                .font(.subheadline)
                .foregroundStyle(Color.white.opacity(0.86))
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 10) {
                if step > 0 {
                    Button {
                        withAnimation(.easeOut(duration: 0.22)) { step -= 1 }
                    } label: {
                        Text(mobileActionLabel("上一步", "Back"))
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(Color.white)
                            .padding(.horizontal, 18)
                            .frame(minHeight: 42)
                            .background(Color.white.opacity(0.14), in: Capsule())
                    }
                    .buttonStyle(.plain)
                }
                Spacer()
                Button {
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    if step + 1 < totalSteps {
                        withAnimation(.easeOut(duration: 0.22)) { step += 1 }
                    } else {
                        onFinish()
                    }
                } label: {
                    Text(step + 1 < totalSteps
                         ? mobileActionLabel("下一步", "Next")
                         : mobileActionLabel("开始使用", "Get started"))
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(Color(red: 0.05, green: 0.12, blue: 0.24))
                        .padding(.horizontal, 22)
                        .frame(minHeight: 42)
                        .background(Color(red: 0.52, green: 0.82, blue: 1.0), in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier(step + 1 < totalSteps ? "tutorial.next" : "tutorial.done")
            }
            .padding(.top, 2)
        }
        .padding(16)
        .frame(maxWidth: 460)
        .background(
            RoundedRectangle(cornerRadius: Corner.large, style: .continuous)
                .fill(Color(red: 0.10, green: 0.13, blue: 0.19).opacity(0.92))
        )
        .overlay(
            RoundedRectangle(cornerRadius: Corner.large, style: .continuous)
                .strokeBorder(Color.white.opacity(0.16), lineWidth: 1)
        )
        .shadow(color: .black.opacity(0.32), radius: 18, y: 8)
    }

    private func stepContent(_ index: Int) -> (title: String, detail: String) {
        switch index {
        case 0:
            if liveDock != nil && !landscape {
                return (
                    mobileActionLabel("画面触控与触控板", "Direct touch & trackpad"),
                    mobileActionLabel(
                        "轻点屏幕点击，单指滑动滚页；切到横屏「全屏触控板」后，左上角是左键、左下角是右键，右侧边缘上下惯性滚动。",
                        "Tap to click and slide one finger to scroll. In landscape Full Trackpad mode, upper-left is left click, lower-left is right click, and the right bezel scrolls smoothly."
                    )
                )
            }
            return (
                mobileActionLabel("横屏侧边键与惯性滚轮", "Edge mouse keys & scroll bezel"),
                mobileActionLabel(
                    "横屏时左侧上半区是左键、下半区是右键，按下即触发；右侧边缘上下滑动就像电脑双指滚轮一样带惯性。",
                    "In landscape, upper-left bezel is left click and lower-left bezel is right click, firing on press. Slide the right bezel up and down with trackpad-style inertia."
                )
            )
        case 1:
            if liveDock != nil && !landscape {
                return (
                    mobileActionLabel("底部快捷栏", "Quick control dock"),
                    mobileActionLabel(
                        "依次是：显示设置、旋转横屏、控制中心（切线路与麦克风）、操作模式（切换触控板）、键盘。",
                        "Display settings, rotate to landscape, Control Center (routes & mic), Input modes (trackpad), and Keyboard."
                    )
                )
            }
            return (
                mobileActionLabel("悬浮球与快捷栏", "Floating orb & quick dock"),
                mobileActionLabel(
                    "轻点悬浮球原地展开或收起五项功能栏；按住拖动会自动磁吸到任意边缘，避开灵动岛与画面。",
                    "Tap the floating orb to expand or collapse the 5-button toolbar in place. Drag to snap magnetically to any edge without blocking the desktop."
                )
            )
        case 2:
            return (
                mobileActionLabel("一键切换全部显示器", "All displays at a glance"),
                mobileActionLabel(
                    "多屏电脑点击边角「全部显示器」按钮即可看到真实排列比例并秒切；横屏时点击同一位置就能直接关闭。",
                    "Tap the corner All Displays button to view the real monitor layout and switch instantly. In landscape, tap the same spot again to close."
                )
            )
        default:
            let extra = isPad
                ? mobileActionLabel("iPad 也支持妙控键盘触控板与蓝牙鼠标悬停、滚轮和右键。", "iPad also supports Magic Keyboard trackpad and Bluetooth mouse hover, scroll, and right click.")
                : mobileActionLabel("随时可在「主页设置 → 通用 → 使用教程」重新打开本引导。", "Replay this guide anytime in Home Settings → General → Tutorial.")
            return (
                mobileActionLabel("常用多指手势", "Essential gestures"),
                extra
            )
        }
    }

    // MARK: - Live Overlay Arrows

    @ViewBuilder
    private func liveAnnotations(dock: DockLayout, size: CGSize) -> some View {
        let w = size.width
        let h = size.height
        let cardTopY = max(140, h - (landscape ? 175 : 220))
        let cyan = Color(red: 0.44, green: 0.78, blue: 1.0)
        let amber = Color(red: 1.0, green: 0.76, blue: 0.34)
        let mint = Color(red: 0.44, green: 0.90, blue: 0.68)

        ZStack {
            if step == 0 {
                if landscape {
                    let bezelW = max(44, dock.leftBezel)
                    let leftTop = dock.leftKey ?? CGRect(x: 0, y: 0, width: bezelW, height: h * 0.5)
                    let leftBot = dock.rightKey ?? CGRect(x: 0, y: h * 0.5, width: bezelW, height: h * 0.5)
                    let rightStrip = dock.rightScroll ?? CGRect(x: w - bezelW, y: 0, width: bezelW, height: h)
                    SpotlightBox(rect: leftTop, color: cyan, cornerRadius: 10)
                    SpotlightBox(rect: leftBot, color: amber, cornerRadius: 10)
                    SpotlightBox(rect: rightStrip, color: mint, cornerRadius: 10)

                    tagPill(mobileActionLabel("左键", "Left"), color: cyan)
                        .position(x: min(w * 0.34, leftTop.maxX + 92), y: max(68, leftTop.midY - 12))
                    CurvedArrowView(
                        from: CGPoint(x: min(w * 0.34, leftTop.maxX + 66), y: max(68, leftTop.midY - 12)),
                        to: CGPoint(x: leftTop.midX + 6, y: leftTop.midY),
                        bend: -24,
                        color: cyan,
                        progress: arrowProgress,
                        pulse: pulse
                    )

                    tagPill(mobileActionLabel("右键", "Right"), color: amber)
                        .position(x: min(w * 0.34, leftBot.maxX + 92), y: min(h * 0.62, leftBot.midY - 24))
                    CurvedArrowView(
                        from: CGPoint(x: min(w * 0.34, leftBot.maxX + 66), y: min(h * 0.62, leftBot.midY - 24)),
                        to: CGPoint(x: leftBot.midX + 6, y: min(h - 32, leftBot.midY)),
                        bend: 26,
                        color: amber,
                        progress: arrowProgress,
                        pulse: pulse
                    )

                    tagPill(mobileActionLabel("惯性滚动", "Inertia scroll"), color: mint)
                        .position(x: max(w * 0.66, rightStrip.minX - 104), y: h * 0.42)
                    CurvedArrowView(
                        from: CGPoint(x: max(w * 0.66, rightStrip.minX - 60), y: h * 0.42),
                        to: CGPoint(x: rightStrip.midX - 4, y: h * 0.46),
                        bend: -26,
                        color: mint,
                        progress: arrowProgress,
                        pulse: pulse
                    )
                    scrollDemoDot(x: rightStrip.midX, midY: h * 0.48, span: min(90, h * 0.22), color: mint)
                } else {
                    SpotlightBox(rect: dock.canvas.insetBy(dx: 16, dy: 16), color: cyan, cornerRadius: 18)
                    CurvedArrowView(
                        from: CGPoint(x: w * 0.5, y: cardTopY),
                        to: CGPoint(x: w * 0.5, y: dock.canvas.midY),
                        bend: 48,
                        color: cyan,
                        progress: arrowProgress,
                        pulse: pulse
                    )
                }
            } else if step == 1 {
                if let fold = dock.fold {
                    SpotlightBox(rect: fold.insetBy(dx: -5, dy: -5), color: cyan, cornerRadius: 27)
                    let fromPt = CGPoint(x: w * 0.5, y: cardTopY - 12)
                    let toPt = CGPoint(x: fold.midX, y: fold.midY)
                    CurvedArrowView(
                        from: fromPt,
                        to: toPt,
                        bend: fold.midX < w * 0.5 ? -56 : 56,
                        color: cyan,
                        progress: arrowProgress,
                        pulse: pulse
                    )
                } else if let bar = dock.bar {
                    SpotlightBox(rect: bar.insetBy(dx: -4, dy: -4), color: cyan, cornerRadius: 28)
                    CurvedArrowView(
                        from: CGPoint(x: w * 0.30, y: cardTopY - 18),
                        to: CGPoint(x: bar.midX, y: bar.minY - 4),
                        bend: -46,
                        color: cyan,
                        progress: arrowProgress,
                        pulse: pulse
                    )
                }
            } else if step == 2 {
                let target = dock.allDisplays ?? CGRect(x: w - 58, y: 18, width: 44, height: 44)
                SpotlightBox(rect: target.insetBy(dx: -5, dy: -5), color: amber, cornerRadius: 27)
                CurvedArrowView(
                    from: CGPoint(x: w * 0.52, y: min(cardTopY - 10, h * 0.58)),
                    to: CGPoint(x: target.midX, y: target.midY + (target.midY < h * 0.5 ? 20 : -20)),
                    bend: target.midX > w * 0.5 ? 58 : -58,
                    color: amber,
                    progress: arrowProgress,
                    pulse: pulse
                )
            }
        }
        .allowsHitTesting(false)
    }

    // MARK: - Standalone Preview Stage (from Home Settings)

    private func previewStage(in bounds: CGSize) -> some View {
        let stageW = min(bounds.width - 36, isPad ? 520 : 420)
        let stageH = min(max(175, bounds.height * 0.34), isPad ? 300 : 220)
        let cyan = Color(red: 0.44, green: 0.78, blue: 1.0)
        let amber = Color(red: 1.0, green: 0.76, blue: 0.34)
        let mint = Color(red: 0.44, green: 0.90, blue: 0.68)

        return VStack {
            Spacer(minLength: 62)
            if step < 3 {
                ZStack {
                    // Stylized landscape device mock
                    let bezel: CGFloat = isPad ? 36 : 42
                    let frameRect = CGRect(x: 0, y: 0, width: stageW, height: stageH)
                    RoundedRectangle(cornerRadius: isPad ? 22 : 28, style: .continuous)
                        .fill(Color(red: 0.14, green: 0.16, blue: 0.21))
                        .overlay(
                            RoundedRectangle(cornerRadius: isPad ? 22 : 28, style: .continuous)
                                .strokeBorder(Color.white.opacity(0.24), lineWidth: 2)
                        )
                        .shadow(color: .black.opacity(0.45), radius: 22, y: 12)

                    // Inner desktop screen
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(
                            LinearGradient(
                                colors: [Color(red: 0.16, green: 0.28, blue: 0.46), Color(red: 0.12, green: 0.20, blue: 0.34)],
                                startPoint: .topLeading,
                                endPoint: .bottomTrailing
                            )
                        )
                        .frame(width: stageW - bezel * 2, height: stageH - 18)

                    // Mini window decoration inside desktop
                    VStack(spacing: 6) {
                        HStack(spacing: 4) {
                            Circle().fill(Color.red.opacity(0.7)).frame(width: 5, height: 5)
                            Circle().fill(Color.yellow.opacity(0.7)).frame(width: 5, height: 5)
                            Circle().fill(Color.green.opacity(0.7)).frame(width: 5, height: 5)
                            Spacer()
                        }
                        if step == 2 {
                            HStack(alignment: .center, spacing: 8) {
                                RoundedRectangle(cornerRadius: 4).fill(Color.white.opacity(0.26)).frame(width: 58, height: 38)
                                    .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(cyan, lineWidth: 1.5))
                                RoundedRectangle(cornerRadius: 4).fill(Color.white.opacity(0.18)).frame(width: 82, height: 48)
                                    .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(amber, lineWidth: 1.5))
                            }
                        } else {
                            RoundedRectangle(cornerRadius: 4).fill(Color.white.opacity(0.12)).frame(height: 10)
                            RoundedRectangle(cornerRadius: 4).fill(Color.white.opacity(0.08)).frame(height: 32)
                        }
                    }
                    .padding(10)
                    .frame(width: min(210, stageW - bezel * 2 - 36))
                    .background(Color.black.opacity(0.22), in: RoundedRectangle(cornerRadius: 10, style: .continuous))

                    // Mock orb (left edge upper pocket) & All Displays corner button (top right)
                    let orbCenter = CGPoint(x: bezel * 0.5, y: 34)
                    Circle()
                        .fill(Color.white.opacity(0.20))
                        .frame(width: 28, height: 28)
                        .overlay(Image(systemName: "switch.2").font(.system(size: 11, weight: .semibold)).foregroundStyle(.white))
                        .position(orbCenter)

                    let allCenter = CGPoint(x: stageW - bezel * 0.5, y: 34)
                    Circle()
                        .fill(Color.white.opacity(0.20))
                        .frame(width: 28, height: 28)
                        .overlay(Image(systemName: "rectangle.split.2x1").font(.system(size: 11, weight: .semibold)).foregroundStyle(.white))
                        .position(allCenter)

                    // Step-specific highlights & curved arrows inside the stage
                    if step == 0 {
                        let leftTop = CGRect(x: 4, y: 6, width: bezel - 6, height: frameRect.height * 0.5 - 8)
                        let leftBot = CGRect(x: 4, y: frameRect.height * 0.5 + 2, width: bezel - 6, height: frameRect.height * 0.5 - 8)
                        let rightStrip = CGRect(x: stageW - bezel + 2, y: 6, width: bezel - 6, height: stageH - 12)
                        SpotlightBox(rect: leftTop, color: cyan, cornerRadius: 14)
                        SpotlightBox(rect: leftBot, color: amber, cornerRadius: 14)
                        SpotlightBox(rect: rightStrip, color: mint, cornerRadius: 14)

                        tagPill(mobileActionLabel("左键", "Left"), color: cyan)
                            .position(x: stageW * 0.31, y: leftTop.midY)
                        CurvedArrowView(
                            from: CGPoint(x: stageW * 0.31 - 24, y: leftTop.midY),
                            to: CGPoint(x: leftTop.midX + 6, y: leftTop.midY),
                            bend: -18,
                            color: cyan,
                            progress: arrowProgress,
                            pulse: pulse
                        )

                        tagPill(mobileActionLabel("右键", "Right"), color: amber)
                            .position(x: stageW * 0.31, y: leftBot.midY)
                        CurvedArrowView(
                            from: CGPoint(x: stageW * 0.31 - 24, y: leftBot.midY),
                            to: CGPoint(x: leftBot.midX + 6, y: leftBot.midY),
                            bend: 18,
                            color: amber,
                            progress: arrowProgress,
                            pulse: pulse
                        )

                        tagPill(mobileActionLabel("惯性滚动", "Scroll"), color: mint)
                            .position(x: stageW * 0.69, y: stageH * 0.5)
                        CurvedArrowView(
                            from: CGPoint(x: stageW * 0.69 + 28, y: stageH * 0.5),
                            to: CGPoint(x: rightStrip.midX - 4, y: stageH * 0.5),
                            bend: -20,
                            color: mint,
                            progress: arrowProgress,
                            pulse: pulse
                        )
                        scrollDemoDot(x: rightStrip.midX, midY: stageH * 0.52, span: stageH * 0.25, color: mint)
                    } else if step == 1 {
                        SpotlightBox(rect: CGRect(x: orbCenter.x - 18, y: orbCenter.y - 18, width: 36, height: 36), color: cyan, cornerRadius: 18)
                        tagPill(mobileActionLabel("轻点展开 / 拖动吸附", "Tap or drag to snap"), color: cyan)
                            .position(x: stageW * 0.48, y: stageH * 0.70)
                        CurvedArrowView(
                            from: CGPoint(x: stageW * 0.42, y: stageH * 0.62),
                            to: CGPoint(x: orbCenter.x + 12, y: orbCenter.y + 12),
                            bend: -34,
                            color: cyan,
                            progress: arrowProgress,
                            pulse: pulse
                        )
                    } else if step == 2 {
                        SpotlightBox(rect: CGRect(x: allCenter.x - 18, y: allCenter.y - 18, width: 36, height: 36), color: amber, cornerRadius: 18)
                        tagPill(mobileActionLabel("打开 / 横屏同位置关闭", "Open / tap again to close"), color: amber)
                            .position(x: stageW * 0.50, y: stageH * 0.76)
                        CurvedArrowView(
                            from: CGPoint(x: stageW * 0.56, y: stageH * 0.68),
                            to: CGPoint(x: allCenter.x - 10, y: allCenter.y + 12),
                            bend: 34,
                            color: amber,
                            progress: arrowProgress,
                            pulse: pulse
                        )
                    }
                }
                .frame(width: stageW, height: stageH)
            }
            Spacer(minLength: 140)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .allowsHitTesting(false)
    }

    private var gestureCardsGrid: some View {
        let items: [(String, String, String)] = [
            ("hand.tap", mobileActionLabel("单击 / 双击按住拖动", "Tap / Double-tap hold"), mobileActionLabel("选中文字或拖动窗口", "Select text or drag")),
            ("hand.point.up.left", mobileActionLabel("双指轻点 & 捏合", "Two-finger tap & pinch"), mobileActionLabel("右键与缩放画面", "Right click & zoom")),
            ("keyboard", mobileActionLabel("三指轻点", "Three-finger tap"), mobileActionLabel("唤出或收起键盘", "Toggle keyboard")),
            ("hand.draw", mobileActionLabel("三指滑动", "Three-finger swipe"), mobileActionLabel("切换桌面或窗口", "Switch spaces & windows"))
        ]
        let columns = [GridItem(.flexible(), spacing: 10), GridItem(.flexible(), spacing: 10)]
        return LazyVGrid(columns: columns, spacing: 10) {
            ForEach(items, id: \.1) { symbol, title, subtitle in
                VStack(alignment: .leading, spacing: 6) {
                    Image(systemName: symbol)
                        .font(.system(size: 19, weight: .semibold))
                        .foregroundStyle(Color(red: 0.48, green: 0.80, blue: 1.0))
                    Text(title)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(Color.white)
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                    Text(subtitle)
                        .font(.caption2)
                        .foregroundStyle(Color.white.opacity(0.75))
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(12)
                .background(Color.white.opacity(0.10), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(Color.white.opacity(0.14), lineWidth: 1))
            }
        }
        .frame(maxWidth: 460)
    }

    private func tagPill(_ text: String, color: Color) -> some View {
        Text(text)
            .font(.caption.weight(.semibold))
            .foregroundStyle(Color.white)
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(Color(red: 0.08, green: 0.12, blue: 0.18).opacity(0.92), in: Capsule())
            .overlay(Capsule().strokeBorder(color.opacity(0.8), lineWidth: 1.2))
    }

    private func scrollDemoDot(x: CGFloat, midY: CGFloat, span: CGFloat, color: Color) -> some View {
        Circle()
            .fill(color)
            .frame(width: 10, height: 10)
            .shadow(color: color.opacity(0.8), radius: 6)
            .position(x: x, y: midY + scrollOffset * span)
            .allowsHitTesting(false)
    }
}
