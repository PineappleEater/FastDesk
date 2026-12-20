#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import "stream_glass.h"

@interface GlassTest : NSObject <WKScriptMessageHandlerWithReply>
@property(nonatomic,strong) FDOrbSurfaces *surfaces;
@property(nonatomic,strong) NSWindow *child;
@property(nonatomic) unsigned mask;
@end
@implementation GlassTest
- (void)userContentController:(WKUserContentController *)u didReceiveScriptMessage:(WKScriptMessage *)m replyHandler:(void (^)(id,NSString *))reply {
    FDOrbRect rows[5]={0};
    NSArray *a=m.body[@"rects"];
    for(int i=0;i<5;i++) {
        NSArray *b=a[i];
        rows[i]=(FDOrbRect){[b[0] doubleValue],[b[1] doubleValue],[b[2] doubleValue],[b[3] doubleValue],[b[4] doubleValue]};
    }
    self.mask=[self.surfaces updateRects:rows viewportWidth:[m.body[@"width"] doubleValue] orbWindow:self.child];
    NSLog(@"plates %@ mask %u",a,self.mask);
    reply(@(self.mask),nil);
}
@end

static void pump(double seconds) {
    NSDate *end=[NSDate dateWithTimeIntervalSinceNow:seconds];
    while (end.timeIntervalSinceNow>0) {
        NSEvent *ev=[NSApp nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate dateWithTimeIntervalSinceNow:0.02] inMode:NSDefaultRunLoopMode dequeue:YES];
        if(ev) [NSApp sendEvent:ev];
        [NSApp updateWindows];
    }
}
static void snap(NSWindow *w,NSString *name) {
    NSRect rect=w.frame;
    NSString *bounds=[NSString stringWithFormat:@"-R%.0f,%.0f,%.0f,%.0f",rect.origin.x,NSMaxY(NSScreen.screens.firstObject.frame)-NSMaxY(rect),NSWidth(rect),NSHeight(rect)];
    NSTask *task=[NSTask new];
    task.launchPath=@"/usr/sbin/screencapture";
    task.arguments=@[@"-x",bounds,[NSString stringWithFormat:@"shots/%@.png",name]];
    [task launch];
    [task waitUntilExit];
}
int main(void) {
 @autoreleasepool {
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    [NSApp finishLaunching];
    NSLog(@"Display accessibility reduce transparency %d contrast %d", NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceTransparency, NSWorkspace.sharedWorkspace.accessibilityDisplayShouldIncreaseContrast);
    NSRect rect=NSMakeRect(0,0,1060,650);
    GlassTest *test=[GlassTest new];
    NSWindow *parent=[[NSWindow alloc] initWithContentRect:rect styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    [parent center];
    parent.contentView.wantsLayer=YES;
    NSImageView *desk=[[NSImageView alloc] initWithFrame:rect];
    desk.imageScaling=NSImageScaleAxesIndependently;
    [parent.contentView addSubview:desk];
    FDStreamBackdrop *hud=[[FDStreamBackdrop alloc]initWithFrame:NSMakeRect(18,22,216,56) radius:12 material:NSVisualEffectMaterialHUDWindow];
    [parent.contentView addSubview:hud];
    NSTextField *stats=[NSTextField labelWithString:@"  Studio-PC   ·   HEVC  4:4:4\n  2560 × 1600    120 fps   5 ms"];
    stats.frame=NSMakeRect(8,8,200,40);stats.textColor=NSColor.whiteColor;[hud addSubview:stats];
    test.surfaces=[[FDOrbSurfaces alloc]initWithFrame:rect];
    [parent.contentView addSubview:test.surfaces];
    test.child=[[NSWindow alloc] initWithContentRect:parent.frame styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    test.child.opaque=NO;test.child.hasShadow=NO;test.child.backgroundColor=NSColor.clearColor;
    WKWebViewConfiguration *cfg=[WKWebViewConfiguration new];
    [cfg.userContentController addScriptMessageHandlerWithReply:test contentWorld:WKContentWorld.pageWorld name:@"glass"];
    NSString *script=[NSString stringWithContentsOfFile:@"mac-review.js" encoding:NSUTF8StringEncoding error:nil];
    [cfg.userContentController addUserScript:[[WKUserScript alloc]initWithSource:script injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:YES]];
    WKWebView *web=[[WKWebView alloc]initWithFrame:rect configuration:cfg];
    [web setValue:@NO forKey:@"drawsBackground"];
    [test.child.contentView addSubview:web];
    [parent addChildWindow:test.child ordered:NSWindowAbove];
    [parent orderFrontRegardless];
    [test.child orderFrontRegardless];
    pump(1);
    for(NSString *theme in @[@"light",@"dark"]) {
        BOOL dark=[theme isEqual:@"dark"];
        parent.appearance=[NSAppearance appearanceNamed:dark?NSAppearanceNameDarkAqua:NSAppearanceNameAqua];
        desk.image=[[NSImage alloc]initWithContentsOfFile:dark?@"web/site/public/wallpapers/win-studio.jpg":@"web/site/public/wallpapers/mac-alpine.jpg"];
        NSString *url=[NSString stringWithFormat:@"http://127.0.0.1:8897/?theme=%@&orb=1#/orb",theme];
        [web loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:url]]];
        pump(4);
        snap(parent,[theme stringByAppendingString:@"-bar"]);
        [web evaluateJavaScript:@"document.querySelector('.topbar-cc-btn').click()" completionHandler:nil];
        pump(1);
        [web evaluateJavaScript:@"document.querySelectorAll('.cc-menu .cc-item')[2].click()" completionHandler:nil];
        pump(1);
        snap(parent,theme);
        for(NSView *p in test.surfaces.subviews) {
            NSView *effect=p.subviews.firstObject;
            NSLog(@"backdrop %@ hidden=%d",effect,effect.hidden);
            if(![effect isKindOfClass:NSGlassEffectView.class]) return 7;
        }
        [web evaluateJavaScript:@"[document.body.innerText,document.querySelectorAll('[data-native-glass]').length]" completionHandler:^(id x,NSError *e){NSLog(@"DOM %@ %@",x,e);}];
        pump(0.5);
        if(test.mask!=7 || [test.surfaces hitTest:NSMakePoint(550,620)] || [hud hitTest:NSMakePoint(45,40)]) return 5;
        [web evaluateJavaScript:@"document.querySelector('.cc-backdrop').click()" completionHandler:nil];
        pump(1);
        if(test.mask!=1) return 6;
        FDOrbRect sample[5]={ {50,8,840,38,18}, {700,56,220,360,16}, {435,64,250,400,16}, {340,54,200,26,6}, {230,68,320,56,6} };
        if([test.surfaces updateRects:sample viewportWidth:1060 orbWindow:test.child]!=31) return 8;
        sample[2].height=750;
        if([test.surfaces updateRects:sample viewportWidth:1060 orbWindow:test.child]!=27) return 9;
        memset(sample,0,sizeof sample);
        if([test.surfaces updateRects:sample viewportWidth:1060 orbWindow:test.child]!=0 || !test.surfaces.hidden) return 10;
    }
    [parent removeChildWindow:test.child];
    [test.child orderOut:nil];[parent orderOut:nil];
 }
 return 0;
}
