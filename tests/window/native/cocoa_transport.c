#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "../../../packages/window/native/host_cocoa.h"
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
int main(void) {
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
    char clip[16]={0};size_t written=999;
    assert(cw_cocoa_clipboard_copy("é 🌱",strlen("é 🌱"),clip,sizeof(clip),&written));
    assert(written==strlen("é 🌱")&&memcmp(clip,"é 🌱",written)==0);
    assert(!cw_cocoa_clipboard_copy("a\0b",3,clip,sizeof(clip),&written));
    assert(!cw_cocoa_clipboard_copy("abcdef",6,clip,6,&written));
    assert(cw_cocoa_clipboard_copy("",0,clip,sizeof(clip),&written)&&written==0&&clip[0]==0);
    assert(cw_cocoa_backend()->metal&&cw_cocoa_backend()->edit&&cw_cocoa_backend()->clipboard_get&&cw_cocoa_backend()->clipboard_set);
    assert(!(cw_cocoa_backend()->capabilities & (CW_CAP_DIALOGS)));
    puts("Cocoa pure transport tests passed (no AppKit runtime)");
}
