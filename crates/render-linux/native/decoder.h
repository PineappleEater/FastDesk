#ifndef FASTDESK_LINUX_DECODER_H
#define FASTDESK_LINUX_DECODER_H

#include <stdint.h>

#define FD_DRM_MAX_PLANES 4

enum FdDecoderCaps {
    FD_DECODER_H264 = 1u << 0,
    FD_DECODER_HEVC_8 = 1u << 1,
    FD_DECODER_HEVC_10 = 1u << 2,
    FD_DECODER_HEVC_444_10 = 1u << 3,
};

typedef struct FdDrmFrame {
    void *owner;
    int width;
    int height;
    int64_t pts;
    int full_range;
    int planes;
    uint32_t fourcc;
    int fd[FD_DRM_MAX_PLANES];
    uint32_t offset[FD_DRM_MAX_PLANES];
    uint32_t pitch[FD_DRM_MAX_PLANES];
    uint64_t modifier[FD_DRM_MAX_PLANES];
} FdDrmFrame;

/* Decoder calls are serialized by the caller. Use the backend selected during
 * capability probing: prefer_cuda == 0 for VA-API, nonzero for NVDEC. */
void *fd_decoder_open(int hevc, int prefer_cuda);
void fd_decoder_close(void *decoder);

/* Submit one complete Annex-B access unit. 0 accepted, 1 drain and retry, <0 error. */
int fd_decoder_send(void *decoder, const unsigned char *data, int size, int64_t pts);

/* Supply an empty frame. 1 exported, 0 needs input, <0 error. */
/* The fds are borrowed until fd_frame_release, including after closing the decoder. */
int fd_decoder_receive(void *decoder, FdDrmFrame *frame);
void fd_frame_release(FdDrmFrame *frame);

/* Probe VA-API decoder/export capabilities without a presenter. NVDEC also requires import. */
uint32_t fd_decoder_caps(int prefer_cuda);

/* accept must import synchronously and relinquish every frame reference before returning. */
uint32_t fd_decoder_caps_with_import(int prefer_cuda,
                                    int (*accept)(void *, const FdDrmFrame *), void *opaque);

#endif
