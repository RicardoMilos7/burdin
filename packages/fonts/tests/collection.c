/* Run from the repository root with locally installed HB/FT. The TTC contains
 * only the committed licensed Latin/Arabic subsets, never downloaded fonts. */
#define _POSIX_C_SOURCE 200809L
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include "../native/carrot_fonts.c"

static unsigned char *read_bytes(const char *path, size_t *length) {
    FILE *file = fopen(path, "rb");
    assert(file && !fseek(file, 0, SEEK_END));
    long n = ftell(file);
    assert(n > 0 && !fseek(file, 0, SEEK_SET));
    unsigned char *bytes = malloc((size_t)n);
    assert(bytes && fread(bytes, 1, (size_t)n, file) == (size_t)n && !fclose(file));
    *length = (size_t)n;
    return bytes;
}

static void same_shape(cf_font *a, cf_font *b, const unsigned char *text, size_t length) {
    cf_shape x, y;
    assert(carrot_fonts_shape(a, text, length, 0, &x));
    assert(carrot_fonts_shape(b, text, length, 0, &y));
    assert(x.count == y.count && x.width == y.width);
    for (size_t i = 0; i < x.count; ++i) {
        assert(x.info[i].id == y.info[i].id && x.info[i].cluster == y.info[i].cluster);
        assert(x.positions[i].dx == y.positions[i].dx && x.positions[i].dy == y.positions[i].dy);
        assert(x.positions[i].x == y.positions[i].x && x.positions[i].y == y.positions[i].y);
    }
}

static void check_design(cf_font *font, unsigned index) {
    /* Values from the existing OS/2 tables, in design units at 1000 UPEM. */
    static const int32_t declared[2][4] = {{714, 536, 322, 50}, {416, 374, 224, 50}};
    struct { int32_t before, metrics[4], after; } bounded = {7, {0}, 11};
    const uint32_t present = carrot_fonts_design_metrics(font, bounded.metrics, 4);
    assert(bounded.before == 7 && bounded.after == 11);
    cf_ot_metric_getter get = NULL;
    if (!cf_symbol(font->hb, "hb_ot_metrics_get_position", &get)) {
        assert(!present);
        for (unsigned i = 0; i < 4; ++i) assert(!bounded.metrics[i]);
        return;
    }
    assert(present == (CF_DESIGN_CAP | CF_DESIGN_X | CF_DESIGN_STRIKEOUT));
    for (unsigned i = 0; i < 4; ++i) {
        const int64_t from_provider = (int64_t)bounded.metrics[i] * 1000;
        const int64_t expected = (int64_t)declared[index][i] * font->scale;
        assert(from_provider >= expected - 1000 && from_provider <= expected + 1000);
    }
}

int main(void) {
    int32_t absent[4] = {7, 7, 7, 7};
    assert(!carrot_fonts_design_metrics(NULL, NULL, 4));
    assert(!carrot_fonts_design_metrics(NULL, absent, 3));
    for (unsigned i = 0; i < 4; ++i) assert(absent[i] == 7);
    assert(!carrot_fonts_design_metrics(NULL, absent, 4));
    for (unsigned i = 0; i < 4; ++i) assert(!absent[i]);

    size_t length;
    unsigned char *bytes = read_bytes("tests/s3_fonts/vectors/src/data/collection.ttc", &length);
    const char *names[] = {"Carrot Test Latin", "Carrot Test Arabic"};
    const char *files[] = {"tests/s3_fonts/vectors/src/data/latin.ttf", "tests/s3_fonts/vectors/src/data/arabic.ttf"};
    const unsigned char *text[] = {(const unsigned char *)"AV fi é", (const unsigned char *)"سلام"};
    const uint32_t scalar[] = {'A', 0x0633};
    int32_t status = -1;
    for (unsigned index = 0; index < 2; ++index) {
        cf_font *font = carrot_fonts_open_index(bytes, length, 24 * 64, index, &status);
        assert(font && !status);
        int32_t details[6];
        carrot_fonts_details(font, details);
        assert(details[0] == 2 && details[1] == (int32_t)index && details[3] == 1000);
        cf_face_prefix face;
        memcpy(&face, font->face, sizeof face);
        assert(details[4] == face.underline && details[5] == face.underline_thickness);
        assert(details[4] == -125 && details[5] == 50);
        cf_extents ext = {0};
        assert(font->api.hb_font_get_h_extents(font->font, &ext) && details[2] == ext.line_gap);
        check_design(font, index);
        unsigned char family[512], style[512];
        assert(carrot_fonts_name(font, 0, family, sizeof family) == strlen(names[index]));
        assert(!strcmp((char *)family, names[index]));
        assert(carrot_fonts_name(font, 1, style, sizeof style) == 7 && !strcmp((char *)style, "Regular"));
        struct { unsigned char before, name[4], after; } bounded = {0xa5, {0}, 0x5a};
        assert(carrot_fonts_name(font, 0, bounded.name, sizeof bounded.name) == 3);
        assert(!memcmp(bounded.name, "Car\0", 4) && bounded.before == 0xa5 && bounded.after == 0x5a);
        assert(!carrot_fonts_name(font, 0, NULL, 5));
        assert(!carrot_fonts_name(font, 0, family, 0));
        assert(!carrot_fonts_name(font, 2, family, sizeof family) && !family[0]);
        size_t direct_length;
        unsigned char *direct_bytes = read_bytes(files[index], &direct_length);
        cf_font *direct = carrot_fonts_open(direct_bytes, direct_length, 24 * 64, &status);
        free(direct_bytes);
        assert(direct && !status);
        same_shape(font, direct, text[index], strlen((const char *)text[index]));
        uint32_t glyph;
        assert(font->api.hb_font_get_nominal_glyph(font->font, scalar[index], &glyph) && glyph);
        int32_t box_a[4], box_b[4];
        const unsigned char *a = carrot_fonts_bitmap(font, glyph, box_a);
        const unsigned char *b = carrot_fonts_bitmap(direct, glyph, box_b);
        assert(a && b && !memcmp(box_a, box_b, sizeof box_a));
        assert(!memcmp(a, b, (size_t)box_a[0] * box_a[1]));
        carrot_fonts_close(direct);
        carrot_fonts_close(font);
        assert(!strcmp((char *)style, "Regular")); /* owned caller bytes survive closure */
    }
    for (unsigned index = 2; index <= 65536; index = index == 2 ? 65535 : index + 1) {
        assert(!carrot_fonts_open_index(bytes, length, 24 * 64, index, &status) && status == 4);
    }
    unsigned char invalid[12] = {0};
    assert(!carrot_fonts_open_index(invalid, sizeof invalid, 24 * 64, 1, &status) && status == 2);
    cf_font *family = carrot_fonts_open(bytes, length, 24 * 64, &status);
    assert(family && !status && !carrot_fonts_has(family, 0x0633));
    carrot_fonts_hinting(family, 0);
    assert(carrot_fonts_add_index(family, bytes, length, 2) == 4 && !family->count);
    assert(carrot_fonts_add_index(family, bytes, length, 1) == 0 && family->count == 1);
    assert(carrot_fonts_has(family, 0x0633) && family->fallback[0]->hinting == 0);
    int32_t child[6];
    carrot_fonts_details(family->fallback[0], child);
    assert(child[0] == 2 && child[1] == 1);
    carrot_fonts_close(family);
    free(bytes);
    int32_t empty[6] = {1, 1, 1, 1, 1, 1};
    carrot_fonts_details(NULL, empty);
    for (unsigned i = 0; i < 6; ++i) assert(!empty[i]);
    carrot_fonts_details(NULL, NULL);
    puts("font collection selection, metadata, primary metrics: ok");
}
