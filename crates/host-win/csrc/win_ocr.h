#pragma once
#include <windows.h>

#ifdef __cplusplus
extern "C" {
#endif

struct FdOcrRect {
    double x;
    double y;
    double w;
    double h;
};

struct FdOcrWord {
    FdOcrRect rect;
    wchar_t text[128];
    int text_len;
};

struct FdOcrHitResult {
    int hit_index;
    int word_count;
    FdOcrRect line_rect;
    FdOcrWord words[64];
};

int fd_win_ocr_available(void);
int fd_win_ocr_hit_line(POINT point, RECT clip_bounds, FdOcrHitResult *out);

#ifdef __cplusplus
}
#endif
