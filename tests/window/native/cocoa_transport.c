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
    assert(offset==2049);free(result);free(loop.events);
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
    puts("Cocoa pure transport tests passed (no AppKit runtime)");
}
