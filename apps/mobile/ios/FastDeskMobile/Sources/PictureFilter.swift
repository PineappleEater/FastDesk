import CoreMedia
import CoreVideo
import Metal
import VideoToolbox

/// The looks of the computer app, made on this device. The computer's own picture stays as it is.
struct PictureFilter: Equatable {
    enum Look: Int, CaseIterable { case original, sharpen, warm, dark, vivid, mono }

    static let lookKey = "remote.filter"
    static let strengthKey = "remote.filterStrength"
    static let standardStrength = 0.65
    /// Posted after a change, because a still desktop sends no new picture.
    static let changed = Notification.Name("com.fastdesk.filter")

    var look: Look
    var strength: Float

    static var current: PictureFilter {
        let saved = UserDefaults.standard
        return PictureFilter(look: Look(rawValue: saved.integer(forKey: lookKey)) ?? .original,
                             strength: Float(saved.object(forKey: strengthKey) as? Double ?? standardStrength))
    }
}

/// Recolors one picture. The numbers are those of `crates/render-mac/objc/metal_window.m`.
final class FilterRenderer {
    private struct Settings {
        var look: Int32
        var strength: Float
    }

    private static let source = """
    #include <metal_stdlib>
    using namespace metal;
    struct Settings { int look; float strength; };
    constant float3 kLuma = float3(0.2126, 0.7152, 0.0722);

    static float3 rgb_to_hsl(float3 c) {
        float mx = max(c.r, max(c.g, c.b));
        float mn = min(c.r, min(c.g, c.b));
        float l = (mx + mn) * 0.5;
        float d = mx - mn;
        if (d < 1e-5) return float3(0.0, 0.0, l);
        float s = (l > 0.5) ? (d / max(1e-5, 2.0 - mx - mn)) : (d / max(1e-5, mx + mn));
        float h;
        if (mx == c.r) h = (c.g - c.b) / d + ((c.g < c.b) ? 6.0 : 0.0);
        else if (mx == c.g) h = (c.b - c.r) / d + 2.0;
        else h = (c.r - c.g) / d + 4.0;
        return float3(h / 6.0, s, l);
    }

    static float hue(float p, float q, float t) {
        if (t < 0.0) t += 1.0;
        if (t > 1.0) t -= 1.0;
        if (t < 1.0 / 6.0) return p + (q - p) * 6.0 * t;
        if (t < 0.5) return q;
        if (t < 2.0 / 3.0) return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        return p;
    }

    static float3 hsl_to_rgb(float3 c) {
        if (c.y < 1e-5) return float3(c.z);
        float q = (c.z < 0.5) ? (c.z * (1.0 + c.y)) : (c.z + c.y - c.z * c.y);
        float p = 2.0 * c.z - q;
        return float3(hue(p, q, c.x + 1.0 / 3.0), hue(p, q, c.x), hue(p, q, c.x - 1.0 / 3.0));
    }

    static float3 recolor(float3 rgb, int look, float s) {
        if (look == 2) {
            rgb *= mix(float3(1.0), float3(1.0, 0.895, 0.72), s);
            float glare = mix(1.0, 0.87, s);
            rgb = rgb * glare / (1.0 - (1.0 - glare) * 0.25 * (1.0 - rgb));
        } else if (look == 3) {
            float3 hsl = rgb_to_hsl(rgb);
            float l = mix(mix(0.145, 0.065, s), mix(0.86, 0.94, s),
                          pow(clamp(1.0 - hsl.z, 0.0, 1.0), mix(1.06, 0.94, s)));
            rgb = hsl_to_rgb(float3(hsl.x, hsl.y * mix(0.96, 0.88, s), l));
        } else if (look == 4) {
            float inv = 1.0 - dot(rgb, kLuma);
            rgb = saturate(rgb + inv * inv * (0.28 * s) * (0.35 + 0.65 * rgb));
            float mx = max(rgb.r, max(rgb.g, rgb.b));
            float mn = min(rgb.r, min(rgb.g, rgb.b));
            float sat = (mx > 1e-4) ? ((mx - mn) / mx) : 0.0;
            rgb = mix(float3(dot(rgb, kLuma)), rgb, 1.0 + (1.0 - sat) * (0.42 * s));
        } else if (look == 5) {
            float luma = dot(rgb, kLuma);
            float l = mix(luma, smoothstep(0.03, 0.97, luma), 0.35 * s);
            rgb = mix(rgb, float3(l), clamp(0.45 + 0.55 * s, 0.0, 1.0)) * mix(float3(1.0), float3(0.96, 0.935, 0.885), s);
        }
        return saturate(rgb);
    }

    kernel void picture_filter(texture2d<float, access::read> from [[texture(0)]],
                               texture2d<float, access::write> to [[texture(1)]],
                               constant Settings &set [[buffer(0)]],
                               uint2 at [[thread_position_in_grid]]) {
        float3 rgb = from.read(at).rgb;
        float s = clamp(set.strength, 0.0, 1.0);
        if (set.look == 1) {
            // Only the brightness, so that small letters get no colored fringes.
            uint2 last = uint2(from.get_width() - 1, from.get_height() - 1);
            float y = dot(rgb, kLuma);
            float t = dot(from.read(uint2(at.x, at.y - min(at.y, 1u))).rgb, kLuma);
            float b = dot(from.read(uint2(at.x, min(at.y + 1, last.y))).rgb, kLuma);
            float l = dot(from.read(uint2(at.x - min(at.x, 1u), at.y)).rgb, kLuma);
            float r = dot(from.read(uint2(min(at.x + 1, last.x), at.y)).rgb, kLuma);
            float mn = min(min(min(t, b), min(l, r)), y);
            float mx = max(max(max(t, b), max(l, r)), y);
            float w = sqrt(clamp(min(mn, 1.0 - mx) / max(mx, 1e-4), 0.0, 1.0)) * mix(-0.11, -0.20, s);
            rgb = saturate(rgb + saturate((y + (t + b + l + r) * w) / (1.0 + 4.0 * w)) - y);
        } else {
            rgb = recolor(rgb, set.look, s);
        }
        to.write(float4(rgb, 1.0), at);
    }
    """

    private let commands: MTLCommandQueue
    private let pipeline: MTLComputePipelineState
    private let textures: CVMetalTextureCache
    private var pool: CVPixelBufferPool?
    private var size = (0, 0)

    init?() {
        var cache: CVMetalTextureCache?
        guard let device = MTLCreateSystemDefaultDevice(), let commands = device.makeCommandQueue(),
              let library = try? device.makeLibrary(source: Self.source, options: nil),
              let kernel = library.makeFunction(name: "picture_filter"),
              let pipeline = try? device.makeComputePipelineState(function: kernel),
              CVMetalTextureCacheCreate(nil, nil, device, nil, &cache) == kCVReturnSuccess, let cache else { return nil }
        (self.commands, self.pipeline, textures) = (commands, pipeline, cache)
    }

    /// Nil when the system refuses the work, as it does for an app in the background.
    func apply(_ filter: PictureFilter, to picture: CVPixelBuffer) -> CVPixelBuffer? {
        guard let result = blank(like: picture), let from = texture(picture), let to = texture(result),
              let buffer = commands.makeCommandBuffer(), let encoder = buffer.makeComputeCommandEncoder() else { return nil }
        var settings = Settings(look: Int32(filter.look.rawValue), strength: filter.strength)
        encoder.setComputePipelineState(pipeline)
        encoder.setTexture(CVMetalTextureGetTexture(from), index: 0)
        encoder.setTexture(CVMetalTextureGetTexture(to), index: 1)
        encoder.setBytes(&settings, length: MemoryLayout<Settings>.stride, index: 0)
        let group = MTLSize(width: pipeline.threadExecutionWidth,
                            height: pipeline.maxTotalThreadsPerThreadgroup / pipeline.threadExecutionWidth, depth: 1)
        // Whole groups. Writes outside the picture have no effect.
        encoder.dispatchThreadgroups(MTLSize(width: (size.0 + group.width - 1) / group.width,
                                             height: (size.1 + group.height - 1) / group.height, depth: 1),
                                     threadsPerThreadgroup: group)
        encoder.endEncoding()
        buffer.commit()
        buffer.waitUntilCompleted()
        guard buffer.status == .completed else { return nil }
        CVBufferPropagateAttachments(picture, result)
        return result
    }

    private func blank(like picture: CVPixelBuffer) -> CVPixelBuffer? {
        let wanted = (CVPixelBufferGetWidth(picture), CVPixelBufferGetHeight(picture))
        if pool == nil || size != wanted {
            size = wanted
            CVPixelBufferPoolCreate(nil, nil, Self.pixels(width: wanted.0, height: wanted.1) as CFDictionary, &pool)
        }
        var result: CVPixelBuffer?
        guard let pool, CVPixelBufferPoolCreatePixelBuffer(nil, pool, &result) == kCVReturnSuccess else { return nil }
        return result
    }

    private func texture(_ picture: CVPixelBuffer) -> CVMetalTexture? {
        var texture: CVMetalTexture?
        CVMetalTextureCacheCreateTextureFromImage(nil, textures, picture, nil, .bgra8Unorm,
                                                  CVPixelBufferGetWidth(picture), CVPixelBufferGetHeight(picture), 0, &texture)
        return texture
    }

    static func pixels(width: Int? = nil, height: Int? = nil) -> [CFString: Any] {
        var wanted: [CFString: Any] = [
            kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_32BGRA,
            kCVPixelBufferMetalCompatibilityKey: true,
            kCVPixelBufferIOSurfacePropertiesKey: [CFString: Any](),
        ]
        wanted[kCVPixelBufferWidthKey] = width
        wanted[kCVPixelBufferHeightKey] = height
        return wanted
    }
}

/// Decodes the video itself while a filter is on. Without one the system decodes and shows it in
/// one step, which costs no time.
final class FilteredVideo {
    /// Takes finished pictures. `epoch` is the one the video was added with.
    typealias Show = (_ picture: CMSampleBuffer, _ epoch: UInt64) -> Void

    private let queue = DispatchQueue(label: "com.fastdesk.filter", qos: .userInteractive)
    private let show: Show
    /// The rest of the video depends on the one that failed.
    private let lost: (_ epoch: UInt64) -> Void
    private let lock = NSLock()
    private var waiting = 0

    // Only used on the queue.
    private lazy var renderer = FilterRenderer()
    private var session: VTDecompressionSession?
    private var format: CMVideoFormatDescription?
    private var last: (picture: CVPixelBuffer, epoch: UInt64)?
    private var skipped = 0

    init(show: @escaping Show, lost: @escaping (UInt64) -> Void) {
        (self.show, self.lost) = (show, lost)
    }

    deinit {
        if let session { VTDecompressionSessionInvalidate(session) }
    }

    func add(_ sample: CMSampleBuffer, epoch: UInt64) {
        count(1)
        queue.async { [weak self] in
            guard let self else { return }
            let picture = self.decode(sample)
            let behind = self.count(-1)
            guard let picture else { return self.lost(epoch) }
            self.last = (picture, epoch)
            // Every picture has to be decoded, but only the newest one is worth showing. A device
            // that never catches up still shows some.
            self.skipped = behind == 0 || self.skipped == 3 ? 0 : self.skipped + 1
            if self.skipped == 0 { self.render() }
        }
    }

    /// Shows the last picture again with the filter of now.
    func redraw() {
        queue.async { [weak self] in self?.render() }
    }

    func stop() {
        queue.async { [weak self] in
            guard let self else { return }
            if let session = self.session { VTDecompressionSessionInvalidate(session) }
            (self.session, self.format, self.last) = (nil, nil, nil)
        }
    }

    @discardableResult
    private func count(_ change: Int) -> Int {
        lock.lock()
        defer { lock.unlock() }
        waiting += change
        return waiting
    }

    private func render() {
        guard let last else { return }
        let filter = PictureFilter.current
        let result = filter.look == .original ? last.picture : renderer?.apply(filter, to: last.picture)
        guard let result, let sample = Self.sample(result) else { return }
        show(sample, last.epoch)
    }

    private func decode(_ sample: CMSampleBuffer) -> CVPixelBuffer? {
        guard let next = CMSampleBufferGetFormatDescription(sample) else { return nil }
        if format != next || session == nil {
            if let session, VTDecompressionSessionCanAcceptFormatDescription(session, formatDescription: next) {} else {
                if let session { VTDecompressionSessionInvalidate(session) }
                session = nil
                VTDecompressionSessionCreate(allocator: nil, formatDescription: next, decoderSpecification: nil,
                                             imageBufferAttributes: FilterRenderer.pixels() as CFDictionary,
                                             outputCallback: nil, decompressionSessionOut: &session)
                if let session { VTSessionSetProperty(session, key: kVTDecompressionPropertyKey_RealTime, value: kCFBooleanTrue) }
            }
            format = next
        }
        guard let session else { return nil }
        var picture: CVPixelBuffer?
        let status = VTDecompressionSessionDecodeFrame(session, sampleBuffer: sample, flags: [], infoFlagsOut: nil) { status, _, image, _, _ in
            if status == noErr { picture = image }
        }
        if status != noErr {
            // Also after the app was in the background.
            VTDecompressionSessionInvalidate(session)
            self.session = nil
        }
        return picture
    }

    private static func sample(_ picture: CVPixelBuffer) -> CMSampleBuffer? {
        var format: CMVideoFormatDescription?
        CMVideoFormatDescriptionCreateForImageBuffer(allocator: nil, imageBuffer: picture, formatDescriptionOut: &format)
        guard let format else { return nil }
        var timing = CMSampleTimingInfo(duration: .invalid, presentationTimeStamp: CMClockGetTime(CMClockGetHostTimeClock()),
                                        decodeTimeStamp: .invalid)
        var sample: CMSampleBuffer?
        CMSampleBufferCreateReadyWithImageBuffer(allocator: nil, imageBuffer: picture, formatDescription: format,
                                                 sampleTiming: &timing, sampleBufferOut: &sample)
        sample?.showAtOnce()
        return sample
    }
}

extension CMSampleBuffer {
    func showAtOnce() {
        guard let attachments = CMSampleBufferGetSampleAttachmentsArray(self, createIfNecessary: true) else { return }
        let first = unsafeBitCast(CFArrayGetValueAtIndex(attachments, 0), to: CFMutableDictionary.self)
        CFDictionarySetValue(first, Unmanaged.passUnretained(kCMSampleAttachmentKey_DisplayImmediately).toOpaque(),
                             Unmanaged.passUnretained(kCFBooleanTrue).toOpaque())
    }
}
