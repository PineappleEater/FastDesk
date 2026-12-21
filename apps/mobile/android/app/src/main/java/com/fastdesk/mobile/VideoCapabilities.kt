package com.fastdesk.mobile

import android.media.MediaCodecList
import android.media.MediaFormat

internal data class VideoProfile(val width: Int, val height: Int, val fps: Int, val codec: String)
internal data class VideoPlan(val startInCompatibility: Boolean, val compatibleFps: Int)

// Some vendors omit size/rate data or throw while enumerating codecs. In that
// case try the requested mode and let actual presentation decide.
internal fun chooseVideoPlan(requested: VideoProfile, supports: (VideoProfile) -> Boolean?): VideoPlan {
    val safe = VideoProfile(1280, 720, minOf(60, requested.fps), "h264")
    val fps = if (safe.fps > 30 && supports(safe) == false) 30 else safe.fps
    return VideoPlan(supports(requested) == false, fps)
}

internal fun deviceVideoPlan(options: StreamSessionOptions): VideoPlan {
    val requested = VideoProfile(options.width, options.height, options.fps, options.videoCodec())
    val codecs = runCatching { MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos }.getOrNull()
    return chooseVideoPlan(requested) { profile ->
        val mime = if (profile.codec == "hevc") MediaFormat.MIMETYPE_VIDEO_HEVC else MediaFormat.MIMETYPE_VIDEO_AVC
        runCatching {
            codecs?.takeIf { it.isNotEmpty() }?.any { info ->
                !info.isEncoder && info.supportedTypes.any { it.equals(mime, ignoreCase = true) } &&
                    info.getCapabilitiesForType(mime).videoCapabilities?.areSizeAndRateSupported(
                        profile.width, profile.height, profile.fps.toDouble()
                    ) != false
            }
        }.getOrNull()
    }
}
