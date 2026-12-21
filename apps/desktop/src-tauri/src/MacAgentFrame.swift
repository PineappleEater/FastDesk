import CoreImage
import CoreVideo
import ImageIO

// The main thread retains exactly one decoded remote pixel buffer. Downsample
// on a worker and return borrowed bytes only for the duration of the callback.
typealias AgentImageSink = @convention(c) (
    UnsafeMutableRawPointer, UnsafePointer<UInt8>, Int, UInt16, UInt16
) -> Void

private let agentContext = CIContext(options: [.cacheIntermediates: false])

@_cdecl("fastdesk_encode_agent_frame")
func encodeAgentFrame(_ raw: UnsafeMutableRawPointer, _ context: UnsafeMutableRawPointer,
                      _ sink: AgentImageSink) {
    let buffer = Unmanaged<CVPixelBuffer>.fromOpaque(raw).takeRetainedValue()
    autoreleasepool {
        let frame = CIImage(cvPixelBuffer: buffer)
        let size = frame.extent.size
        guard size.width >= 1, size.height >= 1 else { return }
        let scale = min(1, 1600 / max(size.width, size.height))
        let width = max(1, (size.width * scale).rounded())
        let height = max(1, (size.height * scale).rounded())
        let image = frame.transformed(by: .init(scaleX: width / size.width, y: height / size.height))
            .cropped(to: CGRect(x: 0, y: 0, width: width, height: height))
        let quality = CIImageRepresentationOption(rawValue: kCGImageDestinationLossyCompressionQuality as String)
        guard let jpeg = agentContext.jpegRepresentation(of: image, colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!,
                                                        options: [quality: 0.82]), jpeg.count < 4_000_000 else { return }
        jpeg.withUnsafeBytes { data in
            if let bytes = data.bindMemory(to: UInt8.self).baseAddress {
                sink(context, bytes, data.count, UInt16(width), UInt16(height))
            }
        }
    }
}
