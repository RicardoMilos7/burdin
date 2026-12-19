/* Host bridge for the official fonts package. A Font owns everything here:
 * library handles, font bytes, shaping buffer and temporary bitmap. No global
 * mutable state, compile-time paths, font downloads or callbacks into Carrot. */
#ifdef _WIN32
#define _CRT_SECURE_NO_WARNINGS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <wchar.h>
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
#define CF_MAX_COLOR_EDGE 1024u
#define CF_MAX_FALLBACKS 15u
#define CF_MAX_DISCOVERIES 32u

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

/* A nonempty override names one explicit provider. Never fall back to a
 * different library when it cannot load. Windows reads the process's UTF-16
 * environment directly, so non-ASCII installation paths remain lossless. */
static cf_lib cf_provider(const char *variable, const char *const *names, size_t count) {
#ifdef _WIN32
    wchar_t key[64];
    const size_t length = strlen(variable);
    if (length >= sizeof key / sizeof *key) return NULL;
    for (size_t i = 0; i <= length; ++i) key[i] = (unsigned char)variable[i];
    DWORD needed = GetEnvironmentVariableW(key, NULL, 0);
    if (needed > 1) {
        if (needed > 32768) return NULL;
        wchar_t *path = (wchar_t *)malloc((size_t)needed * sizeof *path);
        if (!path) return NULL;
        DWORD copied = GetEnvironmentVariableW(key, path, needed);
        cf_lib lib = copied && copied < needed
            ? LoadLibraryExW(path, NULL, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) : NULL;
        free(path);
        return lib;
    }
#else
    const char *path = getenv(variable);
    if (path && *path) return cf_load(path);
#endif
    for (size_t i = 0; i < count; ++i) {
        cf_lib lib = cf_load(names[i]);
        if (lib) return lib;
    }
    return NULL;
}

typedef struct cf_font {
    cf_lib hb, ft;
    cf_api api;
    void *library, *face, *font, *buffer;
    unsigned char *bytes, *pixels;
    size_t length, capacity;
    int32_t scale, hinting;
    struct cf_font *fallback[CF_MAX_FALLBACKS];
    size_t family_bytes;
    unsigned count, attempts, discover;
    uint32_t missing[CF_MAX_DISCOVERIES];
} cf_font;

static int cf_bind(cf_font *f) {
#ifdef _WIN32
    static const char *const hb[] = {"harfbuzz.dll", "libharfbuzz-0.dll"};
    static const char *const ft[] = {"freetype.dll", "libfreetype-6.dll"};
#elif defined(__APPLE__)
    static const char *const hb[] = {
        "libharfbuzz.0.dylib", "/opt/homebrew/lib/libharfbuzz.0.dylib", "/usr/local/lib/libharfbuzz.0.dylib"
    };
    static const char *const ft[] = {
        "libfreetype.6.dylib", "/opt/homebrew/lib/libfreetype.6.dylib", "/usr/local/lib/libfreetype.6.dylib"
    };
#else
    static const char *const hb[] = {"libharfbuzz.so.0"};
    static const char *const ft[] = {"libfreetype.so.6"};
#endif
    f->hb = cf_provider("CARROT_HARFBUZZ_LIBRARY", hb, sizeof hb / sizeof *hb);
    f->ft = cf_provider("CARROT_FREETYPE_LIBRARY", ft, sizeof ft / sizeof *ft);
    if (!f->hb || !f->ft) return 0;
#define CF_BIND(lib, member) if (!cf_symbol(f->lib, #member, &f->api.member)) return 0
    CF_BIND(ft, FT_Init_FreeType);
    CF_BIND(ft, FT_Done_FreeType);
    CF_BIND(ft, FT_New_Memory_Face);
    CF_BIND(ft, FT_Done_Face);
    CF_BIND(ft, FT_Set_Char_Size);
    CF_BIND(ft, FT_Load_Glyph);
    CF_BIND(ft, FT_Render_Glyph);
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
    CF_BIND(hb, hb_unicode_funcs_get_default);
    CF_BIND(hb, hb_unicode_script);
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
static int cf_fontconfig(cf_font *f, int *index, uint32_t scalar) {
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
        char name[64] = "sans-serif";
        if (scalar) snprintf(name, sizeof name, "sans-serif:charset=%x:scalable=true", (unsigned)scalar);
        void *pattern = parse((const unsigned char *)name);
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

static int cf_system(cf_font *f, int *index, uint32_t scalar) {
    *index = 0;
#ifdef _WIN32
    WCHAR path[MAX_PATH + 64];
    UINT length = GetWindowsDirectoryW(path, MAX_PATH);
    if (!length || length >= MAX_PATH) return 0;
    const WCHAR *suffix = L"\\Fonts\\segoeui.ttf";
    if (scalar >= 0x0900 && scalar < 0x0E00) suffix = L"\\Fonts\\Nirmala.ttf";
    else if (scalar >= 0x0590 && scalar < 0x0900) suffix = L"\\Fonts\\tahoma.ttf";
    else if (scalar >= 0xAC00 && scalar <= 0xD7AF) suffix = L"\\Fonts\\malgun.ttf";
    else if (scalar >= 0x3000 && scalar <= 0x9FFF) suffix = L"\\Fonts\\YuGothM.ttc";
    else if (scalar >= 0x1F000) suffix = L"\\Fonts\\seguiemj.ttf";
    else if (scalar) suffix = L"\\Fonts\\seguisym.ttf";
    memcpy(path + length, suffix, (wcslen(suffix) + 1) * sizeof(WCHAR));
    return cf_read(f, _wfopen(path, L"rb"));
#elif defined(__APPLE__)
    if (scalar >= 0x0900 && scalar < 0x0980)
        return cf_read(f, fopen("/System/Library/Fonts/Supplemental/Devanagari Sangam MN.ttc", "rb")) ||
               cf_read(f, fopen("/System/Library/Fonts/Kohinoor.ttc", "rb"));
    if (scalar >= 0x0600 && scalar < 0x0900)
        return cf_read(f, fopen("/System/Library/Fonts/GeezaPro.ttc", "rb"));
    if (scalar >= 0x3000 && scalar <= 0x9FFF)
        return cf_read(f, fopen("/System/Library/Fonts/PingFang.ttc", "rb"));
    return cf_read(f, fopen("/System/Library/Fonts/Supplemental/Arial.ttf", "rb")) ||
           cf_read(f, fopen("/System/Library/Fonts/Helvetica.ttc", "rb"));
#else
#ifdef __linux__
    if (cf_fontconfig(f, index, scalar)) return 1;
#endif
    if (scalar >= 0x0900 && scalar < 0x0980)
        return cf_read(f, fopen("/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf", "rb"));
    if (scalar >= 0x0600 && scalar < 0x0900)
        return cf_read(f, fopen("/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf", "rb")) ||
               cf_read(f, fopen("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "rb"));
    return cf_read(f, fopen("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "rb")) ||
           cf_read(f, fopen("/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf", "rb")) ||
           cf_read(f, fopen("/system/fonts/Roboto-Regular.ttf", "rb"));
#endif
}

void carrot_fonts_close(cf_font *f) {
    if (!f) return;
    for (unsigned i = 0; i < f->count; ++i) carrot_fonts_close(f->fallback[i]);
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

/* Configuration belongs to the owned family, not a global FreeType setting.
 * Call before giving a font to a glyph cache; HarfBuzz's OT advances stay unhinted. */
void carrot_fonts_hinting(cf_font *f, int32_t mode) {
    if (!f || mode < 0 || mode > 2) return;
    f->hinting = mode;
    for (unsigned i = 0; i < f->count; ++i) carrot_fonts_hinting(f->fallback[i], mode);
}

static int32_t cf_raster_flags(const cf_font *f) {
    /* FT_LOAD_RENDER | FT_LOAD_NO_BITMAP, with one optional hinting target. */
    int32_t flags = 4 | 8;
    if (f->hinting == 0) flags |= 2;            /* FT_LOAD_NO_HINTING */
    if (f->hinting == 1) flags |= (1L << 16);   /* FT_LOAD_TARGET_LIGHT */
    return flags;                              /* otherwise FT_LOAD_TARGET_NORMAL */
}

static cf_font *cf_open(const unsigned char *bytes, size_t len, int32_t scale, uint32_t scalar,
                        uint32_t requested_index, int32_t *status) {
    *status = 4;
    /* Upper bits select named variable instances in FT/HB, not collection faces. */
    if (requested_index > 65535 || (!bytes && requested_index)) return NULL;
    *status = 1;
    if (scale < 64 || scale > 512 * 64 || len > CF_MAX_FILE) return NULL;
    cf_font *f = (cf_font *)calloc(1, sizeof *f);
    if (!f) return NULL;
    int index = (int)requested_index;
    if (!cf_bind(f)) goto fail;
    f->scale = scale;
    f->hinting = 1; /* Light grayscale hinting by default. */
    *status = 2;
    if (bytes) {
        if (!len) goto fail;
        f->bytes = (unsigned char *)malloc(len);
        if (!f->bytes) goto fail;
        memcpy(f->bytes, bytes, len);
        f->length = len;
    } else if (!cf_system(f, &index, scalar)) goto fail;
    f->discover = bytes == NULL && !scalar;
    f->family_bytes = f->length;
    if (f->api.FT_Init_FreeType(&f->library)) goto fail;
    if (f->api.FT_New_Memory_Face(f->library, f->bytes, (long)f->length, index, &f->face)) {
        /* Classify only an actual out-of-range face, not malformed font bytes.
         * This extra format/count probe is confined to the nonzero-index error path. */
        if (bytes && requested_index) {
            void *probe = NULL;
            if (!f->api.FT_New_Memory_Face(f->library, f->bytes, (long)f->length, -1, &probe) && probe) {
                long count = 0;
                memcpy(&count, probe, sizeof count); /* only num_faces is defined for this probe */
                if (count > 0 && (long)requested_index >= count) *status = 4;
                f->api.FT_Done_Face(probe);
            }
        }
        goto fail;
    }
    if (bytes) {
        long count = 0;
        memcpy(&count, f->face, sizeof count);
        if (count <= 0 || (long)requested_index >= count) { *status = 4; goto fail; }
    }
    if (f->api.FT_Set_Char_Size(f->face, 0, scale, 72, 72)) goto fail;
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

cf_font *carrot_fonts_open(const unsigned char *bytes, size_t len, int32_t scale, int32_t *status) {
    return cf_open(bytes, len, scale, 0, 0, status);
}

/* A collection index is always the same face in both shaping and rasterization. */
cf_font *carrot_fonts_open_index(const unsigned char *bytes, size_t len, int32_t scale,
                                uint32_t index, int32_t *status) {
    return cf_open(bytes, len, scale, 0, index, status);
}

/* Fixed six-i32 record: face count/index, 26.6 line gap, units/em, underline
 * position/thickness in design units. Names are copied through a separate bounded API. */
void carrot_fonts_details(cf_font *f, int32_t *out) {
    if (!out) return;
    memset(out, 0, 6 * sizeof *out);
    if (!f) return;
    cf_face_prefix face;
    memcpy(&face, f->face, sizeof face);
    out[0] = face.face_count > 0 && face.face_count <= INT32_MAX ? (int32_t)face.face_count : 0;
    out[1] = (int32_t)((uint32_t)face.face_index & 65535u);
    cf_extents ext = {0};
    if (f->api.hb_font_get_h_extents(f->font, &ext)) out[2] = ext.line_gap;
    if (face.units) {
        out[3] = face.units;
        out[4] = face.underline;
        out[5] = face.underline_thickness;
    }
}

/* Public hb-ot-metrics.h tag ABI. Resolve the optional query on demand
 * so old providers still open and the owned font and binding table stay
 * unchanged. The enum's maximum keeps the provider argument 32-bit. */
typedef enum {
    CF_OT_CAP_HEIGHT = 0x63706874,       /* cpht */
    CF_OT_X_HEIGHT = 0x78686774,         /* xhgt */
    CF_OT_STRIKEOUT_TOP = 0x7374726f,    /* stro */
    CF_OT_STRIKEOUT_THICKNESS = 0x73747273, /* strs */
    CF_OT_MAX_TAG = INT32_MAX
} cf_ot_metric_tag;

_Static_assert(sizeof(cf_ot_metric_tag) == sizeof(int32_t), "HarfBuzz metric tags are 32-bit");

typedef int (*cf_ot_metric_getter)(void *, cf_ot_metric_tag, int32_t *);

enum {
    CF_DESIGN_CAP = 1u,
    CF_DESIGN_X = 2u,
    CF_DESIGN_STRIKEOUT = 4u
};

/* Optional four-i32 result at the selected face's existing 26.6 scale:
 * cap height, x-height, y-up strikeout top and strikeout thickness.
 * The availability mask is separate from the numbers. In particular, a
 * top offset of zero is valid when a positive thickness is also present. */
uint32_t carrot_fonts_design_metrics(cf_font *f, int32_t *out, size_t capacity) {
    if (!out || capacity < 4) return 0;
    memset(out, 0, 4 * sizeof *out);
    cf_ot_metric_getter get = NULL;
    if (!f || !f->font || !f->hb || !cf_symbol(f->hb, "hb_ot_metrics_get_position", &get)) return 0;

    /* Never use HarfBuzz's separate synthesizing fallback query. */
    uint32_t present = 0;
    int32_t cap = 0, x = 0, top = 0, thickness = 0;
    if (get(f->font, CF_OT_CAP_HEIGHT, &cap) && cap > 0) {
        out[0] = cap;
        present |= CF_DESIGN_CAP;
    }
    if (get(f->font, CF_OT_X_HEIGHT, &x) && x > 0) {
        out[1] = x;
        present |= CF_DESIGN_X;
    }
    if (get(f->font, CF_OT_STRIKEOUT_THICKNESS, &thickness) && thickness > 0 &&
        get(f->font, CF_OT_STRIKEOUT_TOP, &top)) {
        out[2] = top;
        out[3] = thickness;
        present |= CF_DESIGN_STRIKEOUT;
    }
    return present;
}

/* No borrowed library pointer escapes: capacity includes the trailing NUL.
 * Names can be absent, non-UTF8 or truncated; the owned Carrot API decodes lossily. */
size_t carrot_fonts_name(cf_font *f, int32_t style, unsigned char *out, size_t capacity) {
    if (!out || !capacity) return 0;
    out[0] = 0;
    if (!f || (style != 0 && style != 1)) return 0;
    cf_face_prefix face;
    memcpy(&face, f->face, sizeof face);
    const char *name = style ? face.style : face.family;
    if (!name) return 0;
    size_t count = 0;
    while (count + 1 < capacity && name[count]) {
        out[count] = (unsigned char)name[count];
        ++count;
    }
    out[count] = 0;
    return count;
}

cf_font *carrot_fonts_at(cf_font *f, uint32_t slot) {
    if (slot > f->count) return NULL;
    return slot ? f->fallback[slot - 1] : f;
}

static int cf_covers(cf_font *f, uint32_t scalar) {
    uint32_t id = 0;
    return f->api.hb_font_get_nominal_glyph(f->font, scalar, &id) && id != 0;
}

/* Slots are append-only for the face's lifetime. Encoded glyph ids therefore
 * remain stable for an atlas even when a later string triggers discovery. */
static unsigned cf_add(cf_font *f, cf_font *candidate) {
    if (!candidate) return 0;
    if (f->count == CF_MAX_FALLBACKS || candidate->length > CF_MAX_FILE - f->family_bytes) {
        carrot_fonts_close(candidate);
        return 0;
    }
    carrot_fonts_hinting(candidate, f->hinting);
    f->family_bytes += candidate->length;
    f->fallback[f->count++] = candidate;
    return f->count;
}

int32_t carrot_fonts_add_index(cf_font *f, const unsigned char *bytes, size_t len, uint32_t index) {
    if (index > 65535) return 4;
    if (!f || !bytes || !len) return 2;
    if (f->count == CF_MAX_FALLBACKS || len > CF_MAX_FILE - f->family_bytes) return 3;
    int32_t status = 0;
    cf_font *candidate = cf_open(bytes, len, f->scale, 0, index, &status);
    if (!candidate) return status;
    return cf_add(f, candidate) ? 0 : 3;
}

int32_t carrot_fonts_add(cf_font *f, const unsigned char *bytes, size_t len) {
    return carrot_fonts_add_index(f, bytes, len, 0);
}

/* Joiners, variation selectors and directional controls have shaping semantics
 * but do not require a separate visible glyph in the chosen face. */
static int cf_format_control(uint32_t scalar) {
    return scalar < 32 || (scalar >= 0x200B && scalar <= 0x200F) ||
           (scalar >= 0x202A && scalar <= 0x202E) || (scalar >= 0x2060 && scalar <= 0x206F) ||
           (scalar >= 0xFE00 && scalar <= 0xFE0F) || (scalar >= 0xE0100 && scalar <= 0xE01EF);
}

static unsigned cf_select(cf_font *f, uint32_t scalar) {
    if (cf_covers(f, scalar)) return 0;
    for (unsigned i = 0; i < f->count; ++i)
        if (cf_covers(f->fallback[i], scalar)) return i + 1;
    /* Bound both retained memory and OS searches for unsupported or untrusted input. */
    if (!f->discover || f->count == CF_MAX_FALLBACKS || f->attempts == CF_MAX_DISCOVERIES ||
        cf_format_control(scalar))
        return 0;
    for (unsigned i = 0; i < f->attempts; ++i)
        if (f->missing[i] == scalar) return 0;
    f->missing[f->attempts++] = scalar;
    int32_t status = 0;
    cf_font *candidate = cf_open(NULL, 0, f->scale, scalar, 0, &status);
    if (!candidate) return 0;
    if (!cf_covers(candidate, scalar)) {
        carrot_fonts_close(candidate);
        return 0;
    }
    return cf_add(f, candidate);
}

uint64_t carrot_fonts_item(cf_font *f, uint32_t scalar, uint32_t previous) {
    uint32_t script = f->api.hb_unicode_script(f->api.hb_unicode_funcs_get_default(), scalar);
    /* Common, Inherited and Unknown: attach to the neighbouring script. */
    if (script == 0x5A797979u || script == 0x5A696E68u || script == 0x5A7A7A7Au) script = 0;
    if (!script && previous && previous <= f->count && cf_covers(f->fallback[previous - 1], scalar))
        return previous;
    return ((uint64_t)script << 32) | cf_select(f, scalar);
}

int32_t carrot_fonts_basic_latin(cf_font *f) {
    for (uint32_t c = 32; c <= 126; ++c) if (!cf_covers(f, c)) return 0;
    return 1;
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
    return cf_covers(f, scalar) || cf_select(f, scalar) != 0;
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

static int cf_shapes_cluster(cf_font *face, const unsigned char *data, size_t bytes, int32_t rtl) {
    cf_shape shaped;
    if (!carrot_fonts_shape(face, data, bytes, rtl, &shaped) || !shaped.count) return 0;
    for (size_t i = 0; i < shaped.count; ++i)
        if (!shaped.info[i].id) return 0;
    return 1;
}

/* Return UINT32_MAX to keep checking marks in the caller's UTF-8 iterator.
 * A missing nominal mark does not imply a missing glyph: HarfBuzz may compose
 * it with the base. Only then probe whole shapes, once per candidate face.
 * Never split the grapheme into separate shaping or raster slots. */
uint32_t carrot_fonts_mark(cf_font *f, uint32_t preferred, uint32_t scalar,
                           const unsigned char *data, size_t bytes, int32_t rtl) {
    cf_font *face = carrot_fonts_at(f, preferred);
    if (!face || (!f->count && !f->discover)) return preferred;
    if (cf_format_control(scalar) || cf_covers(face, scalar)) return UINT32_MAX;
    if (cf_shapes_cluster(face, data, bytes, rtl)) return preferred;
    for (unsigned slot = 0; slot <= f->count; ++slot) {
        if (slot != preferred && cf_shapes_cluster(carrot_fonts_at(f, slot), data, bytes, rtl))
            return slot;
    }
    unsigned count = f->count;
    if (f->discover) cf_select(f, scalar);
    if (f->count > count && cf_shapes_cluster(f->fallback[count], data, bytes, rtl))
        return f->count;
    return preferred;
}

/* The public caller copies this scratch buffer before the next face operation.
 * Reuse it for grayscale and colour instead of retaining a second allocation. */
static int cf_reserve_pixels(cf_font *f, size_t size) {
    if (f->capacity >= size) return 1;
    unsigned char *pixels = (unsigned char *)realloc(f->pixels, size);
    if (!pixels) return 0;
    f->pixels = pixels;
    f->capacity = size;
    return 1;
}

const unsigned char *carrot_fonts_bitmap(cf_font *f, uint32_t id, int32_t *box) {
    f = carrot_fonts_at(f, id >> 24);
    if (!f) return NULL;
    id &= 0x00FFFFFFu;
    if (f->api.FT_Load_Glyph(f->face, id, cf_raster_flags(f))) return NULL;
    cf_face_prefix face;
    cf_slot_prefix slot;
    memcpy(&face, f->face, sizeof face);
    if (!face.slot) return NULL;
    memcpy(&slot, face.slot, sizeof slot);
    const cf_bitmap *b = &slot.bitmap;
    if (b->pixel_mode != 2 || b->num_grays != 256 || !b->buffer || !b->width || !b->rows ||
        b->width > CF_MAX_EDGE || b->rows > CF_MAX_EDGE || b->pitch < (int)b->width) return NULL;
    const size_t size = (size_t)b->width * b->rows;
    if (!cf_reserve_pixels(f, size)) return NULL;
    for (unsigned row = 0; row < b->rows; ++row)
        memcpy(f->pixels + (size_t)row * b->width, b->buffer + (size_t)row * b->pitch, b->width);
    box[0] = (int32_t)b->width;
    box[1] = (int32_t)b->rows;
    box[2] = slot.left;
    box[3] = slot.top;
    return f->pixels;
}

/* FreeType's FT_PIXEL_MODE_BGRA is premultiplied. Radish textures use
 * straight RGBA, so undo premultiplication exactly once before upload. */
static unsigned char cf_straight(unsigned channel, unsigned alpha) {
    if (!alpha) return 0;
    if (channel >= alpha) return 255;
    return (unsigned char)((channel * 255u + alpha / 2u) / alpha);
}

const unsigned char *carrot_fonts_color(cf_font *f, uint32_t id, size_t limit, int32_t *box) {
    if (!f || !box || limit < 4) return NULL;
    f = carrot_fonts_at(f, id >> 24);
    if (!f) return NULL;
    cf_face_prefix face;
    memcpy(&face, f->face, sizeof face);
    /* FT_FACE_FLAG_COLOR. Do not render ordinary outline-only fonts twice. */
    if (!(face.flags & (1L << 14))) return NULL;
    /* FT_LOAD_COLOR and the family's grayscale hinting/load policy.
     * FreeType blends COLR v0 layers at the same scale as the grayscale face.
     * No strike selection, SVG renderer or COLR v1 paint interpreter here. */
    /* Keep hinting and render mode separate: COLR blending requires NORMAL
     * rendering even when the outlines request the LIGHT hinting target. */
    const int32_t flags = (1L << 20) | (cf_raster_flags(f) & ~4);
    if (f->api.FT_Load_Glyph(f->face, id & 0x00FFFFFFu, flags)) return NULL;
    memcpy(&face, f->face, sizeof face);
    if (!face.slot || f->api.FT_Render_Glyph(face.slot, 0)) return NULL;
    cf_slot_prefix slot;
    memcpy(&slot, face.slot, sizeof slot);
    const cf_bitmap *b = &slot.bitmap;
    if (b->pixel_mode != 7 || !b->buffer || !b->width || !b->rows ||
        b->width > CF_MAX_COLOR_EDGE || b->rows > CF_MAX_COLOR_EDGE ||
        b->pitch < (int)(4u * b->width)) return NULL;
    const size_t size = (size_t)b->width * b->rows * 4;
    if (size > limit || !cf_reserve_pixels(f, size)) return NULL;
    unsigned char *dst = f->pixels;
    for (unsigned y = 0; y < b->rows; ++y) {
        const unsigned char *src = b->buffer + (size_t)y * b->pitch;
        for (unsigned x = 0; x < b->width; ++x, src += 4, dst += 4) {
            dst[0] = cf_straight(src[2], src[3]);
            dst[1] = cf_straight(src[1], src[3]);
            dst[2] = cf_straight(src[0], src[3]);
            dst[3] = src[3];
        }
    }
    box[0] = (int32_t)b->width;
    box[1] = (int32_t)b->rows;
    box[2] = slot.left;
    box[3] = slot.top;
    return f->pixels;
}
