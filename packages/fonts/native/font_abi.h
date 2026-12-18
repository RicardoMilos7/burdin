#ifndef CARROT_FONT_ABI_H
#define CARROT_FONT_ABI_H

#include <stdint.h>
#include <stddef.h>

/* Public, stable C ABI subset. No HarfBuzz or FreeType development headers are
 * needed on the build host. The open-source libraries themselves are not copied.
 * See https://harfbuzz.github.io/harfbuzz-hb-buffer.html and the FreeType
 * reference for FT_FaceRec, FT_GlyphSlotRec and FT_Bitmap. Long is deliberately
 * C long (32-bit on Windows, even on win64), not intptr_t. */
typedef struct {
    uint32_t id, mask, cluster, reserved[2];
} cf_info;

typedef struct {
    int32_t dx, dy, x, y;
    uint32_t reserved;
} cf_position;

typedef struct {
    int32_t ascent, descent, line_gap, reserved[9];
} cf_extents;

typedef struct {
    unsigned rows, width;
    int pitch;
    unsigned char *buffer;
    unsigned short num_grays;
    unsigned char pixel_mode, palette_mode;
    void *palette;
} cf_bitmap;

typedef struct {
    void *library, *face, *next;
    unsigned index;
    void *data;
    void (*finalize)(void *);
    long metrics[8], linear_h, linear_v, advance[2];
    unsigned format;
    cf_bitmap bitmap;
    int left, top;
} cf_slot_prefix;

typedef struct {
    long face_count, face_index, flags, style_flags, glyph_count;
    char *family, *style;
    int strike_count;
    void *strikes;
    int charmap_count;
    void *charmaps;
    void *data;
    void (*finalize)(void *);
    long bounds[4];
    unsigned short units;
    short ascent, descent, height, max_h, max_v, underline, underline_thickness;
    void *slot;
} cf_face_prefix;

/* The Carrot caller copies the data before any other operation on this face. */
typedef struct {
    const cf_info *info;
    const cf_position *positions;
    size_t count;
    int64_t width;
} cf_shape;

typedef struct {
    int (*FT_Init_FreeType)(void **);
    int (*FT_Done_FreeType)(void *);
    int (*FT_New_Memory_Face)(void *, const unsigned char *, long, long, void **);
    int (*FT_Done_Face)(void *);
    int (*FT_Set_Char_Size)(void *, long, long, unsigned, unsigned);
    int (*FT_Load_Glyph)(void *, unsigned, int32_t);
    int (*FT_Render_Glyph)(void *, int);

    void *(*hb_blob_create)(const char *, unsigned, int, void *, void (*)(void *));
    void (*hb_blob_destroy)(void *);
    void *(*hb_face_create)(void *, unsigned);
    void *(*hb_ft_face_create_referenced)(void *);
    void (*hb_face_destroy)(void *);
    unsigned (*hb_face_get_glyph_count)(void *);
    void *(*hb_font_create)(void *);
    void (*hb_font_destroy)(void *);
    void (*hb_ot_font_set_funcs)(void *);
    void (*hb_font_set_scale)(void *, int, int);
    int (*hb_font_get_h_extents)(void *, cf_extents *);
    int (*hb_font_get_nominal_glyph)(void *, uint32_t, uint32_t *);
    void *(*hb_unicode_funcs_get_default)(void);
    uint32_t (*hb_unicode_script)(void *, uint32_t);
    void *(*hb_buffer_create)(void);
    void (*hb_buffer_destroy)(void *);
    void (*hb_buffer_clear_contents)(void *);
    void (*hb_buffer_add_utf8)(void *, const char *, int, unsigned, int);
    void (*hb_buffer_set_direction)(void *, int);
    void (*hb_buffer_guess_segment_properties)(void *);
    int (*hb_buffer_allocation_successful)(void *);
    const cf_info *(*hb_buffer_get_glyph_infos)(void *, unsigned *);
    const cf_position *(*hb_buffer_get_glyph_positions)(void *, unsigned *);
    void (*hb_shape)(void *, void *, const void *, unsigned);
} cf_api;

#endif
