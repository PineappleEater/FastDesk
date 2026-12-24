import CoreImage
import SwiftUI

extension PictureTop {
    // Managed colors, unlike TapMagnet: these stand right beside the picture.
    private static let context = CIContext(options: [.cacheIntermediates: false])
    private static let space = CGColorSpace(name: CGColorSpace.displayP3)
    private static let queue = DispatchQueue(label: "com.fastdesk.picture-top", qos: .utility)

    static func read(_ picture: CVPixelBuffer, at place: Place) async -> PictureTop? {
        let (w, h) = (Int(place.pixels.width), Int(place.pixels.height))
        // Core Image counts rows from the bottom.
        let bounds = CGRect(x: place.pixels.minX, y: CGFloat(CVPixelBufferGetHeight(picture)) - place.pixels.maxY,
                            width: place.pixels.width, height: place.pixels.height)
        let image = CIImage(cvPixelBuffer: picture)
        return await withCheckedContinuation { done in
            queue.async {
                var rgba = [UInt8](repeating: 0, count: w * h * 4)
                context.render(image, toBitmap: &rgba, rowBytes: w * 4,
                               bounds: bounds, format: .RGBA8, colorSpace: space)
                done.resume(returning: PictureTop(x: place.x, width: place.width, gap: place.gap,
                                                      colors: means(rgba, width: w, height: h)))
            }
        }
    }
}

/// Fills the part of the screen above the picture with the colors of the picture's top edge.
struct PictureTopStrip: View {
    let height: CGFloat
    let edge: () async -> PictureTop?
    @State private var top: PictureTop?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack(alignment: .topLeading) {
            if let top {
                // Every color stands in the middle of the part it came from.
                LinearGradient(stops: top.colors.enumerated().map { index, color in
                    Gradient.Stop(color: Color(.displayP3, red: Double(color.x) / 255, green: Double(color.y) / 255, blue: Double(color.z) / 255),
                                  location: (Double(index) + 0.5) / Double(top.colors.count))
                }, startPoint: .leading, endPoint: .trailing)
                .frame(width: top.width, height: height + top.gap)
                .offset(x: top.x)
                .transition(.opacity)
            }
        }
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .frame(height: height, alignment: .top)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
        .task {
            while !Task.isCancelled {
                // The system refuses drawing work of an app that is not on screen.
                if UIApplication.shared.applicationState != .background {
                    let next = await edge()
                    if next != top { withAnimation(reduceMotion ? nil : .linear(duration: 0.2)) { top = next } }
                }
                try? await Task.sleep(nanoseconds: 200_000_000)
            }
        }
    }
}
