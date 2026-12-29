import SwiftUI
import UIKit

enum RemoteTutorial {
    static let completedKey = "remote.tutorial.v7.completed"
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

    var prefersTop: Bool {
        self != .welcome
    }

    var isOpenCanvasStep: Bool {
        switch self {
        case .modeDirect, .gestureZoomAndDrag, .gestureThreeFinger:
            return true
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
            if radius >= maxR - 0.5 {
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
        guard liveContext != nil else { return }
        if step == .modeDirect && liveContext?.touchMode != .directTouch {
            onSetTouchMode(.directTouch)
        }
        if step == .displayFilter && liveContext?.panel == .display && !revealedFilterForStep {
            revealedFilterForStep = true
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.12) {
                onRevealFilter()
            }
        }
        if step == .rotateLandscape && landscape {
            completeCurrentStep(closePanelOnAdvance: false)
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
            if ctx.leftClickToken > baseLeftClick || ctx.scrollToken > baseScroll {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .modeTrackpadSwitch:
            if ctx.touchMode == .trackpadRelative {
                completeCurrentStep(closePanelOnAdvance: true)
            }
        case .modeTrackpadTry:
            if ctx.moveToken > baseMove || ctx.scrollToken > baseScroll
                || ctx.leftClickToken > baseLeftClick || ctx.rightClickToken > baseRightClick {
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
            if abs(ctx.zoom - baseZoom) > 0.06 || ctx.dragToken > baseDrag {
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
                    HStack {
                        Spacer()
                        Button {
                            stepCompleted = true
                            UINotificationFeedbackGenerator().notificationOccurred(.success)
                        } label: {
                            Label(mobileActionLabel("已完成，关闭后继续", "Done"), systemImage: "checkmark")
                                .font(.caption.weight(.semibold))
                                .padding(.horizontal, 14)
                                .frame(minHeight: 34)
                                .remoteSurface(Capsule(), interactive: true)
                        }
                        .buttonStyle(.plain)
                        .padding(.top, max(edges.top, 8) + 6)
                        .padding(.trailing, max(edges.trailing, 14))
                    }
                    Spacer()
                }
            )
        }

        let targets = liveTargets(dock: dock, ctx: ctx, size: size, edges: edges)
        let arrowTargets = targets.filter { !$0.isCanvas && $0.showArrow }
        var avoidRects = targets.map(\.rect)
        if step == .modeTrackpadTry && landscape {
            if let bar = dock.bar { avoidRects.append(bar) }
            if let fold = dock.fold { avoidRects.append(fold) }
        }
        let preferred = preferredLiveCardSize(step: step, ctx: ctx, size: size, landscape: landscape)
        let cardRect = TutorialCardLayout.place(
            in: size,
            safeTop: edges.top,
            safeBottom: edges.bottom,
            safeLeading: edges.leading,
            safeTrailing: edges.trailing,
            landscape: landscape,
            avoid: avoidRects,
            preferredSize: preferred,
            preferTop: step.prefersTop
        )
        let arrowCardRect: CGRect = {
            if let m = measuredCardRect, m.width > 10, m.height > 10,
               cardRect.insetBy(dx: -4, dy: -4).contains(CGPoint(x: m.midX, y: m.midY)) {
                return m
            }
            return cardRect
        }()
        let arrows = arrowTargets.map {
            TutorialCardLayout.arrowAnchor(from: arrowCardRect, toward: $0.rect, slotOffset: $0.slotOffset)
        }
        let cutoutRects = targets.map { ($0.rect, $0.cornerRadius) }

        return AnyView(
            ZStack(alignment: .topLeading) {
                // Zero-dimming on open-canvas gesture steps so the main desktop picture stays 100% clear!
                if !step.isOpenCanvasStep {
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

                topChrome(dock: dock, ctx: ctx, edges: edges, width: size.width, compact: landscape)

                // Content-hugging Apple TipKit popover card tucked at TOP (leaving center desktop clear).
                let cardAlign: Alignment = step.prefersTop ? .top : .center
                guideCard(ctx: ctx, compact: landscape, isLive: true)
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

    private func preferredLiveCardSize(step: TutorialStep, ctx: TutorialLiveContext?, size: CGSize, landscape: Bool) -> CGSize {
        if step == .welcome {
            return CGSize(width: min(320, size.width - 44), height: 246)
        }
        let hasOpenPanel = ctx?.panel != nil && (step == .modeTrackpadSwitch || step == .modeFullSwitch || step == .displayQuality || step == .displayFilter || step == .controlCenter)
        if landscape {
            let maxW = min(step == .orbDisplaysAndDone || step == .modeTrackpadTry ? 304 : 284, max(226, size.width * 0.34))
            let maxH: CGFloat = hasOpenPanel ? 236 : (step == .gestureThreeFinger || step == .orbDisplaysAndDone || step == .modeTrackpadTry ? 248 : 210)
            return CGSize(width: maxW, height: min(maxH, max(150, size.height * 0.66)))
        }
        let maxW = min(322, size.width - 40)
        let maxH: CGFloat = hasOpenPanel ? 210 : (step == .gestureThreeFinger || step == .orbDisplaysAndDone || step == .modeTrackpadTry ? 244 : 210)
        return CGSize(width: maxW, height: min(maxH, max(144, size.height * 0.36)))
    }

    private func liveTargets(dock: DockLayout, ctx: TutorialLiveContext, size: CGSize, edges: EdgeInsets) -> [TutorialTarget] {
        let w = size.width
        let h = size.height
        let m = ctx.measuredFrames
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
                    let rw = max(44, fallbackPad.right - fallbackPad.margin * 2 - TrackpadLayout.gap - TrackpadLayout.strip)
                    return CGRect(x: rx, y: dock.canvas.minY + 8, width: rw, height: max(44, dock.canvas.height - 16))
                } else {
                    let py = dock.canvas.maxY - fallbackPad.surface
                    let pw = max(44, dock.canvas.width - fallbackPad.margin * 2 - TrackpadLayout.gap - TrackpadLayout.strip)
                    return CGRect(x: dock.canvas.minX + fallbackPad.margin, y: py + 8, width: pw, height: max(44, fallbackPad.surface - 8))
                }
            }()
            let stripFrame: CGRect? = m["pad.scrollStrip"] ?? {
                guard fallbackPad.visible else { return nil }
                let sx = dock.canvas.maxX - fallbackPad.margin - TrackpadLayout.strip
                if landscape {
                    let inset = TrackpadLayout.stripInset(dock.canvas.height)
                    return CGRect(x: sx, y: dock.canvas.minY + 8 + inset, width: TrackpadLayout.strip, height: max(44, dock.canvas.height - 16 - inset * 2))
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
                list.append(TutorialTarget(rect: sf.insetBy(dx: -2, dy: -2), cornerRadius: TrackpadLayout.strip * 0.5, showScrollDot: true, showArrow: false))
            }
            return list
        case .modeTrackpadSwitch, .modeFullSwitch:
            if ctx.panel == .input { return panelTarget(isDisplay: false, isInput: true) }
            if landscape && ctx.dockFolded { return circleTarget("dock.orb", fallback: dock.fold) }
            return rectTarget("dock.input", fallback: dock.barItemRect(index: 3, landscape: landscape))
        case .rotateLandscape:
            if landscape { return [] }
            return rectTarget("dock.rotate", fallback: dock.barItemRect(index: 1, landscape: false))
        case .landscapeLeftKey:
            let r = m["bezel.leftKey"] ?? dock.leftKey ?? CGRect(x: 0, y: 0, width: max(44, dock.leftBezel), height: h * 0.5)
            return [TutorialTarget(rect: r, cornerRadius: 10, slotOffset: -10, showScrollDot: false, isCanvas: false)]
        case .landscapeRightKey:
            let r = m["bezel.rightKey"] ?? dock.rightKey ?? CGRect(x: 0, y: h * 0.5, width: max(44, dock.leftBezel), height: h * 0.5)
            return [TutorialTarget(rect: r, cornerRadius: 10, slotOffset: 10, showScrollDot: false, isCanvas: false)]
        case .landscapeRightScroll:
            let r = m["bezel.rightScroll"] ?? dock.rightScroll ?? CGRect(x: w - max(44, dock.rightBezel), y: 0, width: max(44, dock.rightBezel), height: h)
            return [TutorialTarget(rect: r, cornerRadius: 10, slotOffset: 0, showScrollDot: true, isCanvas: false)]
        case .displayQuality, .displayFilter:
            if ctx.panel == .display { return panelTarget(isDisplay: true, isInput: false) }
            if landscape && ctx.dockFolded { return circleTarget("dock.orb", fallback: dock.fold) }
            return rectTarget("dock.display", fallback: dock.barItemRect(index: 0, landscape: landscape))
        case .controlCenter:
            if ctx.panel == .controls { return panelTarget(isDisplay: false, isInput: false) }
            if landscape && ctx.dockFolded { return circleTarget("dock.orb", fallback: dock.fold) }
            return circleTarget("dock.controls", fallback: dock.barItemRect(index: 2, landscape: landscape))
        case .orbDisplaysAndDone:
            if let all = m["dock.allDisplays"] ?? dock.allDisplays {
                return circleTarget("dock.allDisplays", fallback: all)
            }
            if landscape, let fold = m["dock.orb"] ?? dock.fold {
                return circleTarget("dock.orb", fallback: fold)
            }
            return []
        }
    }

    // MARK: - Top Minimal Chrome

    private func topChrome(dock: DockLayout, ctx: TutorialLiveContext, edges: EdgeInsets, width: CGFloat, compact: Bool) -> some View {
        let leftClear = compact ? max(edges.leading + 8, dock.leftBezel + 10) : max(14, edges.leading + 8)
        let baseTrail = compact ? max(edges.trailing + 8, dock.rightBezel + 10) : max(14, edges.trailing + 8)
        let allBtn = ctx.measuredFrames["dock.allDisplays"] ?? dock.allDisplays
        let rightClear: CGFloat = {
            guard let b = allBtn, b.minY < 72 && b.maxX > width - 120 else { return baseTrail }
            return max(baseTrail, (width - b.minX) + 10)
        }()
        return HStack(spacing: 10) {
            HStack(spacing: 7) {
                ProgressView(value: Double(stepIndex + 1), total: Double(TutorialStep.total))
                    .progressViewStyle(.linear)
                    .tint(Color.accentColor)
                    .frame(width: compact ? 64 : 84)
                Text("\(stepIndex + 1)/\(TutorialStep.total)")
                    .font(.caption.monospacedDigit().weight(.medium))
                    .foregroundStyle(Color.white.opacity(0.92))
            }
            .padding(.horizontal, 11)
            .frame(height: 30)
            .background(Color.black.opacity(0.38), in: Capsule())
            .allowsHitTesting(false)

            Spacer()

            Button(action: onFinish) {
                Text(mobileActionLabel("跳过教程", "Skip"))
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(Color.white)
                    .padding(.horizontal, 12)
                    .frame(height: 30)
                    .background(Color.black.opacity(0.38), in: Capsule())
                    .overlay(Capsule().strokeBorder(Color.white.opacity(0.18), lineWidth: 0.75))
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("tutorial.skip")
        }
        .frame(width: max(120, width - leftClear - rightClear))
        .padding(.leading, leftClear)
        .padding(.top, max(8, edges.top + 4))
        .frame(width: width, height: 46 + max(8, edges.top + 4), alignment: .topLeading)
    }

    // MARK: - Content-Hugging Apple TipKit Card

    private func guideCard(ctx: TutorialLiveContext?, compact: Bool, isLive: Bool) -> some View {
        let copy = stepCopy(ctx: ctx, isLive: isLive)
        let isWaitingAction = isInteractiveWaiting(ctx: ctx, isLive: isLive)
        let pad: CGFloat = compact ? 13 : 15
        let shape = RoundedRectangle(cornerRadius: 20, style: .continuous)
        let bodyStack = VStack(alignment: .leading, spacing: 7) {
            Text(copy.detail)
                .font(compact ? .system(size: 13.5) : .system(size: 14.5))
                .lineSpacing(2.5)
                .foregroundStyle(Color.primary.opacity(0.76))
                .fixedSize(horizontal: false, vertical: true)

            stepAuxiliaryContent(ctx: ctx, compact: compact, isLive: isLive)
        }
        .frame(maxWidth: .infinity, alignment: .leading)

        return VStack(alignment: .leading, spacing: compact ? 7 : 8) {
            VStack(alignment: .leading, spacing: 2) {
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
                            .padding(.vertical, 2.5)
                            .background(Color.accentColor.opacity(0.12), in: Capsule())
                            .transition(.opacity.combined(with: .scale(scale: 0.9)))
                    } else if isWaitingAction {
                        HStack(spacing: 4) {
                            Circle()
                                .fill(Color.accentColor)
                                .frame(width: 6, height: 6)
                                .opacity(pulse ? 1.0 : 0.35)
                            Text(mobileActionLabel("请操作", "Try it"))
                                .font(.caption2.weight(.medium))
                                .foregroundStyle(.secondary)
                        }
                    }
                }
                Text(copy.title)
                    .font(.system(size: compact ? 15.5 : 17, weight: .semibold))
                    .foregroundStyle(.primary)
                    .lineLimit(2)
            }

            ViewThatFits(in: .vertical) {
                bodyStack
                ScrollView(.vertical, showsIndicators: false) {
                    bodyStack
                }
            }

            footerRow(ctx: ctx, compact: compact, isLive: isLive, isWaitingAction: isWaitingAction)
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
        .minimumScaleFactor(0.85)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 8)
        .padding(.vertical, 4.5)
        .background(Color.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
    }

    @ViewBuilder
    private func stepAuxiliaryContent(ctx: TutorialLiveContext?, compact: Bool, isLive: Bool) -> some View {
        switch step {
        case .welcome:
            let items = [
                mobileActionLabel("三种输入模式：轻点单击 + 小按钮智能吸附", "3 input modes: tap-to-click & TapMagnet"),
                mobileActionLabel("横屏隐形侧边键 + 120 Hz 电脑级惯性滚轮", "Edge keys + 120 Hz inertia scroll"),
                mobileActionLabel("无损捏合缩放、轻震拖动与三指手势", "Pinch zoom, haptic drag & 3-finger gestures"),
                mobileActionLabel("本机 6 种护眼滤镜、切线路、麦克风与真多屏", "6 local filters, routes, mic & All Displays")
            ]
            VStack(alignment: .leading, spacing: 4.5) {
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
            VStack(spacing: 4) {
                HStack(spacing: 4) {
                    gestureChip(mobileActionLabel("轻点", "Tap"), mobileActionLabel("左键单击", "Left click"))
                    gestureChip(mobileActionLabel("连点两下", "2× tap"), mobileActionLabel("左键双击", "Double click"))
                }
                HStack(spacing: 4) {
                    gestureChip(mobileActionLabel("双指轻点", "2-finger"), mobileActionLabel("右键单击", "Right click"))
                    gestureChip(mobileActionLabel("双击按住", "Tap+hold"), mobileActionLabel("轻震拖动", "Haptic drag"))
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
        case .gestureZoomAndDrag:
            VStack(spacing: 4) {
                HStack(spacing: 4) {
                    gestureChip(mobileActionLabel("双指捏合", "Pinch"), mobileActionLabel("缩放平移", "Zoom & pan"))
                    gestureChip(mobileActionLabel("双击按住", "Tap+hold"), mobileActionLabel("拖动选字", "Drag/select"))
                }
                gestureChip(mobileActionLabel("双指轻点", "2-finger tap"), mobileActionLabel("任意位置右键", "Right click anywhere"))
            }
        case .gestureThreeFinger:
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    Text(mobileActionLabel("三指轻点", "3-finger tap")).font(.system(size: 12, weight: .semibold)).foregroundStyle(.primary).frame(width: 60, alignment: .leading)
                    Text(mobileActionLabel("随时呼出 / 收起键盘", "Toggle keyboard")).font(.system(size: 12)).foregroundStyle(.secondary)
                }
                HStack(alignment: .top, spacing: 6) {
                    Text(mobileActionLabel("三指滑动", "3-finger swipe")).font(.system(size: 12, weight: .semibold)).foregroundStyle(.primary).frame(width: 60, alignment: .leading)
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
                VStack(alignment: .leading, spacing: 3) {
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
            Text(mobileActionLabel("随时可在「操作 → 使用教程」或「主页设置 → 通用 → 使用教程」重看。", "Replay anytime in Input → Tutorial or Home Settings → General → Tutorial."))
                .font(.system(size: 11.5))
                .foregroundStyle(.tertiary)
        default:
            EmptyView()
        }
    }

    private func footerRow(ctx: TutorialLiveContext?, compact: Bool, isLive: Bool, isWaitingAction: Bool) -> some View {
        HStack(spacing: 8) {
            if stepIndex > 0 {
                Button(action: goToBack) {
                    Image(systemName: "chevron.left")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(.secondary)
                        .frame(width: 34, height: 34)
                        .background(Color.primary.opacity(0.07), in: Circle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(mobileActionLabel("上一步", "Back"))
            }

            Spacer()

            if step == .welcome {
                Button { goToNext() } label: {
                    Text(mobileActionLabel("开始体验", "Start"))
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Color.white)
                        .padding(.horizontal, 18)
                        .frame(minHeight: 34)
                        .background(Color.accentColor, in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("tutorial.next")
            } else if step == .orbDisplaysAndDone {
                Button {
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    onFinish()
                } label: {
                    Text(mobileActionLabel("完成并开始使用", "Done"))
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Color.white)
                        .padding(.horizontal, 18)
                        .frame(minHeight: 34)
                        .background(Color.accentColor, in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("tutorial.done")
            } else if step == .displayQuality && ctx?.panel == .display {
                Button { goToNext(closePanel: false) } label: {
                    Text(mobileActionLabel("下一步 · 试滤镜", "Next · Filters"))
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Color.white)
                        .padding(.horizontal, 16)
                        .frame(minHeight: 34)
                        .background(Color.accentColor, in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("tutorial.next")
            } else if step == .controlCenter && ctx?.panel == .controls {
                Button { goToNext(closePanel: true) } label: {
                    Text(mobileActionLabel("下一步", "Next"))
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Color.white)
                        .padding(.horizontal, 16)
                        .frame(minHeight: 34)
                        .background(Color.accentColor, in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("tutorial.next")
            } else if isWaitingAction {
                Button {
                    goToNext(closePanel: step == .modeTrackpadSwitch || step == .modeFullSwitch || step == .displayFilter || step == .controlCenter)
                } label: {
                    Text(mobileActionLabel("跳过此步", "Skip step"))
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 10)
                        .frame(minHeight: 34)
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
                    "自研低延迟内核支持 120/144 fps 与 4:4:4 清晰文字。4 个小节亲手试完，提示框不遮画面，随时可跳过。",
                    "Low-latency core with 120/144 fps and crisp 4:4:4 text. 4 quick chapters, unobstructed view."
                )
            )
        case .modeDirect:
            return (
                mobileActionLabel("直接触控（像平板）", "Direct Touch"),
                mobileActionLabel(
                    "轻点即点击，自带小按钮智能吸附；单指滑滚页，长按松手右键。点画面或滑一下试试。",
                    "Tap anywhere with smart button magnet. Slide to scroll, long-press for right click."
                )
            )
        case .modeTrackpadSwitch:
            if ctx?.panel == .input {
                return (
                    mobileActionLabel("切到「触控板」", "Select Trackpad"),
                    mobileActionLabel(
                        "在打开的操作面板中点击「下方/右侧触控板」（这里还能调指针与滚轮速度）。",
                        "Tap Trackpad in the open Input panel to switch modes."
                    )
                )
            }
            return (
                mobileActionLabel("打开「操作」切换触控板", "Open Input"),
                folded
                    ? mobileActionLabel("先轻点悬浮球展开快捷栏，再点击「操作」。", "Tap the orb to expand the dock, then tap Input.")
                    : mobileActionLabel("点击高亮的「操作」图标，切换到触控板模式。", "Tap Input to switch to Trackpad mode.")
            )
        case .modeTrackpadTry:
            return (
                mobileActionLabel("体验触控板（支持轻点单击）", "Try Trackpad (Tap to Click)"),
                mobileActionLabel(
                    "圈出区域内单指移指针、右侧滚页；点触控板或画面都能直接单击，底部键停住 0.19s 拖动。",
                    "Move inside the circled pad, scroll on the strip, tap pad or picture to click. Rest 0.19s on keys to drag."
                )
            )
        case .modeFullSwitch:
            if ctx?.panel == .input {
                return (
                    mobileActionLabel("切到「全屏触控板」", "Select Full Trackpad"),
                    mobileActionLabel(
                        "在操作面板中点击「全屏触控板」——整块画面都是触控板，零遮挡并解锁横屏侧边键与惯性滚轮。",
                        "Tap Full Trackpad in the open Input panel."
                    )
                )
            }
            return (
                mobileActionLabel("切换到「全屏触控板」", "Switch to Full Trackpad"),
                folded
                    ? mobileActionLabel("先展开悬浮球再点「操作」，或点下方快捷按钮一键切换。", "Open the orb then Input, or use the quick button below.")
                    : mobileActionLabel("整块画面都是触控板：单指移指针、轻点画面即单击、连点两下双击、双指轻点右键，视野零遮挡。", "Whole screen becomes a trackpad: tap to click, double-tap to double-click, 2-finger tap for right click.")
            )
        case .rotateLandscape:
            return (
                mobileActionLabel("旋转至横屏", "Rotate to Landscape"),
                mobileActionLabel(
                    "点击高亮的「旋转」（或横握手机），解锁横屏左上左键、左下右键、右侧惯性滚轮与磁吸悬浮球。",
                    "Tap Rotate or turn your phone sideways for edge mouse keys and the scroll bezel."
                )
            )
        case .landscapeLeftKey:
            return (
                mobileActionLabel("左上角 · 左键", "Upper-left · Left Click"),
                mobileActionLabel(
                    "轻按左上角边缘触发左键（微光与触感）；直接点画面也同样是左键单击。",
                    "Press the upper-left bezel for haptic left click — tapping the picture also clicks."
                )
            )
        case .landscapeRightKey:
            return (
                mobileActionLabel("左下角 · 右键", "Lower-left · Right Click"),
                mobileActionLabel(
                    "轻按左下角边缘触发右键；任意位置双指轻点同样是右键。按一次试试。",
                    "Press the lower-left bezel for right click, or tap anywhere with two fingers."
                )
            )
        case .landscapeRightScroll:
            return (
                mobileActionLabel("右侧 · 惯性滚轮", "Right Edge · Inertia Scroll"),
                mobileActionLabel(
                    "沿右侧边缘上下滑动，与电脑双指滚轮同样顺滑带惯性，连滑加速、轻触即停。滑一下试试。",
                    "Slide along the right bezel for smooth 120 Hz laptop-grade inertia scrolling."
                )
            )
        case .gestureZoomAndDrag:
            return (
                mobileActionLabel("缩放与双击拖动", "Pinch Zoom & Drag"),
                mobileActionLabel(
                    "双指在画面上捏合放大（放大后双指平移），或「双击后按住」轻震拖动窗口/选字。试一个手势继续。",
                    "Pinch to zoom and pan, or double-tap and hold for haptic drag or text selection."
                )
            )
        case .gestureThreeFinger:
            return (
                mobileActionLabel("三指轻点与三指滑动", "Three-Finger Gestures"),
                mobileActionLabel(
                    "试一下三指轻点呼出键盘，或在任意处三指滑动切窗口/桌面。",
                    "Try a three-finger tap for the keyboard, or swipe three fingers for windows & spaces."
                )
            )
        case .displayQuality:
            if ctx?.panel == .display {
                return (
                    mobileActionLabel("画质、帧率与一体背景", "Quality, FPS & Backdrop"),
                    mobileActionLabel(
                        "开启「适应手机」自动匹配清晰比例，独立调 30/60/120/144 fps、码率、4:4:4 彩字与灰/黑一体边框。",
                        "Fit phone adapts resolution; tune 30–144 fps, bitrate, 4:4:4 text, and edge backdrop independently."
                    )
                )
            }
            return (
                mobileActionLabel("打开「显示」设置", "Open Display"),
                folded
                    ? mobileActionLabel("先展开悬浮球，再点击「显示」。", "Expand the orb, then tap Display.")
                    : mobileActionLabel("点击「显示」体验适应手机、144 fps 独立帧率、一体边框与本机滤镜。", "Tap Display for Fit phone, 144 fps, backdrop, and filters.")
            )
        case .displayFilter:
            if ctx?.panel == .display {
                return (
                    mobileActionLabel("试试「画面滤镜」", "Try Display Filters"),
                    mobileActionLabel(
                        "点击高亮的「画面滤镜」，切换 6 种本机 GPU 实时滤镜（锐化/暖色/深色/鲜艳/单色）并调强度，不改变电脑原屏。",
                        "Tap the highlighted Display Filter to try 6 real-time device-side looks without altering the computer screen."
                    )
                )
            }
            return (
                mobileActionLabel("打开「显示」调画面滤镜", "Open Display for Filters"),
                folded
                    ? mobileActionLabel("先展开悬浮球，点击「显示」后调节「画面滤镜」。", "Expand the orb, open Display, then pick a filter.")
                    : mobileActionLabel("点击「显示」打开面板，试试仅在本机生效的 6 种护眼/锐化滤镜。", "Tap Display to try 6 device-side GPU display filters.")
            )
        case .controlCenter:
            if ctx?.panel == .controls || !isLive {
                return (
                    mobileActionLabel("探索「控制中心」", "Control Center"),
                    mobileActionLabel(
                        "汇总线路秒切、远程麦克风与远控工具，浏览后点「下一步」。",
                        "Switch routes, take over the computer mic, and access remote tools here."
                    )
                )
            }
            return (
                mobileActionLabel("打开「控制中心」", "Open Control Center"),
                folded
                    ? mobileActionLabel("先展开悬浮球，再点击中央「控制中心」。", "Expand the orb, then tap Control Center.")
                    : mobileActionLabel("点击中央圆钮「控制中心」，查看线路、麦克风与远控工具。", "Tap the center Control Center circle for routes, mic, and tools.")
            )
        case .orbDisplaysAndDone:
            return (
                mobileActionLabel("悬浮球、多屏与完成", "Orb, Displays & Done"),
                mobileActionLabel(
                    "拖动悬浮球可磁吸边缘并避开灵动岛；点击边角「全部显示器」可按真实比例秒切多屏（横屏同位置关闭）。",
                    "Drag the orb to snap around the cutout. Tap All Displays for real monitor proportions and instant switching."
                )
            )
        }
    }

    // MARK: - Interactive Standalone Preview Mode (from Home Settings)

    private func previewBody(in bounds: CGSize, edges: EdgeInsets) -> some View {
        let wide = bounds.width > bounds.height
        return ZStack {
            Color(red: 0.07, green: 0.08, blue: 0.10).ignoresSafeArea()
            VStack(spacing: 12) {
                HStack(spacing: 10) {
                    ProgressView(value: Double(stepIndex + 1), total: Double(TutorialStep.total))
                        .progressViewStyle(.linear)
                        .tint(Color.accentColor)
                        .frame(width: wide ? 86 : 100)
                    Text("\(stepIndex + 1)/\(TutorialStep.total)")
                        .font(.caption.monospacedDigit().weight(.medium))
                        .foregroundStyle(Color.white.opacity(0.84))
                    Spacer()
                    Button(action: onFinish) {
                        Text(mobileActionLabel("跳过教程", "Skip"))
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(Color.white)
                            .padding(.horizontal, 12)
                            .frame(height: 30)
                            .background(Color.white.opacity(0.14), in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("tutorial.skip")
                }
                .padding(.horizontal, max(16, edges.leading + 10))
                .padding(.top, max(10, edges.top + 6))

                if step == .welcome || step == .orbDisplaysAndDone {
                    Spacer(minLength: 4)
                    guideCard(ctx: nil, compact: wide, isLive: false)
                        .frame(maxWidth: 340)
                        .padding(.horizontal, 18)
                    Spacer(minLength: 8)
                } else if wide {
                    HStack(alignment: .center, spacing: 18) {
                        interactivePreviewStage(maxW: max(220, bounds.width * 0.50), maxH: max(180, bounds.height - 96))
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                        guideCard(ctx: nil, compact: true, isLive: false)
                            .frame(maxWidth: min(320, bounds.width * 0.42))
                    }
                    .padding(.horizontal, max(16, edges.leading + 10))
                    .padding(.bottom, max(12, edges.bottom + 8))
                } else {
                    guideCard(ctx: nil, compact: false, isLive: false)
                        .frame(maxWidth: 340)
                        .padding(.horizontal, 18)
                    interactivePreviewStage(maxW: max(240, bounds.width - 36), maxH: max(180, bounds.height * 0.38))
                        .padding(.horizontal, 18)
                    Spacer(minLength: max(10, edges.bottom + 6))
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
            if step.isOpenCanvasStep {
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
                let padRect = CGRect(x: bezel + 8, y: stageH * 0.52, width: stageW - bezel * 2 - 42, height: stageH * 0.40 - 30)
                let stripRect = CGRect(x: padRect.maxX + 6, y: padRect.minY, width: 20, height: padRect.height)
                Button { completeCurrentStep(closePanelOnAdvance: false) } label: {
                    ZStack(alignment: .bottom) {
                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .fill(Color.white.opacity(0.10))
                            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(Color.white.opacity(0.90), lineWidth: 1.5))
                        VStack(spacing: 0) {
                            Spacer()
                            Divider().background(Color.white.opacity(0.28))
                            HStack(spacing: 0) {
                                Text(mobileActionLabel("左键", "L")).font(.system(size: 8.5, weight: .medium)).foregroundStyle(.white.opacity(0.82)).frame(maxWidth: .infinity)
                                Divider().background(Color.white.opacity(0.28)).frame(height: 14)
                                Text(mobileActionLabel("右键", "R")).font(.system(size: 8.5, weight: .medium)).foregroundStyle(.white.opacity(0.82)).frame(maxWidth: .infinity)
                            }
                            .frame(height: 20)
                        }
                    }
                    .frame(width: padRect.width, height: padRect.height)
                }
                .buttonStyle(.plain)
                .offset(x: padRect.minX, y: padRect.minY)
                Capsule()
                    .fill(Color.white.opacity(0.10))
                    .overlay(Capsule().strokeBorder(Color.white.opacity(0.90), lineWidth: 1.5))
                    .frame(width: stripRect.width, height: stripRect.height)
                    .offset(x: stripRect.minX, y: stripRect.minY)
                    .allowsHitTesting(false)
                Circle().fill(Color.white.opacity(0.92)).frame(width: 6, height: 6)
                    .position(x: stripRect.midX, y: stripRect.midY + scrollOffset * (stripRect.height * 0.25))
                    .allowsHitTesting(false)
                MinimalCurvedArrowView(
                    arrow: TutorialArrow(from: CGPoint(x: stageW * 0.42, y: padRect.minY - 34), to: CGPoint(x: padRect.midX, y: padRect.minY - 3), bend: 14),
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
