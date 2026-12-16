#include "present.h"

#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES3/gl3.h>
#include <GLES2/gl2ext.h>
#include <X11/Xlib.h>
#include <drm_fourcc.h>
#include <limits.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wayland-egl.h>

#ifndef DRM_FORMAT_XVYU2101010
#define DRM_FORMAT_XVYU2101010 fourcc_code('X', 'V', '3', '0')
#endif
#define FD_DRM_FORMAT_P410 fourcc_code('P', '4', '1', '0')

typedef struct DisplayLease {
    EGLDisplay display;
    unsigned users;
    struct DisplayLease *next;
} DisplayLease;

typedef struct Presenter {
    DisplayLease *lease;
    EGLContext context;
    EGLSurface surface;
    struct wl_egl_window *wayland_window;
    int width, height, modifiers;
    GLuint vao, hud, planar, external;
    GLint hud_geometry, hud_state, planar_range, planar_layout;
    PFNGLEGLIMAGETARGETTEXTURE2DOESPROC bind_image;
} Presenter;

typedef struct Texture {
    EGLImage image;
    GLuint name;
} Texture;

static pthread_mutex_t display_mutex = PTHREAD_MUTEX_INITIALIZER;
static DisplayLease *displays;

static DisplayLease *acquire_display(EGLDisplay display)
{
    if (display == EGL_NO_DISPLAY)
        return NULL;
    pthread_mutex_lock(&display_mutex);
    DisplayLease *lease = displays;
    while (lease && lease->display != display)
        lease = lease->next;
    if (!lease) {
        lease = calloc(1, sizeof(*lease));
        if (lease && eglInitialize(display, NULL, NULL)) {
            lease->display = display;
            lease->next = displays;
            displays = lease;
        } else {
            free(lease);
            lease = NULL;
        }
    }
    if (lease)
        ++lease->users;
    pthread_mutex_unlock(&display_mutex);
    return lease;
}

static void release_display(DisplayLease *lease)
{
    pthread_mutex_lock(&display_mutex);
    if (--lease->users == 0) {
        DisplayLease **link = &displays;
        while (*link != lease)
            link = &(*link)->next;
        *link = lease->next;
        eglTerminate(lease->display);
        free(lease);
    }
    pthread_mutex_unlock(&display_mutex);
}

static int has_extension(const char *extensions, const char *name)
{
    if (!extensions)
        return 0;
    size_t size = strlen(name);
    const char *match = extensions;
    while ((match = strstr(match, name))) {
        if ((match == extensions || match[-1] == ' ') &&
            (match[size] == ' ' || match[size] == '\0'))
            return 1;
        match += size;
    }
    return 0;
}

static const char vertex_source[] =
    "#version 300 es\n"
    "out vec2 uv;\n"
    "void main() {\n"
    "  vec2 pos = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));\n"
    "  gl_Position = vec4(pos * 2.0 - 1.0, 0.0, 1.0);\n"
    "  uv = vec2(pos.x, 1.0 - pos.y);\n"
    "}\n";

static const char planar_source[] =
    "#version 300 es\n"
    "precision highp float;\n"
    "in vec2 uv;\n"
    "uniform highp sampler2D y_texture, uv_texture;\n"
    "uniform vec4 video_range;\n"
    "uniform int layout_mode;\n"
    "out vec4 output_color;\n"
    "void main() {\n"
    "  vec4 y = texture(y_texture, uv);\n"
    "  vec3 yuv = layout_mode == 2 ? y.grb : vec3(y.r, texture(uv_texture, uv).rg);\n"
    "  if (layout_mode == 1) yuv *= (65535.0 / (64.0 * 1023.0));\n"
    "  float l = (yuv.x - video_range.x) * video_range.z;\n"
    "  vec2 c = (yuv.yz - video_range.y) * video_range.w;\n"
    "  vec3 rgb = vec3(l + 1.5748*c.y, l - 0.187324*c.x - 0.468124*c.y, l + 1.8556*c.x);\n"
    "  output_color = vec4(clamp(rgb, 0.0, 1.0), 1.0);\n"
    "}\n";

static const char external_source[] =
    "#version 300 es\n"
    "#extension GL_OES_EGL_image_external_essl3 : require\n"
    "precision highp float;\n"
    "in vec2 uv;\n"
    "uniform highp samplerExternalOES video;\n"
    "out vec4 output_color;\n"
    "void main() { output_color = vec4(texture(video, uv).rgb, 1.0); }\n";

static const char hud_source[] =
    "#version 300 es\n"
    "precision highp float;\n"
    "uniform vec3 bar_geometry;\n"
    "uniform ivec2 bar_state;\n"
    "out vec4 output_color;\n"
    "float rect(vec2 p, vec2 half_size) {\n"
    "  vec2 d = abs(p) - half_size;\n"
    "  return 1.0 - smoothstep(-0.45, 0.45, max(d.x, d.y));\n"
    "}\n"
    "void main() {\n"
    "  float scale = bar_geometry.z / 38.0;\n"
    "  float x = gl_FragCoord.x / scale;\n"
    "  float y = (bar_geometry.y - gl_FragCoord.y) / scale - 19.0;\n"
    "  float right = (bar_geometry.x - gl_FragCoord.x) / scale;\n"
    "  vec3 color = vec3(0.060, 0.080, 0.112);\n"
    "  if (right < 114.0) color += vec3(0.045);\n"
    "  if (right < 114.0 && mod(right, 38.0) > 37.0) color -= vec3(0.035);\n"
    "  if (y > 18.0) color += vec3(0.07);\n"
    "  float icon = 0.0;\n"
    "  vec3 tint = vec3(0.86, 0.90, 0.97);\n"
    "  if (right < 38.0) {\n"
    "    float t = right - 19.0;\n"
    "    icon = rect(vec2(t + y, t - y), vec2(1.0, 9.0));\n"
    "    icon = max(icon, rect(vec2(t - y, t + y), vec2(1.0, 9.0)));\n"
    "    tint = vec3(0.98, 0.67, 0.65);\n"
    "  } else if (right < 76.0) {\n"
    "    vec2 q = vec2(right - 57.0, y);\n"
    "    icon = rect(q, vec2(7.0, 5.5)) - rect(q, vec2(5.5, 4.0));\n"
    "  } else if (right < 114.0) {\n"
    "    float t = right - 95.0;\n"
    "    vec2 shackle = vec2(t + (bar_state.x != 0 ? 0.0 : 3.0), y + 3.5);\n"
    "    icon = rect(shackle, vec2(4.0, 4.0)) - rect(shackle, vec2(2.5, 2.5));\n"
    "    icon = max(icon, rect(vec2(t, y - 2.0), vec2(6.0, 3.5)));\n"
    "    if (bar_state.x != 0) tint = vec3(0.98, 0.73, 0.32);\n"
    "  } else {\n"
    "    icon = 1.0 - smoothstep(3.2, 4.0, length(vec2(x - 16.0, y)));\n"
    "    tint = bar_state.y != 0 ? vec3(0.39, 0.87, 0.59) : vec3(0.51, 0.59, 0.71);\n"
    "  }\n"
    "  output_color = vec4(mix(color, tint, icon), mix(0.88, 1.0, icon));\n"
    "}\n";

static GLuint compile_shader(GLenum type, const char *source)
{
    GLuint shader = glCreateShader(type);
    if (!shader)
        return 0;
    glShaderSource(shader, 1, &source, NULL);
    glCompileShader(shader);
    GLint ok;
    glGetShaderiv(shader, GL_COMPILE_STATUS, &ok);
    if (!ok) {
        char log[512];
        glGetShaderInfoLog(shader, sizeof(log), NULL, log);
        fprintf(stderr, "FastDesk Linux GLES shader: %s\n", log);
        glDeleteShader(shader);
        return 0;
    }
    return shader;
}

static GLuint make_program(GLuint vertex, const char *fragment_source)
{
    GLuint fragment = compile_shader(GL_FRAGMENT_SHADER, fragment_source);
    if (!fragment)
        return 0;
    GLuint program = glCreateProgram();
    if (!program) {
        glDeleteShader(fragment);
        return 0;
    }
    glAttachShader(program, vertex);
    glAttachShader(program, fragment);
    glLinkProgram(program);
    glDeleteShader(fragment);
    GLint ok = 0;
    glGetProgramiv(program, GL_LINK_STATUS, &ok);
    if (!ok) {
        glDeleteProgram(program);
        return 0;
    }
    return program;
}

static EGLConfig choose_config(EGLDisplay display, VisualID visual)
{
    static const EGLint attributes[] = {
        EGL_SURFACE_TYPE, EGL_WINDOW_BIT,
        EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT,
        EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_NONE
    };
    EGLint count;
    if (!eglChooseConfig(display, attributes, NULL, 0, &count) || count <= 0)
        return NULL;
    EGLConfig *configs = calloc((size_t)count, sizeof(*configs));
    if (!configs)
        return NULL;

    EGLConfig config = NULL;
    if (eglChooseConfig(display, attributes, configs, count, &count)) {
        for (EGLint i = 0; i < count; ++i) {
            EGLint native_visual;
            if (!visual || (eglGetConfigAttrib(display, configs[i], EGL_NATIVE_VISUAL_ID,
                                               &native_visual) && (VisualID)native_visual == visual)) {
                config = configs[i];
                break;
            }
        }
    }
    free(configs);
    return config;
}

void *fd_present_open(void *native_display, uintptr_t native_window, int wayland, int width, int height)
{
    if (!native_display || !native_window || width <= 0 || height <= 0)
        return NULL;
    Presenter *p = calloc(1, sizeof(*p));
    if (!p)
        return NULL;
    p->context = EGL_NO_CONTEXT;
    p->surface = EGL_NO_SURFACE;
    p->width = width;
    p->height = height;

    EGLDisplay display = eglGetPlatformDisplay(wayland ? EGL_PLATFORM_WAYLAND_KHR : EGL_PLATFORM_X11_KHR,
                                               native_display, NULL);
    p->lease = acquire_display(display);
    if (!p->lease || !eglBindAPI(EGL_OPENGL_ES_API))
        goto fail;

    Window x_window = (Window)native_window;
    void *platform_window = &x_window;
    VisualID visual = 0;
    if (wayland) {
        p->wayland_window = wl_egl_window_create((struct wl_surface *)native_window, width, height);
        if (!p->wayland_window)
            goto fail;
        platform_window = p->wayland_window;
    } else {
        XWindowAttributes attributes;
        if (!XGetWindowAttributes(native_display, x_window, &attributes))
            goto fail;
        visual = XVisualIDFromVisual(attributes.visual);
    }
    EGLConfig config = choose_config(display, visual);
    if (!config)
        goto fail;

    const EGLint context_attributes[] = { EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE };
    p->context = eglCreateContext(display, config, EGL_NO_CONTEXT, context_attributes);
    if (p->context == EGL_NO_CONTEXT)
        goto fail;
    p->surface = eglCreatePlatformWindowSurface(display, config, platform_window, NULL);
    if (p->surface == EGL_NO_SURFACE ||
        !eglMakeCurrent(display, p->surface, p->surface, p->context))
        goto fail;

    const char *egl_extensions = eglQueryString(display, EGL_EXTENSIONS);
    const char *gl_extensions = (const char *)glGetString(GL_EXTENSIONS);
    if (has_extension(egl_extensions, "EGL_EXT_image_dma_buf_import")) {
        p->bind_image = (PFNGLEGLIMAGETARGETTEXTURE2DOESPROC)
            eglGetProcAddress("glEGLImageTargetTexture2DOES");
        p->modifiers = has_extension(egl_extensions, "EGL_EXT_image_dma_buf_import_modifiers");
    }
    GLuint vertex = compile_shader(GL_VERTEX_SHADER, vertex_source);
    if (!vertex)
        goto fail;
    p->hud = make_program(vertex, hud_source);
    if (p->bind_image) {
        if (has_extension(gl_extensions, "GL_OES_EGL_image"))
            p->planar = make_program(vertex, planar_source);
        if (has_extension(gl_extensions, "GL_OES_EGL_image_external_essl3"))
            p->external = make_program(vertex, external_source);
    }
    glDeleteShader(vertex);
    if (!p->hud)
        goto fail;

    p->hud_geometry = glGetUniformLocation(p->hud, "bar_geometry");
    p->hud_state = glGetUniformLocation(p->hud, "bar_state");
    if (p->planar) {
        glUseProgram(p->planar);
        glUniform1i(glGetUniformLocation(p->planar, "uv_texture"), 1);
        p->planar_range = glGetUniformLocation(p->planar, "video_range");
        p->planar_layout = glGetUniformLocation(p->planar, "layout_mode");
    }
    glGenVertexArrays(1, &p->vao);
    if (!p->vao || glGetError() != GL_NO_ERROR)
        goto fail;
    eglSwapInterval(display, 0);
    eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
    return p;

fail:
    fd_present_close(p);
    return NULL;
}

void fd_present_close(void *presenter)
{
    Presenter *p = presenter;
    if (!p)
        return;
    if (p->lease) {
        EGLDisplay display = p->lease->display;
        if (eglGetCurrentContext() == p->context && p->context != EGL_NO_CONTEXT)
            eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
        /* Destroying the unshared context also releases its programs and VAO. */
        if (p->context != EGL_NO_CONTEXT)
            eglDestroyContext(display, p->context);
        if (p->surface != EGL_NO_SURFACE)
            eglDestroySurface(display, p->surface);
    }
    if (p->wayland_window)
        wl_egl_window_destroy(p->wayland_window);
    if (p->lease)
        release_display(p->lease);
    free(p);
}

typedef struct VideoTextures {
    Texture planes[2];
    GLenum target;
    int layout;
} VideoTextures;

static void release_video(Presenter *p, VideoTextures *video)
{
    for (int i = 0; i < 2; ++i) {
        glDeleteTextures(1, &video->planes[i].name);
        if (video->planes[i].image != EGL_NO_IMAGE)
            eglDestroyImage(p->lease->display, video->planes[i].image);
    }
    memset(video, 0, sizeof(*video));
}

static int import_texture(Presenter *p, Texture *texture, GLenum target,
                          const FdDrmFrame *frame, int first_plane, int planes,
                          uint32_t format, int width, int height, int full_range)
{
    static const EGLint keys[FD_DRM_MAX_PLANES][5] = {
        { EGL_DMA_BUF_PLANE0_FD_EXT, EGL_DMA_BUF_PLANE0_OFFSET_EXT, EGL_DMA_BUF_PLANE0_PITCH_EXT,
          EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT, EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT },
        { EGL_DMA_BUF_PLANE1_FD_EXT, EGL_DMA_BUF_PLANE1_OFFSET_EXT, EGL_DMA_BUF_PLANE1_PITCH_EXT,
          EGL_DMA_BUF_PLANE1_MODIFIER_LO_EXT, EGL_DMA_BUF_PLANE1_MODIFIER_HI_EXT },
        { EGL_DMA_BUF_PLANE2_FD_EXT, EGL_DMA_BUF_PLANE2_OFFSET_EXT, EGL_DMA_BUF_PLANE2_PITCH_EXT,
          EGL_DMA_BUF_PLANE2_MODIFIER_LO_EXT, EGL_DMA_BUF_PLANE2_MODIFIER_HI_EXT },
        { EGL_DMA_BUF_PLANE3_FD_EXT, EGL_DMA_BUF_PLANE3_OFFSET_EXT, EGL_DMA_BUF_PLANE3_PITCH_EXT,
          EGL_DMA_BUF_PLANE3_MODIFIER_LO_EXT, EGL_DMA_BUF_PLANE3_MODIFIER_HI_EXT },
    };
    EGLAttrib attributes[6 + FD_DRM_MAX_PLANES * 10 + 4 + 1] = {
        EGL_WIDTH, width, EGL_HEIGHT, height, EGL_LINUX_DRM_FOURCC_EXT, (EGLint)format
    };
    unsigned n = 6;
    for (int i = 0; i < planes; ++i) {
        const int j = first_plane + i;
        const uint64_t modifier = frame->modifier[j];
        if ((i >= 3 || (modifier != DRM_FORMAT_MOD_INVALID && modifier != DRM_FORMAT_MOD_LINEAR)) &&
            !p->modifiers)
            return 0;
        attributes[n++] = keys[i][0];
        attributes[n++] = frame->fd[j];
        attributes[n++] = keys[i][1];
        attributes[n++] = (EGLint)frame->offset[j];
        attributes[n++] = keys[i][2];
        attributes[n++] = (EGLint)frame->pitch[j];
        if (p->modifiers && modifier != DRM_FORMAT_MOD_INVALID) {
            attributes[n++] = keys[i][3];
            attributes[n++] = (EGLint)(uint32_t)modifier;
            attributes[n++] = keys[i][4];
            attributes[n++] = (EGLint)(modifier >> 32);
        }
    }
    if (target == GL_TEXTURE_EXTERNAL_OES) {
        attributes[n++] = EGL_YUV_COLOR_SPACE_HINT_EXT;
        attributes[n++] = EGL_ITU_REC709_EXT;
        attributes[n++] = EGL_SAMPLE_RANGE_HINT_EXT;
        attributes[n++] = full_range ? EGL_YUV_FULL_RANGE_EXT : EGL_YUV_NARROW_RANGE_EXT;
    }
    attributes[n] = EGL_NONE;

    /* EGL retains references to the buffers; the caller retains the fds. */
    texture->image = eglCreateImage(p->lease->display, EGL_NO_CONTEXT, EGL_LINUX_DMA_BUF_EXT,
                                    (EGLClientBuffer)NULL, attributes);
    if (texture->image == EGL_NO_IMAGE)
        return 0;
    glGenTextures(1, &texture->name);
    if (!texture->name)
        return 0;
    glBindTexture(target, texture->name);
    p->bind_image(target, (GLeglImageOES)texture->image);
    glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    glTexParameteri(target, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    glTexParameteri(target, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    return glGetError() == GL_NO_ERROR;
}

static void clear_gl_errors(void)
{
    for (int i = 0; i < 8 && glGetError() != GL_NO_ERROR; ++i)
        ;
}

static int import_video(Presenter *p, const FdDrmFrame *frame, int full_range, VideoTextures *video)
{
    const uint32_t format = frame->fourcc;
    const int nv12 = format == DRM_FORMAT_NV12;
    const int p010 = format == DRM_FORMAT_P010;
    const int p410 = format == FD_DRM_FORMAT_P410;
    const int packed = format == DRM_FORMAT_Y410 || format == DRM_FORMAT_XVYU2101010;
    if (!nv12 && !p010 && !p410 && !packed)
        return 0;
    const int base_planes = packed ? 1 : 2;
    if (frame->width <= 0 || frame->height <= 0 ||
        frame->planes < base_planes || frame->planes > FD_DRM_MAX_PLANES)
        return 0;
    int linear = 1;
    int auxiliary = 0;
    for (int i = 0; i < frame->planes; ++i) {
        if (frame->fd[i] < 0 || frame->offset[i] > INT_MAX ||
            !frame->pitch[i] || frame->pitch[i] > INT_MAX)
            return 0;
        linear &= frame->modifier[i] == DRM_FORMAT_MOD_LINEAR;
        auxiliary |= frame->modifier[i] != DRM_FORMAT_MOD_LINEAR &&
                     frame->modifier[i] != DRM_FORMAT_MOD_INVALID;
    }
    if (frame->planes > base_planes && !auxiliary)
        return 0;

    clear_gl_errors();
    glActiveTexture(GL_TEXTURE0);
    if (linear) {
        const int w = frame->width;
        const int h = frame->height;
        const int cw = p410 ? w : w / 2 + w % 2;
        const int ch = p410 ? h : h / 2 + h % 2;
        if (frame->pitch[0] < (uint64_t)w * (packed ? 4 : nv12 ? 1 : 2) ||
            (!packed && frame->pitch[1] < (uint64_t)cw * (nv12 ? 2 : 4)))
            return 0;
        if (p->planar) {
            /* Reinterpret only explicitly linear layouts. Y410/XV30's Cb/Y/Cr
             * occupy the same low-to-high bits as XBGR2101010's R/G/B. */
            const uint32_t first = packed ? DRM_FORMAT_XBGR2101010 : nv12 ? DRM_FORMAT_R8 : DRM_FORMAT_R16;
            const uint32_t second = nv12 ? DRM_FORMAT_GR88 : DRM_FORMAT_GR1616;
            video->target = GL_TEXTURE_2D;
            video->layout = packed ? 2 : nv12 ? 0 : 1;
            if (import_texture(p, &video->planes[0], video->target, frame, 0, 1, first, w, h, full_range) &&
                (packed || import_texture(p, &video->planes[1], video->target, frame, 1, 1,
                                          second, cw, ch, full_range)))
                return 1;
            release_video(p, video);
            /* Errors from a rejected plane view must not poison the external attempt. */
            clear_gl_errors();
        }
    }

    if (p->external) {
        video->target = GL_TEXTURE_EXTERNAL_OES;
        if (import_texture(p, &video->planes[0], video->target, frame, 0, frame->planes,
                           format, frame->width, frame->height, full_range))
            return 1;
        release_video(p, video);
        clear_gl_errors();
    }
    return 0;
}

static int make_current(Presenter *p)
{
    return eglMakeCurrent(p->lease->display, p->surface, p->surface, p->context);
}

static void release_current(Presenter *p)
{
    eglMakeCurrent(p->lease->display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
}

int fd_present_accept(void *presenter, const FdDrmFrame *frame)
{
    Presenter *p = presenter;
    if (!p || !frame || !make_current(p))
        return 0;
    VideoTextures video = { 0 };
    const int supported = import_video(p, frame, frame->full_range, &video);
    release_video(p, &video);
    release_current(p);
    return supported;
}

static void draw_video(Presenter *p, const VideoTextures *video, const FdDrmFrame *frame,
                       int width, int height, int full_range)
{
    int view_width = width;
    int view_height = height;
    if ((int64_t)frame->width * height > (int64_t)frame->height * width)
        view_height = (int)((int64_t)width * frame->height / frame->width);
    else
        view_width = (int)((int64_t)height * frame->width / frame->height);
    if (!view_width)
        view_width = 1;
    if (!view_height)
        view_height = 1;
    glViewport((width - view_width) / 2, (height - view_height) / 2, view_width, view_height);
    glUseProgram(video->target == GL_TEXTURE_EXTERNAL_OES ? p->external : p->planar);
    glActiveTexture(GL_TEXTURE0);
    glBindTexture(video->target, video->planes[0].name);
    if (video->target == GL_TEXTURE_2D) {
        const float depth = frame->fourcc == DRM_FORMAT_NV12 ? 1.0f : 4.0f;
        const float max = depth == 1.0f ? 255.0f : 1023.0f;
        glUniform4f(p->planar_range, full_range ? 0.0f : 16.0f * depth / max,
                    128.0f * depth / max, full_range ? 1.0f : max / (219.0f * depth),
                    full_range ? 1.0f : max / (224.0f * depth));
        glUniform1i(p->planar_layout, video->layout);
        glActiveTexture(GL_TEXTURE1);
        glBindTexture(GL_TEXTURE_2D, video->layout == 2 ? video->planes[0].name : video->planes[1].name);
    }
    glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    /* Keep the decoder's frame and EGL image alive until sampling has completed. */
    glFinish();
}

int fd_present_draw(void *presenter, const FdDrmFrame *frame, int width, int height,
                    int bar_px, int read_only, int full_range)
{
    Presenter *p = presenter;
    if (!p || width <= 0 || height <= 0 || bar_px < 0)
        return -1;
    if (width != p->width || height != p->height) {
        if (p->wayland_window)
            wl_egl_window_resize(p->wayland_window, width, height, 0, 0);
        p->width = width;
        p->height = height;
    }
    if (!make_current(p))
        return -1;

    VideoTextures video = { 0 };
    const int imported = frame && import_video(p, frame, full_range, &video);
    int result = frame && !imported ? -1 : 0;
    glBindVertexArray(p->vao);
    glClearColor(0.0f, 0.0f, 0.0f, 1.0f);
    glClear(GL_COLOR_BUFFER_BIT);
    if (imported) {
        draw_video(p, &video, frame, width, height, full_range);
        if (glGetError() != GL_NO_ERROR) {
            glClear(GL_COLOR_BUFFER_BIT);
            result = -1;
        }
        release_video(p, &video);
    }

    if (bar_px) {
        const int visible_height = bar_px < height ? bar_px : height;
        glViewport(0, height - visible_height, width, visible_height);
        glEnable(GL_BLEND);
        glBlendFuncSeparate(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA, GL_ZERO, GL_ONE);
        glUseProgram(p->hud);
        glUniform3f(p->hud_geometry, (float)width, (float)height, (float)bar_px);
        glUniform2i(p->hud_state, !!read_only, imported && result == 0);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glDisable(GL_BLEND);
    }
    if (glGetError() != GL_NO_ERROR)
        result = -1;
    if (!eglSwapBuffers(p->lease->display, p->surface))
        result = -1;
    release_current(p);
    return result;
}
