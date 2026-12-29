import SwiftUI
import UIKit

enum RemoteTutorial {
    static let completedKey = "remote.tutorial.v2.completed"
}

private struct TutorialPalette {
    static let cyan = Color(red: 0.44, green: 0.78, blue: 1.0)
    static let amber = Color(red: 1.0, green: 0.76, blue: 0.34)
    static let mint = Color(red: 0.44, green: 0.90, blue: 0.68)
    static let violet = Color(red: 0.72, green: 0.62, blue: 1.0)
    static let coral = Color(red: 1.0, green: 0.54, blue: 0.48)
    static let cardFill = Color(red: 0.10, green: 0.13, blue: 0.19).opacity(0.94)
    static let buttonInk = Color(red: 0.05, green: 0.12, blue: 0.24)
    static let buttonFill = Color(red: 0.52, green: 0.82, blue: 1.0)
}

private struct CurvedArrowShape: Shape {
    let from: CGPoint
    let to: CGPoint
    let bend: CGFloat

    func path(in rect: CGRect) -> Path {
        var path = Path()
        let control = TutorialArrow(from: from, to: to, bend: bend).controlPoint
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
    let arrow: TutorialArrow
    var color: Color = TutorialPalette.cyan
    var progress: CGFloat = 1
    var pulse: Bool = false

    var body: some View {
        let control = arrow.controlPoint
        ZStack {
            CurvedArrowShape(from: arrow.from, to: arrow.to, bend: arrow.bend)
                .trim(from: 0, to: progress)
                .stroke(
                    color.opacity(0.32),
                    style: StrokeStyle(lineWidth: 7, lineCap: .round, lineJoin: .round)
                )
            CurvedArrowShape(from: arrow.from, to: arrow.to, bend: arrow.bend)
                .trim(from: 0, to: progress)
                .stroke(
                    color,
                    style: StrokeStyle(lineWidth: 2.6, lineCap: .round, lineJoin: .round)
                )
            if progress > 0.78 {
                ArrowheadShape(control: control, tip: arrow.to, armLength: 10.5)
                    .stroke(
                        color,
                        style: StrokeStyle(lineWidth: 2.6, lineCap: .round, lineJoin: .round)
                    )
                    .opacity(min(1, Double((progress - 0.78) / 0.22)))
            }
            Circle()
                .strokeBorder(color.opacity(pulse ? 0.85 : 0.35), lineWidth: 1.8)
                .frame(width: pulse ? 22 : 13, height: pulse ? 22 : 13)
                .position(arrow.to)
                .opacity(progress > 0.65 ? 1 : 0)
            Circle()
                .fill(color)
                .frame(width: 5.5, height: 5.5)
                .position(arrow.to)
                .opacity(progress > 0.65 ? 1 : 0)
        }
        .allowsHitTesting(false)
    }
}

private struct SpotlightBox: View {
    let rect: CGRect
    var color: Color = TutorialPalette.cyan
    var cornerRadius: CGFloat = 12

    var body: some View {
        RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
            .fill(color.opacity(0.16))
            .overlay(
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .strokeBorder(color.opacity(0.92), lineWidth: 2)
            )
            .shadow(color: color.opacity(0.42), radius: 10)
            .frame(width: max(8, rect.width), height: max(8, rect.height))
            .offset(x: rect.minX, y: rect.minY)
            .allowsHitTesting(false)
    }
}

private struct LiveTarget {
    let rect: CGRect
    let label: String
    let color: Color
    let cornerRadius: CGFloat
    let slotOffset: CGFloat
    let showScrollDot: Bool
}

/// Comprehensive 7-step visual tutorial with curved arrows, visual feature chips, and strictly
/// non-overlapping card placement across phones and tablets in portrait and landscape.
struct RemoteTutorialOverlay: View {
    let liveDock: DockLayout?
    let liveSize: CGSize
    let landscape: Bool
    var safeEdges: EdgeInsets = EdgeInsets()
    let onFinish: () -> Void

    @State private var step = 0
    @State private var arrowProgress: CGFloat = 0
    @State private var pulse = false
    @State private var scrollOffset: CGFloat = -1
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private let totalSteps = 7
    private var isPad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    var body: some View {
        GeometryReader { proxy in
            let useLive = liveDock != nil && liveSize.width > 1 && liveSize.height > 1
            let resolvedEdges = EdgeInsets(
                top: max(safeEdges.top, proxy.safeAreaInsets.top),
                leading: max(safeEdges.leading, proxy.safeAreaInsets.leading),
                bottom: max(safeEdges.bottom, proxy.safeAreaInsets.bottom),
                trailing: max(safeEdges.trailing, proxy.safeAreaInsets.trailing)
            )
            if useLive, let dock = liveDock {
                liveBody(dock: dock, size: liveSize, edges: resolvedEdges)
            } else {
                previewBody(in: proxy.size, edges: resolvedEdges)
            }
        }
        .statusBarHidden(liveDock != nil)
        .dynamicTypeSize(...DynamicTypeSize.large)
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
        withAnimation(.easeOut(duration: 0.45).delay(0.05)) {
            arrowProgress = 1
        }
    }

    // MARK: - Live Overlay (Strictly Non-Overlapping Coordinates)

    private func liveBody(dock: DockLayout, size: CGSize, edges: EdgeInsets) -> some View {
        let targets = liveTargets(dock: dock, size: size, edges: edges)
        let preferred = preferredLiveCardSize(for: step, size: size, landscape: landscape)
        let cardRect = TutorialCardLayout.place(
            in: size,
            safeTop: edges.top,
            safeBottom: edges.bottom,
            safeLeading: edges.leading,
            safeTrailing: edges.trailing,
            landscape: landscape,
            avoid: targets.map(\.rect),
            preferredSize: preferred
        )
        let arrows = targets.map {
            TutorialCardLayout.arrowAnchor(from: cardRect, toward: $0.rect, slotOffset: $0.slotOffset)
        }

        return ZStack(alignment: .topLeading) {
            Color.black.opacity(0.54)
                .frame(width: size.width, height: size.height)
                .allowsHitTesting(true)

            ForEach(Array(targets.enumerated()), id: \.offset) { _, target in
                SpotlightBox(rect: target.rect, color: target.color, cornerRadius: target.cornerRadius)
                if target.showScrollDot {
                    let span = min(84, max(20, target.rect.height * 0.30))
                    Circle()
                        .fill(target.color)
                        .frame(width: 10, height: 10)
                        .shadow(color: target.color.opacity(0.85), radius: 6)
                        .position(x: target.rect.midX, y: target.rect.midY + scrollOffset * span)
                        .allowsHitTesting(false)
                }
            }

            ForEach(Array(zip(targets.indices, zip(targets, arrows))), id: \.0) { _, pair in
                let target = pair.0
                let arrow = pair.1
                CurvedArrowView(arrow: arrow, color: target.color, progress: arrowProgress, pulse: pulse)
                let dist = hypot(arrow.to.x - arrow.from.x, arrow.to.y - arrow.from.y)
                let pillW: CGFloat = min(108, max(54, CGFloat(target.label.count) * 11 + 20))
                let pillRect = CGRect(x: arrow.midpoint.x - pillW * 0.5, y: arrow.midpoint.y - 12, width: pillW, height: 24)
                if dist >= 64 && !cardRect.intersects(pillRect) && !target.rect.intersects(pillRect) {
                    tagPill(target.label, color: target.color)
                        .position(x: arrow.midpoint.x, y: arrow.midpoint.y)
                        .allowsHitTesting(false)
                }
            }

            topBar(compact: landscape)
                .frame(width: max(120, size.width - max(16, edges.leading + 10) - max(16, edges.trailing + 10)))
                .offset(x: max(16, edges.leading + 10), y: max(8, edges.top + 4))

            tutorialCard(compact: landscape, maxBodyScroll: true)
                .frame(width: cardRect.width, height: cardRect.height)
                .offset(x: cardRect.minX, y: cardRect.minY)
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
    }

    private func preferredLiveCardSize(for index: Int, size: CGSize, landscape: Bool) -> CGSize {
        if index == 6 {
            if landscape {
                return CGSize(width: min(640, size.width - 40), height: min(322, size.height - 68))
            }
            return CGSize(width: min(460, size.width - 28), height: min(560, size.height - 104))
        }
        if landscape {
            let h: CGFloat = (index == 0 || index == 4 || index == 5) ? 278 : 238
            return CGSize(width: min(392, max(252, size.width * 0.45)), height: min(h, max(195, size.height * 0.72)))
        }
        let h: CGFloat = (index == 0 || index == 4 || index == 5) ? 316 : 264
        return CGSize(width: min(410, size.width - 30), height: min(h, max(206, size.height * 0.39)))
    }

    private func liveTargets(dock: DockLayout, size: CGSize, edges: EdgeInsets) -> [LiveTarget] {
        let w = size.width
        let h = size.height
        switch step {
        case 0:
            if let item = dock.barItemRect(index: 3, landscape: landscape) {
                return [LiveTarget(rect: item.insetBy(dx: -3, dy: -3), label: mobileActionLabel("操作模式", "Input"), color: TutorialPalette.cyan, cornerRadius: 14, slotOffset: 0, showScrollDot: false)]
            }
            if let fold = dock.fold {
                return [LiveTarget(rect: fold.insetBy(dx: -5, dy: -5), label: mobileActionLabel("展开后选操作", "Open for Input"), color: TutorialPalette.cyan, cornerRadius: 27, slotOffset: 0, showScrollDot: false)]
            }
            return []
        case 1:
            if landscape {
                let bezelW = max(44, dock.leftBezel)
                let leftTop = dock.leftKey ?? CGRect(x: 0, y: 0, width: bezelW, height: h * 0.5)
                let leftBot = dock.rightKey ?? CGRect(x: 0, y: h * 0.5, width: bezelW, height: h * 0.5)
                return [
                    LiveTarget(rect: leftTop, label: mobileActionLabel("左键", "Left"), color: TutorialPalette.cyan, cornerRadius: 10, slotOffset: -18, showScrollDot: false),
                    LiveTarget(rect: leftBot, label: mobileActionLabel("右键", "Right"), color: TutorialPalette.amber, cornerRadius: 10, slotOffset: 18, showScrollDot: false)
                ]
            } else {
                let stripH = min(58, max(42, dock.canvas.height * 0.13))
                let y = max(dock.canvas.minY + 12, dock.canvas.maxY - stripH - 4)
                let gap: CGFloat = 8
                let halfW = max(48, (dock.canvas.width - 24 - gap) * 0.5)
                return [
                    LiveTarget(rect: CGRect(x: 12, y: y, width: halfW, height: stripH), label: mobileActionLabel("左键", "Left"), color: TutorialPalette.cyan, cornerRadius: 14, slotOffset: -20, showScrollDot: false),
                    LiveTarget(rect: CGRect(x: 12 + halfW + gap, y: y, width: halfW, height: stripH), label: mobileActionLabel("右键", "Right"), color: TutorialPalette.amber, cornerRadius: 14, slotOffset: 20, showScrollDot: false)
                ]
            }
        case 2:
            if landscape {
                let bezelW = max(44, dock.rightBezel)
                let strip = dock.rightScroll ?? CGRect(x: w - bezelW, y: 0, width: bezelW, height: h)
                return [LiveTarget(rect: strip, label: mobileActionLabel("惯性滚动", "Inertia scroll"), color: TutorialPalette.mint, cornerRadius: 10, slotOffset: 0, showScrollDot: true)]
            } else {
                let stripH = min(220, max(120, dock.canvas.height * 0.36))
                let strip = CGRect(x: max(12, dock.canvas.maxX - 42), y: max(dock.canvas.minY + 20, dock.canvas.maxY - stripH - 12), width: 34, height: stripH)
                return [LiveTarget(rect: strip, label: mobileActionLabel("惯性滚动", "Scroll"), color: TutorialPalette.mint, cornerRadius: 14, slotOffset: 0, showScrollDot: true)]
            }
        case 3:
            var out: [LiveTarget] = []
            if let fold = dock.fold {
                out.append(LiveTarget(rect: fold.insetBy(dx: -5, dy: -5), label: mobileActionLabel("悬浮球", "Orb"), color: TutorialPalette.cyan, cornerRadius: 27, slotOffset: -12, showScrollDot: false))
            } else if let bar = dock.bar {
                out.append(LiveTarget(rect: bar.insetBy(dx: -4, dy: -4), label: mobileActionLabel("快捷栏", "Dock"), color: TutorialPalette.cyan, cornerRadius: 28, slotOffset: 0, showScrollDot: false))
            }
            let allRect = dock.allDisplays ?? CGRect(x: max(10, w - max(edges.trailing, 8) - 46), y: max(edges.top, 8) + 6, width: 44, height: 44)
            out.append(LiveTarget(rect: allRect.insetBy(dx: -5, dy: -5), label: mobileActionLabel("全部显示器", "Displays"), color: TutorialPalette.amber, cornerRadius: 27, slotOffset: 12, showScrollDot: false))
            return out
        case 4:
            if let item = dock.barItemRect(index: 0, landscape: landscape) {
                return [LiveTarget(rect: item.insetBy(dx: -3, dy: -3), label: mobileActionLabel("显示与滤镜", "Display & filters"), color: TutorialPalette.violet, cornerRadius: 14, slotOffset: 0, showScrollDot: false)]
            }
            if let fold = dock.fold {
                return [LiveTarget(rect: fold.insetBy(dx: -5, dy: -5), label: mobileActionLabel("显示设置", "Display"), color: TutorialPalette.violet, cornerRadius: 27, slotOffset: 0, showScrollDot: false)]
            }
            return []
        case 5:
            if let item = dock.barItemRect(index: 2, landscape: landscape) {
                return [LiveTarget(rect: item.insetBy(dx: -3, dy: -3), label: mobileActionLabel("控制中心", "Control Center"), color: TutorialPalette.coral, cornerRadius: 24, slotOffset: 0, showScrollDot: false)]
            }
            if let fold = dock.fold {
                return [LiveTarget(rect: fold.insetBy(dx: -5, dy: -5), label: mobileActionLabel("控制中心", "Controls"), color: TutorialPalette.coral, cornerRadius: 27, slotOffset: 0, showScrollDot: false)]
            }
            return []
        default:
            return []
        }
    }

    // MARK: - Standalone Preview Mode (Strict Split Layout, Zero Overlap)

    private func previewBody(in bounds: CGSize, edges: EdgeInsets) -> some View {
        let wide = bounds.width > bounds.height
        return ZStack {
            LinearGradient(
                colors: [
                    Color(red: 0.06, green: 0.09, blue: 0.14),
                    Color(red: 0.08, green: 0.12, blue: 0.20)
                ],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            .ignoresSafeArea()

            VStack(spacing: 12) {
                topBar(compact: wide)
                    .padding(.horizontal, max(16, edges.leading + 10))
                    .padding(.top, max(10, edges.top + 6))

                if step == 6 {
                    Spacer(minLength: 4)
                    tutorialCard(compact: wide, maxBodyScroll: true)
                        .frame(maxWidth: wide ? 680 : 480, maxHeight: wide ? max(220, bounds.height - 96) : max(320, bounds.height - 130))
                        .padding(.horizontal, max(16, edges.leading + 8))
                        .padding(.bottom, max(14, edges.bottom + 8))
                    Spacer(minLength: 4)
                } else if wide {
                    HStack(alignment: .center, spacing: 18) {
                        previewStage(maxW: max(220, bounds.width * 0.50), maxH: max(180, bounds.height - 96))
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                        tutorialCard(compact: true, maxBodyScroll: true)
                            .frame(maxWidth: min(400, bounds.width * 0.44), maxHeight: max(210, bounds.height - 96))
                    }
                    .padding(.horizontal, max(16, edges.leading + 10))
                    .padding(.bottom, max(12, edges.bottom + 8))
                } else {
                    previewStage(maxW: max(240, bounds.width - 36), maxH: max(165, bounds.height * 0.34))
                        .frame(maxWidth: .infinity)
                        .padding(.horizontal, 18)
                    tutorialCard(compact: false, maxBodyScroll: true)
                        .frame(maxWidth: 460, maxHeight: max(240, bounds.height * 0.50))
                        .padding(.horizontal, 16)
                    Spacer(minLength: max(8, edges.bottom + 4))
                }
            }
        }
    }

    // MARK: - Top Bar & Card

    private func topBar(compact: Bool) -> some View {
        HStack(spacing: 10) {
            HStack(spacing: 5) {
                ForEach(0..<totalSteps, id: \.self) { idx in
                    Button {
                        withAnimation(.easeOut(duration: 0.2)) { step = idx }
                    } label: {
                        Capsule()
                            .fill(idx == step ? TutorialPalette.cyan : Color.white.opacity(0.28))
                            .frame(width: idx == step ? 20 : 7, height: 7)
                            .padding(.vertical, 8)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(mobileActionLabel("跳到第 \(idx + 1) 步", "Jump to step \(idx + 1)"))
                }
                Text("\(step + 1) / \(totalSteps)")
                    .font(.caption.monospacedDigit().weight(.semibold))
                    .foregroundStyle(Color.white.opacity(0.78))
                    .padding(.leading, 4)
            }
            Spacer()
            Button(action: onFinish) {
                Text(mobileActionLabel("跳过", "Skip"))
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Color.white)
                    .padding(.horizontal, compact ? 14 : 16)
                    .frame(minHeight: compact ? 34 : 38)
                    .background(Color.white.opacity(0.16), in: Capsule())
                    .overlay(Capsule().strokeBorder(Color.white.opacity(0.26), lineWidth: 1))
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("tutorial.skip")
        }
    }

    private func tutorialCard(compact: Bool, maxBodyScroll: Bool) -> some View {
        let info = stepContent(step)
        let pad: CGFloat = compact ? 12 : 15
        return VStack(alignment: .leading, spacing: compact ? 7 : 9) {
            Text(info.title)
                .font((compact ? Font.subheadline : Font.headline).weight(.semibold))
                .foregroundStyle(Color.white)
                .lineLimit(2)
            Group {
                if maxBodyScroll {
                    ScrollView(.vertical, showsIndicators: false) {
                        cardBodyContent(detail: info.detail, compact: compact)
                    }
                } else {
                    cardBodyContent(detail: info.detail, compact: compact)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)

            HStack(spacing: 8) {
                if step > 0 {
                    Button {
                        withAnimation(.easeOut(duration: 0.22)) { step -= 1 }
                    } label: {
                        Text(mobileActionLabel("上一步", "Back"))
                            .font((compact ? Font.caption : Font.subheadline).weight(.medium))
                            .foregroundStyle(Color.white)
                            .padding(.horizontal, compact ? 14 : 16)
                            .frame(minHeight: compact ? 36 : 40)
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
                        .font((compact ? Font.caption : Font.subheadline).weight(.semibold))
                        .foregroundStyle(TutorialPalette.buttonInk)
                        .padding(.horizontal, compact ? 16 : 20)
                        .frame(minHeight: compact ? 36 : 40)
                        .background(TutorialPalette.buttonFill, in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier(step + 1 < totalSteps ? "tutorial.next" : "tutorial.done")
            }
        }
        .padding(pad)
        .background(
            RoundedRectangle(cornerRadius: Corner.large, style: .continuous)
                .fill(TutorialPalette.cardFill)
        )
        .overlay(
            RoundedRectangle(cornerRadius: Corner.large, style: .continuous)
                .strokeBorder(Color.white.opacity(0.18), lineWidth: 1)
        )
        .shadow(color: .black.opacity(0.36), radius: 18, y: 8)
    }

    @ViewBuilder
    private func cardBodyContent(detail: String, compact: Bool) -> some View {
        VStack(alignment: .leading, spacing: compact ? 7 : 9) {
            Text(detail)
                .font(compact ? .caption : .subheadline)
                .foregroundStyle(Color.white.opacity(0.86))
                .fixedSize(horizontal: false, vertical: true)
            switch step {
            case 0:
                inputModesStrip(compact: compact)
            case 1:
                mouseKeySummaryStrip(compact: compact)
            case 2:
                scrollSummaryStrip(compact: compact)
            case 4:
                displayAndFiltersStrip(compact: compact)
            case 5:
                controlCenterStrip(compact: compact)
            case 6:
                gestureCardsGrid(compact: compact)
            default:
                EmptyView()
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func stepContent(_ index: Int) -> (title: String, detail: String) {
        switch index {
        case 0:
            return (
                mobileActionLabel("三种操作模式", "Three input modes"),
                mobileActionLabel(
                    "在底部/侧边栏点击「操作」随时切换。也可调整指针速度、滚动速度、跟随鼠标和小按钮吸附。",
                    "Open Input in the dock to switch anytime. You can also tune pointer/scroll speed, mouse follow, and small-button magnet."
                )
            )
        case 1:
            return (
                mobileActionLabel("左键与右键位置", "Left & right mouse keys"),
                mobileActionLabel(
                    "横屏触控板/全屏触控板下，左侧上半区是左键、下半区是右键，按下即触发并有柔光震动；竖屏触控板底部左右键轻点单击、停住 0.19s 震动按住拖动。",
                    "In landscape trackpad modes, upper-left bezel is left click and lower-left bezel is right click, firing on press with gentle glow & haptics. In portrait trackpad, tap bottom keys to click or rest 0.19s to hold & drag."
                )
            )
        case 2:
            return (
                mobileActionLabel("右侧边缘惯性滚轮", "Right-edge inertia scroll"),
                mobileActionLabel(
                    "在全屏触控板或横屏右侧黑边上下滑动，模拟电脑双指滚轮 120 Hz 顺滑惯性滚动；连续快滑自动加速，轻触即停。",
                    "Slide vertically on the right edge for 120 Hz laptop-style inertia scrolling. Consecutive flicks accelerate naturally; tap gently to stop."
                )
            )
        case 3:
            return (
                mobileActionLabel("悬浮球、快捷栏与多屏", "Floating orb, dock & All Displays"),
                mobileActionLabel(
                    "横屏轻点悬浮球原地展开/收起五项功能栏，按住拖动自动磁吸边缘并避开灵动岛；点击边角「全部显示器」查看真实比例排列并秒切，横屏同位置再点即可关闭。",
                    "Tap the landscape orb to expand or collapse the 5-button bar in place, or drag it to snap magnetically while dodging the cutout. Tap All Displays for real monitor proportions and instant switching; tap the same spot in landscape to close."
                )
            )
        case 4:
            return (
                mobileActionLabel("显示设置、画面滤镜与背景", "Display, filters & edge backdrop"),
                mobileActionLabel(
                    "在「显示」面板可切换「适应手机 / 原始比例」、独立帧率与码率、4:4:4 清晰彩字、本机 6 种画面滤镜（不影响电脑原屏）及边缘纯黑/灰色背景。",
                    "In Display, choose Fit phone or Original, independent FPS & Bitrate, sharper 4:4:4 text, 6 local device-side filters (computer screen unaffected), and Gray or Black edge backdrop."
                )
            )
        case 5:
            return (
                mobileActionLabel("控制中心与远控工具", "Control Center & tools"),
                mobileActionLabel(
                    "点击中央「控制中心」可即时切换线路、接管电脑麦克风（切出后台自动暂停并归还）、开启防窥屏、锁屏解锁及使用文件（含相册）、终端和剪贴板。",
                    "Open Control Center to switch routes, take over the computer mic (auto-pauses & restores in background), toggle privacy screen, lock/unlock, and use Files (incl. Photos), Terminal, and Clipboard."
                )
            )
        default:
            let extra = isPad
                ? mobileActionLabel(
                    "iPad 支持妙控键盘触控板与蓝牙鼠标悬停、滚轮和右键；可从「操作 → 使用教程」或「主页设置 → 通用 → 使用教程」重看。",
                    "iPad supports Magic Keyboard trackpad & Bluetooth mouse hover, scroll, and right click. Replay anytime in Input → Tutorial or Home Settings → General → Tutorial."
                )
                : mobileActionLabel(
                    "随时可在「操作 → 使用教程」或「主页设置 → 通用 → 使用教程」重新打开本引导。",
                    "Replay this guide anytime in Input → Tutorial or Home Settings → General → Tutorial."
                )
            return (
                mobileActionLabel("完整手势速查", "Complete gestures"),
                extra
            )
        }
    }

    // MARK: - Rich Visual Feature Chips Inside Card

    private func inputModesStrip(compact: Bool) -> some View {
        let modes: [(String, String, String)] = [
            ("hand.tap", mobileActionLabel("直接触控", "Direct"), mobileActionLabel("点哪点哪 · 单指滚页", "Tap to click")),
            ("rectangle.bottomhalf.inset.filled", mobileActionLabel("触控板", "Trackpad"), mobileActionLabel("下/侧控鼠 · 画面滚页", "Laptop pad")),
            ("rectangle.dashed", mobileActionLabel("全屏触控板", "Full pad"), mobileActionLabel("全屏控鼠 · 侧边滚轮", "Edge scroll"))
        ]
        return HStack(spacing: 6) {
            ForEach(modes, id: \.1) { icon, title, sub in
                VStack(alignment: .leading, spacing: 3) {
                    Image(systemName: icon)
                        .font(.system(size: compact ? 13 : 15, weight: .semibold))
                        .foregroundStyle(TutorialPalette.cyan)
                    Text(title)
                        .font((compact ? Font.caption2 : Font.caption).weight(.semibold))
                        .foregroundStyle(Color.white)
                        .lineLimit(1)
                        .minimumScaleFactor(0.75)
                    Text(sub)
                        .font(.system(size: compact ? 9.5 : 10.5))
                        .foregroundStyle(Color.white.opacity(0.72))
                        .lineLimit(1)
                        .minimumScaleFactor(0.72)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(compact ? 7 : 8)
                .background(Color.white.opacity(0.09), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(TutorialPalette.cyan.opacity(0.28), lineWidth: 1))
            }
        }
    }

    private func mouseKeySummaryStrip(compact: Bool) -> some View {
        HStack(spacing: 6) {
            miniBadge(icon: "arrow.up.left", text: mobileActionLabel("左上角 = 左键", "Upper-left = Left"), tint: TutorialPalette.cyan, compact: compact)
            miniBadge(icon: "arrow.down.left", text: mobileActionLabel("左下角 = 右键", "Lower-left = Right"), tint: TutorialPalette.amber, compact: compact)
        }
    }

    private func scrollSummaryStrip(compact: Bool) -> some View {
        HStack(spacing: 6) {
            miniBadge(icon: "arrow.up.and.down", text: mobileActionLabel("120 Hz 惯性", "120 Hz inertia"), tint: TutorialPalette.mint, compact: compact)
            miniBadge(icon: "hare", text: mobileActionLabel("连滑加速 · 轻触停", "Flick boost"), tint: TutorialPalette.mint, compact: compact)
        }
    }

    private func displayAndFiltersStrip(compact: Bool) -> some View {
        let filters: [(String, Color)] = [
            (mobileActionLabel("原画", "Orig"), Color(white: 0.85)),
            (mobileActionLabel("锐化", "Sharp"), TutorialPalette.cyan),
            (mobileActionLabel("暖色", "Warm"), TutorialPalette.amber),
            (mobileActionLabel("深色", "Dark"), Color(red: 0.36, green: 0.42, blue: 0.56)),
            (mobileActionLabel("鲜艳", "Vivid"), TutorialPalette.coral),
            (mobileActionLabel("单色", "Mono"), Color(white: 0.52))
        ]
        return VStack(alignment: .leading, spacing: 6) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 5) {
                    ForEach(filters, id: \.0) { name, tint in
                        HStack(spacing: 4) {
                            Circle().fill(tint).frame(width: 7, height: 7)
                            Text(name)
                                .font(.system(size: compact ? 10 : 11, weight: .semibold))
                                .foregroundStyle(Color.white)
                        }
                        .padding(.horizontal, 7)
                        .padding(.vertical, 4)
                        .background(Color.white.opacity(0.10), in: Capsule())
                        .overlay(Capsule().strokeBorder(tint.opacity(0.55), lineWidth: 1))
                    }
                }
            }
            HStack(spacing: 5) {
                miniBadge(icon: "circle.lefthalf.filled", text: mobileActionLabel("背景：灰色 / 纯黑", "Backdrop: Gray/Black"), tint: TutorialPalette.violet, compact: compact)
                miniBadge(icon: "speedometer", text: "30/60/120/144 fps", tint: TutorialPalette.cyan, compact: compact)
            }
            Text(mobileActionLabel("滤镜强度 25%–100% · 支持自定义码率与 4:4:4 彩字", "Filter strength 25%–100% · Custom bitrate & 4:4:4 text"))
                .font(.system(size: compact ? 9.5 : 10.5))
                .foregroundStyle(Color.white.opacity(0.70))
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
    }

    private func controlCenterStrip(compact: Bool) -> some View {
        let cols = [GridItem(.flexible(), spacing: 6), GridItem(.flexible(), spacing: 6)]
        let badges: [(String, String, Color)] = [
            ("point.3.connected.trianglepath.dotted", mobileActionLabel("自动 / 直连 / 中继", "Auto / Direct / Relay"), TutorialPalette.cyan),
            ("mic", mobileActionLabel("远程麦克风", "Remote mic"), TutorialPalette.coral),
            ("eye.slash", mobileActionLabel("防窥 / 锁屏解锁", "Privacy / Lock"), TutorialPalette.amber),
            ("folder", mobileActionLabel("文件 · 终端 · 剪贴板", "Files · Term · Clip"), TutorialPalette.mint)
        ]
        return LazyVGrid(columns: cols, spacing: 6) {
            ForEach(badges, id: \.1) { icon, label, tint in
                miniBadge(icon: icon, text: label, tint: tint, compact: compact)
            }
        }
    }

    private func gestureCardsGrid(compact: Bool) -> some View {
        let items: [(String, String, String, Color)] = [
            ("hand.tap", mobileActionLabel("单击 / 双击 / 长按", "Tap / Double / Hold"), mobileActionLabel("点击与双击；直接触控长按右键", "Click, double-click; hold right-click"), TutorialPalette.cyan),
            ("hand.point.up.left.and.text", mobileActionLabel("双击按住拖动", "Double-tap hold drag"), mobileActionLabel("点一下再按住震动，拖窗口或选字", "Tap then hold w/ haptic to drag"), TutorialPalette.amber),
            ("hand.draw", mobileActionLabel("双指轻点 & 滑动", "2-finger tap & scroll"), mobileActionLabel("双指轻点右键，双指滑动滚页", "Right click & smooth scroll"), TutorialPalette.mint),
            ("arrow.up.left.and.arrow.down.right", mobileActionLabel("双指捏合缩放", "2-finger pinch zoom"), mobileActionLabel("捏合放大画面，放大后双指平移", "Pinch to zoom, drag to pan"), TutorialPalette.violet),
            ("keyboard", mobileActionLabel("三指轻点", "3-finger tap"), mobileActionLabel("随时呼出或收起系统键盘", "Toggle keyboard anytime"), TutorialPalette.coral),
            ("rectangle.3.group", mobileActionLabel("三指滑动（任意处）", "3-finger swipe"), mobileActionLabel(isPad ? "上滑多任务；Mac 切桌面 / Win 切窗口" : "上滑多任务；Mac 桌面 / Win 窗口 / 四指切桌面", "Up overview; spaces & windows"), TutorialPalette.cyan)
        ]
        let columns = compact
            ? [GridItem(.flexible(), spacing: 7), GridItem(.flexible(), spacing: 7), GridItem(.flexible(), spacing: 7)]
            : [GridItem(.flexible(), spacing: 8), GridItem(.flexible(), spacing: 8)]
        return LazyVGrid(columns: columns, spacing: compact ? 7 : 8) {
            ForEach(items, id: \.1) { symbol, title, subtitle, tint in
                VStack(alignment: .leading, spacing: 4) {
                    Image(systemName: symbol)
                        .font(.system(size: compact ? 15 : 17, weight: .semibold))
                        .foregroundStyle(tint)
                    Text(title)
                        .font((compact ? Font.caption2 : Font.caption).weight(.semibold))
                        .foregroundStyle(Color.white)
                        .lineLimit(1)
                        .minimumScaleFactor(0.75)
                    Text(subtitle)
                        .font(.system(size: compact ? 9.5 : 10.5))
                        .foregroundStyle(Color.white.opacity(0.74))
                        .lineLimit(2)
                        .minimumScaleFactor(0.72)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(compact ? 8 : 10)
                .background(Color.white.opacity(0.09), in: RoundedRectangle(cornerRadius: 11, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 11, style: .continuous).strokeBorder(tint.opacity(0.28), lineWidth: 1))
            }
        }
    }

    private func miniBadge(icon: String, text: String, tint: Color, compact: Bool) -> some View {
        HStack(spacing: 5) {
            Image(systemName: icon)
                .font(.system(size: compact ? 11 : 12, weight: .semibold))
                .foregroundStyle(tint)
            Text(text)
                .font(.system(size: compact ? 10 : 11, weight: .medium))
                .foregroundStyle(Color.white.opacity(0.92))
                .lineLimit(1)
                .minimumScaleFactor(0.72)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 8)
        .padding(.vertical, compact ? 5 : 6)
        .background(Color.white.opacity(0.09), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(tint.opacity(0.32), lineWidth: 1))
    }

    // MARK: - Standalone Device Preview Stage (Strictly Outside Card)

    private func previewStage(maxW: CGFloat, maxH: CGFloat) -> some View {
        let stageW = min(maxW, isPad ? 480 : 396)
        let stageH = min(maxH, stageW * 0.56)
        let bezel: CGFloat = max(32, min(42, stageW * 0.11))
        let orbCenter = CGPoint(x: bezel * 0.5, y: 30)
        let allCenter = CGPoint(x: stageW - bezel * 0.5, y: 30)
        let dockRect = CGRect(x: stageW * 0.24, y: stageH - 34, width: stageW * 0.52, height: 24)
        let displaySlot = CGRect(x: dockRect.minX + 4, y: dockRect.minY, width: (dockRect.width - 8) / 5, height: 24)
        let controlsSlot = CGRect(x: dockRect.minX + 4 + (dockRect.width - 8) * 2 / 5, y: dockRect.minY, width: (dockRect.width - 8) / 5, height: 24)
        let inputSlot = CGRect(x: dockRect.minX + 4 + (dockRect.width - 8) * 3 / 5, y: dockRect.minY, width: (dockRect.width - 8) / 5, height: 24)

        return ZStack(alignment: .topLeading) {
            // Device frame
            RoundedRectangle(cornerRadius: isPad ? 20 : 26, style: .continuous)
                .fill(Color(red: 0.14, green: 0.16, blue: 0.21))
                .overlay(
                    RoundedRectangle(cornerRadius: isPad ? 20 : 26, style: .continuous)
                        .strokeBorder(Color.white.opacity(0.24), lineWidth: 2)
                )
                .shadow(color: .black.opacity(0.45), radius: 20, y: 10)
                .frame(width: stageW, height: stageH)

            // Inner desktop screen (with filter color split preview on step 4)
            RoundedRectangle(cornerRadius: 9, style: .continuous)
                .fill(
                    step == 4
                        ? LinearGradient(
                            colors: [
                                Color(red: 0.16, green: 0.28, blue: 0.46),
                                Color(red: 0.42, green: 0.30, blue: 0.22),
                                Color(red: 0.20, green: 0.20, blue: 0.22)
                            ],
                            startPoint: .leading,
                            endPoint: .trailing
                        )
                        : LinearGradient(
                            colors: [Color(red: 0.16, green: 0.28, blue: 0.46), Color(red: 0.12, green: 0.20, blue: 0.34)],
                            startPoint: .topLeading,
                            endPoint: .bottomTrailing
                        )
                )
                .frame(width: stageW - bezel * 2, height: stageH - 18)
                .offset(x: bezel, y: 9)

            // Mini desktop decoration
            Group {
                if step == 3 {
                    HStack(alignment: .center, spacing: 8) {
                        RoundedRectangle(cornerRadius: 4).fill(Color.white.opacity(0.24)).frame(width: 48, height: 32)
                            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(TutorialPalette.cyan, lineWidth: 1.5))
                        RoundedRectangle(cornerRadius: 4).fill(Color.white.opacity(0.16)).frame(width: 72, height: 44)
                            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(TutorialPalette.amber, lineWidth: 1.5))
                    }
                } else {
                    VStack(spacing: 5) {
                        HStack(spacing: 4) {
                            Circle().fill(Color.red.opacity(0.75)).frame(width: 5, height: 5)
                            Circle().fill(Color.yellow.opacity(0.75)).frame(width: 5, height: 5)
                            Circle().fill(Color.green.opacity(0.75)).frame(width: 5, height: 5)
                            Spacer()
                        }
                        RoundedRectangle(cornerRadius: 4).fill(Color.white.opacity(0.14)).frame(height: 9)
                        RoundedRectangle(cornerRadius: 4).fill(Color.white.opacity(0.09)).frame(height: 28)
                    }
                    .padding(8)
                    .frame(width: min(176, stageW - bezel * 2 - 44))
                    .background(Color.black.opacity(0.24), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
                }
            }
            .position(x: stageW * 0.5, y: stageH * 0.44)

            // Mock orb & All Displays corner buttons
            Circle()
                .fill(Color.white.opacity(0.20))
                .frame(width: 24, height: 24)
                .overlay(Image(systemName: "switch.2").font(.system(size: 10, weight: .semibold)).foregroundStyle(.white))
                .position(orbCenter)
            Circle()
                .fill(Color.white.opacity(0.20))
                .frame(width: 24, height: 24)
                .overlay(Image(systemName: "rectangle.split.2x1").font(.system(size: 10, weight: .semibold)).foregroundStyle(.white))
                .position(allCenter)

            // Mini 5-button dock for steps 0, 4, 5
            if step == 0 || step == 4 || step == 5 {
                HStack(spacing: 0) {
                    ForEach(Array(["display", "rotate.right", "switch.2", "hand.point.up.left", "keyboard"].enumerated()), id: \.offset) { idx, name in
                        let active = (step == 4 && idx == 0) || (step == 5 && idx == 2) || (step == 0 && idx == 3)
                        Image(systemName: name)
                            .font(.system(size: 10, weight: .semibold))
                            .foregroundStyle(active ? TutorialPalette.cyan : Color.white.opacity(0.75))
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
                .padding(.horizontal, 4)
                .frame(width: dockRect.width, height: dockRect.height)
                .background(Color.black.opacity(0.55), in: Capsule())
                .overlay(Capsule().strokeBorder(Color.white.opacity(0.20), lineWidth: 1))
                .offset(x: dockRect.minX, y: dockRect.minY)
            }

            // Step-specific spotlight & curved arrows inside the stage
            switch step {
            case 0:
                SpotlightBox(rect: inputSlot, color: TutorialPalette.cyan, cornerRadius: 10)
                CurvedArrowView(
                    arrow: TutorialArrow(from: CGPoint(x: stageW * 0.5, y: stageH * 0.58), to: CGPoint(x: inputSlot.midX, y: inputSlot.minY - 3), bend: 18),
                    color: TutorialPalette.cyan,
                    progress: arrowProgress,
                    pulse: pulse
                )
            case 1:
                let leftTop = CGRect(x: 4, y: 6, width: bezel - 6, height: stageH * 0.5 - 8)
                let leftBot = CGRect(x: 4, y: stageH * 0.5 + 2, width: bezel - 6, height: stageH * 0.5 - 8)
                SpotlightBox(rect: leftTop, color: TutorialPalette.cyan, cornerRadius: 12)
                SpotlightBox(rect: leftBot, color: TutorialPalette.amber, cornerRadius: 12)
                tagPill(mobileActionLabel("左键", "Left"), color: TutorialPalette.cyan)
                    .position(x: stageW * 0.44, y: leftTop.midY)
                CurvedArrowView(
                    arrow: TutorialArrow(from: CGPoint(x: stageW * 0.34, y: leftTop.midY), to: CGPoint(x: leftTop.maxX + 2, y: leftTop.midY), bend: -16),
                    color: TutorialPalette.cyan,
                    progress: arrowProgress,
                    pulse: pulse
                )
                tagPill(mobileActionLabel("右键", "Right"), color: TutorialPalette.amber)
                    .position(x: stageW * 0.44, y: leftBot.midY)
                CurvedArrowView(
                    arrow: TutorialArrow(from: CGPoint(x: stageW * 0.34, y: leftBot.midY), to: CGPoint(x: leftBot.maxX + 2, y: leftBot.midY), bend: 16),
                    color: TutorialPalette.amber,
                    progress: arrowProgress,
                    pulse: pulse
                )
            case 2:
                let rightStrip = CGRect(x: stageW - bezel + 2, y: 6, width: bezel - 6, height: stageH - 12)
                SpotlightBox(rect: rightStrip, color: TutorialPalette.mint, cornerRadius: 12)
                tagPill(mobileActionLabel("惯性滚动", "Scroll"), color: TutorialPalette.mint)
                    .position(x: stageW * 0.58, y: stageH * 0.50)
                CurvedArrowView(
                    arrow: TutorialArrow(from: CGPoint(x: stageW * 0.70, y: stageH * 0.50), to: CGPoint(x: rightStrip.minX - 2, y: stageH * 0.50), bend: -18),
                    color: TutorialPalette.mint,
                    progress: arrowProgress,
                    pulse: pulse
                )
                Circle()
                    .fill(TutorialPalette.mint)
                    .frame(width: 9, height: 9)
                    .shadow(color: TutorialPalette.mint.opacity(0.85), radius: 5)
                    .position(x: rightStrip.midX, y: stageH * 0.50 + scrollOffset * stageH * 0.24)
            case 3:
                SpotlightBox(rect: CGRect(x: orbCenter.x - 16, y: orbCenter.y - 16, width: 32, height: 32), color: TutorialPalette.cyan, cornerRadius: 16)
                SpotlightBox(rect: CGRect(x: allCenter.x - 16, y: allCenter.y - 16, width: 32, height: 32), color: TutorialPalette.amber, cornerRadius: 16)
                CurvedArrowView(
                    arrow: TutorialArrow(from: CGPoint(x: stageW * 0.36, y: stageH * 0.72), to: CGPoint(x: orbCenter.x + 12, y: orbCenter.y + 12), bend: -26),
                    color: TutorialPalette.cyan,
                    progress: arrowProgress,
                    pulse: pulse
                )
                CurvedArrowView(
                    arrow: TutorialArrow(from: CGPoint(x: stageW * 0.64, y: stageH * 0.72), to: CGPoint(x: allCenter.x - 12, y: allCenter.y + 12), bend: 26),
                    color: TutorialPalette.amber,
                    progress: arrowProgress,
                    pulse: pulse
                )
                tagPill(mobileActionLabel("悬浮球 / 多屏切换", "Orb / All Displays"), color: TutorialPalette.cyan)
                    .position(x: stageW * 0.5, y: stageH * 0.80)
            case 4:
                SpotlightBox(rect: displaySlot, color: TutorialPalette.violet, cornerRadius: 10)
                CurvedArrowView(
                    arrow: TutorialArrow(from: CGPoint(x: stageW * 0.44, y: stageH * 0.58), to: CGPoint(x: displaySlot.midX, y: displaySlot.minY - 3), bend: -18),
                    color: TutorialPalette.violet,
                    progress: arrowProgress,
                    pulse: pulse
                )
            case 5:
                SpotlightBox(rect: controlsSlot, color: TutorialPalette.coral, cornerRadius: 10)
                CurvedArrowView(
                    arrow: TutorialArrow(from: CGPoint(x: stageW * 0.50, y: stageH * 0.56), to: CGPoint(x: controlsSlot.midX, y: controlsSlot.minY - 3), bend: 16),
                    color: TutorialPalette.coral,
                    progress: arrowProgress,
                    pulse: pulse
                )
            default:
                EmptyView()
            }
        }
        .frame(width: stageW, height: stageH, alignment: .topLeading)
        .allowsHitTesting(false)
    }

    private func tagPill(_ text: String, color: Color) -> some View {
        Text(text)
            .font(.system(size: 10.5, weight: .semibold))
            .foregroundStyle(Color.white)
            .lineLimit(1)
            .padding(.horizontal, 9)
            .padding(.vertical, 4)
            .background(Color(red: 0.08, green: 0.12, blue: 0.18).opacity(0.94), in: Capsule())
            .overlay(Capsule().strokeBorder(color.opacity(0.84), lineWidth: 1.2))
    }
}
