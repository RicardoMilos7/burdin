/* Host bridge for the official fonts package. A Font owns everything here:
 * library handles, font bytes, shaping buffer and temporary bitmap. No global
 * mutable state, compile-time paths, font downloads or callbacks into Carrot. */
#ifdef _WIN32
#define _CRT_SECURE_NO_WARNINGS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#else
#include <dlfcn.h>
#endif
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "font_abi.h"

#define CF_MAX_FILE (256u * 1024u * 1024u)
#define CF_MAX_EDGE 4096u

#ifdef _WIN32
typedef HMODULE cf_lib;
static cf_lib cf_load(const char *name) {
    return LoadLibraryExA(name, NULL, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
}
static void cf_unload(cf_lib lib) { if (lib) FreeLibrary(lib); }
static int cf_symbol(cf_lib lib, const char *name, void *target) {
    FARPROC symbol = GetProcAddress(lib, name);
    if (!symbol) return 0;
    memcpy(target, &symbol, sizeof symbol);
    return 1;
}
#else
typedef void *cf_lib;
static cf_lib cf_load(const char *name) { return dlopen(name, RTLD_LOCAL | RTLD_NOW); }
static void cf_unload(cf_lib lib) { if (lib) dlclose(lib); }
static int cf_symbol(cf_lib lib, const char *name, void *target) {
    void *symbol = dlsym(lib, name);
    if (!symbol) return 0;
    memcpy(target, &symbol, sizeof symbol);
    return 1;
}
#endif

typedef struct {
    cf_lib hb, ft;
    cf_api api;
    void *library, *face, *font, *buffer;
    unsigned char *bytes, *pixels;
    size_t length, capacity;
    int32_t scale;
} cf_font;

static int cf_bind(cf_font *f) {
#ifdef _WIN32
    f->hb = cf_load("harfbuzz.dll");
    if (!f->hb) f->hb = cf_load("libharfbuzz-0.dll");
    f->ft = cf_load("freetype.dll");
    if (!f->ft) f->ft = cf_load("libfreetype-6.dll");
#elif defined(__APPLE__)
    f->hb = cf_load("libharfbuzz.0.dylib");
    if (!f->hb) f->hb = cf_load("/opt/homebrew/lib/libharfbuzz.0.dylib");
    if (!f->hb) f->hb = cf_load("/usr/local/lib/libharfbuzz.0.dylib");
    f->ft = cf_load("libfreetype.6.dylib");
    if (!f->ft) f->ft = cf_load("/opt/homebrew/lib/libfreetype.6.dylib");
    if (!f->ft) f->ft = cf_load("/usr/local/lib/libfreetype.6.dylib");
#else
    f->hb = cf_load("libharfbuzz.so.0");
    f->ft = cf_load("libfreetype.so.6");
#endif
    if (!f->hb || !f->ft) return 0;
#define CF_BIND(lib, member) if (!cf_symbol(f->lib, #member, &f->api.member)) return 0
    CF_BIND(ft, FT_Init_FreeType);
    CF_BIND(ft, FT_Done_FreeType);
    CF_BIND(ft, FT_New_Memory_Face);
    CF_BIND(ft, FT_Done_Face);
    CF_BIND(ft, FT_Set_Char_Size);
    CF_BIND(ft, FT_Load_Glyph);
    CF_BIND(hb, hb_blob_create);
    CF_BIND(hb, hb_blob_destroy);
    CF_BIND(hb, hb_face_create);
    cf_symbol(f->hb, "hb_ft_face_create_referenced", &f->api.hb_ft_face_create_referenced);
    CF_BIND(hb, hb_face_destroy);
    CF_BIND(hb, hb_face_get_glyph_count);
    CF_BIND(hb, hb_font_create);
    CF_BIND(hb, hb_font_destroy);
    CF_BIND(hb, hb_ot_font_set_funcs);
    CF_BIND(hb, hb_font_set_scale);
    CF_BIND(hb, hb_font_get_h_extents);
    CF_BIND(hb, hb_font_get_nominal_glyph);
    CF_BIND(hb, hb_buffer_create);
    CF_BIND(hb, hb_buffer_destroy);
    CF_BIND(hb, hb_buffer_clear_contents);
    CF_BIND(hb, hb_buffer_add_utf8);
    CF_BIND(hb, hb_buffer_set_direction);
    CF_BIND(hb, hb_buffer_guess_segment_properties);
    CF_BIND(hb, hb_buffer_allocation_successful);
    CF_BIND(hb, hb_buffer_get_glyph_infos);
    CF_BIND(hb, hb_buffer_get_glyph_positions);
    CF_BIND(hb, hb_shape);
#undef CF_BIND
    return 1;
}

static int cf_read(cf_font *f, FILE *file) {
    if (!file) return 0;
    long len = 0;
    if (fseek(file, 0, SEEK_END) == 0) len = ftell(file);
    if (len <= 0 || len > (long)CF_MAX_FILE || fseek(file, 0, SEEK_SET) != 0) {
        fclose(file);
        return 0;
    }
    unsigned char *bytes = (unsigned char *)malloc((size_t)len);
    int ok = bytes && fread(bytes, 1, (size_t)len, file) == (size_t)len;
    fclose(file);
    if (!ok) {
        free(bytes);
        return 0;
    }
    f->bytes = bytes;
    f->length = (size_t)len;
    return 1;
}

#if defined(__linux__)
/* Resolve the user's sans-serif alias through the local fontconfig database.
 * Some headless images have fonts but no fontconfig, so this is optional. */
static int cf_fontconfig(cf_font *f, int *index) {
    cf_lib lib = cf_load("libfontconfig.so.1");
    if (!lib) return 0;
    int ok = 0;
    void *(*config_create)(void);
    void (*config_destroy)(void *);
    void *(*parse)(const unsigned char *);
    int (*substitute)(void *, void *, int);
    void (*defaults)(void *);
    void *(*match)(void *, void *, int *);
    int (*get_string)(void *, const char *, int, unsigned char **);
    int (*get_number)(void *, const char *, int, int *);
    void (*destroy)(void *);
    if (cf_symbol(lib, "FcInitLoadConfigAndFonts", &config_create) &&
        cf_symbol(lib, "FcConfigDestroy", &config_destroy) &&
        cf_symbol(lib, "FcNameParse", &parse) &&
        cf_symbol(lib, "FcConfigSubstitute", &substitute) &&
        cf_symbol(lib, "FcDefaultSubstitute", &defaults) &&
        cf_symbol(lib, "FcFontMatch", &match) &&
        cf_symbol(lib, "FcPatternGetString", &get_string) &&
        cf_symbol(lib, "FcPatternGetInteger", &get_number) &&
        cf_symbol(lib, "FcPatternDestroy", &destroy)) {
        void *config = config_create();
        void *pattern = parse((const unsigned char *)"sans-serif");
        if (config && pattern && substitute(config, pattern, 0)) {
            defaults(pattern);
            int result = 0;
            void *found = match(config, pattern, &result);
            if (found) {
                unsigned char *path = NULL;
                if (get_string(found, "file", 0, &path) == 0 && path) {
                    ok = cf_read(f, fopen((const char *)path, "rb"));
                    if (ok) get_number(found, "index", 0, index);
                }
                destroy(found);
            }
        }
        if (pattern) destroy(pattern);
        if (config) config_destroy(config);
    }
    cf_unload(lib);
    return ok;
}
#endif

static int cf_system(cf_font *f, int *index) {
    *index = 0;
#ifdef _WIN32
    WCHAR path[MAX_PATH + 32];
    UINT length = GetWindowsDirectoryW(path, MAX_PATH);
    if (!length || length >= MAX_PATH) return 0;
    static const WCHAR suffix[] = L"\\Fonts\\segoeui.ttf";
    memcpy(path + length, suffix, sizeof suffix);
    return cf_read(f, _wfopen(path, L"rb"));
#elif defined(__APPLE__)
    return cf_read(f, fopen("/System/Library/Fonts/Supplemental/Arial.ttf", "rb")) ||
           cf_read(f, fopen("/System/Library/Fonts/Helvetica.ttc", "rb"));
#else
#ifdef __linux__
    if (cf_fontconfig(f, index)) return 1;
#endif
    return cf_read(f, fopen("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "rb")) ||
           cf_read(f, fopen("/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf", "rb")) ||
           cf_read(f, fopen("/system/fonts/Roboto-Regular.ttf", "rb"));
#endif
}

void carrot_fonts_close(cf_font *f) {
    if (!f) return;
    if (f->buffer) f->api.hb_buffer_destroy(f->buffer);
    if (f->font) f->api.hb_font_destroy(f->font);
    if (f->face) f->api.FT_Done_Face(f->face);
    if (f->library) f->api.FT_Done_FreeType(f->library);
    free(f->bytes);
    free(f->pixels);
    cf_unload(f->hb);
    cf_unload(f->ft);
    free(f);
}

cf_font *carrot_fonts_open(const unsigned char *bytes, size_t len, int32_t scale, int32_t *status) {
    *status = 1;
    if (scale < 64 || scale > 512 * 64 || len > CF_MAX_FILE) return NULL;
    cf_font *f = (cf_font *)calloc(1, sizeof *f);
    if (!f) return NULL;
    int index = 0;
    if (!cf_bind(f)) goto fail;
    f->scale = scale;
    *status = 2;
    if (bytes) {
        if (!len) goto fail;
        f->bytes = (unsigned char *)malloc(len);
        if (!f->bytes) goto fail;
        memcpy(f->bytes, bytes, len);
        f->length = len;
    } else if (!cf_system(f, &index)) goto fail;
    if (f->api.FT_Init_FreeType(&f->library) ||
        f->api.FT_New_Memory_Face(f->library, f->bytes, (long)f->length, index, &f->face) ||
        f->api.FT_Set_Char_Size(f->face, 0, scale, 72, 72)) goto fail;
    /* HB_MEMORY_MODE_READONLY. Both engines reference the same owned bytes. */
    void *blob = f->api.hb_blob_create((const char *)f->bytes, (unsigned)f->length, 1, NULL, NULL);
    void *face = f->api.hb_face_create(blob, (unsigned)index);
    f->api.hb_blob_destroy(blob);
    /* FreeType can decompress formats such as WOFF2 that hb_face_create
     * does not open as an SFNT blob. Use its table callback when available. */
    if (!f->api.hb_face_get_glyph_count(face) && f->api.hb_ft_face_create_referenced) {
        f->api.hb_face_destroy(face);
        face = f->api.hb_ft_face_create_referenced(f->face);
    }
    unsigned glyphs = f->api.hb_face_get_glyph_count(face);
    f->font = f->api.hb_font_create(face);
    f->api.hb_face_destroy(face);
    if (!glyphs || !f->font) goto fail;
    f->api.hb_ot_font_set_funcs(f->font);
    f->api.hb_font_set_scale(f->font, scale, scale);
    f->buffer = f->api.hb_buffer_create();
    if (!f->buffer || !f->api.hb_buffer_allocation_successful(f->buffer)) goto fail;
    *status = 0;
    return f;
fail:
    carrot_fonts_close(f);
    return NULL;
}

void carrot_fonts_metrics(cf_font *f, int32_t *ascent, int32_t *descent) {
    cf_extents ext = {0};
    if (f->api.hb_font_get_h_extents(f->font, &ext) && ext.ascent > 0 && ext.descent <= 0 &&
        ext.descent != INT32_MIN) {
        *ascent = ext.ascent;
        *descent = -ext.descent;
    } else {
        *ascent = f->scale;
        *descent = f->scale / 4;
    }
}

int32_t carrot_fonts_has(cf_font *f, uint32_t scalar) {
    uint32_t id = 0;
    return f->api.hb_font_get_nominal_glyph(f->font, scalar, &id) && id != 0;
}

int32_t carrot_fonts_shape(cf_font *f, const unsigned char *data, size_t bytes, int32_t rtl, cf_shape *out) {
    if (!data || !bytes || bytes > INT_MAX) return 0;
    cf_api *a = &f->api;
    a->hb_buffer_clear_contents(f->buffer);
    a->hb_buffer_add_utf8(f->buffer, (const char *)data, (int)bytes, 0, (int)bytes);
    a->hb_buffer_set_direction(f->buffer, rtl ? 5 : 4); /* HB_DIRECTION_RTL/LTR */
    a->hb_buffer_guess_segment_properties(f->buffer);
    a->hb_shape(f->font, f->buffer, NULL, 0);
    if (!a->hb_buffer_allocation_successful(f->buffer)) return 0;
    unsigned n = 0, m = 0;
    out->info = a->hb_buffer_get_glyph_infos(f->buffer, &n);
    out->positions = a->hb_buffer_get_glyph_positions(f->buffer, &m);
    if (n != m || (n && (!out->info || !out->positions))) return 0;
    out->count = n;
    out->width = 0;
    for (unsigned i = 0; i < n; ++i) out->width += out->positions[i].dx;
    return 1;
}

const unsigned char *carrot_fonts_bitmap(cf_font *f, uint32_t id, int32_t *box) {
    /* FT_LOAD_NO_HINTING | FT_LOAD_RENDER | FT_LOAD_NO_BITMAP */
    if (f->api.FT_Load_Glyph(f->face, id, 2 | 4 | 8)) return NULL;
    cf_face_prefix face;
    cf_slot_prefix slot;
    memcpy(&face, f->face, sizeof face);
    if (!face.slot) return NULL;
    memcpy(&slot, face.slot, sizeof slot);
    const cf_bitmap *b = &slot.bitmap;
    if (b->pixel_mode != 2 || b->num_grays != 256 || !b->buffer || !b->width || !b->rows ||
        b->width > CF_MAX_EDGE || b->rows > CF_MAX_EDGE || b->pitch < (int)b->width) return NULL;
    const size_t size = (size_t)b->width * b->rows;
    if (f->capacity < size) {
        unsigned char *pixels = (unsigned char *)realloc(f->pixels, size);
        if (!pixels) return NULL;
        f->pixels = pixels;
        f->capacity = size;
    }
    for (unsigned row = 0; row < b->rows; ++row)
        memcpy(f->pixels + (size_t)row * b->width, b->buffer + (size_t)row * b->pitch, b->width);
    box[0] = (int32_t)b->width;
    box[1] = (int32_t)b->rows;
    box[2] = slot.left;
    box[3] = slot.top;
    return f->pixels;
}
