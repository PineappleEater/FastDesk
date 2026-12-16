/*
 * Build and run on Linux from this directory:
 * cc -std=c11 -Wall -Wextra -Werror decoder_test.c -o /tmp/fastdesk-decoder-test \
 *   $(pkg-config --cflags --libs libavcodec libavutil libva libdrm)
 * /tmp/fastdesk-decoder-test
 */
#include "decoder.c"

#include <assert.h>

static AVDRMFrameDescriptor nv12(void)
{
    return (AVDRMFrameDescriptor) {
        .nb_objects = 1,
        .objects = {{ .fd = 7, .size = 128 * 192, .format_modifier = DRM_FORMAT_MOD_LINEAR }},
        .nb_layers = 1,
        .layers = {{
            .format = DRM_FORMAT_NV12,
            .nb_planes = 2,
            .planes = {
                { .object_index = 0, .offset = 0, .pitch = 128 },
                { .object_index = 0, .offset = 128 * 128, .pitch = 128 },
            },
        }},
    };
}

static void test_descriptor_layouts(void)
{
    FdDrmFrame frame = { .width = 128, .height = 128 };
    AVDRMFrameDescriptor drm = nv12();

    assert(normalize_drm(&drm, DRM_FORMAT_NV12, &frame) == 0);
    assert(frame.fourcc == DRM_FORMAT_NV12 && frame.planes == 2);
    assert(frame.fd[0] == 7 && frame.fd[1] == 7);
    assert(frame.offset[0] == 0 && frame.offset[1] == 128 * 128);

    drm.nb_objects = 2;
    drm.objects[1] = (AVDRMObjectDescriptor){ .fd = 8, .size = 128 * 64 };
    drm.nb_layers = 2;
    drm.layers[0].format = DRM_FORMAT_R8;
    drm.layers[0].nb_planes = 1;
    drm.layers[1] = (AVDRMLayerDescriptor) {
        .format = DRM_FORMAT_GR88,
        .nb_planes = 1,
        .planes = {{ .object_index = 1, .offset = 0, .pitch = 128 }},
    };
    assert(normalize_drm(&drm, DRM_FORMAT_NV12, &frame) == 0);
    assert(frame.fourcc == DRM_FORMAT_NV12 && frame.planes == 2);
    assert(frame.fd[0] == 7 && frame.fd[1] == 8);
    assert(frame.offset[1] == 0 && frame.pitch[1] == 128);

    drm.layers[0].format = DRM_FORMAT_R16;
    drm.layers[1].format = DRM_FORMAT_GR1616;
    assert(normalize_drm(&drm, DRM_FORMAT_P010, &frame) == 0);
    assert(frame.fourcc == DRM_FORMAT_P010 && frame.planes == 2);
    assert(normalize_drm(&drm, FD_DRM_FORMAT_P410, &frame) == 0);
    assert(frame.fourcc == FD_DRM_FORMAT_P410 && frame.planes == 2);

    assert(normalize_drm(&drm, 0, &frame) < 0);
    assert(normalize_drm(&drm, DRM_FORMAT_NV12, &frame) < 0);
}

static void test_malformed_descriptor(void)
{
    FdDrmFrame frame = { 0 };
    AVDRMFrameDescriptor drm = nv12();

    drm.layers[0].planes[1].object_index = 1;
    assert(normalize_drm(&drm, DRM_FORMAT_NV12, &frame) < 0);
    assert(frame.planes == 0);

    drm.layers[0].planes[1].object_index = 0;
    drm.layers[0].planes[1].offset = (ptrdiff_t)drm.objects[0].size;
    assert(normalize_drm(&drm, DRM_FORMAT_NV12, &frame) < 0);

    drm.layers[0].planes[1].offset = 128 * 128;
    drm.layers[0].planes[1].pitch = 0;
    assert(normalize_drm(&drm, DRM_FORMAT_NV12, &frame) < 0);

    drm = nv12();
    drm.layers[0].nb_planes = FD_DRM_MAX_PLANES + 1;
    assert(normalize_drm(&drm, DRM_FORMAT_NV12, &frame) < 0);
}

static void test_frame_release(void)
{
    int fd[2];
    assert(pipe(fd) == 0);

    FrameOwner *owner = av_mallocz(sizeof(*owner));
    assert(owner);
    owner->num_fds = 1;
    owner->fds[0] = fd[0];
    FdDrmFrame frame = { .owner = owner, .planes = 2, .fd = { fd[0], fd[0] } };

    fd_frame_release(&frame);
    assert(!frame.owner && frame.planes == 0);
    assert(fcntl(fd[0], F_GETFD) == -1 && errno == EBADF);
    assert(fcntl(fd[1], F_GETFD) != -1);
    fd_frame_release(&frame);
    close(fd[1]);
}

#ifdef FD_HAVE_NVDEC
static CUresult CUDAAPI mock_nvdec_caps(CUVIDDECODECAPS *caps)
{
    assert(caps->eChromaFormat == cudaVideoChromaFormat_420);
    caps->bIsSupported = 1;
    caps->nMinWidth = 48;
    caps->nMinHeight = 16;
    caps->nMaxWidth = 1920;
    caps->nMaxHeight = 1080;
    caps->nMaxMBCount = 8160;
    if (caps->eCodecType == cudaVideoCodec_H264 && caps->nBitDepthMinus8 == 0) {
        caps->nOutputFormatMask = 1u << cudaVideoSurfaceFormat_NV12;
        return CUDA_SUCCESS;
    }

    assert(caps->eCodecType == cudaVideoCodec_HEVC);
    assert(caps->nBitDepthMinus8 == 0 || caps->nBitDepthMinus8 == 2);
    caps->nOutputFormatMask = 1u << cudaVideoSurfaceFormat_P016;
    return CUDA_SUCCESS;
}

static void test_nvdec_profile_requirements(void)
{
    CuvidFunctions cuvid = { .cuvidGetDecoderCaps = mock_nvdec_caps };
    assert(nvdec_supports_profile(&cuvid, &nvdec_profiles[0]));
    assert(!nvdec_supports_profile(&cuvid, &nvdec_profiles[1]));
    assert(nvdec_supports_profile(&cuvid, &nvdec_profiles[2]));
}
#endif

int main(void)
{
    test_descriptor_layouts();
    test_malformed_descriptor();
    test_frame_release();
#ifdef FD_HAVE_NVDEC
    test_nvdec_profile_requirements();
#endif
    /* A CUDA-only capability query cannot advertise without an EGL importer. */
    assert(fd_decoder_caps(1) == 0);
    assert(fd_decoder_send(NULL, NULL, 0, 0) < 0);
    assert(fd_decoder_receive(NULL, NULL) < 0);
    fd_decoder_close(NULL);
    return 0;
}
