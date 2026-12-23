#define GL_SILENCE_DEPRECATION
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <QuartzCore/QuartzCore.h>
#import <OpenGL/OpenGL.h>
#import <OpenGL/gl3.h>
#import <CoreAudio/CoreAudio.h>
#import <AudioToolbox/AudioToolbox.h>
#import <VideoToolbox/VideoToolbox.h>
#import <CoreMedia/CoreMedia.h>
#import <Vision/Vision.h>
#import <Security/Security.h>
#import <IOKit/pwr_mgt/IOPMLib.h>
#import <MediaPlayer/MediaPlayer.h>
#import <Foundation/Foundation.h>
#include <mach/mach_time.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>

// ABI-matched subset of <mpv/render.h> and <mpv/render_gl.h> for vo=libmpv rendering.
typedef struct {
    int type;
    void *data;
} lumen_mpv_render_param;

typedef struct {
    void *(*get_proc_address)(void *ctx, const char *name);
    void *get_proc_address_ctx;
} lumen_mpv_opengl_init_params;

typedef struct {
    int fbo;
    int w;
    int h;
    int internal_format;
} lumen_mpv_opengl_fbo;

typedef void (*lumen_mpv_render_update_fn)(void *cb_ctx);

typedef struct {
    int (*create)(void **res, void *mpv, lumen_mpv_render_param *params);
    void (*set_update_callback)(void *ctx, lumen_mpv_render_update_fn cb, void *cb_ctx);
    uint64_t (*update)(void *ctx);
    int (*render)(void *ctx, lumen_mpv_render_param *params);
    void (*report_swap)(void *ctx);
    void (*free_ctx)(void *ctx);
} lumen_mpv_render_api;

enum {
    LUMEN_MPV_RENDER_PARAM_INVALID = 0,
    LUMEN_MPV_RENDER_PARAM_API_TYPE = 1,
    LUMEN_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS = 2,
    LUMEN_MPV_RENDER_PARAM_OPENGL_FBO = 3,
    LUMEN_MPV_RENDER_PARAM_FLIP_Y = 4,
    LUMEN_MPV_RENDER_PARAM_ADVANCED_CONTROL = 10,
    LUMEN_MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME = 12,
};

#define LUMEN_MPV_RENDER_UPDATE_FRAME ((uint64_t)1)
#define LUMEN_IDLE_SLEEP_NS ((uint64_t)1500000000ULL)

static uint64_t lumen_monotonic_ns(void) {
    static mach_timebase_info_data_t tb = {0, 0};
    if (tb.denom == 0) {
        mach_timebase_info(&tb);
    }
    return (mach_absolute_time() * (uint64_t)tb.numer) / (uint64_t)tb.denom;
}

static void *lumen_gl_get_proc_address(void *ctx, const char *name) {
    (void)ctx;
    CFBundleRef bundle = CFBundleGetBundleWithIdentifier(CFSTR("com.apple.opengl"));
    if (!bundle) return NULL;
    CFStringRef sym = CFStringCreateWithCString(kCFAllocatorDefault, name, kCFStringEncodingASCII);
    if (!sym) return NULL;
    void *ptr = CFBundleGetFunctionPointerForName(bundle, sym);
    CFRelease(sym);
    return ptr;
}

@interface LumenVideoGLLayer : CAOpenGLLayer {
    @public
    pthread_mutex_t _renderLock;
    void *_mpvRenderCtx;
    lumen_mpv_render_api _api;
    CGLPixelFormatObj _ownedPixelFormat;
    CGLContextObj _ownedContext;
    // Race-free update signaling: never latched across CoreAnimation commits.
    _Atomic BOOL _updatePending;
    _Atomic BOOL _wakeScheduled;
    _Atomic BOOL _sleepScheduled;
    _Atomic BOOL _isAsync;
    _Atomic BOOL _forceRedraw;
    _Atomic BOOL _detached;
    _Atomic uint64_t _lastUpdateNs;
    _Atomic int _cachedW;
    _Atomic int _cachedH;
    // Guarded by _renderLock (only accessed in canDraw/draw/detach).
    BOOL _frameReady;
}
- (void)requestRedraw;
- (void)updateDrawableSizeWithBounds:(CGRect)bounds scale:(CGFloat)scale;
- (void)detachRenderer;
@end

static void lumen_mpv_on_update(void *cb_ctx) {
    LumenVideoGLLayer *layer = (__bridge LumenVideoGLLayer *)cb_ctx;
    if (layer) {
        [layer requestRedraw];
    }
}

@implementation LumenVideoGLLayer

- (instancetype)init {
    self = [super init];
    if (self) {
        pthread_mutex_init(&_renderLock, NULL);
        self.opaque = YES;
        self.asynchronous = NO;
        self.backgroundColor = CGColorGetConstantColor(kCGColorBlack);
        self.autoresizingMask = kCALayerWidthSizable | kCALayerHeightSizable;
        CGFloat scale = NSScreen.mainScreen ? NSScreen.mainScreen.backingScaleFactor : 2.0;
        self.contentsScale = scale > 0.0 ? scale : 2.0;
        atomic_init(&_updatePending, NO);
        atomic_init(&_wakeScheduled, NO);
        atomic_init(&_sleepScheduled, NO);
        atomic_init(&_isAsync, NO);
        atomic_init(&_forceRedraw, NO);
        atomic_init(&_detached, NO);
        atomic_init(&_lastUpdateNs, 0);
        atomic_init(&_cachedW, 0);
        atomic_init(&_cachedH, 0);
        _frameReady = NO;
    }
    return self;
}

- (void)updateDrawableSizeWithBounds:(CGRect)bounds scale:(CGFloat)scale {
    if (!isfinite(bounds.size.width) || !isfinite(bounds.size.height) ||
        bounds.size.width <= 0.0 || bounds.size.height <= 0.0) {
        return;
    }
    CGFloat effectiveScale = (isfinite(scale) && scale > 0.0) ? scale : 2.0;
    int w = (int)lrint(bounds.size.width * effectiveScale);
    int h = (int)lrint(bounds.size.height * effectiveScale);
    if (w > 0 && h > 0) {
        atomic_store_explicit(&_cachedW, w, memory_order_release);
        atomic_store_explicit(&_cachedH, h, memory_order_release);
        atomic_store_explicit(&_forceRedraw, YES, memory_order_release);
        [self requestRedraw];
    }
}

- (CGLPixelFormatObj)copyCGLPixelFormatForDisplayMask:(uint32_t)mask {
    (void)mask;
    if (_ownedPixelFormat) {
        return CGLRetainPixelFormat(_ownedPixelFormat);
    }
    CGLPixelFormatAttribute attrs[] = {
        kCGLPFAAccelerated,
        kCGLPFADoubleBuffer,
        kCGLPFAColorSize, (CGLPixelFormatAttribute)24,
        kCGLPFAAlphaSize, (CGLPixelFormatAttribute)8,
        kCGLPFAOpenGLProfile, (CGLPixelFormatAttribute)kCGLOGLPVersion_3_2_Core,
        kCGLPFAAllowOfflineRenderers,
        (CGLPixelFormatAttribute)0
    };
    CGLPixelFormatObj pf = NULL;
    GLint npix = 0;
    CGLError err = CGLChoosePixelFormat(attrs, &pf, &npix);
    if (err != kCGLNoError || !pf) {
        CGLPixelFormatAttribute fallback[] = {
            kCGLPFADoubleBuffer,
            kCGLPFAOpenGLProfile, (CGLPixelFormatAttribute)kCGLOGLPVersion_3_2_Core,
            (CGLPixelFormatAttribute)0
        };
        CGLChoosePixelFormat(fallback, &pf, &npix);
    }
    if (pf) {
        _ownedPixelFormat = CGLRetainPixelFormat(pf);
    }
    return pf;
}

- (CGLContextObj)copyCGLContextForPixelFormat:(CGLPixelFormatObj)pixelFormat {
    if (_ownedContext) {
        return CGLRetainContext(_ownedContext);
    }
    CGLContextObj ctx = NULL;
    if (CGLCreateContext(pixelFormat, NULL, &ctx) == kCGLNoError && ctx) {
        // CAOpenGLLayer is already vsync-paced by CoreAnimation; swap interval 1 double-waits
        // and stalls frame delivery during seeks and on ProMotion displays.
        GLint swap = 0;
        CGLSetParameter(ctx, kCGLCPSwapInterval, &swap);
        _ownedContext = CGLRetainContext(ctx);
    }
    return ctx;
}

- (void)requestRedraw {
    if (atomic_load_explicit(&_detached, memory_order_acquire)) return;
    atomic_store_explicit(&_updatePending, YES, memory_order_release);
    atomic_store_explicit(&_lastUpdateNs, lumen_monotonic_ns(), memory_order_release);

    // Always clear _wakeScheduled inside the main-queue block (NOT drawInCGLContext:)
    // so a dropped/coalesced setNeedsDisplay can never latch the layer permanently.
    if (!atomic_exchange_explicit(&_wakeScheduled, YES, memory_order_acq_rel)) {
        __weak LumenVideoGLLayer *weakSelf = self;
        dispatch_async(dispatch_get_main_queue(), ^{
            LumenVideoGLLayer *strong = weakSelf;
            if (!strong) return;
            atomic_store_explicit(&strong->_wakeScheduled, NO, memory_order_release);
            if (atomic_load_explicit(&strong->_detached, memory_order_acquire)) return;

            // Keep async CVDisplayLink-backed polling active during playback & seeking so
            // frames never stall even if AppKit coalesces setNeedsDisplay commits.
            if (!strong.asynchronous) {
                strong.asynchronous = YES;
                atomic_store_explicit(&strong->_isAsync, YES, memory_order_release);
            }
            [strong setNeedsDisplay];
        });
    }
}

- (void)scheduleIdleSleepIfNeeded {
    if (!atomic_load_explicit(&_isAsync, memory_order_acquire)) return;
    uint64_t now = lumen_monotonic_ns();
    uint64_t last = atomic_load_explicit(&_lastUpdateNs, memory_order_acquire);
    if (last == 0 || now <= last || (now - last) < LUMEN_IDLE_SLEEP_NS) return;

    if (!atomic_exchange_explicit(&_sleepScheduled, YES, memory_order_acq_rel)) {
        __weak LumenVideoGLLayer *weakSelf = self;
        dispatch_async(dispatch_get_main_queue(), ^{
            LumenVideoGLLayer *strong = weakSelf;
            if (!strong) return;
            atomic_store_explicit(&strong->_sleepScheduled, NO, memory_order_release);
            if (atomic_load_explicit(&strong->_detached, memory_order_acquire)) return;

            uint64_t curNow = lumen_monotonic_ns();
            uint64_t curLast = atomic_load_explicit(&strong->_lastUpdateNs, memory_order_acquire);
            BOOL pending = atomic_load_explicit(&strong->_updatePending, memory_order_acquire);
            if (!pending && curNow > curLast && (curNow - curLast) >= LUMEN_IDLE_SLEEP_NS) {
                strong.asynchronous = NO;
                atomic_store_explicit(&strong->_isAsync, NO, memory_order_release);
            }
        });
    }
}

- (BOOL)canDrawInCGLContext:(CGLContextObj)ctx
                pixelFormat:(CGLPixelFormatObj)pf
               forLayerTime:(CFTimeInterval)t
                displayTime:(const CVTimeStamp *)ts {
    (void)ctx; (void)pf; (void)t; (void)ts;
    if (atomic_load_explicit(&_detached, memory_order_acquire)) return NO;

    pthread_mutex_lock(&_renderLock);
    if (!_mpvRenderCtx) {
        pthread_mutex_unlock(&_renderLock);
        return NO;
    }

    if (atomic_exchange_explicit(&_forceRedraw, NO, memory_order_acq_rel)) {
        _frameReady = YES;
        pthread_mutex_unlock(&_renderLock);
        return YES;
    }

    BOOL hasUpdate = atomic_exchange_explicit(&_updatePending, NO, memory_order_acq_rel);
    if (hasUpdate && _api.update) {
        uint64_t flags = _api.update(_mpvRenderCtx);
        if ((flags & LUMEN_MPV_RENDER_UPDATE_FRAME) != 0) {
            _frameReady = YES;
            atomic_store_explicit(&_lastUpdateNs, lumen_monotonic_ns(), memory_order_release);
        }
    }

    BOOL ready = _frameReady;
    pthread_mutex_unlock(&_renderLock);

    if (!ready) {
        [self scheduleIdleSleepIfNeeded];
    }
    return ready;
}

- (void)drawInCGLContext:(CGLContextObj)ctx
             pixelFormat:(CGLPixelFormatObj)pf
            forLayerTime:(CFTimeInterval)t
             displayTime:(const CVTimeStamp *)ts {
    (void)ctx; (void)pf; (void)t; (void)ts;
    pthread_mutex_lock(&_renderLock);

    if (atomic_load_explicit(&_detached, memory_order_acquire) || !_mpvRenderCtx) {
        glClearColor(0.0f, 0.0f, 0.0f, 1.0f);
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
        pthread_mutex_unlock(&_renderLock);
        return;
    }

    // Drain any update raised between canDrawInCGLContext: and drawInCGLContext:.
    if (atomic_exchange_explicit(&_updatePending, NO, memory_order_acq_rel) && _api.update) {
        _api.update(_mpvRenderCtx);
    }
    _frameReady = NO;

    GLint fbo = 0;
    glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &fbo);
    GLint vp[4] = {0, 0, 0, 0};
    glGetIntegerv(GL_VIEWPORT, vp);
    int w = vp[2] > 0 ? vp[2] : atomic_load_explicit(&_cachedW, memory_order_acquire);
    int h = vp[3] > 0 ? vp[3] : atomic_load_explicit(&_cachedH, memory_order_acquire);
    if (w <= 0 || h <= 0) {
        glFlush();
        pthread_mutex_unlock(&_renderLock);
        return;
    }

    lumen_mpv_opengl_fbo m_fbo = { .fbo = (int)fbo, .w = w, .h = h, .internal_format = 0 };
    int flip_y = 1;
    int block_time = 0;
    lumen_mpv_render_param params[] = {
        { .type = LUMEN_MPV_RENDER_PARAM_OPENGL_FBO, .data = &m_fbo },
        { .type = LUMEN_MPV_RENDER_PARAM_FLIP_Y, .data = &flip_y },
        { .type = LUMEN_MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME, .data = &block_time },
        { .type = LUMEN_MPV_RENDER_PARAM_INVALID, .data = NULL },
    };

    _api.render(_mpvRenderCtx, params);
    glFlush();
    if (_api.report_swap) {
        _api.report_swap(_mpvRenderCtx);
    }

    pthread_mutex_unlock(&_renderLock);
}

- (void)detachRenderer {
    BOOL already = atomic_exchange_explicit(&_detached, YES, memory_order_acq_rel);
    if (already) return;

    pthread_mutex_lock(&_renderLock);
    void *rctx = _mpvRenderCtx;
    _mpvRenderCtx = NULL;
    _frameReady = NO;
    if (rctx) {
        if (_api.set_update_callback) {
            _api.set_update_callback(rctx, NULL, NULL);
        }
        if (_ownedContext) {
            CGLContextObj prev = CGLGetCurrentContext();
            CGLLockContext(_ownedContext);
            CGLSetCurrentContext(_ownedContext);
            if (_api.free_ctx) {
                _api.free_ctx(rctx);
            }
            CGLSetCurrentContext(prev);
            CGLUnlockContext(_ownedContext);
        } else if (_api.free_ctx) {
            _api.free_ctx(rctx);
        }
    }
    pthread_mutex_unlock(&_renderLock);

    atomic_store_explicit(&_isAsync, NO, memory_order_release);
    if ([NSThread isMainThread]) {
        self.asynchronous = NO;
    } else {
        dispatch_async(dispatch_get_main_queue(), ^{
            self.asynchronous = NO;
        });
    }
}

- (void)dealloc {
    [self detachRenderer];
    pthread_mutex_destroy(&_renderLock);
    if (_ownedContext) {
        CGLReleaseContext(_ownedContext);
        _ownedContext = NULL;
    }
    if (_ownedPixelFormat) {
        CGLReleasePixelFormat(_ownedPixelFormat);
        _ownedPixelFormat = NULL;
    }
}

@end

// Dedicated CAOpenGLLayer-backed NSView injected directly beneath WKWebView.
@interface LumenVideoView : NSView
@property (nonatomic, strong) LumenVideoGLLayer *videoLayer;
@end

@implementation LumenVideoView

- (instancetype)initWithFrame:(NSRect)frameRect {
    self = [super initWithFrame:frameRect];
    if (self) {
        self.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        LumenVideoGLLayer *glLayer = [[LumenVideoGLLayer alloc] init];
        glLayer.frame = self.bounds;
        [glLayer updateDrawableSizeWithBounds:self.bounds scale:glLayer.contentsScale];
        // Per AppKit docs, assign layer BEFORE wantsLayer = YES for a layer-hosting view.
        self.layer = glLayer;
        self.wantsLayer = YES;
        _videoLayer = glLayer;
    }
    return self;
}

- (void)setFrameSize:(NSSize)newSize {
    [super setFrameSize:newSize];
    if (_videoLayer && isfinite(self.bounds.size.width) && isfinite(self.bounds.size.height) &&
        self.bounds.size.width > 0.0 && self.bounds.size.height > 0.0) {
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        _videoLayer.frame = self.bounds;
        [CATransaction commit];
        [_videoLayer updateDrawableSizeWithBounds:self.bounds scale:_videoLayer.contentsScale];
    }
}

- (void)viewDidChangeBackingProperties {
    [super viewDidChangeBackingProperties];
    if (self.window && _videoLayer) {
        CGFloat scale = self.window.backingScaleFactor;
        CGFloat eff = scale > 0.0 ? scale : 2.0;
        _videoLayer.contentsScale = eff;
        [_videoLayer updateDrawableSizeWithBounds:self.bounds scale:eff];
    }
}

// Keep all pointer events hitting the transparent WKWebView overlay above.
- (NSView *)hitTest:(NSPoint)point {
    (void)point;
    return nil;
}

@end

static NSView *find_wkwebview(NSView *root) {
    if (!root) return nil;
    NSString *clsName = NSStringFromClass([root class]);
    if ([clsName containsString:@"WKWebView"] || [clsName containsString:@"WryWebView"]) {
        if ([root respondsToSelector:NSSelectorFromString(@"drawsBackground")] ||
            [clsName isEqualToString:@"WryWebView"] ||
            [clsName isEqualToString:@"WKWebView"]) {
            return root;
        }
    }
    for (NSView *sub in root.subviews) {
        NSView *found = find_wkwebview(sub);
        if (found) return found;
    }
    return nil;
}

typedef void (*lumen_fullscreen_cb)(int is_fullscreen);

static const void *kLumenWindowObserverKey = &kLumenWindowObserverKey;
static lumen_fullscreen_cb g_fullscreen_cb = NULL;

@interface LumenWindowObserver : NSObject
@property (nonatomic, weak) NSWindow *window;
@property (nonatomic, strong) NSWindow *videoChildWindow;
@property (nonatomic, weak) LumenVideoView *videoView;
@property (nonatomic, assign) BOOL childObserversInstalled;
@property (nonatomic, assign) BOOL inFullScreenTransition;
@property (nonatomic, assign) BOOL pipEnabled;
@property (nonatomic, assign) BOOL hasSavedFrame;
@property (nonatomic, assign) NSRect savedNormalFrame;
@property (nonatomic, assign) NSSize savedMinSize;
- (instancetype)initWithWindow:(NSWindow *)window;
- (void)attachVideoChildWindow:(NSWindow *)childWindow videoView:(LumenVideoView *)videoView;
- (void)syncChildWindowFrame;
- (void)refreshVideoLayer;
@end

static void lumen_sync_child_window_attributes(NSWindow *window, NSWindow *child) {
    if (!window || !child) return;
    child.level = window.level;
    NSWindowCollectionBehavior behavior = window.collectionBehavior;
    behavior &= ~NSWindowCollectionBehaviorFullScreenPrimary;
    behavior &= ~NSWindowCollectionBehaviorMoveToActiveSpace;
    // Child windows travel with their parent; mark Auxiliary so it remains visible
    // alongside the parent inside native fullscreen Spaces as well.
    behavior |= NSWindowCollectionBehaviorFullScreenAuxiliary;
    child.collectionBehavior = behavior;
}

@implementation LumenWindowObserver

- (instancetype)initWithWindow:(NSWindow *)window {
    self = [super init];
    if (self) {
        _window = window;
        _childObserversInstalled = NO;
        _inFullScreenTransition = NO;
        _pipEnabled = NO;
        _hasSavedFrame = NO;
        _savedNormalFrame = window.frame;
        _savedMinSize = window.minSize;

        NSNotificationCenter *nc = NSNotificationCenter.defaultCenter;
        [nc addObserver:self selector:@selector(onWillEnterFS:) name:NSWindowWillEnterFullScreenNotification object:window];
        [nc addObserver:self selector:@selector(onDidEnterFS:) name:NSWindowDidEnterFullScreenNotification object:window];
        [nc addObserver:self selector:@selector(onWillExitFS:) name:NSWindowWillExitFullScreenNotification object:window];
        [nc addObserver:self selector:@selector(onDidExitFS:) name:NSWindowDidExitFullScreenNotification object:window];
        [nc addObserver:self selector:@selector(onDidResignKey:) name:NSWindowDidResignKeyNotification object:window];
    }
    return self;
}

- (void)dealloc {
    [NSNotificationCenter.defaultCenter removeObserver:self];
}

- (void)attachVideoChildWindow:(NSWindow *)childWindow videoView:(LumenVideoView *)videoView {
    NSWindow *win = _window;
    _videoChildWindow = childWindow;
    _videoView = videoView;
    if (win && childWindow && !_childObserversInstalled) {
        NSNotificationCenter *nc = NSNotificationCenter.defaultCenter;
        [nc addObserver:self selector:@selector(onWindowDidResize:) name:NSWindowDidResizeNotification object:win];
        [nc addObserver:self selector:@selector(onWindowDidMove:) name:NSWindowDidMoveNotification object:win];
        [nc addObserver:self selector:@selector(onWindowWillClose:) name:NSWindowWillCloseNotification object:win];
        _childObserversInstalled = YES;
    }
    [self syncChildWindowFrame];
}

- (void)syncChildWindowFrame {
    NSWindow *win = _window;
    NSWindow *child = _videoChildWindow;
    if (!win || !child || !win.contentView) return;

    NSRect contentBounds = win.contentView.bounds;
    if (!isfinite(contentBounds.origin.x) || !isfinite(contentBounds.origin.y) ||
        !isfinite(contentBounds.size.width) || !isfinite(contentBounds.size.height) ||
        contentBounds.size.width <= 0.0 || contentBounds.size.height <= 0.0) {
        return;
    }

    NSRect screenRect = [win convertRectToScreen:contentBounds];
    if (!isfinite(screenRect.origin.x) || !isfinite(screenRect.origin.y) ||
        !isfinite(screenRect.size.width) || !isfinite(screenRect.size.height) ||
        screenRect.size.width <= 0.0 || screenRect.size.height <= 0.0) {
        return;
    }

    if (!NSEqualRects(child.frame, screenRect)) {
        [child setFrame:screenRect display:YES];
    }

    LumenVideoView *vv = _videoView;
    if (vv && vv.videoLayer) {
        CGFloat scale = win.backingScaleFactor > 0.0 ? win.backingScaleFactor : 2.0;
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        vv.videoLayer.frame = vv.bounds;
        vv.videoLayer.contentsScale = scale;
        [vv.videoLayer updateDrawableSizeWithBounds:vv.bounds scale:scale];
        [CATransaction commit];
    }
}

- (void)refreshVideoLayer {
    if (_videoChildWindow) {
        [self syncChildWindowFrame];
        return;
    }
    NSWindow *win = _window;
    if (!win || !win.contentView) return;
    for (NSView *sub in win.contentView.subviews) {
        if ([sub isKindOfClass:[LumenVideoView class]]) {
            LumenVideoView *vv = (LumenVideoView *)sub;
            [CATransaction begin];
            [CATransaction setDisableActions:YES];
            vv.frame = win.contentView.bounds;
            if (vv.videoLayer) {
                vv.videoLayer.frame = vv.bounds;
                CGFloat scale = win.backingScaleFactor > 0.0 ? win.backingScaleFactor : 2.0;
                vv.videoLayer.contentsScale = scale;
                [vv.videoLayer updateDrawableSizeWithBounds:vv.bounds scale:scale];
            }
            [CATransaction commit];
        }
    }
}

- (void)onWindowDidResize:(NSNotification *)n {
    (void)n;
    if (_videoChildWindow) {
        [self syncChildWindowFrame];
    }
}

- (void)onWindowDidMove:(NSNotification *)n {
    (void)n;
    if (_videoChildWindow) {
        [self syncChildWindowFrame];
    }
}

- (void)onWindowWillClose:(NSNotification *)n {
    NSWindow *win = [n.object isKindOfClass:[NSWindow class]] ? (NSWindow *)n.object : _window;
    NSWindow *child = _videoChildWindow;
    if (child) {
        if (win) {
            [win removeChildWindow:child];
        }
        [child orderOut:nil];
        _videoChildWindow = nil;
    }
    if (_childObserversInstalled) {
        NSNotificationCenter *nc = NSNotificationCenter.defaultCenter;
        [nc removeObserver:self name:NSWindowDidResizeNotification object:win];
        [nc removeObserver:self name:NSWindowDidMoveNotification object:win];
        [nc removeObserver:self name:NSWindowWillCloseNotification object:win];
        _childObserversInstalled = NO;
    }
}

- (void)notifyFullscreenState {
    NSWindow *win = _window;
    if (!win) return;
    int isFs = ((win.styleMask & NSWindowStyleMaskFullScreen) != 0) ? 1 : 0;
    if (g_fullscreen_cb) {
        g_fullscreen_cb(isFs);
    }
}

- (void)onWillEnterFS:(NSNotification *)n {
    (void)n;
    _inFullScreenTransition = YES;
}

- (void)onDidEnterFS:(NSNotification *)n {
    (void)n;
    _inFullScreenTransition = NO;
    [self refreshVideoLayer];
    [self notifyFullscreenState];
}

- (void)onWillExitFS:(NSNotification *)n {
    (void)n;
    _inFullScreenTransition = YES;
    [NSCursor setHiddenUntilMouseMoves:NO];
}

- (void)onDidExitFS:(NSNotification *)n {
    (void)n;
    _inFullScreenTransition = NO;
    [NSCursor setHiddenUntilMouseMoves:NO];
    [self refreshVideoLayer];
    [self notifyFullscreenState];
}

- (void)onDidResignKey:(NSNotification *)n {
    (void)n;
    [NSCursor setHiddenUntilMouseMoves:NO];
}

@end

static LumenWindowObserver *lumen_ensure_window_observer(NSWindow *window) {
    if (!window) return nil;
    LumenWindowObserver *obs = objc_getAssociatedObject(window, kLumenWindowObserverKey);
    if (!obs) {
        obs = [[LumenWindowObserver alloc] initWithWindow:window];
        objc_setAssociatedObject(window, kLumenWindowObserverKey, obs, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    }
    return obs;
}

static void lumen_restore_normal_window_flags(NSWindow *window, LumenWindowObserver *obs) {
    window.level = NSNormalWindowLevel;
    window.collectionBehavior = (window.collectionBehavior &
        ~(NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary)) |
        NSWindowCollectionBehaviorFullScreenPrimary;
    // Per AppKit docs, reset resizeIncrements to clear aspect ratio (never set aspectRatio to 0,0).
    window.resizeIncrements = NSMakeSize(1.0, 1.0);
    if (obs) {
        window.minSize = (obs.savedMinSize.width >= 320.0 && obs.savedMinSize.height >= 180.0)
            ? obs.savedMinSize
            : NSMakeSize(720.0, 420.0);
        obs.pipEnabled = NO;
        if (obs.videoChildWindow) {
            lumen_sync_child_window_attributes(window, obs.videoChildWindow);
            [obs syncChildWindowFrame];
        }
    }
}

void lumen_set_fullscreen_callback(lumen_fullscreen_cb cb) {
    g_fullscreen_cb = cb;
}

/// Hides or restores the mouse cursor without reference-count leaks.
/// AppKit auto-restores the cursor on physical mouse movement, app switch, or Space change.
void lumen_set_cursor_hidden(void *ns_window_ptr, int hidden) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!hidden) {
            [NSCursor setHiddenUntilMouseMoves:NO];
            return;
        }
        NSWindow *window = ns_window_ptr ? (__bridge NSWindow *)ns_window_ptr : nil;
        if (window && (!window.isKeyWindow || !NSApp.isActive)) {
            return;
        }
        [NSCursor setHiddenUntilMouseMoves:YES];
    });
}

int lumen_is_fullscreen(void *ns_window_ptr) {
    if (!ns_window_ptr) return 0;
    __block int isFs = 0;
    void (^check)(void) = ^{
        NSWindow *window = (__bridge NSWindow *)ns_window_ptr;
        if (window) {
            isFs = ((window.styleMask & NSWindowStyleMaskFullScreen) != 0) ? 1 : 0;
        }
    };
    if ([NSThread isMainThread]) {
        check();
    } else {
        dispatch_sync(dispatch_get_main_queue(), check);
    }
    return isFs;
}

static void lumen_begin_fullscreen_toggle(NSWindow *window, LumenWindowObserver *obs) {
    obs.inFullScreenTransition = YES;
    [window toggleFullScreen:nil];
    // Safety watchdog: if AppKit silently rejects fullscreen without firing DidEnter/DidExit,
    // unlock transition state and resync actual styleMask after 2.5s.
    __weak LumenWindowObserver *weakObs = obs;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(2.5 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
        LumenWindowObserver *strong = weakObs;
        if (!strong || !strong.inFullScreenTransition) return;
        strong.inFullScreenTransition = NO;
        [strong notifyFullscreenState];
    });
}

/// Safely toggles or sets native macOS fullscreen asynchronously on the main queue,
/// guarding against re-entrant transition deadlocks and FullScreenAuxiliary conflicts.
/// Returns 1 if a transition was initiated, 0 if no-op or already transitioning.
int lumen_set_fullscreen(void *ns_window_ptr, int enabled) {
    if (!ns_window_ptr) return 0;
    dispatch_async(dispatch_get_main_queue(), ^{
        NSWindow *window = (__bridge NSWindow *)ns_window_ptr;
        if (!window) return;
        LumenWindowObserver *obs = lumen_ensure_window_observer(window);
        if (obs.inFullScreenTransition) return;

        BOOL isFs = ((window.styleMask & NSWindowStyleMaskFullScreen) != 0);
        BOOL wantFs = (enabled != 0);
        if (isFs == wantFs) {
            if (g_fullscreen_cb) g_fullscreen_cb(isFs ? 1 : 0);
            return;
        }

        if (wantFs) {
            // Ensure FullScreenAuxiliary/PiP flags are cleared before entering primary fullscreen.
            if (obs.pipEnabled || (window.collectionBehavior & NSWindowCollectionBehaviorFullScreenAuxiliary) != 0) {
                lumen_restore_normal_window_flags(window, obs);
                dispatch_async(dispatch_get_main_queue(), ^{
                    if (!obs.inFullScreenTransition && ((window.styleMask & NSWindowStyleMaskFullScreen) == 0)) {
                        lumen_begin_fullscreen_toggle(window, obs);
                    }
                });
                return;
            }
            window.collectionBehavior |= NSWindowCollectionBehaviorFullScreenPrimary;
        }

        lumen_begin_fullscreen_toggle(window, obs);
    });
    return 1;
}

/// Injects a CAOpenGLLayer-backed LumenVideoView directly beneath the WKWebView
/// inside Tauri v2's NSWindow contentView, clears NSWindow & WKWebView backgrounds
/// (via private KVC `drawsBackground = NO`), and returns the LumenVideoView pointer.
int64_t lumen_attach_metal_surface(void *ns_window_ptr, int use_child_overlay_fallback) {
    if (!ns_window_ptr) return 0;

    __block int64_t view_ptr = 0;
    void (^attachBlock)(void) = ^{
        NSWindow *window = (__bridge NSWindow *)ns_window_ptr;
        if (!window) return;

        window.opaque = NO;
        window.backgroundColor = [NSColor clearColor];
        window.titlebarAppearsTransparent = YES;
        window.movableByWindowBackground = NO;
        window.hasShadow = YES;
        window.collectionBehavior |= NSWindowCollectionBehaviorFullScreenPrimary;
        LumenWindowObserver *obs = lumen_ensure_window_observer(window);

        NSView *contentView = window.contentView;
        if (!contentView) return;
        contentView.wantsLayer = YES;
        if (contentView.layer) {
            contentView.layer.backgroundColor = CGColorGetConstantColor(kCGColorClear);
        }

        // Reuse existing LumenVideoView if already attached (child window fallback or sibling view).
        if (obs.videoView) {
            if (obs.videoChildWindow) {
                [obs syncChildWindowFrame];
            }
            view_ptr = (int64_t)(uintptr_t)(__bridge void *)obs.videoView;
            return;
        }
        for (NSView *sub in contentView.subviews) {
            if ([sub isKindOfClass:[LumenVideoView class]]) {
                obs.videoView = (LumenVideoView *)sub;
                view_ptr = (int64_t)(uintptr_t)(__bridge void *)sub;
                return;
            }
        }

        NSView *webView = find_wkwebview(contentView);
        if (webView) {
            // In the default sibling-view path, clear WKWebView's opaque backing surface via
            // private KVC `drawsBackground = NO`. In child-window fallback mode (PRD §8.2), skip
            // calling `drawsBackground` here and rely on Tauri's transparent overlay window
            // configuration (`transparent: true`, `backgroundColor: "#00000000"`, `macOSPrivateApi: true`).
            if (!use_child_overlay_fallback) {
                @try {
                    [webView setValue:@NO forKey:@"drawsBackground"];
                } @catch (NSException *ex) {
                    (void)ex;
                }
            }
            // Disable native full-page trackpad magnification so pinch gestures zoom
            // libmpv video-zoom instead of warping the HUD DOM overlay.
            if ([webView respondsToSelector:NSSelectorFromString(@"setAllowsMagnification:")]) {
                [(id)webView setValue:@NO forKey:@"allowsMagnification"];
            }
            if (webView.layer) {
                webView.layer.opaque = NO;
                webView.layer.backgroundColor = CGColorGetConstantColor(kCGColorClear);
            }
        }

        LumenVideoView *videoView = [[LumenVideoView alloc] initWithFrame:contentView.bounds];
        if (window.backingScaleFactor > 0.0 && videoView.videoLayer) {
            videoView.videoLayer.contentsScale = window.backingScaleFactor;
        }

        if (use_child_overlay_fallback) {
            // PRD §8.2 child-window architecture: invert relative to Tauri's owned WKWebView
            // NSWindow by placing a borderless opaque video NSWindow directly below it.
            NSRect screenRect = [window convertRectToScreen:contentView.bounds];
            if (!isfinite(screenRect.origin.x) || !isfinite(screenRect.origin.y) ||
                !isfinite(screenRect.size.width) || !isfinite(screenRect.size.height) ||
                screenRect.size.width <= 0.0 || screenRect.size.height <= 0.0) {
                screenRect = window.frame;
            }
            NSWindow *videoWin = [[NSWindow alloc] initWithContentRect:screenRect
                                                             styleMask:NSWindowStyleMaskBorderless
                                                               backing:NSBackingStoreBuffered
                                                                 defer:NO];
            videoWin.ignoresMouseEvents = YES;
            videoWin.opaque = YES;
            videoWin.backgroundColor = [NSColor blackColor];
            videoWin.hasShadow = NO;
            videoWin.releasedWhenClosed = NO;
            videoWin.contentView = videoView;
            lumen_sync_child_window_attributes(window, videoWin);
            [window addChildWindow:videoWin ordered:NSWindowBelow];
            [obs attachVideoChildWindow:videoWin videoView:videoView];
        } else {
            if (webView && webView.superview == contentView) {
                [contentView addSubview:videoView positioned:NSWindowBelow relativeTo:webView];
            } else {
                [contentView addSubview:videoView positioned:NSWindowBelow relativeTo:nil];
            }
            obs.videoView = videoView;
        }

        view_ptr = (int64_t)(uintptr_t)(__bridge void *)videoView;
    };

    if ([NSThread isMainThread]) {
        attachBlock();
    } else {
        dispatch_sync(dispatch_get_main_queue(), attachBlock);
    }

    return view_ptr;
}

/// Initializes an OpenGL `mpv_render_context` attached directly to `LumenVideoView`'s
/// CAOpenGLLayer (replacing macOS-unsupported `--wid`). Returns 0 on success.
int lumen_attach_mpv_renderer(int64_t video_view_ptr, void *mpv_handle, const lumen_mpv_render_api *api) {
    if (!video_view_ptr || !mpv_handle || !api || !api->create || !api->render) {
        return -1;
    }

    __block int rc = -1;
    void (^initBlock)(void) = ^{
        LumenVideoView *videoView = (__bridge LumenVideoView *)(void *)(uintptr_t)video_view_ptr;
        LumenVideoGLLayer *layer = videoView ? videoView.videoLayer : nil;
        if (!layer) return;

        // Ensure pixel format and CGL context exist before creating mpv_render_context
        CGLPixelFormatObj pf = [layer copyCGLPixelFormatForDisplayMask:CGDisplayIDToOpenGLDisplayMask(CGMainDisplayID())];
        if (!pf) return;
        CGLContextObj glCtx = [layer copyCGLContextForPixelFormat:pf];
        CGLReleasePixelFormat(pf);
        if (!glCtx) return;

        CGLContextObj prev = CGLGetCurrentContext();
        CGLLockContext(glCtx);
        CGLSetCurrentContext(glCtx);

        lumen_mpv_opengl_init_params gl_init = {
            .get_proc_address = lumen_gl_get_proc_address,
            .get_proc_address_ctx = NULL,
        };
        int advanced_control = 1;
        lumen_mpv_render_param params[] = {
            { .type = LUMEN_MPV_RENDER_PARAM_API_TYPE, .data = (void *)"opengl" },
            { .type = LUMEN_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, .data = &gl_init },
            { .type = LUMEN_MPV_RENDER_PARAM_ADVANCED_CONTROL, .data = &advanced_control },
            { .type = LUMEN_MPV_RENDER_PARAM_INVALID, .data = NULL },
        };

        void *rctx = NULL;
        rc = api->create(&rctx, mpv_handle, params);
        if (rc < 0 || !rctx) {
            // Fallback without advanced control for older/restricted GL environments.
            lumen_mpv_render_param fallback_params[] = {
                { .type = LUMEN_MPV_RENDER_PARAM_API_TYPE, .data = (void *)"opengl" },
                { .type = LUMEN_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, .data = &gl_init },
                { .type = LUMEN_MPV_RENDER_PARAM_INVALID, .data = NULL },
            };
            rc = api->create(&rctx, mpv_handle, fallback_params);
        }
        if (rc >= 0 && rctx) {
            pthread_mutex_lock(&layer->_renderLock);
            layer->_api = *api;
            layer->_mpvRenderCtx = rctx;
            layer->_frameReady = NO;
            atomic_store_explicit(&layer->_detached, NO, memory_order_release);
            pthread_mutex_unlock(&layer->_renderLock);
            if (api->set_update_callback) {
                api->set_update_callback(rctx, lumen_mpv_on_update, (__bridge void *)layer);
            }
            [layer requestRedraw];
        } else {
            fprintf(stderr, "lumen: mpv_render_context_create failed rc=%d\n", rc);
        }

        CGLSetCurrentContext(prev);
        CGLUnlockContext(glCtx);
        CGLReleaseContext(glCtx);
    };

    if ([NSThread isMainThread]) {
        initBlock();
    } else {
        dispatch_sync(dispatch_get_main_queue(), initBlock);
    }

    return rc;
}

/// Safely frees the `mpv_render_context` attached to `LumenVideoView`. Must be called
/// before `mpv_terminate_destroy(mpv_handle)`.
void lumen_detach_mpv_renderer(int64_t video_view_ptr) {
    if (!video_view_ptr) return;
    void (^detachBlock)(void) = ^{
        LumenVideoView *videoView = (__bridge LumenVideoView *)(void *)(uintptr_t)video_view_ptr;
        if (videoView && videoView.videoLayer) {
            [videoView.videoLayer detachRenderer];
        }
    };
    if ([NSThread isMainThread]) {
        detachBlock();
    } else {
        dispatch_sync(dispatch_get_main_queue(), detachBlock);
    }
}

/// Configures native floating Mini-Player (PiP) behavior on an NSWindow,
/// shrinking to a compact 16:9 corner window on enter and restoring prior frame on exit.
void lumen_set_pip_mode(void *ns_window_ptr, int enabled) {
    if (!ns_window_ptr) return;
    dispatch_async(dispatch_get_main_queue(), ^{
        NSWindow *window = (__bridge NSWindow *)ns_window_ptr;
        if (!window) return;
        LumenWindowObserver *obs = lumen_ensure_window_observer(window);
        // Never mutate window level, collection behavior, or aspect ratio during native fullscreen.
        if ((window.styleMask & NSWindowStyleMaskFullScreen) != 0 || obs.inFullScreenTransition) {
            return;
        }
        if (enabled) {
            if (!obs.pipEnabled) {
                obs.savedNormalFrame = window.frame;
                obs.savedMinSize = window.minSize;
                obs.hasSavedFrame = YES;
                obs.pipEnabled = YES;
            }
            window.level = NSFloatingWindowLevel;
            window.collectionBehavior = (window.collectionBehavior & ~NSWindowCollectionBehaviorFullScreenPrimary) |
                                        NSWindowCollectionBehaviorCanJoinAllSpaces |
                                        NSWindowCollectionBehaviorFullScreenAuxiliary;
            window.minSize = NSMakeSize(320.0, 180.0);
            window.contentAspectRatio = NSMakeSize(16.0, 9.0);
            if (obs.videoChildWindow) {
                lumen_sync_child_window_attributes(window, obs.videoChildWindow);
                [obs syncChildWindowFrame];
            }

            NSScreen *screen = window.screen ?: NSScreen.mainScreen;
            if (screen) {
                NSRect vf = screen.visibleFrame;
                CGFloat pipW = 480.0;
                CGFloat pipH = 270.0;
                CGFloat margin = 24.0;
                NSRect pipFrame = NSMakeRect(
                    NSMaxX(vf) - pipW - margin,
                    NSMinY(vf) + margin,
                    pipW,
                    pipH
                );
                [window setFrame:pipFrame display:YES animate:YES];
            }
        } else {
            lumen_restore_normal_window_flags(window, obs);
            if (obs.hasSavedFrame) {
                NSRect restore = obs.savedNormalFrame;
                obs.hasSavedFrame = NO;
                [window setFrame:restore display:YES animate:YES];
            }
        }
    });
}

/// Queries macOS VideoToolbox hardware decode availability for standard codecs.
int lumen_vt_hw_decode_supported(uint32_t fourcc) {
    CMVideoCodecType codec = (CMVideoCodecType)fourcc;
    return VTIsHardwareDecodeSupported(codec) ? 1 : 0;
}

/// Returns macOS major.minor.patch version numbers.
void lumen_macos_version(int *major, int *minor, int *patch) {
    NSOperatingSystemVersion ver = NSProcessInfo.processInfo.operatingSystemVersion;
    if (major) *major = (int)ver.majorVersion;
    if (minor) *minor = (int)ver.minorVersion;
    if (patch) *patch = (int)ver.patchVersion;
}

/// Checks whether macOS 26+ NSGlassEffectView class exists at runtime.
int lumen_has_native_liquid_glass(void) {
    return NSClassFromString(@"NSGlassEffectView") != nil ? 1 : 0;
}

/// Queries display refresh rate (e.g., 120 Hz on ProMotion displays) without deadlocking off-main-thread callers.
double lumen_display_refresh_rate(void) {
    if ([NSThread isMainThread]) {
        NSScreen *screen = NSScreen.mainScreen;
        if (screen && [screen respondsToSelector:@selector(maximumFramesPerSecond)]) {
            NSInteger maxFps = screen.maximumFramesPerSecond;
            if (maxFps > 0) return (double)maxFps;
        }
    }
    CGDirectDisplayID mainDisplay = CGMainDisplayID();
    CGDisplayModeRef mode = CGDisplayCopyDisplayMode(mainDisplay);
    if (mode) {
        double hz = CGDisplayModeGetRefreshRate(mode);
        CGDisplayModeRelease(mode);
        if (hz > 0.0) return hz;
    }
    return 60.0;
}

/// Probes the default CoreAudio output device name, UID, and supported compressed physical
/// format FourCCs ('cac3', 'cc+3', 'cd+3', 'cec3', 'mtc+', 'mtct') without hardcoding.
/// Writes a compact JSON payload into `out_buf` and returns bytes written.
int lumen_probe_coreaudio_json(char *out_buf, int buf_len) {
    if (!out_buf || buf_len < 64) return 0;

    AudioDeviceID defaultDevice = kAudioObjectUnknown;
    UInt32 size = sizeof(defaultDevice);
    AudioObjectPropertyAddress addr = {
        kAudioHardwarePropertyDefaultOutputDevice,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain
    };
    AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, &size, &defaultDevice);

    CFStringRef nameRef = NULL;
    UInt32 nameSize = sizeof(nameRef);
    AudioObjectPropertyAddress nameAddr = {
        kAudioObjectPropertyName,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain
    };
    char deviceName[256] = "Default Output";
    if (defaultDevice != kAudioObjectUnknown &&
        AudioObjectGetPropertyData(defaultDevice, &nameAddr, 0, NULL, &nameSize, &nameRef) == noErr &&
        nameRef) {
        CFStringGetCString(nameRef, deviceName, sizeof(deviceName), kCFStringEncodingUTF8);
        CFRelease(nameRef);
    }

    CFStringRef uidRef = NULL;
    UInt32 uidSize = sizeof(uidRef);
    AudioObjectPropertyAddress uidAddr = {
        kAudioDevicePropertyDeviceUID,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain
    };
    char deviceUid[256] = "default";
    if (defaultDevice != kAudioObjectUnknown &&
        AudioObjectGetPropertyData(defaultDevice, &uidAddr, 0, NULL, &uidSize, &uidRef) == noErr &&
        uidRef) {
        CFStringGetCString(uidRef, deviceUid, sizeof(deviceUid), kCFStringEncodingUTF8);
        CFRelease(uidRef);
    }

    int has_cac3 = 0, has_cc3 = 0, has_cd3 = 0, has_cec3 = 0, has_mtcp = 0, has_mtct = 0;
    if (defaultDevice != kAudioObjectUnknown) {
        AudioObjectPropertyAddress streamAddr = {
            kAudioDevicePropertyStreams,
            kAudioObjectPropertyScopeOutput,
            kAudioObjectPropertyElementMain
        };
        UInt32 streamSize = 0;
        if (AudioObjectGetPropertyDataSize(defaultDevice, &streamAddr, 0, NULL, &streamSize) == noErr && streamSize > 0) {
            int count = streamSize / sizeof(AudioStreamID);
            AudioStreamID *streams = (AudioStreamID *)malloc(streamSize);
            if (streams && AudioObjectGetPropertyData(defaultDevice, &streamAddr, 0, NULL, &streamSize, streams) == noErr) {
                for (int s = 0; s < count; s++) {
                    AudioObjectPropertyAddress fmtAddr = {
                        kAudioStreamPropertyAvailablePhysicalFormats,
                        kAudioObjectPropertyScopeGlobal,
                        kAudioObjectPropertyElementMain
                    };
                    UInt32 fmtSize = 0;
                    if (AudioObjectGetPropertyDataSize(streams[s], &fmtAddr, 0, NULL, &fmtSize) == noErr && fmtSize > 0) {
                        int nfmts = fmtSize / sizeof(AudioStreamRangedDescription);
                        AudioStreamRangedDescription *fmts = (AudioStreamRangedDescription *)malloc(fmtSize);
                        if (fmts && AudioObjectGetPropertyData(streams[s], &fmtAddr, 0, NULL, &fmtSize, fmts) == noErr) {
                            for (int i = 0; i < nfmts; i++) {
                                UInt32 fid = fmts[i].mFormat.mFormatID;
                                if (fid == 0x63616333u) has_cac3 = 1; // 'cac3'
                                if (fid == 0x63632b33u) has_cc3  = 1; // 'cc+3'
                                if (fid == 0x63642b33u) has_cd3  = 1; // 'cd+3'
                                if (fid == 0x63656333u) has_cec3 = 1; // 'cec3'
                                if (fid == 0x6d74632bu) has_mtcp = 1; // 'mtc+'
                                if (fid == 0x6d746374u) has_mtct = 1; // 'mtct'
                            }
                        }
                        free(fmts);
                    }
                }
            }
            free(streams);
        }
    }

    // Escape quotes in device name/uid safely
    char escName[512];
    int j = 0;
    for (int i = 0; deviceName[i] && j < 508; i++) {
        if (deviceName[i] == '"' || deviceName[i] == '\\') escName[j++] = '\\';
        escName[j++] = deviceName[i];
    }
    escName[j] = '\0';

    char escUid[512];
    j = 0;
    for (int i = 0; deviceUid[i] && j < 508; i++) {
        if (deviceUid[i] == '"' || deviceUid[i] == '\\') escUid[j++] = '\\';
        escUid[j++] = deviceUid[i];
    }
    escUid[j] = '\0';

    return snprintf(
        out_buf,
        (size_t)buf_len,
        "{\"name\":\"%s\",\"uid\":\"%s\",\"cac3\":%s,\"cc_plus_3\":%s,\"cd_plus_3\":%s,\"cec3\":%s,\"mtc_plus\":%s,\"mtct\":%s}",
        escName,
        escUid,
        has_cac3 ? "true" : "false",
        has_cc3 ? "true" : "false",
        has_cd3 ? "true" : "false",
        has_cec3 ? "true" : "false",
        has_mtcp ? "true" : "false",
        has_mtct ? "true" : "false"
    );
}

/// Performs Live Text OCR on an image file using macOS Vision (VNRecognizeTextRequest).
/// Returns a heap-allocated UTF-8 string that the caller frees via `lumen_free_string`.
char *lumen_vision_ocr_file(const char *image_path) {
    if (!image_path) return strdup("");
    @autoreleasepool {
        NSString *path = [NSString stringWithUTF8String:image_path];
        if (!path) return strdup("");
        NSURL *url = [NSURL fileURLWithPath:path];
        NSImage *img = [[NSImage alloc] initWithContentsOfURL:url];
        if (!img) return strdup("");

        CGImageRef cgImg = [img CGImageForProposedRect:NULL context:nil hints:nil];
        if (!cgImg) return strdup("");

        VNRecognizeTextRequest *req = [[VNRecognizeTextRequest alloc] init];
        req.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
        req.usesLanguageCorrection = YES;

        VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:cgImg options:@{}];
        NSError *err = nil;
        if (![handler performRequests:@[req] error:&err]) {
            return strdup("");
        }

        NSMutableArray<NSString *> *lines = [NSMutableArray array];
        for (VNRecognizedTextObservation *obs in req.results) {
            VNRecognizedText *top = [obs topCandidates:1].firstObject;
            if (top && top.string.length > 0) {
                [lines addObject:top.string];
            }
        }
        NSString *joined = [lines componentsJoinedByString:@"\n"];
        return strdup(joined.UTF8String ?: "");
    }
}

void lumen_free_string(char *ptr) {
    if (ptr) free(ptr);
}

static NSMutableDictionary *lumen_keychain_query(const char *account) {
    NSString *acct = [NSString stringWithUTF8String:account];
    if (!acct) return nil;
    return [@{
        (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService: @"org.lumenplayer.desktop",
        (__bridge id)kSecAttrAccount: acct,
    } mutableCopy];
}

/// Stores or replaces a UTF-8 secret in macOS Keychain. Returns 0 on success (OSStatus otherwise).
int lumen_keychain_set(const char *account, const char *secret) {
    if (!account || !secret) return -50;
    @autoreleasepool {
        NSMutableDictionary *query = lumen_keychain_query(account);
        if (!query) return -50;
        NSData *data = [[NSString stringWithUTF8String:secret] dataUsingEncoding:NSUTF8StringEncoding];
        if (!data) return -50;
        SecItemDelete((__bridge CFDictionaryRef)query);
        query[(__bridge id)kSecValueData] = data;
        query[(__bridge id)kSecAttrAccessible] = (__bridge id)kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly;
        return (int)SecItemAdd((__bridge CFDictionaryRef)query, NULL);
    }
}

/// Reads a UTF-8 secret from macOS Keychain. Caller frees via `lumen_free_string`. Returns NULL if missing.
char *lumen_keychain_get(const char *account) {
    if (!account) return NULL;
    @autoreleasepool {
        NSMutableDictionary *query = lumen_keychain_query(account);
        if (!query) return NULL;
        query[(__bridge id)kSecReturnData] = @YES;
        query[(__bridge id)kSecMatchLimit] = (__bridge id)kSecMatchLimitOne;
        CFTypeRef result = NULL;
        OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &result);
        if (status != errSecSuccess || !result) return NULL;
        NSData *data = (__bridge_transfer NSData *)result;
        NSString *str = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
        if (!str) return NULL;
        return strdup(str.UTF8String);
    }
}

/// Deletes a secret from macOS Keychain. Returns 0 if deleted or not found.
int lumen_keychain_delete(const char *account) {
    if (!account) return -50;
    @autoreleasepool {
        NSMutableDictionary *query = lumen_keychain_query(account);
        if (!query) return -50;
        OSStatus status = SecItemDelete((__bridge CFDictionaryRef)query);
        return (status == errSecSuccess || status == errSecItemNotFound) ? 0 : (int)status;
    }
}

// ---- Display sleep assertion (SYS-01) ----
static pthread_mutex_t g_sleep_lock = PTHREAD_MUTEX_INITIALIZER;
static IOPMAssertionID g_sleep_assertion_id = kIOPMNullAssertionID;

/// Prevents idle display sleep while video is actively playing; releases when paused/stopped.
int lumen_set_display_sleep_prevented(int enabled) {
    int rc = 0;
    pthread_mutex_lock(&g_sleep_lock);
    if (enabled && g_sleep_assertion_id == kIOPMNullAssertionID) {
        CFStringRef reason = CFSTR("Lumen Player video playback active");
        IOReturn ret = IOPMAssertionCreateWithName(
            kIOPMAssertionTypePreventUserIdleDisplaySleep,
            kIOPMAssertionLevelOn,
            reason,
            &g_sleep_assertion_id
        );
        if (ret != kIOReturnSuccess) {
            g_sleep_assertion_id = kIOPMNullAssertionID;
            rc = (int)ret;
        }
    } else if (!enabled && g_sleep_assertion_id != kIOPMNullAssertionID) {
        IOPMAssertionRelease(g_sleep_assertion_id);
        g_sleep_assertion_id = kIOPMNullAssertionID;
    }
    pthread_mutex_unlock(&g_sleep_lock);
    return rc;
}

// ---- CoreAudio default output device route-change listener (SYS-03) ----
typedef void (*lumen_audio_route_cb)(void);
static lumen_audio_route_cb g_audio_route_cb = NULL;
static BOOL g_audio_route_listener_installed = NO;

static OSStatus lumen_on_default_output_changed(
    AudioObjectID inObjectID,
    UInt32 inNumberAddresses,
    const AudioObjectPropertyAddress inAddresses[],
    void *inClientData
) {
    (void)inObjectID; (void)inNumberAddresses; (void)inAddresses; (void)inClientData;
    if (g_audio_route_cb) {
        g_audio_route_cb();
    }
    return noErr;
}

/// Registers a callback invoked whenever the system default audio output device changes
/// (e.g., headphones unplugged, Bluetooth disconnected, or HDMI AVR switched).
void lumen_set_audio_route_changed_callback(lumen_audio_route_cb cb) {
    g_audio_route_cb = cb;
    if (cb && !g_audio_route_listener_installed) {
        AudioObjectPropertyAddress addr = {
            kAudioHardwarePropertyDefaultOutputDevice,
            kAudioObjectPropertyScopeGlobal,
            kAudioObjectPropertyElementMain
        };
        if (AudioObjectAddPropertyListener(
                kAudioObjectSystemObject,
                &addr,
                lumen_on_default_output_changed,
                NULL
            ) == noErr) {
            g_audio_route_listener_installed = YES;
        }
    }
}

// ---- Now Playing metadata & hardware media keys (SYS-02) ----
typedef void (*lumen_media_cmd_cb)(int action, double value);
static _Atomic(uintptr_t) g_media_cmd_cb = 0;
static BOOL g_media_commands_installed = NO;

static MPRemoteCommandHandlerStatus lumen_dispatch_media_cmd(int action, double value) {
    lumen_media_cmd_cb cb = (lumen_media_cmd_cb)atomic_load_explicit(&g_media_cmd_cb, memory_order_acquire);
    if (!cb) {
        return MPRemoteCommandHandlerStatusCommandFailed;
    }
    cb(action, value);
    return MPRemoteCommandHandlerStatusSuccess;
}

/// Registers a callback for macOS hardware media keys / Control Center remote commands.
/// Action codes: 0 = togglePlayPause, 1 = play, 2 = pause, 3 = nextTrack,
/// 4 = previousTrack, 5 = changePlaybackPosition (value = seconds).
void lumen_set_media_command_callback(lumen_media_cmd_cb cb) {
    atomic_store_explicit(&g_media_cmd_cb, (uintptr_t)cb, memory_order_release);
    dispatch_async(dispatch_get_main_queue(), ^{
        if (g_media_commands_installed || !atomic_load_explicit(&g_media_cmd_cb, memory_order_acquire)) {
            return;
        }
        MPRemoteCommandCenter *rcc = [MPRemoteCommandCenter sharedCommandCenter];

        rcc.togglePlayPauseCommand.enabled = YES;
        [rcc.togglePlayPauseCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *event) {
            (void)event;
            return lumen_dispatch_media_cmd(0, 0.0);
        }];

        rcc.playCommand.enabled = YES;
        [rcc.playCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *event) {
            (void)event;
            return lumen_dispatch_media_cmd(1, 0.0);
        }];

        rcc.pauseCommand.enabled = YES;
        [rcc.pauseCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *event) {
            (void)event;
            return lumen_dispatch_media_cmd(2, 0.0);
        }];

        rcc.nextTrackCommand.enabled = YES;
        [rcc.nextTrackCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *event) {
            (void)event;
            return lumen_dispatch_media_cmd(3, 0.0);
        }];

        rcc.previousTrackCommand.enabled = YES;
        [rcc.previousTrackCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *event) {
            (void)event;
            return lumen_dispatch_media_cmd(4, 0.0);
        }];

        rcc.changePlaybackPositionCommand.enabled = YES;
        [rcc.changePlaybackPositionCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *event) {
            if (![event isKindOfClass:[MPChangePlaybackPositionCommandEvent class]]) {
                return MPRemoteCommandHandlerStatusCommandFailed;
            }
            MPChangePlaybackPositionCommandEvent *posEvent = (MPChangePlaybackPositionCommandEvent *)event;
            return lumen_dispatch_media_cmd(5, posEvent.positionTime);
        }];

        g_media_commands_installed = YES;
    });
}

/// Updates macOS Control Center / Now Playing info asynchronously on the main queue.
/// Clears `nowPlayingInfo` and sets playback state to Stopped when title is empty or duration <= 0.
void lumen_update_now_playing(const char *title, double duration, double position, double rate, int paused) {
    NSString *titleStr = title ? [NSString stringWithUTF8String:title] : nil;
    dispatch_async(dispatch_get_main_queue(), ^{
        MPNowPlayingInfoCenter *center = [MPNowPlayingInfoCenter defaultCenter];
        if (!titleStr || titleStr.length == 0 || !isfinite(duration) || duration <= 0.0) {
            center.nowPlayingInfo = nil;
            center.playbackState = MPNowPlayingPlaybackStateStopped;
            return;
        }
        double safePos = (isfinite(position) && position >= 0.0) ? position : 0.0;
        double defaultRate = (isfinite(rate) && rate > 0.0) ? rate : 1.0;
        double effectiveRate = paused ? 0.0 : defaultRate;
        center.nowPlayingInfo = @{
            MPMediaItemPropertyTitle: titleStr,
            MPMediaItemPropertyPlaybackDuration: @(duration),
            MPNowPlayingInfoPropertyElapsedPlaybackTime: @(safePos),
            MPNowPlayingInfoPropertyPlaybackRate: @(effectiveRate),
            MPNowPlayingInfoPropertyDefaultPlaybackRate: @(defaultRate),
            MPNowPlayingInfoPropertyMediaType: @(MPNowPlayingInfoMediaTypeVideo),
        };
        center.playbackState = paused
            ? MPNowPlayingPlaybackStatePaused
            : MPNowPlayingPlaybackStatePlaying;
    });
}
