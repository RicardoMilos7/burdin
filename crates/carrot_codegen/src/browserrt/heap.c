/*
 * Carrot's browser-only freestanding allocator. There is one linear heap per
 * WebAssembly instance; no JS references or host allocator enter this code.
 * Regenerate heap.ll using regenerate.sh after changing this source.
 */
#if !defined(__wasm32__) && !defined(__wasm__)
#error browser heap must be compiled for wasm32
#endif
typedef __UINT32_TYPE__ U32;
typedef __UINT64_TYPE__ U64;
typedef __SIZE_TYPE__ Size;
typedef unsigned char Byte;

#define ALIGN 16U
#define PAGE 65536U
#define HEAP_LIMIT 0x7fff0000U
#define USED 1U
#define MIN_BLOCK 32U

typedef struct {
    U32 span_flags; /* Span includes this header; low bits are flags. */
    U32 previous_span;
    U32 next_free;
    U32 previous_free;
} Block;

_Static_assert(sizeof(Block) == ALIGN, "heap header must preserve alignment");

extern Byte __heap_base;
static U32 begin, end, last, free_head;

static U32 address(const void *p) { return (U32)(Size)p; }
static Block *block(U32 a) { return (Block *)(Size)a; }
static U32 span(const Block *b) { return b->span_flags & ~(ALIGN - 1U); }
static int used(const Block *b) { return (b->span_flags & USED) != 0; }

static void unlink_free(Block *b) {
    U32 next = b->next_free, previous = b->previous_free;
    if (previous != 0) block(previous)->next_free = next;
    else free_head = next;
    if (next != 0) block(next)->previous_free = previous;
}

static void insert_free(Block *b) {
    b->previous_free = 0;
    b->next_free = free_head;
    if (free_head != 0) block(free_head)->previous_free = address(b);
    free_head = address(b);
}

/* Set the next block's boundary tag; the final block has no successor. */
static void finish(Block *b) {
    U32 next = address(b) + span(b);
    if (next < end) block(next)->previous_span = span(b);
    else last = address(b);
}

static Block *merge_next(Block *b) {
    U32 next = address(b) + span(b);
    if (next < end && !used(block(next))) {
        Block *right = block(next);
        unlink_free(right);
        b->span_flags = (b->span_flags & USED) | (span(b) + span(right));
    }
    finish(b);
    return b;
}

static void use_span(Block *b, U32 requested) {
    U32 n = span(b);
    if (n - requested < MIN_BLOCK) {
        b->span_flags = n | USED;
        finish(b);
        return;
    }
    b->span_flags = requested | USED;
    Block *rest = block(address(b) + requested);
    rest->previous_span = requested;
    rest->span_flags = n - requested;
    insert_free(merge_next(rest));
}

static int init(void) {
    if (begin != 0) return 1;
    U32 start = address(&__heap_base);
    U32 pages = (U32)__builtin_wasm_memory_size(0);
    if (start >= HEAP_LIMIT || pages > HEAP_LIMIT / PAGE) return 0;
    begin = (start + ALIGN - 1U) & ~(ALIGN - 1U);
    end = pages * PAGE;
    if (end < begin) return 0; /* The linker controls both values. */
    if (end - begin < MIN_BLOCK) {
        /* Keep the trailing bytes permanently unused. Growth starts at the next page. */
        begin = end;
    } else {
        Block *initial = block(begin);
        initial->previous_span = 0;
        initial->span_flags = end - begin;
        last = begin;
        insert_free(initial);
    }
    return 1;
}

/* Return a sufficient free block, not yet unlinked. Limit addition before any
 * page conversion. Grow in modest batches, but retry the exact request if a
 * host-imposed memory cap blocks only the extra headroom.
 */
static Block *grow(U32 requested) {
    Block *tail = last != 0 && !used(block(last)) ? block(last) : (Block *)0;
    U32 deficit = requested - (tail != (Block *)0 ? span(tail) : 0U);
    U32 needed = (deficit + (PAGE - 1U)) / PAGE;
    U32 available = (HEAP_LIMIT - end) / PAGE;
    if (needed > available) return (Block *)0;
    U32 extra = end / (PAGE * 4U);
    if (extra > 16U) extra = 16U;
    U32 pages = needed + extra;
    if (pages > available) pages = available;
    Size old = __builtin_wasm_memory_grow(0, pages);
    if (old == (Size)-1 && pages != needed) {
        pages = needed;
        old = __builtin_wasm_memory_grow(0, pages);
    }
    if (old == (Size)-1) return (Block *)0;
    U32 old_end = end;
    end += pages * PAGE;
    if (tail != (Block *)0) {
        tail->span_flags += end - old_end;
        return tail;
    }
    Block *fresh = block(old_end);
    fresh->previous_span = last != 0 ? span(block(last)) : 0U;
    fresh->span_flags = end - old_end;
    last = old_end;
    insert_free(fresh);
    return fresh;
}

static U32 rounded_span(Size bytes) {
    if (bytes > HEAP_LIMIT - ALIGN * 2U) return 0;
    U32 n = ((U32)bytes + ALIGN * 2U - 1U) & ~(ALIGN - 1U);
    return n < MIN_BLOCK ? MIN_BLOCK : n;
}

void *malloc(Size bytes) {
    U32 requested = rounded_span(bytes);
    if (requested == 0 || !init()) return (void *)0;
    U32 next = free_head;
    while (next != 0 && span(block(next)) < requested) next = block(next)->next_free;
    Block *found = next != 0 ? block(next) : grow(requested);
    if (found == (Block *)0) return (void *)0;
    unlink_free(found);
    use_span(found, requested);
    return (void *)(Size)(address(found) + ALIGN);
}

static Block *owned_header(const void *ptr) {
    U32 a = address(ptr);
    if (begin == 0 || a < begin + ALIGN || a >= end || (a & (ALIGN - 1U)) != 0) return (Block *)0;
    Block *b = block(a - ALIGN);
    U32 n = span(b);
    if (!used(b) || n < MIN_BLOCK || n > end - address(b)) return (Block *)0;
    return b;
}

void free(void *ptr) {
    Block *b = owned_header(ptr);
    if (b == (Block *)0) return;
    b->span_flags = span(b);
    if (b->previous_span != 0 && b->previous_span <= address(b) - begin) {
        Block *left = block(address(b) - b->previous_span);
        if (!used(left)) {
            unlink_free(left);
            left->span_flags = span(left) + span(b);
            b = left;
        }
    }
    insert_free(merge_next(b));
}

void *memcpy(void *dst, const void *src, Size count) {
    Byte *d = dst;
    const Byte *s = src;
    for (Size i = 0; i < count; ++i) d[i] = s[i];
    return dst;
}
void *memmove(void *dst, const void *src, Size count) {
    Byte *d = dst;
    const Byte *s = src;
    if (address(dst) <= address(src) || address(dst) - address(src) >= count) {
        for (Size i = 0; i < count; ++i) d[i] = s[i];
    } else {
        while (count != 0) {
            --count;
            d[count] = s[count];
        }
    }
    return dst;
}
void *memset(void *dst, int value, Size count) {
    Byte *d = dst;
    for (Size i = 0; i < count; ++i) d[i] = (Byte)value;
    return dst;
}
int memcmp(const void *lhs, const void *rhs, Size count) {
    const Byte *a = lhs, *b = rhs;
    for (Size i = 0; i < count; ++i) {
        if (a[i] != b[i]) return (int)a[i] - (int)b[i];
    }
    return 0;
}
void *memchr(const void *data, int needle, Size count) {
    const Byte *s = data;
    for (Size i = 0; i < count; ++i) if (s[i] == (Byte)needle) return (void *)(s + i);
    return (void *)0;
}
Size strlen(const char *text) {
    Size i = 0;
    while (text[i] != 0) ++i;
    return i;
}

void *realloc(void *ptr, Size bytes) {
    if (ptr == (void *)0) return malloc(bytes);
    Block *b = owned_header(ptr);
    U32 target = rounded_span(bytes);
    if (b == (Block *)0 || target == 0) return (void *)0;
    U32 old = span(b);
    if (target <= old) {
        use_span(b, target);
        return ptr;
    }
    U32 next = address(b) + old;
    if (next < end && !used(block(next)) && span(block(next)) >= target - old) {
        merge_next(b);
        use_span(b, target);
        return ptr;
    }
    void *new_ptr = malloc(bytes);
    if (new_ptr == (void *)0) return (void *)0;
    memcpy(new_ptr, ptr, old - ALIGN);
    free(ptr);
    return new_ptr;
}

/* Parse only the internal browser test protocol's decimal index. */
int atoi(const char *text) {
    const Byte *p = (const Byte *)text;
    U32 seen = 0;
    U32 sign = *p == '-' ? (U32)-1 : 1U;
    if (*p == '-' || *p == '+') ++p;
    while (*p >= '0' && *p <= '9') seen = seen * 10U + (*p++ - '0');
    return (int)(seen * sign);
}

/* The JS loader is given only these raw heap functions, not internal Carrot
 * checking-allocator headers. Both sides use bytes, never host addresses.
 */
__attribute__((export_name("carrot_alloc"))) void *carrot_alloc(Size bytes) { return malloc(bytes); }
__attribute__((export_name("carrot_free"))) void carrot_free(void *ptr) { free(ptr); }
