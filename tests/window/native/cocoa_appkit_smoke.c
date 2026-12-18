// Run on a Mac with a graphical login session, not as the Linux pure helper test:
// cc -std=c11 -Wall -Wextra -Werror tests/window/native/cocoa_appkit_smoke.c -o /tmp/cocoa-smoke && /tmp/cocoa-smoke
#if !defined(__APPLE__)
#error This smoke test needs real macOS AppKit and WindowServer
#endif
#include <assert.h>
#include <stdio.h>
#include "../../../packages/window/native/host_cocoa.h"
static int cw_fail(const char *text) { fprintf(stderr, "AppKit: %s\n", text); return 0; }
int main(void) {
    const CwBackend *backend = cw_cocoa_backend();
    void *loop = backend->open();
    assert(loop);
    CwConfig config = {.token=1, .title="Carrot AppKit – 🌱", .width=320, .height=200,
        .min_width=100, .min_height=80, .max_width=640, .max_height=480, .flags=1u|2u|4u};
    void *first = backend->create(loop, &config);
    assert(first);
    config.token=2; config.flags=1u; config.title="Borderless keyboard focus";
    void *second = backend->create(loop, &config);
    assert(second);
    CwMetrics metrics={0};
    assert(backend->metrics(loop, first, &metrics));
    assert(metrics.scale>0 && metrics.width==cw_cocoa_extent(320.0*metrics.scale));
    assert(metrics.height==cw_cocoa_extent(200.0*metrics.scale));
    uint64_t handles[4]={0};
    assert(backend->native(loop, first, handles));
    assert(handles[0] && handles[1] && handles[0]!=handles[1] && handles[2]==0);
    size_t bytes=(size_t)metrics.width*(size_t)metrics.height*4u;
    uint8_t *frame=malloc(bytes);
    assert(frame);
    for(int y=0;y<metrics.height;y++) for(int x=0;x<metrics.width;x++) {
        size_t p=((size_t)y*(size_t)metrics.width+(size_t)x)*4u;
        frame[p]=(uint8_t)(x<metrics.width/2 ? 255 : 0);
        frame[p+1]=(uint8_t)(y<metrics.height/2 ? 255 : 0);
        frame[p+2]=0; frame[p+3]=255;
    }
    assert(backend->present(loop, first, metrics.width, metrics.height, frame, bytes));
    assert(((CwCocoaWindow *)first)->pixels!=frame);
    free(frame);
    assert(backend->title(loop, first, "Owned title – é 🌱"));
    assert(backend->size(loop, first, cw_cocoa_extent(400.0*metrics.scale), cw_cocoa_extent(240.0*metrics.scale)));
    assert(backend->metrics(loop, first, &metrics));
    assert(metrics.width==cw_cocoa_extent(400.0*metrics.scale));
    assert(metrics.height==cw_cocoa_extent(240.0*metrics.scale));
    uint64_t layer=0;
    assert(backend->metal(loop,first,1,&layer)&&layer);
    assert(backend->native(loop,first,handles)&&handles[2]==layer);
    uint8_t one_pixel[4]={255,0,0,255};
    assert(!backend->present(loop,first,1,1,one_pixel,sizeof(one_pixel)));
    assert(backend->metal(loop,first,0,&layer)&&!layer);
    assert(backend->present(loop,first,1,1,one_pixel,sizeof(one_pixel)));
    assert(backend->edit(loop,first,1,8.0,12.0,1.0,18.0));
    assert(backend->edit(loop,first,0,8.0,12.0,1.0,18.0));
    assert(backend->visible(loop, second, 0));
    assert(backend->metrics(loop, second, &metrics) && !metrics.visible);
    assert(backend->visible(loop, second, 1));
    // Check an initially hidden zoomed/topmost window separately, without
    // changing the fixed pixel expectations of the original two windows.
    config = (CwConfig){.token=3, .title="Initial native zoom/topmost", .width=320, .height=200,
                       .flags=2u|4u|16u|32u};
    void *initial = backend->create(loop, &config); assert(initial);
    CwCocoaWindow *managed = initial;
    assert(!cw_cocoa_boolean(managed->window,"isVisible"));
    assert(cw_cocoa_number(managed->window,"level")==3ul);
    assert(cw_cocoa_boolean(managed->window,"isZoomed"));
    assert(backend->visible(loop,initial,1));
    assert(cw_cocoa_boolean(managed->window,"isZoomed"));
    assert(backend->manage(loop,initial,3,0,0));
    assert(!cw_cocoa_boolean(managed->window,"isZoomed"));
    backend->destroy(loop,initial);
    config = (CwConfig){.token=4, .title="Initial AppKit fullscreen", .width=320, .height=200,
                       .flags=2u|4u|CW_INITIAL_FULLSCREEN};
    initial = backend->create(loop, &config); assert(initial);
    managed = initial;
    assert(!cw_cocoa_boolean(managed->window,"isVisible"));
    assert(managed->initial_fullscreen && !managed->fullscreen_transition);
    assert(backend->manage(loop, initial, 2, 0, 0)); // cancel before first show
    assert(!managed->initial_fullscreen && !managed->fullscreen_transition);
    assert(backend->visible(loop, initial, 1));
    assert(!managed->fullscreen_transition);
    backend->destroy(loop, initial);
    // Native performClose calls the NSWindow delegate; it must not destroy the live window.
    cw_cocoa_object(((CwCocoaWindow *)first)->window, "performClose:", NULL);
    CwEvent event={0}; int saw_close=0;
    for(int i=0;i<2048;i++) {
        int status=backend->poll(loop,&event);
        assert(status>=0);
        if(!status)break;
        if(event.window==1 && event.kind==CW_CLOSE)saw_close=1;
    }
    assert(saw_close && ((CwCocoaWindow *)first)->live);
    backend->destroy(loop, first); backend->destroy(loop, second); backend->close(loop);
    puts("AppKit smoke passed: real windows/handles, physical resize, owned software frame, close refusal and destruction");
    puts("Still test actual pixels, keyboard/IME, monitor moves, native GPU presentation and VoiceOver manually.");
}
