/* Native coverage probe for #1727. Run from the repository root with locally
 * installed HarfBuzz/FreeType. This measures masks, not assembled UI contrast,
 * frame rate, or GPU performance. Uses the existing licensed Noto subset. */
#define _POSIX_C_SOURCE 200809L
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include "../native/carrot_fonts.c"

static unsigned char *read_font(const char *path, size_t *len) {
    FILE *file = fopen(path, "rb");
    assert(file && !fseek(file, 0, SEEK_END));
    long size = ftell(file);
    assert(size > 0 && !fseek(file, 0, SEEK_SET));
    unsigned char *bytes = malloc((size_t)size);
    assert(bytes && fread(bytes, 1, (size_t)size, file) == (size_t)size && !fclose(file));
    *len = (size_t)size;
    return bytes;
}

int main(void) {
    size_t length;
    unsigned char *bytes = read_font("tests/s3_fonts/vectors/src/data/latin.ttf", &length);
    const uint32_t scalars[] = {'A', 'V', 'f', 'i', 'T', 'e', 0x00e9};
    const char *names[] = {"none", "light", "default"};
    const unsigned char text[] = "AV fi \xc3\xa9";
    int sizes[] = {13, 16, 24, 32};
    puts("size,mode,ink,core245,mean_coverage");
    for (unsigned s = 0; s < 4; ++s) {
        int32_t status;
        cf_font *font = carrot_fonts_open(bytes, length, sizes[s] * 64, &status);
        assert(font && !status && font->hinting == 1);
        if (!s) {
            void (*version)(void *, int *, int *, int *);
            const char *(*hb_version)(void);
            assert(cf_symbol(font->ft, "FT_Library_Version", &version));
            assert(cf_symbol(font->hb, "hb_version_string", &hb_version));
            int a, b, c;
            version(font->library, &a, &b, &c);
            fprintf(stderr, "FreeType %d.%d.%d; HarfBuzz %s; Carrot Test Latin (Noto Sans 2.004 subset)\n", a, b, c, hb_version());
        }
        cf_shape before;
        assert(carrot_fonts_shape(font, text, sizeof text - 1, 0, &before) && before.count <= 32);
        const int64_t width = before.width;
        const size_t count = before.count;
        cf_position positions[32];
        memcpy(positions, before.positions, count * sizeof *positions);
        for (int mode = 0; mode < 3; ++mode) {
            carrot_fonts_hinting(font, mode);
            assert(font->hinting == mode);
            assert(cf_raster_flags(font) == (mode == 0 ? 14 : mode == 1 ? 65548 : 12));
            uint64_t ink = 0, core = 0, coverage = 0;
            for (unsigned i = 0; i < sizeof scalars / sizeof *scalars; ++i) {
                uint32_t id;
                assert(font->api.hb_font_get_nominal_glyph(font->font, scalars[i], &id) && id);
                int32_t box[4];
                const unsigned char *mask = carrot_fonts_bitmap(font, id, box);
                assert(mask && box[0] > 0 && box[1] > 0);
                for (size_t p = 0; p < (size_t)box[0] * box[1]; ++p) {
                    ink += mask[p] != 0;
                    core += mask[p] >= 245;
                    coverage += mask[p];
                }
            }
            cf_shape after;
            assert(carrot_fonts_shape(font, text, sizeof text - 1, 0, &after));
            assert(after.width == width && after.count == count);
            for (size_t i = 0; i < count; ++i) {
                assert(after.positions[i].dx == positions[i].dx && after.positions[i].dy == positions[i].dy);
                assert(after.positions[i].x == positions[i].x && after.positions[i].y == positions[i].y);
            }
            printf("%d,%s,%llu,%llu,%.3f\n", sizes[s], names[mode], (unsigned long long)ink,
                   (unsigned long long)core, (double)coverage / (double)ink);
        }
        cf_font *child = carrot_fonts_open(bytes, length, sizes[s] * 64, &status);
        assert(child && !status && child->hinting == 1);
        carrot_fonts_hinting(font, 0);
        assert(cf_add(font, child) == 1 && child->hinting == 0);
        carrot_fonts_hinting(font, 2);
        assert(font->hinting == 2 && child->hinting == 2);
        carrot_fonts_hinting(font, -1);
        assert(font->hinting == 2 && child->hinting == 2);
        carrot_fonts_close(font);
    }
    carrot_fonts_hinting(NULL, 1);
    free(bytes);

    /* A LIGHT hint target must not select a render mode that loses COLR
     * blending. The production bridge renders color in NORMAL mode. */
    bytes = read_font("tests/s3_fonts/color/src/data/color.ttf", &length);
    int32_t status;
    cf_font *color = carrot_fonts_open(bytes, length, 32 * 64, &status);
    assert(color && !status);
    const unsigned char emoji[] = "👩‍💻";
    cf_shape shaped;
    assert(carrot_fonts_shape(color, emoji, sizeof emoji - 1, 0, &shaped) && shaped.count == 1);
    uint32_t id = shaped.info[0].id;
    for (int mode = 0; mode < 3; ++mode) {
        carrot_fonts_hinting(color, mode);
        int32_t box[4];
        const unsigned char *rgba = carrot_fonts_color(color, id, 28 * 28 * 4, box);
        assert(rgba && box[0] == 28 && box[1] == 28 && box[2] == 2 && box[3] == 24);
        const unsigned char *red = rgba + (2 * 28 + 3) * 4;
        assert(red[0] == 255 && !red[1] && !red[2] && red[3] == 255);
        const unsigned char *alpha = rgba + (27 * 28 + 23) * 4;
        assert(alpha[0] == 255 && !alpha[1] && !alpha[2] && alpha[3] == 128);
    }
    carrot_fonts_close(color);
    free(bytes);
}
