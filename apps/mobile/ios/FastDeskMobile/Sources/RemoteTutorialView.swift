import SwiftUI
import UIKit

enum RemoteTutorial {
    static let completedKey = "remote.tutorial.v10.completed"
}

/// Collects real rendered view frames in the `"streamStage"` coordinate space so
/// tutorial cutouts and hairline arrows lock dead-center to 0.0 pt onto every control.
struct TutorialAnchorFramesKey: PreferenceKey {
    static var defaultValue: [String: CGRect] = [:]
    static func reduce(value: inout [String: CGRect], nextValue: () -> [String: CGRect]) {
        value.merge(nextValue()) { _, new in new }
    }
}

private struct TutorialCardFrameKey: PreferenceKey {
    static var defaultValue: CGRect? = nil
    static func reduce(value: inout CGRect?, nextValue: () -> CGRect?) {
        if let next = nextValue() { value = next }
    }
}

extension View {
    func tutorialAnchor(_ id: String) -> some View {
        background(
            GeometryReader { g in
                let f = g.frame(in: .named("streamStage"))
                Color.clear.preference(
                    key: TutorialAnchorFramesKey.self,
                    value: (f.width > 0.5 && f.height > 0.5) ? [id: f] : [:]
                )
            }
        )
    }
}

/// Live observable state and interaction counters wired from `StreamView` so the
/// 4-chapter, 15-step walkthrough advances automatically when the user performs each real action.
struct TutorialLiveContext: Equatable {
    var panel: StreamPanel?
    var touchMode: TouchControlMode
    var backdrop: StreamBackdrop
    var fps: Int
    var preset: StreamPreset
    var bitrateKbps: UInt32
    var fitWindow: Bool
    var dockFolded: Bool
    var orbFractionKey: String
    var showingOverview: Bool
    var zoom: CGFloat
    var leftClickToken: Int
    var rightClickToken: Int
    var scrollToken: Int
    var moveToken: Int
    var dragToken: Int
    var filterToken: Int
    var keyboardToken: Int
    var threeFingerToken: Int
    var measuredFrames: [String: CGRect] = [:]
}

private enum TutorialStep: Int, CaseIterable {
    case welcome = 0
    case modeDirect = 1
    case modeTrackpadSwitch = 2
    case modeTrackpadTry = 3
    case modeFullSwitch = 4
    case rotateLandscape = 5
    case landscapeLeftKey = 6
    case landscapeRightKey = 7
    case landscapeRightScroll = 8
    case gestureZoomAndDrag = 9
    case gestureThreeFinger = 10
    case displayQuality = 11
    case displayFilter = 12
    case controlCenter = 13
    case orbDisplaysAndDone = 14

    static var total: Int { allCases.count }

    var chapterLabel: String {
        switch self {
        case .welcome:
            return mobileActionLabel("快速上手", "Quick Tour")
        case .modeDirect, .modeTrackpadSwitch, .modeTrackpadTry, .modeFullSwitch:
            return mobileActionLabel("一 · 三种操作模式", "1 · Input Modes")
        case .rotateLandscape, .landscapeLeftKey, .landscapeRightKey, .landscapeRightScroll:
            return mobileActionLabel("二 · 横屏侧边键与滚轮", "2 · Landscape Edge Keys")
        case .gestureZoomAndDrag, .gestureThreeFinger:
            return mobileActionLabel("三 · 滑动与多指手势", "3 · Scroll & Gestures")
        case .displayQuality, .displayFilter, .controlCenter, .orbDisplaysAndDone:
            return mobileActionLabel("四 · 画质、滤镜与多屏", "4 · Quality, Filters & Displays")
        }
    }

    func prefersTop(panel: StreamPanel?) -> Bool {
        switch self {
        case .modeDirect, .modeTrackpadTry, .landscapeLeftKey, .landscapeRightKey,
             .landscapeRightScroll, .gestureZoomAndDrag, .gestureThreeFinger:
            return true
        case .displayQuality, .displayFilter:
            return panel == .display
        default:
            return false
        }
    }

    func isOpenCanvas(landscape: Bool) -> Bool {
        switch self {
        case .modeDirect, .gestureZoomAndDrag, .gestureThreeFinger:
            return true
        case .landscapeLeftKey, .landscapeRightKey:
            return !landscape
        default:
            return false
        }
    }
}

private struct TutorialTarget: Equatable {
    let rect: CGRect
    let cornerRadius: CGFloat
    let slotOffset: CGFloat
    let showScrollDot: Bool
    let isCanvas: Bool
    let showArrow: Bool

    init(
        rect: CGRect,
        cornerRadius: CGFloat,
        slotOffset: CGFloat = 0,
        showScrollDot: Bool = false,
        isCanvas: Bool = false,
        showArrow: Bool = true
    ) {
        self.rect = rect
        self.cornerRadius = cornerRadius
        self.slotOffset = slotOffset
        self.showScrollDot = showScrollDot
        self.isCanvas = isCanvas
        self.showArrow = showArrow
    }
}

private struct EvenOddCutoutShape: Shape {
    let rects: [(CGRect, CGFloat)]

    func path(in rect: CGRect) -> Path {
        var path = Path()
        path.addRect(rect)
        for (target, radius) in rects {
            let maxR = min(target.width, target.height) * 0.5
            if radius >= maxR - 0.5 && abs(target.width - target.height) < 1 {
                path.addEllipse(in: target)
            } else {
                let clamped = min(radius, maxR)
                path.addRoundedRect(in: target, cornerSize: CGSize(width: clamped, height: clamped), style: .circular)
            }
        }
        return path
    }
}

private struct MinimalCurvedArrowShape: Shape {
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

private struct MinimalArrowheadShape: Shape {
    let control: CGPoint
    let tip: CGPoint
    let armLength: CGFloat

    func path(in rect: CGRect) -> Path {
        let dx = tip.x - control.x
        let dy = tip.y - control.y
        let angle = atan2(dy, dx)
        let spread: CGFloat = 0.50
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

private struct MinimalCurvedArrowView: View {
    let arrow: TutorialArrow
    var progress: CGFloat = 1
    var pulse: Bool = false

    var body: some View {
        let control = arrow.controlPoint
        let ink = Color.white.opacity(0.92)
        ZStack {
            MinimalCurvedArrowShape(from: arrow.from, to: arrow.to, bend: arrow.bend)
                .trim(from: 0, to: progress)
                .stroke(ink, style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))
                .shadow(color: .black.opacity(0.42), radius: 2, y: 1)

            if progress > 0.78 {
                MinimalArrowheadShape(control: control, tip: arrow.to, armLength: 9)
                    .stroke(ink, style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))
                    .opacity(min(1, Double((progress - 0.78) / 0.22)))
                    .shadow(color: .black.opacity(0.42), radius: 2, y: 1)
            }

            Circle()
                .strokeBorder(ink.opacity(pulse ? 0.85 : 0.25), lineWidth: 1.5)
                .frame(width: pulse ? 20 : 10, height: pulse ? 20 : 10)
                .position(arrow.to)
                .opacity(progress > 0.65 ? 1 : 0)

            Circle()
                .fill(ink)
                .frame(width: 5, height: 5)
                .position(arrow.to)
                .opacity(progress > 0.65 ? 1 : 0)
                .shadow(color: .black.opacity(0.35), radius: 2)
        }
        .allowsHitTesting(false)
    }
}

/// 4-chapter, 15-step hands-on Apple-style walkthrough.
/// Interactive cards dock cleanly at the top (`preferTop: true`) leaving the main desktop
/// unobstructed; open-canvas gesture steps drop the dimming veil completely.
struct RemoteTutorialOverlay: View {
    let liveDock: DockLayout?
    let liveSize: CGSize
    let landscape: Bool
    var safeEdges: EdgeInsets = EdgeInsets()
    var liveContext: TutorialLiveContext? = nil
    var initialStep: Int = 0
    var onClosePanel: () -> Void = {}
    var onRevealFilter: () -> Void = {}
    var onRotate: () -> Void = {}
    var onSetTouchMode: (TouchControlMode) -> Void = { _ in }
    let onFinish: () -> Void

    @State private var stepIndex = 0
    @State private var measuredCardRect: CGRect? = nil
    @State private var stepCompleted = false
    @State private var revealedFilterForStep = false
    @State private var advanceTask: Task<Void, Never>?
    @State private var arrowProgress: CGFloat = 0
    @State private var pulse = false
    @State private var scrollOffset: CGFloat = -1

    // Baselines captured at step entry to detect real user interactions.
    @State private var baseTouchMode: TouchControlMode = .directTouch
    @State private var baseLeftClick = 0
    @State private var baseRightClick = 0
    @State private var baseScroll = 0
    @State private var baseMove = 0
    @State private var baseDrag = 0
    @State private var baseZoom: CGFloat = 1
    @State private var baseFilterToken = 0
    @State private var baseBackdrop: StreamBackdrop = .gray
    @State private var baseFps = 60
    @State private var basePreset: StreamPreset = .balanced
    @State private var baseBitrate: UInt32 = 0
    @State private var baseFitWindow = true
    @State private var baseFolded = false
    @State private var baseOrbKey = ""
    @State private var baseKeyboard = 0
    @State private var baseThreeFinger = 0
    @State private var overviewWasOpened = false
    @State private var previewMode = 0
    @State private var previewFilterIndex = 0

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var step: TutorialStep { TutorialStep(rawValue: stepIndex) ?? .welcome }
    private var isPad: Bool { UIDevice.current.userInterfaceIdiom == .pad }
    private var hasBezels: Bool { liveDock.map { $0.leftBezel > 0 || $0.rightBezel > 0 } ?? landscape }

    var body: some View {
        // CRITICAL: Never wrap live mode in GeometryReader — SwiftUI shifts GeometryReader by
        // safeAreaInsets (~62 pt on Dynamic Island), drifting every cutout off its real button.
        let useLive = liveDock != nil && liveContext != nil && liveSize.width > 1 && liveSize.height > 1
        Group {
            if useLive, let dock = liveDock, let ctx = liveContext {
                liveBody(dock: dock, ctx: ctx, size: liveSize, edges: safeEdges)
                    .frame(width: liveSize.width, height: liveSize.height, alignment: .topLeading)
            } else {
                GeometryReader { proxy in
                    let resolvedEdges = EdgeInsets(
                        top: max(safeEdges.top, proxy.safeAreaInsets.top),
                        leading: max(safeEdges.leading, proxy.safeAreaInsets.leading),
                        bottom: max(safeEdges.bottom, proxy.safeAreaInsets.bottom),
                        trailing: max(safeEdges.trailing, proxy.safeAreaInsets.trailing)
                    )
                    previewBody(in: proxy.size, edges: resolvedEdges)
                }
            }
        }
        .statusBarHidden(liveDock != nil)
        .dynamicTypeSize(...DynamicTypeSize.large)
        .onAppear {
            if initialStep > 0 && stepIndex == 0 && initialStep < TutorialStep.total {
                stepIndex = initialStep
            }
            captureBaselines()
            triggerStepAnimation()
            if !reduceMotion {
                withAnimation(.easeInOut(duration: 1.05).repeatForever(autoreverses: true)) { pulse = true }
                withAnimation(.easeInOut(duration: 1.25).repeatForever(autoreverses: true)) { scrollOffset = 1 }
            } else {
                scrollOffset = 0
            }
        }
        .onDisappear { advanceTask?.cancel() }
        .onChange(of: stepIndex) { _ in
            measuredCardRect = nil
            stepCompleted = false
            revealedFilterForStep = false
            captureBaselines()
            triggerStepAnimation()
            handleStepEntry()
        }
        .onChange(of: landscape) { isWide in
            measuredCardRect = nil
            if step == .rotateLandscape && isWide {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        }
        .onChange(of: liveContext) { ctx in
            guard let ctx else { return }
            if step == .displayFilter {
                if ctx.panel == .display && !revealedFilterForStep {
                    revealedFilterForStep = true
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.12) {
                        onRevealFilter()
                    }
                } else if ctx.panel != .display {
                    revealedFilterForStep = false
                }
            }
            evaluateLiveCompletion(ctx)
        }
        .accessibilityElement(children: .contain)
    }

    // MARK: - Step Entry, Baselines & Auto-Advance

    private func captureBaselines() {
        guard let ctx = liveContext else { return }
        baseTouchMode = ctx.touchMode
        baseLeftClick = ctx.leftClickToken
        baseRightClick = ctx.rightClickToken
        baseScroll = ctx.scrollToken
        baseMove = ctx.moveToken
        baseDrag = ctx.dragToken
        baseZoom = ctx.zoom
        baseFilterToken = ctx.filterToken
        baseBackdrop = ctx.backdrop
        baseFps = ctx.fps
        basePreset = ctx.preset
        baseBitrate = ctx.bitrateKbps
        baseFitWindow = ctx.fitWindow
        baseFolded = ctx.dockFolded
        baseOrbKey = ctx.orbFractionKey
        baseKeyboard = ctx.keyboardToken
        baseThreeFinger = ctx.threeFingerToken
        overviewWasOpened = ctx.showingOverview
    }

    private func handleStepEntry() {
        guard let ctx = liveContext else { return }
        switch step {
        case .modeDirect:
            if ctx.touchMode != .directTouch { onSetTouchMode(.directTouch) }
        case .modeTrackpadTry:
            if ctx.touchMode != .trackpadRelative { onSetTouchMode(.trackpadRelative) }
        case .landscapeLeftKey, .landscapeRightKey, .landscapeRightScroll:
            if ctx.touchMode != .fullTrackpad { onSetTouchMode(.fullTrackpad) }
        case .displayFilter:
            if ctx.panel == .display && !revealedFilterForStep {
                revealedFilterForStep = true
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.12) {
                    onRevealFilter()
                }
            }
        case .rotateLandscape:
            if landscape { completeCurrentStep(closePanelOnAdvance: false) }
        default:
            break
        }
    }

    private func triggerStepAnimation() {
        if reduceMotion {
            arrowProgress = 1
            return
        }
        arrowProgress = 0
        withAnimation(.easeOut(duration: 0.42).delay(0.04)) { arrowProgress = 1 }
    }

    private func evaluateLiveCompletion(_ ctx: TutorialLiveContext) {
        guard !stepCompleted else { return }
        switch step {
        case .modeDirect:
            if ctx.leftClickToken > baseLeftClick || ctx.rightClickToken > baseRightClick
                || ctx.scrollToken > baseScroll || abs(ctx.zoom - baseZoom) > 0.06
                || ctx.dragToken > baseDrag {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .modeTrackpadSwitch:
            if ctx.touchMode == .trackpadRelative {
                completeCurrentStep(closePanelOnAdvance: true)
            }
        case .modeTrackpadTry:
            if ctx.moveToken > baseMove || ctx.scrollToken > baseScroll
                || ctx.leftClickToken > baseLeftClick || ctx.rightClickToken > baseRightClick
                || ctx.dragToken > baseDrag {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .modeFullSwitch:
            if ctx.touchMode == .fullTrackpad {
                completeCurrentStep(closePanelOnAdvance: true)
            }
        case .rotateLandscape:
            if landscape {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .landscapeLeftKey:
            if ctx.leftClickToken > baseLeftClick {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .landscapeRightKey:
            if ctx.rightClickToken > baseRightClick {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .landscapeRightScroll:
            if ctx.scrollToken > baseScroll {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .gestureZoomAndDrag:
            if abs(ctx.zoom - baseZoom) > 0.06 || ctx.dragToken > baseDrag || ctx.rightClickToken > baseRightClick {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .gestureThreeFinger:
            if ctx.keyboardToken > baseKeyboard || ctx.threeFingerToken > baseThreeFinger {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .displayQuality:
            let changed = ctx.backdrop != baseBackdrop
                || ctx.fps != baseFps
                || ctx.preset != basePreset
                || ctx.bitrateKbps != baseBitrate
                || ctx.fitWindow != baseFitWindow
            if changed {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .displayFilter:
            if ctx.filterToken > baseFilterToken {
                completeCurrentStep(closePanelOnAdvance: true)
            }
        case .orbDisplaysAndDone:
            if ctx.showingOverview {
                overviewWasOpened = true
            } else if overviewWasOpened {
                stepCompleted = true
                UINotificationFeedbackGenerator().notificationOccurred(.success)
            } else if liveDock?.allDisplays == nil && landscape && liveDock?.fold != nil {
                if ctx.dockFolded != baseFolded || ctx.orbFractionKey != baseOrbKey {
                    stepCompleted = true
                    UINotificationFeedbackGenerator().notificationOccurred(.success)
                }
            }
        default:
            break
        }
    }

    private func completeCurrentStep(closePanelOnAdvance: Bool) {
        guard !stepCompleted else { return }
        stepCompleted = true
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        advanceTask?.cancel()
        advanceTask = Task { @MainActor in
            try? await Task.sleep(nanoseconds: 580_000_000)
            guard !Task.isCancelled else { return }
            if closePanelOnAdvance { onClosePanel() }
            withAnimation(.spring(response: 0.34, dampingFraction: 0.86)) {
                if stepIndex + 1 < TutorialStep.total {
                    stepIndex += 1
                } else {
                    onFinish()
                }
            }
        }
    }

    private func goToNext(closePanel: Bool = false) {
        advanceTask?.cancel()
        if closePanel { onClosePanel() }
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        withAnimation(.spring(response: 0.34, dampingFraction: 0.86)) {
            if stepIndex + 1 < TutorialStep.total {
                stepIndex += 1
            } else {
                onFinish()
            }
        }
    }

    private func goToBack() {
        advanceTask?.cancel()
        if stepIndex > 0 {
            if step == .modeTrackpadSwitch || step == .modeFullSwitch || step == .displayQuality || step == .controlCenter {
                onClosePanel()
            }
            withAnimation(.spring(response: 0.34, dampingFraction: 0.86)) {
                stepIndex -= 1
            }
        }
    }

    // MARK: - Live Touch-Passthrough Overlay

    private func liveBody(dock: DockLayout, ctx: TutorialLiveContext, size: CGSize, edges: EdgeInsets) -> some View {
        // Hide dimming while the user views the live All Displays overview on step 13.
        if step == .orbDisplaysAndDone && ctx.showingOverview {
            return AnyView(
                VStack {
                    Spacer()
                    Label(mobileActionLabel("已完成，关闭总览后继续", "Done — close overview to continue"), systemImage: "checkmark")
                        .font(.caption.weight(.semibold))
                        .padding(.horizontal, 14)
                        .frame(minHeight: 34)
                        .remoteSurface(Capsule(), interactive: false)
                        .padding(.bottom, max(edges.bottom, 14))
                        .allowsHitTesting(false)
                }
                .frame(width: size.width, height: size.height)
            )
        }

        let targets = liveTargets(dock: dock, ctx: ctx, size: size, edges: edges)
        let arrowTargets = targets.filter { !$0.isCanvas && $0.showArrow }
        let isOpenPanelStep = ctx.panel != nil && (
            step == .modeTrackpadSwitch || step == .modeFullSwitch ||
            step == .displayQuality || step == .displayFilter || step == .controlCenter
        )
        var avoidRects = targets.map(\.rect)
        if landscape && (step == .modeTrackpadTry || isOpenPanelStep) {
            if let bar = dock.bar { avoidRects.append(bar) }
            if let fold = dock.fold { avoidRects.append(fold) }
        }
        let wantsTop = step.prefersTop(panel: ctx.panel)
        let preferred = preferredLiveCardSize(step: step, ctx: ctx, size: size, landscape: landscape)
        let rawCardRect = TutorialCardLayout.place(
            in: size,
            safeTop: edges.top,
            safeBottom: edges.bottom,
            safeLeading: edges.leading,
            safeTrailing: edges.trailing,
            landscape: landscape,
            avoid: avoidRects,
            preferredSize: preferred,
            preferTop: wantsTop
        )
        let cardRect: CGRect = {
            if step == .modeTrackpadTry,
               let padTarget = arrowTargets.first?.rect,
               rawCardRect.intersects(padTarget),
               rawCardRect.minX < padTarget.minX {
                let trimmedW = padTarget.minX - rawCardRect.minX - 14
                if trimmedW >= 164 && rawCardRect.maxX - padTarget.minX <= 16 {
                    return CGRect(x: rawCardRect.minX, y: rawCardRect.minY, width: trimmedW, height: rawCardRect.height)
                }
            }
            return rawCardRect
        }()
        let arrowCardRect: CGRect = {
            if let m = measuredCardRect, m.width > 10, m.height > 10,
               cardRect.insetBy(dx: -4, dy: -4).contains(CGPoint(x: m.midX, y: m.midY)) {
                return m
            }
            return cardRect
        }()
        let openPanelOverlaps = ctx.panel != nil && (
            targets.contains(where: { !$0.isCanvas && cardRect.intersects($0.rect) }) ||
            (isOpenPanelStep && avoidRects.contains(where: { cardRect.intersects($0) }))
        )
        let trackpadHitsDock = step == .modeTrackpadTry && landscape &&
            [dock.bar, dock.fold].compactMap { $0 }.contains(where: { cardRect.intersects($0) })
        if trackpadHitsDock {
            let copy = stepCopy(ctx: ctx, isLive: true)
            let controls = [dock.bar, dock.fold].compactMap { $0 }
            let ctrlMidY = controls.map(\.midY).reduce(0, +) / CGFloat(max(1, controls.count))
            let bannerAtTop = ctrlMidY > size.height * 0.5
            let safeLead = max(edges.leading, 8)
            let padLeft = arrowTargets.first?.rect.minX ?? (size.width - max(edges.trailing, 8))
            let maxBannerW = max(140, padLeft - 8 - safeLead)
            return AnyView(
                VStack(spacing: 0) {
                    if !bannerAtTop { Spacer(minLength: 0) }
                    HStack(spacing: 8) {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(copy.title).font(.caption.weight(.semibold)).lineLimit(1)
                            Text(copy.detail).font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                        }
                        Spacer(minLength: 4)
                        Button(mobileActionLabel("跳过", "Skip")) { onFinish() }
                            .font(.caption).foregroundStyle(.secondary).padding(.horizontal, 6)
                        Button(mobileActionLabel("继续", "Next")) {
                            completeCurrentStep(closePanelOnAdvance: false)
                        }
                        .font(.caption.weight(.semibold))
                        .padding(.horizontal, 12).padding(.vertical, 6)
                        .background(Color.accentColor, in: Capsule())
                        .foregroundStyle(.white)
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 7)
                    .remoteSurface(RoundedRectangle(cornerRadius: 14, style: .continuous))
                    .frame(maxWidth: maxBannerW)
                    .padding(.leading, safeLead)
                    .padding(.top, bannerAtTop ? max(edges.top, 6) : 0)
                    .padding(.bottom, bannerAtTop ? 0 : max(edges.bottom, 6))
                    .frame(maxWidth: .infinity, alignment: .leading)
                    if bannerAtTop { Spacer(minLength: 0) }
                }
                .frame(width: size.width, height: size.height)
                .allowsHitTesting(true)
            )
        }
        if openPanelOverlaps && (
            step == .modeTrackpadSwitch || step == .modeFullSwitch ||
            step == .displayQuality || step == .displayFilter || step == .controlCenter
        ) {
            let copy = stepCopy(ctx: ctx, isLive: true)
            let shouldClose = step == .modeTrackpadSwitch || step == .modeFullSwitch || step == .displayFilter || step == .controlCenter
            let sideControls = [dock.bar, dock.fold].compactMap { $0 }
            let leftEdge = ([dock.panel] + sideControls.filter { $0.maxX <= dock.panel.minX + 16 }).map(\.minX).min() ?? dock.panel.minX
            let rightEdge = ([dock.panel] + sideControls.filter { $0.minX >= dock.panel.maxX - 16 }).map(\.maxX).max() ?? dock.panel.maxX
            let leftCorridor = leftEdge - max(edges.leading, 8) - 16
            let rightCorridor = size.width - max(edges.trailing, 8) - 16 - rightEdge
            let useSideBanner = hasBezels && max(leftCorridor, rightCorridor) >= 120
            let controlsMinX = sideControls.map(\.minX).min() ?? size.width
            let controlsMaxX = sideControls.map(\.maxX).max() ?? 0
            let orbLeftCorr = controlsMinX - max(edges.leading, 8) - 16
            let orbRightCorr = size.width - max(edges.trailing, 8) - 16 - controlsMaxX
            let useOrbSideBanner = hasBezels && !useSideBanner && dock.panel.height < 145 && max(orbLeftCorr, orbRightCorr) >= 160
            let bannerAtTop = useOrbSideBanner
                ? (dock.panel.midY > size.height * 0.5)
                : (!hasBezels || (dock.fold.map { $0.minY >= dock.panel.maxY } ?? true))
            let orbSideLeft = orbLeftCorr >= orbRightCorr
            return AnyView(
                VStack(spacing: 0) {
                    if !bannerAtTop { Spacer(minLength: 0) }
                    HStack(spacing: 8) {
                        if useSideBanner {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(copy.title).font(.caption.weight(.semibold)).lineLimit(2)
                                Text(copy.detail).font(.caption2).foregroundStyle(.secondary).lineLimit(3)
                                HStack(spacing: 8) {
                                    Button(mobileActionLabel("跳过", "Skip")) { onFinish() }
                                        .font(.caption2).foregroundStyle(.secondary)
                                    Button(mobileActionLabel("继续", "Next")) {
                                        completeCurrentStep(closePanelOnAdvance: shouldClose)
                                    }
                                    .font(.caption.weight(.semibold))
                                    .padding(.horizontal, 10).padding(.vertical, 4)
                                    .background(Color.accentColor, in: Capsule())
                                    .foregroundStyle(.white)
                                }
                            }
                            .frame(maxWidth: max(leftCorridor, rightCorridor), alignment: .leading)
                        } else {
                            VStack(alignment: .leading, spacing: 1) {
                                Text(copy.title).font(.caption.weight(.semibold)).lineLimit(1)
                                Text(copy.detail).font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                            }
                            Spacer(minLength: 4)
                            Button(mobileActionLabel("跳过", "Skip")) { onFinish() }
                                .font(.caption).foregroundStyle(.secondary).padding(.horizontal, 6)
                            Button(mobileActionLabel("继续", "Next")) {
                                completeCurrentStep(closePanelOnAdvance: shouldClose)
                            }
                            .font(.caption.weight(.semibold))
                            .padding(.horizontal, 12).padding(.vertical, 6)
                            .background(Color.accentColor, in: Capsule())
                            .foregroundStyle(.white)
                        }
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 7)
                    .remoteSurface(RoundedRectangle(cornerRadius: 14, style: .continuous))
                    .frame(maxWidth: useSideBanner ? max(leftCorridor, rightCorridor) : (useOrbSideBanner ? max(orbLeftCorr, orbRightCorr) : dock.panel.width))
                    .padding(.leading, useSideBanner ? (leftCorridor >= rightCorridor ? max(edges.leading, 8) : 0) : (useOrbSideBanner ? (orbSideLeft ? max(edges.leading, 8) : 0) : dock.panel.minX))
                    .padding(.trailing, useSideBanner ? (leftCorridor >= rightCorridor ? 0 : max(edges.trailing, 8)) : (useOrbSideBanner ? (orbSideLeft ? 0 : max(edges.trailing, 8)) : max(0, size.width - dock.panel.maxX)))
                    .padding(.top, bannerAtTop ? max(edges.top, 6) : 0)
                    .padding(.bottom, bannerAtTop ? 0 : max(edges.bottom, 6))
                    .frame(maxWidth: .infinity, alignment: useSideBanner ? (leftCorridor >= rightCorridor ? .leading : .trailing) : (useOrbSideBanner ? (orbSideLeft ? .leading : .trailing) : .leading))
                    if bannerAtTop { Spacer(minLength: 0) }
                }
                .frame(width: size.width, height: size.height)
                .allowsHitTesting(true)
            )
        }
        let arrows = arrowTargets.map {
            TutorialCardLayout.arrowAnchor(from: arrowCardRect, toward: $0.rect, slotOffset: $0.slotOffset)
        }
        let cutoutRects = targets.map { ($0.rect, $0.cornerRadius) }

        return AnyView(
            ZStack(alignment: .topLeading) {
                // Zero-dimming on open-canvas gesture steps so the main desktop picture stays 100% clear!
                if !step.isOpenCanvas(landscape: hasBezels) {
                    if !cutoutRects.isEmpty {
                        EvenOddCutoutShape(rects: cutoutRects)
                            .fill(Color.black.opacity(0.40), style: FillStyle(eoFill: true))
                            .frame(width: size.width, height: size.height)
                            .allowsHitTesting(false)
                    } else if step == .welcome {
                        Color.black.opacity(0.32)
                            .frame(width: size.width, height: size.height)
                            .allowsHitTesting(false)
                    }
                }

                // Hairline white borders around active cutouts (true circles when round).
                ForEach(Array(targets.enumerated()), id: \.offset) { _, target in
                    if !target.isCanvas {
                        let isRound = target.cornerRadius >= min(target.rect.width, target.rect.height) * 0.5 - 0.5
                        Group {
                            if isRound {
                                Circle().strokeBorder(Color.white.opacity(0.90), lineWidth: 1.5)
                            } else {
                                RoundedRectangle(cornerRadius: target.cornerRadius, style: .circular)
                                    .strokeBorder(Color.white.opacity(0.90), lineWidth: 1.5)
                            }
                        }
                        .shadow(color: .black.opacity(0.35), radius: 3)
                        .frame(width: max(8, target.rect.width), height: max(8, target.rect.height))
                        .padding(.leading, target.rect.minX)
                        .padding(.top, target.rect.minY)
                        .frame(width: size.width, height: size.height, alignment: .topLeading)
                        .allowsHitTesting(false)
                    }
                    if target.showScrollDot {
                        let span = min(76, max(18, target.rect.height * 0.28))
                        Circle()
                            .fill(Color.white.opacity(0.92))
                            .frame(width: 8, height: 8)
                            .shadow(color: .black.opacity(0.35), radius: 2)
                            .position(x: target.rect.midX, y: target.rect.midY + scrollOffset * span)
                            .frame(width: size.width, height: size.height, alignment: .topLeading)
                            .allowsHitTesting(false)
                    }
                }

                ForEach(Array(arrows.enumerated()), id: \.offset) { _, arrow in
                    MinimalCurvedArrowView(arrow: arrow, progress: arrowProgress, pulse: pulse)
                        .frame(width: size.width, height: size.height, alignment: .topLeading)
                }

                // Delicate non-hit-testing touch cue on Direct Touch open-canvas step.
                if step == .modeDirect && dock.canvas.maxY > cardRect.maxY + 72 {
                    let cueY = min(max(cardRect.maxY + 48, size.height * 0.56), dock.canvas.maxY - 40)
                    let cueX = dock.canvas.midX
                    ZStack {
                        Circle()
                            .strokeBorder(Color.white.opacity(pulse ? 0.72 : 0.24), lineWidth: 1.5)
                            .frame(width: pulse ? 42 : 24, height: pulse ? 42 : 24)
                        Circle()
                            .fill(Color.white.opacity(0.86))
                            .frame(width: 9, height: 9)
                            .shadow(color: .black.opacity(0.35), radius: 3)
                    }
                    .position(x: cueX, y: cueY)
                    .frame(width: size.width, height: size.height, alignment: .topLeading)
                    .allowsHitTesting(false)
                }

                // Inner accent spotlight clipped to the open Display panel bounds around `画面滤镜`.
                if step == .displayFilter, ctx.panel == .display,
                   let f = ctx.measuredFrames["display.filter"],
                   let p = ctx.measuredFrames["panel.open"] {
                    let vis = f.intersection(p.insetBy(dx: 4, dy: 4))
                    if !vis.isNull && vis.width > 40 && vis.height >= 24 {
                        let ring = vis.insetBy(dx: -4, dy: -2)
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .fill(Color.accentColor.opacity(0.09))
                            .overlay(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .strokeBorder(Color.accentColor, lineWidth: 2)
                            )
                            .frame(width: ring.width, height: ring.height)
                            .padding(.leading, ring.minX)
                            .padding(.top, ring.minY)
                            .frame(width: size.width, height: size.height, alignment: .topLeading)
                            .allowsHitTesting(false)
                    }
                }

                // Content-hugging Apple TipKit popover card (centered unless step operates/alters the screen).
                let cardAlign: Alignment = wantsTop ? .top : .center
                let isTinyCard = cardRect.width < 205 || cardRect.height < 165
                guideCard(ctx: ctx, compact: landscape || cardRect.width < 236 || cardRect.height < 185, isLive: true, tiny: isTinyCard)
                    .frame(width: cardRect.width)
                    .frame(maxHeight: cardRect.height, alignment: cardAlign)
                    .frame(width: cardRect.width, height: cardRect.height, alignment: cardAlign)
                    .padding(.leading, cardRect.minX)
                    .padding(.top, cardRect.minY)
                    .frame(width: size.width, height: size.height, alignment: .topLeading)
            }
            .frame(width: size.width, height: size.height, alignment: .topLeading)
            .onPreferenceChange(TutorialCardFrameKey.self) { next in
                if let next { measuredCardRect = next }
            }
        )
    }

    private enum CardTier { case compact, standard, rich }

    private func cardTier(for step: TutorialStep, ctx: TutorialLiveContext?) -> CardTier {
        switch step {
        case .welcome, .modeTrackpadTry, .gestureZoomAndDrag:
            return .rich
        case .modeDirect, .gestureThreeFinger, .orbDisplaysAndDone:
            return .standard
        case .modeFullSwitch:
            return ctx?.panel == .input ? .compact : .standard
        case .displayQuality, .displayFilter:
            return ctx?.panel == .display ? .standard : .compact
        case .controlCenter:
            return ctx?.panel == .controls ? .standard : .compact
        case .landscapeLeftKey, .landscapeRightKey:
            return landscape ? .compact : .standard
        case .modeTrackpadSwitch, .rotateLandscape, .landscapeRightScroll:
            return .compact
        }
    }

    private func preferredLiveCardSize(step: TutorialStep, ctx: TutorialLiveContext?, size: CGSize, landscape: Bool) -> CGSize {
        let tier = cardTier(for: step, ctx: ctx)
        let hasPortraitOpenPanel = !landscape && ctx?.panel != nil && (
            step == .modeTrackpadSwitch || step == .modeFullSwitch
                || step == .displayQuality || step == .displayFilter || step == .controlCenter
        )
        if hasPortraitOpenPanel {
            return CGSize(width: min(334, size.width - 40), height: min(216, max(168, size.height * 0.26)))
        }
        if landscape {
            switch tier {
            case .compact:
                return CGSize(width: min(244, max(206, size.width * 0.28)), height: min(186, max(136, size.height * 0.56)))
            case .standard:
                return CGSize(width: min(296, max(236, size.width * 0.35)), height: min(256, max(168, size.height * 0.70)))
            case .rich:
                return CGSize(width: min(326, max(254, size.width * 0.38)), height: min(272, max(180, size.height * 0.74)))
            }
        }
        switch tier {
        case .compact:
            return CGSize(width: min(268, size.width - 72), height: min(194, max(142, size.height * 0.28)))
        case .standard:
            return CGSize(width: min(312, size.width - 48), height: min(266, max(172, size.height * 0.38)))
        case .rich:
            return CGSize(width: min(334, size.width - 36), height: min(298, max(196, size.height * 0.42)))
        }
    }

    private func liveTargets(dock: DockLayout, ctx: TutorialLiveContext, size: CGSize, edges: EdgeInsets) -> [TutorialTarget] {
        let w = size.width
        let h = size.height
        let m = ctx.measuredFrames
        let hasLandscapeBezels = dock.leftBezel > 0 || dock.rightBezel > 0
        func rectTarget(_ key: String, fallback: CGRect?, inset: CGFloat = -2, radius: CGFloat = 14, showArrow: Bool = true) -> [TutorialTarget] {
            guard let r = m[key] ?? fallback else { return [] }
            return [TutorialTarget(rect: r.insetBy(dx: inset, dy: inset), cornerRadius: radius, slotOffset: 0, showScrollDot: false, isCanvas: false, showArrow: showArrow)]
        }
        func circleTarget(_ key: String, fallback: CGRect?, inset: CGFloat = -3) -> [TutorialTarget] {
            guard let r = m[key] ?? fallback else { return [] }
            let box = r.insetBy(dx: inset, dy: inset)
            return [TutorialTarget(rect: box, cornerRadius: min(box.width, box.height) * 0.5, slotOffset: 0, showScrollDot: false, isCanvas: false)]
        }
        func panelTarget(isDisplay: Bool, isInput: Bool) -> [TutorialTarget] {
            let r = m["panel.open"] ?? TutorialCardLayout.estimatedOpenPanelRect(dock: dock, landscape: landscape, screenHeight: h, isDisplay: isDisplay, isInput: isInput)
            return [TutorialTarget(rect: r, cornerRadius: Corner.large, slotOffset: 0, showScrollDot: false, isCanvas: false)]
        }

        switch step {
        case .welcome, .modeDirect, .gestureZoomAndDrag, .gestureThreeFinger:
            return []
        case .modeTrackpadTry:
            let fallbackPad = TrackpadLayout(in: dock.canvas.size, video: .zero, zoom: 1, enabled: true, landscape: landscape, typing: false)
            let padFrame: CGRect? = m["pad.surface"] ?? {
                guard fallbackPad.visible else { return nil }
                if landscape {
                    let rx = dock.canvas.maxX - fallbackPad.right + fallbackPad.margin
                    let rw = max(44, fallbackPad.right - fallbackPad.margin * 2 - TrackpadLayout.strip)
                    return CGRect(x: rx, y: dock.canvas.minY + 8, width: rw, height: max(44, dock.canvas.height - 16))
                } else {
                    let py = dock.canvas.maxY - fallbackPad.surface
                    let pw = max(44, dock.canvas.width - fallbackPad.margin * 2 - TrackpadLayout.strip)
                    return CGRect(x: dock.canvas.minX + fallbackPad.margin, y: py + 8, width: pw, height: max(44, fallbackPad.surface - 8))
                }
            }()
            let stripFrame: CGRect? = m["pad.scrollStrip"] ?? {
                guard fallbackPad.visible else { return nil }
                let sx = dock.canvas.maxX - fallbackPad.margin - TrackpadLayout.strip
                if landscape {
                    return CGRect(x: sx, y: dock.canvas.minY + 8, width: TrackpadLayout.strip, height: max(44, dock.canvas.height - 16))
                } else {
                    let py = dock.canvas.maxY - fallbackPad.surface
                    return CGRect(x: sx, y: py + 8, width: TrackpadLayout.strip, height: max(44, fallbackPad.surface - 8))
                }
            }()
            var list: [TutorialTarget] = []
            if let pf = padFrame {
                list.append(TutorialTarget(rect: pf.insetBy(dx: -2, dy: -2), cornerRadius: Corner.large, showArrow: true))
            }
            if let sf = stripFrame {
                list.append(TutorialTarget(rect: sf.insetBy(dx: -2, dy: -2), cornerRadius: Corner.large, showScrollDot: true, showArrow: false))
            }
            return list
        case .modeTrackpadSwitch, .modeFullSwitch:
            if ctx.panel == .input { return panelTarget(isDisplay: false, isInput: true) }
            if hasLandscapeBezels && ctx.dockFolded { return circleTarget("dock.orb", fallback: dock.fold) }
            return rectTarget("dock.input", fallback: dock.barItemRect(index: hasLandscapeBezels ? 2 : 3, landscape: hasLandscapeBezels))
        case .rotateLandscape:
            if landscape { return [] }
            return rectTarget("dock.rotate", fallback: dock.barItemRect(index: 1, landscape: false))
        case .landscapeLeftKey:
            guard hasLandscapeBezels, let r = m["bezel.leftKey"] ?? dock.leftKey else { return [] }
            return [TutorialTarget(rect: r, cornerRadius: 10, slotOffset: -10, showScrollDot: false, isCanvas: false)]
        case .landscapeRightKey:
            guard hasLandscapeBezels, let r = m["bezel.rightKey"] ?? dock.rightKey else { return [] }
            return [TutorialTarget(rect: r, cornerRadius: 10, slotOffset: 10, showScrollDot: false, isCanvas: false)]
        case .landscapeRightScroll:
            if hasLandscapeBezels, let r = m["bezel.rightScroll"] ?? dock.rightScroll {
                return [TutorialTarget(rect: r, cornerRadius: 10, slotOffset: 0, showScrollDot: true, isCanvas: false)]
            }
            let r = CGRect(x: dock.canvas.maxX - 48, y: dock.canvas.minY + 6, width: 44, height: max(80, dock.canvas.height - 12))
            return [TutorialTarget(rect: r, cornerRadius: 12, slotOffset: 0, showScrollDot: true, isCanvas: false)]
        case .displayQuality, .displayFilter:
            if ctx.panel == .display { return panelTarget(isDisplay: true, isInput: false) }
            if hasLandscapeBezels && ctx.dockFolded { return circleTarget("dock.orb", fallback: dock.fold) }
            return rectTarget("dock.display", fallback: dock.barItemRect(index: 0, landscape: hasLandscapeBezels))
        case .controlCenter:
            if ctx.panel == .controls { return panelTarget(isDisplay: false, isInput: false) }
            if hasLandscapeBezels && ctx.dockFolded { return circleTarget("dock.orb", fallback: dock.fold) }
            return circleTarget("dock.controls", fallback: dock.barItemRect(index: hasLandscapeBezels ? 1 : 2, landscape: hasLandscapeBezels))
        case .orbDisplaysAndDone:
            if let all = m["dock.allDisplays"] ?? dock.allDisplays {
                return circleTarget("dock.allDisplays", fallback: all)
            }
            if hasLandscapeBezels, let fold = m["dock.orb"] ?? dock.fold {
                return circleTarget("dock.orb", fallback: fold)
            }
            return []
        }
    }

    // MARK: - Content-Hugging Apple TipKit Card (Integrated Progress Bar)

    private func guideCard(ctx: TutorialLiveContext?, compact: Bool, isLive: Bool, tiny: Bool = false) -> some View {
        let copy = stepCopy(ctx: ctx, isLive: isLive)
        let isWaitingAction = isInteractiveWaiting(ctx: ctx, isLive: isLive)
        let tightPanel = isLive && !compact && ctx?.panel != nil
        let pad: CGFloat = tiny ? 9 : (tightPanel ? 12 : (compact ? 14 : 16))
        let shape = RoundedRectangle(cornerRadius: tiny ? 16 : 20, style: .continuous)
        let progress = Double(stepIndex + 1) / Double(TutorialStep.total)
        let bodyStack = VStack(alignment: .leading, spacing: tiny ? 5 : (tightPanel ? 6 : 9)) {
            Text(copy.detail)
                .font(tiny ? .system(size: 12.5) : (tightPanel || compact ? .system(size: 13.5) : .system(size: 14.5)))
                .lineSpacing(tiny ? 1.5 : (tightPanel ? 2.0 : 3.0))
                .foregroundStyle(Color.primary.opacity(0.76))
                .fixedSize(horizontal: false, vertical: true)

            stepAuxiliaryContent(ctx: ctx, compact: compact, isLive: isLive, tiny: tiny)
        }
        .frame(maxWidth: .infinity, alignment: .leading)

        return VStack(alignment: .leading, spacing: tiny ? 5 : (tightPanel ? 7 : (compact ? 9 : 11))) {
            VStack(alignment: .leading, spacing: tiny ? 3 : 5) {
                HStack(spacing: 6) {
                    Text(step.chapterLabel)
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(Color.secondary)
                        .lineLimit(1)
                    Spacer(minLength: 4)
                    if stepCompleted {
                        Label(mobileActionLabel("已完成", "Done"), systemImage: "checkmark")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(Color.accentColor)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 2)
                            .background(Color.accentColor.opacity(0.12), in: Capsule())
                            .transition(.opacity.combined(with: .scale(scale: 0.9)))
                    } else {
                        HStack(spacing: 5) {
                            if isWaitingAction {
                                Circle()
                                    .fill(Color.accentColor)
                                    .frame(width: 5.5, height: 5.5)
                                    .opacity(pulse ? 1.0 : 0.35)
                            }
                            Text("\(stepIndex + 1)/\(TutorialStep.total)")
                                .font(.system(size: 11, weight: .medium).monospacedDigit())
                                .foregroundStyle(.secondary)
                        }
                    }
                }
                GeometryReader { geo in
                    ZStack(alignment: .leading) {
                        Capsule().fill(Color.primary.opacity(0.08))
                        Capsule()
                            .fill(Color.accentColor)
                            .frame(width: max(6, geo.size.width * CGFloat(progress)))
                            .animation(.spring(response: 0.36, dampingFraction: 0.86), value: stepIndex)
                    }
                }
                .frame(height: 3)
                Text(copy.title)
                    .font(.system(size: tiny ? 13.5 : (compact ? 15.5 : 17), weight: .semibold))
                    .foregroundStyle(.primary)
                    .lineLimit(tiny ? 1 : 2)
                    .minimumScaleFactor(tiny ? 0.8 : 1.0)
                    .padding(.top, tiny ? 0 : 1)
            }

            ViewThatFits(in: .vertical) {
                bodyStack
                ScrollView(.vertical, showsIndicators: tiny || compact) {
                    bodyStack
                }
            }

            footerRow(ctx: ctx, compact: compact, isLive: isLive, isWaitingAction: isWaitingAction, tiny: tiny)
        }
        .padding(pad)
        .remoteSurface(shape)
        .overlay(shape.strokeBorder(Color.primary.opacity(0.10), lineWidth: 0.6).allowsHitTesting(false))
        .background {
            if isLive {
                GeometryReader { g in
                    let f = g.frame(in: .named("streamStage"))
                    Color.clear.preference(
                        key: TutorialCardFrameKey.self,
                        value: (f.width > 10 && f.height > 10) ? f : nil
                    )
                }
            }
        }
        .shadow(color: .black.opacity(0.20), radius: 16, y: 7)
    }

    private func isInteractiveWaiting(ctx: TutorialLiveContext?, isLive: Bool) -> Bool {
        guard isLive else {
            return step != .welcome && step != .orbDisplaysAndDone && step != .controlCenter
        }
        switch step {
        case .welcome, .orbDisplaysAndDone:
            return false
        case .controlCenter:
            return ctx?.panel != .controls
        default:
            return true
        }
    }

    @ViewBuilder
    private func gestureChip(_ key: String, _ value: String) -> some View {
        HStack(spacing: 4) {
            Text(key)
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(.primary)
            Text(value)
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
        }
        .lineLimit(1)
        .minimumScaleFactor(0.82)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(Color.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }

    @ViewBuilder
    private func landscapeBezelDiagram(highlightTop: Bool) -> some View {
        HStack(spacing: 10) {
            ZStack(alignment: .leading) {
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .fill(Color.primary.opacity(0.06))
                    .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(Color.primary.opacity(0.18), lineWidth: 1))
                VStack(spacing: 2) {
                    RoundedRectangle(cornerRadius: 3, style: .continuous)
                        .fill(highlightTop ? Color.accentColor : Color.primary.opacity(0.10))
                        .frame(width: 12, height: 15)
                    RoundedRectangle(cornerRadius: 3, style: .continuous)
                        .fill(!highlightTop ? Color.accentColor : Color.primary.opacity(0.10))
                        .frame(width: 12, height: 15)
                }
                .padding(.leading, 4)
                RoundedRectangle(cornerRadius: 3, style: .continuous)
                    .fill(Color.primary.opacity(0.08))
                    .frame(width: 46, height: 32)
                    .padding(.leading, 20)
            }
            .frame(width: 74, height: 42)
            VStack(alignment: .leading, spacing: 2) {
                Text(highlightTop ? mobileActionLabel("横屏左上 · 左键", "Landscape top-left · Left") : mobileActionLabel("横屏左下 · 右键", "Landscape bottom-left · Right"))
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(.primary)
                Text(highlightTop ? mobileActionLabel("左侧边框上半区按下即触发", "Upper half of the left bezel") : mobileActionLabel("左侧边框下半区按下即触发", "Lower half of the left bezel"))
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .background(Color.primary.opacity(0.045), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    }

    @ViewBuilder
    private func stepAuxiliaryContent(ctx: TutorialLiveContext?, compact: Bool, isLive: Bool, tiny: Bool = false) -> some View {
        switch step {
        case .welcome:
            let items = [
                mobileActionLabel("三种输入模式：轻点单击 + 小按钮智能吸附", "3 input modes: tap-to-click & TapMagnet"),
                mobileActionLabel("横屏隐形侧边键 + 120 Hz 电脑级惯性滚轮", "Edge keys + 120 Hz inertia scroll"),
                mobileActionLabel("无损捏合缩放、轻震拖动与三指手势", "Pinch zoom, haptic drag & 3-finger gestures"),
                mobileActionLabel("本机 6 种护眼滤镜、切线路、麦克风与真多屏", "6 local filters, routes, mic & All Displays")
            ]
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Array(items.enumerated()), id: \.offset) { idx, label in
                    HStack(spacing: 7) {
                        Text("\(idx + 1)")
                            .font(.system(size: 11, weight: .semibold).monospacedDigit())
                            .foregroundStyle(Color.accentColor)
                            .frame(width: 18, height: 18)
                            .background(Color.accentColor.opacity(0.12), in: Circle())
                        Text(label)
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(.primary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
        case .modeTrackpadTry:
            if tiny {
                VStack(spacing: 4) {
                    gestureChip(mobileActionLabel("轻点 (Tap)", "Tap"), mobileActionLabel("单击", "Click"))
                    gestureChip(mobileActionLabel("连点两下", "2× tap"), mobileActionLabel("双击", "Double"))
                    gestureChip(mobileActionLabel("双指轻点", "2-finger"), mobileActionLabel("右键", "Right"))
                    gestureChip(mobileActionLabel("单指滑动", "Slide"), mobileActionLabel("移指针/滚页", "Move/Scroll"))
                }
            } else {
                VStack(spacing: 6) {
                    HStack(spacing: 6) {
                        gestureChip(mobileActionLabel("轻点 (Tap)", "Tap"), mobileActionLabel("单击", "Click"))
                        gestureChip(mobileActionLabel("连点两下", "2× tap"), mobileActionLabel("双击", "Double"))
                    }
                    HStack(spacing: 6) {
                        gestureChip(mobileActionLabel("双指轻点", "2-finger"), mobileActionLabel("右键", "Right"))
                        gestureChip(mobileActionLabel("单指滑动", "Slide"), mobileActionLabel("移指针/滚页", "Move/Scroll"))
                    }
                }
            }
        case .modeFullSwitch:
            if isLive, ctx?.panel != .input {
                Button {
                    onSetTouchMode(.fullTrackpad)
                    completeCurrentStep(closePanelOnAdvance: true)
                } label: {
                    Text(mobileActionLabel("直接切到「全屏触控板」", "Switch to Full Trackpad"))
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Color.accentColor)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(Color.accentColor.opacity(0.12), in: Capsule())
                }
                .buttonStyle(.plain)
            }
        case .landscapeLeftKey, .landscapeRightKey:
            if isLive && !hasBezels {
                VStack(alignment: .leading, spacing: 8) {
                    landscapeBezelDiagram(highlightTop: step == .landscapeLeftKey)
                    Button(action: onRotate) {
                        HStack(spacing: 5) {
                            Image(systemName: "rotate.right").font(.system(size: 11, weight: .semibold))
                            Text(mobileActionLabel("旋转横屏试试", "Rotate to try"))
                        }
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Color.accentColor)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(Color.accentColor.opacity(0.12), in: Capsule())
                    }
                    .buttonStyle(.plain)
                }
            }
        case .gestureZoomAndDrag:
            VStack(spacing: 6) {
                HStack(spacing: 6) {
                    gestureChip(mobileActionLabel("双指捏合", "Pinch"), mobileActionLabel("缩放平移", "Zoom & pan"))
                    gestureChip(mobileActionLabel("双击按住", "Tap+hold"), mobileActionLabel("轻震拖动", "Haptic drag"))
                }
                HStack(spacing: 6) {
                    gestureChip(mobileActionLabel("双指轻点", "2-finger"), mobileActionLabel("任意右键", "Right click"))
                    gestureChip(mobileActionLabel("单指连点", "2× tap"), mobileActionLabel("双击打开", "Double click"))
                }
            }
        case .gestureThreeFinger:
            VStack(alignment: .leading, spacing: 5) {
                HStack(alignment: .top, spacing: 6) {
                    Text(mobileActionLabel("三指轻点", "3-finger tap")).font(.system(size: 12, weight: .semibold)).foregroundStyle(.primary).fixedSize(horizontal: true, vertical: false)
                    Text(mobileActionLabel("随时呼出 / 收起键盘", "Toggle keyboard")).font(.system(size: 12)).foregroundStyle(.secondary)
                }
                HStack(alignment: .top, spacing: 6) {
                    Text(mobileActionLabel("三指滑动", "3-finger swipe")).font(.system(size: 12, weight: .semibold)).foregroundStyle(.primary).fixedSize(horizontal: true, vertical: false)
                    Text(mobileActionLabel("上滑多任务；Mac 切桌面 / Win 切窗口（手机四指切桌面）", "Overview; spaces & windows")).font(.system(size: 11.5)).foregroundStyle(.secondary)
                }
            }
        case .displayFilter:
            if ctx?.panel == .display || !isLive {
                let looks: [(String, Double)] = [
                    (mobileActionLabel("原画", "Orig"), 0.82),
                    (mobileActionLabel("锐化", "Sharp"), 0.65),
                    (mobileActionLabel("暖色", "Warm"), 0.56),
                    (mobileActionLabel("深色", "Dark"), 0.25),
                    (mobileActionLabel("鲜艳", "Vivid"), 0.45),
                    (mobileActionLabel("单色", "Mono"), 0.36)
                ]
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 5) {
                        ForEach(Array(looks.enumerated()), id: \.offset) { idx, item in
                            Button {
                                if !isLive {
                                    previewFilterIndex = idx
                                    completeCurrentStep(closePanelOnAdvance: false)
                                }
                            } label: {
                                HStack(spacing: 4) {
                                    Circle().fill(Color.primary.opacity(item.1)).frame(width: 6, height: 6)
                                    Text(item.0).font(.system(size: 11.5, weight: .medium)).foregroundStyle(.primary)
                                }
                                .padding(.horizontal, 7)
                                .padding(.vertical, 3.5)
                                .background(Color.primary.opacity(!isLive && previewFilterIndex == idx ? 0.16 : 0.06), in: Capsule())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
        case .controlCenter:
            if ctx?.panel == .controls || !isLive {
                let rows = [
                    (mobileActionLabel("线路", "Route"), mobileActionLabel("自动 / 直连 / Tailscale / 中继", "Auto / Direct / Relay")),
                    (mobileActionLabel("麦克风", "Mic"), mobileActionLabel("切出后台自动暂停并归还原麦", "Auto-pauses in background")),
                    (mobileActionLabel("工具", "Tools"), mobileActionLabel("防窥 · 锁屏解锁 · 文件相册 · 终端 · 剪贴板", "Privacy · Files · Term"))
                ]
                VStack(alignment: .leading, spacing: 5) {
                    ForEach(rows, id: \.0) { k, v in
                        HStack(spacing: 6) {
                            Text(k).font(.system(size: 12, weight: .semibold)).foregroundStyle(.primary).frame(width: 44, alignment: .leading)
                            Text(v).font(.system(size: 11.5)).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                }
            }
        case .orbDisplaysAndDone:
            if isPad {
                Text(mobileActionLabel("iPad 支持妙控键盘触控板与蓝牙鼠标悬停、滚轮和右键。", "iPad supports Magic Keyboard trackpad & mouse hover, scroll, and right click."))
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            }
            Text(mobileActionLabel("随时可在「操作 → 使用教程」重看，或在「主页设置 → 通用」打开「下次远控时显示教程」。", "Replay anytime in Input → Tutorial or enable Show tutorial next session in Home Settings."))
                .font(.system(size: 11.5))
                .foregroundStyle(.tertiary)
        default:
            EmptyView()
        }
    }

    private func footerRow(ctx: TutorialLiveContext?, compact: Bool, isLive: Bool, isWaitingAction: Bool, tiny: Bool = false) -> some View {
        let shouldClose = step == .modeTrackpadSwitch || step == .modeFullSwitch || step == .displayFilter || step == .controlCenter
        let btnH: CGFloat = tiny ? 26 : 32
        return HStack(spacing: tiny ? 5 : 8) {
            if stepIndex > 0 {
                Button(action: goToBack) {
                    Image(systemName: "chevron.left")
                        .font(.system(size: tiny ? 12 : 13, weight: .semibold))
                        .foregroundStyle(.secondary)
                        .frame(width: btnH, height: btnH)
                        .background(Color.primary.opacity(0.07), in: Circle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(mobileActionLabel("上一步", "Back"))
            }

            Spacer(minLength: 4)

            if step == .orbDisplaysAndDone {
                Button {
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    onFinish()
                } label: {
                    Text(tiny ? mobileActionLabel("完成", "Done") : mobileActionLabel("完成并开始使用", "Done"))
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Color.white)
                        .padding(.horizontal, tiny ? 12 : 18)
                        .frame(minHeight: tiny ? 26 : 34)
                        .background(Color.accentColor, in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("tutorial.done")
            } else {
                Button(action: onFinish) {
                    Text(compact ? mobileActionLabel("跳过", "Skip") : mobileActionLabel("跳过教程", "Skip tour"))
                        .font(.footnote.weight(.medium))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                        .padding(.horizontal, tiny ? 3 : (compact ? 4 : 8))
                        .frame(minHeight: btnH)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("tutorial.skip")

                let nextLabel: String = {
                    if step == .welcome { return mobileActionLabel("开始体验", "Start") }
                    if step == .displayQuality && ctx?.panel == .display {
                        return compact ? mobileActionLabel("滤镜", "Filters") : mobileActionLabel("继续 · 试滤镜", "Continue · Filters")
                    }
                    return tiny ? mobileActionLabel("继续", "Next") : mobileActionLabel("继续", "Continue")
                }()
                Button { goToNext(closePanel: shouldClose) } label: {
                    Text(nextLabel)
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Color.white)
                        .padding(.horizontal, tiny ? 9 : (compact ? 10 : 16))
                        .frame(minHeight: btnH)
                        .background(Color.accentColor, in: Capsule())
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("tutorial.next")
            }
        }
    }

    private func stepCopy(ctx: TutorialLiveContext?, isLive: Bool) -> (title: String, detail: String) {
        let folded = isLive && landscape && (ctx?.dockFolded == true)
        switch step {
        case .welcome:
            return (
                mobileActionLabel("欢迎体验 FastDesk", "Welcome to FastDesk"),
                mobileActionLabel(
                    "自研低延迟直连内核，最高 120/144 fps 与 4:4:4 彩字。每步任试一项，也可直接点「继续」。",
                    "Low-latency core up to 120/144 fps with 4:4:4 text. Try any one action or tap Continue."
                )
            )
        case .modeDirect:
            return (
                mobileActionLabel("直接触控（像平板）", "Direct Touch"),
                mobileActionLabel(
                    "指哪点哪，自带小按钮智能吸附；单指滑滚页，长按松手右键。",
                    "Tap anywhere with smart button magnet. Slide to scroll, long-press for right click."
                )
            )
        case .modeTrackpadSwitch:
            if ctx?.panel == .input {
                return (
                    mobileActionLabel("切到「触控板」", "Select Trackpad"),
                    mobileActionLabel(
                        "点击「下方/右侧触控板」进入触控板模式。",
                        "Tap Trackpad to enter Trackpad mode."
                    )
                )
            }
            return (
                mobileActionLabel("打开「操作」", "Open Input"),
                folded
                    ? mobileActionLabel("先展开右下浅蓝控制条，再点「操作」切换触控板。", "Expand the blue control tab, then tap Input.")
                    : mobileActionLabel("点「操作」切换触控板模式，也可调指针与滚轮速度。", "Tap Input to switch modes and adjust pointer or scroll speed.")
            )
        case .modeTrackpadTry:
            return (
                mobileActionLabel("触控板 · 点击与滑动", "Trackpad · Tap & Slide"),
                mobileActionLabel(
                    "竖线左侧单指移指针，右侧整列全高滚页（横屏最右黑边也可滚）；点触控板或画面都能单击，竖屏底键停 0.19s 拖动。",
                    "Slide left of the divider to move, scroll full-height on the right (or right bezel in landscape); tap to click, hold 0.19s on portrait keys to drag."
                )
            )
        case .modeFullSwitch:
            if ctx?.panel == .input {
                return (
                    mobileActionLabel("切到「全屏触控板」", "Select Full Trackpad"),
                    mobileActionLabel(
                        "点击「全屏触控板」，解锁整屏触控与横屏侧边键。",
                        "Tap Full Trackpad to unlock full-screen gestures and edge keys."
                    )
                )
            }
            return (
                mobileActionLabel("切换到「全屏触控板」", "Full Trackpad"),
                folded
                    ? mobileActionLabel("先展开悬浮球再点「操作」，或点下方一键切换。", "Open the orb then Input, or switch directly below.")
                    : mobileActionLabel("整屏都是触控板：滑动移指针、轻点单击、连点双击、双指右键，视野零遮挡。", "Whole screen is a trackpad: slide to move, tap to click, double-tap, 2-finger right click.")
            )
        case .rotateLandscape:
            return (
                mobileActionLabel("旋转至横屏", "Rotate to Landscape"),
                mobileActionLabel(
                    "点「旋转」或横握手机，解锁隐形侧边左右键与惯性滚轮。",
                    "Tap Rotate or turn sideways for edge mouse keys and inertia scroll."
                )
            )
        case .landscapeLeftKey:
            if isLive && !hasBezels {
                return (
                    mobileActionLabel("左键单击（竖屏 / 横屏）", "Left Click"),
                    mobileActionLabel(
                        "当前竖屏：直接轻点画面即左键。横屏后，左上角边缘解锁专属左键（微光+触感）。",
                        "In portrait, tap the picture to left-click. Rotate for the upper-left bezel key."
                    )
                )
            }
            return (
                mobileActionLabel("左上角 · 左键", "Upper-left · Left Click"),
                mobileActionLabel(
                    "轻按左上角触发左键（微光+触感）；直接点画面也同样单击。",
                    "Press the upper-left bezel for haptic left click — tapping the picture also clicks."
                )
            )
        case .landscapeRightKey:
            if isLive && !hasBezels {
                return (
                    mobileActionLabel("右键单击（竖屏 / 横屏）", "Right Click"),
                    mobileActionLabel(
                        "当前竖屏：双指轻点画面即右键。横屏后，左下角边缘解锁专属右键。",
                        "In portrait, tap with two fingers to right-click. Rotate for the lower-left bezel key."
                    )
                )
            }
            return (
                mobileActionLabel("左下角 · 右键", "Lower-left · Right Click"),
                mobileActionLabel(
                    "轻按左下角触发右键；任意位置双指轻点同样是右键。",
                    "Press the lower-left bezel for right click, or tap anywhere with two fingers."
                )
            )
        case .landscapeRightScroll:
            return (
                mobileActionLabel("右侧 · 惯性滚轮", "Right Edge · Scroll"),
                isLive && !hasBezels
                    ? mobileActionLabel(
                        "沿画面右侧边缘上下滑即可 120 Hz 惯性滚动，轻触即停；横屏时扩展至右侧边框。",
                        "Slide along the right side of the picture for 120 Hz inertia scrolling; expands to the bezel in landscape."
                    )
                    : mobileActionLabel(
                        "沿右侧边缘上下滑，120 Hz 电脑级惯性滚动、轻触即停；全屏、触控板与直触模式均可用。",
                        "Slide along the right bezel for 120 Hz inertia scrolling — works across all landscape touch modes."
                    )
            )
        case .gestureZoomAndDrag:
            return (
                mobileActionLabel("缩放与多指手势", "Zoom & Gestures"),
                mobileActionLabel(
                    "高倍清晰缩放 + 边缘自动平移拖选，细小按钮文字也能精准点选。",
                    "Sharp zoom with edge-pan drag selection for small controls and text."
                )
            )
        case .gestureThreeFinger:
            return (
                mobileActionLabel("三指轻点与滑动", "Three-Finger Gestures"),
                mobileActionLabel(
                    "不占画面的快捷手势，配合原生 PC 组合键栏输入高效顺手。",
                    "Fast gestures paired with the native PC modifier bar."
                )
            )
        case .displayQuality:
            if ctx?.panel == .display {
                return (
                    mobileActionLabel("画质、帧率与边框", "Quality, FPS & Backdrop"),
                    mobileActionLabel(
                        "「适应手机」自动匹配比例；独立调 30–144 fps、码率、4:4:4 彩字与灰/黑边框。",
                        "Fit phone adapts resolution; tune 30–144 fps, bitrate, 4:4:4 text, and edge backdrop independently."
                    )
                )
            }
            return (
                mobileActionLabel("打开「显示」", "Open Display"),
                folded
                    ? mobileActionLabel("先展开悬浮球，再点「显示」。", "Expand the orb, then tap Display.")
                    : mobileActionLabel("点「显示」调适应手机、144 fps、一体边框与本机滤镜。", "Tap Display for Fit phone, 144 fps, backdrop, and filters.")
            )
        case .displayFilter:
            if ctx?.panel == .display {
                return (
                    mobileActionLabel("试试「画面滤镜」", "Display Filters"),
                    mobileActionLabel(
                        "点高亮「画面滤镜」切换并调强度，手机实时渲染不改电脑屏。",
                        "Tap the highlighted filter for 6 real-time device-side looks."
                    )
                )
            }
            return (
                mobileActionLabel("打开「显示」调滤镜", "Open Display for Filters"),
                folded
                    ? mobileActionLabel("先展开悬浮球，再点「显示」体验滤镜。", "Expand the orb, open Display, then pick a filter.")
                    : mobileActionLabel("点「显示」体验 6 种仅在本机生效的 GPU 实时滤镜。", "Tap Display to try 6 device-side GPU filters.")
            )
        case .controlCenter:
            if ctx?.panel == .controls || !isLive {
                return (
                    mobileActionLabel("探索「控制中心」", "Control Center"),
                    mobileActionLabel(
                        "一站汇总无感切线路、远程麦克风与实用远控工具。",
                        "Routes, background-safe remote mic, and essential tools in one place."
                    )
                )
            }
            return (
                mobileActionLabel("打开「控制中心」", "Open Control Center"),
                folded
                    ? mobileActionLabel("先展开右下浅蓝控制条，再点中央「控制中心」。", "Expand the blue control tab, then tap Control Center.")
                    : mobileActionLabel("点中央圆钮打开控制中心，查看线路、麦克风与远控工具。", "Tap the center button for routes, mic, and remote tools.")
            )
        case .orbDisplaysAndDone:
            return (
                mobileActionLabel("悬浮球、多屏与完成", "Orb, Displays & Done"),
                mobileActionLabel(
                    "拖动浅蓝控制条磁吸边缘并避开灵动岛；点右上「全部显示器」长条按真实比例秒切多屏（横屏同位置即关）。",
                    "Drag the blue control tab to snap around the cutout. Tap the top-right All Displays tab for true-scale switching."
                )
            )
        }
    }

    // MARK: - Interactive Standalone Preview Mode (from Home Settings)

    private func previewBody(in bounds: CGSize, edges: EdgeInsets) -> some View {
        let wide = bounds.width > bounds.height
        let short = bounds.height < 420
        return ZStack {
            Color(red: 0.07, green: 0.08, blue: 0.10).ignoresSafeArea()
            if step == .welcome || step == .orbDisplaysAndDone {
                ScrollView(.vertical, showsIndicators: false) {
                    VStack(spacing: 12) {
                        Spacer(minLength: short ? 8 : 12)
                        guideCard(ctx: nil, compact: wide || short, isLive: false)
                            .frame(maxWidth: 340)
                            .padding(.horizontal, 18)
                        Spacer(minLength: short ? 8 : 12)
                    }
                    .frame(minHeight: bounds.height)
                    .frame(maxWidth: .infinity)
                }
            } else if wide && bounds.width >= 520 {
                HStack(alignment: .center, spacing: short ? 14 : 18) {
                    interactivePreviewStage(maxW: min(bounds.width * 0.46, 390), maxH: max(104, bounds.height - (short ? 40 : 84)))
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                    guideCard(ctx: nil, compact: bounds.width < 680 || short, isLive: false)
                        .frame(maxWidth: min(320, bounds.width * 0.44))
                }
                .padding(.vertical, short ? 8 : 10)
                .padding(.horizontal, 16)
            } else {
                ScrollView(.vertical, showsIndicators: short) {
                    VStack(spacing: short ? 8 : 12) {
                        Spacer(minLength: short ? 8 : 12)
                        guideCard(ctx: nil, compact: short, isLive: false)
                            .frame(maxWidth: 340)
                            .padding(.horizontal, 18)
                        interactivePreviewStage(
                            maxW: max(220, bounds.width - 36),
                            maxH: short ? max(104, min(140, bounds.height * 0.44)) : max(180, bounds.height * 0.38)
                        )
                        .padding(.horizontal, 18)
                        Spacer(minLength: short ? 8 : 12)
                    }
                    .frame(minHeight: bounds.height)
                    .frame(maxWidth: .infinity)
                }
            }
        }
    }

    private func interactivePreviewStage(maxW: CGFloat, maxH: CGFloat) -> some View {
        let stageW = min(maxW, isPad ? 460 : 390)
        let stageH = min(maxH, stageW * 0.56)
        let bezel: CGFloat = max(32, min(42, stageW * 0.11))
        let dockRect = CGRect(x: stageW * 0.22, y: stageH - 34, width: stageW * 0.56, height: 24)
        let slotW = (dockRect.width - 8) / 5
        let displaySlot = CGRect(x: dockRect.minX + 4, y: dockRect.minY, width: slotW, height: 24)
        let rotateSlot = CGRect(x: dockRect.minX + 4 + slotW, y: dockRect.minY, width: slotW, height: 24)
        let controlsSlot = CGRect(x: dockRect.minX + 4 + slotW * 2, y: dockRect.minY, width: slotW, height: 24)
        let inputSlot = CGRect(x: dockRect.minX + 4 + slotW * 3, y: dockRect.minY, width: slotW, height: 24)
        let leftTop = CGRect(x: 4, y: 6, width: bezel - 6, height: stageH * 0.5 - 8)
        let leftBot = CGRect(x: 4, y: stageH * 0.5 + 2, width: bezel - 6, height: stageH * 0.5 - 8)
        let rightStrip = CGRect(x: stageW - bezel + 2, y: 6, width: bezel - 6, height: stageH - 12)

        return ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: isPad ? 20 : 26, style: .continuous)
                .fill(Color(white: 0.13))
                .overlay(RoundedRectangle(cornerRadius: isPad ? 20 : 26, style: .continuous).strokeBorder(Color.white.opacity(0.18), lineWidth: 1.5))
                .frame(width: stageW, height: stageH)

            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(LinearGradient(colors: [Color(white: 0.22), Color(white: 0.17)], startPoint: .topLeading, endPoint: .bottomTrailing))
                .frame(width: stageW - bezel * 2, height: stageH - 18)
                .offset(x: bezel, y: 9)

            // Interactive central action button on canvas steps
            if step.isOpenCanvas(landscape: true) {
                Button { completeCurrentStep(closePanelOnAdvance: false) } label: {
                    VStack(spacing: 4) {
                        Image(systemName: step == .gestureThreeFinger ? "keyboard" : (step == .gestureZoomAndDrag ? "arrow.up.left.and.arrow.down.right" : "hand.tap"))
                            .font(.system(size: 18)).foregroundStyle(Color.white.opacity(0.9))
                        Text(mobileActionLabel("轻点模拟操作", "Tap to simulate"))
                            .font(.system(size: 11)).foregroundStyle(Color.white.opacity(0.78))
                    }
                    .padding(12)
                    .background(Color.white.opacity(0.10), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Color.white.opacity(0.45), lineWidth: 1))
                }
                .buttonStyle(.plain)
                .position(x: stageW * 0.5, y: stageH * 0.44)
            } else if step == .modeTrackpadTry {
                let totalW = stageW - bezel * 2 - 16
                let scrollW: CGFloat = 24
                let padRect = CGRect(x: bezel + 8, y: stageH * 0.52, width: totalW, height: max(24, stageH * 0.40 - 30))
                let scrollMidX = padRect.maxX - scrollW * 0.5
                Button { completeCurrentStep(closePanelOnAdvance: false) } label: {
                    HStack(spacing: 0) {
                        VStack(spacing: 0) {
                            Spacer()
                            if padRect.height >= 42 {
                                Divider().background(Color.white.opacity(0.28))
                                HStack(spacing: 0) {
                                    Text(mobileActionLabel("左键", "L")).font(.system(size: 8.5, weight: .medium)).foregroundStyle(.white.opacity(0.82)).frame(maxWidth: .infinity)
                                    Divider().background(Color.white.opacity(0.28)).frame(height: 14)
                                    Text(mobileActionLabel("右键", "R")).font(.system(size: 8.5, weight: .medium)).foregroundStyle(.white.opacity(0.82)).frame(maxWidth: .infinity)
                                }
                                .frame(height: 20)
                            }
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)

                        Rectangle()
                            .fill(Color(red: 0.73, green: 0.90, blue: 1.0).opacity(0.65))
                            .frame(width: 1)
                            .frame(maxHeight: .infinity)

                        ZStack {
                            LinearGradient(
                                colors: [
                                    Color(red: 0.35, green: 0.72, blue: 1.0).opacity(0.10),
                                    Color(red: 0.58, green: 0.83, blue: 1.0).opacity(0.22),
                                ],
                                startPoint: .leading,
                                endPoint: .trailing
                            )
                        }
                        .frame(width: scrollW)
                        .frame(maxHeight: .infinity)
                    }
                    .frame(width: padRect.width, height: padRect.height)
                    .background(Color.white.opacity(0.10))
                    .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(Color.white.opacity(0.90), lineWidth: 1.5))
                }
                .buttonStyle(.plain)
                .offset(x: padRect.minX, y: padRect.minY)
                Circle().fill(Color.white.opacity(0.92)).frame(width: 6, height: 6)
                    .position(x: scrollMidX, y: padRect.midY + scrollOffset * (padRect.height * 0.28))
                    .allowsHitTesting(false)
                MinimalCurvedArrowView(
                    arrow: TutorialArrow(from: CGPoint(x: stageW * 0.42, y: padRect.minY - 34), to: CGPoint(x: padRect.minX + (totalW - scrollW) * 0.5, y: padRect.minY - 3), bend: 14),
                    progress: arrowProgress,
                    pulse: pulse
                )
            } else {
                Button {
                    if step == .modeTrackpadSwitch || step == .modeFullSwitch || step == .displayQuality || step == .displayFilter {
                        previewMode = (previewMode + 1) % 3
                        completeCurrentStep(closePanelOnAdvance: false)
                    }
                } label: {
                    VStack(spacing: 5) {
                        HStack(spacing: 4) {
                            Circle().fill(Color.white.opacity(0.28)).frame(width: 5, height: 5)
                            Circle().fill(Color.white.opacity(0.22)).frame(width: 5, height: 5)
                            Circle().fill(Color.white.opacity(0.18)).frame(width: 5, height: 5)
                            Spacer()
                        }
                        RoundedRectangle(cornerRadius: 3).fill(Color.white.opacity(0.12)).frame(height: 8)
                        RoundedRectangle(cornerRadius: 3).fill(Color.white.opacity(0.08)).frame(height: 24)
                    }
                    .padding(8)
                    .frame(width: min(172, stageW - bezel * 2 - 36))
                    .background(Color.black.opacity(0.24), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
                }
                .buttonStyle(.plain)
                .position(x: stageW * 0.5, y: stageH * 0.42)
            }

            // Mini 5-button dock
            HStack(spacing: 0) {
                ForEach(Array(["display", "rotate.right", "switch.2", "hand.point.up.left", "keyboard"].enumerated()), id: \.offset) { idx, name in
                    Button {
                        if ((step == .modeTrackpadSwitch || step == .modeFullSwitch) && idx == 3)
                            || (step == .rotateLandscape && idx == 1)
                            || ((step == .displayQuality || step == .displayFilter) && idx == 0)
                            || (step == .controlCenter && idx == 2) {
                            completeCurrentStep(closePanelOnAdvance: false)
                        }
                    } label: {
                        Image(systemName: name)
                            .font(.system(size: 10, weight: .semibold))
                            .foregroundStyle(Color.white.opacity(0.86))
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 4)
            .frame(width: dockRect.width, height: dockRect.height)
            .background(Color.black.opacity(0.50), in: Capsule())
            .overlay(Capsule().strokeBorder(Color.white.opacity(0.18), lineWidth: 0.75))
            .offset(x: dockRect.minX, y: dockRect.minY)

            if step == .landscapeLeftKey {
                previewBezelTap(rect: leftTop, radius: 12) { completeCurrentStep(closePanelOnAdvance: false) }
                MinimalCurvedArrowView(arrow: TutorialArrow(from: CGPoint(x: stageW * 0.34, y: leftTop.midY), to: CGPoint(x: leftTop.maxX + 2, y: leftTop.midY), bend: -14), progress: arrowProgress, pulse: pulse)
            } else if step == .landscapeRightKey {
                previewBezelTap(rect: leftBot, radius: 12) { completeCurrentStep(closePanelOnAdvance: false) }
                MinimalCurvedArrowView(arrow: TutorialArrow(from: CGPoint(x: stageW * 0.34, y: leftBot.midY), to: CGPoint(x: leftBot.maxX + 2, y: leftBot.midY), bend: 14), progress: arrowProgress, pulse: pulse)
            } else if step == .landscapeRightScroll {
                previewBezelTap(rect: rightStrip, radius: 12) { completeCurrentStep(closePanelOnAdvance: false) }
                Circle().fill(Color.white.opacity(0.92)).frame(width: 8, height: 8)
                    .position(x: rightStrip.midX, y: stageH * 0.50 + scrollOffset * stageH * 0.24)
                    .allowsHitTesting(false)
                MinimalCurvedArrowView(arrow: TutorialArrow(from: CGPoint(x: stageW * 0.68, y: stageH * 0.50), to: CGPoint(x: rightStrip.minX - 2, y: stageH * 0.50), bend: -14), progress: arrowProgress, pulse: pulse)
            } else if step == .modeTrackpadSwitch || step == .modeFullSwitch {
                previewBorder(rect: inputSlot, radius: 10)
            } else if step == .rotateLandscape {
                previewBorder(rect: rotateSlot, radius: 10)
            } else if step == .displayQuality || step == .displayFilter {
                previewBorder(rect: displaySlot, radius: 10)
            } else if step == .controlCenter {
                previewBorder(rect: controlsSlot, radius: 10)
            }
        }
        .frame(width: stageW, height: stageH, alignment: .topLeading)
    }

    private func previewBorder(rect: CGRect, radius: CGFloat) -> some View {
        RoundedRectangle(cornerRadius: radius, style: .circular)
            .strokeBorder(Color.white.opacity(0.90), lineWidth: 1.5)
            .frame(width: rect.width, height: rect.height)
            .offset(x: rect.minX, y: rect.minY)
            .allowsHitTesting(false)
    }

    private func previewBezelTap(rect: CGRect, radius: CGFloat, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            RoundedRectangle(cornerRadius: radius, style: .circular)
                .fill(Color.white.opacity(0.10))
                .overlay(RoundedRectangle(cornerRadius: radius, style: .circular).strokeBorder(Color.white.opacity(0.90), lineWidth: 1.5))
                .frame(width: rect.width, height: rect.height)
        }
        .buttonStyle(.plain)
        .offset(x: rect.minX, y: rect.minY)
    }
}
