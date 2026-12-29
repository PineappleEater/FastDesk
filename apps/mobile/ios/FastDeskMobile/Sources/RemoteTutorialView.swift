import SwiftUI
import UIKit

enum RemoteTutorial {
    static let completedKey = "remote.tutorial.v5.completed"
}

private struct TutorialCardFrameKey: PreferenceKey {
    static var defaultValue: CGRect? = nil
    static func reduce(value: inout CGRect?, nextValue: () -> CGRect?) {
        if let next = nextValue() { value = next }
    }
}

/// Collects real rendered view frames in the `"streamStage"` coordinate space so
/// tutorial cutouts and hairline arrows lock dead-center to 0.0 pt onto every control.
struct TutorialAnchorFramesKey: PreferenceKey {
    static var defaultValue: [String: CGRect] = [:]
    static func reduce(value: inout [String: CGRect], nextValue: () -> [String: CGRect]) {
        value.merge(nextValue()) { _, new in new }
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
/// interactive walkthrough advances automatically when the user performs each real action.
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
    var filterToken: Int
    var keyboardToken: Int
    var measuredFrames: [String: CGRect] = [:]
}

private enum TutorialStep: Int, CaseIterable {
    case welcome = 0
    case openInput = 1
    case switchInputMode = 2
    case tryLeftClick = 3
    case tryRightClick = 4
    case tryEdgeScroll = 5
    case tryPinchZoom = 6
    case openDisplay = 7
    case tryDisplayLook = 8
    case openAndExploreControls = 9
    case orbAndDisplays = 10
    case gesturesAndDone = 11

    static var total: Int { allCases.count }
}

private struct TutorialTarget: Equatable {
    let rect: CGRect
    let cornerRadius: CGFloat
    let slotOffset: CGFloat
    let showScrollDot: Bool
    let isCanvas: Bool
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

/// Complete 12-step interactive, click-to-advance walkthrough styled in restrained
/// Apple design language (Liquid Glass / regularMaterial, monochrome + single system accent,
/// even-odd touch-passthrough cutouts, hairline curved arrows).
struct RemoteTutorialOverlay: View {
    let liveDock: DockLayout?
    let liveSize: CGSize
    let landscape: Bool
    var safeEdges: EdgeInsets = EdgeInsets()
    var liveContext: TutorialLiveContext? = nil
    var initialStep: Int = 0
    var onClosePanel: () -> Void = {}
    var onSelectFullTrackpad: () -> Void = {}
    let onFinish: () -> Void

    @State private var stepIndex = 0
    @State private var measuredCardRect: CGRect? = nil
    @State private var stepCompleted = false
    @State private var advanceTask: Task<Void, Never>?
    @State private var arrowProgress: CGFloat = 0
    @State private var pulse = false
    @State private var scrollOffset: CGFloat = -1

    // Baselines captured at step entry to detect real user interactions.
    @State private var baseTouchMode: TouchControlMode = .directTouch
    @State private var baseLeftClick = 0
    @State private var baseRightClick = 0
    @State private var baseScroll = 0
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
    @State private var sawLandscapeInStep10 = false
    @State private var overviewWasOpened = false
    @State private var previewModeSelected = 0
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
        .onDisappear {
            advanceTask?.cancel()
        }
        .onChange(of: stepIndex) { _ in
            measuredCardRect = nil
            stepCompleted = false
            captureBaselines()
            triggerStepAnimation()
        }
        .onChange(of: landscape) { isWide in
            measuredCardRect = nil
            if step == .orbAndDisplays && isWide && !sawLandscapeInStep10 {
                sawLandscapeInStep10 = true
                if liveDock?.allDisplays == nil && liveDock?.fold != nil {
                    completeCurrentStep(closePanelOnAdvance: false)
                }
            }
        }
        .onChange(of: liveContext) { ctx in
            guard let ctx else { return }
            evaluateLiveCompletion(ctx)
        }
        .accessibilityElement(children: .contain)
    }

    // MARK: - Step Completion & Baselines

    private func captureBaselines() {
        guard let ctx = liveContext else { return }
        baseTouchMode = ctx.touchMode
        baseLeftClick = ctx.leftClickToken
        baseRightClick = ctx.rightClickToken
        baseScroll = ctx.scrollToken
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
        sawLandscapeInStep10 = landscape
        overviewWasOpened = ctx.showingOverview
    }

    private func triggerStepAnimation() {
        if reduceMotion {
            arrowProgress = 1
            return
        }
        arrowProgress = 0
        withAnimation(.easeOut(duration: 0.42).delay(0.04)) {
            arrowProgress = 1
        }
    }

    private func evaluateLiveCompletion(_ ctx: TutorialLiveContext) {
        guard !stepCompleted else { return }
        switch step {
        case .openInput:
            if ctx.panel == .input {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .switchInputMode:
            if ctx.touchMode != baseTouchMode {
                completeCurrentStep(closePanelOnAdvance: true)
            }
        case .tryLeftClick:
            if ctx.leftClickToken > baseLeftClick {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .tryRightClick:
            if ctx.rightClickToken > baseRightClick {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .tryEdgeScroll:
            if ctx.scrollToken > baseScroll {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .tryPinchZoom:
            if abs(ctx.zoom - baseZoom) > 0.06 {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .openDisplay:
            if ctx.panel == .display {
                completeCurrentStep(closePanelOnAdvance: false)
            }
        case .tryDisplayLook:
            let changed = ctx.filterToken > baseFilterToken
                || ctx.backdrop != baseBackdrop
                || ctx.fps != baseFps
                || ctx.preset != basePreset
                || ctx.bitrateKbps != baseBitrate
                || ctx.fitWindow != baseFitWindow
            if changed {
                completeCurrentStep(closePanelOnAdvance: true)
            }
        case .orbAndDisplays:
            if ctx.showingOverview {
                overviewWasOpened = true
            } else if overviewWasOpened {
                completeCurrentStep(closePanelOnAdvance: false)
            } else if liveDock?.allDisplays == nil && landscape && liveDock?.fold != nil {
                if ctx.dockFolded != baseFolded || ctx.orbFractionKey != baseOrbKey {
                    completeCurrentStep(closePanelOnAdvance: false)
                }
            }
        case .gesturesAndDone:
            if ctx.keyboardToken > baseKeyboard {
                UINotificationFeedbackGenerator().notificationOccurred(.success)
                stepCompleted = true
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
            if step == .switchInputMode || step == .tryDisplayLook || step == .openAndExploreControls {
                onClosePanel()
            }
            withAnimation(.spring(response: 0.34, dampingFraction: 0.86)) {
                stepIndex -= 1
            }
        }
    }

    // MARK: - Live Touch-Passthrough Overlay

    private func liveBody(dock: DockLayout, ctx: TutorialLiveContext, size: CGSize, edges: EdgeInsets) -> some View {
        // Hide dimming while the user views the live All Displays overview on step 10.
        if step == .orbAndDisplays && ctx.showingOverview {
            return AnyView(
                VStack {
                    HStack {
                        Spacer()
                        Button {
                            completeCurrentStep(closePanelOnAdvance: false)
                        } label: {
                            Label(mobileActionLabel("已完成，继续", "Done, continue"), systemImage: "checkmark")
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
        let preferred = preferredLiveCardSize(step: step, ctx: ctx, size: size, landscape: landscape)
        let cardRect = TutorialCardLayout.place(
            in: size,
            safeTop: edges.top,
            safeBottom: edges.bottom,
            safeLeading: edges.leading,
            safeTrailing: edges.trailing,
            landscape: landscape,
            avoid: targets.filter { !$0.isCanvas }.map(\.rect),
            preferredSize: preferred
        )
        let arrowTargets = targets.filter { !$0.isCanvas }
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
                // Touch-passthrough even-odd scrim: real controls shine through unblocked.
                if !cutoutRects.isEmpty {
                    EvenOddCutoutShape(rects: cutoutRects)
                        .fill(Color.black.opacity(0.40), style: FillStyle(eoFill: true))
                        .frame(width: size.width, height: size.height)
                        .allowsHitTesting(false)
                } else {
                    Color.black.opacity(0.32)
                        .frame(width: size.width, height: size.height)
                        .allowsHitTesting(false)
                }

                // Hairline white borders around active cutouts (no neon glow, true circles when round).
                ForEach(Array(targets.enumerated()), id: \.offset) { _, target in
                    if !target.isCanvas {
                        let isRound = target.cornerRadius >= min(target.rect.width, target.rect.height) * 0.5 - 0.5
                        Group {
                            if isRound {
                                Circle()
                                    .strokeBorder(Color.white.opacity(0.90), lineWidth: 1.5)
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

                // Minimal curved white hairline arrows connecting card to active controls.
                ForEach(Array(arrows.enumerated()), id: \.offset) { _, arrow in
                    MinimalCurvedArrowView(arrow: arrow, progress: arrowProgress, pulse: pulse)
                        .frame(width: size.width, height: size.height, alignment: .topLeading)
                }

                // Compact top chrome: avoids top-right All Displays button & left/right bezels.
                topChrome(dock: dock, ctx: ctx, edges: edges, width: size.width, compact: landscape)

                // Content-hugging Apple TipKit popover card centered inside its non-overlapping slot.
                guideCard(ctx: ctx, compact: landscape, isLive: true)
                    .frame(width: cardRect.width)
                    .frame(maxHeight: cardRect.height)
                    .frame(width: cardRect.width, height: cardRect.height, alignment: .center)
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
        if step == .gesturesAndDone {
            return landscape
                ? CGSize(width: min(500, size.width * 0.56), height: min(300, size.height - 72))
                : CGSize(width: min(340, size.width - 40), height: min(480, size.height - 108))
        }
        if step == .welcome {
            return CGSize(width: min(296, size.width - 60), height: 210)
        }
        let hasOpenPanel = ctx?.panel != nil && (step == .switchInputMode || step == .tryDisplayLook || step == .openAndExploreControls)
        if landscape {
            let maxW = min(278, max(226, size.width * 0.30))
            let maxH: CGFloat = hasOpenPanel ? 236 : 220
            return CGSize(width: maxW, height: min(maxH, max(160, size.height * 0.68)))
        }
        let maxW = min(296, size.width - 60)
        let maxH: CGFloat = hasOpenPanel ? 210 : 220
        return CGSize(width: maxW, height: min(maxH, max(150, size.height * 0.30)))
    }

    private func liveTargets(dock: DockLayout, ctx: TutorialLiveContext, size: CGSize, edges: EdgeInsets) -> [TutorialTarget] {
        let w = size.width
        let h = size.height
        let m = ctx.measuredFrames
        func rectTarget(_ key: String, fallback: CGRect?, inset: CGFloat = -2, radius: CGFloat = 14) -> [TutorialTarget] {
            guard let r = m[key] ?? fallback else { return [] }
            let box = r.insetBy(dx: inset, dy: inset)
            return [TutorialTarget(rect: box, cornerRadius: radius, slotOffset: 0, showScrollDot: false, isCanvas: false)]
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
        case .welcome, .gesturesAndDone:
            return []
        case .openInput:
            if landscape && ctx.dockFolded { return circleTarget("dock.orb", fallback: dock.fold) }
            return rectTarget("dock.input", fallback: dock.barItemRect(index: 3, landscape: landscape))
        case .switchInputMode:
            if ctx.panel == .input { return panelTarget(isDisplay: false, isInput: true) }
            if landscape && ctx.dockFolded { return circleTarget("dock.orb", fallback: dock.fold) }
            return rectTarget("dock.input", fallback: dock.barItemRect(index: 3, landscape: landscape))
        case .tryLeftClick:
            if landscape {
                let r = m["bezel.leftKey"] ?? dock.leftKey ?? CGRect(x: 0, y: 0, width: max(44, dock.leftBezel), height: h * 0.5)
                return [TutorialTarget(rect: r, cornerRadius: 10, slotOffset: -10, showScrollDot: false, isCanvas: false)]
            }
            if ctx.touchMode == .trackpadRelative {
                let stripH = min(56, max(42, dock.canvas.height * 0.12))
                let y = max(dock.canvas.minY + 12, dock.canvas.maxY - stripH - 4)
                let halfW = max(48, (dock.canvas.width - 24 - 8) * 0.5)
                return [TutorialTarget(rect: CGRect(x: 12, y: y, width: halfW, height: stripH), cornerRadius: 14, slotOffset: -12, showScrollDot: false, isCanvas: false)]
            }
            return [TutorialTarget(rect: dock.canvas, cornerRadius: 0, slotOffset: 0, showScrollDot: false, isCanvas: true)]
        case .tryRightClick:
            if landscape {
                let r = m["bezel.rightKey"] ?? dock.rightKey ?? CGRect(x: 0, y: h * 0.5, width: max(44, dock.leftBezel), height: h * 0.5)
                return [TutorialTarget(rect: r, cornerRadius: 10, slotOffset: 10, showScrollDot: false, isCanvas: false)]
            }
            if ctx.touchMode == .trackpadRelative {
                let stripH = min(56, max(42, dock.canvas.height * 0.12))
                let y = max(dock.canvas.minY + 12, dock.canvas.maxY - stripH - 4)
                let halfW = max(48, (dock.canvas.width - 24 - 8) * 0.5)
                return [TutorialTarget(rect: CGRect(x: 12 + halfW + 8, y: y, width: halfW, height: stripH), cornerRadius: 14, slotOffset: 12, showScrollDot: false, isCanvas: false)]
            }
            return [TutorialTarget(rect: dock.canvas, cornerRadius: 0, slotOffset: 0, showScrollDot: false, isCanvas: true)]
        case .tryEdgeScroll:
            if landscape {
                let r = m["bezel.rightScroll"] ?? dock.rightScroll ?? CGRect(x: w - max(44, dock.rightBezel), y: 0, width: max(44, dock.rightBezel), height: h)
                return [TutorialTarget(rect: r, cornerRadius: 10, slotOffset: 0, showScrollDot: true, isCanvas: false)]
            }
            let stripH = min(210, max(110, dock.canvas.height * 0.34))
            let rect = CGRect(x: max(12, dock.canvas.maxX - 42), y: max(dock.canvas.minY + 20, dock.canvas.maxY - stripH - 12), width: 34, height: stripH)
            return [TutorialTarget(rect: rect, cornerRadius: 14, slotOffset: 0, showScrollDot: true, isCanvas: false)]
        case .tryPinchZoom:
            return [TutorialTarget(rect: dock.canvas, cornerRadius: 0, slotOffset: 0, showScrollDot: false, isCanvas: true)]
        case .openDisplay:
            if landscape && ctx.dockFolded { return circleTarget("dock.orb", fallback: dock.fold) }
            return rectTarget("dock.display", fallback: dock.barItemRect(index: 0, landscape: landscape))
        case .tryDisplayLook:
            if ctx.panel == .display { return panelTarget(isDisplay: true, isInput: false) }
            if landscape && ctx.dockFolded { return circleTarget("dock.orb", fallback: dock.fold) }
            return rectTarget("dock.display", fallback: dock.barItemRect(index: 0, landscape: landscape))
        case .openAndExploreControls:
            if ctx.panel == .controls { return panelTarget(isDisplay: false, isInput: false) }
            if landscape && ctx.dockFolded { return circleTarget("dock.orb", fallback: dock.fold) }
            return circleTarget("dock.controls", fallback: dock.barItemRect(index: 2, landscape: landscape))
        case .orbAndDisplays:
            if let all = m["dock.allDisplays"] ?? dock.allDisplays {
                return circleTarget("dock.allDisplays", fallback: all)
            }
            if landscape, let fold = m["dock.orb"] ?? dock.fold {
                return circleTarget("dock.orb", fallback: fold)
            }
            return rectTarget("dock.rotate", fallback: dock.barItemRect(index: 1, landscape: landscape))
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
        return HStack(spacing: 12) {
            HStack(spacing: 8) {
                ProgressView(value: Double(stepIndex + 1), total: Double(TutorialStep.total))
                    .progressViewStyle(.linear)
                    .tint(Color.accentColor)
                    .frame(width: compact ? 86 : 104)
                Text("\(stepIndex + 1) / \(TutorialStep.total)")
                    .font(.caption.monospacedDigit().weight(.medium))
                    .foregroundStyle(Color.white.opacity(0.90))
                    .shadow(color: .black.opacity(0.35), radius: 2)
            }
            .padding(.horizontal, 12)
            .frame(height: 32)
            .background(Color.black.opacity(0.36), in: Capsule())
            .allowsHitTesting(false)

            Spacer()

            Button(action: onFinish) {
                Text(mobileActionLabel("跳过教程", "Skip"))
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(Color.white)
                    .padding(.horizontal, 13)
                    .frame(height: 32)
                    .background(Color.black.opacity(0.36), in: Capsule())
                    .overlay(Capsule().strokeBorder(Color.white.opacity(0.18), lineWidth: 0.75))
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("tutorial.skip")
        }
        .frame(width: max(120, width - leftClear - rightClear))
        .padding(.leading, leftClear)
        .padding(.top, max(8, edges.top + 4))
        .frame(width: width, height: 48 + max(8, edges.top + 4), alignment: .topLeading)
    }

    // MARK: - Restrained Apple Frosted Guide Card

    private func guideCard(ctx: TutorialLiveContext?, compact: Bool, isLive: Bool) -> some View {
        let copy = stepCopy(ctx: ctx, isLive: isLive)
        let isWaitingAction = isInteractiveWaiting(ctx: ctx, isLive: isLive)
        let pad: CGFloat = compact ? 14 : 16
        let shape = RoundedRectangle(cornerRadius: 20, style: .continuous)
        let bodyStack = VStack(alignment: .leading, spacing: 8) {
            Text(copy.detail)
                .font(compact ? .system(size: 14) : .subheadline)
                .lineSpacing(2.5)
                .foregroundStyle(Color.primary.opacity(0.76))
                .fixedSize(horizontal: false, vertical: true)

            stepAuxiliaryContent(ctx: ctx, compact: compact, isLive: isLive)
        }
        .frame(maxWidth: .infinity, alignment: .leading)

        return VStack(alignment: .leading, spacing: compact ? 8 : 10) {
            HStack(spacing: 8) {
                Text(copy.title)
                    .font(.system(size: compact ? 16 : 17, weight: .semibold))
                    .foregroundStyle(.primary)
                    .lineLimit(2)
                Spacer(minLength: 4)
                if stepCompleted {
                    Label(mobileActionLabel("已完成", "Done"), systemImage: "checkmark")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(Color.accentColor)
                        .padding(.horizontal, 9)
                        .padding(.vertical, 3.5)
                        .background(Color.accentColor.opacity(0.12), in: Capsule())
                        .transition(.opacity.combined(with: .scale(scale: 0.9)))
                } else if isWaitingAction {
                    HStack(spacing: 5) {
                        Circle()
                            .fill(Color.accentColor)
                            .frame(width: 6.5, height: 6.5)
                            .opacity(pulse ? 1.0 : 0.35)
                        Text(mobileActionLabel("请操作", "Try it"))
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.secondary)
                    }
                }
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
            return step != .welcome && step != .gesturesAndDone && step != .openAndExploreControls
        }
        switch step {
        case .welcome, .gesturesAndDone:
            return false
        case .openAndExploreControls:
            return ctx?.panel != .controls
        case .orbAndDisplays:
            if liveDock?.allDisplays != nil { return true }
            if landscape && liveDock?.fold != nil { return true }
            return false
        default:
            return true
        }
    }

    @ViewBuilder
    private func stepAuxiliaryContent(ctx: TutorialLiveContext?, compact: Bool, isLive: Bool) -> some View {
        switch step {
        case .switchInputMode:
            let items: [(String, String)] = [
                (mobileActionLabel("直接触控", "Direct"), mobileActionLabel("点哪点哪", "Tap to click")),
                (mobileActionLabel("触控板", "Trackpad"), mobileActionLabel("下/侧控鼠", "Laptop pad")),
                (mobileActionLabel("全屏触控板", "Full pad"), mobileActionLabel("边缘滚轮", "Edge scroll"))
            ]
            HStack(spacing: 6) {
                ForEach(items, id: \.0) { name, sub in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(name).font(.system(size: 12, weight: .semibold)).foregroundStyle(.primary).lineLimit(1)
                        Text(sub).font(.system(size: 11)).foregroundStyle(.tertiary).lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 6)
                    .background(Color.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
                }
            }
        case .tryLeftClick:
            if isLive, let ctx, !landscape && ctx.touchMode == .directTouch {
                Button {
                    onSelectFullTrackpad()
                } label: {
                    Text(mobileActionLabel("切到全屏触控板体验侧边键", "Switch to Full Trackpad"))
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(Color.accentColor)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(Color.accentColor.opacity(0.12), in: Capsule())
                }
                .buttonStyle(.plain)
            }
        case .tryDisplayLook:
            let looks: [(String, Double)] = [
                (mobileActionLabel("原画", "Orig"), 0.82),
                (mobileActionLabel("锐化", "Sharp"), 0.65),
                (mobileActionLabel("暖色", "Warm"), 0.56),
                (mobileActionLabel("深色", "Dark"), 0.25),
                (mobileActionLabel("鲜艳", "Vivid"), 0.45),
                (mobileActionLabel("单色", "Mono"), 0.36)
            ]
            VStack(alignment: .leading, spacing: 4) {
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
                                    Text(item.0).font(.system(size: 12, weight: .medium)).foregroundStyle(.primary)
                                }
                                .padding(.horizontal, 8)
                                .padding(.vertical, 4)
                                .background(Color.primary.opacity(!isLive && previewFilterIndex == idx ? 0.16 : 0.06), in: Capsule())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
                Text(mobileActionLabel("含 25%–100% 强度、30/60/120/144 fps、码率、4:4:4 及灰/黑边缘背景。", "25%–100% strength, 30/60/120/144 fps, bitrate, 4:4:4 & Gray/Black backdrop."))
                    .font(.system(size: 11.5))
                    .foregroundStyle(.tertiary)
                    .lineLimit(2)
            }
        case .openAndExploreControls:
            if ctx?.panel == .controls || !isLive {
                let rows = [
                    (mobileActionLabel("线路切换", "Route"), mobileActionLabel("自动 / 直连 / Tailscale / 中继", "Auto / Direct / Relay")),
                    (mobileActionLabel("远程麦克风", "Remote mic"), mobileActionLabel("后台自动暂停并归还原麦", "Auto-pauses in background")),
                    (mobileActionLabel("安全与电源", "Control"), mobileActionLabel("防窥 / 静音 / 锁屏解锁 / 休眠重启", "Privacy / Mute / Lock")),
                    (mobileActionLabel("远程工具", "Tools"), mobileActionLabel("文件（含相册）· 终端 · 剪贴板", "Files · Term · Clipboard"))
                ]
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(rows, id: \.0) { k, v in
                        HStack(spacing: 6) {
                            Text(k).font(.system(size: 12, weight: .semibold)).foregroundStyle(.primary).frame(width: 72, alignment: .leading)
                            Text(v).font(.system(size: 11.5)).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                }
            }
        case .gesturesAndDone:
            let items: [(String, String, String)] = [
                ("hand.tap", mobileActionLabel("单击 / 双击 / 长按", "Tap / Double / Hold"), mobileActionLabel("点击双击；直接触控长按右键", "Click, double; hold right")),
                ("hand.point.up.left.and.text", mobileActionLabel("双击按住拖动", "Double-tap hold"), mobileActionLabel("轻震后拖动窗口或选字", "Haptic hold to drag")),
                ("hand.draw", mobileActionLabel("双指轻点 & 滑动", "2-finger tap/scroll"), mobileActionLabel("右键与顺滑滚页", "Right click & scroll")),
                ("arrow.up.left.and.arrow.down.right", mobileActionLabel("双指捏合缩放", "2-finger pinch"), mobileActionLabel("放大画面并双指平移", "Zoom & two-finger pan")),
                ("keyboard", mobileActionLabel("三指轻点", "3-finger tap"), mobileActionLabel("呼出或收起系统键盘", "Toggle keyboard")),
                ("rectangle.3.group", mobileActionLabel("三指滑动", "3-finger swipe"), mobileActionLabel(isPad ? "上滑多任务；Mac 桌面 / Win 窗口" : "上滑多任务；Mac 桌面 / Win 窗口", "Spaces & windows"))
            ]
            let cols = compact
                ? [GridItem(.flexible(), spacing: 6), GridItem(.flexible(), spacing: 6), GridItem(.flexible(), spacing: 6)]
                : [GridItem(.flexible(), spacing: 7), GridItem(.flexible(), spacing: 7)]
            LazyVGrid(columns: cols, spacing: compact ? 6 : 7) {
                ForEach(items, id: \.1) { icon, title, sub in
                    VStack(alignment: .leading, spacing: 3) {
                        Image(systemName: icon)
                            .font(.system(size: 15, weight: .medium))
                            .foregroundStyle(.primary)
                        Text(title)
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(.primary)
                            .lineLimit(1)
                            .minimumScaleFactor(0.75)
                        Text(sub)
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                            .minimumScaleFactor(0.75)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(compact ? 7 : 8)
                    .background(Color.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                }
            }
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
                Button {
                    goToNext()
                } label: {
                    Text(mobileActionLabel("开始体验", "Start"))
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Color.white)
                        .padding(.horizontal, 18)
                        .frame(minHeight: 34)
                        .background(Color.accentColor, in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("tutorial.next")
            } else if step == .gesturesAndDone {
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
            } else if step == .openAndExploreControls && ctx?.panel == .controls {
                Button {
                    goToNext(closePanel: true)
                } label: {
                    Text(mobileActionLabel("下一步", "Next"))
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Color.white)
                        .padding(.horizontal, 16)
                        .frame(minHeight: 34)
                        .background(Color.accentColor, in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("tutorial.next")
            } else if step == .orbAndDisplays && isLive && liveDock?.allDisplays == nil && !(landscape && liveDock?.fold != nil) {
                Button {
                    goToNext()
                } label: {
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
                    goToNext(closePanel: step == .switchInputMode || step == .tryDisplayLook || step == .openAndExploreControls)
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
                    "接下来用 12 个简短步骤带你实际操作一遍：点击高亮处即可自动进入下一步，随时可跳过。",
                    "Walk through 12 short hands-on steps. Tap each highlighted control to advance automatically, or skip anytime."
                )
            )
        case .openInput:
            return (
                mobileActionLabel("打开「操作」面板", "Open Input"),
                folded
                    ? mobileActionLabel("先轻点左侧悬浮球展开快捷栏，再点击「操作」。", "Tap the floating orb first to expand the dock, then tap Input.")
                    : mobileActionLabel("点击高亮的「操作」图标，查看三种远控操作模式。", "Tap the highlighted Input button to open the control modes.")
            )
        case .switchInputMode:
            return (
                mobileActionLabel("切换三种操作模式", "Switch input modes"),
                mobileActionLabel(
                    "在已打开的面板中任选一种模式试试（可随时调整指针/滚轮速度与小按钮吸附）。",
                    "Tap any mode inside the open panel. You can also tune pointer speed, scroll speed, and button magnet."
                )
            )
        case .tryLeftClick:
            return (
                mobileActionLabel("体验左键点击位置", "Try left click"),
                landscape
                    ? mobileActionLabel("轻按高亮的左上角边缘区域触发左键（按下即响应并有轻微震动）。", "Press the highlighted upper-left bezel for an instant haptic left click.")
                    : mobileActionLabel("竖屏触控板底部左侧为左键（轻点单击，停住 0.19s 按住拖动）；轻点一次试试。", "In portrait trackpad, bottom-left is left click (rest 0.19s to drag). Tap once to try.")
            )
        case .tryRightClick:
            return (
                mobileActionLabel("体验右键点击位置", "Try right click"),
                landscape
                    ? mobileActionLabel("轻按高亮的左下角边缘区域触发右键；平时也可双指轻点画面。", "Press the highlighted lower-left bezel for right click, or tap anywhere with two fingers.")
                    : mobileActionLabel("竖屏触控板底部右侧为右键；也可双指轻点画面（直接触控支持长按）。", "Bottom-right is right click in portrait trackpad, or tap anywhere with two fingers.")
            )
        case .tryEdgeScroll:
            return (
                mobileActionLabel("体验右侧边缘惯性滚轮", "Try right-edge scrolling"),
                mobileActionLabel(
                    "在高亮的右侧边缘上下滑动，感受 120 Hz 双指滚轮般的惯性顺滑，轻触即停。",
                    "Slide up and down along the highlighted right edge for 120 Hz inertia scrolling."
                )
            )
        case .tryPinchZoom:
            return (
                mobileActionLabel("体验双指捏合缩放", "Try pinch to zoom"),
                mobileActionLabel(
                    "双指在画面上捏合放大或缩小，放大后可双指平移；双击再按住可拖动窗口或选字。",
                    "Pinch with two fingers to zoom in or out, then pan. Double-tap and hold to drag or select text."
                )
            )
        case .openDisplay:
            return (
                mobileActionLabel("打开「显示」面板", "Open Display"),
                folded
                    ? mobileActionLabel("先轻点悬浮球展开快捷栏，再点击「显示」。", "Tap the orb first to expand the dock, then tap Display.")
                    : mobileActionLabel("点击高亮的「显示」图标，调整清晰度、帧率、画面滤镜与背景。", "Tap Display to explore resolution, frame rate, filters, and backdrop.")
            )
        case .tryDisplayLook:
            return (
                mobileActionLabel("体验滤镜、帧率与背景", "Try filters & backdrop"),
                mobileActionLabel(
                    "在已打开的「显示」面板中切换任意画面滤镜（仅影响本机，不改电脑屏）、边缘背景或帧率即可继续。",
                    "Change any filter (device-side only), edge backdrop, preset, or FPS inside the open Display panel."
                )
            )
        case .openAndExploreControls:
            if ctx?.panel == .controls || !isLive {
                return (
                    mobileActionLabel("探索「控制中心」", "Control Center"),
                    mobileActionLabel(
                        "这里汇总了连接线路、远程麦克风与常用工具，浏览后点「下一步」继续。",
                        "Routes, remote microphone, and remote tools live here. Tap Next when ready."
                    )
                )
            }
            return (
                mobileActionLabel("打开「控制中心」", "Open Control Center"),
                folded
                    ? mobileActionLabel("先轻点悬浮球展开快捷栏，再点击中央「控制中心」。", "Tap the orb first, then tap Control Center in the middle.")
                    : mobileActionLabel("点击中央圆钮「控制中心」，查看线路切换、麦克风与远控工具。", "Tap the center Control Center button for routes, mic, and tools.")
            )
        case .orbAndDisplays:
            if liveDock?.allDisplays != nil || !isLive {
                return (
                    mobileActionLabel("悬浮球与「全部显示器」", "Orb & All Displays"),
                    mobileActionLabel(
                        "点击边角「全部显示器」查看真实多屏排列比例并秒切，横屏同位置再点关闭；悬浮球拖动可磁吸边缘并避开灵动岛。",
                        "Tap All Displays for true monitor proportions and instant switching (same spot closes in landscape). Drag the orb to snap cleanly around the cutout."
                    )
                )
            }
            return (
                mobileActionLabel("悬浮球磁吸与旋转", "Floating orb & rotate"),
                landscape
                    ? mobileActionLabel("轻点悬浮球收起/展开，按住拖动会自动磁吸边缘避开灵动岛；多屏电脑边角会显示「全部显示器」。", "Tap the orb to fold/expand or drag to snap around the cutout. Multi-display hosts add a corner All Displays button.")
                    : mobileActionLabel("切到横屏后可使用可拖动磁吸悬浮球与侧边键；点击「旋转」体验或直接下一步。", "Rotate to landscape for the draggable snapping orb and bezel mouse keys.")
            )
        case .gesturesAndDone:
            return (
                mobileActionLabel("完整手势与键盘", "Gestures & keyboard"),
                mobileActionLabel(
                    isPad
                        ? "iPad 支持妙控键盘触控板与蓝牙鼠标悬停、滚轮和右键。随时可在「操作 → 使用教程」或「主页设置 → 通用 → 使用教程」重看。"
                        : "三指轻点可随时呼出/收起键盘。随时可在「操作 → 使用教程」或「主页设置 → 通用 → 使用教程」重看。",
                    isPad
                        ? "iPad supports Magic Keyboard trackpad & mouse hover, scroll, and right click. Replay anytime in Input or Home Settings."
                        : "Three-finger tap toggles the keyboard anytime. Replay in Input → Tutorial or Home Settings → General → Tutorial."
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
                HStack(spacing: 12) {
                    ProgressView(value: Double(stepIndex + 1), total: Double(TutorialStep.total))
                        .progressViewStyle(.linear)
                        .tint(Color.accentColor)
                        .frame(width: wide ? 100 : 112)
                    Text("\(stepIndex + 1) / \(TutorialStep.total)")
                        .font(.caption.monospacedDigit().weight(.medium))
                        .foregroundStyle(Color.white.opacity(0.84))
                    Spacer()
                    Button(action: onFinish) {
                        Text(mobileActionLabel("跳过教程", "Skip"))
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(Color.white)
                            .padding(.horizontal, 13)
                            .frame(height: 32)
                            .background(Color.white.opacity(0.14), in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("tutorial.skip")
                }
                .padding(.horizontal, max(16, edges.leading + 10))
                .padding(.top, max(10, edges.top + 6))

                if step == .welcome || step == .gesturesAndDone {
                    Spacer(minLength: 4)
                    guideCard(ctx: nil, compact: wide, isLive: false)
                        .frame(maxWidth: step == .gesturesAndDone ? (wide ? 640 : 460) : 380,
                               maxHeight: step == .gesturesAndDone ? (wide ? 310 : 510) : 220)
                        .padding(.horizontal, 18)
                    Spacer(minLength: 8)
                } else if wide {
                    HStack(alignment: .center, spacing: 18) {
                        interactivePreviewStage(maxW: max(230, bounds.width * 0.50), maxH: max(180, bounds.height - 96))
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                        guideCard(ctx: nil, compact: true, isLive: false)
                            .frame(maxWidth: min(390, bounds.width * 0.44), maxHeight: min(260, bounds.height - 96))
                    }
                    .padding(.horizontal, max(16, edges.leading + 10))
                    .padding(.bottom, max(12, edges.bottom + 8))
                } else {
                    interactivePreviewStage(maxW: max(240, bounds.width - 36), maxH: max(165, bounds.height * 0.34))
                        .padding(.horizontal, 18)
                    guideCard(ctx: nil, compact: false, isLive: false)
                        .frame(maxWidth: 440, maxHeight: max(210, bounds.height * 0.42))
                        .padding(.horizontal, 16)
                    Spacer(minLength: max(10, edges.bottom + 6))
                }
            }
        }
    }

    private func interactivePreviewStage(maxW: CGFloat, maxH: CGFloat) -> some View {
        let stageW = min(maxW, isPad ? 460 : 390)
        let stageH = min(maxH, stageW * 0.56)
        let bezel: CGFloat = max(32, min(42, stageW * 0.11))
        let orbCenter = CGPoint(x: bezel * 0.5, y: 28)
        let allCenter = CGPoint(x: stageW - bezel * 0.5, y: 28)
        let dockRect = CGRect(x: stageW * 0.22, y: stageH - 34, width: stageW * 0.56, height: 24)
        let slotW = (dockRect.width - 8) / 5
        let displaySlot = CGRect(x: dockRect.minX + 4, y: dockRect.minY, width: slotW, height: 24)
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

            // Interactive mini desktop window
            if step == .switchInputMode {
                HStack(spacing: 5) {
                    ForEach(0..<3, id: \.self) { idx in
                        Button {
                            previewModeSelected = idx
                            completeCurrentStep(closePanelOnAdvance: false)
                        } label: {
                            Text([mobileActionLabel("直接", "Direct"), mobileActionLabel("触控板", "Pad"), mobileActionLabel("全屏", "Full")][idx])
                                .font(.system(size: 10, weight: .semibold))
                                .foregroundStyle(Color.white)
                                .padding(.horizontal, 8)
                                .padding(.vertical, 5)
                                .background(previewModeSelected == idx ? Color.accentColor : Color.white.opacity(0.14), in: Capsule())
                        }
                        .buttonStyle(.plain)
                    }
                }
                .position(x: stageW * 0.5, y: stageH * 0.45)
            } else if step == .tryPinchZoom {
                Button { completeCurrentStep(closePanelOnAdvance: false) } label: {
                    VStack(spacing: 4) {
                        Image(systemName: "arrow.up.left.and.arrow.down.right").font(.system(size: 18)).foregroundStyle(Color.white.opacity(0.88))
                        Text(mobileActionLabel("轻点模拟双指捏合", "Tap to simulate pinch")).font(.system(size: 10)).foregroundStyle(Color.white.opacity(0.76))
                    }
                    .padding(12)
                    .background(Color.white.opacity(0.10), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Color.white.opacity(0.45), lineWidth: 1))
                }
                .buttonStyle(.plain)
                .position(x: stageW * 0.5, y: stageH * 0.48)
            } else {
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
                .position(x: stageW * 0.5, y: stageH * 0.42)
            }

            // Interactive orb & All Displays buttons
            Button { if step == .orbAndDisplays { completeCurrentStep(closePanelOnAdvance: false) } } label: {
                Circle().fill(Color.white.opacity(0.18)).frame(width: 22, height: 22)
                    .overlay(Image(systemName: "switch.2").font(.system(size: 9.5, weight: .semibold)).foregroundStyle(.white))
            }
            .buttonStyle(.plain)
            .position(orbCenter)

            Button { if step == .orbAndDisplays { completeCurrentStep(closePanelOnAdvance: false) } } label: {
                Circle().fill(Color.white.opacity(0.18)).frame(width: 22, height: 22)
                    .overlay(Image(systemName: "rectangle.split.2x1").font(.system(size: 9.5, weight: .semibold)).foregroundStyle(.white))
            }
            .buttonStyle(.plain)
            .position(allCenter)

            // Interactive 5-button dock
            HStack(spacing: 0) {
                ForEach(Array(["display", "rotate.right", "switch.2", "hand.point.up.left", "keyboard"].enumerated()), id: \.offset) { idx, name in
                    Button {
                        if (step == .openInput && idx == 3)
                            || (step == .openDisplay && idx == 0)
                            || (step == .openAndExploreControls && idx == 2) {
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

            // Interactive bezel targets for steps 3, 4, 5
            if step == .tryLeftClick {
                previewBezelTap(rect: leftTop, radius: 12) { completeCurrentStep(closePanelOnAdvance: false) }
                MinimalCurvedArrowView(arrow: TutorialArrow(from: CGPoint(x: stageW * 0.34, y: leftTop.midY), to: CGPoint(x: leftTop.maxX + 2, y: leftTop.midY), bend: -14), progress: arrowProgress, pulse: pulse)
            } else if step == .tryRightClick {
                previewBezelTap(rect: leftBot, radius: 12) { completeCurrentStep(closePanelOnAdvance: false) }
                MinimalCurvedArrowView(arrow: TutorialArrow(from: CGPoint(x: stageW * 0.34, y: leftBot.midY), to: CGPoint(x: leftBot.maxX + 2, y: leftBot.midY), bend: 14), progress: arrowProgress, pulse: pulse)
            } else if step == .tryEdgeScroll {
                previewBezelTap(rect: rightStrip, radius: 12) { completeCurrentStep(closePanelOnAdvance: false) }
                Circle().fill(Color.white.opacity(0.92)).frame(width: 8, height: 8)
                    .position(x: rightStrip.midX, y: stageH * 0.50 + scrollOffset * stageH * 0.24)
                    .allowsHitTesting(false)
                MinimalCurvedArrowView(arrow: TutorialArrow(from: CGPoint(x: stageW * 0.68, y: stageH * 0.50), to: CGPoint(x: rightStrip.minX - 2, y: stageH * 0.50), bend: -14), progress: arrowProgress, pulse: pulse)
            } else if step == .openInput {
                previewBorder(rect: inputSlot, radius: 10)
                MinimalCurvedArrowView(arrow: TutorialArrow(from: CGPoint(x: stageW * 0.52, y: stageH * 0.56), to: CGPoint(x: inputSlot.midX, y: inputSlot.minY - 3), bend: 16), progress: arrowProgress, pulse: pulse)
            } else if step == .openDisplay {
                previewBorder(rect: displaySlot, radius: 10)
                MinimalCurvedArrowView(arrow: TutorialArrow(from: CGPoint(x: stageW * 0.44, y: stageH * 0.56), to: CGPoint(x: displaySlot.midX, y: displaySlot.minY - 3), bend: -16), progress: arrowProgress, pulse: pulse)
            } else if step == .openAndExploreControls {
                previewBorder(rect: controlsSlot, radius: 10)
                MinimalCurvedArrowView(arrow: TutorialArrow(from: CGPoint(x: stageW * 0.50, y: stageH * 0.56), to: CGPoint(x: controlsSlot.midX, y: controlsSlot.minY - 3), bend: 14), progress: arrowProgress, pulse: pulse)
            } else if step == .orbAndDisplays {
                previewBorder(rect: CGRect(x: allCenter.x - 16, y: allCenter.y - 16, width: 32, height: 32), radius: 16)
                MinimalCurvedArrowView(arrow: TutorialArrow(from: CGPoint(x: stageW * 0.58, y: stageH * 0.64), to: CGPoint(x: allCenter.x - 12, y: allCenter.y + 12), bend: 22), progress: arrowProgress, pulse: pulse)
            }
        }
        .frame(width: stageW, height: stageH, alignment: .topLeading)
    }

    private func previewBorder(rect: CGRect, radius: CGFloat) -> some View {
        RoundedRectangle(cornerRadius: radius, style: .continuous)
            .strokeBorder(Color.white.opacity(0.88), lineWidth: 1.5)
            .frame(width: rect.width, height: rect.height)
            .offset(x: rect.minX, y: rect.minY)
            .allowsHitTesting(false)
    }

    private func previewBezelTap(rect: CGRect, radius: CGFloat, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            RoundedRectangle(cornerRadius: radius, style: .continuous)
                .fill(Color.white.opacity(0.10))
                .overlay(RoundedRectangle(cornerRadius: radius, style: .continuous).strokeBorder(Color.white.opacity(0.88), lineWidth: 1.5))
                .frame(width: rect.width, height: rect.height)
        }
        .buttonStyle(.plain)
        .offset(x: rect.minX, y: rect.minY)
    }
}
