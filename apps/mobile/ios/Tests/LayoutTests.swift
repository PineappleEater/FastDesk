import Foundation

// Runs on macOS without an installed simulator.
@main
enum LayoutTests {
    static func main() {
        let phone = CGSize(width: 440, height: 860)
        let landscape = CGSize(width: 832, height: 420)
        precondition(DesktopSize.matching(canvas: phone, landscape: false, separate: false, limit: 1920)
            == DesktopSize(width: 984, height: 1920))
        precondition(DesktopSize.matching(canvas: phone, landscape: false, separate: true, limit: 1920)
            == DesktopSize(width: 1408, height: 1920))
        precondition(DesktopSize.matching(canvas: landscape, landscape: true, separate: true, limit: 1920)
            == DesktopSize(width: 1920, height: 1240))
        precondition(DesktopSize.matching(canvas: CGSize(width: 0, height: 0), landscape: false, separate: true, limit: 1920) == nil)
        let video = CGSize(width: 1920, height: 1080)
        // The keys divide the pad beside its strip. Everything else is the pad or the picture.
        let upright = TrackpadLayout(in: phone, video: video, zoom: 1, landscape: false)
        precondition(upright.keys > 44)
        for (x, y, place) in [(20, 859, PadPlace.leftKey), (190, 859, .leftKey), (195, 859, .leftKey), (196, 859, .rightKey),
                              (210, 859, .rightKey), (370, 859, .rightKey), (379, 859, .rightKey),
                              (380, 859, .strip), (380, 640, .strip), (390, 859, .strip), (390, 640, .strip),
                              (20, 780, nil), (20, 100, nil), (430, 100, nil)] {
            precondition(upright.place(at: CGPoint(x: x, y: y), in: phone) == place, "\(x) \(y)")
        }
        let wide = TrackpadLayout(in: landscape, video: video, zoom: 1, landscape: true)
        for (x, y) in [(800, 40), (800, 200), (800, 400)] {
            precondition(wide.place(at: CGPoint(x: x, y: y), in: landscape) == .strip, "\(x) \(y)")
        }
        precondition(wide.place(at: CGPoint(x: 775, y: 200), in: landscape) == nil)
        for (x, y) in [(776, 8), (776, 200), (776, 412), (831, 412)] {
            precondition(wide.place(at: CGPoint(x: x, y: y), in: landscape) == .strip, "divider \(x) \(y)")
        }
        for (x, y) in [(740, 419), (100, 419)] {
            precondition(wide.place(at: CGPoint(x: x, y: y), in: landscape) == nil)
        }
        precondition(TrackpadLayout(in: phone, video: video, zoom: 1, landscape: false, typing: true).keys == 0)
        precondition(TrackpadLayout(in: phone, video: video, zoom: 1, enabled: false, landscape: false)
            .place(at: CGPoint(x: 20, y: 859), in: phone) == nil)
        let before = TypingViewport(zoom: 1, pan: CGPoint(x: 0, y: 0), picture: CGSize(width: 592, height: 333))
        let input = CGSize(width: 592, height: 174)
        for end in [0.0, 0.1, 0.5, 0.8, 1.0] {
            let focused = before.focused(in: input, video: video, anchor: CGPoint(x: end, y: end))
            let scale = 174 / video.height * focused.zoom
            precondition(abs(video.width * scale - 888) < 0.01)
            let x = input.width / 2 + (end - 0.5) * video.width * scale + focused.pan.x
            let y = input.height / 2 + (end - 0.5) * video.height * scale + focused.pan.y
            precondition(x >= -0.01 && x <= input.width + 0.01)
            precondition(y >= -0.01 && y <= input.height + 0.01)
        }
        let manual = TypingViewport(zoom: 2, pan: CGPoint(x: 50, y: 25), picture: before.picture)
        let enlarged = manual.focused(in: input, video: video, anchor: CGPoint(x: 0.7, y: 0.4))
        precondition(enlarged.zoom > 3.8 && enlarged.pan.x < 0 && enlarged.pan.y > 0)
        // Typing follows the pointer only when it leaves the middle.
        let view = CGSize(width: 400, height: 300), large = CGSize(width: 1600, height: 900)
        func follow(_ x: CGFloat, _ y: CGFloat, _ pan: CGPoint = CGPoint(x: 0, y: 0), _ picture: CGSize = large) -> CGPoint? {
            TypingViewport.following(CGPoint(x: x, y: y), picture: picture, pan: pan, in: view)
        }
        precondition(follow(0.5, 0.5) == nil && follow(0.57, 0.59) == nil)
        precondition(follow(0.75, 0.5) == CGPoint(x: -280, y: 0))
        precondition(follow(0, 0) == CGPoint(x: 600, y: 300))
        precondition(follow(0, 0, CGPoint(x: 600, y: 300)) == nil)
        precondition(follow(0, 0.5, CGPoint(x: 0, y: 0), CGSize(width: 400, height: 900)) == nil)
        // Following all the time: the mouse is as far across the view as across the desktop, and at its
        // edge it still has its margin.
        let margin = TypingViewport.margin(view.width)
        func across(_ x: CGFloat) -> CGFloat { margin + x * (view.width - 2 * margin) }
        func carry(_ from: CGFloat, _ to: CGFloat, _ pan: CGFloat) -> CGFloat {
            TypingViewport.carried(from: CGPoint(x: from, y: 0.5), to: CGPoint(x: to, y: 0.5), picture: large,
                                   pan: CGPoint(x: pan, y: 0), in: view).x
        }
        func seen(_ x: CGFloat, _ pan: CGFloat) -> CGFloat { (x - 0.5) * large.width + pan + view.width / 2 }
        for x in stride(from: 0.0, through: 1, by: 0.05) {
            precondition(abs(seen(x, carry(0.5, x, 0)) - across(x)) < 0.01)
        }
        // Two fingers put the picture elsewhere. On the way back the mouse never turns around, stays in
        // view, and the picture rests whenever the mouse does.
        for start in [-190.0, -60, 40, 185] {
            for (from, to) in [(0.3, 0.95), (0.7, 0.05)] {
                var x = from, pan = TypingViewport.home(CGPoint(x: from, y: 0.5), picture: large, in: view).x
                let at = across(from) - view.width / 2
                pan += min(view.width * 0.46 - at, max(-view.width * 0.46 - at, start))
                precondition(abs(carry(x, x, pan) - pan) < 0.01)
                let step = (to - from) / 200
                for _ in 0..<200 {
                    let next = carry(x, x + step, pan)
                    precondition((seen(x + step, next) - seen(x, pan)) * (step > 0 ? 1 : -1) > -0.01)
                    x += step
                    pan = next
                    precondition(seen(x, pan) > 0 && seen(x, pan) < view.width)
                }
                precondition(abs(seen(x, pan) - across(x)) < abs(start) / 2 + 0.01)
            }
        }
        // Following at the edge keeps the same margin. The text cursor needs none.
        let corner = CGPoint(x: 1, y: 0), away = CGPoint(x: 0, y: 0)
        let edge = TypingViewport.following(corner, picture: large, pan: away, in: view, mouse: true)!
        precondition(abs(seen(1, edge.x) - (view.width - margin)) < 0.01)
        let caret = TypingViewport.following(corner, picture: large, pan: away, in: view)!
        precondition(abs(seen(1, caret.x) - view.width) < 0.01)
        // A picture that is only a little smaller than the view moves no more than the margin needs.
        let small = CGSize(width: view.width - 2 * margin, height: view.height)
        precondition(TypingViewport.home(corner, picture: small, in: view).x == 0)
        // The picture arrives without overshoot, and keeps its speed when the goal moves.
        let goal = CGRect(x: -300, y: -200, width: 1200, height: 800)
        for hz in [60.0, 120.0] {
            var glide = PictureGlide(from: CGRect(x: 0, y: 0, width: 400, height: 300))
            var last = glide.shown, steps = 0
            while glide.advance(to: goal, seconds: 1 / hz) {
                precondition(glide.shown.width >= last.width && glide.shown.width <= goal.width + 0.01)
                last = glide.shown
                steps += 1
            }
            precondition(glide.shown == goal && Double(steps) / hz < 0.9)
        }
        print("Verified adaptive sizes and keyboard focus")

        let cases: [(Int, Int, Bool, Bool, Int)] = [
            (320, 540, true, false, 1), (390, 730, true, false, 1),
            (744, 298, true, false, 1), (834, 1090, true, false, 1),
            (1194, 760, true, false, 1), (1194, 760, true, true, 1),
            (592, 768, true, false, 1), (834, 1090, false, false, 2),
            (1194, 760, false, false, 3), (1194, 760, false, true, 2)
        ]
        for (width, height, single, large, columns) in cases {
            let layout = MobileLayout(size: CGSize(width: CGFloat(width), height: CGFloat(height)),
                                      oneOnlineDevice: single, largeText: large)
            precondition(layout.columns == columns)
            precondition(layout.previewHeight > 0 && layout.previewHeight < CGFloat(height))
        }
        var checks = 0
        for (width, height, _, _, _) in cases + [(830, 420, true, false, 2), (1210,782,true,false,2)] {
            let wide = width > height
            let size = DockLayout(in: CGSize(width: CGFloat(width), height: CGFloat(height)), landscape: wide).canvas.size
            let minimum = min(260, size.height * 0.34)
            for video in [CGSize(width: 1920, height: 1080), CGSize(width: 2560, height: 1600),
                          CGSize(width: 1080, height: 1920), CGSize(width: 3440, height: 1440)] {
                let fitBelow = min(size.width / video.width, (size.height - minimum) / video.height)
                let fitBeside = min((size.width - min(180, size.width * 0.40)) / video.width, size.height / video.height)
                var previous = size
                for zoom: CGFloat in [1, 1.25, 1.5, 2, 3, 4, 5] {
                    let pad = TrackpadLayout(in: size, video: video, zoom: zoom, landscape: wide)
                    precondition(pad.onRight == wide && pad.visible)
                    precondition(pad.bottom <= previous.height && pad.right <= previous.width)
                    precondition(wide || pad.bottom == minimum)
                    precondition((pad.bottom == 0) != (pad.right == 0))
                    let fit = min(pad.viewport.width / video.width, pad.viewport.height / video.height)
                    precondition(abs(fit - (wide ? fitBeside : fitBelow)) < 0.0001)
                    precondition(abs(size.width - pad.viewport.width - pad.right) < 0.001)
                    precondition(abs(size.height - pad.viewport.height - pad.bottom) < 0.001)
                    precondition(!TrackpadLayout(in: size, video: video, zoom: zoom, enabled: false, landscape: wide).visible)
                    previous = CGSize(width: pad.right, height: pad.bottom)
                    checks += 1
                }
            }
        }
        let reduced = CGSize(width: 440, height: 300)
        let desktop = CGSize(width: 1920, height: 1080)
        precondition(TrackpadLayout(in: reduced, video: desktop, zoom: 1, landscape: false).bottom > 0)
        precondition(TrackpadLayout(in: reduced, video: desktop, zoom: 1, landscape: true).right > 0)
        print("Verified \(checks) trackpad placements")
        checkDock()
        for os in ["darwin", "Darwin 25", "macOS", "Linux"] { precondition(!isWindowsDesktop(os)) }
        for os in ["Win32", "Windows 11"] { precondition(isWindowsDesktop(os)) }
        print("Verified \(cases.count) layouts and six host names")
    }

    /// Multi-device invariant check: controls stay on screen, symmetric OLED bezels in full-trackpad,
    /// vertical top-to-bottom landscape bar below collapse button, cutout avoidance for orb and stack,
    /// and constant canvas across folded/unfolded and every orb position.
    static func checkDock() {
        var checks = 0
        // Portrait devices
        for size in [CGSize(width: 320, height: 548), CGSize(width: 375, height: 647),
                     CGSize(width: 440, height: 897), CGSize(width: 834, height: 1170)] {
            let screen = CGRect(origin: .zero, size: size)
            for mouseKey in [false, true] {
                let dock = DockLayout(in: size, landscape: false, housingLeft: 0, housingRight: 0,
                                      bottom: 34, mouseKey: mouseKey, rightScrollBezel: false)
                let bar = dock.bar!
                precondition(dock.fold == nil && dock.leftKey == nil && dock.rightKey == nil && dock.rightScroll == nil && dock.rotateKey == nil && dock.keyboardKey == nil)
                precondition(screen.contains(bar) && bar.width / 5 >= 44 && bar.height >= 44)
                precondition(abs(bar.midX - size.width / 2) < 0.01)
                precondition(!bar.intersects(dock.panel) && !bar.intersects(dock.canvas))
                precondition(screen.contains(dock.panel) && screen.contains(dock.canvas))
                checks += 1
            }
        }
        // Landscape devices spanning Dynamic Island, Notch, SE, Android flagship/compact, foldables, tablets, split view
        let devices: [(CGSize, CGFloat)] = [
            (CGSize(width: 852, height: 393), 59),   // iPhone 15/16 Pro
            (CGSize(width: 874, height: 402), 62),   // iPhone 16 Pro
            (CGSize(width: 956, height: 440), 62),   // iPhone 16 Pro Max
            (CGSize(width: 844, height: 390), 47),   // Notch iPhone
            (CGSize(width: 667, height: 375), 0),    // iPhone SE
            (CGSize(width: 891, height: 411), 28),   // Android flagship punch-hole
            (CGSize(width: 780, height: 360), 36),   // Android mid punch-hole
            (CGSize(width: 640, height: 336), 48),   // Android compact wide cutout
            (CGSize(width: 840, height: 700), 0),    // Unfolded foldable
            (CGSize(width: 744, height: 660), 0),    // Compact foldable
            (CGSize(width: 1133, height: 744), 0),   // iPad mini
            (CGSize(width: 1194, height: 834), 0),   // iPad Pro 11
            (CGSize(width: 1366, height: 1024), 0),  // iPad Pro 12.9
            (CGSize(width: 1280, height: 760), 0),   // Android tablet
            (CGSize(width: 560, height: 380), 0),    // Split-view small landscape window
        ]
        let orbGrid: [(CGFloat?, CGFloat?)] = [
            (nil, nil),
            (0.0, 0.0), (0.0, 0.5), (0.0, 1.0),
            (0.5, 0.0), (0.5, 0.5), (0.5, 1.0),
            (1.0, 0.0), (1.0, 0.5), (1.0, 1.0),
        ]
        for (size, depth) in devices {
            let screen = CGRect(origin: .zero, size: size)
            let sides: [(CGFloat, CGFloat)] = depth > 0 ? [(depth, 0), (0, depth)] : [(0, 0)]
            for (hl, hr) in sides {
                for mouseKey in [false, true] {
                    for rightScrollBezel in [false, true] {
                        let baseDock = DockLayout(in: size, landscape: true, housingLeft: hl, housingRight: hr,
                                                  bottom: 21, mouseKey: mouseKey, rightScrollBezel: rightScrollBezel)
                        if rightScrollBezel {
                            if mouseKey {
                                precondition(abs(baseDock.leftBezel - baseDock.rightBezel) < 0.01, "\(size) asymmetric bezels")
                            } else {
                                let expectedLeftBezel = (hr > 0 && hl == 0) ? baseDock.rightBezel : hl
                                precondition(abs(baseDock.leftBezel - expectedLeftBezel) < 0.01, "\(size) directTouch leftBezel != expected \(expectedLeftBezel)")
                                precondition(baseDock.rightBezel >= min(max(max(hl, hr), 54), size.width * 0.14) - 0.01, "\(size) directTouch rightBezel too small")
                            }
                            precondition(baseDock.rightScroll != nil && baseDock.rightScroll!.minX >= baseDock.canvas.maxX - 0.01)
                        } else {
                            precondition(baseDock.rightScroll == nil)
                        }
                        if mouseKey {
                            let lkey = baseDock.leftKey!
                            let rkey = baseDock.rightKey!
                            precondition(lkey.minY == 0 && lkey.maxY <= size.height * 0.5 + 0.5, "\(size) leftKey not upper-left: \(lkey)")
                            precondition(lkey.maxX <= baseDock.canvas.minX + 0.01, "\(size) leftKey overlaps canvas")
                            precondition(rkey.minY >= size.height * 0.5 - 0.5 && abs(rkey.maxY - size.height) < 0.01, "\(size) rightKey not lower-left: \(rkey)")
                            precondition(rkey.maxX <= baseDock.canvas.minX + 0.01, "\(size) rightKey overlaps canvas")
                            precondition(!lkey.intersects(rkey), "\(size) leftKey overlaps rightKey: \(lkey) vs \(rkey)")
                        } else {
                            precondition(baseDock.leftKey == nil && baseDock.rightKey == nil)
                        }
                        for (fx, fy) in orbGrid {
                            for folded in [false, true] {
                                let d = DockLayout(in: size, landscape: true, housingLeft: hl, housingRight: hr,
                                                   bottom: 21, mouseKey: mouseKey, rightScrollBezel: rightScrollBezel,
                                                   orbXFraction: fx, orbYFraction: fy, folded: folded,
                                                   showAllDisplays: true)
                                precondition(d.canvas == baseDock.canvas, "\(size) canvas shifted for folded=\(folded) orb=\(String(describing: fx))")
                                precondition(screen.contains(d.canvas) && screen.contains(d.panel), "\(size)")
                                let parts = [d.bar, d.fold, d.leftKey, d.rightKey, d.rightScroll, d.allDisplays, d.rotateKey, d.keyboardKey, d.cutoutRect].compactMap { $0 }
                                for p in parts {
                                    precondition(screen.contains(p), "\(size) out of bounds: \(p)")
                                }
                                let nonCutout = [d.bar, d.fold, d.leftKey, d.rightKey, d.rightScroll].compactMap { $0 }
                                for a in nonCutout {
                                    precondition(!a.intersects(d.panel), "\(size) overlaps panel: \(a) vs \(d.panel)")
                                }
                                let rot = d.rotateKey!, kb = d.keyboardKey!, allBtn = d.allDisplays!
                                precondition(rot.width == 44 && rot.height == 44 && kb.width == 44 && kb.height == 44)
                                precondition(!rot.intersects(kb), "\(size) rotateKey overlaps keyboardKey: \(rot) vs \(kb)")
                                precondition(!rot.intersects(allBtn) && !kb.intersects(allBtn), "\(size) quick button overlaps allDisplays: rot=\(rot) kb=\(kb) all=\(allBtn)")
                                precondition(!rot.intersects(d.fold!) && !kb.intersects(d.fold!) && !allBtn.intersects(d.fold!), "\(size) corner button overlaps fold")
                                if let bar = d.bar {
                                    precondition(!rot.intersects(bar) && !kb.intersects(bar) && !allBtn.intersects(bar), "\(size) corner button overlaps bar")
                                }
                                if let cutout = d.cutoutRect {
                                    precondition(!rot.intersects(cutout) && !kb.intersects(cutout) && !allBtn.intersects(cutout), "\(size) corner button overlaps cutout")
                                }
                                if let scroll = d.rightScroll {
                                    if let key = d.leftKey { precondition(!key.intersects(scroll), "\(size) bezels overlap") }
                                    if let rkey = d.rightKey { precondition(!rkey.intersects(scroll), "\(size) bezels overlap") }
                                }
                                if let cutout = d.cutoutRect {
                                    for a in [d.bar, d.fold, Optional(d.panel)].compactMap({ $0 }) {
                                        precondition(!a.intersects(cutout), "\(size) hl=\(hl) hr=\(hr) overlaps cutout: \(a) vs \(cutout)")
                                    }
                                }
                                let expectedTabH = DockLayout.landscapeTabHeight(for: size.height)
                                if folded {
                                    precondition(d.bar == nil && d.fold != nil)
                                    precondition(d.fold!.width == 44 && d.fold!.height == expectedTabH)
                                } else {
                                    let bar = d.bar!, fold = d.fold!
                                    let foldedMatch = DockLayout(in: size, landscape: true, housingLeft: hl, housingRight: hr,
                                                                 bottom: 21, mouseKey: mouseKey, rightScrollBezel: rightScrollBezel,
                                                                 orbXFraction: fx, orbYFraction: fy, folded: true,
                                                                 showAllDisplays: true)
                                    precondition(fold == foldedMatch.fold, "\(size) fold moved on expand: \(fold) vs \(String(describing: foldedMatch.fold))")
                                    precondition(!bar.intersects(fold), "\(size) bar overlaps fold: \(bar) vs \(fold)")
                                    precondition(bar.height > bar.width && bar.width >= 44 && bar.height <= 165 && bar.height / 3 >= 38, "\(size) bar=\(bar)")
                                }
                                precondition(allBtn.width == 44 && allBtn.height == expectedTabH, "\(size) allDisplays size=\(allBtn.size)")
                                checks += 1
                            }
                        }
                    }
                }
            }
        }
        // Default right-edge column guarantees: mirror tall tabs (All Displays top-right & Control bottom-right),
        // crisp 10pt gap to Rotate, 0.0pt shared centerline across all 3 touch modes, Keyboard directly above control window,
        // and canvas right edge strictly clear of every right-column button (including expanded 48pt bar).
        let rightColumnDevices: [(CGSize, CGFloat, CGFloat)] = [
            (CGSize(width: 956, height: 440), 62, 0),
            (CGSize(width: 956, height: 440), 0, 62),
            (CGSize(width: 852, height: 393), 59, 0),
            (CGSize(width: 852, height: 393), 0, 59),
            (CGSize(width: 667, height: 375), 0, 0),
            (CGSize(width: 1194, height: 834), 0, 0),
        ]
        let allTouchModes: [(Bool, Bool)] = [(true, true), (true, false), (false, false)]
        for (devSize, hl, hr) in rightColumnDevices {
            let expectedTabH = DockLayout.landscapeTabHeight(for: devSize.height)
            for (mouseKey, rightScrollBezel) in allTouchModes {
                for folded in [true, false] {
                    let d = DockLayout(in: devSize, landscape: true, housingLeft: hl, housingRight: hr,
                                       bottom: 21, mouseKey: mouseKey, rightScrollBezel: rightScrollBezel,
                                       folded: folded, showAllDisplays: true, avoidTopTrailing: false)
                    let allBtn = d.allDisplays!, rot = d.rotateKey!, kb = d.keyboardKey!, fold = d.fold!
                    precondition(allBtn.width == 44 && allBtn.height == expectedTabH)
                    precondition(fold.width == 44 && fold.height == expectedTabH)
                    precondition(allBtn.minY <= DockLayout.topPad + 0.5,
                                 "\(devSize) hl=\(hl) hr=\(hr) allDisplays not top-right: \(allBtn)")
                    let rightControls = [allBtn, rot, kb, fold] + (d.bar.map { [$0] } ?? [])
                    if hr == 0 {
                        let minRightX = rightControls.map(\.minX).min()!
                        precondition(d.canvas.maxX <= minRightX + 0.01,
                                     "\(devSize) hl=\(hl) hr=\(hr) mk=\(mouseKey) scroll=\(rightScrollBezel) folded=\(folded) canvas overlaps right controls: canvas.maxX=\(d.canvas.maxX) minRightX=\(minRightX)")
                        for r in rightControls {
                            precondition(r.midX > devSize.width * 0.5, "\(devSize) hl=\(hl) hr=\(hr) folded=\(folded) control not on right: \(r)")
                            if let lk = d.leftKey, let rk = d.rightKey {
                                precondition(!r.intersects(lk) && !r.intersects(rk), "\(devSize) left bezel obstructed by \(r)")
                            }
                        }
                        precondition(abs(allBtn.midX - rot.midX) < 0.01 && abs(allBtn.midX - kb.midX) < 0.01 && abs(allBtn.midX - fold.midX) < 0.01,
                                     "\(devSize) mk=\(mouseKey) scroll=\(rightScrollBezel) centerline drift: all=\(allBtn.midX) rot=\(rot.midX) kb=\(kb.midX) fold=\(fold.midX)")
                        precondition(abs((rot.minY - allBtn.maxY) - 10) <= 0.5,
                                     "\(devSize) hl=\(hl) hr=\(hr) rotate gap expected ~10pt, got \(rot.minY - allBtn.maxY)")
                    } else {
                        // Landscape-Right across ALL touch modes (including DirectTouch): controls stay strictly off canvas!
                        for r in [fold, kb] + (d.bar.map { [$0] } ?? []) {
                            precondition(!r.intersects(d.canvas),
                                         "\(devSize) hr=\(hr) mk=\(mouseKey) folded=\(folded) orb stack overlaps canvas: \(r) vs \(d.canvas)")
                        }
                        for r in [allBtn, rot] {
                            precondition(!r.intersects(d.canvas),
                                         "\(devSize) hr=\(hr) mk=\(mouseKey) folded=\(folded) right bezel button overlaps canvas: \(r) vs \(d.canvas)")
                        }
                    }
                    let controlTopY: CGFloat
                    if let bar = d.bar, abs(bar.midX - fold.midX) <= 8 {
                        precondition(abs(bar.midX - fold.midX) < 0.01, "\(devSize) bar centerline drift: bar=\(bar.midX) fold=\(fold.midX)")
                        precondition(bar.maxY <= fold.minY + 0.1, "\(devSize) hl=\(hl) hr=\(hr) bar should expand above fold: \(bar) vs \(fold)")
                        controlTopY = min(fold.minY, bar.minY)
                    } else {
                        controlTopY = fold.minY
                    }
                    if hr == 0 {
                        precondition(kb.maxY <= controlTopY + 0.1 && controlTopY - kb.maxY <= 14.1,
                                     "\(devSize) hl=\(hl) hr=\(hr) folded=\(folded) keyboard not directly above control: kb=\(kb) top=\(controlTopY)")
                    }
                }
            }
        }

        // Tall-tab drag & anti-collision checks on Pro Max (956×440, tabH=68).
        let proMax = CGSize(width: 956, height: 440)
        let proMaxTabH = DockLayout.landscapeTabHeight(for: proMax.height)
        let pmDock = DockLayout(in: proMax, landscape: true, housingLeft: 62, housingRight: 0,
                                bottom: 21, mouseKey: true, rightScrollBezel: true,
                                folded: true, showAllDisplays: true)
        let fixedAvoid = [pmDock.allDisplays!, pmDock.rotateKey!]
        let snappedClear = DockLayout.snapOrbOrigin(
            projectedX: pmDock.allDisplays!.minX, projectedY: 40,
            in: proMax, bottom: 21, leftBezel: 62, rightBezel: 62,
            cutoutRect: pmDock.cutoutRect, orbHeight: proMaxTabH, avoidRects: fixedAvoid
        )
        let snappedRect = CGRect(x: snappedClear.x, y: snappedClear.y, width: 44, height: proMaxTabH)
        precondition(snappedRect.minY >= pmDock.rotateKey!.maxY + 6, "tall tab should bounce below rotateKey: \(snappedRect) vs \(pmDock.rotateKey!)")
        for r in fixedAvoid { precondition(!snappedRect.intersects(r), "tall tab collided with fixed control: \(snappedRect) vs \(r)") }

        let pmIslandSnap = DockLayout.snapOrbOrigin(
            projectedX: 9, projectedY: 190,
            in: proMax, bottom: 21, leftBezel: 62, rightBezel: 62,
            cutoutRect: pmDock.cutoutRect, orbHeight: proMaxTabH, avoidRects: fixedAvoid
        )
        let pmIslandRect = CGRect(x: pmIslandSnap.x, y: pmIslandSnap.y, width: 44, height: proMaxTabH)
        precondition(!pmIslandRect.intersects(pmDock.cutoutRect!), "tall tab overlapped cutout: \(pmIslandRect) vs \(pmDock.cutoutRect!)")

        let pmBottomSnap = DockLayout.snapOrbOrigin(
            projectedX: 480, projectedY: 430,
            in: proMax, bottom: 21, leftBezel: 62, rightBezel: 62,
            cutoutRect: pmDock.cutoutRect, orbHeight: proMaxTabH, avoidRects: fixedAvoid
        )
        precondition(abs(pmBottomSnap.y - DockLayout.orbBounds(in: proMax, bottom: 21, orbHeight: proMaxTabH).maxY) < 0.01,
                     "tall tab bottom clamp wrong: \(pmBottomSnap)")

        // Explicit placement guarantees: right non-cutout edge expands straight below in-place;
        // left Dynamic Island upper pocket keeps fold pinned and clears the island cleanly.
        let islandSize = CGSize(width: 852, height: 393)
        let rightTop = DockLayout(in: islandSize, landscape: true, housingLeft: 59, housingRight: 0,
                                  bottom: 21, mouseKey: true, rightScrollBezel: true,
                                  orbXFraction: 1.0, orbYFraction: 0.0, folded: false)
        precondition(abs(rightTop.bar!.midX - rightTop.fold!.midX) <= 4, "right top jumped inward: \(rightTop.bar!) vs \(rightTop.fold!)")
        precondition(rightTop.bar!.minY >= rightTop.fold!.maxY, "right top should expand straight below")

        let leftPocketFolded = DockLayout(in: islandSize, landscape: true, housingLeft: 59, housingRight: 0,
                                          bottom: 21, mouseKey: true, rightScrollBezel: true,
                                          orbXFraction: 0.0, orbYFraction: 0.0, folded: true)
        let leftPocketOpen = DockLayout(in: islandSize, landscape: true, housingLeft: 59, housingRight: 0,
                                        bottom: 21, mouseKey: true, rightScrollBezel: true,
                                        orbXFraction: 0.0, orbYFraction: 0.0, folded: false)
        precondition(leftPocketOpen.fold == leftPocketFolded.fold)
        precondition(!leftPocketOpen.bar!.intersects(leftPocketOpen.cutoutRect!))

        // Magnetic edge snapping checks on Dynamic Island iPhone (852×393, symmetric bezels 59pt, shared 48pt bar centerline).
        let snapLeftDock = max(DockLayout.edgePad + DockLayout.landscapeBarWidth * 0.5, 59.0 * 0.5) - DockLayout.orbSize * 0.5
        let snapRightDock = min(852.0 - DockLayout.edgePad - DockLayout.landscapeBarWidth * 0.5, 852.0 - 59.0 * 0.5) - DockLayout.orbSize * 0.5
        let sLeft = DockLayout.snapOrbOrigin(projectedX: 220, projectedY: 180, in: islandSize, bottom: 21,
                                             leftBezel: 59, rightBezel: 59, cutoutRect: leftPocketOpen.cutoutRect)
        precondition(abs(sLeft.x - snapLeftDock) < 0.01 && !CGRect(x: sLeft.x, y: sLeft.y, width: 44, height: 44).intersects(leftPocketOpen.cutoutRect!), "snap left: \(sLeft)")
        let sRight = DockLayout.snapOrbOrigin(projectedX: 640, projectedY: 180, in: islandSize, bottom: 21,
                                              leftBezel: 59, rightBezel: 59, cutoutRect: leftPocketOpen.cutoutRect)
        precondition(abs(sRight.x - snapRightDock) < 0.01, "snap right: \(sRight)")
        let sIsland = DockLayout.snapOrbOrigin(projectedX: 15, projectedY: 170, in: islandSize, bottom: 21,
                                               leftBezel: 59, rightBezel: 59, cutoutRect: leftPocketOpen.cutoutRect)
        precondition(abs(sIsland.x - snapLeftDock) < 0.01 && !CGRect(x: sIsland.x, y: sIsland.y, width: 44, height: 44).intersects(leftPocketOpen.cutoutRect!), "snap island pocket: \(sIsland)")
        let sTop = DockLayout.snapOrbOrigin(projectedX: 420, projectedY: 14, in: islandSize, bottom: 21,
                                            leftBezel: 59, rightBezel: 59, cutoutRect: leftPocketOpen.cutoutRect)
        precondition(abs(sTop.y - DockLayout.topPad) < 0.01, "snap top: \(sTop)")
        let sBottom = DockLayout.snapOrbOrigin(projectedX: 420, projectedY: 360, in: islandSize, bottom: 21,
                                               leftBezel: 59, rightBezel: 59, cutoutRect: leftPocketOpen.cutoutRect)
        precondition(abs(sBottom.y - DockLayout.orbBounds(in: islandSize, bottom: 21).maxY) < 0.01, "snap bottom: \(sBottom)")

        checkPictureTop()
        checkAllDisplaysAndBoardLayout()
        checkTutorialLayout()
        print("Verified \(checks) dock layouts")
    }

    static func checkAllDisplaysAndBoardLayout() {
        // 1. macOS Retina (1512×982 logical / 3024×1964 pixel) + external 27" (2560×1440 at 1512, -229)
        let macLogical = DisplayBoardLayout.resolve([
            DisplayRectInput(id: "mbp", left: 0, top: 0, width: 3024, height: 1964, boundsWidth: 1512, boundsHeight: 982),
            DisplayRectInput(id: "ext", left: 1512, top: -229, width: 2560, height: 1440, boundsWidth: 2560, boundsHeight: 1440),
        ])
        let mbp = macLogical.rects["mbp"]!, ext = macLogical.rects["ext"]!
        precondition(!mbp.intersects(ext), "mac logical displays must not overlap: \(mbp) vs \(ext)")
        precondition(mbp.width == 1512 && mbp.height == 982)
        precondition(ext.minX == 1512 && ext.minY == -229 && ext.width == 2560 && ext.height == 1440)
        precondition(abs((ext.width / mbp.width) - (2560.0 / 1512.0)) < 0.0001)
        precondition(macLogical.desktop == CGRect(x: 0, y: -229, width: 4072, height: 1440))

        // 2. Portrait monitor next to landscape monitor
        let mixed = DisplayBoardLayout.resolve([
            DisplayRectInput(id: "land", left: 0, top: 0, width: 2560, height: 1440, boundsWidth: 2560, boundsHeight: 1440),
            DisplayRectInput(id: "port", left: 2560, top: -240, width: 1080, height: 1920, boundsWidth: 1080, boundsHeight: 1920),
        ])
        let land = mixed.rects["land"]!, port = mixed.rects["port"]!
        precondition(!land.intersects(port) && port.height > port.width && land.width > land.height)
        precondition(port.minX == land.maxX && port.minY == -240)

        // 3. Legacy macOS host (boundsWidth == 0, mixed logical origin + 2x physical pixels)
        let legacyMac = DisplayBoardLayout.resolve([
            DisplayRectInput(id: "mbp", left: 0, top: 0, width: 3024, height: 1964, boundsWidth: 0, boundsHeight: 0),
            DisplayRectInput(id: "ext", left: 1512, top: 0, width: 2560, height: 1440, boundsWidth: 0, boundsHeight: 0),
        ])
        let lMbp = legacyMac.rects["mbp"]!, lExt = legacyMac.rects["ext"]!
        precondition(!lMbp.intersects(lExt), "legacy mac fallback should eliminate overlap: \(lMbp) vs \(lExt)")
        precondition(lMbp.width == 1512 && lMbp.height == 982 && lExt.width == 2560 && lExt.height == 1440)
        precondition(abs((lMbp.width / lMbp.height) - (3024.0 / 1964.0)) < 0.0001)

        // 4. Windows dual monitor (consistent pixel coords)
        let winDual = DisplayBoardLayout.resolve([
            DisplayRectInput(id: "w1", left: 0, top: 0, width: 2560, height: 1440, boundsWidth: 2560, boundsHeight: 1440),
            DisplayRectInput(id: "w2", left: 2560, top: 0, width: 1920, height: 1080, boundsWidth: 1920, boundsHeight: 1080),
        ])
        precondition(winDual.rects["w1"] == CGRect(x: 0, y: 0, width: 2560, height: 1440))
        precondition(winDual.rects["w2"] == CGRect(x: 2560, y: 0, width: 1920, height: 1080))

        // 5. Corner All Displays button collision-free across phones, foldables, and tablets
        let geometries: [(CGSize, CGFloat, CGFloat, CGFloat, CGFloat)] = [
            (CGSize(width: 393, height: 852), 0, 0, 59, 34),     // iPhone portrait
            (CGSize(width: 852, height: 393), 59, 0, 0, 21),     // iPhone Dynamic Island landscape
            (CGSize(width: 956, height: 440), 0, 62, 0, 21),     // iPhone Pro Max landscape (island right)
            (CGSize(width: 673, height: 841), 0, 0, 24, 20),     // Foldable inner portrait
            (CGSize(width: 841, height: 673), 24, 0, 0, 20),     // Foldable inner landscape
            (CGSize(width: 834, height: 1194), 0, 0, 24, 20),    // iPad portrait
            (CGSize(width: 1194, height: 834), 0, 0, 24, 20),    // iPad landscape
            (CGSize(width: 640, height: 360), 0, 0, 0, 0),       // Compact landscape phone
        ]
        var allBtnChecks = 0
        for (size, hl, hr, top, bottom) in geometries {
            let isLandscape = size.width > size.height
            let frame = CGRect(origin: .zero, size: size)
            for avoidTopTrailing in [false, true] {
                if !isLandscape {
                    let d = DockLayout(in: size, landscape: false, bottom: bottom, top: top,
                                       showAllDisplays: true, avoidTopTrailing: avoidTopTrailing)
                    let btn = d.allDisplays!
                    precondition(frame.contains(btn), "portrait \(size) btn out of bounds: \(btn)")
                    precondition(!btn.intersects(d.bar!), "portrait \(size) btn hits bar")
                    if avoidTopTrailing {
                        let base = DockLayout(in: size, landscape: false, bottom: bottom, top: top,
                                              showAllDisplays: true, avoidTopTrailing: false).allDisplays!
                        precondition(btn.maxX <= base.minX + 0.01, "portrait should shift left to clear mic pill")
                    }
                    allBtnChecks += 1
                    continue
                }
                for orbPos: (CGFloat?, CGFloat?) in [(nil, nil), (0.0, 0.0), (1.0, 0.0), (1.0, 1.0)] {
                    for folded in [true, false] {
                        for rightScrollBezel in [false, true] {
                            let d = DockLayout(in: size, landscape: true, housingLeft: hl, housingRight: hr,
                                               bottom: bottom, mouseKey: true, rightScrollBezel: rightScrollBezel,
                                               orbXFraction: orbPos.0, orbYFraction: orbPos.1,
                                               folded: folded, top: top, showAllDisplays: true,
                                               avoidTopTrailing: avoidTopTrailing)
                            let btn = d.allDisplays!
                            precondition(frame.contains(btn), "landscape \(size) btn out of bounds: \(btn)")
                            precondition(!btn.intersects(d.fold!), "landscape \(size) btn overlaps fold: \(btn) vs \(d.fold!)")
                            if let bar = d.bar {
                                precondition(!btn.intersects(bar), "landscape \(size) btn overlaps bar: \(btn) vs \(bar)")
                            }
                            if let cutout = d.cutoutRect {
                                precondition(!btn.intersects(cutout), "landscape \(size) btn overlaps cutout: \(btn) vs \(cutout)")
                            }
                            allBtnChecks += 1
                        }
                    }
                }
            }
        }
        print("Verified DisplayBoardLayout and \(allBtnChecks) All Displays button placements")

        // 6. Overview close hit target (unchanged visual X, enlarged tap area) & landscape same-position close hotspot.
        var closeChecks = 0
        for (size, hl, hr, top, bottom) in geometries {
            let isLandscape = size.width > size.height
            let frame = CGRect(origin: .zero, size: size)
            for avoidTopTrailing in [false, true] {
                if !isLandscape {
                    let d = DockLayout(in: size, landscape: false, bottom: bottom, top: top,
                                       showAllDisplays: true, avoidTopTrailing: avoidTopTrailing)
                    let close = DisplayOverviewCloseLayout(in: size, trailingEdge: 0, landscape: false,
                                                           allDisplays: d.allDisplays)
                    precondition(close.closeVisualRect == CGRect(x: size.width - 8 - 44, y: 0, width: 44, height: 44))
                    precondition(close.closeHitRect.contains(close.closeVisualRect))
                    precondition(close.closeHitRect.width >= 50 && close.closeHitRect.height >= 60)
                    precondition(!close.closeHitRect.intersects(close.fitVisualRect))
                    precondition(close.hotspotHitRect == nil, "portrait should not add landscape hotspot")
                    closeChecks += 1
                    continue
                }
                for orbPos: (CGFloat?, CGFloat?) in [(nil, nil), (0.0, 0.0), (1.0, 0.0), (1.0, 1.0)] {
                    for folded in [true, false] {
                        for rightScrollBezel in [false, true] {
                            let d = DockLayout(in: size, landscape: true, housingLeft: hl, housingRight: hr,
                                               bottom: bottom, mouseKey: true, rightScrollBezel: rightScrollBezel,
                                               orbXFraction: orbPos.0, orbYFraction: orbPos.1,
                                               folded: folded, top: top, showAllDisplays: true,
                                               avoidTopTrailing: avoidTopTrailing)
                            let btn = d.allDisplays!
                            let trailing = hl > 0 ? 0 : hr
                            let close = DisplayOverviewCloseLayout(in: size, trailingEdge: trailing, landscape: true,
                                                                   allDisplays: btn)
                            let expectedTrailing = max(8, trailing)
                            precondition(close.closeVisualRect == CGRect(x: size.width - expectedTrailing - 44, y: 0, width: 44, height: 44))
                            precondition(close.closeHitRect.contains(close.closeVisualRect))
                            precondition(close.closeHitRect.width >= 50 && close.closeHitRect.height >= 60)
                            precondition(frame.contains(close.closeHitRect))
                            precondition(!close.closeHitRect.intersects(close.fitVisualRect))
                            let center = CGPoint(x: btn.midX, y: btn.midY)
                            let coveredByClose = close.closeHitRect.contains(center)
                            let coveredByHotspot = close.hotspotHitRect?.contains(center) == true
                            precondition(coveredByClose || coveredByHotspot || close.fitVisualRect.contains(center),
                                         "landscape \(size) allDisplays center not covered: \(btn) close=\(close)")
                            if let spot = close.hotspotHitRect {
                                precondition(frame.contains(spot))
                                precondition(!spot.intersects(close.fitVisualRect),
                                             "landscape hotspot overlaps fit button: \(spot) vs \(close.fitVisualRect)")
                            }
                            closeChecks += 1
                        }
                    }
                }
            }
        }
        print("Verified \(closeChecks) DisplayOverviewCloseLayout checks")
    }

    static func checkPictureTop() {
        let area = CGSize(width: 440, height: 806), pixels = CGSize(width: 1100, height: 2015)
        func place(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat) -> PictureTop.Place? {
            PictureTop.Place(picture: CGRect(x: x, y: y, width: w, height: h), area: area, pixels: pixels)
        }
        let whole = place(0, 0, 440, 806)!
        precondition(whole.x == 0 && whole.width == 440 && whole.pixels == CGRect(x: 0, y: 0, width: 1100, height: 5))
        // Enlarged and moved: the row at the top of the view, not the first row of the picture.
        let enlarged = place(-220, -403, 880, 1612)!
        precondition(enlarged.x == 0 && enlarged.width == 440)
        precondition(enlarged.pixels.minX == 275 && enlarged.pixels.width == 550)
        precondition(abs(enlarged.pixels.minY - 503) <= 1 && enlarged.pixels.height == 3)
        // Narrower than the view: only above the picture.
        let narrow = place(100, 0, 240, 806)!
        precondition(narrow.x == 100 && narrow.width == 240 && narrow.pixels.width == 1100)
        // A picture that is a little too short: the strip reaches down to it.
        precondition(whole.gap == 0 && place(0, 0.5, 440, 805)!.gap == 0.5)
        // A bar above the picture stays a bar.
        precondition(place(0, 279, 440, 248) == nil && place(0, -806, 440, 806) == nil && place(440, 0, 440, 806) == nil)

        let parts = PictureTop.parts
        let row = (0 ..< parts * 2).flatMap { x -> [UInt8] in [UInt8(x), 200, 7, 255] }
        let means = PictureTop.means(row + row, width: parts * 2, height: 2)
        precondition(means.count == parts && means[0] == SIMD3(0, 200, 7) && means[parts - 1] == SIMD3(UInt8(parts * 2 - 2), 200, 7))
        precondition(PictureTop.means([1, 2, 3, 255], width: 1, height: 1) == Array(repeating: SIMD3(1, 2, 3), count: parts))
        precondition(PictureTop.means([], width: 4, height: 1).isEmpty)
    }

    static func checkTutorialLayout() {
        var checks = 0
        let portraitSizes: [(CGSize, CGFloat, CGFloat)] = [
            (CGSize(width: 375, height: 667), 20, 0),
            (CGSize(width: 393, height: 852), 59, 34),
            (CGSize(width: 440, height: 956), 62, 34),
            (CGSize(width: 834, height: 1194), 24, 20),
        ]
        for (size, top, bottom) in portraitSizes {
            let screen = CGRect(origin: .zero, size: size)
            for showAll in [false, true] {
                let d = DockLayout(in: size, landscape: false, housingLeft: 0, housingRight: 0,
                                   bottom: bottom, mouseKey: true, rightScrollBezel: false,
                                   folded: false, typing: false, top: top, showAllDisplays: showAll)
                for idx in 0..<5 {
                    let slot = d.barItemRect(index: idx, landscape: false)!
                    precondition(d.bar!.contains(slot), "portrait slot \(idx) outside bar")
                }
                let stripH = min(58, max(42, d.canvas.height * 0.13))
                let stripY = max(d.canvas.minY + 12, d.canvas.maxY - stripH - 4)
                let halfW = max(48, (d.canvas.width - 24 - 8) * 0.5)
                let scrollH = min(220, max(120, d.canvas.height * 0.36))
                let scrollRect = CGRect(x: max(12, d.canvas.maxX - 42), y: max(d.canvas.minY + 20, d.canvas.maxY - scrollH - 12), width: 34, height: scrollH)
                let allRect = d.allDisplays ?? CGRect(x: max(10, size.width - 54), y: max(top, 8) + 6, width: 44, height: 44)
                let stepTargets: [[(CGRect, CGFloat)]] = [
                    [(d.barItemRect(index: 3, landscape: false)!.insetBy(dx: -3, dy: -3), 0)],
                    [(CGRect(x: 12, y: stripY, width: halfW, height: stripH), -20),
                     (CGRect(x: 12 + halfW + 8, y: stripY, width: halfW, height: stripH), 20)],
                    [(scrollRect, 0)],
                    [(d.bar!.insetBy(dx: -4, dy: -4), 0), (allRect.insetBy(dx: -5, dy: -5), 12)],
                    [(d.barItemRect(index: 0, landscape: false)!.insetBy(dx: -3, dy: -3), 0)],
                    [(d.barItemRect(index: 2, landscape: false)!.insetBy(dx: -3, dy: -3), 0)],
                ]
                for (stepIdx, targets) in stepTargets.enumerated() {
                    let h: CGFloat = (stepIdx == 0 || stepIdx == 4 || stepIdx == 5) ? 316 : 264
                    let pref = CGSize(width: min(410, size.width - 30), height: min(h, max(206, size.height * 0.39)))
                    let card = TutorialCardLayout.place(
                        in: size, safeTop: top, safeBottom: bottom, safeLeading: 0, safeTrailing: 0,
                        landscape: false, avoid: targets.map(\.0), preferredSize: pref
                    )
                    precondition(screen.contains(card), "portrait \(size) step \(stepIdx) card out of bounds: \(card)")
                    for (t, offset) in targets {
                        precondition(!card.intersects(t), "portrait \(size) step \(stepIdx) overlap: \(card) vs \(t)")
                        let arrow = TutorialCardLayout.arrowAnchor(from: card, toward: t, slotOffset: offset)
                        precondition(!card.contains(arrow.from), "portrait \(size) step \(stepIdx) arrow.from inside card: \(arrow) vs \(card)")
                        precondition(!card.contains(arrow.midpoint), "portrait \(size) step \(stepIdx) arrow.midpoint inside card: \(arrow) vs \(card)")
                    }
                    checks += 1
                }
            }
        }

        let landscapeSizes: [(CGSize, CGFloat)] = [
            (CGSize(width: 852, height: 393), 59),
            (CGSize(width: 874, height: 402), 62),
            (CGSize(width: 956, height: 440), 62),
            (CGSize(width: 844, height: 390), 47),
            (CGSize(width: 667, height: 375), 0),
            (CGSize(width: 891, height: 411), 28),
            (CGSize(width: 640, height: 336), 48),
            (CGSize(width: 840, height: 700), 0),
            (CGSize(width: 1133, height: 744), 0),
            (CGSize(width: 1194, height: 834), 0),
            (CGSize(width: 1366, height: 1024), 0),
            (CGSize(width: 560, height: 380), 0),
        ]
        for (size, depth) in landscapeSizes {
            let screen = CGRect(origin: .zero, size: size)
            let sides: [(CGFloat, CGFloat)] = depth > 0 ? [(depth, 0), (0, depth)] : [(0, 0)]
            for (hl, hr) in sides {
                for folded in [false, true] {
                    let d = DockLayout(in: size, landscape: true, housingLeft: hl, housingRight: hr,
                                       bottom: 21, mouseKey: true, rightScrollBezel: true,
                                       folded: folded, typing: false, top: 0, showAllDisplays: true)
                    if !folded {
                        for idx in 0..<3 {
                            let slot = d.barItemRect(index: idx, landscape: true)!
                            precondition(d.bar!.contains(slot), "landscape slot \(idx) outside bar")
                        }
                        precondition(d.barItemRect(index: 3, landscape: true) == nil)
                    }
                    let allRect = d.allDisplays ?? CGRect(x: max(10, size.width - max(hr, 8) - 46), y: 8, width: 44, height: 44)
                    let anchor0 = d.barItemRect(index: 2, landscape: true)?.insetBy(dx: -3, dy: -3) ?? d.fold!.insetBy(dx: -5, dy: -5)
                    let anchor4 = d.barItemRect(index: 0, landscape: true)?.insetBy(dx: -3, dy: -3) ?? d.fold!.insetBy(dx: -5, dy: -5)
                    let anchor5 = d.barItemRect(index: 1, landscape: true)?.insetBy(dx: -3, dy: -3) ?? d.fold!.insetBy(dx: -5, dy: -5)
                    let stepTargets: [[(CGRect, CGFloat)]] = [
                        [(anchor0, 0)],
                        [(d.leftKey!, -18), (d.rightKey!, 18)],
                        [(d.rightScroll!, 0)],
                        [(d.fold!.insetBy(dx: -5, dy: -5), -12), (allRect.insetBy(dx: -5, dy: -5), 12)],
                        [(anchor4, 0)],
                        [(anchor5, 0)],
                    ]
                    for (stepIdx, targets) in stepTargets.enumerated() {
                        let h: CGFloat = (stepIdx == 0 || stepIdx == 4 || stepIdx == 5) ? 278 : 238
                        let pref = CGSize(width: min(392, max(252, size.width * 0.45)), height: min(h, max(195, size.height * 0.72)))
                        let card = TutorialCardLayout.place(
                            in: size, safeTop: 0, safeBottom: 21, safeLeading: hl, safeTrailing: hr,
                            landscape: true, avoid: targets.map(\.0), preferredSize: pref
                        )
                        precondition(screen.contains(card), "landscape \(size) hl=\(hl) hr=\(hr) folded=\(folded) step \(stepIdx) card out of bounds: \(card)")
                        for (t, offset) in targets {
                            precondition(!card.intersects(t), "landscape \(size) hl=\(hl) hr=\(hr) folded=\(folded) step \(stepIdx) overlap: \(card) vs \(t)")
                            let arrow = TutorialCardLayout.arrowAnchor(from: card, toward: t, slotOffset: offset)
                            precondition(!card.contains(arrow.from), "landscape \(size) step \(stepIdx) arrow.from inside card: \(arrow) vs \(card)")
                            precondition(!card.contains(arrow.midpoint), "landscape \(size) step \(stepIdx) arrow.midpoint inside card: \(arrow) vs \(card)")
                        }
                        checks += 1
                    }
                }
            }
        }
        print("Verified \(checks) TutorialCardLayout non-overlap checks")

        var panelChecks = 0
        for (size, top, bottom) in portraitSizes {
            let screen = CGRect(origin: .zero, size: size)
            let d = DockLayout(in: size, landscape: false, housingLeft: 0, housingRight: 0, bottom: bottom, mouseKey: true, folded: false, top: top, showAllDisplays: true)
            for (isDisplay, isInput) in [(false, true), (true, false), (false, false)] {
                let pRect = TutorialCardLayout.estimatedOpenPanelRect(dock: d, landscape: false, screenHeight: size.height, isDisplay: isDisplay, isInput: isInput)
                let maxH: CGFloat = isInput ? 210 : 210
                let pref = CGSize(width: min(296, size.width - 60), height: min(maxH, max(150, size.height * 0.30)))
                let card = TutorialCardLayout.place(in: size, safeTop: top, safeBottom: bottom, safeLeading: 0, safeTrailing: 0, landscape: false, avoid: [pRect], preferredSize: pref)
                precondition(screen.contains(card), "portrait \(size) openPanel card out of bounds: \(card)")
                precondition(!card.intersects(pRect), "portrait \(size) openPanel overlap: \(card) vs \(pRect)")
                let arrow = TutorialCardLayout.arrowAnchor(from: card, toward: pRect)
                precondition(!card.contains(arrow.from) && !card.contains(arrow.midpoint), "portrait \(size) openPanel arrow inside card")
                panelChecks += 1
            }
        }
        for (size, depth) in landscapeSizes {
            let screen = CGRect(origin: .zero, size: size)
            let sides: [(CGFloat, CGFloat)] = depth > 0 ? [(depth, 0), (0, depth)] : [(0, 0)]
            for (hl, hr) in sides {
                let d = DockLayout(in: size, landscape: true, housingLeft: hl, housingRight: hr, bottom: 21, mouseKey: true, rightScrollBezel: true, folded: false, top: 0, showAllDisplays: true)
                for (isDisplay, isInput) in [(false, true), (true, false), (false, false)] {
                    let pRect = TutorialCardLayout.estimatedOpenPanelRect(dock: d, landscape: true, screenHeight: size.height, isDisplay: isDisplay, isInput: isInput)
                    let maxH: CGFloat = 236
                    let pref = CGSize(width: min(278, max(226, size.width * 0.30)), height: min(maxH, max(160, size.height * 0.68)))
                    let card = TutorialCardLayout.place(in: size, safeTop: 0, safeBottom: 21, safeLeading: hl, safeTrailing: hr, landscape: true, avoid: [pRect], preferredSize: pref)
                    precondition(screen.contains(card), "landscape \(size) hl=\(hl) hr=\(hr) openPanel card out of bounds: \(card)")
                    let safeMinX = max(12, hl + 8)
                    let safeMaxX = max(safeMinX + 120, size.width - max(12, hr + 8))
                    let safeMinY: CGFloat = 12
                    let safeMaxY = max(safeMinY + 100, size.height - 29)
                    let hasCorridor = max(pRect.minX - safeMinX, safeMaxX - pRect.maxX) >= 136
                        || max(pRect.minY - safeMinY, safeMaxY - pRect.maxY) >= 84
                    if hasCorridor {
                        precondition(!card.intersects(pRect), "landscape \(size) hl=\(hl) hr=\(hr) openPanel overlap: \(card) vs \(pRect)")
                        let arrow = TutorialCardLayout.arrowAnchor(from: card, toward: pRect)
                        precondition(!card.contains(arrow.from) && !card.contains(arrow.midpoint), "landscape \(size) openPanel arrow inside card")
                    }
                    panelChecks += 1
                }
            }
        }
        print("Verified \(panelChecks) Tutorial open-panel non-overlap checks")

        var topChecks = 0
        for (size, top, bottom) in portraitSizes {
            let d = DockLayout(in: size, landscape: false, housingLeft: 0, housingRight: 0, bottom: bottom, mouseKey: true, folded: false, top: top, showAllDisplays: true)
            let emptyCard = TutorialCardLayout.place(in: size, safeTop: top, safeBottom: bottom, safeLeading: 0, safeTrailing: 0, landscape: false, avoid: [], preferredSize: CGSize(width: min(316, size.width - 48), height: 150), preferTop: true)
            precondition(emptyCard.minY == max(top + 10, 12), "portrait preferTop empty card should dock at top: \(emptyCard)")
            precondition(emptyCard.maxY <= size.height * 0.5, "portrait preferTop card should leave center desktop clear: \(emptyCard) vs \(size)")
            let barCard = TutorialCardLayout.place(in: size, safeTop: top, safeBottom: bottom, safeLeading: 0, safeTrailing: 0, landscape: false, avoid: [d.bar!], preferredSize: CGSize(width: min(316, size.width - 48), height: 150), preferTop: true)
            precondition(!barCard.intersects(d.bar!) && barCard.maxY <= size.height * 0.5, "portrait preferTop bar card blocked center: \(barCard)")
            topChecks += 1
        }
        for (size, depth) in landscapeSizes {
            let d = DockLayout(in: size, landscape: true, housingLeft: depth, housingRight: 0, bottom: 21, mouseKey: true, rightScrollBezel: true, folded: false, top: 0, showAllDisplays: true)
            let emptyCard = TutorialCardLayout.place(in: size, safeTop: 0, safeBottom: 21, safeLeading: depth, safeTrailing: 0, landscape: true, avoid: [], preferredSize: CGSize(width: min(284, max(226, size.width * 0.31)), height: 150), preferTop: true)
            precondition(emptyCard.minY == 12, "landscape preferTop empty card should dock at top: \(emptyCard)")
            let lkCard = TutorialCardLayout.place(in: size, safeTop: 0, safeBottom: 21, safeLeading: depth, safeTrailing: 0, landscape: true, avoid: [d.leftKey!], preferredSize: CGSize(width: min(284, max(226, size.width * 0.31)), height: 150), preferTop: true)
            precondition(!lkCard.intersects(d.leftKey!) && lkCard.minY <= 120, "landscape preferTop leftKey card drifted down: \(lkCard)")
            topChecks += 1
        }
        print("Verified \(topChecks) Tutorial preferTop checks")

        var padChecks = 0
        for (size, top, bottom) in portraitSizes {
            let d = DockLayout(in: size, landscape: false, housingLeft: 0, housingRight: 0, bottom: bottom, mouseKey: true, folded: false, top: top, showAllDisplays: true)
            let padLayout = TrackpadLayout(in: d.canvas.size, video: .zero, zoom: 1, enabled: true, landscape: false, typing: false)
            precondition(padLayout.visible, "portrait pad must be visible on \(size)")
            let py = d.canvas.maxY - padLayout.surface
            let pw = max(44, d.canvas.width - padLayout.margin * 2 - TrackpadLayout.strip)
            let pf = CGRect(x: d.canvas.minX + padLayout.margin, y: py + 8, width: pw, height: max(44, padLayout.surface - 8)).insetBy(dx: -2, dy: -2)
            let sf = CGRect(x: d.canvas.maxX - padLayout.margin - TrackpadLayout.strip, y: py + 8, width: TrackpadLayout.strip, height: max(44, padLayout.surface - 8)).insetBy(dx: -2, dy: -2)
            let pref = CGSize(width: min(334, size.width - 36), height: min(298, max(196, size.height * 0.42)))
            let card = TutorialCardLayout.place(in: size, safeTop: top, safeBottom: bottom, safeLeading: 0, safeTrailing: 0, landscape: false, avoid: [pf, sf], preferredSize: pref, preferTop: true)
            precondition(!card.intersects(pf) && !card.intersects(sf), "portrait modeTrackpadTry overlap on \(size): \(card) vs \(pf) / \(sf)")
            let arrow = TutorialCardLayout.arrowAnchor(from: card, toward: pf)
            precondition(!card.contains(arrow.from) && !card.contains(arrow.midpoint), "portrait modeTrackpadTry arrow inside card on \(size)")
            let rightStrip = CGRect(x: d.canvas.maxX - 48, y: d.canvas.minY + 6, width: 44, height: max(80, d.canvas.height - 12))
            let scrollPref = CGSize(width: min(268, size.width - 72), height: min(194, max(142, size.height * 0.28)))
            let scrollCard = TutorialCardLayout.place(in: size, safeTop: top, safeBottom: bottom, safeLeading: 0, safeTrailing: 0, landscape: false, avoid: [rightStrip], preferredSize: scrollPref, preferTop: true)
            precondition(d.canvas.contains(rightStrip) || rightStrip.maxY <= d.canvas.maxY + 0.5, "portrait rightScroll strip outside canvas on \(size)")
            precondition(!scrollCard.intersects(rightStrip), "portrait rightScroll card overlapped strip on \(size): \(scrollCard) vs \(rightStrip)")
            let scrollArrow = TutorialCardLayout.arrowAnchor(from: scrollCard, toward: rightStrip)
            precondition(!scrollCard.contains(scrollArrow.from) && !scrollCard.contains(scrollArrow.midpoint), "portrait rightScroll arrow inside card on \(size)")
            padChecks += 1
        }
        for (size, depth) in landscapeSizes {
            let d = DockLayout(in: size, landscape: true, housingLeft: depth, housingRight: 0, bottom: 21, mouseKey: true, rightScrollBezel: true, folded: false, top: 0, showAllDisplays: true)
            let padLayout = TrackpadLayout(in: d.canvas.size, video: .zero, zoom: 1, enabled: true, landscape: true, typing: false)
            precondition(padLayout.visible, "landscape pad must be visible on \(size)")
            let rx = d.canvas.maxX - padLayout.right + padLayout.margin
            let rw = max(44, padLayout.right - padLayout.margin * 2 - TrackpadLayout.strip)
            let pf = CGRect(x: rx, y: d.canvas.minY + 8, width: rw, height: max(44, d.canvas.height - 16)).insetBy(dx: -2, dy: -2)
            let sf = CGRect(x: d.canvas.maxX - padLayout.margin - TrackpadLayout.strip, y: d.canvas.minY + 8, width: TrackpadLayout.strip, height: max(44, d.canvas.height - 16)).insetBy(dx: -2, dy: -2)
            let pref = CGSize(width: min(326, max(254, size.width * 0.38)), height: min(272, max(180, size.height * 0.74)))
            let avoid = d.bar.map { [pf, sf, $0] } ?? [pf, sf]
            let card = TutorialCardLayout.place(in: size, safeTop: 0, safeBottom: 21, safeLeading: depth, safeTrailing: 0, landscape: true, avoid: avoid, preferredSize: pref, preferTop: true)
            precondition(!card.intersects(pf) && !card.intersects(sf), "landscape modeTrackpadTry overlap on \(size): \(card) vs \(pf) / \(sf)")
            let arrow = TutorialCardLayout.arrowAnchor(from: card, toward: pf)
            precondition(!card.contains(arrow.from) && !card.contains(arrow.midpoint), "landscape modeTrackpadTry arrow inside card on \(size)")
            padChecks += 1
        }
        print("Verified \(padChecks) Tutorial modeTrackpadTry checks")

        var tierChecks = 0
        for (size, top, bottom) in portraitSizes {
            let d = DockLayout(in: size, landscape: false, housingLeft: 0, housingRight: 0, bottom: bottom, mouseKey: true, folded: false, top: top, showAllDisplays: true)
            let cSmall = TutorialCardLayout.place(in: size, safeTop: top, safeBottom: bottom, safeLeading: 0, safeTrailing: 0, landscape: false, avoid: [d.bar!], preferredSize: CGSize(width: min(268, size.width - 72), height: min(194, max(142, size.height * 0.28))), preferTop: true)
            let cMed = TutorialCardLayout.place(in: size, safeTop: top, safeBottom: bottom, safeLeading: 0, safeTrailing: 0, landscape: false, avoid: [], preferredSize: CGSize(width: min(312, size.width - 48), height: min(266, max(172, size.height * 0.38))), preferTop: true)
            let cLarge = TutorialCardLayout.place(in: size, safeTop: top, safeBottom: bottom, safeLeading: 0, safeTrailing: 0, landscape: false, avoid: [], preferredSize: CGSize(width: min(334, size.width - 36), height: min(298, max(196, size.height * 0.42))), preferTop: true)
            precondition(cSmall.width < cMed.width && cMed.width < cLarge.width, "portrait S/M/L tiers should scale with content on \(size): \(cSmall.width), \(cMed.width), \(cLarge.width)")
            precondition(!cSmall.intersects(d.bar!), "portrait compact tier overlapped bar on \(size)")
            tierChecks += 1
        }
        for (size, depth) in landscapeSizes {
            let d = DockLayout(in: size, landscape: true, housingLeft: depth, housingRight: 0, bottom: 21, mouseKey: true, rightScrollBezel: true, folded: false, top: 0, showAllDisplays: true)
            let cSmall = TutorialCardLayout.place(in: size, safeTop: 0, safeBottom: 21, safeLeading: depth, safeTrailing: 0, landscape: true, avoid: [d.leftKey!], preferredSize: CGSize(width: min(244, max(206, size.width * 0.28)), height: min(186, max(136, size.height * 0.56))), preferTop: true)
            precondition(!cSmall.intersects(d.leftKey!), "landscape compact tier overlapped leftKey on \(size): \(cSmall) vs \(d.leftKey!)")
            tierChecks += 1
        }
        print("Verified \(tierChecks) Tutorial S/M/L adaptive tier checks")

        // Exhaustive all-device compatibility matrix (SE 3, mini L/R, 16 L/R, 16 Pro L/R, 16 PM L/R,
        // iPad mini/Air/Pro, Slide Over 320x834 & 834x320, Stage Manager 520x520 & 640x480)
        let matrix: [(String, CGSize, Bool, CGFloat, CGFloat, CGFloat)] = [
            ("SE3-P", CGSize(width: 375, height: 667), false, 0, 0, 0),
            ("SE3-L", CGSize(width: 667, height: 375), true, 0, 0, 0),
            ("13mini-L-L", CGSize(width: 812, height: 375), true, 50, 0, 21),
            ("13mini-L-R", CGSize(width: 812, height: 375), true, 0, 50, 21),
            ("16-L-L", CGSize(width: 852, height: 393), true, 59, 0, 21),
            ("16-L-R", CGSize(width: 852, height: 393), true, 0, 59, 21),
            ("16Pro-L-L", CGSize(width: 874, height: 402), true, 62, 0, 21),
            ("16Pro-L-R", CGSize(width: 874, height: 402), true, 0, 62, 21),
            ("16PM-L-L", CGSize(width: 956, height: 440), true, 62, 0, 21),
            ("16PM-L-R", CGSize(width: 956, height: 440), true, 0, 62, 21),
            ("SlideOver-P", CGSize(width: 320, height: 834), false, 0, 0, 20),
            ("SlideOver-L", CGSize(width: 834, height: 320), true, 0, 0, 0),
            ("Stage-520", CGSize(width: 520, height: 520), true, 0, 0, 0),
            ("Stage-640x480", CGSize(width: 640, height: 480), true, 0, 0, 0),
            ("iPadMini-L", CGSize(width: 1133, height: 744), true, 0, 0, 20),
            ("iPadPro13-L", CGSize(width: 1376, height: 1032), true, 0, 0, 20),
        ]
        var matrixChecks = 0
        for (name, sz, land, hl, hr, bot) in matrix {
            let screen = CGRect(origin: .zero, size: sz)
            for folded in [false, true] {
                for showAll in [false, true] {
                    let orbSpots: [(CGFloat?, CGFloat?)] = land ? [(nil, nil), (0.5, 0.0), (0.5, 1.0)] : [(nil, nil)]
                    for (fx, fy) in orbSpots {
                        let d = DockLayout(in: sz, landscape: land, housingLeft: hl, housingRight: hr,
                                           bottom: bot, mouseKey: land, rightScrollBezel: land,
                                           orbXFraction: fx, orbYFraction: fy, folded: folded, showAllDisplays: showAll)
                        precondition(screen.contains(d.panel), "\(name) panel OOB: \(d.panel)")
                        if land {
                            precondition(d.panel.width >= min(sz.width - 24, 280),
                                         "\(name) folded=\(folded) orb=(\(String(describing: fx)),\(String(describing: fy))) crushed panel: \(d.panel)")
                            if fx == nil && hr > 0 {
                                // Landscape-Right default trackpad mode keeps controls strictly off canvas!
                                for r in [d.fold, d.bar, d.keyboardKey, d.rotateKey, d.allDisplays].compactMap({ $0 }) {
                                    precondition(!r.intersects(d.canvas), "\(name) control overlaps canvas: \(r) vs \(d.canvas)")
                                }
                            }
                            if name == "SlideOver-L" && fx == nil && showAll && !folded {
                                // All 5 default controls stay inside right bezel on 320pt tall rotated Slide Over!
                                for r in [d.allDisplays, d.rotateKey, d.keyboardKey, d.bar, d.fold].compactMap({ $0 }) {
                                    precondition(!r.intersects(d.canvas), "\(name) evicted onto canvas: \(r) vs \(d.canvas)")
                                }
                            }
                        }
                        matrixChecks += 1
                    }
                }
            }
        }
        // Narrow Split View desktop size returns nil instead of >15% aspect distortion; normal phone returns valid size
        precondition(DesktopSize.matching(canvas: CGSize(width: 320, height: 1366), landscape: false, separate: false, limit: 1280) == nil,
                     "Slide Over 320x1366 should return nil to prevent aspect distortion")
        let normalPhone = DesktopSize.matching(canvas: CGSize(width: 393, height: 780), landscape: false, separate: false, limit: 1920)!
        precondition(normalPhone.width >= 640 && normalPhone.height <= 1920, "normal phone DesktopSize unexpected: \(normalPhone)")
        // Explicit iPhone 12 (844x390, hr=47) & 12 mini (812x375, hr=50) notch clearance in Landscape-Right
        for (label, sz, depth, notchBand) in [
            ("iPhone 12", CGSize(width: 844, height: 390), CGFloat(47), CGRect(x: 797, y: 90.5, width: 47, height: 209)),
            ("iPhone 12 mini", CGSize(width: 812, height: 375), CGFloat(50), CGRect(x: 762, y: 74.5, width: 50, height: 226)),
        ] {
            for mouseKey in [false, true] {
                for folded in [false, true] {
                    let d = DockLayout(in: sz, landscape: true, housingLeft: 0, housingRight: depth,
                                       cutoutBand: nil, bottom: 21, mouseKey: mouseKey, rightScrollBezel: true,
                                       folded: folded, showAllDisplays: true)
                    for r in [d.allDisplays, d.rotateKey, d.keyboardKey, d.bar, d.fold].compactMap({ $0 }) {
                        precondition(!r.intersects(notchBand), "\(label) mk=\(mouseKey) folded=\(folded) hit physical notch: \(r) vs \(notchBand)")
                        precondition(!r.intersects(d.canvas), "\(label) mk=\(mouseKey) folded=\(folded) overlapped canvas: \(r) vs \(d.canvas)")
                    }
                }
            }
        }
        print("Verified \(matrixChecks) all-device matrix checks + notch clearance + DesktopSize aspect guard")
    }
}
