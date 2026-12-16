#include "decoder.h"

#include <drm_fourcc.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>

#include <libavcodec/avcodec.h>
#include <libavutil/hwcontext.h>
#include <libavutil/hwcontext_drm.h>
#include <libavutil/hwcontext_vaapi.h>
#include <libavutil/mem.h>
#include <libavutil/pixdesc.h>
#include <va/va_drmcommon.h>

#if !defined(FD_DISABLE_NVDEC) && defined(AV_HWACCEL_FLAG_UNSAFE_OUTPUT) && defined(__has_include)
#if __has_include(<ffnvcodec/dynlink_loader.h>)
#define FD_HAVE_NVDEC 1
#define FFNV_LOG_FUNC(logctx, ...) av_log(logctx, AV_LOG_DEBUG, __VA_ARGS__)
#define FFNV_DEBUG_LOG_FUNC(logctx, ...) av_log(logctx, AV_LOG_TRACE, __VA_ARGS__)
#include <ffnvcodec/dynlink_loader.h>
#include <libavutil/hwcontext_cuda.h>
#endif
#endif

#ifndef DRM_FORMAT_XVYU2101010
#define DRM_FORMAT_XVYU2101010 fourcc_code('X', 'V', '3', '0')
#endif

/* P410 may be exposed as a driver-private format. Preserve its code for EGL. */
#define FD_DRM_FORMAT_P410 fourcc_code('P', '4', '1', '0')

enum { EXPORT_PROBE_SIZE = 128 };

typedef struct ImportProbe {
    int (*accept)(void *, const FdDrmFrame *);
    void *opaque;
} ImportProbe;

typedef struct FrameOwner {
    AVFrame *decoded;
    AVFrame *mapped;
    int fds[FD_DRM_MAX_PLANES];
    int num_fds;
} FrameOwner;

static void close_fds(const int *fds, int count)
{
    for (int i = 0; i < count; ++i)
        if (fds[i] >= 0)
            close(fds[i]);
}

void fd_frame_release(FdDrmFrame *frame)
{
    if (!frame)
        return;

    FrameOwner *owner = frame->owner;
    if (owner) {
        close_fds(owner->fds, owner->num_fds);
        av_frame_free(&owner->mapped);
        av_frame_free(&owner->decoded);
        av_free(owner);
    }
    memset(frame, 0, sizeof(*frame));
}

static int format_plane_count(uint32_t fourcc)
{
    switch (fourcc) {
    case DRM_FORMAT_NV12:
    case DRM_FORMAT_P010:
    case FD_DRM_FORMAT_P410:
        return 2;
    case DRM_FORMAT_Y410:
    case DRM_FORMAT_XVYU2101010:
        return 1;
    default:
        return 0;
    }
}

static const uint32_t nv12_layers[] = { DRM_FORMAT_R8, DRM_FORMAT_GR88 };
static const uint32_t high_depth_layers[] = { DRM_FORMAT_R16, DRM_FORMAT_GR1616 };

static uint32_t combined_format(const AVDRMFrameDescriptor *desc, uint32_t surface_fourcc)
{
    if (desc->nb_layers == 1)
        return desc->layers[0].format;

    if (desc->nb_layers != 2 || desc->layers[0].nb_planes != 1 ||
        desc->layers[1].nb_planes != 1)
        return 0;

    const uint32_t *layer_formats;
    switch (surface_fourcc) {
    case DRM_FORMAT_NV12:
        layer_formats = nv12_layers;
        break;
    case DRM_FORMAT_P010:
    case FD_DRM_FORMAT_P410:
        layer_formats = high_depth_layers;
        break;
    default:
        return 0;
    }

    if (desc->layers[0].format != layer_formats[0] ||
        desc->layers[1].format != layer_formats[1])
        return 0;

    return surface_fourcc;
}

static int normalize_drm(const AVDRMFrameDescriptor *desc, uint32_t surface_fourcc,
                         FdDrmFrame *frame)
{
    if (!desc || desc->nb_objects < 1 || desc->nb_objects > FD_DRM_MAX_PLANES ||
        desc->nb_layers < 1 || desc->nb_layers > FD_DRM_MAX_PLANES)
        return AVERROR_INVALIDDATA;

    const uint32_t fourcc = combined_format(desc, surface_fourcc);
    const int format_planes = format_plane_count(fourcc);
    if (!format_planes)
        return AVERROR(ENOSYS);

    /* Publish only after validating every object reference and EGL attribute. */
    FdDrmFrame result = *frame;
    result.fourcc = fourcc;
    result.planes = 0;
    int explicit_modifier = 0;
    for (int i = 0; i < desc->nb_layers; ++i) {
        const AVDRMLayerDescriptor *layer = &desc->layers[i];
        if (layer->nb_planes < 1 || layer->nb_planes > FD_DRM_MAX_PLANES - result.planes)
            return AVERROR_INVALIDDATA;

        for (int j = 0; j < layer->nb_planes; ++j) {
            const AVDRMPlaneDescriptor *plane = &layer->planes[j];
            if (plane->object_index < 0 || plane->object_index >= desc->nb_objects ||
                plane->offset < 0 || plane->offset > INT_MAX ||
                plane->pitch <= 0 || plane->pitch > INT_MAX)
                return AVERROR_INVALIDDATA;

            const AVDRMObjectDescriptor *object = &desc->objects[plane->object_index];
            if (object->fd < 0 || (size_t)plane->offset >= object->size)
                return AVERROR_INVALIDDATA;

            const int k = result.planes++;
            result.fd[k] = object->fd;
            result.offset[k] = (uint32_t)plane->offset;
            result.pitch[k] = (uint32_t)plane->pitch;
            result.modifier[k] = object->format_modifier;
            explicit_modifier |= object->format_modifier != DRM_FORMAT_MOD_LINEAR &&
                                 object->format_modifier != DRM_FORMAT_MOD_INVALID;
        }
    }

    /* Tiled/compressed exports can carry additional modifier-defined planes. */
    if (result.planes < format_planes || (result.planes > format_planes && !explicit_modifier))
        return AVERROR_INVALIDDATA;

    *frame = result;
    return 0;
}

static int export_va_surface(VADisplay display, VASurfaceID surface, FdDrmFrame *frame,
                             FrameOwner *owner)
{
    const unsigned int layouts[] = {
        VA_EXPORT_SURFACE_COMPOSED_LAYERS,
        VA_EXPORT_SURFACE_SEPARATE_LAYERS,
    };

    int ret = AVERROR(ENOSYS);
    for (size_t n = 0; n < sizeof(layouts) / sizeof(layouts[0]); ++n) {
        VADRMPRIMESurfaceDescriptor exported = { 0 };
        if (vaExportSurfaceHandle(display, surface, VA_SURFACE_ATTRIB_MEM_TYPE_DRM_PRIME_2,
                                  VA_EXPORT_SURFACE_READ_ONLY | layouts[n],
                                  &exported) != VA_STATUS_SUCCESS)
            continue;

        AVDRMFrameDescriptor drm = { 0 };
        for (unsigned int i = 0; i < exported.num_objects && i < FD_DRM_MAX_PLANES; ++i) {
            const int fd = exported.objects[i].fd;
            /* A PRIME object may back several planes. Close each fd just once. */
            int first_reference = 1;
            for (int j = 0; j < owner->num_fds; ++j)
                if (owner->fds[j] == fd)
                    first_reference = 0;
            if (first_reference)
                owner->fds[owner->num_fds++] = fd;
            drm.objects[i].fd = fd;
            drm.objects[i].size = exported.objects[i].size;
            drm.objects[i].format_modifier = exported.objects[i].drm_format_modifier;
        }

        ret = AVERROR_INVALIDDATA;
        if (exported.num_objects <= FD_DRM_MAX_PLANES && exported.num_layers <= FD_DRM_MAX_PLANES &&
            exported.width >= (unsigned int)frame->width &&
            exported.height >= (unsigned int)frame->height) {
            drm.nb_objects = (int)exported.num_objects;
            drm.nb_layers = (int)exported.num_layers;
            for (int i = 0; i < drm.nb_layers; ++i) {
                AVDRMLayerDescriptor *layer = &drm.layers[i];
                layer->format = exported.layers[i].drm_format;
                if (exported.layers[i].num_planes > FD_DRM_MAX_PLANES)
                    break;
                layer->nb_planes = (int)exported.layers[i].num_planes;
                for (int j = 0; j < layer->nb_planes; ++j) {
                    AVDRMPlaneDescriptor *plane = &layer->planes[j];
                    unsigned int index = exported.layers[i].object_index[j];
                    plane->object_index = index < FD_DRM_MAX_PLANES ? (int)index : -1;
                    plane->offset = exported.layers[i].offset[j] <= INT_MAX ?
                                    (ptrdiff_t)exported.layers[i].offset[j] : -1;
                    plane->pitch = exported.layers[i].pitch[j] <= INT_MAX ?
                                   (ptrdiff_t)exported.layers[i].pitch[j] : -1;
                }
            }

            ret = normalize_drm(&drm, exported.fourcc, frame);
        }

        if (ret == 0) {
            for (int i = 0; i < owner->num_fds; ++i)
                if (fcntl(owner->fds[i], F_SETFD, FD_CLOEXEC) < 0) {
                    ret = AVERROR(errno);
                    break;
                }
            if (ret == 0)
                return 0;
        }

        close_fds(owner->fds, owner->num_fds);
        owner->num_fds = 0;
    }

    return ret;
}

static VADisplay va_display(const AVBufferRef *device)
{
    const AVHWDeviceContext *context = (const AVHWDeviceContext *)device->data;
    const AVVAAPIDeviceContext *vaapi = context->hwctx;
    return vaapi->display;
}

static uint32_t drm_format_for_av_format(enum AVPixelFormat format)
{
    switch (format) {
    case AV_PIX_FMT_NV12:
        return DRM_FORMAT_NV12;
    case AV_PIX_FMT_P010LE:
        return DRM_FORMAT_P010;
    case AV_PIX_FMT_P410LE:
        return FD_DRM_FORMAT_P410;
    default:
        return 0;
    }
}

static int export_cuda_surface(const AVFrame *decoded, FdDrmFrame *frame, FrameOwner *owner)
{
    owner->mapped = av_frame_alloc();
    if (!owner->mapped)
        return AVERROR(ENOMEM);

    owner->mapped->format = AV_PIX_FMT_DRM_PRIME;
    const int ret = av_hwframe_map(owner->mapped, decoded,
                                  AV_HWFRAME_MAP_READ | AV_HWFRAME_MAP_DIRECT);
    if (ret < 0)
        return ret;

    if (owner->mapped->format != AV_PIX_FMT_DRM_PRIME)
        return AVERROR(ENOSYS);

    const AVHWFramesContext *frames = (const AVHWFramesContext *)decoded->hw_frames_ctx->data;
    return normalize_drm((const AVDRMFrameDescriptor *)owner->mapped->data[0],
                         drm_format_for_av_format(frames->sw_format), frame);
}

static int probe_frame_export(AVBufferRef *device, enum AVPixelFormat hardware_format,
                              enum AVPixelFormat sw_format, uint32_t drm_format,
                              ImportProbe import)
{
    AVBufferRef *pool = av_hwframe_ctx_alloc(device);
    if (!pool)
        return 0;

    FdDrmFrame frame = { .width = EXPORT_PROBE_SIZE, .height = EXPORT_PROBE_SIZE };
    AVHWFramesContext *frames = (AVHWFramesContext *)pool->data;
    frames->format = hardware_format;
    frames->sw_format = sw_format;
    frames->width = frame.width;
    frames->height = frame.height;

    FrameOwner owner = { .decoded = av_frame_alloc() };
    int supported = 0;
    if (owner.decoded && av_hwframe_ctx_init(pool) >= 0 &&
        av_hwframe_get_buffer(pool, owner.decoded, 0) >= 0) {
        int ret;
        if (hardware_format == AV_PIX_FMT_VAAPI) {
            VASurfaceID surface = (VASurfaceID)(uintptr_t)owner.decoded->data[3];
            ret = export_va_surface(va_display(device), surface, &frame, &owner);
        } else {
            ret = export_cuda_surface(owner.decoded, &frame, &owner);
        }
        supported = ret == 0 &&
                    (frame.fourcc == drm_format ||
                     (drm_format == DRM_FORMAT_Y410 && frame.fourcc == DRM_FORMAT_XVYU2101010));
    }
    if (supported && import.accept)
        supported = import.accept(import.opaque, &frame) != 0;

    close_fds(owner.fds, owner.num_fds);
    av_frame_free(&owner.mapped);
    av_frame_free(&owner.decoded);
    av_buffer_unref(&pool);
    return supported;
}

static int codec_has_device(const AVCodec *codec, enum AVHWDeviceType device_type,
                            enum AVPixelFormat format)
{
    if (!codec)
        return 0;

    for (int i = 0; ; ++i) {
        const AVCodecHWConfig *config = avcodec_get_hw_config(codec, i);
        if (!config)
            return 0;
        if (config->device_type == device_type && config->pix_fmt == format &&
            (config->methods & AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX))
            return 1;
    }
}

#ifdef FD_HAVE_NVDEC
typedef struct NvdecProfile {
    uint32_t capability;
    const char *codec_name;
    cudaVideoCodec codec;
    unsigned int depth_minus_8;
    cudaVideoSurfaceFormat output;
    enum AVPixelFormat sw_format;
    uint32_t drm_format;
} NvdecProfile;

/* NVDEC's 10-bit 4:4:4 surfaces use three 16-bit planes, so they cannot be
 * advertised through the packed/interleaved 4:4:4 import path. */
static const NvdecProfile nvdec_profiles[] = {
    { FD_DECODER_H264, "h264", cudaVideoCodec_H264, 0, cudaVideoSurfaceFormat_NV12,
      AV_PIX_FMT_NV12, DRM_FORMAT_NV12 },
    { FD_DECODER_HEVC_8, "hevc", cudaVideoCodec_HEVC, 0, cudaVideoSurfaceFormat_NV12,
      AV_PIX_FMT_NV12, DRM_FORMAT_NV12 },
    { FD_DECODER_HEVC_10, "hevc", cudaVideoCodec_HEVC, 2, cudaVideoSurfaceFormat_P016,
      AV_PIX_FMT_P010LE, DRM_FORMAT_P010 },
};

static int nvdec_supports_profile(const CuvidFunctions *cuvid, const NvdecProfile *profile)
{
    CUVIDDECODECAPS caps = {
        .eCodecType = profile->codec,
        .eChromaFormat = cudaVideoChromaFormat_420,
        .nBitDepthMinus8 = profile->depth_minus_8,
    };
    const unsigned int macroblocks = (EXPORT_PROBE_SIZE + 15) / 16;
    return cuvid->cuvidGetDecoderCaps(&caps) == CUDA_SUCCESS &&
           caps.bIsSupported && (caps.nOutputFormatMask & (1u << profile->output)) &&
           caps.nMinWidth <= EXPORT_PROBE_SIZE && caps.nMaxWidth >= EXPORT_PROBE_SIZE &&
           caps.nMinHeight <= EXPORT_PROBE_SIZE && caps.nMaxHeight >= EXPORT_PROBE_SIZE &&
           caps.nMaxMBCount >= macroblocks * macroblocks;
}

static uint32_t query_nvdec_profiles(AVBufferRef *device, uint32_t wanted)
{
    AVHWDeviceContext *context = (AVHWDeviceContext *)device->data;
    const AVCUDADeviceContext *cuda_context = context->hwctx;
    CudaFunctions *cuda = NULL;
    CuvidFunctions *cuvid = NULL;
    uint32_t supported = 0;

    if (cuda_load_functions(&cuda, context) < 0 ||
        cuvid_load_functions(&cuvid, context) < 0 || !cuvid->cuvidGetDecoderCaps ||
        cuda->cuCtxPushCurrent(cuda_context->cuda_ctx) != CUDA_SUCCESS)
        goto done;

    for (size_t i = 0; i < sizeof(nvdec_profiles) / sizeof(nvdec_profiles[0]); ++i) {
        const NvdecProfile *profile = &nvdec_profiles[i];
        const AVCodec *codec = avcodec_find_decoder_by_name(profile->codec_name);
        if ((wanted & profile->capability) &&
            codec_has_device(codec, AV_HWDEVICE_TYPE_CUDA, AV_PIX_FMT_CUDA) &&
            nvdec_supports_profile(cuvid, profile))
            supported |= profile->capability;
    }
    CUcontext popped;
    if (cuda->cuCtxPopCurrent(&popped) != CUDA_SUCCESS)
        supported = 0;

done:
    cuvid_free_functions(&cuvid);
    cuda_free_functions(&cuda);
    return supported;
}

static uint32_t probe_cuda_caps(AVBufferRef *device, uint32_t wanted, ImportProbe import)
{
    const uint32_t hardware_caps = query_nvdec_profiles(device, wanted);
    uint32_t supported = 0;
    for (size_t i = 0; i < sizeof(nvdec_profiles) / sizeof(nvdec_profiles[0]); ++i) {
        const NvdecProfile *profile = &nvdec_profiles[i];
        if ((hardware_caps & profile->capability) &&
            probe_frame_export(device, AV_PIX_FMT_CUDA, profile->sw_format,
                               profile->drm_format, import))
            supported |= profile->capability;
    }
    return supported;
}
#endif

static enum AVPixelFormat decoder_format(const AVCodecContext *codec)
{
    const AVHWDeviceContext *device = (const AVHWDeviceContext *)codec->hw_device_ctx->data;
    return device->type == AV_HWDEVICE_TYPE_CUDA ? AV_PIX_FMT_CUDA : AV_PIX_FMT_VAAPI;
}

static enum AVPixelFormat hardware_format(AVCodecContext *codec, const enum AVPixelFormat *formats)
{
    const enum AVPixelFormat required = decoder_format(codec);
    for (const enum AVPixelFormat *candidate = formats; *candidate != AV_PIX_FMT_NONE; ++candidate)
        if (*candidate == required)
            return required;

    return AV_PIX_FMT_NONE;
}

static int hardware_buffer(AVCodecContext *codec, AVFrame *frame, int flags)
{
    if (frame->format != decoder_format(codec))
        return AVERROR(ENOSYS);

    return avcodec_default_get_buffer2(codec, frame, flags);
}

static AVCodecContext *open_codec(const AVCodec *codec, enum AVHWDeviceType device_type,
                                  enum AVPixelFormat format, uint32_t wanted)
{
#ifndef FD_HAVE_NVDEC
    (void)wanted;
    if (device_type == AV_HWDEVICE_TYPE_CUDA)
        return NULL;
#endif
    if (!codec_has_device(codec, device_type, format))
        return NULL;

    AVCodecContext *context = avcodec_alloc_context3(codec);
    if (!context)
        return NULL;

    context->get_format = hardware_format;
    context->get_buffer2 = hardware_buffer;
    context->thread_count = 1;
    context->pkt_timebase = (AVRational){ 1, 1000000 };
    if (av_hwdevice_ctx_create(&context->hw_device_ctx, device_type, NULL, NULL, 0) < 0)
        goto fail;

#ifdef FD_HAVE_NVDEC
    if (device_type == AV_HWDEVICE_TYPE_CUDA) {
        if (!probe_cuda_caps(context->hw_device_ctx, wanted, (ImportProbe){ 0 }))
            goto fail;

        /* Without this flag FFmpeg copies each mapped NVDEC frame to a CUDA pool. */
        context->hwaccel_flags |= AV_HWACCEL_FLAG_UNSAFE_OUTPUT;
    }
#endif

    if (avcodec_open2(context, codec, NULL) >= 0)
        return context;

fail:
    avcodec_free_context(&context);
    return NULL;
}

void *fd_decoder_open(int hevc, int prefer_cuda)
{
    const AVCodec *codec = avcodec_find_decoder_by_name(hevc ? "hevc" : "h264");
    if (prefer_cuda) {
        const uint32_t wanted = hevc ? FD_DECODER_HEVC_8 | FD_DECODER_HEVC_10 : FD_DECODER_H264;
        return open_codec(codec, AV_HWDEVICE_TYPE_CUDA, AV_PIX_FMT_CUDA, wanted);
    }

    return open_codec(codec, AV_HWDEVICE_TYPE_VAAPI, AV_PIX_FMT_VAAPI, 0);
}

void fd_decoder_close(void *decoder)
{
    AVCodecContext *context = decoder;
    avcodec_free_context(&context);
}

int fd_decoder_send(void *decoder, const unsigned char *data, int size, int64_t pts)
{
    if (!decoder || !data || size <= 0 || size >= INT_MAX - AV_INPUT_BUFFER_PADDING_SIZE)
        return AVERROR(EINVAL);

    /* av_new_packet supplies the padding FFmpeg's Annex-B bit readers require. */
    AVPacket *packet = av_packet_alloc();
    if (!packet)
        return AVERROR(ENOMEM);

    int ret = av_new_packet(packet, size);
    if (ret >= 0) {
        memcpy(packet->data, data, (size_t)size);
        packet->pts = pts;
        ret = avcodec_send_packet(decoder, packet);
    }
    av_packet_free(&packet);
    return ret == AVERROR(EAGAIN) ? 1 : ret;
}

int fd_decoder_receive(void *decoder, FdDrmFrame *frame)
{
    AVCodecContext *context = decoder;
    if (!context || !frame || frame->owner)
        return AVERROR(EINVAL);

    FrameOwner *owner = av_mallocz(sizeof(*owner));
    if (!owner)
        return AVERROR(ENOMEM);

    FdDrmFrame result = { .owner = owner };
    owner->decoded = av_frame_alloc();
    int ret = AVERROR(ENOMEM);
    if (!owner->decoded)
        goto fail;

    AVFrame *decoded = owner->decoded;
    ret = avcodec_receive_frame(context, decoded);
    if (ret < 0) {
        if (ret == AVERROR(EAGAIN) || ret == AVERROR_EOF)
            ret = 0;
        goto fail;
    }

    if (!decoded->hw_frames_ctx || decoded->width <= 0 || decoded->height <= 0 ||
        decoded->crop_left || decoded->crop_top || decoded->crop_right || decoded->crop_bottom) {
        ret = AVERROR_INVALIDDATA;
        goto fail;
    }

    result.width = decoded->width;
    result.height = decoded->height;
    result.pts = decoded->pts;
    result.full_range = decoded->color_range == AVCOL_RANGE_JPEG;
    if (decoded->format == AV_PIX_FMT_VAAPI) {
        const AVHWFramesContext *frames = (const AVHWFramesContext *)decoded->hw_frames_ctx->data;
        VADisplay display = va_display(frames->device_ref);
        VASurfaceID surface = (VASurfaceID)(uintptr_t)decoded->data[3];
        ret = vaSyncSurface(display, surface) == VA_STATUS_SUCCESS ?
              export_va_surface(display, surface, &result, owner) : AVERROR(EIO);
    } else if (decoded->format == AV_PIX_FMT_CUDA) {
        ret = export_cuda_surface(decoded, &result, owner);
    } else {
        ret = AVERROR(ENOSYS);
    }

    if (ret < 0)
        goto fail;

    *frame = result;
    return 1;

fail:
    fd_frame_release(&result);
    return ret;
}

static int probe_va_format(AVBufferRef *device, VAConfigID config, enum AVPixelFormat sw_format,
                           uint32_t drm_format, ImportProbe import)
{
    AVVAAPIHWConfig hwconfig = { .config_id = config };
    AVHWFramesConstraints *constraints = av_hwdevice_get_hwframe_constraints(device, &hwconfig);
    int available = 0;
    if (constraints && constraints->valid_sw_formats)
        for (const enum AVPixelFormat *f = constraints->valid_sw_formats; *f != AV_PIX_FMT_NONE; ++f)
            if (*f == sw_format)
                available = 1;
    av_hwframe_constraints_free(&constraints);
    return available && probe_frame_export(device, AV_PIX_FMT_VAAPI, sw_format, drm_format, import);
}

static int probe_va_profile(AVBufferRef *device, VAProfile profile, unsigned int rt_format,
                            enum AVPixelFormat sw_format, uint32_t drm_format, ImportProbe import)
{
    VADisplay display = va_display(device);
    VAConfigAttrib rt = { .type = VAConfigAttribRTFormat };
    if (vaGetConfigAttributes(display, profile, VAEntrypointVLD, &rt, 1) != VA_STATUS_SUCCESS ||
        rt.value == VA_ATTRIB_NOT_SUPPORTED || !(rt.value & rt_format))
        return 0;

    rt.value = rt_format;
    VAConfigID config;
    if (vaCreateConfig(display, profile, VAEntrypointVLD, &rt, 1, &config) != VA_STATUS_SUCCESS)
        return 0;

    const int supported = probe_va_format(device, config, sw_format, drm_format, import);
    vaDestroyConfig(display, config);
    return supported;
}

uint32_t fd_decoder_caps_with_import(int prefer_cuda,
                                    int (*accept)(void *, const FdDrmFrame *), void *opaque)
{
    ImportProbe import = { .accept = accept, .opaque = opaque };

    AVBufferRef *device = NULL;
    if (prefer_cuda) {
#ifdef FD_HAVE_NVDEC
        if (import.accept &&
            av_hwdevice_ctx_create(&device, AV_HWDEVICE_TYPE_CUDA, NULL, NULL, 0) >= 0) {
            const uint32_t caps = probe_cuda_caps(device, FD_DECODER_H264 | FD_DECODER_HEVC_8 |
                                                         FD_DECODER_HEVC_10, import);
            av_buffer_unref(&device);
            return caps;
        }
#endif
        return 0;
    }


    if (av_hwdevice_ctx_create(&device, AV_HWDEVICE_TYPE_VAAPI, NULL, NULL, 0) < 0)
        return 0;

    uint32_t caps = 0;
    if (codec_has_device(avcodec_find_decoder_by_name("h264"), AV_HWDEVICE_TYPE_VAAPI,
                         AV_PIX_FMT_VAAPI) &&
        probe_va_profile(device, VAProfileH264High, VA_RT_FORMAT_YUV420,
                         AV_PIX_FMT_NV12, DRM_FORMAT_NV12, import))
        caps |= FD_DECODER_H264;

    if (codec_has_device(avcodec_find_decoder_by_name("hevc"), AV_HWDEVICE_TYPE_VAAPI,
                         AV_PIX_FMT_VAAPI)) {
        if (probe_va_profile(device, VAProfileHEVCMain, VA_RT_FORMAT_YUV420,
                             AV_PIX_FMT_NV12, DRM_FORMAT_NV12, import))
            caps |= FD_DECODER_HEVC_8;
        if (probe_va_profile(device, VAProfileHEVCMain10, VA_RT_FORMAT_YUV420_10,
                             AV_PIX_FMT_P010LE, DRM_FORMAT_P010, import))
            caps |= FD_DECODER_HEVC_10;
        if (probe_va_profile(device, VAProfileHEVCMain444_10,
                             VA_RT_FORMAT_YUV444_10, av_get_pix_fmt("xv30le"), DRM_FORMAT_Y410, import) ||
            probe_va_profile(device, VAProfileHEVCMain444_10,
                             VA_RT_FORMAT_YUV444_10, AV_PIX_FMT_P410LE, FD_DRM_FORMAT_P410, import))
            caps |= FD_DECODER_HEVC_444_10;
    }
    av_buffer_unref(&device);
    return caps;
}

uint32_t fd_decoder_caps(int prefer_cuda)
{
    return fd_decoder_caps_with_import(prefer_cuda, NULL, NULL);
}
