#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#define WINRT_LEAN_AND_MEAN
#include <windows.h>
#include <unknwn.h>
#undef GetCurrentTime

#include "win_ocr.h"

#if defined(FASTDESK_HAS_WINRT_OCR)
#include <winrt/base.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Globalization.h>
#include <winrt/Windows.Graphics.Imaging.h>
#include <winrt/Windows.Media.Ocr.h>
#include <winrt/Windows.Storage.Streams.h>

#include <algorithm>
#include <cmath>
#include <condition_variable>
#include <cstdint>
#include <cstring>
#include <functional>
#include <mutex>
#include <thread>
#include <vector>

namespace {

using winrt::Windows::Globalization::Language;
using winrt::Windows::Graphics::Imaging::BitmapAlphaMode;
using winrt::Windows::Graphics::Imaging::BitmapPixelFormat;
using winrt::Windows::Graphics::Imaging::SoftwareBitmap;
using winrt::Windows::Media::Ocr::OcrEngine;
using winrt::Windows::Media::Ocr::OcrLine;
using winrt::Windows::Media::Ocr::OcrResult;
using winrt::Windows::Storage::Streams::DataWriter;

// Dedicated MTA worker prevents STA wait deadlocks regardless of caller apartment mode.
class OcrMtaWorker {
    std::mutex mu_;
    std::condition_variable cv_;
    std::condition_variable done_cv_;
    std::function<void()> task_;
    bool has_task_ = false;
    bool stop_ = false;
    bool engines_ready_ = false;
    OcrEngine primary_{nullptr};
    OcrEngine english_{nullptr};
    std::thread worker_;

    void init_engines() {
        if (engines_ready_) return;
        engines_ready_ = true;
        for (const wchar_t *tag : {L"zh-Hans-CN", L"zh-Hans", L"zh-Hant-HK", L"zh-Hant-TW"}) {
            try {
                Language lang{tag};
                if (OcrEngine::IsLanguageSupported(lang)) {
                    primary_ = OcrEngine::TryCreateFromLanguage(lang);
                    if (primary_) break;
                }
            } catch (...) {}
        }
        if (!primary_) {
            try {
                primary_ = OcrEngine::TryCreateFromUserProfileLanguages();
            } catch (...) {}
        }
        try {
            Language en{L"en-US"};
            if (OcrEngine::IsLanguageSupported(en)) {
                english_ = OcrEngine::TryCreateFromLanguage(en);
            }
        } catch (...) {}
        if (!primary_) primary_ = english_;
        if (!primary_) {
            try {
                auto langs = OcrEngine::AvailableRecognizerLanguages();
                for (uint32_t i = 0; i < langs.Size(); ++i) {
                    primary_ = OcrEngine::TryCreateFromLanguage(langs.GetAt(i));
                    if (primary_) break;
                }
            } catch (...) {}
        }
    }

    void loop() {
        winrt::init_apartment(winrt::apartment_type::multi_threaded);
        std::unique_lock<std::mutex> lk(mu_);
        while (!stop_) {
            cv_.wait(lk, [&] { return stop_ || has_task_; });
            if (stop_) break;
            init_engines();
            auto fn = std::move(task_);
            lk.unlock();
            try {
                fn();
            } catch (...) {}
            lk.lock();
            has_task_ = false;
            done_cv_.notify_all();
        }
        primary_ = nullptr;
        english_ = nullptr;
        winrt::uninit_apartment();
    }

public:
    OcrMtaWorker() : worker_(&OcrMtaWorker::loop, this) {}
    ~OcrMtaWorker() {
        {
            std::lock_guard<std::mutex> lk(mu_);
            stop_ = true;
        }
        cv_.notify_all();
        if (worker_.joinable()) worker_.join();
    }

    template <typename Fn>
    void run(Fn &&fn) {
        std::unique_lock<std::mutex> lk(mu_);
        done_cv_.wait(lk, [&] { return !has_task_; });
        task_ = [&] { fn(primary_, english_); };
        has_task_ = true;
        cv_.notify_one();
        done_cv_.wait(lk, [&] { return !has_task_; });
    }
};

OcrMtaWorker &ocr_worker() {
    static OcrMtaWorker instance;
    return instance;
}

FdOcrRect unite_rect(FdOcrRect a, FdOcrRect b) {
    if (a.w <= 0.0 || a.h <= 0.0) return b;
    if (b.w <= 0.0 || b.h <= 0.0) return a;
    const double x = (std::min)(a.x, b.x);
    const double y = (std::min)(a.y, b.y);
    const double r = (std::max)(a.x + a.w, b.x + b.w);
    const double bt = (std::max)(a.y + a.h, b.y + b.h);
    return {x, y, r - x, bt - y};
}

bool is_pure_ascii_word(const FdOcrWord &w) {
    if (w.text_len <= 0) return false;
    for (int i = 0; i < w.text_len; ++i) {
        if (w.text[i] > 0x007f) return false;
    }
    return true;
}

bool match_result(const OcrResult &result, POINT point, RECT roi, int scale, int pad, FdOcrHitResult *out) {
    if (!result) return false;
    auto lines = result.Lines();
    const uint32_t line_count = lines.Size();
    double best_dist = 1e18;
    bool found = false;

    for (uint32_t li = 0; li < line_count; ++li) {
        OcrLine line = lines.GetAt(li);
        auto words = line.Words();
        const uint32_t wcount = words.Size();
        if (wcount == 0) continue;

        FdOcrRect lrect = {};
        std::vector<FdOcrWord> parsed;
        parsed.reserve((std::min)(wcount, 64u));
        for (uint32_t wi = 0; wi < wcount && parsed.size() < 64; ++wi) {
            auto w = words.GetAt(wi);
            auto br = w.BoundingRect();
            auto txt = w.Text();
            if (txt.empty() || br.Width <= 0.0f || br.Height <= 0.0f) continue;

            FdOcrWord item = {};
            item.rect.x = double(roi.left) + (double(br.X) - double(pad)) / double(scale);
            item.rect.y = double(roi.top) + (double(br.Y) - double(pad)) / double(scale);
            item.rect.w = double(br.Width) / double(scale);
            item.rect.h = double(br.Height) / double(scale);
            const int copy_len = (std::min)(int(txt.size()), int(ARRAYSIZE(item.text)) - 1);
            if (copy_len <= 0) continue;
            std::memcpy(item.text, txt.c_str(), size_t(copy_len) * sizeof(wchar_t));
            item.text[copy_len] = L'\0';
            item.text_len = copy_len;
            lrect = unite_rect(lrect, item.rect);
            parsed.push_back(item);
        }
        if (parsed.empty()) continue;

        const double line_tol_y = (std::max)(3.0, lrect.h * 0.25);
        if (double(point.y) < lrect.y - line_tol_y || double(point.y) > lrect.y + lrect.h + line_tol_y) {
            continue;
        }

        for (size_t wi = 0; wi < parsed.size(); ++wi) {
            const auto &wr = parsed[wi].rect;
            const double tol_y = (std::max)(3.0, wr.h * 0.25);
            const double tol_x = 1.5;
            if (double(point.x) >= wr.x - tol_x && double(point.x) <= wr.x + wr.w + tol_x &&
                double(point.y) >= (std::min)(wr.y, lrect.y) - tol_y &&
                double(point.y) <= (std::max)(wr.y + wr.h, lrect.y + lrect.h) + tol_y) {
                const double cx = wr.x + wr.w * 0.5;
                const double cy = wr.y + wr.h * 0.5;
                const double dist = std::hypot(double(point.x) - cx, double(point.y) - cy);
                if (dist < best_dist) {
                    best_dist = dist;
                    found = true;
                    out->hit_index = int(wi);
                    out->word_count = int(parsed.size());
                    out->line_rect = lrect;
                    for (size_t k = 0; k < parsed.size(); ++k) {
                        out->words[k] = parsed[k];
                    }
                }
            }
        }
    }
    return found;
}

} // namespace

extern "C" int fd_win_ocr_hit_line(POINT point, RECT clip_bounds, FdOcrHitResult *out) {
    if (!out) return 0;
    std::memset(out, 0, sizeof(*out));
    out->hit_index = -1;

    constexpr int half_w = 300;
    constexpr int half_h = 90;
    RECT roi = {
        (std::max)(clip_bounds.left, point.x - half_w),
        (std::max)(clip_bounds.top, point.y - half_h),
        (std::min)(clip_bounds.right, point.x + half_w),
        (std::min)(clip_bounds.bottom, point.y + half_h),
    };
    const int roi_w = roi.right - roi.left;
    const int roi_h = roi.bottom - roi.top;
    if (roi_w < 8 || roi_h < 8 || point.x < roi.left || point.x >= roi.right ||
        point.y < roi.top || point.y >= roi.bottom) {
        return 0;
    }

    // 1. Exact 1:1 BitBlt from screen, then ClearType-neutral grayscale 2x bilinear upscale.
    HDC screen_dc = GetDC(nullptr);
    if (!screen_dc) return 0;
    HDC mem_dc = CreateCompatibleDC(screen_dc);
    if (!mem_dc) {
        ReleaseDC(nullptr, screen_dc);
        return 0;
    }

    BITMAPINFO bmi = {};
    bmi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bmi.bmiHeader.biWidth = roi_w;
    bmi.bmiHeader.biHeight = -roi_h; // top-down BGRA8
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    void *bits = nullptr;
    HBITMAP dib = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &bits, nullptr, 0);
    if (!dib || !bits) {
        if (dib) DeleteObject(dib);
        DeleteDC(mem_dc);
        ReleaseDC(nullptr, screen_dc);
        return 0;
    }

    HGDIOBJ old_bmp = SelectObject(mem_dc, dib);
    const BOOL copied = BitBlt(mem_dc, 0, 0, roi_w, roi_h, screen_dc, roi.left, roi.top, SRCCOPY);
    GdiFlush();

    std::vector<uint8_t> gray_1x;
    if (copied) {
        gray_1x.resize(size_t(roi_w) * size_t(roi_h));
        const auto *src = static_cast<const uint8_t *>(bits);
        for (int i = 0; i < roi_w * roi_h; ++i) {
            const uint32_t b = src[i * 4];
            const uint32_t g = src[i * 4 + 1];
            const uint32_t r = src[i * 4 + 2];
            gray_1x[size_t(i)] = static_cast<uint8_t>((r * 77u + g * 150u + b * 29u) >> 8);
        }
    }

    SelectObject(mem_dc, old_bmp);
    DeleteObject(dib);
    DeleteDC(mem_dc);
    ReleaseDC(nullptr, screen_dc);
    if (!copied || gray_1x.empty()) return 0;

    constexpr int scale = 2;
    constexpr int pad = 16;
    const int scaled_w = roi_w * scale + pad * 2;
    const int scaled_h = roi_h * scale + pad * 2;
    const uint8_t border_luma = gray_1x[0];
    std::vector<uint8_t> upscaled_bgra(size_t(scaled_w) * size_t(scaled_h) * 4);
    for (size_t i = 0; i < upscaled_bgra.size(); i += 4) {
        upscaled_bgra[i] = border_luma;
        upscaled_bgra[i + 1] = border_luma;
        upscaled_bgra[i + 2] = border_luma;
        upscaled_bgra[i + 3] = 255;
    }

    const int inner_w = roi_w * scale;
    const int inner_h = roi_h * scale;
    for (int dy = 0; dy < inner_h; ++dy) {
        const float fy = (float(dy) + 0.5f) / float(scale) - 0.5f;
        const int y0 = (std::clamp)(int(std::floor(fy)), 0, roi_h - 1);
        const int y1 = (std::min)(y0 + 1, roi_h - 1);
        const float wy = (std::max)(0.0f, fy - float(y0));
        auto *dst_row = upscaled_bgra.data() + (size_t(dy + pad) * size_t(scaled_w) + size_t(pad)) * 4;
        for (int dx = 0; dx < inner_w; ++dx) {
            const float fx = (float(dx) + 0.5f) / float(scale) - 0.5f;
            const int x0 = (std::clamp)(int(std::floor(fx)), 0, roi_w - 1);
            const int x1 = (std::min)(x0 + 1, roi_w - 1);
            const float wx = (std::max)(0.0f, fx - float(x0));
            const float v00 = float(gray_1x[size_t(y0) * size_t(roi_w) + size_t(x0)]);
            const float v01 = float(gray_1x[size_t(y0) * size_t(roi_w) + size_t(x1)]);
            const float v10 = float(gray_1x[size_t(y1) * size_t(roi_w) + size_t(x0)]);
            const float v11 = float(gray_1x[size_t(y1) * size_t(roi_w) + size_t(x1)]);
            const float top = v00 + (v01 - v00) * wx;
            const float bot = v10 + (v11 - v10) * wx;
            const auto luma = static_cast<uint8_t>(std::clamp(int(std::lround(top + (bot - top) * wy)), 0, 255));
            dst_row[dx * 4] = luma;
            dst_row[dx * 4 + 1] = luma;
            dst_row[dx * 4 + 2] = luma;
            dst_row[dx * 4 + 3] = 255;
        }
    }

    int matched = 0;
    ocr_worker().run([&](const OcrEngine &primary, const OcrEngine &english) {
        if (!primary) return;
        DataWriter writer;
        writer.WriteBytes(upscaled_bgra);
        auto buffer = writer.DetachBuffer();
        auto sbmp = SoftwareBitmap::CreateCopyFromBuffer(
            buffer, BitmapPixelFormat::Bgra8, scaled_w, scaled_h, BitmapAlphaMode::Ignore);

        OcrResult res = primary.RecognizeAsync(sbmp).get();
        const bool primary_hit = match_result(res, point, roi, scale, pad, out);
        if (primary_hit) {
            matched = 1;
            // Refine pure-ASCII tokens with the English OCR lexicon model when available.
            if (english && english != primary && out->hit_index >= 0
                && is_pure_ascii_word(out->words[out->hit_index])) {
                FdOcrHitResult en_hit = {};
                en_hit.hit_index = -1;
                OcrResult en_res = english.RecognizeAsync(sbmp).get();
                if (match_result(en_res, point, roi, scale, pad, &en_hit)
                    && en_hit.hit_index >= 0
                    && is_pure_ascii_word(en_hit.words[en_hit.hit_index])) {
                    *out = en_hit;
                }
            }
            return;
        }
        if (english && english != primary) {
            OcrResult en_res = english.RecognizeAsync(sbmp).get();
            if (match_result(en_res, point, roi, scale, pad, out)) {
                matched = 1;
            }
        }
    });
    return matched;
}

extern "C" int fd_win_ocr_available(void) {
    int ready = 0;
    ocr_worker().run([&](const OcrEngine &primary, const OcrEngine &english) {
        if (primary || english) {
            ready = 1;
        }
    });
    return ready;
}

#else

extern "C" int fd_win_ocr_available(void) {
    return 0;
}

extern "C" int fd_win_ocr_hit_line(POINT point, RECT clip_bounds, FdOcrHitResult *out) {
    (void)point;
    (void)clip_bounds;
    if (out) {
        out->hit_index = -1;
        out->word_count = 0;
    }
    return 0;
}

#endif
