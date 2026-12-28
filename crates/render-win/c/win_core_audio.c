#include <stdint.h>
#include <stddef.h>
#if defined(__has_include)
#  if __has_include(<opus/opus_multistream.h>)
#    include <opus/opus_multistream.h>
#    define FD_HAS_OPUS 1
#  endif
#endif

// FastDesk Core v1 standalone stereo Opus decoder helpers (reuses linked libopus)
#ifdef FD_HAS_OPUS
static OpusMSDecoder *g_core_opus_dec = NULL;
static int g_core_opus_ch = 2;
static int g_core_opus_spf = 240;
#endif

void fd_win_core_audio_init(int sample_rate, int channels, int spf) {
#ifdef FD_HAS_OPUS
    if (g_core_opus_dec) {
        opus_multistream_decoder_destroy(g_core_opus_dec);
        g_core_opus_dec = NULL;
    }
    unsigned char mapping[2] = { 0, 1 };
    int err = 0;
    g_core_opus_ch = (channels >= 1 && channels <= 2) ? channels : 2;
    g_core_opus_spf = (spf > 0 && spf <= 5760) ? spf : 240;
    g_core_opus_dec = opus_multistream_decoder_create(
        sample_rate > 0 ? sample_rate : 48000,
        g_core_opus_ch,
        1,
        g_core_opus_ch == 2 ? 1 : 0,
        mapping,
        &err
    );
    if (err != OPUS_OK && g_core_opus_dec) {
        opus_multistream_decoder_destroy(g_core_opus_dec);
        g_core_opus_dec = NULL;
    }
#else
    (void)sample_rate; (void)channels; (void)spf;
#endif
}

int fd_win_core_audio_decode(const uint8_t *opus_data, int opus_len, int16_t *out_pcm, int max_frame_samples) {
#ifdef FD_HAS_OPUS
    if (!g_core_opus_dec || !out_pcm || max_frame_samples <= 0) return 0;
    const unsigned char *in_ptr = (opus_data && opus_len > 0) ? (const unsigned char *)opus_data : NULL;
    int in_len = in_ptr ? opus_len : 0;
    int decoded = opus_multistream_decode(
        g_core_opus_dec,
        in_ptr,
        in_len,
        out_pcm,
        max_frame_samples,
        0
    );
    return (decoded > 0) ? (decoded * g_core_opus_ch) : 0;
#else
    (void)opus_data; (void)opus_len; (void)out_pcm; (void)max_frame_samples;
    return 0;
#endif
}

void fd_win_core_audio_cleanup(void) {
#ifdef FD_HAS_OPUS
    if (g_core_opus_dec) {
        opus_multistream_decoder_destroy(g_core_opus_dec);
        g_core_opus_dec = NULL;
    }
#endif
}
