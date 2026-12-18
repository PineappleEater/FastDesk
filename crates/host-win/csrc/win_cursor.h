#pragma once

#include <windows.h>
#include <dxgi1_2.h>
#include <algorithm>
#include <array>
#include <atomic>
#include <cstdint>
#include <cstring>
#include <vector>

struct FdWinCursorShape {
    const uint8_t *rgba;
    size_t rgba_len;
    uint16_t width, height, hot_x, hot_y, dpi;
    uint8_t id; // 0 = hidden, 1..14 = system cursor, 255 = custom
};

using FdWinCursorCallback = bool (*)(void *, const FdWinCursorShape *);
using FdWinCursorEpoch = uint64_t (*)(void *, bool *);

constexpr int kMaxCapturedCursor = 512;
constexpr int kMaxSyncedCursor = 256;

static const std::array<HCURSOR, 14> &system_cursors() {
    static const auto handles = [] {
        const WORD resources[] = {32512, 32513, 32514, 32515, 32516, 32642, 32643,
                                  32644, 32645, 32646, 32648, 32649, 32650, 32651};
        std::array<HCURSOR, 14> result{};
        for (size_t i = 0; i < result.size(); ++i) {
            result[i] = LoadCursorW(nullptr, MAKEINTRESOURCEW(resources[i]));
        }
        return result;
    }();
    return handles;
}

static uint8_t standard_cursor_id(HCURSOR cursor) {
    if (!cursor) return 0;
    const auto &handles = system_cursors();
    const auto match = std::find(handles.begin(), handles.end(), cursor);
    return match == handles.end() ? 0 : static_cast<uint8_t>(match - handles.begin() + 1);
}

static uint16_t cursor_dpi(POINT pos) {
    // Resolve dynamically so older Windows builds can fall back to system DPI.
    using GetMonitorDpi = HRESULT (WINAPI *)(HMONITOR, int, UINT *, UINT *);
    static const struct MonitorDpi {
        HMODULE module = LoadLibraryExW(L"shcore.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
        GetMonitorDpi query = module ? reinterpret_cast<GetMonitorDpi>(GetProcAddress(module, "GetDpiForMonitor")) : nullptr;
        ~MonitorDpi() { if (module) FreeLibrary(module); }
    } monitor_dpi;
    UINT x = 96, y = 96;
    if (monitor_dpi.query) {
        const HMONITOR monitor = MonitorFromPoint(pos, MONITOR_DEFAULTTONEAREST);
        if (monitor) monitor_dpi.query(monitor, 0 /* MDT_EFFECTIVE_DPI */, &x, &y);
    }
    return x >= 48 && x <= 960 ? static_cast<uint16_t>(x) : 96;
}

struct CursorState {
    bool visible = false;
    bool has_shape = false;
    int x = 0, y = 0; // top-left of the original shape; DXGI already excludes the hotspot
    int w = 0, h = 0;
    int hot_x = 0, hot_y = 0;
    int inset = 0;
    uint8_t std_cursor_id = 0;
    uint16_t dpi = 96;
    uint64_t shape_hash = 0;
    std::vector<uint8_t> rgba; // straight RGBA for transport
    std::vector<uint8_t> bgra; // premultiplied BGRA for video composition

    void copy_overlay_from(const CursorState &source) {
        visible = source.visible;
        x = source.x;
        y = source.y;
        inset = source.inset;
        if (has_shape != source.has_shape || shape_hash != source.shape_hash) {
            has_shape = source.has_shape;
            shape_hash = source.shape_hash;
            w = source.w;
            h = source.h;
            bgra = source.bgra;
        }
    }

    FdWinCursorShape shape(bool show) const {
        if (!show) return {};
        if (std_cursor_id) {
            FdWinCursorShape result{};
            result.id = std_cursor_id;
            return result;
        }
        if (!has_shape || w > kMaxSyncedCursor || h > kMaxSyncedCursor) return {};
        return {rgba.data(), rgba.size(), static_cast<uint16_t>(w), static_cast<uint16_t>(h),
                static_cast<uint16_t>(hot_x), static_cast<uint16_t>(hot_y), dpi, 255};
    }

    void finish_shape() {
        bgra.resize(rgba.size());
        uint64_t hash = 14695981039346656037ull;
        for (int value : {w, h, hot_x, hot_y}) {
            hash = (hash ^ (value & 255)) * 1099511628211ull;
            hash = (hash ^ (value >> 8)) * 1099511628211ull;
        }
        for (size_t i = 0; i < rgba.size(); i += 4) {
            const unsigned a = rgba[i + 3];
            bgra[i] = static_cast<uint8_t>((rgba[i + 2] * a + 127) / 255);
            bgra[i + 1] = static_cast<uint8_t>((rgba[i + 1] * a + 127) / 255);
            bgra[i + 2] = static_cast<uint8_t>((rgba[i] * a + 127) / 255);
            bgra[i + 3] = static_cast<uint8_t>(a);
            for (size_t k = 0; k < 4; ++k) hash = (hash ^ rgba[i + k]) * 1099511628211ull;
        }
        shape_hash = hash;
        has_shape = true;
    }

    void outline_inverted(const std::vector<uint8_t> &inverted) {
        if (std::find(inverted.begin(), inverted.end(), 1) == inverted.end()) return;
        const int limit = std::max(w, h) <= kMaxSyncedCursor ? kMaxSyncedCursor : kMaxCapturedCursor;
        inset = w <= limit - 2 && h <= limit - 2 ? 1 : 0;
        const int out_w = w + 2 * inset, out_h = h + 2 * inset;
        std::vector<uint8_t> pixels(static_cast<size_t>(out_w) * out_h * 4, 0);
        for (int row = 0; row < h; ++row) {
            std::memcpy(pixels.data() + (static_cast<size_t>(row + inset) * out_w + inset) * 4,
                        rgba.data() + static_cast<size_t>(row) * w * 4, static_cast<size_t>(w) * 4);
        }
        for (int row = 0; row < h; ++row) {
            for (int col = 0; col < w; ++col) {
                if (!inverted[static_cast<size_t>(row) * w + col]) continue;
                const int px = col + inset, py = row + inset;
                for (int yy = std::max(0, py - 1); yy <= std::min(out_h - 1, py + 1); ++yy) {
                    for (int xx = std::max(0, px - 1); xx <= std::min(out_w - 1, px + 1); ++xx) {
                        uint8_t *p = pixels.data() + (static_cast<size_t>(yy) * out_w + xx) * 4;
                        if (!p[3]) std::memset(p, 255, 4);
                    }
                }
            }
        }
        w = out_w;
        h = out_h;
        hot_x += inset;
        hot_y += inset;
        rgba.swap(pixels);
    }

    bool decode(UINT type, int sw, int sh, int hx, int hy, const uint8_t *pixels,
                size_t pitch, size_t len, const uint8_t *and_mask = nullptr, size_t mask_pitch = 0,
                bool premultiplied = false) {
        const bool mono = type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME;
        const bool masked = type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR;
        const size_t rows = mono ? static_cast<size_t>(sh) * 2 : static_cast<size_t>(sh);
        if (!pixels || sw <= 0 || sh <= 0 || sw > kMaxCapturedCursor || sh > kMaxCapturedCursor ||
            hx < 0 || hy < 0 || hx >= sw || hy >= sh ||
            (!mono && !masked && type != DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR) ||
            pitch < static_cast<size_t>(mono ? (sw + 7) / 8 : sw * 4) || pitch > len / rows) return false;

        w = sw;
        h = sh;
        hot_x = hx;
        hot_y = hy;
        inset = 0;
        rgba.assign(static_cast<size_t>(w) * h * 4, 0);
        std::vector<uint8_t> inverted;
        if (mono || masked || and_mask) inverted.resize(static_cast<size_t>(w) * h, 0);
        for (int row = 0; row < h; ++row) {
            const uint8_t *src = pixels + static_cast<size_t>(row) * pitch;
            for (int col = 0; col < w; ++col) {
                const size_t pixel = static_cast<size_t>(row) * w + col;
                uint8_t *out = rgba.data() + pixel * 4;
                const unsigned bit = 0x80u >> (col & 7);
                if (mono) {
                    const bool a = (src[col / 8] & bit) != 0;
                    const bool v = (src[static_cast<size_t>(h) * pitch + col / 8] & bit) != 0;
                    if (!a || v) out[3] = 255;
                    if (!a && v) std::memset(out, 255, 3);
                    if (a && v) inverted[pixel] = 1;
                    continue;
                }
                const uint8_t *p = src + col * 4;
                if (masked || and_mask) {
                    const bool xor_pixel = masked ? p[3] != 0 :
                        (and_mask[static_cast<size_t>(row) * mask_pitch + col / 8] & bit) != 0;
                    if (xor_pixel) {
                        if (p[0] || p[1] || p[2]) {
                            inverted[pixel] = 1;
                            out[3] = 255;
                        }
                        continue;
                    }
                }
                const unsigned a = (masked || and_mask) ? 255 : p[3];
                out[3] = static_cast<uint8_t>(a);
                if (!a) continue;
                for (int ch = 0; ch < 3; ++ch) {
                    const unsigned value = p[2 - ch];
                    out[ch] = static_cast<uint8_t>(premultiplied ? std::min(255u, (value * 255 + a / 2) / a) : value);
                }
            }
        }
        if (!inverted.empty()) outline_inverted(inverted);
        finish_shape();
        return true;
    }

    bool update_shape_from_dxgi(const DXGI_OUTDUPL_POINTER_SHAPE_INFO &info, const uint8_t *buf, UINT len) {
        const bool mono = info.Type == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME;
        if (info.Width > kMaxCapturedCursor || info.Height > kMaxCapturedCursor * (mono ? 2 : 1) ||
            (mono && info.Height % 2)) return false;
        return decode(info.Type, static_cast<int>(info.Width), static_cast<int>(info.Height) / (mono ? 2 : 1),
                      info.HotSpot.x, info.HotSpot.y, buf, info.Pitch, len);
    }

    void blend_bgra(uint8_t *pixels, int width, int height, int pitch, int src_w = 0, int src_h = 0) const {
        if (!visible || !has_shape || !pixels || width <= 0 || height <= 0 || pitch / 4 < width) return;
        const int64_t left = (static_cast<int64_t>(x) - inset) * width / (src_w > 0 ? src_w : width);
        const int64_t top = (static_cast<int64_t>(y) - inset) * height / (src_h > 0 ? src_h : height);
        const int64_t drawn_w = std::max<int64_t>(1, static_cast<int64_t>(w) * width / (src_w > 0 ? src_w : width));
        const int64_t drawn_h = std::max<int64_t>(1, static_cast<int64_t>(h) * height / (src_h > 0 ? src_h : height));
        for (int64_t row = std::max<int64_t>(0, top); row < std::min<int64_t>(height, top + drawn_h); ++row) {
            const size_t src_row = static_cast<size_t>((row - top) * h / drawn_h);
            for (int64_t col = std::max<int64_t>(0, left); col < std::min<int64_t>(width, left + drawn_w); ++col) {
                const size_t src_col = static_cast<size_t>((col - left) * w / drawn_w);
                const uint8_t *src = bgra.data() + (src_row * w + src_col) * 4;
                uint8_t *dst = pixels + static_cast<size_t>(row) * pitch + static_cast<size_t>(col) * 4;
                for (size_t ch = 0; ch < 3; ++ch) {
                    dst[ch] = static_cast<uint8_t>(src[ch] + (dst[ch] * (255 - src[3]) + 127) / 255);
                }
            }
        }
    }
};

struct CursorDelivery {
    FdWinCursorCallback submit = nullptr;
    FdWinCursorEpoch epoch_cb = nullptr;
    std::atomic<bool> embed_cursor_in_video{true};

    bool update(void *ctx, const CursorState &cursor) {
        if (!submit || !epoch_cb) return false;
        bool client_ready = false;
        const uint64_t active_epoch = epoch_cb(ctx, &client_ready);
        if (active_epoch != epoch) {
            epoch = active_epoch;
            id = -1;
        }
        bool embed = true;
        if (epoch) {
            const auto message = cursor.shape(cursor.visible);
            const uint64_t next_hash = message.id == 255 ? cursor.shape_hash : 0;
            if (id != message.id || hash != next_hash || dpi != message.dpi) {
                if (submit(ctx, &message)) {
                    id = message.id;
                    hash = next_hash;
                    dpi = message.dpi;
                } else if (message.id && id > 0) {
                    // Hide any previous client cursor before switching to video composition.
                    const FdWinCursorShape hidden{};
                    if (submit(ctx, &hidden)) id = 0;
                }
            }
            embed = id <= 0 || !client_ready;
        }
        return embed_cursor_in_video.exchange(embed, std::memory_order_acq_rel) != embed;
    }

private:
    // Capture generations run serially, so accepted state can survive a desktop rebind.
    uint64_t epoch = 0;
    uint64_t hash = 0;
    uint16_t dpi = 0;
    int id = -1;
};

static bool read_gdi_cursor(HCURSOR handle, CursorState &cursor) {
    struct IconBitmaps {
        ICONINFO info{};
        ~IconBitmaps() {
            if (info.hbmMask) DeleteObject(info.hbmMask);
            if (info.hbmColor) DeleteObject(info.hbmColor);
        }
    } icon;
    if (!handle || !GetIconInfo(handle, &icon.info)) return false;
    const auto &info = icon.info;
    BITMAP bmp{};
    const bool mono = !info.hbmColor;
    if (!GetObjectW(mono ? info.hbmMask : info.hbmColor, sizeof(bmp), &bmp) ||
        bmp.bmWidth <= 0 || bmp.bmWidth > kMaxCapturedCursor || bmp.bmHeight <= 0 ||
        bmp.bmHeight > kMaxCapturedCursor * (mono ? 2 : 1) || (mono && bmp.bmHeight % 2)) return false;
    const int w = bmp.bmWidth, h = bmp.bmHeight / (mono ? 2 : 1);
    if (info.xHotspot >= static_cast<DWORD>(w) || info.yHotspot >= static_cast<DWORD>(h)) return false;

    struct BitmapBits {
        BITMAPINFOHEADER header{};
        RGBQUAD colors[2]{};
    } bmi;
    bmi.header.biSize = sizeof(BITMAPINFOHEADER);
    bmi.header.biWidth = w;
    bmi.header.biPlanes = 1;
    bmi.header.biCompression = BI_RGB;
    bmi.colors[1] = {255, 255, 255, 0};
    struct CursorDC {
        HDC value = CreateCompatibleDC(nullptr);
        ~CursorDC() { if (value) DeleteDC(value); }
    } dc;
    if (!dc.value) return false;
    auto read_bits = [&](HBITMAP bitmap, int rows, int bpp, std::vector<uint8_t> &out, size_t &pitch) {
        pitch = static_cast<size_t>((w * bpp + 31) / 32) * 4;
        out.resize(pitch * rows);
        bmi.header.biHeight = -rows;
        bmi.header.biBitCount = static_cast<WORD>(bpp);
        return bitmap && GetDIBits(dc.value, bitmap, 0, static_cast<UINT>(rows), out.data(),
                                    reinterpret_cast<BITMAPINFO *>(&bmi), DIB_RGB_COLORS) == rows;
    };
    size_t pitch = 0, mask_pitch = 0;
    std::vector<uint8_t> pixels, mask;
    if (!read_bits(mono ? info.hbmMask : info.hbmColor, bmp.bmHeight, mono ? 1 : 32, pixels, pitch)) return false;
    if (!mono) {
        bool has_alpha = false;
        for (size_t i = 3; i < pixels.size(); i += 4) has_alpha |= pixels[i] != 0;
        if (!has_alpha && !read_bits(info.hbmMask, h, 1, mask, mask_pitch)) return false;
    }
    return cursor.decode(mono ? DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME : DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR,
                         w, h, info.xHotspot, info.yHotspot, pixels.data(), pitch, pixels.size(),
                         mask.empty() ? nullptr : mask.data(), mask_pitch, !mono && mask.empty());
}

static bool cursor_is_showing(const CURSORINFO &info) {
    return (info.flags & CURSOR_SHOWING) != 0 && (info.flags & CURSOR_SUPPRESSED) == 0 && info.hCursor;
}

static void update_gdi_cursor(CursorState &cursor, HCURSOR &cached, const CURSORINFO &info, RECT bounds) {
    cursor.visible = cursor_is_showing(info) && PtInRect(&bounds, info.ptScreenPos);
    if (!cursor.visible) return;
    if (cached != info.hCursor || !cursor.has_shape) {
        cached = info.hCursor;
        cursor.std_cursor_id = standard_cursor_id(cached);
        cursor.has_shape = read_gdi_cursor(cached, cursor);
        cursor.dpi = cursor_dpi(info.ptScreenPos);
    }
    cursor.x = info.ptScreenPos.x - bounds.left - cursor.hot_x + cursor.inset;
    cursor.y = info.ptScreenPos.y - bounds.top - cursor.hot_y + cursor.inset;
}
