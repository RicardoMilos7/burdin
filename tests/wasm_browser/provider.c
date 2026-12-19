/* A freestanding, no-WASI ABI peer for testing the loader independently of Carrot codegen. */
typedef unsigned char Byte;
typedef unsigned int Word;

#define IMPORT(NAME) __attribute__((import_module("carrot_host"), import_name(#NAME)))
#define EXPORT(NAME) __attribute__((export_name(#NAME)))

IMPORT(write) int host_write(int fd, const Byte *address, int size);
IMPORT(clock) double host_clock(int kind);
IMPORT(math) double host_math(int op, double a, double b, double c);
IMPORT(exit) void host_exit(int code);
IMPORT(entropy) int host_entropy(Byte *address, int size);
IMPORT(format_float) int host_format(double number, int precision, int single, Byte *address, int size);
IMPORT(call) int host_call(const Byte *name, int name_len, const Byte *bytes, int len);
IMPORT(poll) int host_poll(int task);
IMPORT(result_len) int host_len(int task);
IMPORT(result_read) int host_read(int task, Byte *bytes, int cap);
IMPORT(drop) int host_drop(int task);

static Byte heap[1024 * 1024 + 128];
static Byte scratch[131072];
static Word used;

EXPORT(carrot_alloc) Byte *allocate(Word len) {
    if (len > sizeof(heap) - used) return (Byte *)0;
    Byte *answer = heap + used;
    used += len;
    return answer;
}

EXPORT(carrot_free) void release(Byte *address) {
    if (address >= heap && address < heap + used) used = (Word)(address - heap);
}

static int length(const Byte *bytes) {
    int len = 0;
    while (bytes[len]) len++;
    return len;
}

EXPORT(carrot_start) int start(int argc, const Byte **argv) {
    const Byte flag[] = { 'C', 'a', 'r', 'r', 'o', 't', ' ', 0xf0, 0x9f, 0x8c, 0xb1, '\n' };
    const Byte stderr_bytes[] = { 0, 0xff, '\n' };
    host_write(1, flag, 8);
    host_write(1, flag + 8, 4);
    host_write(2, stderr_bytes, 3);
    if (argc < 1 || argv[argc] || !argv[0][0]) return 99;
    if (argc == 1) return 0;
    if (argv[1][0] == '-') host_exit(25);
    host_write(1, argv[1], length(argv[1]));
    host_write(1, flag + 11, 1);
    return 17;
}

EXPORT(sum) int sum(int a, int b) { return a + b; }
EXPORT(grow) int grow(void) { return __builtin_wasm_memory_grow(0, 1); }
EXPORT(raw_write) int raw_write(int fd, Byte *ptr, int len) { return host_write(fd, ptr, len); }
EXPORT(raw_call) int raw_call(Byte *name, int name_len, Byte *data, int len) { return host_call(name, name_len, data, len); }
EXPORT(task_poll) int task_poll(int task) { return host_poll(task); }
EXPORT(task_len) int task_len(int task) { return host_len(task); }
EXPORT(task_read) int task_read(int task, Byte *data, int cap) { return host_read(task, data, cap); }
EXPORT(task_drop) int task_drop(int task) { return host_drop(task); }
EXPORT(clock_ms) double clock_ms(int kind) { return host_clock(kind); }
EXPORT(math_probe) double math_probe(int op, double a, double b, double c) { return host_math(op, a, b, c); }
EXPORT(entropy_fill) int entropy_fill(void) { return host_entropy(scratch, sizeof(scratch)); }
EXPORT(large_scratch) Byte *large_scratch(void) { return scratch; }
EXPORT(float_text) int float_text(double n, int digits, int single) { return host_format(n, digits, single, scratch, 512); }
