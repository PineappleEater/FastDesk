#ifndef FASTDESK_LINUX_PRESENT_H
#define FASTDESK_LINUX_PRESENT_H

#include "decoder.h"

/* All calls for a presenter run on its window thread. The display and window are borrowed. */
void *fd_present_open(void *display, uintptr_t window, int wayland, int width, int height);

/* Probe import support without presenting a frame. Returns 1 on success, 0 otherwise. */
int fd_present_accept(void *presenter, const FdDrmFrame *frame);

/* A null frame draws the idle surface. A zero bar height hides the HUD. Video fds
 * remain owned by the caller, and may be released when this call returns. */
int fd_present_draw(void *presenter, const FdDrmFrame *frame, int width, int height,
                    int bar_px, int read_only, int full_range);

void fd_present_close(void *presenter);

#endif
