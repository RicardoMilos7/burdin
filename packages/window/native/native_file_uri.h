// Private Unix file-URI handling for Wayland drops and portal results.
// A file URI is data, never a command. Do not fetch non-local authorities.
#ifndef CARROT_WINDOW_NATIVE_FILE_URI_H
#define CARROT_WINDOW_NATIVE_FILE_URI_H
#include <stddef.h>
#include <stdint.h>
#include <string.h>

static int cw_file_utf8(const char *text, size_t length) {
    for (size_t i = 0; i < length;) {
        unsigned lead = (unsigned char)text[i++];
        if (!lead) return 0;
        if (lead < 0x80) continue;
        unsigned rest;
        uint32_t cp, minimum;
        if (lead >= 0xc2 && lead <= 0xdf) {
            rest = 1; cp = lead & 0x1fu; minimum = 0x80u;
        } else if (lead >= 0xe0 && lead <= 0xef) {
            rest = 2; cp = lead & 0x0fu; minimum = 0x800u;
        } else if (lead >= 0xf0 && lead <= 0xf4) {
            rest = 3; cp = lead & 0x07u; minimum = 0x10000u;
        } else return 0;
        if (rest > length - i) return 0;
        for (unsigned j = 0; j < rest; j++) {
            unsigned next = (unsigned char)text[i++];
            if ((next & 0xc0u) != 0x80u) return 0;
            cp = (cp << 6) | (next & 0x3fu);
        }
        if (cp < minimum || cp > 0x10ffffu || (cp >= 0xd800u && cp <= 0xdfffu)) return 0;
    }
    return 1;
}
static int cw_file_hex(unsigned char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}
static int cw_file_prefix(const char *text, size_t length, const char *literal) {
    size_t i = 0;
    for (; literal[i]; i++) {
        if (i >= length) return 0;
        unsigned char c = (unsigned char)text[i];
        if (c >= 'A' && c <= 'Z') c = (unsigned char)(c - 'A' + 'a');
        if (c != (unsigned char)literal[i]) return 0;
    }
    return 1;
}

// Decode forward into the same allocation or a separate buffer. Output cannot
// grow, and must not overlap input at a higher address than input.
static int cw_file_path(const char *uri, size_t length, char *out, size_t *written) {
    if (length < 6 || !cw_file_prefix(uri, length, "file:")) return 0;
    size_t at = 5, end = 0;
    if (length >= 7 && uri[at] == '/' && uri[at + 1] == '/') {
        at += 2;
        if (length - at >= 10 && cw_file_prefix(uri + at, length - at, "localhost") &&
            uri[at + 9] == '/') at += 9;
    }
    if (at >= length || uri[at] != '/') return 0;
    while (at < length) {
        unsigned char c = (unsigned char)uri[at++];
        if (c == '%') {
            if (length - at < 2) return 0;
            int hi = cw_file_hex((unsigned char)uri[at++]);
            int lo = cw_file_hex((unsigned char)uri[at++]);
            if (hi < 0 || lo < 0 || !(hi || lo)) return 0;
            c = (unsigned char)((hi << 4) | lo);
        } else if (c <= 0x20u || c == 0x7fu || c == '#' || c == '?') {
            return 0;
        }
        out[end++] = (char)c;
    }
    if (!cw_file_utf8(out, end)) return 0;
    *written = end;
    return 1;
}

#define CW_URI_MAX_PATHS 256u
#define CW_URI_MAX_BYTES (1024u * 1024u)
typedef struct CwUriBatch {
    size_t count;
    size_t start[CW_URI_MAX_PATHS];
    size_t length[CW_URI_MAX_PATHS];
} CwUriBatch;

static int cw_decode_uri_list(char *bytes, size_t length, CwUriBatch *batch) {
    batch->count = 0;
    if (length > CW_URI_MAX_BYTES || (!bytes && length)) return 0;
    size_t begin = 0, write = 0;
    while (begin < length) {
        size_t end = begin;
        while (end < length && bytes[end] != '\n') end++;
        size_t width = end - begin;
        if (width && bytes[begin + width - 1] == '\r') width--;
        if (width && bytes[begin] != '#') {
            if (batch->count == CW_URI_MAX_PATHS ||
                !cw_file_path(bytes + begin, width, bytes + write, &batch->length[batch->count])) {
                batch->count = 0;
                return 0;
            }
            batch->start[batch->count] = write;
            write += batch->length[batch->count++];
        }
        begin = end < length ? end + 1 : end;
    }
    return batch->count > 0;
}
#endif
