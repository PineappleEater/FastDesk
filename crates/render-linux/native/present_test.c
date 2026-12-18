/* Headless CI regression. Run inside a private Xvfb display only. */
#include "present.h"
#include <X11/Xlib.h>
#include <assert.h>
#include <stdio.h>

int main(void)
{
    Display *display = XOpenDisplay(NULL);
    assert(display);
    Window windows[2];
    void *presenters[2];
    for (int i = 0; i < 2; i++) {
        windows[i] = XCreateSimpleWindow(display, DefaultRootWindow(display), 0, 0, 800, 480, 0, 0, 0);
        XMapWindow(display, windows[i]);
        XSync(display, False);
        presenters[i] = fd_present_open(display, windows[i], 0, 800, 480);
        assert(presenters[i]);
        assert(!fd_present_draw(presenters[i], NULL, 800, 480, i ? 57 : 38, i, 1));
        FdDrmFrame bad = {.width = 42, .height = 32, .fd = {-1}};
        assert(!fd_present_accept(presenters[i], &bad));
    }
    /* Destroying one window must leave the other's display and context usable. */
    for (int i = 0; i < 2; i++) {
        assert(!fd_present_draw(presenters[i], NULL, 800, 480, 0, 0, 0));
        fd_present_close(presenters[i]);
        XDestroyWindow(display, windows[i]);
    }
    XCloseDisplay(display);
    puts("X11/EGL primary and auxiliary windows, HUD, bad import and teardown passed");
    return 0;
}
