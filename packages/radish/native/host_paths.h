// Bounded, caller-owned arena for path batches. No window or queue state.
enum { DROP_MAX_PATHS = 256, DROP_MAX_BYTES = 1024 * 1024 };

struct DropBatch {
    size_t count, used, capacity;
    uint32_t offsets[DROP_MAX_PATHS];
    char paths[];
};

static bool path_utf8(const unsigned char *bytes, size_t length) {
    for (size_t i = 0; i < length;) {
        unsigned lead = bytes[i++];
        if (lead < 0x80) continue;
        size_t tails = lead >= 0xc2 && lead <= 0xdf ? 1 :
                       lead >= 0xe0 && lead <= 0xef ? 2 :
                       lead >= 0xf0 && lead <= 0xf4 ? 3 : 0;
        if (!tails || tails > length - i) return false;
        unsigned next = bytes[i];
        if ((lead == 0xe0 && next < 0xa0) || (lead == 0xed && next >= 0xa0) ||
            (lead == 0xf0 && next < 0x90) || (lead == 0xf4 && next >= 0x90)) return false;
        for (size_t n = 0; n < tails; ++n) if ((bytes[i++] & 0xc0) != 0x80) return false;
    }
    return true;
}

static bool append_path(DropBatch **owner, const char *path, bool require_utf8) {
    DropBatch *batch = *owner;
    if (!path || (batch && batch->count == DROP_MAX_PATHS)) return false;
    const size_t used = batch ? batch->used : 0;
    const size_t available = DROP_MAX_BYTES - used;
    size_t length = 0;
    // Stop on NUL or at the byte limit without reading past either.
    while (length < available && path[length]) ++length;
    if (!length || length == available || (require_utf8 && !path_utf8((const unsigned char *)path, length))) return false;
    const size_t needed = used + length + 1;
    const bool first = !batch;
    size_t capacity = first ? 256 : batch->capacity;
    while (capacity < needed) capacity *= 2;
    if (first || batch->capacity != capacity) {
        batch = realloc(batch, sizeof(*batch) + capacity);
        if (!batch) return false;
        if (first) batch->count = 0;
        batch->capacity = capacity;
        *owner = batch;
    }
    batch->offsets[batch->count++] = (uint32_t)used;
    memcpy(batch->paths + used, path, length + 1);
    batch->used = needed;
    return true;
}

