#include <assert.h>
#include <float.h>
#include <stdio.h>
#include <string.h>
#include "../../../packages/window/native/host_cocoa.h"
#include "../../../packages/window/native/cocoa_work_area.h"
static char last_error[256];
static int cw_fail(const char *text) { snprintf(last_error,sizeof(last_error),"%s",text);return 0; }
static void *fake_ivar(CwCocoaId object, const char *name, void **out) {
    assert(strcmp(name, "_carrotHost") == 0);
    *out = object;
    return object;
}
static CwCocoaSel fake_selector(const char *name) {
    return (void *)(uintptr_t)(strcmp(name, "windowDidBecomeKey:") == 0 ? 1u : 2u);
}
static unsigned touch_pumps;
static int32_t fake_touch_pump(const void *mode, double seconds, unsigned char one_source) {
    assert(mode == &touch_pumps && seconds == 0.0 && one_source == 1);
    ++touch_pumps;
    return 4; // kCFRunLoopRunHandledSource
}
static int area_window, area_screen, area_first;
static int area_frame_sel, area_visible_frame_sel;
static int area_visible = 1, area_miniaturized, area_has_screen = 1, area_has_first = 1;
static unsigned area_screen_reads, area_first_reads, area_rect_reads;
static const CwCocoaRect area_primary_frame = {{0.0, 0.0}, {1440.0, 900.0}};
static CwCocoaRect area_visible_frame = {{-1199.5, 922.25}, {1150.0, 720.0}};

static unsigned char area_boolean(CwCocoaId window, const char *selector) {
    assert(window == &area_window);
    if (!strcmp(selector, "isVisible")) return (unsigned char)area_visible;
    assert(!strcmp(selector, "isMiniaturized"));
    return (unsigned char)area_miniaturized;
}
static CwCocoaId area_object(CwCocoaId window, const char *selector) {
    assert(window == &area_window && !strcmp(selector, "screen"));
    area_screen_reads++;
    return area_has_screen ? &area_screen : NULL;
}
static CwCocoaId area_first_screen(void) {
    area_first_reads++;
    return area_has_first ? &area_first : NULL;
}
static CwCocoaSel area_selector(const char *selector) {
    if (!strcmp(selector, "frame")) return &area_frame_sel;
    assert(!strcmp(selector, "visibleFrame"));
    return &area_visible_frame_sel;
}
static CwCocoaRect area_rect(CwCocoaId object, CwCocoaSel selector) {
    area_rect_reads++;
    if (selector == &area_frame_sel) {
        assert(object == &area_first); // primary screen is the coordinate anchor only
        return area_primary_frame;
    }
    assert(selector == &area_visible_frame_sel && object == &area_screen);
    return area_visible_frame;
}
#if CW_COCOA_USE_STRET
static void area_rect_stret(CwCocoaRect *out, CwCocoaId object, CwCocoaSel selector) {
    *out = area_rect(object, selector);
}
#endif
static void check_screen_work_area(void) {
    double edges[CW_WORK_AREA_COORDS] = {0};
    assert(cw_cocoa_screen_work_area(NULL, NULL, edges) == CW_WORK_AREA_ERROR);
    // Exercise the real NSRect shim without impersonating other selector ABIs.
    // Only rectangle-returning selectors go through this mock objc messenger.
    CwCocoaRuntime saved = cw_cocoa_runtime;
    cw_cocoa_runtime.selector = area_selector;
#if CW_COCOA_USE_STRET
    cw_cocoa_runtime.stret = (void (*)(void))area_rect_stret;
#else
    cw_cocoa_runtime.send = (void (*)(void))area_rect;
#endif
    const CwCocoaWorkAreaRead read = {
        .boolean = area_boolean, .object = area_object,
        .first_screen = area_first_screen, .rect = cw_cocoa_rect
    };
    assert(cw_cocoa_read_screen_work_area(&area_window, &read, edges) == CW_WORK_AREA_FOUND);
    const double expected[CW_WORK_AREA_COORDS] = {-1199.5, -742.25, -49.5, -22.25};
    assert(memcmp(edges, expected, sizeof(edges)) == 0);
    assert(area_screen_reads == 1 && area_first_reads == 1 && area_rect_reads == 2);

    area_visible = 0;
    assert(cw_cocoa_read_screen_work_area(&area_window, &read, edges) == CW_WORK_AREA_NONE);
    area_visible = 1;
    area_miniaturized = 1;
    assert(cw_cocoa_read_screen_work_area(&area_window, &read, edges) == CW_WORK_AREA_NONE);
    area_miniaturized = 0;
    assert(area_screen_reads == 1 && area_first_reads == 1 && area_rect_reads == 2);
    area_has_screen = 0;
    assert(cw_cocoa_read_screen_work_area(&area_window, &read, edges) == CW_WORK_AREA_NONE);
    area_has_screen = 1;
    assert(area_screen_reads == 2 && area_first_reads == 1 && area_rect_reads == 2);
    area_has_first = 0;
    assert(cw_cocoa_read_screen_work_area(&area_window, &read, edges) == CW_WORK_AREA_ERROR);
    assert(strstr(last_error, "coordinate origin") && area_rect_reads == 2);
    area_has_first = 1;

    area_visible_frame.size.width = 0.0;
    assert(cw_cocoa_read_screen_work_area(&area_window, &read, edges) == CW_WORK_AREA_ERROR);
    assert(memcmp(edges, expected, sizeof(edges)) == 0);
    area_visible_frame.size.width = 1100.0; // read the new report, never a cached rect
    assert(cw_cocoa_read_screen_work_area(&area_window, &read, edges) == CW_WORK_AREA_FOUND);
    assert(edges[0] == -1199.5 && edges[2] == -99.5);
    cw_cocoa_runtime = saved;

    assert(cw_cocoa_project_work_area(area_primary_frame, area_primary_frame, edges));
    assert(edges[0] == 0.0 && edges[1] == 0.0 && edges[2] == 1440.0 && edges[3] == 900.0);
    const CwCocoaRect invalid_rect = {{NAN, 0.0}, {10.0, 10.0}};
    const CwCocoaRect huge_right = {{DBL_MAX / 2.0, 0.0}, {DBL_MAX, 20.0}};
    const CwCocoaRect collapsed_right = {{DBL_MAX / 2.0, 0.0}, {1.0, 20.0}};
    const CwCocoaRect huge_anchor = {{0.0, DBL_MAX / 2.0}, {10.0, DBL_MAX / 4.0}};
    const CwCocoaRect huge_bottom = {{0.0, -DBL_MAX / 2.0}, {10.0, DBL_MAX / 4.0}};
    assert(!cw_cocoa_project_work_area(area_primary_frame, invalid_rect, edges));
    assert(!cw_cocoa_project_work_area(area_primary_frame, huge_right, edges));
    assert(!cw_cocoa_project_work_area(area_primary_frame, collapsed_right, edges));
    assert(!cw_cocoa_project_work_area(huge_anchor, huge_bottom, edges)); // finite input, overflowing subtraction
    assert(edges[0] == 0.0 && edges[1] == 0.0 && edges[2] == 1440.0 && edges[3] == 900.0);
}

static int same_rect(CwCocoaRect a, CwCocoaRect b) { return memcmp(&a, &b, sizeof(a)) == 0; }

static void check_hit_resize(void) {
    const CwCocoaRect frame = {{100, 100}, {400, 300}};
    const CwCocoaSize minimum = {200, 150}, maximum = {600, 500};
    // Screen coordinates grow upward: dragging the top edge up is a positive dy.
    assert(same_rect(cw_cocoa_resized_frame(frame, CW_HIT_RESIZE_E, 50, 99, minimum, maximum), (CwCocoaRect){{100, 100}, {450, 300}}));
    assert(same_rect(cw_cocoa_resized_frame(frame, CW_HIT_RESIZE_W, 50, 99, minimum, maximum), (CwCocoaRect){{150, 100}, {350, 300}}));
    assert(same_rect(cw_cocoa_resized_frame(frame, CW_HIT_RESIZE_N, 99, 40, minimum, maximum), (CwCocoaRect){{100, 100}, {400, 340}}));
    assert(same_rect(cw_cocoa_resized_frame(frame, CW_HIT_RESIZE_S, 99, 40, minimum, maximum), (CwCocoaRect){{100, 140}, {400, 260}}));
    assert(same_rect(cw_cocoa_resized_frame(frame, CW_HIT_RESIZE_NW, -50, 40, minimum, maximum), (CwCocoaRect){{50, 100}, {450, 340}}));
    assert(same_rect(cw_cocoa_resized_frame(frame, CW_HIT_RESIZE_NE, 50, 40, minimum, maximum), (CwCocoaRect){{100, 100}, {450, 340}}));
    assert(same_rect(cw_cocoa_resized_frame(frame, CW_HIT_RESIZE_SE, 50, -40, minimum, maximum), (CwCocoaRect){{100, 60}, {450, 340}}));
    assert(same_rect(cw_cocoa_resized_frame(frame, CW_HIT_RESIZE_SW, -50, -40, minimum, maximum), (CwCocoaRect){{50, 60}, {450, 340}}));
    // A clamped edge stops; the opposite one never moves.
    assert(same_rect(cw_cocoa_resized_frame(frame, CW_HIT_RESIZE_SW, 1000, 1000, minimum, maximum), (CwCocoaRect){{300, 250}, {200, 150}}));
    assert(same_rect(cw_cocoa_resized_frame(frame, CW_HIT_RESIZE_NE, 1000, 1000, minimum, maximum), (CwCocoaRect){{100, 100}, {600, 500}}));
}

static void check_desktop_events(void) {
    CwCocoaLoop loop = {0};
    CwCocoaWindow first = {.loop = &loop, .token = 11, .live = 1, .dark = 0};
    CwCocoaWindow second = {.loop = &loop, .token = 22, .live = 1, .dark = -1, .next = &first};
    loop.windows = &second;
    cw_cocoa_theme_set(&loop, 0); // no change, and a first known value is not one
    assert(!loop.count && second.dark == 0);
    cw_cocoa_theme_set(&loop, 1);
    cw_cocoa_theme_set(&loop, 1);
    cw_cocoa_theme_set(&loop, -1);
    assert(loop.count == 2 && loop.events[0].kind == CW_THEME && loop.events[0].window == 22 && loop.events[0].a == 1);
    assert(loop.events[1].window == 11 && first.dark == 1);
    loop.count = 0;

    CwEvent event = {0};
    cw_drag_over(&first.drag, 4, 5);
    cw_drag_over(&first.drag, 6, 7);
    assert(cw_cocoa_drag_next(&loop, &event) && event.kind == CW_DRAG_ENTER && event.window == 11 && event.x == 6 && event.y == 7);
    assert(!cw_cocoa_drag_next(&loop, &event));
    cw_drag_over(&first.drag, 8, 9);
    cw_drag_over(&first.drag, 10, 11);
    assert(cw_cocoa_drag_next(&loop, &event) && event.kind == CW_DRAG_MOVE && event.x == 10);
    cw_cocoa_drag_exit(&first, NULL, NULL); // left or cancelled
    cw_cocoa_drag_exit(&first, NULL, NULL); // draggingEnded: follows draggingExited:
    assert(cw_cocoa_drag_next(&loop, &event) && event.kind == CW_DRAG_LEAVE && !cw_cocoa_drag_next(&loop, &event));
    first.live = 0;
    cw_cocoa_drag_exit(&first, NULL, NULL); // a window closed during the drag
    first.live = 1;

    CwTray *tray = calloc(1, sizeof(*tray));
    assert(tray);
    tray->count = 2;
    tray->items[0] = (CwTrayItem){.id = 1, .command = 70, .enabled = 1, .checked = -1, .serial = 5};
    tray->items[1] = (CwTrayItem){.id = 2, .command = 71, .enabled = 0, .checked = 1, .serial = 6};
    cw_cocoa_tray_choose(&first, 5); // no tray
    assert(!loop.count);
    first.tray_model = tray;
    cw_cocoa_tray_choose(&first, 6); // disabled after the menu opened
    cw_cocoa_tray_choose(&first, 9); // removed
    assert(!loop.count);
    cw_cocoa_tray_choose(&first, 5);
    assert(loop.count == 1 && loop.events[loop.read].kind == CW_TRAY_COMMAND && loop.events[loop.read].code == 70 && loop.events[loop.read].window == 11);
    free(tray);
    free(loop.events);
}

int main(void) {
    check_screen_work_area();
    check_hit_resize();
    const char text[] = "a\xc3\xa9\xf0\x9f\x8c\xb1z";
    assert(cw_cocoa_utf8_prefix(text, sizeof(text)-1, 2)==1);
    assert(cw_cocoa_utf8_prefix(text, sizeof(text)-1, 4)==3);
    assert(cw_cocoa_utf8_prefix(text, sizeof(text)-1, 6)==3);
    assert(cw_cocoa_utf8_prefix(text, sizeof(text)-1, 7)==7);
    assert(cw_cocoa_utf16_byte(text,sizeof(text)-1,0)==0);
    assert(cw_cocoa_utf16_byte(text,sizeof(text)-1,1)==1);
    assert(cw_cocoa_utf16_byte(text,sizeof(text)-1,2)==3);
    assert(cw_cocoa_utf16_byte(text,sizeof(text)-1,3)==3);
    assert(cw_cocoa_utf16_byte(text,sizeof(text)-1,4)==7);
    assert(cw_cocoa_utf16_byte(text,sizeof(text)-1,ULONG_MAX)==8);
    assert(cw_cocoa_modifiers(1ul<<21)==0);
    assert(cw_cocoa_modifiers((1ul<<16)|(1ul<<17)|(1ul<<18)|(1ul<<19)|(1ul<<20))==31);
    size_t bytes=0;
    assert(cw_cocoa_frame_size(2,3,24,&bytes)&&bytes==24);
    assert(!cw_cocoa_frame_size(2,3,23,&bytes));
    assert(!cw_cocoa_frame_size(2,3,25,&bytes));
    assert(!cw_cocoa_frame_size(0,3,0,&bytes));
    assert(!cw_cocoa_frame_size(-1,3,0,&bytes));
    assert(cw_cocoa_extent(NAN)==0);
    assert(cw_cocoa_position(INFINITY)==0);
    assert(cw_cocoa_extent((double)INT_MAX+10)==INT_MAX);
    assert(cw_cocoa_position((double)INT_MIN-10)==INT_MIN);
    assert(cw_cocoa_position(0.0) == 0);
    assert(cw_cocoa_position(12.5) == 13 && cw_cocoa_position(-12.5) == -12);
    assert(cw_cocoa_position(-12.75) == -13);
    CwCocoaLoop loop={0}; CwCocoaWindow first={0},second={0};
    first.loop=&loop;first.token=11;first.live=1;
    second.loop=&loop;second.token=22;second.live=1;
    CwEvent e={0};e.kind=CW_TEXT;e.length=4;memcpy(e.text,"a\xc3\xa9z",4);
    cw_cocoa_queue(&first,e);cw_cocoa_queue(&second,e);
    e.text[0]='x';assert(loop.events[0].window==11&&loop.events[1].window==22);
    assert(loop.events[0].text[0]=='a');
    loop.read=1;loop.count=1;
    for(size_t i=0;i<100;i++){e.a=(int)i;cw_cocoa_queue(&first,e);}
    assert(loop.count==101);assert(loop.events[loop.read].window==22);
    for(size_t i=1;i<loop.count;i++)assert(loop.events[loop.read+i].a==(int)i-1);
    assert(cw_cocoa_reserve(&loop,CW_COCOA_QUEUE_LIMIT-loop.count));
    loop.count=CW_COCOA_QUEUE_LIMIT;
    assert(!cw_cocoa_reserve(&loop,1));assert(loop.failed);
    size_t count=loop.count;first.live=0;cw_cocoa_queue(&first,e);assert(loop.count==count);
    loop.closing=1;cw_cocoa_queue(&second,e);assert(loop.count==count);
    free(loop.events);
    loop = (CwCocoaLoop){0}; first.loop = &loop; first.live = 1;
    cw_cocoa_runtime.get_ivar = fake_ivar;
    cw_cocoa_runtime.selector = fake_selector;
    check_desktop_events();
    assert(cw_cocoa_should_close(&first, NULL, NULL) == 0);
    assert(loop.count == 1 && loop.events[0].kind == CW_CLOSE && first.live);
    first.keys[0x38] = 1;
    cw_cocoa_focus(&first, (void *)(uintptr_t)2u, NULL);
    assert(first.keys[0x38] == 0 && loop.events[1].kind == CW_FOCUS && loop.events[1].a == 0);
    cw_cocoa_focus(&first, (void *)(uintptr_t)1u, NULL);
    assert(loop.events[2].a == 1);
    cw_cocoa_unmark(&first, NULL);
    assert(first.selection.location == CW_COCOA_NOT_FOUND && loop.events[3].kind == CW_PREEDIT);
    first.live = 0;
    cw_cocoa_should_close(&first, NULL, NULL);
    assert(loop.count == 4); // Late native callbacks do not touch dead application state.
    free(loop.events);
    CwCocoaWindow frame = {0};
    uint8_t pixels[24] = {255, 127, 0, 128, 255, 255, 255, 0, 4, 5, 6, 255};
    assert(cw_cocoa_copy_frame(&frame, 2, 3, pixels, sizeof(pixels)));
    pixels[0] = 99;
    assert(frame.pixels[0] == 128 && frame.pixel_width == 2 && frame.pixel_height == 3);
    assert(frame.pixels[1]==64 && frame.pixels[2]==0 && frame.pixels[3]==255);
    assert(frame.pixels[4]==0 && frame.pixels[7]==255 && frame.pixels[8]==4);
    uint8_t *owned = frame.pixels;
    assert(!cw_cocoa_copy_frame(&frame, 2, 3, pixels, sizeof(pixels)-1));
    assert(frame.pixels == owned && frame.pixels[0] == 128);
    assert(!cw_cocoa_copy_frame(&frame, 2, 3, NULL, sizeof(pixels)));
    free(frame.pixels);
    loop=(CwCocoaLoop){0}; first.loop=&loop; first.live=1;
    char path1[]="/tmp/space é\nline.txt"; char path2[]="/tmp/🌱.txt";
    const char *paths[]={path1,path2}; size_t lengths[]={strlen(path1),strlen(path2)};
    assert(cw_cocoa_drop_batch(&first,paths,lengths,2));
    assert(loop.count==4 && loop.events[0].kind==CW_DROP_BEGIN && loop.events[3].kind==CW_DROP_END);
    assert(loop.events[1].length==lengths[0] && memcmp(loop.events[1].text,path1,lengths[0])==0);
    assert(loop.events[2].length==lengths[1] && memcmp(loop.events[2].text,path2,lengths[1])==0);
    path1[1]='x';assert(loop.events[1].text[1]=='t'); // event owns each filename, including newlines.
    size_t before=loop.count;
    lengths[1]=0;assert(!cw_cocoa_drop_batch(&first,paths,lengths,2));assert(loop.count==before);
    lengths[1]=CW_COCOA_TEXT_LIMIT;assert(!cw_cocoa_drop_batch(&first,paths,lengths,2));assert(loop.count==before);
    lengths[1]=strlen(path2);paths[1]="relative.txt";
    assert(!cw_cocoa_drop_batch(&first,paths,lengths,2));assert(loop.count==before);
    assert(!cw_cocoa_drop_batch(&first,paths,lengths,257));assert(loop.count==before);
    free(loop.events);
    loop=(CwCocoaLoop){0}; first.loop=&loop; first.live=1;
    char *long_path=malloc(2050);assert(long_path);long_path[0]='/';
    for(size_t i=0;i<512;i++)memcpy(long_path+1+i*4,"🌱",4);
    long_path[2049]=0;
    const char *long_paths[]={long_path};size_t long_lengths[]={2049};
    assert(cw_cocoa_drop_batch(&first,long_paths,long_lengths,1));
    assert(loop.count==5&&loop.events[1].a==1&&loop.events[2].a==1&&loop.events[3].a==0);
    size_t offset=0;
    for(size_t i=1;i<4;i++){assert(memcmp(loop.events[i].text,long_path+offset,loop.events[i].length)==0);offset+=loop.events[i].length;}
    assert(offset==2049);free(long_path);free(loop.events);
    assert(cw_cocoa_replacement_valid(0,0,(CwCocoaRange){CW_COCOA_NOT_FOUND,0}));
    assert(!cw_cocoa_replacement_valid(0,0,(CwCocoaRange){0,0}));
    assert(cw_cocoa_replacement_valid(1,4,(CwCocoaRange){1,2}));
    assert(!cw_cocoa_replacement_valid(1,4,(CwCocoaRange){3,ULONG_MAX}));
    loop=(CwCocoaLoop){0};first.loop=&loop;first.live=1;
    CwEvent modifier={.kind=CW_KEY,.code=0x38,.scan=0x38,.modifiers=1};
    cw_cocoa_flags(&first,modifier,1ul<<17);assert(loop.events[0].a==1);
    modifier.code=0x3c;cw_cocoa_flags(&first,modifier,1ul<<17);assert(loop.events[1].a==1);
    modifier.code=0x38;cw_cocoa_flags(&first,modifier,1ul<<17);assert(loop.events[2].a==0);
    modifier.code=0x3c;modifier.modifiers=0;cw_cocoa_flags(&first,modifier,0);assert(loop.events[3].a==0);
    modifier.code=0x39;modifier.modifiers=16;cw_cocoa_flags(&first,modifier,1ul<<16);
    modifier.modifiers=0;cw_cocoa_flags(&first,modifier,0);
    assert(loop.count==8&&loop.events[4].a==1&&loop.events[5].a==0&&loop.events[6].a==1&&loop.events[7].a==0);
    assert(!first.keys[0x38]&&!first.keys[0x3c]&&!first.keys[0x39]);free(loop.events);
    char clip[16]={0};size_t written=999;
    assert(cw_cocoa_clipboard_copy("é 🌱",strlen("é 🌱"),clip,sizeof(clip),&written));
    assert(written==strlen("é 🌱")&&memcmp(clip,"é 🌱",written)==0);
    assert(!cw_cocoa_clipboard_copy("a\0b",3,clip,sizeof(clip),&written));
    assert(!cw_cocoa_clipboard_copy("abcdef",6,clip,6,&written));
    assert(cw_cocoa_clipboard_copy("",0,clip,sizeof(clip),&written)&&written==0&&clip[0]==0);
    assert(cw_cocoa_backend()->metal&&cw_cocoa_backend()->edit&&cw_cocoa_backend()->clipboard_get&&cw_cocoa_backend()->clipboard_set);
    assert(cw_cocoa_parent_token(-1,1)==UINT64_C(0x1ffffffff));
    assert(cw_cocoa_parent_token(0,0)==0);
    assert(cw_cocoa_backend()->cursor&&cw_cocoa_backend()->manage);
    assert(strcmp(cw_cocoa_cursor_selector(1),"pointingHandCursor")==0);
    assert(!cw_cocoa_cursor_selector(6)&&!cw_cocoa_cursor_selector(7)&&!cw_cocoa_cursor_selector(14)&&!cw_cocoa_cursor_selector(-1));
    assert(cw_cocoa_cursor_should_hide(1,1,1,0));
    assert(!cw_cocoa_cursor_should_hide(1,0,1,0)&&!cw_cocoa_cursor_should_hide(0,1,1,0)&&!cw_cocoa_cursor_should_hide(1,1,0,0));
    assert(cw_cocoa_fullscreen_needed(1,0,0)&&cw_cocoa_fullscreen_needed(0,1,0));
    assert(!cw_cocoa_fullscreen_needed(1,1,0)&&!cw_cocoa_fullscreen_needed(0,1,1));
    assert(cw_cocoa_backend()->dialog);
    assert(cw_cocoa_backend()->tray && cw_cocoa_backend()->message && cw_cocoa_backend()->set_hit_regions);
    assert(cw_cocoa_backend()->image_get && cw_cocoa_backend()->image_set);
    int any=0;
    const char filters[]="Sources\0ct;rs\0Archives\0tar.gz;zip\0";
    assert(cw_cocoa_filters_valid(filters,sizeof(filters)-1,&any)&&!any);
    const char wildcard[]="Any\0*\0";
    assert(cw_cocoa_filters_valid(wildcard,sizeof(wildcard)-1,&any)&&any);
    assert(!cw_cocoa_filters_valid("Name\0ct",7,&any));
    assert(!cw_cocoa_filters_valid("Name\0*.ct\0",10,&any));
    loop=(CwCocoaLoop){0};first.loop=&loop;first.live=1;
    assert(cw_cocoa_dialog_result(&first,7,0,NULL,0));
    assert(loop.events[0].kind==CW_DIALOG&&loop.events[0].code==7&&loop.events[0].a==0&&loop.events[0].b==0);
    assert(cw_cocoa_dialog_result(&first,8,1,"/tmp/é 🌱.ct",strlen("/tmp/é 🌱.ct")));
    assert(loop.events[1].a==1&&loop.events[1].code==8);
    assert(cw_cocoa_dialog_result(&first,9,1,"a\0b",3));assert(loop.events[2].a==-1);
    free(loop.events);
    loop=(CwCocoaLoop){0};first.loop=&loop;first.live=1;
    char *result=malloc(2050);assert(result);result[0]='/';
    for(size_t i=0;i<512;i++)memcpy(result+1+i*4,"🌱",4);
    result[2049]=0;
    assert(cw_cocoa_dialog_result(&first,42,1,result,2049));assert(loop.count==3);
    offset=0;
    for(size_t i=0;i<3;i++){assert(loop.events[i].code==42&&loop.events[i].a==1&&loop.events[i].b==(i<2));assert(memcmp(loop.events[i].text,result+offset,loop.events[i].length)==0);offset+=loop.events[i].length;}
    assert(offset==2049);free(loop.events);
    loop=(CwCocoaLoop){0};first.loop=&loop;first.live=1;
    CwCocoaDialogPaths selected={0};
    const char second_path[]="/tmp/second\n🥕.ct";
    assert(cw_cocoa_dialog_append(&selected,result,2049));
    assert(!cw_cocoa_dialog_append(&selected,"relative.ct",11));
    assert(!cw_cocoa_dialog_append(&selected,"/bad\0path",9));
    assert(!cw_cocoa_dialog_append(&selected,"/",CW_COCOA_TEXT_LIMIT));
    assert(!loop.count && selected.count==1 && selected.total==2049);
    assert(cw_cocoa_dialog_append(&selected,second_path,sizeof(second_path)-1u));
    free(result); // The staged paths own their bytes.
    assert(cw_cocoa_dialog_results(&first,43,&selected)&&loop.count==4);
    offset=0;
    for(size_t i=0;i<3;i++) {
        CwEvent *fragment=&loop.events[i];
        assert(fragment->code==43&&fragment->window==first.token&&fragment->a==1);
        assert(fragment->b==(i<2)&&fragment->modifiers==(i==2));
        assert(memcmp(fragment->text,selected.bytes+offset,fragment->length)==0);
        offset+=fragment->length;
    }
    assert(offset==2049&&loop.events[3].a==1&&loop.events[3].code==43&&!loop.events[3].b&&!loop.events[3].modifiers);
    assert(loop.events[3].length==sizeof(second_path)-1u&&memcmp(loop.events[3].text,second_path,sizeof(second_path)-1u)==0);
    // Fewer slots than the full result may not leave a partial selection.
    assert(cw_cocoa_reserve(&loop,CW_COCOA_QUEUE_LIMIT-loop.count));
    loop.count=CW_COCOA_QUEUE_LIMIT-3u;
    assert(!cw_cocoa_dialog_results(&first,44,&selected)&&loop.count==CW_COCOA_QUEUE_LIMIT-3u&&loop.failed);
    free(selected.bytes);free(loop.events);
    CwCocoaDialog *dialog=calloc(1,sizeof(*dialog));assert(dialog);atomic_init(&dialog->references,1);
    CwCocoaDialogBlock source={.dialog=dialog},copy={0};
    cw_cocoa_block_copy(&copy,&source);assert(atomic_load(&dialog->references)==2);
    cw_cocoa_dialog_unref(dialog); // Simulate owner/loop gone while the native completion is pending.
    cw_cocoa_dialog_complete(&copy,1); // No loop, panel or host access; no delivery to a replacement window.
    assert(dialog->completed&&atomic_load(&dialog->references)==1);
    cw_cocoa_dialog_complete(&copy,1);assert(atomic_load(&dialog->references)==1);
    cw_cocoa_block_dispose(&copy);
    loop=(CwCocoaLoop){0};
    dialog=calloc(1,sizeof(*dialog));assert(dialog);atomic_init(&dialog->references,1);
    dialog->loop=&loop;dialog->owner=12;dialog->listed=1;loop.dialogs=dialog;
    source=(CwCocoaDialogBlock){.dialog=dialog};cw_cocoa_block_copy(&copy,&source);
    cw_cocoa_cancel_dialogs(&loop,99);assert(loop.dialogs==dialog);
    cw_cocoa_cancel_dialogs(&loop,12);assert(!loop.dialogs&&!dialog->loop&&atomic_load(&dialog->references)==1);
    cw_cocoa_dialog_complete(&copy,0);cw_cocoa_block_dispose(&copy);
    assert(cw_cocoa_pad_normal(1.5,0)==1&&cw_cocoa_pad_normal(-1.5,0)==-1);
    assert(cw_cocoa_pad_normal(-0.2,1)==0&&cw_cocoa_pad_normal(NAN,0)==0);
    loop=(CwCocoaLoop){0};first=(CwCocoaWindow){.loop=&loop,.token=11,.live=1};
    second=(CwCocoaWindow){.loop=&loop,.token=22,.live=1};
    loop.windows=&first;first.next=&second;
    CwCocoaPad pad={.id=73,.name="Controller 🥕"};
    CwCocoaPadSample sample={0};sample.pressed=(1u<<0)|(1u<<6);sample.buttons[0]=1;sample.buttons[6]=0.5;
    sample.axes[1]=-0.25;sample.axes[4]=0.5;
    assert(cw_cocoa_pad_sample(&loop,&first,&pad,&sample));
    assert(loop.count==5&&loop.events[0].kind==CW_GAMEPAD&&loop.events[0].a==0&&loop.events[0].code==73);
    assert(loop.events[0].window==11&&strcmp(loop.events[0].text,"Controller 🥕")==0);
    assert(loop.events[1].a==2&&loop.events[1].scan==0&&loop.events[1].b==1);
    assert(loop.events[2].scan==6&&loop.events[2].x==0.5);
    assert(loop.events[3].a==3&&loop.events[3].scan==1&&loop.events[3].x==-0.25);
    assert(loop.events[4].scan==4&&loop.events[4].x==0.5);
    assert(cw_cocoa_pad_sample(&loop,&first,&pad,&sample)&&loop.count==5); // no duplicate samples
    assert(cw_cocoa_pad_sample(&loop,&second,&pad,&sample)&&loop.count==11);
    assert(loop.events[5].a==1&&loop.events[5].window==11&&loop.events[5].code==73);
    assert(loop.events[6].a==0&&loop.events[6].window==22&&loop.events[6].code==73);
    assert(cw_cocoa_pad_disconnect(&loop,&pad)&&loop.count==12);
    assert(loop.events[11].a==1&&loop.events[11].window==22&&!pad.owner);
    assert(cw_cocoa_pad_disconnect(&loop,&pad)&&loop.count==12);
    assert(cw_cocoa_reserve(&loop,CW_COCOA_QUEUE_LIMIT-loop.count));loop.count=CW_COCOA_QUEUE_LIMIT;
    assert(!cw_cocoa_pad_sample(&loop,&first,&pad,&sample)&&!pad.owner&&loop.failed);
    free(loop.events);
    loop=(CwCocoaLoop){0};first=(CwCocoaWindow){.loop=&loop,.token=11,.live=1};
    second=(CwCocoaWindow){.loop=&loop,.token=22,.live=1};
    CwCocoaTouchState touch_a={0},touch_b={0};first.touch=&touch_a;second.touch=&touch_b;
    CwCocoaContact *primary=&touch_a.slots[0],*secondary=&touch_a.slots[1],*other=&touch_b.slots[0];
    assert(!cw_cocoa_touch_stage(&first,&touch_a,primary,CW_TOUCH_MOVE,(CwCocoaPoint){1,2}));
    assert(cw_cocoa_touch_stage(&first,&touch_a,primary,CW_TOUCH_START,(CwCocoaPoint){2,4}));
    uint32_t first_id=primary->id;
    assert(first_id&&!primary->published&&!loop.count); // no events before AppKit recognition
    assert(!cw_cocoa_touch_stage(&first,&touch_a,primary,CW_TOUCH_START,(CwCocoaPoint){2,4}));
    assert(cw_cocoa_touch_stage(&first,&touch_a,secondary,CW_TOUCH_START,(CwCocoaPoint){-3,6}));
    uint32_t second_id=secondary->id;
    assert(second_id!=first_id&&cw_cocoa_touch_active(&touch_a));
    assert(cw_cocoa_touch_publish(&first,&touch_a)&&loop.count==2&&primary->published&&secondary->published);
    assert(loop.events[0].kind==CW_TOUCH&&loop.events[0].a==CW_TOUCH_START&&loop.events[0].code==first_id);
    assert(loop.events[1].code==second_id&&loop.events[1].x==-3&&loop.events[1].y==6);
    assert(cw_cocoa_touch_stage(&second,&touch_b,other,CW_TOUCH_START,(CwCocoaPoint){15,30})&&other->id!=first_id);
    assert(cw_cocoa_touch_publish(&second,&touch_b)&&loop.events[2].window==22);
    assert(cw_cocoa_touch_stage(&first,&touch_a,primary,CW_TOUCH_MOVE,(CwCocoaPoint){10,20}));
    assert(!cw_cocoa_touch_stage(&first,&touch_a,primary,CW_TOUCH_MOVE,(CwCocoaPoint){10,20}));
    assert(cw_cocoa_touch_stage(&first,&touch_a,primary,CW_TOUCH_END,(CwCocoaPoint){NAN,NAN}));
    assert(!cw_cocoa_touch_stage(&first,&touch_a,primary,CW_TOUCH_MOVE,(CwCocoaPoint){30,40}));
    assert(cw_cocoa_touch_publish(&first,&touch_a)&&!primary->id&&loop.count==5);
    assert(loop.events[4].a==CW_TOUCH_END&&loop.events[4].code==first_id&&loop.events[4].x==10&&loop.events[4].y==20);
    assert(cw_cocoa_touch_stage(&first,&touch_a,primary,CW_TOUCH_START,(CwCocoaPoint){44,66})&&primary->id!=first_id);
    cw_cocoa_touch_cancel(&first,1); // only published contacts cancel; pending new start is invisible
    assert(loop.count==6&&loop.events[5].a==CW_TOUCH_CANCEL&&loop.events[5].code==second_id&&loop.events[5].window==11);
    assert(!cw_cocoa_touch_active(&touch_a)&&cw_cocoa_touch_active(&touch_b));
    second.live=0;cw_cocoa_touch_cancel(&second,1);
    assert(loop.count==6&&!other->id);
    assert(cw_cocoa_touch_stage(&first,&touch_a,primary,CW_TOUCH_START,(CwCocoaPoint){2,4}));
    assert(cw_cocoa_reserve(&loop,CW_COCOA_QUEUE_LIMIT-loop.count));loop.count=CW_COCOA_QUEUE_LIMIT;
    assert(!cw_cocoa_touch_publish(&first,&touch_a)&&!primary->published&&loop.failed);
    cw_cocoa_touch_cancel(&first,0);assert(!primary->id);
    free(loop.events);
    cw_cocoa_touch_run_mode = &touch_pumps;
    cw_cocoa_touch_run_mode_once = fake_touch_pump;
    loop=(CwCocoaLoop){0};
    cw_cocoa_touch_pump(&loop); assert(!touch_pumps);
    cw_cocoa_api.capabilities |= CW_CAP_TOUCH;
    cw_cocoa_touch_pump(&loop); assert(touch_pumps==1);
    loop.closing=1; cw_cocoa_touch_pump(&loop); assert(touch_pumps==1);
    puts("Cocoa pure transport tests passed (no AppKit runtime)");
}
