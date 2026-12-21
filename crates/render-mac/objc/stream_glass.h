#import <AppKit/AppKit.h>

// Visual-only. The video view and the separate WebView keep their input paths.
@interface FDStreamBackdrop : NSView
- (instancetype)initWithFrame:(NSRect)frame radius:(CGFloat)radius material:(NSVisualEffectMaterial)material;
@property(nonatomic) CGFloat radius;
@end

enum { FDOrbSurfaceCount = 5 };
typedef struct {
    double left, top, width, height, radius;
} FDOrbRect;

// The transparent child window contains the controls. Draw their backdrops
// over the actual video, in the parent window's coordinate space.
@interface FDOrbSurfaces : NSView
- (void)clipToOrbWindow:(NSWindow *)orb;
- (uint32_t)updateRects:(const FDOrbRect *)rects
          viewportWidth:(CGFloat)viewportWidth
              orbWindow:(NSWindow *)orb;
@end

// Sidebar, header, route picker, then up to six independent toolbar buttons.
enum { FDConsoleSurfaceCount = 9 };
uint32_t fastdesk_mac_set_console_glass(void *webview, const FDOrbRect *rects, double width);
