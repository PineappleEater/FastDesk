import CoreImage
import CoreText
import Vision

/// Analyze one decoded video frame on demand. The renderer continues to present
/// new frames while Vision reads this retained buffer.
enum VoiceVision {
    // Retain the immutable, fully decoded frame for the duration of this read.
    private struct Frame: @unchecked Sendable { let buffer: CVPixelBuffer }
    private static let queue = DispatchQueue(label: "com.fastdesk.voice.vision", qos: .userInitiated)
    private static let context = CIContext(options: [.cacheIntermediates: false])

    // Vision can compile a language model on its first request. Prime it
    // with synthetic text rather than keeping a stale remote frame queued.
    private static let priming = Task.detached(priority: .userInitiated) {
        guard let image = CGContext(data: nil, width: 640, height: 240, bitsPerComponent: 8, bytesPerRow: 0,
                                    space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
        else { return }
        image.setFillColor(gray: 1, alpha: 1)
        image.fill(CGRect(x: 0, y: 0, width: 640, height: 240))
        image.setFillColor(gray: 0, alpha: 1)
        let sample = NSAttributedString(string: "FastDesk  设置", attributes: [
            NSAttributedString.Key(kCTFontAttributeName as String): CTFontCreateWithName("Helvetica" as CFString, 24, nil)
        ])
        image.textPosition = CGPoint(x: 32, y: 100)
        CTLineDraw(CTLineCreateWithAttributedString(sample), image)
        if let cgImage = image.makeImage() { _ = recognize(cgImage, target: VoiceTarget(name: "设置", clicks: 0)) }
    }

    static func prepare() { _ = priming }
    static func ready() async { await priming.value }

    static func read(_ buffer: CVPixelBuffer, target: VoiceTarget) async -> [VoiceTarget.Hit] {
        let frame = Frame(buffer: buffer)
        return await withCheckedContinuation { continuation in
            queue.async {
                let hits = autoreleasepool { () -> [VoiceTarget.Hit] in
                    let surface = CIImage(cvPixelBuffer: frame.buffer)
                    guard let image = context.createCGImage(surface, from: surface.extent) else { return [] }
                    return recognize(image, target: target)
                }
                continuation.resume(returning: hits)
            }
        }
    }

    static func recognize(_ image: CGImage, target: VoiceTarget) -> [VoiceTarget.Hit] {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.recognitionLanguages = ["zh-Hans", "en-US"]
        request.usesLanguageCorrection = false
        request.minimumTextHeight = 0.003
        do { try VNImageRequestHandler(cgImage: image).perform([request]) } catch { return [] }
        let allowed = target.names
        var hits = [VoiceTarget.Hit]()
        for observation in request.results ?? [] {
            guard let best = observation.topCandidates(1).first, best.confidence >= 0.3 else { continue }
            let text = best.string
            func append(_ label: String, _ rect: CGRect) {
                hits.append(.init(label: label, x: rect.midX, y: 1 - rect.midY))
            }
            if allowed.contains(VoiceCommand.compact(text)) {
                append(text, observation.boundingBox)
            } else {
                // Some menu bars are returned as one line. Use the word box
                // only if the entire whitespace-delimited item matches.
                for word in text.split(whereSeparator: \.isWhitespace) where allowed.contains(VoiceCommand.compact(String(word))) {
                    guard let box = try? best.boundingBox(for: word.startIndex..<word.endIndex) else { continue }
                    append(String(word), box.boundingBox)
                }
            }
        }
        return target.matches(hits)
    }
}
