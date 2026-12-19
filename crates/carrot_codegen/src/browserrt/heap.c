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

/* WebAssembly's legal scalar widths are 32 and 64 bits. LLVM lowers these
 * small integer operations to compiler-runtime entry points for i128. A
 * freestanding Carrot module cannot borrow a WASI SDK's compiler-rt archive.
 * The two limbs use wasm32's little-endian layout, and their operations never
 * require an i128 compiler-runtime call themselves.
 */
typedef __int128 I128;
typedef unsigned __int128 U128;
typedef struct { U64 lo, hi; } Limbs;
typedef union { U128 full; I128 signed_full; Limbs limbs; } Bits128;
static const U64 mask32 = 0xffffffffU;

static Limbs shift_left(Limbs x, unsigned shift) {
    if (shift == 0) return x;
    if (shift < 64) return (Limbs){ x.lo << shift, (x.hi << shift) | (x.lo >> (64 - shift)) };
    if (shift < 128) return (Limbs){ 0, x.lo << (shift - 64) };
    return (Limbs){ 0, 0 };
}
static Limbs shift_right(Limbs x, unsigned shift, int arithmetic) {
    U64 sign = arithmetic && (x.hi >> 63) ? (U64)-1 : 0;
    if (shift == 0) return x;
    if (shift < 64) {
        return (Limbs){ (x.lo >> shift) | (x.hi << (64 - shift)),
                        (x.hi >> shift) | (sign << (64 - shift)) };
    }
    if (shift == 64) return (Limbs){ x.hi, sign };
    if (shift < 128) return (Limbs){ (x.hi >> (shift - 64)) | (sign << (128 - shift)), sign };
    return (Limbs){ sign, sign };
}
I128 __ashlti3(I128 value, int shift) {
    Bits128 r = { .limbs = shift_left(((Bits128){ .signed_full = value }).limbs, (unsigned)shift) };
    return r.signed_full;
}
I128 __ashrti3(I128 value, int shift) {
    Bits128 r = { .limbs = shift_right(((Bits128){ .signed_full = value }).limbs, (unsigned)shift, 1) };
    return r.signed_full;
}
U128 __lshrti3(U128 value, int shift) {
    Bits128 r = { .limbs = shift_right(((Bits128){ .full = value }).limbs, (unsigned)shift, 0) };
    return r.full;
}

I128 __multi3(I128 lhs, I128 rhs) {
    Limbs a = ((Bits128){ .signed_full = lhs }).limbs;
    Limbs b = ((Bits128){ .signed_full = rhs }).limbs;
    U64 word0 = (a.lo & mask32) * (b.lo & mask32);
    U64 t = (a.lo >> 32) * (b.lo & mask32) + (word0 >> 32);
    // Keep InstCombine from recognizing this pair as a wide multiply and
    // introducing a recursive __multi3 call during target legalization.
    volatile U64 word1 = (t & mask32) + (a.lo & mask32) * (b.lo >> 32);
    U64 word2 = t >> 32;
    U64 high = (a.lo >> 32) * (b.lo >> 32) + word2 + (word1 >> 32);
    high += a.lo * b.hi + a.hi * b.lo;
    Bits128 r = { .limbs = { a.lo * b.lo, high } };
    return r.signed_full;
}

static Limbs negate(Limbs x) {
    return (Limbs){ 0 - x.lo, ~x.hi + (x.lo == 0) };
}

I128 __muloti4(I128 lhs, I128 rhs, int *overflow) {
    Limbs a = ((Bits128){ .signed_full = lhs }).limbs;
    Limbs b = ((Bits128){ .signed_full = rhs }).limbs;
    int a_negative = (int)(a.hi >> 63);
    int b_negative = (int)(b.hi >> 63);
    int negative = a_negative != b_negative;
    if (a_negative) a = negate(a);
    if (b_negative) b = negate(b);
    U32 la[4] = { (U32)a.lo, (U32)(a.lo >> 32), (U32)a.hi, (U32)(a.hi >> 32) };
    U32 lb[4] = { (U32)b.lo, (U32)(b.lo >> 32), (U32)b.hi, (U32)(b.hi >> 32) };
    U32 p[8] = { 0 };
    for (unsigned i = 0; i < 4; ++i) {
        U64 carry = 0;
        for (unsigned j = 0; j < 4; ++j) {
            U64 digit = (U64)la[i] * lb[j] + p[i+j] + carry;
            p[i+j] = (U32)digit;
            carry = digit >> 32;
        }
        p[i+4] = (U32)carry;
    }
    const U32 limit = negative ? 0x80000000U : 0x7fffffffU;
    *overflow = (p[7] | p[6] | p[5] | p[4]) != 0 || p[3] > limit ||
        (negative && p[3] == limit && (p[2] | p[1] | p[0]) != 0);
    Bits128 r = { .limbs = { ((U64)p[1] << 32) | p[0], ((U64)p[3] << 32) | p[2] } };
    if (negative) r.limbs = negate(r.limbs);
    return r.signed_full;
}

static unsigned significant_bits(Limbs a) {
    if (a.hi != 0) return 128U - (unsigned)__builtin_clzll(a.hi);
    if (a.lo != 0) return 64U - (unsigned)__builtin_clzll(a.lo);
    return 0;
}
static U64 lower_mask(unsigned n) { return n == 0 ? 0 : (U64)-1 >> (64 - n); }
/* Correct nearest-even rounding directly to the target width: rounding an
 * i128 via f64 first would give the wrong f32 at some halfway boundaries.
 */
static U64 to_float_bits(Limbs a, unsigned sign, unsigned mantissa_bits, unsigned exp_bits) {
    unsigned length = significant_bits(a);
    U64 sign_field = (U64)sign << (mantissa_bits + exp_bits);
    if (length == 0) return sign_field;
    unsigned precision = mantissa_bits + 1U;
    unsigned bias = (1U << (exp_bits - 1U)) - 1U;
    unsigned exponent = length - 1U + bias;
    U64 rounded;
    if (length <= precision) {
        rounded = a.lo << (precision - length);
    } else {
        unsigned cut = length - precision;
        rounded = shift_right(a, cut, 0).lo;
        unsigned tie_bit = cut - 1U;
        U64 guard, sticky;
        if (tie_bit < 64) {
            guard = (a.lo >> tie_bit) & 1U;
            sticky = a.lo & lower_mask(tie_bit);
        } else {
            guard = (a.hi >> (tie_bit - 64U)) & 1U;
            sticky = (a.hi & lower_mask(tie_bit - 64U)) | a.lo;
        }
        rounded += guard && (sticky || (rounded & 1U));
        if (rounded == (1ULL << precision)) {
            rounded >>= 1;
            ++exponent;
        }
    }
    if (exponent >= (1U << exp_bits) - 1U) {
        return sign_field | (((1ULL << exp_bits) - 1U) << mantissa_bits);
    }
    return sign_field | ((U64)exponent << mantissa_bits) | (rounded & lower_mask(mantissa_bits));
}

double __floatuntidf(U128 x) {
    union { U64 bits; double value; } f = { to_float_bits(((Bits128){ .full = x }).limbs, 0, 52, 11) };
    return f.value;
}
float __floatuntisf(U128 x) {
    union { U32 bits; float value; } f = { (U32)to_float_bits(((Bits128){ .full = x }).limbs, 0, 23, 8) };
    return f.value;
}
double __floattidf(I128 x) {
    Limbs a = ((Bits128){ .signed_full = x }).limbs;
    unsigned sign = (unsigned)(a.hi >> 63);
    union { U64 bits; double value; } f = { to_float_bits(sign ? negate(a) : a, sign, 52, 11) };
    return f.value;
}
float __floattisf(I128 x) {
    Limbs a = ((Bits128){ .signed_full = x }).limbs;
    unsigned sign = (unsigned)(a.hi >> 63);
    union { U32 bits; float value; } f = { (U32)to_float_bits(sign ? negate(a) : a, sign, 23, 8) };
    return f.value;
}

static Limbs from_float(double value, int signed_target) {
    union { double value; U64 bits; } f = { value };
    int exponent = (int)((f.bits >> 52) & 0x7ffU) - 1023;
    int negative = (int)(f.bits >> 63);
    if (exponent < 0 || exponent >= 128 || (negative && !signed_target)) return (Limbs){ 0, 0 };
    Limbs m = { (f.bits & 0x000fffffffffffffULL) | 0x0010000000000000ULL, 0 };
    if (exponent < 52) m.lo >>= 52 - exponent;
    else m = shift_left(m, (unsigned)(exponent - 52));
    return negative ? negate(m) : m;
}

I128 __fixdfti(double x) { return ((Bits128){ .limbs = from_float(x, 1) }).signed_full; }
I128 __fixsfti(float x) { return __fixdfti((double)x); }
U128 __fixunsdfti(double x) { return ((Bits128){ .limbs = from_float(x, 0) }).full; }
U128 __fixunssfti(float x) { return __fixunsdfti((double)x); }
