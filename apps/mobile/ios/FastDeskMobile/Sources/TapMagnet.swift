import AVFoundation
import CoreImage

/// Reads the shown picture around a tap, so that a tap right beside a small button can reach it.
enum TapMagnet {
    static let key = "remote.tapMagnet"
    static var enabled: Bool { UserDefaults.standard.object(forKey: key) as? Bool ?? true }

    struct Patch {
        let luma: [UInt8]
        let width: Int
        let height: Int
        /// The top left pixel of the patch within the picture.
        let left: Int
        let top: Int
    }

    private static let context = CIContext(options: [.workingColorSpace: NSNull(), .cacheIntermediates: false])

    /// The Swift name differs between SDKs, the selector does not. Nil before iOS 17.4.
    static func shownPicture(_ layer: AVSampleBufferDisplayLayer) -> CVPixelBuffer? {
        guard #available(iOS 17.4, macOS 14.4, *) else { return nil }
        let renderer = layer.sampleBufferRenderer as NSObject
        let copy = Selector(("copyDisplayedPixelBuffer"))
        guard renderer.responds(to: copy), let object = renderer.perform(copy)?.takeRetainedValue(),
              CFGetTypeID(object) == CVPixelBufferGetTypeID() else { return nil }
        return unsafeBitCast(object, to: CVPixelBuffer.self)
    }

    static func patch(of picture: CVPixelBuffer, x: Int, y: Int, radius: Int) -> Patch? {
        let (w, h) = (CVPixelBufferGetWidth(picture), CVPixelBufferGetHeight(picture))
        let (left, top) = (max(0, x - radius), max(0, y - radius))
        let (width, height) = (min(w, x + radius + 1) - left, min(h, y + radius + 1) - top)
        guard width > 0, height > 0 else { return nil }
        var pixels = [UInt8](repeating: 0, count: width * height * 4)
        // Core Image counts rows from the bottom.
        context.render(CIImage(cvPixelBuffer: picture), toBitmap: &pixels, rowBytes: width * 4,
                       bounds: CGRect(x: left, y: h - top - height, width: width, height: height),
                       format: .RGBA8, colorSpace: nil)
        var luma = [UInt8](repeating: 0, count: width * height)
        for i in luma.indices {
            let red = Int(pixels[i * 4]) * 77
            let green = Int(pixels[i * 4 + 1]) * 150
            let blue = Int(pixels[i * 4 + 2]) * 29
            luma[i] = UInt8((red + green + blue) >> 8)
        }
        return Patch(luma: luma, width: width, height: height, left: left, top: top)
    }
}
