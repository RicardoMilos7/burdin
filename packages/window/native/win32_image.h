// Image clipboard for Win32, included after the text clipboard. An image is
// written as both the registered "PNG" format, which keeps alpha, and
// CF_DIBV5, from which Windows derives CF_DIB and CF_BITMAP for older readers.
#ifndef CARROT_WINDOW_WIN32_IMAGE_H
#define CARROT_WINDOW_WIN32_IMAGE_H

static HGLOBAL cw_win32_png_block(const uint8_t *png, size_t length) {
    HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, length);
    void *bytes = memory ? GlobalLock(memory) : NULL;
    if (!bytes) { if (memory) GlobalFree(memory); return NULL; }
    memcpy(bytes, png, length);
    GlobalUnlock(memory);
    return memory;
}

static HGLOBAL cw_win32_dib_block(int width, int height, const uint8_t *rgba, size_t length) {
    HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, sizeof(BITMAPV5HEADER) + length);
    uint8_t *bytes = memory ? GlobalLock(memory) : NULL;
    if (!bytes) { if (memory) GlobalFree(memory); return NULL; }
    BITMAPV5HEADER header = {.bV5Size = sizeof(header), .bV5Width = width, .bV5Height = height, // bottom-up
        .bV5Planes = 1, .bV5BitCount = 32, .bV5Compression = BI_BITFIELDS, .bV5SizeImage = (DWORD)length,
        .bV5RedMask = 0x00ff0000u, .bV5GreenMask = 0x0000ff00u, .bV5BlueMask = 0x000000ffu,
        .bV5AlphaMask = 0xff000000u, .bV5CSType = 0x73524742u /* LCS_sRGB */, .bV5Intent = 4 /* LCS_GM_IMAGES */};
    memcpy(bytes, &header, sizeof(header));
    size_t stride = (size_t)width * 4u;
    for (int y = 0; y < height; ++y) {
        const uint8_t *from = rgba + (size_t)(height - 1 - y) * stride;
        uint8_t *to = bytes + sizeof(header) + (size_t)y * stride;
        for (size_t i = 0; i < stride; i += 4) {
            to[i] = from[i + 2];
            to[i + 1] = from[i + 1];
            to[i + 2] = from[i];
            to[i + 3] = from[i + 3];
        }
    }
    GlobalUnlock(memory);
    return memory;
}

static uint8_t cw_win32_channel(uint32_t pixel, uint32_t mask) {
    unsigned shift = 0;
    while (!((mask >> shift) & 1u)) ++shift;
    uint32_t limit = mask >> shift;
    return (uint8_t)(((uint64_t)((pixel & mask) >> shift) * 255u + limit / 2u) / limit);
}

// Decode one packed DIB into straight RGBA8 rows from the top. Every offset is
// checked against the block: its producer is another process.
static int cw_win32_dib_decode(const uint8_t *bytes, size_t size, CwImage *out) {
    BITMAPV5HEADER header = {0};
    DWORD header_size = 0;
    if (size >= sizeof(BITMAPINFOHEADER)) memcpy(&header_size, bytes, sizeof(header_size));
    if (header_size < sizeof(BITMAPINFOHEADER) || header_size > size)
        return cw_win32_clip_error("Win32 clipboard bitmap has an invalid header");
    memcpy(&header, bytes, header_size < sizeof(header) ? header_size : sizeof(header));
    int64_t tall = header.bV5Height;
    int top_down = tall < 0;
    if (top_down) tall = -tall;
    if (header.bV5Width < 1 || header.bV5Width > CW_WIN32_MAX_EXTENT || tall < 1 || tall > CW_WIN32_MAX_EXTENT ||
        header.bV5Planes != 1) return cw_win32_clip_error("Win32 clipboard bitmap has invalid dimensions");
    int width = header.bV5Width, height = (int)tall;
    size_t pixels = (size_t)width * (size_t)height;
    if (pixels > CW_IMAGE_PIXEL_BYTES / 4u) return cw_win32_clip_error("Win32 clipboard bitmap exceeds 256 MiB of pixels");
    unsigned bits = header.bV5BitCount;
    int fields = header.bV5Compression == BI_BITFIELDS && (bits == 16 || bits == 32);
    int indexed = bits == 1 || bits == 4 || bits == 8;
    if ((!fields && header.bV5Compression != BI_RGB) || (!indexed && bits != 16 && bits != 24 && bits != 32) ||
        header.bV5ClrUsed > (indexed ? 1u << bits : 256u))
        return cw_win32_clip_error("Win32 clipboard bitmap encoding is not supported");
    size_t start = header_size;
    size_t colors = indexed && !header.bV5ClrUsed ? (size_t)1 << bits : header.bV5ClrUsed;
    uint32_t masks[4] = {0x00ff0000u, 0x0000ff00u, 0x000000ffu, bits == 32 ? 0xff000000u : 0u};
    if (bits == 16) { masks[0] = 0x7c00u; masks[1] = 0x03e0u; masks[2] = 0x001fu; }
    if (fields) {
        // The masks follow a plain INFO header and live inside later ones.
        if (size < sizeof(BITMAPINFOHEADER) + 12u) return cw_win32_clip_error("Win32 clipboard bitmap is truncated");
        memcpy(masks, bytes + sizeof(BITMAPINFOHEADER), 12);
        if (header_size == sizeof(BITMAPINFOHEADER)) start += 12;
        else masks[3] = header_size >= sizeof(BITMAPINFOHEADER) + 16u ? header.bV5AlphaMask : 0u;
        if (!masks[0] || !masks[1] || !masks[2]) return cw_win32_clip_error("Win32 clipboard bitmap has invalid color masks");
    }
    size_t stride = ((size_t)width * bits + 31u) / 32u * 4u;
    if (colors * 4u > size - start || stride * (size_t)height > size - start - colors * 4u)
        return cw_win32_clip_error("Win32 clipboard bitmap is truncated");
    const uint8_t *palette = bytes + start, *rows = palette + colors * 4u;
    uint8_t *rgba = malloc(pixels * 4u);
    if (!rgba) return cw_win32_clip_error("Cannot allocate Win32 clipboard image");
    static const uint8_t black[4] = {0};
    unsigned alpha = 0;
    for (int y = 0; y < height; ++y) {
        const uint8_t *row = rows + (size_t)(top_down ? y : height - 1 - y) * stride;
        uint8_t *to = rgba + (size_t)y * (size_t)width * 4u;
        for (int x = 0; x < width; ++x, to += 4) {
            if (indexed) {
                size_t bit = (size_t)x * bits;
                size_t index = (row[bit / 8u] >> (8u - bits - bit % 8u)) & ((1u << bits) - 1u);
                const uint8_t *color = index < colors ? palette + index * 4u : black;
                to[0] = color[2]; to[1] = color[1]; to[2] = color[0]; to[3] = 255;
            } else {
                uint32_t pixel = 0;
                memcpy(&pixel, row + (size_t)x * (bits / 8u), bits / 8u);
                for (int c = 0; c < 3; ++c) to[c] = cw_win32_channel(pixel, masks[c]);
                to[3] = masks[3] ? cw_win32_channel(pixel, masks[3]) : 255;
            }
            alpha |= to[3];
        }
    }
    // Many programs leave the fourth byte at zero in an opaque 32-bit bitmap.
    if (!alpha) for (size_t i = 0; i < pixels; ++i) rgba[i * 4u + 3u] = 255;
    *out = (CwImage){CW_IMAGE_RGBA, width, height, rgba, pixels * 4u};
    return 1;
}

static int cw_win32_image_block(HGLOBAL data, int png, CwImage *out) {
    size_t size = data ? GlobalSize(data) : 0;
    if (!size) return cw_win32_clip_error("Cannot read Win32 clipboard image");
    if (size > (png ? CW_IMAGE_PNG_BYTES : CW_IMAGE_PIXEL_BYTES) + 65536u)
        return cw_win32_clip_error("Win32 clipboard image exceeds the size limit");
    const uint8_t *bytes = GlobalLock(data);
    if (!bytes) return cw_win32_clip_error("Cannot lock Win32 clipboard image");
    // GlobalSize rounds up, so the PNG chunks themselves give the length.
    int result = png ? cw_png_image(bytes, size, out) : cw_win32_dib_decode(bytes, size, out);
    GlobalUnlock(data);
    return result;
}

static int cw_win32_image_get(void *state, void *owner, CwImage *out) {
    CwWin32Window *window = cw_win32_live(state, owner);
    if (!window || !out) return -1;
    UINT format = RegisterClipboardFormatW(L"PNG");
    if (!OpenClipboard(window->hwnd)) return cw_win32_clip_error("Win32 clipboard is unavailable or in use");
    int result = 0;
    if (format && IsClipboardFormatAvailable(format)) result = cw_win32_image_block(GetClipboardData(format), 1, out);
    else if (IsClipboardFormatAvailable(CF_DIBV5)) result = cw_win32_image_block(GetClipboardData(CF_DIBV5), 0, out);
    if (!CloseClipboard() && result >= 0) {
        free(out->bytes);
        *out = (CwImage){0};
        return cw_win32_clip_error("Cannot close Win32 clipboard after read");
    }
    return result;
}

static int cw_win32_image_set(void *state, void *owner, int width, int height, const uint8_t *rgba, size_t rgba_length,
                              const uint8_t *png, size_t png_length) {
    CwWin32Window *window = cw_win32_live(state, owner);
    if (!window) return 0;
    UINT format = RegisterClipboardFormatW(L"PNG");
    if (!format) return cw_fail("Cannot register the PNG clipboard format");
    // Both blocks exist before the clipboard is emptied.
    HGLOBAL blocks[2] = {cw_win32_png_block(png, png_length), NULL};
    if (blocks[0]) blocks[1] = cw_win32_dib_block(width, height, rgba, rgba_length);
    if (!blocks[1]) {
        if (blocks[0]) GlobalFree(blocks[0]);
        return cw_fail("Cannot allocate Win32 clipboard image");
    }
    if (!OpenClipboard(window->hwnd)) {
        GlobalFree(blocks[0]);
        GlobalFree(blocks[1]);
        return cw_fail("Win32 clipboard is unavailable or in use");
    }
    // SetClipboardData hands each successful block to the system.
    if (EmptyClipboard() && SetClipboardData(format, blocks[0])) {
        blocks[0] = NULL;
        if (SetClipboardData(CF_DIBV5, blocks[1])) blocks[1] = NULL;
    }
    int closed = CloseClipboard() != 0, stored = !blocks[0] && !blocks[1];
    for (int i = 0; i < 2; ++i) if (blocks[i]) GlobalFree(blocks[i]);
    if (!stored) return cw_fail("Cannot set Win32 clipboard image");
    return closed ? 1 : cw_fail("Cannot close Win32 clipboard after write");
}

#endif
