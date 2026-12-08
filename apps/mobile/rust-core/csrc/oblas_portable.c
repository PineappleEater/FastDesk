/* Portable GF(2^8) oblas_lite backend for Android x86_64 cdylib linking.
 * Avoids Clang's __builtin_cpu_init/__builtin_cpu_supports (__cpu_model / __cpu_features2)
 * which triggers R_X86_64_PC32 relocation errors under Rust's -nodefaultlibs on Android NDK. */

#include "oblas_lite.h"

#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static uint8_t g_gf2_8_mul[65536];
static int g_gf2_8_mul_init = 0;

static void oblas_portable_init(void) {
    if (g_gf2_8_mul_init) {
        return;
    }
    for (int i = 0; i < 256; i++) {
        for (int j = 0; j < 256; j++) {
            if (i == 0 || j == 0) {
                g_gf2_8_mul[(i << 8) + j] = 0;
            } else {
                g_gf2_8_mul[(i << 8) + j] = GF2_8_EXP[GF2_8_LOG[i] + GF2_8_LOG[j]];
            }
        }
    }
    g_gf2_8_mul_init = 1;
}

static void obl_axpy_portable(u8 *restrict a, u8 *restrict b, u8 u, unsigned k) {
    const u8 *u_row = &g_gf2_8_mul[(unsigned)u << 8];
    for (unsigned i = 0; i < k; i++) {
        a[i] ^= u_row[b[i]];
    }
}

static void obl_axiy_portable(u8 *a, u8 *b, u8 u, unsigned k) {
    const u8 *u_row = &g_gf2_8_mul[(unsigned)u << 8];
    for (unsigned i = 0; i < k; i++) {
        a[i] = u_row[b[i]];
    }
}

static void obl_scal_portable(u8 *a, u8 u, unsigned k) {
    obl_axiy_portable(a, a, u, k);
}

static void obl_axpyb32_portable(u8 *a, u32 *b, u8 u, unsigned k) {
    unsigned idx = 0;
    unsigned p = 0;
    unsigned k_fast = k & ~31U;
    for (; idx < k_fast; idx += 32, p++) {
        u32 tmp = b[p];
        while (tmp > 0) {
            unsigned tz = (unsigned)__builtin_ctz(tmp);
            tmp &= tmp - 1;
            a[tz + idx] ^= u;
        }
    }
    if (idx < k) {
        u32 tmp = b[p];
        tmp &= (1U << (k - idx)) - 1U;
        while (tmp > 0) {
            unsigned tz = (unsigned)__builtin_ctz(tmp);
            tmp &= tmp - 1;
            a[tz + idx] ^= u;
        }
    }
}

void oblas_get_impl(struct oblas_impl *impl) {
    oblas_portable_init();
    impl->axpy = obl_axpy_portable;
    impl->scal = obl_scal_portable;
    impl->axiy = obl_axiy_portable;
    impl->axpyb32 = obl_axpyb32_portable;
    impl->align_size = sizeof(void *);
    impl->swap = obl_swap;
}
