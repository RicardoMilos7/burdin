// The part of the private GPU ABI which cannot be expressed as extern "C":
// runtime function pointers, by-value WebGPU structs and foreign callbacks.
// See spec/gpu-backends.md. No driver is required to build an application.
#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif
#include "carrot_gpu.h"
#include "wgpu.h"
#include "gpu_shaders.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
typedef volatile LONG Counter;
#define INC(x) InterlockedIncrement(&(x))
#define DEC(x) InterlockedDecrement(&(x))
#define LOAD(x) InterlockedCompareExchange(&(x), 0, 0)
#define STORE(x, v) InterlockedExchange(&(x), (v))
#ifdef _MSC_VER
#define TLS __declspec(thread)
#else
#define TLS _Thread_local
#endif
#else
#include <dlfcn.h>
#include <pthread.h>
#include <stdatomic.h>
#include <unistd.h>
#ifdef __APPLE__
#include <mach-o/dyld.h>
#endif
typedef _Atomic int Counter;
#define INC(x) (atomic_fetch_add(&(x), 1) + 1)
#define DEC(x) (atomic_fetch_sub(&(x), 1) - 1)
#define LOAD(x) atomic_load(&(x))
#define STORE(x, v) atomic_store(&(x), (v))
#define TLS _Thread_local
#endif

// The native extension header declares functions rather than proc aliases.
typedef uint32_t (*WGPUProcGetVersion)(void);
typedef size_t (*WGPUProcInstanceEnumerateAdapters)(WGPUInstance, const WGPUInstanceEnumerateAdapterOptions *, WGPUAdapter *);
typedef WGPUBool (*WGPUProcDevicePoll)(WGPUDevice, WGPUBool, const WGPUSubmissionIndex *);
typedef float (*WGPUProcQueueGetTimestampPeriod)(WGPUQueue);
typedef void (*WGPUProcSetLogCallback)(WGPULogCallback, void *);
typedef void (*WGPUProcSetLogLevel)(WGPULogLevel);
static struct {
#define GPU_PROC(name) WGPUProc##name name;
#include "gpu_procs.h"
#undef GPU_PROC
} p;

#define ERROR_SIZE 4096
static TLS char last_error[ERROR_SIZE];
static const char *loader_error;
static void *fail(const char *msg) {
    snprintf(last_error, sizeof last_error, "%s", msg);
    return NULL;
}
const char *cgp_error(void) { return last_error; }

static void copy_view(char *out, size_t cap, WGPUStringView view) {
    size_t n = !view.data ? 0 : view.length == WGPU_STRLEN ? strlen(view.data) : view.length;
    if (n >= cap) {
        n = cap - 1;
        // Don't cut a UTF-8 code point in half at the end of a diagnostic.
        while (n && ((unsigned char)view.data[n] & 0xc0) == 0x80) --n;
    }
    if (n) memcpy(out, view.data, n);
    out[n] = '\0';
}

#ifdef _WIN32
typedef HMODULE WgpuLib;
static WgpuLib open_wgpu_path(const char *path) {
    return LoadLibraryExA(path, NULL, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
}
static WgpuLib open_wgpu_default(const char *name) {
    return LoadLibraryExA(name, NULL, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
}
static int current_exe_dir(char *out, size_t cap) {
    DWORD n = GetModuleFileNameA(NULL, out, (DWORD)cap);
    if (!n || n >= cap) return 0;
    char *sep = strrchr(out, '\\');
    char *alt = strrchr(out, '/');
    if (alt && (!sep || alt > sep)) sep = alt;
    if (!sep) return 0;
    *sep = '\0';
    return 1;
}
#else
typedef void *WgpuLib;
static WgpuLib open_wgpu_path(const char *path) {
    return dlopen(path, RTLD_LOCAL | RTLD_NOW);
}
static WgpuLib open_wgpu_default(const char *name) {
    return dlopen(name, RTLD_LOCAL | RTLD_NOW);
}
static int current_exe_dir(char *out, size_t cap) {
#ifdef __APPLE__
    uint32_t size = (uint32_t)cap;
    if (_NSGetExecutablePath(out, &size) != 0) return 0;
#else
    ssize_t n = readlink("/proc/self/exe", out, cap - 1);
    if (n <= 0 || (size_t)n >= cap) return 0;
    out[n] = '\0';
#endif
    char *sep = strrchr(out, '/');
    if (!sep) return 0;
    *sep = '\0';
    return 1;
}
#endif

static WgpuLib try_wgpu_join(const char *base, const char *rel, const char *libname) {
    if (!base || !*base) return NULL;
    char buf[4096];
    int n = rel && *rel
        ? snprintf(buf, sizeof buf, "%s/%s/%s", base, rel, libname)
        : snprintf(buf, sizeof buf, "%s/%s", base, libname);
    if (n <= 0 || (size_t)n >= sizeof buf) return NULL;
    return open_wgpu_path(buf);
}

// Cache the module for the lifetime of the process: unloading it would
// invalidate callbacks, function pointers and native handles held by users.
static void load_provider(void) {
    const char *path = getenv("CARROT_WGPU_LIBRARY");
#ifdef _WIN32
    const char *default_lib = "wgpu_native.dll";
#define LOOKUP(name) GetProcAddress(lib, "wgpu" #name)
#elif defined(__APPLE__)
    const char *default_lib = "libwgpu_native.dylib";
#define LOOKUP(name) dlsym(lib, "wgpu" #name)
#else
    const char *default_lib = "libwgpu_native.so";
#define LOOKUP(name) dlsym(lib, "wgpu" #name)
#endif
    WgpuLib lib = NULL;
    if (path && *path) {
        // Honor an explicit override strictly; never mask a bad path with a bundled copy.
        lib = open_wgpu_path(path);
    } else {
        char exe_dir[4096];
        if (current_exe_dir(exe_dir, sizeof exe_dir)) {
            static const char *const exe_rels[] = {"", "lib", "../lib", "providers", "resources/providers"};
            for (size_t i = 0; !lib && i < sizeof(exe_rels) / sizeof(exe_rels[0]); ++i) {
                lib = try_wgpu_join(exe_dir, exe_rels[i], default_lib);
            }
        }
        if (!lib) lib = try_wgpu_join(getenv("CARROT_HOME"), "lib", default_lib);
#ifdef _WIN32
        const char *local_app = getenv("LOCALAPPDATA");
        if (!lib) lib = try_wgpu_join(local_app, "carrot/lib", default_lib);
        if (!lib) lib = try_wgpu_join(local_app, "carrot/toolchains/stable/lib", default_lib);
        if (!lib) lib = try_wgpu_join(local_app, "carrot/toolchains/nightly/lib", default_lib);
#else
        const char *xdg_state = getenv("XDG_STATE_HOME");
        if (!lib) lib = try_wgpu_join(xdg_state, "carrot/lib", default_lib);
        if (!lib) lib = try_wgpu_join(xdg_state, "carrot/toolchains/stable/lib", default_lib);
        if (!lib) lib = try_wgpu_join(xdg_state, "carrot/toolchains/nightly/lib", default_lib);
        const char *home = getenv("HOME");
        if (!lib) lib = try_wgpu_join(home, ".local/state/carrot/lib", default_lib);
        if (!lib) lib = try_wgpu_join(home, ".local/state/carrot/toolchains/stable/lib", default_lib);
        if (!lib) lib = try_wgpu_join(home, ".local/state/carrot/toolchains/nightly/lib", default_lib);
#endif
        if (!lib) lib = open_wgpu_default(default_lib);
    }
    if (!lib) {
        loader_error = "wgpu-native not found; install Carrot's bundled wgpu-native or set CARROT_WGPU_LIBRARY to the absolute path of wgpu-native v29.0.1.1";
        return;
    }
#define GPU_PROC(name) do { \
    p.name = (WGPUProc##name)LOOKUP(name); \
    if (!p.name) { loader_error = "wgpu-native v29.0.1.1 required: missing wgpu" #name; return; } \
} while (0);
#include "gpu_procs.h"
#undef GPU_PROC
#undef LOOKUP
    if (p.GetVersion() != 0x1d000101u) loader_error = "wgpu-native ABI mismatch: expected v29.0.1.1";
}

#ifdef _WIN32
static BOOL CALLBACK initialize(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    (void)once; (void)param; (void)ctx;
    load_provider();
    return TRUE;
}
#endif
static int loaded(void) {
#ifdef _WIN32
    static INIT_ONCE once = INIT_ONCE_STATIC_INIT;
    InitOnceExecuteOnce(&once, initialize, NULL, NULL);
#else
    static pthread_once_t once = PTHREAD_ONCE_INIT;
    pthread_once(&once, load_provider);
#endif
    if (!loader_error) return 1;
    fail(loader_error);
    return 0;
}

// A context outlives every handle created on its device. Carrot owners may
// drop in any order. Resources hold the context, not one another.
typedef struct Scope {
    char message[ERROR_SIZE];
    struct Scope *previous;
} Scope;

// Texture alpha is independent of its pixel format and device usages.
enum { ALPHA_PREMULTIPLIED, ALPHA_STRAIGHT, ALPHA_COUNT };
enum { QUAD_FILTER_COUNT = 2 };
enum { QUAD_SOURCE_OVER, QUAD_ADDITIVE, QUAD_BLEND_COUNT };

typedef struct {
    Counter refs;
    WGPUInstance instance;
    WGPUAdapter adapter;
    WGPUDevice device;
    WGPUQueue queue;
    WGPULimits limits;
    char validation[ERROR_SIZE];
    char lost[ERROR_SIZE];
    Scope *scope;
    WGPURenderPipeline quads[QUAD_BLEND_COUNT][ALPHA_COUNT];
    WGPURenderPipeline replace;
    WGPUBindGroup replacement;
    WGPUSampler quad_samplers[QUAD_FILTER_COUNT];
    WGPUBuffer instances;
    WGPUBuffer viewport;
    uint64_t capacity;
} Context;

typedef enum {
    INSTANCE, ADAPTER, DEVICE, QUEUE, TEXTURE, VIEW, SAMPLER, BUFFER, SHADER,
    BIND_LAYOUT, BIND_GROUP, PIPE_LAYOUT, COMPUTE_PIPE, RENDER_PIPE,
    ENCODER, COMPUTE_PASS, RENDER_PASS, COMMANDS, SURFACE, BINDINGS, ADAPTER_LIST, QUERY_SET
} Kind;

// Render pass state survives pipeline changes. Keep the stream bounds and
// strip format separate from the vertex/index buffers most recently bound.
typedef struct {
    uint32_t stride, last_byte;
    WGPUIndexFormat strip_index;
    int per_instance, strip;
} VertexInput;
enum { HAS_PIPELINE = 1u, NEEDS_BLEND_CONSTANT = 2u, HAS_BLEND_CONSTANT = 4u };
// In the flags of explicit layout, builder and bind group objects only.
enum { HAS_STORAGE_TEXTURE_SLOT = 1u, HAS_DYNAMIC_STORAGE_BUFFER = 2u };

typedef struct {
    uint32_t binding, storage;
    uint64_t max_offset;
} DynamicBuffer;

typedef struct {
    uint32_t format, present, alpha, latency;
} SurfaceOptions;
typedef struct {
    SurfaceOptions requested;
    WGPUPresentMode applied_present;
    WGPUCompositeAlphaMode applied_alpha;
} SurfaceState;

typedef struct Object {
    Counter refs;
    Kind kind;
    void *raw;
    Context *ctx;
    struct Object *parent;
    uint64_t size, usage, id;
    uint32_t width, height, flags, mip_count, sample_count;
    WGPUTextureFormat format, depth_format;
    VertexInput input;
    uint64_t vertex_bytes;
    // Keep slot zero inline. Only multi-stream pipelines and passes allocate.
    VertexInput *additional_inputs;
    uint64_t *additional_vertex_bytes;
    size_t input_count;
    struct Object *vertex_pipeline;
    WGPUIndexFormat index_format;
    WGPURenderPipeline blit;
    SurfaceState *surface_state;
    WGPUBindGroup source;
    WGPUBindGroup paint[QUAD_BLEND_COUNT][QUAD_FILTER_COUNT]; // one lazy group per inferred layout and filter
    uint64_t source_id;
    WGPUTextureView view;
    uint8_t *mapping;
    // Keep staging buffers alive and unmapped until submit or encoder drop.
    struct Object **staging;
    size_t staged, reserved, pending;
    // Explicit layout metadata survives short-lived builders and wrappers.
    struct Object **layouts;
    size_t layout_count;
    DynamicBuffer *dynamic_buffers;
    size_t dynamic_count;
    uint32_t *static_uniforms;
    size_t static_uniform_count;
    uint32_t storage_texture_binding; // This explicit layout's single writable image slot.
} Object;

static void release_context(Context *ctx) {
    if (!ctx || DEC(ctx->refs)) return;
    while (ctx->scope) {
        Scope *scope = ctx->scope;
        ctx->scope = scope->previous;
        free(scope);
    }
    if (ctx->replacement) p.BindGroupRelease(ctx->replacement);
    if (ctx->replace) p.RenderPipelineRelease(ctx->replace);
    if (ctx->viewport) p.BufferRelease(ctx->viewport);
    if (ctx->instances) p.BufferRelease(ctx->instances);
    for (size_t i = 0; i < QUAD_FILTER_COUNT; ++i)
        if (ctx->quad_samplers[i]) p.SamplerRelease(ctx->quad_samplers[i]);
    for (unsigned b = 0; b < QUAD_BLEND_COUNT; ++b)
        for (unsigned a = 0; a < ALPHA_COUNT; ++a)
            if (ctx->quads[b][a]) p.RenderPipelineRelease(ctx->quads[b][a]);
    if (ctx->queue) p.QueueRelease(ctx->queue);
    if (ctx->device) p.DeviceRelease(ctx->device);
    if (ctx->adapter) p.AdapterRelease(ctx->adapter);
    if (ctx->instance) p.InstanceRelease(ctx->instance);
    free(ctx);
}

typedef struct { size_t count; WGPUAdapter *items; } Adapters;
static void release_adapters(Adapters *adapters) {
    for (size_t i = 0; i < adapters->count; ++i)
        if (adapters->items[i]) p.AdapterRelease(adapters->items[i]);
    free(adapters->items);
    free(adapters);
}
static void release_bindings(void *raw);
static void release_raw(Kind kind, void *raw) {
    if (!raw) return;
    switch (kind) {
    case INSTANCE: p.InstanceRelease(raw); break;
    case ADAPTER: p.AdapterRelease(raw); break;
    case DEVICE: case QUEUE: break; // owned by the shared context
    case TEXTURE: p.TextureRelease(raw); break;
    case VIEW: p.TextureViewRelease(raw); break;
    case SAMPLER: p.SamplerRelease(raw); break;
    case BUFFER: p.BufferRelease(raw); break;
    case SHADER: p.ShaderModuleRelease(raw); break;
    case QUERY_SET: p.QuerySetRelease(raw); break;
    case BIND_LAYOUT: p.BindGroupLayoutRelease(raw); break;
    case BIND_GROUP: p.BindGroupRelease(raw); break;
    case PIPE_LAYOUT: p.PipelineLayoutRelease(raw); break;
    case COMPUTE_PIPE: p.ComputePipelineRelease(raw); break;
    case RENDER_PIPE: p.RenderPipelineRelease(raw); break;
    case ENCODER: p.CommandEncoderRelease(raw); break;
    case COMPUTE_PASS: p.ComputePassEncoderRelease(raw); break;
    case RENDER_PASS: p.RenderPassEncoderRelease(raw); break;
    case COMMANDS: p.CommandBufferRelease(raw); break;
    case SURFACE: p.SurfaceRelease(raw); break;
    case BINDINGS: release_bindings(raw); break;
    case ADAPTER_LIST: release_adapters(raw); break;
    }
}

void cgp_release(void *handle) {
    Object *obj = handle;
    if (!obj || DEC(obj->refs)) return;
    for (size_t i = 0; i < obj->staged; ++i) {
        --obj->staging[i]->pending;
        cgp_release(obj->staging[i]);
    }
    free(obj->staging);
    if (obj->mapping) p.BufferUnmap(obj->raw);
    for (unsigned b = 0; b < QUAD_BLEND_COUNT; ++b)
        for (size_t i = 0; i < QUAD_FILTER_COUNT; ++i)
            if (obj->paint[b][i]) p.BindGroupRelease(obj->paint[b][i]);
    if (obj->view) p.TextureViewRelease(obj->view);
    if (obj->source) p.BindGroupRelease(obj->source);
    if (obj->blit) p.RenderPipelineRelease(obj->blit);
    free(obj->surface_state);
    release_raw(obj->kind, obj->raw);
    for (size_t i = 0; i < obj->layout_count; ++i) cgp_release(obj->layouts[i]);
    free(obj->layouts);
    free(obj->dynamic_buffers);
    free(obj->static_uniforms);
    free(obj->additional_inputs);
    free(obj->additional_vertex_bytes);
    cgp_release(obj->vertex_pipeline);
    release_context(obj->ctx);
    cgp_release(obj->parent);
    free(obj);
}
void *cgp_raw(void *handle) { return ((Object *)handle)->raw; }

static Object *retain(Object *obj) {
    (void)INC(obj->refs);
    return obj;
}

// wgpu-native 29 delivers errors synchronously from API calls or on poll.
// Callbacks only copy the message: reentering the driver here can deadlock.
static void on_error(WGPUDevice const *dev, WGPUErrorType type, WGPUStringView message, void *data, void *unused) {
    (void)dev; (void)type; (void)unused;
    Context *ctx = data;
    if (!ctx->validation[0]) copy_view(ctx->validation, ERROR_SIZE, message);
}
static void on_lost(WGPUDevice const *dev, WGPUDeviceLostReason reason, WGPUStringView message, void *data, void *unused) {
    (void)dev; (void)reason; (void)unused;
    Context *ctx = data;
    if (ctx->lost[0]) return;
    copy_view(ctx->lost, ERROR_SIZE, message);
    if (!ctx->lost[0]) strcpy(ctx->lost, "device lost");
}

// The pinned provider completes error-scope pops inline. Drain at checked
// boundaries so that an invalid native object never escapes as a successful
// Carrot owner, even while the application has an open validation scope.
static void scope_result(WGPUPopErrorScopeStatus status, WGPUErrorType type, WGPUStringView msg,
                         void *data, void *unused) {
    (void)unused;
    Context *ctx = data;
    if (status != WGPUPopErrorScopeStatus_Success || type != WGPUErrorType_NoError)
        copy_view(ctx->validation, ERROR_SIZE, msg);
}
static void drain(Context *ctx, int renew) {
    WGPUPopErrorScopeCallbackInfo cb = WGPU_POP_ERROR_SCOPE_CALLBACK_INFO_INIT;
    cb.mode = WGPUCallbackMode_AllowSpontaneous;
    cb.callback = scope_result;
    cb.userdata1 = ctx;
    p.DevicePopErrorScope(ctx->device, cb);
    if (ctx->validation[0] && !ctx->scope->message[0])
        memcpy(ctx->scope->message, ctx->validation, ERROR_SIZE);
    if (renew) p.DevicePushErrorScope(ctx->device, WGPUErrorFilter_Validation);
}

// Do not re-enter a lost device. In particular wgpu-native treats some
// poll/submit failures as fatal. Keep the first device-lost reason sticky.
static int alive(Context *ctx) {
    if (!ctx || !ctx->lost[0]) return 1;
    fail(ctx->lost);
    return 0;
}
static int healthy(Context *ctx) {
    if (!ctx) return 1;
    if (!alive(ctx)) return 0;
    if (ctx->scope) drain(ctx, 1);
    if (!ctx->validation[0]) return 1;
    fail(ctx->validation);
    ctx->validation[0] = 0;
    return 0;
}
int32_t cgp_health(void *device) {
    Context *ctx = ((Object *)device)->ctx;
    if (!alive(ctx)) return 0;
    p.DevicePoll(ctx->device, 0, NULL);
    return healthy(ctx);
}

// Do not use handle addresses as cache keys: allocators can reuse an
// address immediately after releasing an atlas or recreating a device.
static uint64_t next_id(void) {
#ifdef _WIN32
    static volatile LONG64 counter;
    return (uint64_t)InterlockedIncrement64(&counter);
#else
    static _Atomic uint64_t counter;
    return atomic_fetch_add(&counter, 1) + 1;
#endif
}
size_t cgp_id(void *object) { return (size_t)((Object *)object)->id; }

static Object *wrap(Context *ctx, Kind kind, void *raw) {
    if (!healthy(ctx)) { release_raw(kind, raw); return NULL; }
    if (!raw) return fail("wgpu-native returned no handle");
    Object *obj = calloc(1, sizeof *obj);
    if (!obj) { release_raw(kind, raw); return fail("out of memory allocating GPU handle"); }
    obj->refs = 1;
    obj->id = next_id();
    obj->kind = kind;
    obj->sample_count = 1;
    obj->raw = raw;
    obj->ctx = ctx;
    if (ctx) (void)INC(ctx->refs);
    return obj;
}

static const WGPUBackendType backends[] = {
    WGPUBackendType_Undefined, WGPUBackendType_Vulkan, WGPUBackendType_Metal,
    WGPUBackendType_D3D12, WGPUBackendType_OpenGLES
};
static const WGPUFeatureName features[] = {
    WGPUFeatureName_TimestampQuery, WGPUFeatureName_ShaderF16, WGPUFeatureName_DepthClipControl,
    WGPUFeatureName_TextureCompressionBC, WGPUFeatureName_Float32Filterable,
    WGPUFeatureName_IndirectFirstInstance
};
#define COUNT(a) (sizeof(a) / sizeof((a)[0]))

void *cgp_instance(int32_t backend, int32_t debug) {
    if (!loaded()) return NULL;
    if ((unsigned)backend >= COUNT(backends)) return fail("invalid backend");
    WGPUInstanceExtras extra = {0};
    extra.chain.sType = (WGPUSType)WGPUSType_InstanceExtras;
    switch (backend) {
    case 1: extra.backends = WGPUInstanceBackend_Vulkan; break;
    case 2: extra.backends = WGPUInstanceBackend_Metal; break;
    case 3: extra.backends = WGPUInstanceBackend_DX12; break;
    case 4: extra.backends = WGPUInstanceBackend_GL; break;
    }
    // Indirect arguments may be written entirely on the GPU. Keep their
    // provider-side validation on even when debug layers are disabled.
    extra.flags = WGPUInstanceFlag_ValidationIndirectCall;
    if (debug) extra.flags |= WGPUInstanceFlag_Debugging;
    WGPUInstanceDescriptor desc = WGPU_INSTANCE_DESCRIPTOR_INIT;
    desc.nextInChain = &extra.chain;
    Object *instance = wrap(NULL, INSTANCE, p.CreateInstance(&desc));
    if (instance) instance->flags = (uint32_t)backend;
    return instance;
}

static WGPUAdapter adapter_of(Object *obj) { return obj->ctx ? obj->ctx->adapter : obj->raw; }

static TLS char adapter_name[512];
static void adapter_info(Object *obj, int *backend, int *software) {
    WGPUAdapterInfo info = WGPU_ADAPTER_INFO_INIT;
    *backend = *software = 0;
    adapter_name[0] = 0;
    if (p.AdapterGetInfo(adapter_of(obj), &info) == WGPUStatus_Success) {
        for (size_t i = 1; i < COUNT(backends); ++i)
            if (info.backendType == backends[i]) *backend = (int)i;
        if (info.backendType == WGPUBackendType_OpenGL) *backend = 4;
        *software = info.adapterType == WGPUAdapterType_CPU;
        copy_view(adapter_name, sizeof adapter_name, info.device);
        p.AdapterInfoFreeMembers(info);
    }
}
int32_t cgp_backend(void *obj) { int b, s; adapter_info(obj, &b, &s); return b; }
int32_t cgp_software(void *obj) { int b, s; adapter_info(obj, &b, &s); return s; }
const char *cgp_name(void *obj) { int b, s; adapter_info(obj, &b, &s); return adapter_name; }

uint32_t cgp_features(void *handle) {
    Object *obj = handle;
    uint32_t result = 0;
    for (size_t i = 0; i < COUNT(features); ++i) {
        WGPUBool present = obj->ctx ? p.DeviceHasFeature(obj->ctx->device, features[i])
                                   : p.AdapterHasFeature(obj->raw, features[i]);
        if (present) result |= 1u << i;
    }
    return result;
}
uint64_t cgp_limit(void *handle, uint32_t field) {
    Object *obj = handle;
    WGPULimits limits = WGPU_LIMITS_INIT;
    if (obj->ctx) limits = obj->ctx->limits;
    else p.AdapterGetLimits(obj->raw, &limits);
    switch (field) {
    case 0: return limits.maxBufferSize;
    case 1: return limits.maxTextureDimension2D;
    case 2: return limits.maxBindGroups;
    case 3: return limits.maxStorageBufferBindingSize;
    case 4: return limits.maxComputeWorkgroupsPerDimension;
    case 5: return limits.maxComputeInvocationsPerWorkgroup;
    case 6: return limits.minUniformBufferOffsetAlignment;
    default: return 0;
    }
}
// Keep the portable Carrot-facing array independent of native struct padding.
int32_t cgp_resource_limits(void *handle, uint64_t *out, size_t count) {
    Object *obj = handle;
    if (!out || count != 25 || !obj || (obj->kind != DEVICE && obj->kind != ADAPTER)) {
        fail("expected an adapter or a device and a complete resource-limit output array");
        return 0;
    }
    WGPULimits limits = WGPU_LIMITS_INIT;
    if (obj->ctx) {
        if (!alive(obj->ctx)) return 0;
        limits = obj->ctx->limits;
    } else if (p.AdapterGetLimits(obj->raw, &limits) != WGPUStatus_Success) {
        fail("adapter did not report resource limits");
        return 0;
    }
    out[0] = limits.maxTextureDimension1D;
    out[1] = limits.maxTextureDimension3D;
    out[2] = limits.maxTextureArrayLayers;
    out[3] = limits.maxBindGroupsPlusVertexBuffers;
    out[4] = limits.maxBindingsPerBindGroup;
    out[5] = limits.maxDynamicUniformBuffersPerPipelineLayout;
    out[6] = limits.maxDynamicStorageBuffersPerPipelineLayout;
    out[7] = limits.maxSampledTexturesPerShaderStage;
    out[8] = limits.maxSamplersPerShaderStage;
    out[9] = limits.maxStorageBuffersPerShaderStage;
    out[10] = limits.maxStorageTexturesPerShaderStage;
    out[11] = limits.maxUniformBuffersPerShaderStage;
    out[12] = limits.maxUniformBufferBindingSize;
    out[13] = limits.minUniformBufferOffsetAlignment;
    out[14] = limits.minStorageBufferOffsetAlignment;
    out[15] = limits.maxVertexBuffers;
    out[16] = limits.maxVertexAttributes;
    out[17] = limits.maxVertexBufferArrayStride;
    out[18] = limits.maxInterStageShaderVariables;
    out[19] = limits.maxColorAttachments;
    out[20] = limits.maxColorAttachmentBytesPerSample;
    out[21] = limits.maxComputeWorkgroupStorageSize;
    out[22] = limits.maxComputeWorkgroupSizeX;
    out[23] = limits.maxComputeWorkgroupSizeY;
    out[24] = limits.maxComputeWorkgroupSizeZ;
    return 1;
}
void *cgp_queue(void *device) {
    Context *ctx = ((Object *)device)->ctx;
    return wrap(ctx, QUEUE, ctx->queue);
}

// One reference belongs to the Carrot task. Only deferred provider callbacks
// need another reference; IO4's caller waits for the helper before resuming.
// Never put a pointer into a parked task's stack in callback userdata.
typedef struct {
    Counter refs, status;
    Object *owner, *result;
    char error[ERROR_SIZE];
    int32_t power, fallback, enumerate;
    uint32_t required;
    uint64_t max_buffer;
} Job;

static Job *new_job(Object *owner) {
    Job *job = calloc(1, sizeof *job);
    if (!job) return fail("out of memory scheduling GPU request");
    job->refs = 1;
    job->owner = retain(owner);
    return job;
}
void cgp_close_job(void *ptr) {
    Job *job = ptr;
    if (!job || DEC(job->refs)) return;
    cgp_release(job->result);
    cgp_release(job->owner);
    free(job);
}
static void complete(Job *job, int ok) {
    STORE(job->status, ok ? 1 : -1);
    cgp_close_job(job);
}
int32_t cgp_check_job(void *ptr) {
    Job *job = ptr;
    Context *ctx = job->owner->ctx;
    if (!alive(ctx)) return -1;
    if (ctx && !LOAD(job->status)) p.DevicePoll(ctx->device, 0, NULL);
    if (!alive(ctx)) return -1;
    int status = LOAD(job->status);
    if (status < 0) fail(job->error[0] ? job->error : "GPU request failed");
    return status;
}
void *cgp_take(void *ptr) {
    Job *job = ptr;
    Object *out = job->result;
    job->result = NULL;
    return out;
}

static void acquired(WGPURequestAdapterStatus status, WGPUAdapter adapter, WGPUStringView msg, void *data, void *unused) {
    (void)unused;
    Job *job = data;
    if (status != WGPURequestAdapterStatus_Success) { copy_view(job->error, ERROR_SIZE, msg); return; }
    job->result = wrap(NULL, ADAPTER, adapter);
    if (job->result) job->result->parent = retain(job->owner);
    else snprintf(job->error, ERROR_SIZE, "%s", last_error);
}

static void opened(WGPURequestDeviceStatus status, WGPUDevice dev, WGPUStringView msg, void *data, void *unused) {
    Job *job = data;
    Context *ctx = unused;
    if (status != WGPURequestDeviceStatus_Success) { copy_view(job->error, ERROR_SIZE, msg); return; }
    ctx->device = dev;
    ctx->queue = p.DeviceGetQueue(dev);
    ctx->limits = WGPU_LIMITS_INIT;
    p.DeviceGetLimits(dev, &ctx->limits);
    job->result = wrap(ctx, DEVICE, dev);
    if (!job->result) snprintf(job->error, ERROR_SIZE, "%s", last_error);
}

static void enumerate_adapters(Job *job) {
    Object *instance = job->owner;
    Adapters *list = calloc(1, sizeof *list);
    if (!list) { strcpy(job->error, "out of memory enumerating adapters"); return; }
    size_t count = p.InstanceEnumerateAdapters(instance->raw, NULL, NULL);
    if (count) {
        // This provider uses the standard count-then-fill ABI. Keep some
        // spare slots in case a second GPU comes online between queries.
        if (count > SIZE_MAX / sizeof(WGPUAdapter) - 64 ||
            !(list->items = calloc(count + 64, sizeof(WGPUAdapter)))) {
            release_adapters(list);
            strcpy(job->error, "out of memory allocating adapter list");
            return;
        }
        list->count = p.InstanceEnumerateAdapters(instance->raw, NULL, list->items);
    }
    job->result = wrap(NULL, ADAPTER_LIST, list);
    if (job->result) job->result->parent = retain(instance);
    else snprintf(job->error, ERROR_SIZE, "%s", last_error);
}
size_t cgp_adapter_count(void *list) {
    return ((Adapters *)cgp_raw(list))->count;
}
void *cgp_adapter_take(void *list, size_t index) {
    Object *owner = list;
    Adapters *adapters = owner->raw;
    if (index >= adapters->count || !adapters->items[index]) return fail("invalid adapter index");
    Object *obj = wrap(NULL, ADAPTER, adapters->items[index]);
    adapters->items[index] = NULL;
    if (obj) obj->parent = retain(owner->parent);
    return obj;
}

static void choose_adapter(Job *job) {
    WGPURequestAdapterOptions opts = WGPU_REQUEST_ADAPTER_OPTIONS_INIT;
    opts.forceFallbackAdapter = job->fallback != 0;
    opts.powerPreference = job->power ? WGPUPowerPreference_LowPower : WGPUPowerPreference_HighPerformance;
    WGPURequestAdapterCallbackInfo cb = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    cb.mode = WGPUCallbackMode_AllowSpontaneous;
    cb.callback = acquired;
    cb.userdata1 = job;
    if (job->owner->flags) {
        opts.backendType = backends[job->owner->flags];
        p.InstanceRequestAdapter(job->owner->raw, &opts, cb);
        return;
    }
    // Prefer hardware even when a software driver exists on an earlier API.
#ifdef _WIN32
    static const int order[] = {3, 1, 4};
#elif defined(__APPLE__)
    static const int order[] = {2, 1, 4};
#else
    static const int order[] = {1, 4};
#endif
    Object *software = NULL;
    for (size_t i = 0; i < COUNT(order); ++i) {
        opts.backendType = backends[order[i]];
        p.InstanceRequestAdapter(job->owner->raw, &opts, cb);
        if (!job->result) continue;
        if (job->fallback || !cgp_software(job->result)) { cgp_release(software); return; }
        if (!software) software = job->result;
        else cgp_release(job->result);
        job->result = NULL;
    }
    job->result = software;
}

static void open_device(Job *job) {
    Context *ctx = calloc(1, sizeof *ctx);
    if (!ctx) { strcpy(job->error, "out of memory opening device"); return; }
    ctx->refs = 1;
    ctx->instance = job->owner->parent->raw;
    ctx->adapter = job->owner->raw;
    p.InstanceAddRef(ctx->instance);
    p.AdapterAddRef(ctx->adapter);
    WGPUFeatureName requested[COUNT(features)];
    WGPUDeviceDescriptor desc = WGPU_DEVICE_DESCRIPTOR_INIT;
    desc.requiredFeatures = requested;
    for (size_t i = 0; i < COUNT(features); ++i)
        if (job->required & (1u << i)) requested[desc.requiredFeatureCount++] = features[i];
    WGPULimits limits = WGPU_LIMITS_INIT;
    if (job->max_buffer) {
        limits.maxBufferSize = job->max_buffer;
        desc.requiredLimits = &limits;
    }
    desc.uncapturedErrorCallbackInfo.callback = on_error;
    desc.uncapturedErrorCallbackInfo.userdata1 = ctx;
    desc.deviceLostCallbackInfo.callback = on_lost;
    desc.deviceLostCallbackInfo.mode = WGPUCallbackMode_AllowSpontaneous;
    desc.deviceLostCallbackInfo.userdata1 = ctx;
    WGPURequestDeviceCallbackInfo cb = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
    cb.mode = WGPUCallbackMode_AllowSpontaneous;
    cb.callback = opened;
    cb.userdata1 = job;
    cb.userdata2 = ctx;
    p.AdapterRequestDevice(ctx->adapter, &desc, cb);
    release_context(ctx);
}

// A Carrot blocking extern (IO4). The caller has already tried a nonblocking
// poll, so only pending work reaches a helper. This provider invokes adapter
// and device callbacks inline; mapping and queue callbacks run on poll.
// Return errors through the job, not through the helper's thread-local slot.
void cgp_drive(void *ptr) {
    Job *job = ptr;
    if (LOAD(job->status)) return;
    Context *ctx = job->owner->ctx;
    if (ctx) {
        if (!ctx->lost[0]) p.DevicePoll(ctx->device, 1, NULL);
        return;
    }
    if (job->enumerate) enumerate_adapters(job);
    else if (job->owner->kind == INSTANCE) choose_adapter(job);
    else open_device(job);
    STORE(job->status, job->result ? 1 : -1);
}
void *cgp_enumerate(void *instance) {
    Job *job = new_job(instance);
    if (!job) return NULL;
    job->enumerate = 1;
    return job;
}
void *cgp_request_adapter(void *instance, int32_t power, int32_t fallback) {
    Job *job = new_job(instance);
    if (!job) return NULL;
    job->power = power;
    job->fallback = fallback;
    return job;
}
void *cgp_request_device(void *adapter, uint32_t required, uint64_t max_buffer) {
    if (required & ~cgp_features(adapter)) return fail("requested feature not available on this adapter");
    if (max_buffer > cgp_limit(adapter, 0)) return fail("requested max_buffer_size exceeds adapter limits");
    Job *job = new_job(adapter);
    if (!job) return NULL;
    job->required = required;
    job->max_buffer = max_buffer;
    return job;
}

static int same_device(Context *ctx, Object *other) {
    if (other->ctx == ctx) return alive(ctx);
    fail("resource belongs to a different device");
    return 0;
}

static WGPUStringView str_view(const char *text, size_t n) {
    WGPUStringView view = { text, n };
    return view;
}
static WGPUShaderModule shader(Context *ctx, const char *code, size_t n) {
    if (!alive(ctx)) return NULL;
    WGPUShaderSourceWGSL source = WGPU_SHADER_SOURCE_WGSL_INIT;
    source.code = str_view(code, n);
    WGPUShaderModuleDescriptor desc = WGPU_SHADER_MODULE_DESCRIPTOR_INIT;
    desc.nextInChain = &source.chain;
    WGPUShaderModule module = p.DeviceCreateShaderModule(ctx->device, &desc);
    if (!healthy(ctx)) { if (module) p.ShaderModuleRelease(module); return NULL; }
    return module;
}

static WGPUBuffer buffer_new(Context *ctx, uint64_t size, WGPUBufferUsage usage) {
    WGPUBufferDescriptor desc = WGPU_BUFFER_DESCRIPTOR_INIT;
    desc.size = size;
    desc.usage = usage;
    return p.DeviceCreateBuffer(ctx->device, &desc);
}
static Object *buffer_object(Context *ctx, uint64_t size, WGPUBufferUsage usage) {
    if (!alive(ctx)) return NULL;
    if (!size || size > ctx->limits.maxBufferSize) return fail("invalid buffer size or device limit exceeded");
    Object *obj = wrap(ctx, BUFFER, buffer_new(ctx, size, usage));
    if (obj) { obj->size = size; obj->usage = usage; }
    return obj;
}
static void mapped(WGPUMapAsyncStatus status, WGPUStringView msg, void *data, void *unused) {
    (void)unused;
    Job *job = data;
    if (status != WGPUMapAsyncStatus_Success) copy_view(job->error, ERROR_SIZE, msg);
    complete(job, status == WGPUMapAsyncStatus_Success);
}
void *cgp_map(void *buffer, int32_t write) {
    Object *obj = buffer;
    if (!alive(obj->ctx)) return NULL;
    if (obj->pending) return fail("submit or discard commands referencing this buffer before mapping");
    if (obj->mapping || (obj->size & 3)) return fail("buffer already mapped or size not aligned to four bytes");
    if (!(obj->usage & (write ? WGPUBufferUsage_MapWrite : WGPUBufferUsage_MapRead)))
        return fail("buffer was not created with the requested map usage");
    Job *job = new_job(obj);
    if (!job) return NULL;
    WGPUBufferMapCallbackInfo cb = WGPU_BUFFER_MAP_CALLBACK_INFO_INIT;
    cb.mode = WGPUCallbackMode_AllowProcessEvents;
    cb.callback = mapped;
    cb.userdata1 = job;
    (void)INC(job->refs);
    p.BufferMapAsync(obj->raw, write ? WGPUMapMode_Write : WGPUMapMode_Read, 0, (size_t)obj->size, cb);
    return job;
}
const uint8_t *cgp_mapped(void *buffer) {
    Object *obj = buffer;
    // Called only after a successful map job; a second read reuses the same
    // pointer rather than requesting an overlapping range from wgpu.
    if (!obj->mapping) {
        if (obj->usage & WGPUBufferUsage_MapWrite)
            obj->mapping = p.BufferGetMappedRange(obj->raw, 0, (size_t)obj->size);
        else obj->mapping = (uint8_t *)p.BufferGetConstMappedRange(obj->raw, 0, (size_t)obj->size);
    }
    return obj->mapping;
}
int32_t cgp_unmap(void *buffer) {
    Object *obj = buffer;
    if (!obj->mapping) { fail("buffer is not mapped"); return 0; }
    p.BufferUnmap(obj->raw);
    obj->mapping = NULL;
    return healthy(obj->ctx);
}

static void submitted(WGPUQueueWorkDoneStatus status, WGPUStringView msg, void *data, void *unused) {
    (void)unused;
    Job *job = data;
    if (status != WGPUQueueWorkDoneStatus_Success) copy_view(job->error, ERROR_SIZE, msg);
    complete(job, status == WGPUQueueWorkDoneStatus_Success);
}
void *cgp_submitted(void *queue) {
    Object *obj = queue;
    if (!alive(obj->ctx)) return NULL;
    Job *job = new_job(obj);
    if (!job) return NULL;
    WGPUQueueWorkDoneCallbackInfo cb = WGPU_QUEUE_WORK_DONE_CALLBACK_INFO_INIT;
    cb.mode = WGPUCallbackMode_AllowProcessEvents;
    cb.callback = submitted;
    cb.userdata1 = job;
    (void)INC(job->refs);
    p.QueueOnSubmittedWorkDone(obj->raw, cb);
    return job;
}

// Match the scalar format indices used in the Carrot render descriptors.
static const WGPUTextureFormat formats[] = {
    WGPUTextureFormat_RGBA8Unorm, WGPUTextureFormat_Undefined, WGPUTextureFormat_BGRA8Unorm,
    WGPUTextureFormat_Depth24Plus, WGPUTextureFormat_Depth24PlusStencil8
};
static int bgra_format(WGPUTextureFormat format) {
    return format == WGPUTextureFormat_BGRA8Unorm || format == WGPUTextureFormat_BGRA8UnormSrgb;
}
static int color_format(WGPUTextureFormat format) {
    return format == WGPUTextureFormat_RGBA8Unorm || format == WGPUTextureFormat_RGBA8UnormSrgb ||
           bgra_format(format);
}
static WGPUExtent3D extent(Object *tex) {
    WGPUExtent3D size = { tex->width, tex->height, 1 };
    return size;
}
// Only the opt-in, attachment-only path uses the portable four-sample count.
enum { COLOR_MSAA_SAMPLES = 4 };
enum { STORAGE_TEXTURE_MAX_AXIS = 16384, STORAGE_TEXTURE_MAX_PIXELS = 16 * 1024 * 1024 };
static int supports_storage_texture(const Context *ctx) {
    uint32_t limit = ctx->limits.maxStorageTexturesPerShaderStage;
    return limit != 0 && limit != WGPU_LIMIT_U32_UNDEFINED;
}
static uint32_t max_texture_mips(uint32_t width, uint32_t height) {
    uint32_t longest = width > height ? width : height;
    uint32_t levels = 1;
    while ((longest >>= 1) != 0) ++levels;
    return levels;
}
static void *make_texture(Context *ctx, const WGPUTextureDescriptor *desc, uint32_t alpha) {
    Object *obj = wrap(ctx, TEXTURE, p.DeviceCreateTexture(ctx->device, desc));
    if (!obj) return NULL;
    obj->width = desc->size.width;
    obj->height = desc->size.height;
    obj->format = desc->format;
    obj->mip_count = desc->mipLevelCount;
    obj->sample_count = desc->sampleCount;
    obj->flags = alpha;
    obj->usage = desc->usage;
    int needs_view = (desc->usage & (WGPUTextureUsage_TextureBinding | WGPUTextureUsage_RenderAttachment |
                                     WGPUTextureUsage_StorageBinding)) != 0;
    if (needs_view) obj->view = p.TextureCreateView(obj->raw, NULL);
    if (!healthy(ctx) || (needs_view && !obj->view)) { cgp_release(obj); return NULL; }
    return obj;
}
static void *texture_levels(void *device, uint32_t width, uint32_t height, uint32_t format,
                            uint32_t usage, uint32_t alpha, uint32_t levels, uint32_t samples) {
    Context *ctx = ((Object *)device)->ctx;
    if (!alive(ctx)) return NULL;
    uint32_t max = ctx->limits.maxTextureDimension2D;
    if (!width || !height || width > max || height > max || format >= COUNT(formats) ||
        formats[format] == WGPUTextureFormat_Undefined)
        return fail("invalid format, empty texture, or texture dimensions exceed device limits");
    const WGPUTextureUsage supported = WGPUTextureUsage_CopySrc | WGPUTextureUsage_CopyDst |
                                       WGPUTextureUsage_TextureBinding | WGPUTextureUsage_RenderAttachment |
                                       WGPUTextureUsage_StorageBinding;
    if (!usage || (usage & ~supported) || alpha >= ALPHA_COUNT)
        return fail("expected supported texture usages and alpha encoding");
    if (usage & WGPUTextureUsage_StorageBinding) {
        const WGPUTextureUsage storage = WGPUTextureUsage_StorageBinding |
                                         WGPUTextureUsage_CopySrc | WGPUTextureUsage_CopyDst;
        if (formats[format] != WGPUTextureFormat_RGBA8Unorm || levels != 1 || samples != 1 || (usage & ~storage))
            return fail("storage textures require single-level, single-sample RGBA8 and optional copy usages only");
        if (!supports_storage_texture(ctx))
            return fail("device has no usable storage texture slots");
        if (width > STORAGE_TEXTURE_MAX_AXIS || height > STORAGE_TEXTURE_MAX_AXIS ||
            (uint64_t)width * height > STORAGE_TEXTURE_MAX_PIXELS)
            return fail("storage texture exceeds 16384 pixels per axis or 16 Mi texels");
    }
    if (!color_format(formats[format])) {
        uint32_t mask = WGPUTextureUsage_RenderAttachment;
        if (formats[format] == WGPUTextureFormat_Depth24Plus) mask |= WGPUTextureUsage_TextureBinding;
        if ((usage & ~mask) || alpha != ALPHA_PREMULTIPLIED)
            return fail("unsupported depth texture usage or alpha encoding");
    }
    if (!levels || levels > max_texture_mips(width, height) || (levels > 1 &&
        (format != 0 || (usage & WGPUTextureUsage_RenderAttachment))))
        return fail("expected a valid RGBA8 sample mip chain without render attachment usage");
    WGPUTextureDescriptor desc = WGPU_TEXTURE_DESCRIPTOR_INIT;
    desc.format = formats[format];
    desc.dimension = WGPUTextureDimension_2D;
    desc.size.width = width;
    desc.size.height = height;
    desc.size.depthOrArrayLayers = 1;
    desc.mipLevelCount = levels;
    desc.sampleCount = samples;
    desc.usage = usage;
    return make_texture(ctx, &desc, alpha);
}
void *cgp_texture_config(void *device, uint32_t width, uint32_t height, uint32_t format,
                         uint32_t usage, uint32_t alpha) {
    return texture_levels(device, width, height, format, usage, alpha, 1, 1);
}
void *cgp_multisampled_color(void *device, uint32_t width, uint32_t height, uint32_t format, uint32_t alpha) {
    if (format != 0 && format != 2) return fail("multisampled color requires RGBA8 or BGRA8");
    return texture_levels(device, width, height, format, WGPUTextureUsage_RenderAttachment,
                          alpha, 1, COLOR_MSAA_SAMPLES);
}
void *cgp_texture_mips(void *device, uint32_t width, uint32_t height, uint32_t levels, uint32_t alpha) {
    return texture_levels(device, width, height, 0,
        WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopySrc | WGPUTextureUsage_CopyDst, alpha, levels, 1);
}
// R8/RG8 sample-only textures are intentionally outside color_format, so
// the four-byte upload, readback and draw paths cannot reinterpret them.
enum { PACKED_SAMPLE_MAX_AXIS = 16384, PACKED_SAMPLE_MAX_BYTES = 16 * 1024 * 1024 };
#define PACKED_SAMPLE_USAGE (WGPUTextureUsage_CopyDst | WGPUTextureUsage_TextureBinding)

typedef struct {
    WGPUTextureFormat format;
    uint32_t texel_bytes;
    const char *extent_error, *kind_error, *update_error;
} PackedSampleFormat;

static const PackedSampleFormat r8_mask_format = {
    WGPUTextureFormat_R8Unorm, 1,
    "expected an R8 mask within device and package limits with exactly one byte per texel",
    "expected a GPU device and an R8 mask",
    "R8 update requires exactly one byte per texel of an existing mask",
};
static const PackedSampleFormat rg8_sample_format = {
    WGPUTextureFormat_RG8Unorm, 2,
    "expected an RG8 texture within device and package limits with exactly two bytes per texel",
    "expected a GPU device and an RG8 sample texture",
    "RG8 update requires exactly two bytes per texel of an existing RG8 sample texture",
};

static int packed_sample_data_ok(uint32_t width, uint32_t height, const uint8_t *bytes, size_t count,
                                 const PackedSampleFormat *format) {
    if (!bytes || !width || !height || width > PACKED_SAMPLE_MAX_AXIS || height > PACKED_SAMPLE_MAX_AXIS)
        return 0;
    const uint64_t required = (uint64_t)width * height * format->texel_bytes;
    return required <= PACKED_SAMPLE_MAX_BYTES && required == (uint64_t)count;
}

static int32_t write_packed_sample(Context *ctx, Object *tex, const uint8_t *bytes, size_t count,
                                   const PackedSampleFormat *format) {
    WGPUTexelCopyTextureInfo dst = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    dst.texture = tex->raw;
    WGPUTexelCopyBufferLayout layout = WGPU_TEXEL_COPY_BUFFER_LAYOUT_INIT;
    // QueueWriteTexture needs only block alignment, not the 256-byte
    // alignment of command-encoder buffer/texture copies.
    layout.bytesPerRow = tex->width * format->texel_bytes;
    layout.rowsPerImage = tex->height;
    WGPUExtent3D size = extent(tex);
    p.QueueWriteTexture(ctx->queue, &dst, bytes, count, &layout, &size);
    return healthy(ctx);
}

static void *packed_sample_texture(void *device, uint32_t width, uint32_t height, const uint8_t *bytes, size_t count,
                                  const PackedSampleFormat *format) {
    Object *owner = device;
    if (!owner || owner->kind != DEVICE || !owner->ctx) return fail("expected a GPU device");
    Context *ctx = owner->ctx;
    if (!alive(ctx)) return NULL;
    const uint32_t max = ctx->limits.maxTextureDimension2D;
    if (!max || max == WGPU_LIMIT_U32_UNDEFINED || width > max || height > max ||
        !packed_sample_data_ok(width, height, bytes, count, format))
        return fail(format->extent_error);

    WGPUTextureDescriptor desc = WGPU_TEXTURE_DESCRIPTOR_INIT;
    desc.format = format->format;
    desc.dimension = WGPUTextureDimension_2D;
    desc.size = (WGPUExtent3D){width, height, 1};
    desc.mipLevelCount = 1;
    desc.sampleCount = 1;
    desc.usage = PACKED_SAMPLE_USAGE;
    Object *tex = make_texture(ctx, &desc, ALPHA_STRAIGHT);
    if (!tex) return NULL;
    if (!write_packed_sample(ctx, tex, bytes, count, format)) { cgp_release(tex); return NULL; }
    return tex;
}

static int32_t upload_packed_sample(void *device, void *texture, const uint8_t *bytes, size_t count,
                                    const PackedSampleFormat *format) {
    Object *owner = device, *tex = texture;
    if (!owner || owner->kind != DEVICE || !owner->ctx || !tex || tex->kind != TEXTURE) {
        fail(format->kind_error);
        return 0;
    }
    Context *ctx = owner->ctx;
    if (!same_device(ctx, tex)) return 0;
    if (tex->format != format->format || tex->usage != PACKED_SAMPLE_USAGE ||
        tex->mip_count != 1 || tex->sample_count != 1 || !packed_sample_data_ok(tex->width, tex->height, bytes, count, format)) {
        fail(format->update_error);
        return 0;
    }
    return write_packed_sample(ctx, tex, bytes, count, format);
}

void *cgp_r8_mask(void *device, uint32_t width, uint32_t height, const uint8_t *bytes, size_t count) {
    return packed_sample_texture(device, width, height, bytes, count, &r8_mask_format);
}
int32_t cgp_upload_r8_mask(void *device, void *texture, const uint8_t *bytes, size_t count) {
    return upload_packed_sample(device, texture, bytes, count, &r8_mask_format);
}
void *cgp_rg8_texture(void *device, uint32_t width, uint32_t height, const uint8_t *bytes, size_t count) {
    return packed_sample_texture(device, width, height, bytes, count, &rg8_sample_format);
}
int32_t cgp_upload_rg8_texture(void *device, void *texture, const uint8_t *bytes, size_t count) {
    return upload_packed_sample(device, texture, bytes, count, &rg8_sample_format);
}

void *cgp_bc1_mips(void *device, uint32_t width, uint32_t height, uint32_t levels) {
    Object *owner = device;
    if (!owner || owner->kind != DEVICE || !owner->ctx) return fail("expected a GPU device");
    Context *ctx = owner->ctx;
    if (!alive(ctx)) return NULL;
    if (!p.DeviceHasFeature(ctx->device, WGPUFeatureName_TextureCompressionBC))
        return fail("BC1 requires texture_compression_bc enabled when requesting this device");
    uint32_t max = ctx->limits.maxTextureDimension2D;
    // wgpu-core requires level zero to be block aligned. Padding it would
    // change logical extents and could change the layout of its later mips.
    if (!width || !height || (width & 3u) || (height & 3u) || width > max || height > max)
        return fail("BC1 base width and height must be nonzero multiples of four within device limits");
    if (!levels || levels > max_texture_mips(width, height))
        return fail("invalid BC1 mip count");
    WGPUTextureDescriptor desc = WGPU_TEXTURE_DESCRIPTOR_INIT;
    desc.format = WGPUTextureFormat_BC1RGBAUnorm;
    desc.dimension = WGPUTextureDimension_2D;
    desc.size = (WGPUExtent3D){width, height, 1};
    desc.mipLevelCount = levels;
    desc.sampleCount = 1;
    desc.usage = WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopyDst;
    return make_texture(ctx, &desc, ALPHA_STRAIGHT);
}
void *cgp_view(void *texture) {
    Object *tex = texture;
    if (!alive(tex->ctx)) return NULL;
    if (!tex->view || tex->sample_count != 1)
        return fail("copy-only or multisampled color texture has no public view");
    p.TextureViewAddRef(tex->view);
    Object *view = wrap(tex->ctx, VIEW, tex->view);
    if (view) {
        view->format = tex->format;
        view->usage = tex->usage;
        view->mip_count = tex->mip_count;
        view->sample_count = tex->sample_count;
    }
    return view;
}
static WGPUSampler sampler_new(Context *ctx, int linear) {
    WGPUSamplerDescriptor desc = WGPU_SAMPLER_DESCRIPTOR_INIT;
    desc.magFilter = desc.minFilter = linear ? WGPUFilterMode_Linear : WGPUFilterMode_Nearest;
    return p.DeviceCreateSampler(ctx->device, &desc);
}
void *cgp_sampler(void *device, int32_t linear) {
    Context *ctx = ((Object *)device)->ctx;
    if (!alive(ctx)) return NULL;
    return wrap(ctx, SAMPLER, sampler_new(ctx, linear));
}
static int sampler_descriptor(const uint32_t *options, size_t count, float lod_min, float lod_max,
                              WGPUSamplerDescriptor *desc) {
    if (!options || count != 8 || options[7] > WGPUCompareFunction_Always || options[0] > 2 || options[1] > 2 || options[2] > 2 ||
        options[3] > 1 || options[4] > 1 || options[5] > 1 || !options[6] || options[6] > 16 ||
        !isfinite(lod_min) || !isfinite(lod_max) || lod_min < 0 || lod_max < lod_min ||
        (options[6] > 1 && (!options[3] || !options[4] || !options[5]))) {
        fail("invalid sampler configuration");
        return 0;
    }
    static const WGPUAddressMode addresses[] = {
        WGPUAddressMode_ClampToEdge, WGPUAddressMode_Repeat, WGPUAddressMode_MirrorRepeat,
    };
    WGPUSamplerDescriptor init = WGPU_SAMPLER_DESCRIPTOR_INIT;
    *desc = init;
    desc->addressModeU = addresses[options[0]];
    desc->addressModeV = addresses[options[1]];
    desc->addressModeW = addresses[options[2]];
    desc->minFilter = options[3] ? WGPUFilterMode_Linear : WGPUFilterMode_Nearest;
    desc->magFilter = options[4] ? WGPUFilterMode_Linear : WGPUFilterMode_Nearest;
    desc->mipmapFilter = options[5] ? WGPUMipmapFilterMode_Linear : WGPUMipmapFilterMode_Nearest;
    desc->lodMinClamp = lod_min;
    desc->lodMaxClamp = lod_max;
    desc->maxAnisotropy = (uint16_t)options[6];
    desc->compare = (WGPUCompareFunction)options[7];
    return 1;
}

void *cgp_sampler_config(void *device, const uint32_t *options, size_t count, float lod_min, float lod_max) {
    Context *ctx = ((Object *)device)->ctx;
    WGPUSamplerDescriptor desc;
    if (!alive(ctx) || !sampler_descriptor(options, count, lod_min, lod_max, &desc)) return NULL;
    return wrap(ctx, SAMPLER, p.DeviceCreateSampler(ctx->device, &desc));
}

static uint32_t mip_axis(uint32_t base, uint32_t level) {
    uint32_t size = base >> level;
    return size ? size : 1;
}
static int32_t upload_level_region(void *device, void *texture, uint32_t level, uint32_t x, uint32_t y,
                                   uint32_t width, uint32_t height, const uint8_t *bytes,
                                   size_t count, uint32_t stride) {
    Context *ctx = ((Object *)device)->ctx;
    Object *tex = texture;
    if (!same_device(ctx, tex)) return 0;
    if (level >= tex->mip_count) {
        fail("mip level is outside this texture");
        return 0;
    }
    uint32_t level_width = mip_axis(tex->width, level), level_height = mip_axis(tex->height, level);
    if (tex->format != WGPUTextureFormat_RGBA8Unorm || !(tex->usage & WGPUTextureUsage_CopyDst) ||
        !width || !height || x > level_width || y > level_height ||
        width > level_width - x || height > level_height - y || width > UINT32_MAX / 4) {
        fail("expected a nonempty region within an RGBA8 copy-destination texture");
        return 0;
    }
    uint32_t row = width * 4;
    if (!stride) stride = row;
    // The final row need not include its padding. Never pass trailing rows
    // of an atlas to the driver, even if the caller supplied a larger slice.
    uint64_t required = (uint64_t)(height - 1) * stride + row;
    if (stride < row || stride % 4 || required > count) {
        fail("RGBA upload needs a complete source region and a word-aligned byte stride");
        return 0;
    }
    WGPUTexelCopyTextureInfo dst = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    dst.texture = tex->raw;
    dst.mipLevel = level;
    dst.origin.x = x;
    dst.origin.y = y;
    WGPUTexelCopyBufferLayout layout = WGPU_TEXEL_COPY_BUFFER_LAYOUT_INIT;
    layout.bytesPerRow = stride;
    layout.rowsPerImage = height;
    WGPUExtent3D size = { width, height, 1 };
    p.QueueWriteTexture(ctx->queue, &dst, bytes, (size_t)required, &layout, &size);
    return healthy(ctx);
}
int32_t cgp_upload_region(void *device, void *texture, uint32_t x, uint32_t y, uint32_t width,
                          uint32_t height, const uint8_t *bytes, size_t count, uint32_t stride) {
    return upload_level_region(device, texture, 0, x, y, width, height, bytes, count, stride);
}
int32_t cgp_upload_mip(void *device, void *texture, uint32_t level, const uint8_t *bytes, size_t count) {
    Object *tex = texture;
    if (level >= tex->mip_count) {
        fail("mip level is outside this texture");
        return 0;
    }
    uint32_t width = mip_axis(tex->width, level), height = mip_axis(tex->height, level);
    if (count % 4 || (uint64_t)(count / 4) != (uint64_t)width * height) {
        fail("upload requires exactly four bytes per mip-level pixel");
        return 0;
    }
    return upload_level_region(device, texture, level, 0, 0, width, height, bytes, count, 0);
}
int32_t cgp_upload(void *device, void *texture, const uint8_t *bytes, size_t count) {
    return cgp_upload_mip(device, texture, 0, bytes, count);
}

int32_t cgp_upload_bc1_mip(void *device, void *texture, uint32_t level, const uint8_t *bytes, size_t count) {
    Object *owner = device, *tex = texture;
    if (!owner || owner->kind != DEVICE || !owner->ctx || !tex || tex->kind != TEXTURE) {
        fail("expected a GPU device and a BC1 texture");
        return 0;
    }
    Context *ctx = owner->ctx;
    if (!same_device(ctx, tex)) return 0;
    if (tex->format != WGPUTextureFormat_BC1RGBAUnorm || !(tex->usage & WGPUTextureUsage_CopyDst) ||
        !tex->width || !tex->height || tex->sample_count != 1) {
        fail("expected a single-sample BC1 copy destination");
        return 0;
    }
    if (level >= tex->mip_count || level >= 32) {
        fail("BC1 mip level is outside this texture");
        return 0;
    }

    const uint32_t columns = (mip_axis(tex->width, level) - 1u) / 4u + 1u;
    const uint32_t rows = (mip_axis(tex->height, level) - 1u) / 4u + 1u;
    if (columns > UINT32_MAX / 8u || rows > UINT32_MAX / 4u) {
        fail("BC1 block dimensions cannot be represented");
        return 0;
    }
    const uint32_t stride = columns * 8u;
    const uint64_t required = (uint64_t)stride * rows;
    if (!bytes || required != (uint64_t)count) {
        fail("BC1 upload requires exactly one tightly packed array of blocks for the level");
        return 0;
    }
    WGPUTexelCopyTextureInfo dst = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    dst.texture = tex->raw;
    dst.mipLevel = level;
    dst.aspect = WGPUTextureAspect_All;
    WGPUTexelCopyBufferLayout layout = WGPU_TEXEL_COPY_BUFFER_LAYOUT_INIT;
    layout.bytesPerRow = stride;
    layout.rowsPerImage = rows;
    // QueueWriteTexture takes physical, block-rounded texel extents, but
    // layout rows are block rows. No 256-byte copy-buffer padding is needed.
    WGPUExtent3D size = {columns * 4u, rows * 4u, 1};
    p.QueueWriteTexture(ctx->queue, &dst, bytes, count, &layout, &size);
    return healthy(ctx);
}

static int finish_submit(Context *ctx, WGPUCommandEncoder encoder) {
    WGPUCommandBuffer cmd = p.CommandEncoderFinish(encoder, NULL);
    p.CommandEncoderRelease(encoder);
    if (!healthy(ctx) || !cmd) { if (cmd) p.CommandBufferRelease(cmd); return 0; }
    p.QueueSubmit(ctx->queue, 1, &cmd);
    p.CommandBufferRelease(cmd);
    return healthy(ctx);
}

// Row alignment is a GPU copy constraint, not part of the caller's image.
static uint32_t pitch(uint32_t width) { return (width * 4 + 255) & ~255u; }
void *cgp_download(void *device, void *texture) {
    Context *ctx = ((Object *)device)->ctx;
    Object *tex = texture;
    if (!same_device(ctx, tex)) return NULL;
    if (!color_format(tex->format) || !(tex->usage & WGPUTextureUsage_CopySrc))
        return fail("readback requires a color texture with copy-source usage");
    uint32_t row = pitch(tex->width);
    Object *out = buffer_object(ctx, (uint64_t)row * tex->height, WGPUBufferUsage_CopyDst | WGPUBufferUsage_MapRead);
    if (!out) return NULL;
    out->width = tex->width;
    out->height = tex->height;
    out->flags = tex->flags;
    out->format = tex->format;
    WGPUTexelCopyTextureInfo src = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    src.texture = tex->raw;
    WGPUTexelCopyBufferInfo dst = WGPU_TEXEL_COPY_BUFFER_INFO_INIT;
    dst.buffer = out->raw;
    dst.layout.bytesPerRow = row;
    dst.layout.rowsPerImage = tex->height;
    WGPUExtent3D size = extent(tex);
    WGPUCommandEncoder encoder = p.DeviceCreateCommandEncoder(ctx->device, NULL);
    p.CommandEncoderCopyTextureToBuffer(encoder, &src, &dst, &size);
    if (!finish_submit(ctx, encoder)) { cgp_release(out); return NULL; }
    return out;
}

static uint8_t unpremultiply(uint8_t value, uint8_t alpha) {
    if (!alpha) return 0;
    unsigned n = (value * 255u + alpha / 2u) / alpha;
    return (uint8_t)(n > 255 ? 255 : n);
}
int32_t cgp_unpack(void *staging, uint8_t *bytes, size_t count) {
    Object *obj = staging;
    if (count != (size_t)obj->width * obj->height * 4) { fail("incorrect readback size"); return 0; }
    const uint8_t *data = cgp_mapped(staging);
    if (!data) { fail("readback mapping unavailable"); return 0; }
    int straight = obj->flags == ALPHA_STRAIGHT;
    uint32_t r = bgra_format(obj->format) ? 2 : 0;
    uint32_t row = pitch(obj->width);
    for (uint32_t y = 0; y < obj->height; ++y) {
        const uint8_t *src = data + (size_t)y * row;
        uint8_t *dst = bytes + (size_t)y * obj->width * 4;
        if (straight && !r) { memcpy(dst, src, (size_t)obj->width * 4); continue; }
        if (straight) {
            for (uint32_t x = 0; x < obj->width; ++x, src += 4, dst += 4) {
                dst[0] = src[2]; dst[1] = src[1]; dst[2] = src[0]; dst[3] = src[3];
            }
        } else {
            for (uint32_t x = 0; x < obj->width; ++x, src += 4, dst += 4) {
                uint8_t a = src[3];
                dst[0] = unpremultiply(src[r], a);
                dst[1] = unpremultiply(src[1], a);
                dst[2] = unpremultiply(src[2 - r], a);
                dst[3] = a;
            }
        }
    }
    return cgp_unmap(staging);
}

// Solid fills, rounded rects, glyphs and images share a single instanced
// draw. Reuse the pipeline, sampler, bind group and geometrically grown VBO.
static WGPUBlendState source_over(void) {
    WGPUBlendState blend = WGPU_BLEND_STATE_INIT;
    blend.color.operation = blend.alpha.operation = WGPUBlendOperation_Add;
    blend.color.srcFactor = blend.alpha.srcFactor = WGPUBlendFactor_One;
    blend.color.dstFactor = blend.alpha.dstFactor = WGPUBlendFactor_OneMinusSrcAlpha;
    return blend;
}

static WGPURenderPipeline ui_pipeline_with_blend(Context *ctx, WGPUTextureFormat format, const char *code,
                                                 const char *fragment, const WGPUVertexBufferLayout *vertices,
                                                 const WGPUBlendState *blend) {
    WGPUShaderModule module = shader(ctx, code, WGPU_STRLEN);
    if (!module) return NULL;
    WGPUColorTargetState color = WGPU_COLOR_TARGET_STATE_INIT;
    color.format = format;
    color.blend = blend;
    WGPUFragmentState fs = WGPU_FRAGMENT_STATE_INIT;
    fs.module = module;
    fs.entryPoint = str_view(fragment, WGPU_STRLEN);
    fs.targetCount = 1;
    fs.targets = &color;
    WGPURenderPipelineDescriptor desc = WGPU_RENDER_PIPELINE_DESCRIPTOR_INIT;
    desc.vertex.module = module;
    desc.vertex.entryPoint = str_view("vs", WGPU_STRLEN);
    desc.vertex.bufferCount = vertices ? 1 : 0;
    desc.vertex.buffers = vertices;
    desc.fragment = &fs;
    WGPURenderPipeline pipe = p.DeviceCreateRenderPipeline(ctx->device, &desc);
    p.ShaderModuleRelease(module);
    if (!healthy(ctx)) { if (pipe) p.RenderPipelineRelease(pipe); return NULL; }
    return pipe;
}

static WGPURenderPipeline ui_pipeline(Context *ctx, WGPUTextureFormat format, const char *code,
                                      const char *fragment, const WGPUVertexBufferLayout *vertices) {
    WGPUBlendState blend = source_over();
    return ui_pipeline_with_blend(ctx, format, code, fragment, vertices, vertices ? &blend : NULL);
}

typedef struct { float width, height; uint32_t background, pad; } PaintUniform;
_Static_assert(sizeof(PaintUniform) == 16, "paint uniform layout");

static int prepare_viewport(Context *ctx) {
    if (ctx->viewport) return 1;
    WGPUBuffer viewport = buffer_new(ctx, sizeof(PaintUniform), WGPUBufferUsage_CopyDst | WGPUBufferUsage_Uniform);
    if (!healthy(ctx) || !viewport) { if (viewport) p.BufferRelease(viewport); return 0; }
    ctx->viewport = viewport;
    return 1;
}

static int prepare_replacement(Context *ctx) {
    if (ctx->replacement) return 1;
    if (!ctx->replace) ctx->replace = ui_pipeline(ctx, formats[0], replace_shader, "fs", NULL);
    if (!ctx->replace) return 0;
    WGPUBindGroupEntry entry = WGPU_BIND_GROUP_ENTRY_INIT;
    entry.binding = 0;
    entry.buffer = ctx->viewport;
    entry.size = sizeof(PaintUniform);
    WGPUBindGroupDescriptor desc = WGPU_BIND_GROUP_DESCRIPTOR_INIT;
    desc.layout = p.RenderPipelineGetBindGroupLayout(ctx->replace, 0);
    desc.entryCount = 1;
    desc.entries = &entry;
    WGPUBindGroup fresh = p.DeviceCreateBindGroup(ctx->device, &desc);
    p.BindGroupLayoutRelease(desc.layout);
    if (!healthy(ctx) || !fresh) { if (fresh) p.BindGroupRelease(fresh); return 0; }
    ctx->replacement = fresh;
    return 1;
}

#define QUAD_BYTES 64u
static int prepare_quads(Context *ctx, uint64_t bytes, unsigned alpha_mask, uint32_t filter, uint32_t blend) {
    if (bytes > ctx->limits.maxBufferSize) { fail("quad batch exceeds device buffer limit"); return 0; }
    for (unsigned a = 0; a < ALPHA_COUNT; ++a) {
        if (!(alpha_mask & (1u << a)) || ctx->quads[blend][a]) continue;
        WGPUVertexAttribute attrs[6];
        for (uint32_t i = 0; i < COUNT(attrs); ++i) {
            attrs[i] = WGPU_VERTEX_ATTRIBUTE_INIT;
            attrs[i].shaderLocation = i;
            attrs[i].offset = i < 3 ? i * 16 : 48 + (i - 3) * 4;
            attrs[i].format = i < 3 ? WGPUVertexFormat_Float32x4 : i == 3 ? WGPUVertexFormat_Float32 : WGPUVertexFormat_Uint32;
        }
        WGPUVertexBufferLayout layout = WGPU_VERTEX_BUFFER_LAYOUT_INIT;
        layout.stepMode = WGPUVertexStepMode_Instance;
        layout.arrayStride = QUAD_BYTES;
        layout.attributeCount = COUNT(attrs);
        layout.attributes = attrs;
        WGPUBlendState color = source_over();
        // Both shaders emit premultiplied RGBA. Add alpha as well as color
        // so the sum remains premultiplied even on a translucent target.
        if (blend == QUAD_ADDITIVE) color.color.dstFactor = color.alpha.dstFactor = WGPUBlendFactor_One;
        ctx->quads[blend][a] = ui_pipeline_with_blend(ctx, formats[0], quad_shader,
                                                     a == ALPHA_STRAIGHT ? "fs" : "fs_premul", &layout, &color);
        if (!ctx->quads[blend][a]) return 0;
    }
    if (!ctx->quad_samplers[filter]) {
        WGPUSampler sampler = sampler_new(ctx, (int)filter);
        if (!healthy(ctx) || !sampler) { if (sampler) p.SamplerRelease(sampler); return 0; }
        ctx->quad_samplers[filter] = sampler;
    }
    if (bytes > ctx->capacity) {
        uint64_t n = ctx->capacity ? ctx->capacity : 4096;
        while (n < bytes) n *= 2;
        if (n > ctx->limits.maxBufferSize) n = bytes;
        WGPUBuffer fresh = buffer_new(ctx, n, WGPUBufferUsage_CopyDst | WGPUBufferUsage_Vertex);
        if (!healthy(ctx) || !fresh) { if (fresh) p.BufferRelease(fresh); return 0; }
        if (ctx->instances) p.BufferRelease(ctx->instances);
        ctx->instances = fresh;
        ctx->capacity = n;
    }
    return 1;
}

// A bind group owns its provider resources. Keep it with the texture, not
// in a global cache that would prevent unused atlases from being released.
static int prepare_paint(Context *ctx, Object *atlas, uint32_t filter, uint32_t blend) {
    if (atlas->paint[blend][filter]) return 1;
    WGPUBindGroupEntry entries[3];
    for (unsigned i = 0; i < COUNT(entries); ++i) {
        entries[i] = WGPU_BIND_GROUP_ENTRY_INIT;
        entries[i].binding = i;
    }
    entries[0].buffer = ctx->viewport;
    entries[0].size = sizeof(PaintUniform);
    entries[1].textureView = atlas->view;
    entries[2].sampler = ctx->quad_samplers[filter];
    WGPUBindGroupDescriptor desc = WGPU_BIND_GROUP_DESCRIPTOR_INIT;
    // An inferred bind group layout belongs to its pipeline, not just its shader.
    desc.layout = p.RenderPipelineGetBindGroupLayout(ctx->quads[blend][atlas->flags], 0);
    desc.entryCount = COUNT(entries);
    desc.entries = entries;
    WGPUBindGroup fresh = p.DeviceCreateBindGroup(ctx->device, &desc);
    p.BindGroupLayoutRelease(desc.layout);
    if (!healthy(ctx) || !fresh) { if (fresh) p.BindGroupRelease(fresh); return 0; }
    atlas->paint[blend][filter] = fresh;
    return 1;
}
static WGPUColor clear_color(uint32_t rgba, uint32_t alpha) {
    double a = (rgba & 255) / 255.0;
    double factor = alpha == ALPHA_STRAIGHT ? 1.0 : a;
    WGPUColor color = { (rgba >> 24) * factor / 255, ((rgba >> 16) & 255) * factor / 255,
                        ((rgba >> 8) & 255) * factor / 255, a };
    return color;
}

static WGPURenderPassEncoder begin_color(WGPUCommandEncoder encoder, WGPUTextureView view,
                                         WGPUTextureView resolve, uint32_t rgba, uint32_t alpha, int clear,
                                         const WGPURenderPassDepthStencilAttachment *depth,
                                         const WGPUPassTimestampWrites *timestamps) {
    WGPURenderPassColorAttachment attachment = WGPU_RENDER_PASS_COLOR_ATTACHMENT_INIT;
    attachment.view = view;
    attachment.resolveTarget = resolve;
    attachment.loadOp = clear ? WGPULoadOp_Clear : WGPULoadOp_Load;
    // The resolved destination is preserved; only the multisample source is discarded.
    attachment.storeOp = resolve ? WGPUStoreOp_Discard : WGPUStoreOp_Store;
    attachment.clearValue = clear_color(rgba, alpha);
    WGPURenderPassDescriptor desc = WGPU_RENDER_PASS_DESCRIPTOR_INIT;
    desc.colorAttachmentCount = 1;
    desc.colorAttachments = &attachment;
    desc.depthStencilAttachment = depth;
    desc.timestampWrites = timestamps;
    return p.CommandEncoderBeginRenderPass(encoder, &desc);
}

// A run begins at a quad index and uses a slot in the borrowed atlas table.
// Copy the repr(C) host record so we never type-pun a Carrot allocation.
typedef struct { size_t start, slot; } AtlasRun;
static AtlasRun run_at(const void *runs, size_t i) {
    AtlasRun run;
    memcpy(&run, (const uint8_t *)runs + i * sizeof run, sizeof run);
    return run;
}

typedef struct { uint32_t x, y, width, height; } Damage;
_Static_assert(sizeof(Damage) == 16, "damage rectangle layout");
enum { MAX_DAMAGE = 8 };

int32_t cgp_paint_regions_blended(void *device, void *target, void *const *atlases, size_t atlas_count,
                                  const void *runs, size_t run_count, const void *instances, size_t count,
                                  uint32_t background, int32_t clear, const void *regions, size_t region_count,
                                  uint32_t filter, uint32_t blend) {
    Context *ctx = ((Object *)device)->ctx;
    Object *dst = target;
    if (!same_device(ctx, dst)) return 0;
    if (filter >= QUAD_FILTER_COUNT) { fail("unknown quad texture filter"); return 0; }
    if (blend >= QUAD_BLEND_COUNT) { fail("unknown quad blend mode"); return 0; }
    Damage areas[MAX_DAMAGE];
    if (region_count > MAX_DAMAGE || (region_count && (clear || !regions))) {
        fail("invalid damage rectangle list");
        return 0;
    }
    if (region_count) memcpy(areas, regions, region_count * sizeof(Damage));
    for (size_t i = 0; i < region_count; ++i) {
        Damage a = areas[i];
        if (!a.width || !a.height || a.x > dst->width || a.y > dst->height ||
            a.width > dst->width - a.x || a.height > dst->height - a.y) {
            fail("expected nonempty damage rectangle within the render target");
            return 0;
        }
        // Both rectangles are now known to fit the target, so the sums fit.
        for (size_t j = 0; j < i; ++j) {
            Damage b = areas[j];
            if (a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height) {
                fail("damage rectangles must not overlap");
                return 0;
            }
        }
    }
    AtlasRun single = {0, 0};
    if (!run_count) { runs = &single; run_count = 1; }
    if (dst->sample_count != 1 || dst->format != WGPUTextureFormat_RGBA8Unorm || dst->flags != ALPHA_PREMULTIPLIED ||
        !(dst->usage & WGPUTextureUsage_RenderAttachment) || count > UINT32_MAX ||
        count > SIZE_MAX / QUAD_BYTES || run_count > SIZE_MAX / sizeof(AtlasRun)) {
        fail("expected premultiplied RGBA8 render attachment and valid quad batch");
        return 0;
    }
    // Validate *all* runs before any queue writes, including the last one.
    size_t previous = 0;
    unsigned alpha_mask = 0;
    for (size_t i = 0; i < run_count; ++i) {
        AtlasRun run = run_at(runs, i);
        if (run.slot >= atlas_count || (i == 0 ? run.start != 0 : run.start <= previous || run.start >= count)) {
            fail("invalid atlas slot or quad range");
            return 0;
        }
        Object *src = atlases[run.slot];
        if (!same_device(ctx, src)) return 0;
        if (src == dst || !color_format(src->format) || !(src->usage & WGPUTextureUsage_TextureBinding)) {
            fail("expected a sampleable color atlas distinct from the current render attachment");
            return 0;
        }
        alpha_mask |= 1u << src->flags;
        previous = run.start;
    }
    size_t bytes = count * QUAD_BYTES;
    if ((count || region_count) && !prepare_viewport(ctx)) return 0;
    if (region_count && !prepare_replacement(ctx)) return 0;
    if (count) {
        if (!prepare_quads(ctx, bytes, alpha_mask, filter, blend)) return 0;
        for (size_t i = 0; i < run_count; ++i)
            if (!prepare_paint(ctx, atlases[run_at(runs, i).slot], filter, blend)) return 0;
        p.QueueWriteBuffer(ctx->queue, ctx->instances, 0, instances, bytes);
    }
    if (count || region_count) {
        PaintUniform data = { (float)dst->width, (float)dst->height, background, 0 };
        p.QueueWriteBuffer(ctx->queue, ctx->viewport, 0, &data, sizeof data);
    } else if (!clear) return 1;
    WGPUCommandEncoder encoder = p.DeviceCreateCommandEncoder(ctx->device, NULL);
    WGPURenderPassEncoder pass = begin_color(encoder, dst->view, NULL, background, dst->flags, clear, NULL, NULL);
    if (region_count) {
        p.RenderPassEncoderSetPipeline(pass, ctx->replace);
        p.RenderPassEncoderSetBindGroup(pass, 0, ctx->replacement, 0, NULL);
        for (size_t i = 0; i < region_count; ++i) {
            Damage a = areas[i];
            p.RenderPassEncoderSetScissorRect(pass, a.x, a.y, a.width, a.height);
            p.RenderPassEncoderDraw(pass, 3, 1, 0, 0);
        }
        // For one rectangle, the hardware scissor clips every quad. For
        // multiple rectangles, each quad already carries a checked clip.
        if (region_count > 1 && count)
            p.RenderPassEncoderSetScissorRect(pass, 0, 0, dst->width, dst->height);
    }
    if (count) {
        uint32_t alpha = ALPHA_COUNT;
        p.RenderPassEncoderSetVertexBuffer(pass, 0, ctx->instances, 0, bytes);
        for (size_t i = 0; i < run_count; ++i) {
            AtlasRun run = run_at(runs, i);
            Object *atlas = atlases[run.slot];
            if (alpha != atlas->flags) {
                alpha = atlas->flags;
                p.RenderPassEncoderSetPipeline(pass, ctx->quads[blend][alpha]);
            }
            size_t end = i + 1 == run_count ? count : run_at(runs, i + 1).start;
            p.RenderPassEncoderSetBindGroup(pass, 0, atlas->paint[blend][filter], 0, NULL);
            p.RenderPassEncoderDraw(pass, 6, (uint32_t)(end - run.start), 0, (uint32_t)run.start);
        }
    }
    p.RenderPassEncoderEnd(pass);
    p.RenderPassEncoderRelease(pass);
    return finish_submit(ctx, encoder);
}

int32_t cgp_paint_regions_filtered(void *device, void *target, void *const *atlases, size_t atlas_count,
                                   const void *runs, size_t run_count, const void *instances, size_t count,
                                   uint32_t background, int32_t clear, const void *regions, size_t region_count,
                                   uint32_t filter) {
    return cgp_paint_regions_blended(device, target, atlases, atlas_count, runs, run_count,
                                     instances, count, background, clear, regions, region_count, filter,
                                     QUAD_SOURCE_OVER);
}

int32_t cgp_paint_regions(void *device, void *target, void *const *atlases, size_t atlas_count,
                          const void *runs, size_t run_count, const void *instances, size_t count,
                          uint32_t background, int32_t clear, const void *regions, size_t region_count) {
    return cgp_paint_regions_filtered(device, target, atlases, atlas_count, runs, run_count,
                                      instances, count, background, clear, regions, region_count, 0);
}

int32_t cgp_draw_filtered(void *device, void *target, void *atlas, const void *instances, size_t count,
                          uint32_t background, int32_t clear, uint32_t filter) {
    return cgp_paint_regions_filtered(device, target, &atlas, 1, NULL, 0, instances, count,
                                      background, clear, NULL, 0, filter);
}

int32_t cgp_draw(void *device, void *target, void *atlas, const void *instances, size_t count,
                 uint32_t background, int32_t clear) {
    return cgp_draw_filtered(device, target, atlas, instances, count, background, clear, 0);
}

// Only unsafe constructors pass platform handles. Refuse obviously
// synthetic, headless and wrong-platform handles before calling the driver.
static WGPUSurface native_surface(Context *ctx, int platform, uint64_t display, uint64_t window) {
    WGPUSurfaceDescriptor desc = WGPU_SURFACE_DESCRIPTOR_INIT;
    if (!window) return fail("missing native window");
#if defined(_WIN32)
    if (platform != 1) return fail("expected a Win32 HWND");
    WGPUSurfaceSourceWindowsHWND win = WGPU_SURFACE_SOURCE_WINDOWS_HWND_INIT;
    win.hinstance = (void *)(uintptr_t)display;
    win.hwnd = (void *)(uintptr_t)window;
    desc.nextInChain = &win.chain;
#elif defined(__APPLE__)
    (void)display;
    if (platform != 2) return fail("expected a CAMetalLayer");
    WGPUSurfaceSourceMetalLayer metal = WGPU_SURFACE_SOURCE_METAL_LAYER_INIT;
    metal.layer = (void *)(uintptr_t)window;
    desc.nextInChain = &metal.chain;
#else
    if (!display) return fail("missing native display connection");
    WGPUSurfaceSourceXlibWindow xlib = WGPU_SURFACE_SOURCE_XLIB_WINDOW_INIT;
    WGPUSurfaceSourceXCBWindow xcb = WGPU_SURFACE_SOURCE_XCB_WINDOW_INIT;
    WGPUSurfaceSourceWaylandSurface wayland = WGPU_SURFACE_SOURCE_WAYLAND_SURFACE_INIT;
    switch (platform) {
    case 3:
        xlib.display = (void *)(uintptr_t)display;
        xlib.window = window;
        desc.nextInChain = &xlib.chain;
        break;
    case 4:
        xcb.connection = (void *)(uintptr_t)display;
        xcb.window = (uint32_t)window;
        desc.nextInChain = &xcb.chain;
        break;
    case 5:
        wayland.display = (void *)(uintptr_t)display;
        wayland.surface = (void *)(uintptr_t)window;
        desc.nextInChain = &wayland.chain;
        break;
    default: return fail("expected an Xlib, XCB or Wayland window");
    }
#endif
    return p.InstanceCreateSurface(ctx->instance, &desc);
}

// IDs are private wire values. Zero means the historical default policy,
// not WebGPU's provider-dependent Auto choice.
static const WGPUTextureFormat surface_formats[] = {
    WGPUTextureFormat_Undefined, WGPUTextureFormat_BGRA8Unorm, WGPUTextureFormat_RGBA8Unorm,
    WGPUTextureFormat_BGRA8UnormSrgb, WGPUTextureFormat_RGBA8UnormSrgb
};
static uint32_t surface_format_id(WGPUTextureFormat format) {
    for (uint32_t i = 1; i < COUNT(surface_formats); ++i) if (surface_formats[i] == format) return i;
    return 0;
}
static int surface_options_valid(SurfaceOptions options) {
    return options.format < COUNT(surface_formats) && options.present <= WGPUPresentMode_Mailbox &&
           options.alpha <= WGPUCompositeAlphaMode_Inherit && options.latency <= 16;
}
static int get_surface_caps(Object *surface, WGPUSurfaceCapabilities *caps) {
    Context *ctx = surface->ctx;
    if (!alive(ctx)) return 0;
    if (p.SurfaceGetCapabilities(surface->raw, ctx->adapter, caps) != WGPUStatus_Success) {
        fail("adapter cannot present to this window"); return 0;
    }
    return 1;
}

// Copies supported choices. No adapter/provider memory escapes this call.
int32_t cgp_surface_caps(void *handle, uint32_t *out, size_t count) {
    Object *surface = handle;
    if (!out || count != 4) { fail("expected four capability fields"); return 0; }
    WGPUSurfaceCapabilities caps = WGPU_SURFACE_CAPABILITIES_INIT;
    if (!get_surface_caps(surface, &caps)) return 0;
    uint32_t values[4] = {0, 0, 0, (caps.usages & WGPUTextureUsage_RenderAttachment) != 0};
    for (size_t i = 0; i < caps.formatCount; ++i) {
        uint32_t id = surface_format_id(caps.formats[i]);
        if (id) values[0] |= 1u << id;
    }
    for (size_t i = 0; i < caps.presentModeCount; ++i) {
        uint32_t mode = (uint32_t)caps.presentModes[i];
        if (mode && mode <= WGPUPresentMode_Mailbox) values[1] |= 1u << mode;
    }
    for (size_t i = 0; i < caps.alphaModeCount; ++i) {
        uint32_t mode = (uint32_t)caps.alphaModes[i];
        if (mode && mode <= WGPUCompositeAlphaMode_Inherit) values[2] |= 1u << mode;
    }
    p.SurfaceCapabilitiesFreeMembers(caps);
    memcpy(out, values, sizeof values);
    return 1;
}

static int choose_surface(const WGPUSurfaceCapabilities *caps, SurfaceOptions options, WGPUSurfaceConfiguration *cfg) {
    if (!surface_options_valid(options)) { fail("unknown surface option or frame latency outside 0..16"); return 0; }
    if (!(caps->usages & WGPUTextureUsage_RenderAttachment) || !caps->presentModeCount || !caps->alphaModeCount) {
        fail("surface lacks render-attachment support or presentation modes"); return 0;
    }
    uint32_t first = options.format ? options.format : 1;
    uint32_t end = options.format ? options.format + 1 : (uint32_t)COUNT(surface_formats);
    for (uint32_t i = first; i < end && cfg->format == WGPUTextureFormat_Undefined; ++i)
        for (size_t j = 0; j < caps->formatCount; ++j)
            if (caps->formats[j] == surface_formats[i]) cfg->format = surface_formats[i];
    if (cfg->format == WGPUTextureFormat_Undefined) {
        fail("requested RGBA8/BGRA8 surface format is unsupported"); return 0;
    }
    cfg->presentMode = caps->presentModes[0];
    int present_ok = !options.present;
    uint32_t desired_present = options.present ? options.present : WGPUPresentMode_Fifo;
    for (size_t i = 0; i < caps->presentModeCount; ++i) {
        if ((uint32_t)caps->presentModes[i] == desired_present) {
            cfg->presentMode = caps->presentModes[i];
            present_ok = 1;
            break;
        }
    }
    if (!present_ok) { fail("requested surface present mode is unsupported"); return 0; }
    cfg->alphaMode = caps->alphaModes[0];
    int alpha_ok = !options.alpha;
    uint32_t desired_alpha = options.alpha ? options.alpha : WGPUCompositeAlphaMode_Opaque;
    for (size_t i = 0; i < caps->alphaModeCount; ++i) {
        if ((uint32_t)caps->alphaModes[i] == desired_alpha) {
            cfg->alphaMode = caps->alphaModes[i];
            alpha_ok = 1;
            break;
        }
    }
    if (!alpha_ok) { fail("requested surface alpha mode is unsupported"); return 0; }
    return 1;
}

static const char *surface_blit_entry(WGPUTextureFormat format, WGPUCompositeAlphaMode alpha) {
    int srgb = format == WGPUTextureFormat_BGRA8UnormSrgb || format == WGPUTextureFormat_RGBA8UnormSrgb;
    if (alpha == WGPUCompositeAlphaMode_Unpremultiplied) return srgb ? "fs_straight_srgb" : "fs_straight";
    return srgb ? "fs_srgb" : "fs";
}

static int configure(Object *surface, uint32_t width, uint32_t height) {
    Context *ctx = surface->ctx;
    if (!alive(ctx)) return 0;
    if (!width || !height) {
        if (surface->width && surface->height) {
            p.SurfaceUnconfigure(surface->raw);
            if (!healthy(ctx)) return 0;
        }
        surface->width = width;
        surface->height = height;
        return 1;
    }
    if (width > ctx->limits.maxTextureDimension2D || height > ctx->limits.maxTextureDimension2D) {
        fail("surface dimensions exceed device limits");
        return 0;
    }
    WGPUSurfaceCapabilities caps = WGPU_SURFACE_CAPABILITIES_INIT;
    if (!get_surface_caps(surface, &caps)) return 0;
    SurfaceState *state = surface->surface_state;
    WGPUSurfaceConfiguration cfg = WGPU_SURFACE_CONFIGURATION_INIT;
    cfg.width = width;
    cfg.height = height;
    cfg.device = ctx->device;
    int supported = choose_surface(&caps, state->requested, &cfg);
    p.SurfaceCapabilitiesFreeMembers(caps);
    if (!supported) return 0;
    WGPUSurfaceConfigurationExtras extras = {0};
    if (state->requested.latency) {
        extras.chain.sType = (WGPUSType)WGPUSType_SurfaceConfigurationExtras;
        extras.desiredMaximumFrameLatency = state->requested.latency;
        cfg.nextInChain = &extras.chain;
    }
    WGPURenderPipeline fresh = NULL;
    int straight = cfg.alphaMode == WGPUCompositeAlphaMode_Unpremultiplied;
    int was_straight = state->applied_alpha == WGPUCompositeAlphaMode_Unpremultiplied;
    if (!surface->blit || surface->format != cfg.format || straight != was_straight) {
        fresh = ui_pipeline(ctx, cfg.format, blit_shader, surface_blit_entry(cfg.format, cfg.alphaMode), NULL);
        if (!fresh) return 0;
    }
    p.SurfaceConfigure(surface->raw, &cfg);
    if (!healthy(ctx)) {
        if (fresh) p.RenderPipelineRelease(fresh);
        return 0;
    }
    if (fresh) {
        if (surface->source) { p.BindGroupRelease(surface->source); surface->source = NULL; }
        if (surface->blit) p.RenderPipelineRelease(surface->blit);
        surface->blit = fresh;
    }
    surface->format = cfg.format;
    surface->width = width;
    surface->height = height;
    state->applied_present = cfg.presentMode;
    state->applied_alpha = cfg.alphaMode;
    return 1;
}

static void *create_surface(void *device, int32_t platform, uint64_t display, uint64_t window,
                            uint32_t width, uint32_t height, SurfaceOptions options) {
    Context *ctx = ((Object *)device)->ctx;
    if (!alive(ctx)) return NULL;
    if (!surface_options_valid(options)) return fail("unknown surface option or frame latency outside 0..16");
    WGPUSurface raw = native_surface(ctx, platform, display, window);
    if (!raw) return NULL;
    Object *surface = wrap(ctx, SURFACE, raw);
    if (!surface) return NULL;
    surface->surface_state = calloc(1, sizeof(*surface->surface_state));
    if (!surface->surface_state) {
        cgp_release(surface);
        return fail("out of memory allocating surface configuration");
    }
    surface->surface_state->requested = options;
    if (!configure(surface, width, height)) { cgp_release(surface); return NULL; }
    return surface;
}
void *cgp_surface(void *device, int32_t platform, uint64_t display, uint64_t window, uint32_t width, uint32_t height) {
    SurfaceOptions options = {0};
    return create_surface(device, platform, display, window, width, height, options);
}
void *cgp_surface_with(void *device, int32_t platform, uint64_t display, uint64_t window,
                       uint32_t width, uint32_t height, const uint32_t *requested, size_t count) {
    if (!requested || count != 4) return fail("expected four surface policy fields");
    SurfaceOptions options = {requested[0], requested[1], requested[2], requested[3]};
    return create_surface(device, platform, display, window, width, height, options);
}
int32_t cgp_surface_settings(void *handle, uint32_t *out, size_t count) {
    Object *surface = handle;
    if (!out || count != 6) { fail("expected six configuration fields"); return 0; }
    if (!surface->width || !surface->height) return 2;
    SurfaceState *state = surface->surface_state;
    const uint32_t values[6] = {surface->width, surface->height, surface_format_id(surface->format),
                                state->applied_present, state->applied_alpha, state->requested.latency};
    memcpy(out, values, sizeof values);
    return 1;
}
int32_t cgp_resize(void *surface, void *device, uint32_t width, uint32_t height) {
    return same_device(((Object *)device)->ctx, surface) && configure(surface, width, height);
}

static int bind_source(Object *surface, Object *texture) {
    if (surface->source && surface->source_id == texture->id) return 1;
    WGPUBindGroupEntry entry = WGPU_BIND_GROUP_ENTRY_INIT;
    entry.binding = 0;
    entry.textureView = texture->view;
    WGPUBindGroupDescriptor desc = WGPU_BIND_GROUP_DESCRIPTOR_INIT;
    desc.layout = p.RenderPipelineGetBindGroupLayout(surface->blit, 0);
    desc.entryCount = 1;
    desc.entries = &entry;
    WGPUBindGroup fresh = p.DeviceCreateBindGroup(surface->ctx->device, &desc);
    p.BindGroupLayoutRelease(desc.layout);
    if (!healthy(surface->ctx) || !fresh) { if (fresh) p.BindGroupRelease(fresh); return 0; }
    if (surface->source) p.BindGroupRelease(surface->source);
    surface->source = fresh;
    surface->source_id = texture->id;
    return 1;
}

static int blit_to_view(Object *dst, WGPUTextureView view) {
    Context *ctx = dst->ctx;
    WGPUCommandEncoder encoder = p.DeviceCreateCommandEncoder(ctx->device, NULL);
    WGPURenderPassEncoder pass = begin_color(encoder, view, NULL, 0, ALPHA_PREMULTIPLIED, 1, NULL, NULL);
    p.RenderPassEncoderSetPipeline(pass, dst->blit);
    p.RenderPassEncoderSetBindGroup(pass, 0, dst->source, 0, NULL);
    p.RenderPassEncoderDraw(pass, 3, 1, 0, 0);
    p.RenderPassEncoderEnd(pass);
    p.RenderPassEncoderRelease(pass);
    return finish_submit(ctx, encoder);
}

// Do not treat temporary failure to acquire a frame as device loss.
// Keep these nonzero results in sync with Surface.try_present.
enum { CGP_FRAME_PRESENTED = 1, CGP_FRAME_SUSPENDED = 2, CGP_FRAME_OCCLUDED = 3, CGP_FRAME_TIMED_OUT = 4 };
int32_t cgp_present(void *surface, void *device, void *target) {
    Object *dst = surface, *src = target;
    Context *ctx = ((Object *)device)->ctx;
    if (!same_device(ctx, dst) || !same_device(ctx, src) || !healthy(ctx)) return 0;
    if (!dst->width || !dst->height) return CGP_FRAME_SUSPENDED;
    const WGPUTextureUsage present_usage = WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_TextureBinding;
    if (dst->width != src->width || dst->height != src->height || !color_format(src->format) ||
        src->flags != ALPHA_PREMULTIPLIED || (src->usage & present_usage) != present_usage) {
        fail("present requires a sampleable premultiplied render target of the same physical size as the surface");
        return 0;
    }
    if (!bind_source(dst, src)) return 0;
    WGPUSurfaceTexture frame = WGPU_SURFACE_TEXTURE_INIT;
    p.SurfaceGetCurrentTexture(dst->raw, &frame);
    if (frame.status == WGPUSurfaceGetCurrentTextureStatus_Outdated ||
        frame.status == WGPUSurfaceGetCurrentTextureStatus_Lost) {
        if (frame.texture) p.TextureRelease(frame.texture);
        if (!healthy(ctx) || !configure(dst, dst->width, dst->height) || !bind_source(dst, src)) return 0;
        frame = WGPU_SURFACE_TEXTURE_INIT;
        p.SurfaceGetCurrentTexture(dst->raw, &frame);
    }
    if ((frame.status != WGPUSurfaceGetCurrentTextureStatus_SuccessOptimal &&
         frame.status != WGPUSurfaceGetCurrentTextureStatus_SuccessSuboptimal) || !frame.texture) {
        if (frame.texture) p.TextureRelease(frame.texture);
        if (!healthy(ctx)) return 0;
        if ((uint32_t)frame.status == WGPUSurfaceGetCurrentTextureStatus_Occluded) return CGP_FRAME_OCCLUDED;
        if (frame.status == WGPUSurfaceGetCurrentTextureStatus_Timeout) return CGP_FRAME_TIMED_OUT;
        fail("surface frame unavailable; resize or recreate the window surface");
        return 0;
    }
    if (!healthy(ctx)) { p.TextureRelease(frame.texture); return 0; }
    WGPUTextureView view = p.TextureCreateView(frame.texture, NULL);
    int ok = healthy(ctx);
    if (ok && !view) { fail("surface texture has no renderable view"); ok = 0; }
    if (ok) ok = blit_to_view(dst, view);
    if (view) p.TextureViewRelease(view);
    if (ok && p.SurfacePresent(dst->raw) != WGPUStatus_Success) {
        fail("presentation failed; resize or recreate the window surface");
        ok = 0;
    }
    p.TextureRelease(frame.texture);
    return ok && healthy(ctx) ? CGP_FRAME_PRESENTED : 0;
}

// Buffer and command primitives. wgpu-native treats queue submission of
// an invalid or mapped command buffer as fatal; validate before the call.
void *cgp_buffer(void *device, uint64_t size, uint32_t usage) {
    if (!usage || (usage & ~(511u | (uint32_t)WGPUBufferUsage_QueryResolve)) || size % 4) return fail("invalid usage or unaligned buffer size");
    if ((usage & WGPUBufferUsage_MapRead) && (usage & ~(WGPUBufferUsage_MapRead | WGPUBufferUsage_CopyDst)))
        return fail("readback buffers only support map-read and copy-destination");
    if ((usage & WGPUBufferUsage_MapWrite) && (usage & ~(WGPUBufferUsage_MapWrite | WGPUBufferUsage_CopySrc)))
        return fail("upload buffers only support map-write and copy-source");
    return buffer_object(((Object *)device)->ctx, size, usage);
}

static int range_ok(Object *obj, uint64_t offset, uint64_t count) {
    return offset <= obj->size && count <= obj->size - offset;
}
int32_t cgp_write(void *queue, void *buffer, uint64_t offset, const void *data, size_t count) {
    Object *obj = buffer;
    Context *ctx = ((Object *)queue)->ctx;
    if (!same_device(ctx, obj)) return 0;
    if (obj->mapping || !(obj->usage & WGPUBufferUsage_CopyDst) || (offset | count) % 4 || !range_ok(obj, offset, count)) {
        fail("expected unmapped copy destination and an aligned, in-bounds range");
        return 0;
    }
    if (count) p.QueueWriteBuffer(ctx->queue, obj->raw, offset, data, count);
    return healthy(ctx);
}
int32_t cgp_write_map(void *buffer, uint64_t offset, const uint8_t *data, size_t count) {
    Object *obj = buffer;
    if (!obj->mapping || !(obj->usage & WGPUBufferUsage_MapWrite) || !range_ok(obj, offset, count)) {
        fail("expected writable mapping and an in-bounds byte range");
        return 0;
    }
    if (count) memcpy(obj->mapping + offset, data, count);
    return 1;
}

void *cgp_encoder(void *device) {
    Context *ctx = ((Object *)device)->ctx;
    if (!alive(ctx)) return NULL;
    return wrap(ctx, ENCODER, p.DeviceCreateCommandEncoder(ctx->device, NULL));
}
static int stage(Object *encoder, Object *buffer) {
    if (!(buffer->usage & (WGPUBufferUsage_MapRead | WGPUBufferUsage_MapWrite))) return 1;
    if (buffer->mapping) { fail("cannot copy a mapped buffer"); return 0; }
    if (encoder->staged == encoder->reserved) {
        size_t n = encoder->reserved ? encoder->reserved * 2 : 4;
        if (n < encoder->reserved || n > SIZE_MAX / sizeof(Object *)) { fail("too many copies"); return 0; }
        Object **list = realloc(encoder->staging, n * sizeof *list);
        if (!list) { fail("out of memory tracking staging buffers"); return 0; }
        encoder->reserved = n;
        encoder->staging = list;
    }
    ++buffer->pending;
    encoder->staging[encoder->staged++] = retain(buffer);
    return 1;
}
int32_t cgp_clear_buffer(void *encoder, void *buffer, uint64_t offset, uint64_t size) {
    Object *cmd = encoder, *dst = buffer;
    if (!same_device(cmd->ctx, dst)) return 0;
    if (!(dst->usage & WGPUBufferUsage_CopyDst) || (offset | size) % 4 ||
        offset >= dst->size || !range_ok(dst, offset, size)) {
        fail("clear requires a nonempty aligned range in a copy destination");
        return 0;
    }
    if (!stage(cmd, dst)) return 0;
    // The pinned provider rejects zero-length clears. Expand the public
    // remainder shorthand only after checking offset < dst->size.
    p.CommandEncoderClearBuffer(cmd->raw, dst->raw, offset, size ? size : dst->size - offset);
    return healthy(cmd->ctx);
}
int32_t cgp_copy_buffer(void *encoder, void *src, uint64_t src_offset, void *dst,
                        uint64_t dst_offset, uint64_t count) {
    Object *cmd = encoder, *a = src, *b = dst;
    if (!same_device(cmd->ctx, a) || !same_device(cmd->ctx, b)) return 0;
    if (a == b || a->mapping || b->mapping || !(a->usage & WGPUBufferUsage_CopySrc) ||
        !(b->usage & WGPUBufferUsage_CopyDst) || (count | src_offset | dst_offset) % 4 ||
        !range_ok(a, src_offset, count) || !range_ok(b, dst_offset, count)) {
        fail("copy requires distinct unmapped buffers with compatible usage and aligned in-bounds ranges");
        return 0;
    }
    if (!count) return 1;
    if (!stage(cmd, a) || !stage(cmd, b)) return 0;
    p.CommandEncoderCopyBufferToBuffer(cmd->raw, a->raw, src_offset, b->raw, dst_offset, count);
    return healthy(cmd->ctx);
}
int32_t cgp_copy_pixels(void *encoder, void *texture, void *buffer, uint64_t offset, int32_t upload) {
    Object *cmd = encoder, *tex = texture, *buf = buffer;
    if (!same_device(cmd->ctx, tex) || !same_device(cmd->ctx, buf)) return 0;
    uint32_t row = pitch(tex->width);
    uint64_t bytes = (uint64_t)(tex->height - 1) * row + (uint64_t)tex->width * 4;
    if (!color_format(tex->format) ||
        !(tex->usage & (upload ? WGPUTextureUsage_CopyDst : WGPUTextureUsage_CopySrc)) ||
        !(buf->usage & (upload ? WGPUBufferUsage_CopySrc : WGPUBufferUsage_CopyDst)) ||
        offset % 4 || !range_ok(buf, offset, bytes)) {
        fail("texture copy requires a color texture, compatible usage, and enough room for aligned rows");
        return 0;
    }
    if (!stage(cmd, buf)) return 0;
    WGPUTexelCopyTextureInfo image = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    image.texture = tex->raw;
    WGPUTexelCopyBufferInfo data = WGPU_TEXEL_COPY_BUFFER_INFO_INIT;
    data.buffer = buf->raw;
    data.layout.offset = offset;
    data.layout.bytesPerRow = row;
    data.layout.rowsPerImage = tex->height;
    WGPUExtent3D size = extent(tex);
    if (upload) p.CommandEncoderCopyBufferToTexture(cmd->raw, &data, &image, &size);
    else p.CommandEncoderCopyTextureToBuffer(cmd->raw, &image, &data, &size);
    return healthy(cmd->ctx);
}
int32_t cgp_copy_texture(void *encoder, void *src, void *dst) {
    Object *cmd = encoder, *a = src, *b = dst;
    if (!same_device(cmd->ctx, a) || !same_device(cmd->ctx, b)) return 0;
    if (a == b || a->format != b->format || a->width != b->width || a->height != b->height ||
        !color_format(a->format) || !(a->usage & WGPUTextureUsage_CopySrc) || !(b->usage & WGPUTextureUsage_CopyDst)) {
        fail("texture copy needs distinct matching-size color textures with the same format and compatible copy usage");
        return 0;
    }
    WGPUTexelCopyTextureInfo from = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    WGPUTexelCopyTextureInfo to = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    from.texture = a->raw;
    to.texture = b->raw;
    WGPUExtent3D size = extent(a);
    p.CommandEncoderCopyTextureToTexture(cmd->raw, &from, &to, &size);
    return healthy(cmd->ctx);
}
void *cgp_finish(void *encoder) {
    Object *cmd = encoder;
    if (!alive(cmd->ctx)) return NULL;
    Object *out = wrap(cmd->ctx, COMMANDS, p.CommandEncoderFinish(cmd->raw, NULL));
    if (out) {
        out->staged = cmd->staged;
        out->staging = cmd->staging;
        cmd->staging = NULL;
        cmd->staged = 0;
    }
    return out;
}
int32_t cgp_submit(void *queue, void *commands) {
    Object *cmd = commands;
    Context *ctx = ((Object *)queue)->ctx;
    if (!same_device(ctx, cmd) || !healthy(ctx)) return 0;
    WGPUCommandBuffer raw = cmd->raw;
    p.QueueSubmit(ctx->queue, 1, &raw);
    return healthy(ctx);
}

int32_t cgp_push_scope(void *device) {
    Context *ctx = ((Object *)device)->ctx;
    if (!healthy(ctx)) return 0;
    Scope *scope = calloc(1, sizeof *scope);
    if (!scope) { fail("out of memory opening error scope"); return 0; }
    scope->previous = ctx->scope;
    ctx->scope = scope;
    p.DevicePushErrorScope(ctx->device, WGPUErrorFilter_Validation);
    return 1;
}
int32_t cgp_pop_scope(void *device) {
    Context *ctx = ((Object *)device)->ctx;
    if (!alive(ctx)) return -1;
    Scope *scope = ctx->scope;
    if (!scope) { fail("no open validation scope"); return -1; }
    drain(ctx, 0);
    ctx->validation[0] = 0;
    int has_error = scope->message[0] != 0;
    if (has_error) fail(scope->message);
    ctx->scope = scope->previous;
    free(scope);
    return has_error;
}
const char *cgp_lost(void *device) {
    Context *ctx = ((Object *)device)->ctx;
    return ctx->lost[0] ? ctx->lost : NULL;
}
float cgp_timestamp_period(void *raw_queue) { return p.QueueGetTimestampPeriod(raw_queue); }

float cgp_queue_timestamp_period(void *queue) {
    Object *obj = queue;
    if (!alive(obj->ctx)) return 0;
    if (!p.DeviceHasFeature(obj->ctx->device, WGPUFeatureName_TimestampQuery)) {
        fail("timestamp_query is not enabled on this device");
        return 0;
    }
    float period = p.QueueGetTimestampPeriod(obj->raw);
    if (!isfinite(period) || period <= 0) {
        fail("provider returned no usable timestamp period");
        return 0;
    }
    return healthy(obj->ctx) ? period : 0;
}

void *cgp_timestamp_queries(void *device, uint32_t count) {
    Context *ctx = ((Object *)device)->ctx;
    if (!alive(ctx)) return NULL;
    if (!p.DeviceHasFeature(ctx->device, WGPUFeatureName_TimestampQuery))
        return fail("timestamp_query is not enabled on this device");
    if (!count || count > 4096) return fail("timestamp query count must be between 1 and 4096");
    WGPUQuerySetDescriptor desc = WGPU_QUERY_SET_DESCRIPTOR_INIT;
    desc.type = WGPUQueryType_Timestamp;
    desc.count = count;
    Object *out = wrap(ctx, QUERY_SET, p.DeviceCreateQuerySet(ctx->device, &desc));
    if (out) out->size = count;
    return out;
}

static int timestamp_pair(Object *encoder, Object *queries, uint32_t first, uint32_t last,
                          WGPUPassTimestampWrites *writes) {
    if (!same_device(encoder->ctx, queries)) return 0;
    if (first == last || first >= queries->size || last >= queries->size) {
        fail("pass timestamp indices must be distinct and inside the query set");
        return 0;
    }
    WGPUPassTimestampWrites init = WGPU_PASS_TIMESTAMP_WRITES_INIT;
    *writes = init;
    writes->querySet = queries->raw;
    writes->beginningOfPassWriteIndex = first;
    writes->endOfPassWriteIndex = last;
    return 1;
}

int32_t cgp_resolve_timestamps(void *encoder, void *query_set, uint32_t first, uint32_t count,
                               void *destination, uint64_t offset) {
    Object *cmd = encoder, *qs = query_set, *dst = destination;
    if (!same_device(cmd->ctx, qs) || !same_device(cmd->ctx, dst)) return 0;
    if (!count || first >= qs->size || count > qs->size - first || (offset & 255) ||
        dst->mapping || !(dst->usage & WGPUBufferUsage_QueryResolve) ||
        !range_ok(dst, offset, (uint64_t)count * 8)) {
        fail("timestamp resolve requires valid queries and an aligned in-range QueryResolve buffer");
        return 0;
    }
    p.CommandEncoderResolveQuerySet(cmd->raw, qs->raw, first, count, dst->raw, offset);
    return healthy(cmd->ctx);
}

void *cgp_shader(void *device, const uint8_t *source, size_t count) {
    Context *ctx = ((Object *)device)->ctx;
    WGPUShaderModule module = shader(ctx, (const char *)source, count);
    return module ? wrap(ctx, SHADER, module) : NULL;
}

static int ordered_binding(const void *a, const void *b) {
    uint32_t x = ((const DynamicBuffer *)a)->binding, y = ((const DynamicBuffer *)b)->binding;
    return (x > y) - (x < y);
}
static int ordered_static_binding(const void *a, const void *b) {
    uint32_t x = *(const uint32_t *)a, y = *(const uint32_t *)b;
    return (x > y) - (x < y);
}
static uint32_t dynamic_storage_limit(const Context *ctx) {
    const uint32_t slots = ctx->limits.maxDynamicStorageBuffersPerPipelineLayout;
    const uint32_t alignment = ctx->limits.minStorageBufferOffsetAlignment;
    const uint64_t maximum = ctx->limits.maxStorageBufferBindingSize;
    if (slots == WGPU_LIMIT_U32_UNDEFINED || !alignment || alignment == WGPU_LIMIT_U32_UNDEFINED ||
        !maximum || maximum == WGPU_LIMIT_U64_UNDEFINED) return 0;
    return slots;
}
void *cgp_layout(void *device, const void *bindings, size_t count) {
    Context *ctx = ((Object *)device)->ctx;
    if (!alive(ctx)) return NULL;
    if (count > ctx->limits.maxBindingsPerBindGroup) return fail("too many bind group entries");
    WGPUBindGroupLayoutEntry *entries = calloc(count ? count : 1, sizeof *entries);
    if (!entries) return fail("out of memory allocating layout");
    size_t dynamic_count = 0, static_count = 0, dynamic_storage_count = 0;
    int has_storage_texture = 0;
    uint32_t storage_texture_binding = 0;
    for (size_t i = 0; i < count; ++i) {
        // Matches Binding's repr(C) layout. Avoid type-punning Carrot memory.
        uint32_t args[3];
        memcpy(args, (const uint8_t *)bindings + i * sizeof args, sizeof args);
        WGPUBindGroupLayoutEntry e = WGPU_BIND_GROUP_LAYOUT_ENTRY_INIT;
        e.binding = args[0];
        e.visibility = args[2];
        switch (args[1]) {
        case 0:
            e.buffer.type = WGPUBufferBindingType_Uniform;
            ++static_count;
            break;
        case 1: e.buffer.type = WGPUBufferBindingType_Storage; break;
        case 2: e.buffer.type = WGPUBufferBindingType_ReadOnlyStorage; break;
        case 3:
            e.texture.sampleType = WGPUTextureSampleType_Float;
            e.texture.viewDimension = WGPUTextureViewDimension_2D;
            break;
        case 4: e.sampler.type = WGPUSamplerBindingType_Filtering; break;
        case 5: e.sampler.type = WGPUSamplerBindingType_NonFiltering; break;
        case 6: e.sampler.type = WGPUSamplerBindingType_Comparison; break;
        case 7:
            e.texture.sampleType = WGPUTextureSampleType_Depth;
            e.texture.viewDimension = WGPUTextureViewDimension_2D;
            break;
        case 8:
            e.buffer.type = WGPUBufferBindingType_Uniform;
            e.buffer.hasDynamicOffset = 1;
            ++dynamic_count;
            break;
        case 9:
            if (e.visibility != WGPUShaderStage_Compute || has_storage_texture || !supports_storage_texture(ctx)) {
                free(entries);
                return fail("expected one RGBA8 storage texture slot visible only to compute on a supported device");
            }
            e.storageTexture.access = WGPUStorageTextureAccess_WriteOnly;
            e.storageTexture.format = WGPUTextureFormat_RGBA8Unorm;
            e.storageTexture.viewDimension = WGPUTextureViewDimension_2D;
            has_storage_texture = 1;
            storage_texture_binding = e.binding;
            break;
        case 10:
            if (e.visibility != WGPUShaderStage_Compute) {
                free(entries);
                return fail("writable dynamic storage buffer slots must be compute-only");
            }
            if (++dynamic_storage_count > dynamic_storage_limit(ctx)) {
                free(entries);
                return fail("dynamic storage buffer slots exceed enabled device limits");
            }
            e.buffer.type = WGPUBufferBindingType_Storage;
            e.buffer.hasDynamicOffset = 1;
            ++dynamic_count;
            break;
        default: free(entries); return fail("unknown binding type");
        }
        entries[i] = e;
    }
    WGPUBindGroupLayoutDescriptor desc = WGPU_BIND_GROUP_LAYOUT_DESCRIPTOR_INIT;
    desc.entries = entries;
    desc.entryCount = count;
    DynamicBuffer *dynamic = NULL;
    if (dynamic_count) {
        dynamic = calloc(dynamic_count, sizeof *dynamic);
        if (!dynamic) { free(entries); return fail("out of memory allocating dynamic bindings"); }
        size_t used = 0;
        for (size_t i = 0; i < count; ++i) {
            if (!entries[i].buffer.hasDynamicOffset) continue;
            dynamic[used].binding = entries[i].binding;
            dynamic[used].storage = entries[i].buffer.type == WGPUBufferBindingType_Storage;
            ++used;
        }
        qsort(dynamic, dynamic_count, sizeof *dynamic, ordered_binding);
    }
    uint32_t *statics = NULL;
    if (static_count) {
        statics = calloc(static_count, sizeof *statics);
        if (!statics) { free(dynamic); free(entries); return fail("out of memory retaining static uniform slots"); }
        size_t used = 0;
        for (size_t i = 0; i < count; ++i)
            if (entries[i].buffer.type == WGPUBufferBindingType_Uniform && !entries[i].buffer.hasDynamicOffset)
                statics[used++] = entries[i].binding;
        qsort(statics, static_count, sizeof *statics, ordered_static_binding);
    }
    WGPUBindGroupLayout raw = p.DeviceCreateBindGroupLayout(ctx->device, &desc);
    free(entries);
    Object *out = wrap(ctx, BIND_LAYOUT, raw);
    if (!out) { free(statics); free(dynamic); return NULL; }
    out->dynamic_buffers = dynamic;
    out->dynamic_count = dynamic_count;
    if (dynamic_storage_count) out->flags |= HAS_DYNAMIC_STORAGE_BUFFER;
    out->static_uniforms = statics;
    out->static_uniform_count = static_count;
    if (has_storage_texture) {
        out->flags |= HAS_STORAGE_TEXTURE_SLOT;
        out->storage_texture_binding = storage_texture_binding;
    }
    return out;
}
void *cgp_pipeline_layout(void *device, void *const *layouts, size_t count) {
    Context *ctx = ((Object *)device)->ctx;
    if (!alive(ctx)) return NULL;
    if (count > ctx->limits.maxBindGroups) return fail("pipeline layout exceeds bind group limit");
    WGPUBindGroupLayout *groups = calloc(count ? count : 1, sizeof *groups);
    if (!groups) return fail("out of memory allocating pipeline layout");
    uint32_t storage_slots_left = dynamic_storage_limit(ctx);
    int has_storage_texture = 0;
    for (size_t i = 0; i < count; ++i) {
        Object *obj = layouts[i];
        if (!same_device(ctx, obj)) { free(groups); return NULL; }
        if (obj->flags & HAS_STORAGE_TEXTURE_SLOT) {
            if (has_storage_texture) {
                free(groups);
                return fail("a pipeline layout may have only one writable storage texture");
            }
            has_storage_texture = 1;
        }
        if (obj->flags & HAS_DYNAMIC_STORAGE_BUFFER) {
            for (size_t j = 0; j < obj->dynamic_count; ++j) {
                if (!obj->dynamic_buffers[j].storage) continue;
                if (!storage_slots_left) {
                    free(groups);
                    return fail("pipeline layout exceeds the dynamic storage buffer limit");
                }
                --storage_slots_left;
            }
        }
        groups[i] = obj->raw;
    }
    WGPUPipelineLayoutDescriptor desc = WGPU_PIPELINE_LAYOUT_DESCRIPTOR_INIT;
    desc.bindGroupLayouts = groups;
    desc.bindGroupLayoutCount = count;
    WGPUPipelineLayout raw = p.DeviceCreatePipelineLayout(ctx->device, &desc);
    free(groups);
    Object *out = wrap(ctx, PIPE_LAYOUT, raw);
    if (!out || !count) return out;
    out->layouts = calloc(count, sizeof *out->layouts);
    if (!out->layouts) { cgp_release(out); return fail("out of memory retaining group layouts"); }
    out->layout_count = count;
    for (size_t i = 0; i < count; ++i) out->layouts[i] = retain(layouts[i]);
    return out;
}

// Builders retain each added resource until the driver has consumed the
// descriptor. The resulting bind group then holds its own native references.
typedef struct Slot {
    WGPUBindGroupEntry entry;
    Object *resource;
    struct Slot *next;
} Slot;
typedef struct { Slot *head; size_t count, static_uniform_count; } Bindings;
static void release_bindings(void *raw) {
    Bindings *list = raw;
    while (list->head) {
        Slot *slot = list->head;
        list->head = slot->next;
        cgp_release(slot->resource);
        free(slot);
    }
    free(list);
}
void *cgp_bindings(void *layout) {
    Object *group = layout;
    Object *out = wrap(group->ctx, BINDINGS, calloc(1, sizeof(Bindings)));
    if (out) out->parent = retain(group);
    return out;
}
// Explicit uniform bindings are immutable facts about a layout. Inferred
// layouts expose no slot types here; don't guess from buffer usage flags.
static int static_uniform_slot(const Object *layout, uint32_t binding) {
    size_t first = 0, end = layout->static_uniform_count;
    while (first < end) {
        size_t middle = first + (end - first) / 2;
        uint32_t slot = layout->static_uniforms[middle];
        if (slot == binding) return 1;
        if (slot < binding) first = middle + 1;
        else end = middle;
    }
    return 0;
}
static Slot *bound_slot(const Bindings *list, uint32_t binding) {
    for (Slot *slot = list->head; slot; slot = slot->next)
        if (slot->entry.binding == binding) return slot;
    return NULL;
}
// Check the resolved nonempty range without adding offset and span. The
// caller has already enforced four-byte units on an explicitly given size.
static uint32_t buffer_binding_alignment(const Context *ctx, int storage) {
    return storage ? ctx->limits.minStorageBufferOffsetAlignment : ctx->limits.minUniformBufferOffsetAlignment;
}
static const char *buffer_range_problem(const Context *ctx, const Object *buffer, uint64_t offset, uint64_t span,
                                        int storage) {
    const WGPUBufferUsage usage = storage ? WGPUBufferUsage_Storage : WGPUBufferUsage_Uniform;
    if (buffer->kind != BUFFER || !(buffer->usage & usage))
        return storage ? "expected a buffer with Storage usage" : "expected a buffer with Uniform usage";
    const uint32_t alignment = buffer_binding_alignment(ctx, storage);
    const uint64_t maximum = storage ? ctx->limits.maxStorageBufferBindingSize : ctx->limits.maxUniformBufferBindingSize;
    if (!alignment || alignment == WGPU_LIMIT_U32_UNDEFINED || !maximum || maximum == WGPU_LIMIT_U64_UNDEFINED)
        return storage ? "device did not report usable storage binding limits" :
                         "device did not report usable uniform binding limits";
    if (offset % alignment)
        return storage ? "offset is not aligned to the device storage alignment" :
                         "offset is not aligned to the device uniform alignment";
    if (offset >= buffer->size || !span || span > buffer->size - offset)
        return "range is empty or outside its buffer";
    if (storage && (span & 3)) return "resolved storage range size is not a multiple of four bytes";
    if (span > maximum) return storage ? "range exceeds maxStorageBufferBindingSize" :
                                         "range exceeds maxUniformBufferBindingSize";
    return NULL;
}
static void *buffer_binding_fail(const char *kind, uint32_t binding, int storage, const char *problem) {
    char message[160];
    snprintf(message, sizeof message, "%s %s binding %u: %s", kind, storage ? "storage" : "uniform",
             (unsigned)binding, problem);
    return fail(message);
}
static int32_t bind_resource(void *builder, uint32_t binding, void *resource,
                             uint64_t offset, uint64_t size, int storage) {
    Object *desc = builder, *obj = resource;
    if (!same_device(desc->ctx, obj)) return 0;
    Object *layout = desc->parent;
    int storage_slot = (layout->flags & HAS_STORAGE_TEXTURE_SLOT) && layout->storage_texture_binding == binding;
    if (storage != storage_slot) {
        fail(storage ? "storage texture needs the explicit write-only RGBA8 slot" :
                     "write-only storage texture slot requires storage_texture");
        return 0;
    }
    Bindings *list = desc->raw;
    if (list->count >= desc->ctx->limits.maxBindingsPerBindGroup) {
        fail("too many bind group entries"); return 0;
    }
    if (bound_slot(list, binding)) { fail("duplicate binding index"); return 0; }
    int uniform_slot = static_uniform_slot(layout, binding);
    WGPUBindGroupEntry entry = WGPU_BIND_GROUP_ENTRY_INIT;
    entry.binding = binding;
    if (storage) {
        if (obj->kind != VIEW || !(obj->usage & WGPUTextureUsage_StorageBinding) ||
            obj->format != WGPUTextureFormat_RGBA8Unorm || obj->sample_count != 1 || obj->mip_count != 1) {
            fail("expected a single-level RGBA8 storage texture view");
            return 0;
        }
        entry.textureView = obj->raw;
    } else if (uniform_slot) {
        uint64_t span = size;
        if (!span && obj->kind == BUFFER && offset < obj->size) span = obj->size - offset;
        const char *problem = ((offset | size) & 3) ? "offset and explicit size must use four-byte units" :
                              buffer_range_problem(desc->ctx, obj, offset, span, 0);
        if (problem) { buffer_binding_fail("static", binding, 0, problem); return 0; }
        entry.buffer = obj->raw;
        entry.offset = offset;
        entry.size = span;
    } else if (obj->kind == BUFFER) {
        if (!(obj->usage & (WGPUBufferUsage_Storage | WGPUBufferUsage_Uniform)) ||
            offset >= obj->size || !range_ok(obj, offset, size) || ((offset | size) & 3)) {
            fail("expected an aligned, nonempty storage or uniform buffer range");
            return 0;
        }
        entry.buffer = obj->raw;
        entry.offset = offset;
        entry.size = size ? size : obj->size - offset;
    } else if (obj->kind == VIEW) {
        if (!(obj->usage & WGPUTextureUsage_TextureBinding)) { fail("texture is not sampleable"); return 0; }
        entry.textureView = obj->raw;
    } else entry.sampler = obj->raw;
    Slot *slot = calloc(1, sizeof *slot);
    if (!slot) { fail("out of memory adding binding"); return 0; }
    slot->entry = entry;
    slot->resource = retain(obj);
    slot->next = list->head;
    list->head = slot;
    ++list->count;
    if (uniform_slot) ++list->static_uniform_count;
    if (storage) desc->flags |= HAS_STORAGE_TEXTURE_SLOT;
    return 1;
}
int32_t cgp_bind(void *builder, uint32_t binding, void *resource, uint64_t offset, uint64_t size) {
    return bind_resource(builder, binding, resource, offset, size, 0);
}
int32_t cgp_bind_storage_texture(void *builder, uint32_t binding, void *view) {
    return bind_resource(builder, binding, view, 0, 0, 1);
}
void *cgp_bind_group(void *builder) {
    Object *obj = builder;
    if (!alive(obj->ctx)) return NULL;
    Object *layout = obj->parent;
    if ((layout->flags & HAS_STORAGE_TEXTURE_SLOT) && !(obj->flags & HAS_STORAGE_TEXTURE_SLOT))
        return fail("missing write-only RGBA8 storage texture binding");
    Bindings *list = obj->raw;
    if (list->static_uniform_count != layout->static_uniform_count) {
        for (size_t j = 0; j < layout->static_uniform_count; ++j) {
            uint32_t binding = layout->static_uniforms[j];
            if (!bound_slot(list, binding))
                return buffer_binding_fail("static", binding, 0, "missing uniform buffer");
        }
        return fail("static uniform binding count does not match the layout");
    }
    WGPUBindGroupEntry *entries = calloc(list->count ? list->count : 1, sizeof *entries);
    if (!entries) return fail("out of memory creating bind group");
    size_t i = 0;
    for (Slot *slot = list->head; slot; slot = slot->next) entries[i++] = slot->entry;
    DynamicBuffer *dynamic = NULL;
    if (layout->dynamic_count) {
        dynamic = calloc(layout->dynamic_count, sizeof *dynamic);
        if (!dynamic) { free(entries); return fail("out of memory retaining dynamic buffer ranges"); }
        for (size_t j = 0; j < layout->dynamic_count; ++j) {
            const DynamicBuffer *known = &layout->dynamic_buffers[j];
            Slot *slot = bound_slot(list, known->binding);
            const char *problem = slot ? buffer_range_problem(obj->ctx, slot->resource, slot->entry.offset,
                                                              slot->entry.size, known->storage) : "missing buffer";
            if (problem) {
                free(dynamic);
                free(entries);
                return buffer_binding_fail("dynamic", known->binding, known->storage, problem);
            }
            dynamic[j] = *known;
            dynamic[j].max_offset = slot->resource->size - slot->entry.offset - slot->entry.size;
        }
    }
    WGPUBindGroupDescriptor desc = WGPU_BIND_GROUP_DESCRIPTOR_INIT;
    desc.layout = layout->raw;
    desc.entryCount = list->count;
    desc.entries = entries;
    WGPUBindGroup raw = p.DeviceCreateBindGroup(obj->ctx->device, &desc);
    free(entries);
    Object *out = wrap(obj->ctx, BIND_GROUP, raw);
    if (!out) { free(dynamic); return NULL; }
    out->dynamic_buffers = dynamic;
    out->dynamic_count = layout->dynamic_count;
    out->flags = (obj->flags & HAS_STORAGE_TEXTURE_SLOT) | (layout->flags & HAS_DYNAMIC_STORAGE_BUFFER);
    return out;
}

void *cgp_compute_pipeline(void *device, void *shader_handle, const uint8_t *entry, size_t count, void *layout) {
    Context *ctx = ((Object *)device)->ctx;
    Object *module = shader_handle;
    if (!same_device(ctx, module) || (layout && !same_device(ctx, layout))) return NULL;
    WGPUComputePipelineDescriptor desc = WGPU_COMPUTE_PIPELINE_DESCRIPTOR_INIT;
    desc.compute.module = module->raw;
    desc.compute.entryPoint = str_view((const char *)entry, count);
    if (layout) desc.layout = cgp_raw(layout);
    Object *out = wrap(ctx, COMPUTE_PIPE, p.DeviceCreateComputePipeline(ctx->device, &desc));
    if (out && layout) out->parent = retain(layout);
    return out;
}
void *cgp_pipeline_group(void *pipeline, uint32_t index) {
    Object *obj = pipeline;
    if (!alive(obj->ctx)) return NULL;
    if (index >= obj->ctx->limits.maxBindGroups) return fail("bind group index exceeds device limit");
    if (obj->parent) {
        if (index >= obj->parent->layout_count) return fail("bind group index is outside the explicit pipeline layout");
        Object *known = obj->parent->layouts[index];
        if (known->static_uniform_count || known->dynamic_count || (known->flags & HAS_STORAGE_TEXTURE_SLOT))
            return retain(known);
    }
    WGPUBindGroupLayout raw = obj->kind == COMPUTE_PIPE ?
        p.ComputePipelineGetBindGroupLayout(obj->raw, index) : p.RenderPipelineGetBindGroupLayout(obj->raw, index);
    return wrap(obj->ctx, BIND_LAYOUT, raw);
}
void *cgp_compute_pass(void *encoder) {
    Object *cmd = encoder;
    if (!alive(cmd->ctx)) return NULL;
    Object *pass = wrap(cmd->ctx, COMPUTE_PASS, p.CommandEncoderBeginComputePass(cmd->raw, NULL));
    if (pass) pass->parent = retain(cmd);
    return pass;
}
void *cgp_compute_pass_timed(void *encoder, void *queries, uint32_t first, uint32_t last) {
    Object *cmd = encoder;
    WGPUPassTimestampWrites writes;
    if (!timestamp_pair(cmd, queries, first, last, &writes)) return NULL;
    WGPUComputePassDescriptor desc = WGPU_COMPUTE_PASS_DESCRIPTOR_INIT;
    desc.timestampWrites = &writes;
    Object *pass = wrap(cmd->ctx, COMPUTE_PASS, p.CommandEncoderBeginComputePass(cmd->raw, &desc));
    if (pass) pass->parent = retain(cmd);
    return pass;
}
int32_t cgp_pipeline(void *pass, void *pipeline) {
    Object *record = pass, *pipe = pipeline;
    if (!same_device(record->ctx, pipe)) return 0;
    if (record->kind == COMPUTE_PASS) p.ComputePassEncoderSetPipeline(record->raw, pipe->raw);
    else {
        if (record->format != pipe->format || record->depth_format != pipe->depth_format) {
            fail("pipeline color or depth format does not match the render pass");
            return 0;
        }
        if (record->sample_count != pipe->sample_count) {
            fail("pipeline sample count does not match the render pass");
            return 0;
        }
        p.RenderPassEncoderSetPipeline(record->raw, pipe->raw);
        record->flags = (record->flags & ~NEEDS_BLEND_CONSTANT) | (pipe->flags & NEEDS_BLEND_CONSTANT);
        record->input = pipe->input;
        record->input_count = pipe->input_count;
        Object *next = pipe->input_count > 1 ? retain(pipe) : NULL;
        cgp_release(record->vertex_pipeline);
        record->vertex_pipeline = next;
    }
    record->flags |= HAS_PIPELINE;
    return healthy(record->ctx);
}
int32_t cgp_group_offsets(void *pass, uint32_t index, void *group, const uint32_t *offsets, size_t count) {
    Object *record = pass, *obj = group;
    if (!same_device(record->ctx, obj)) return 0;
    if (index >= record->ctx->limits.maxBindGroups) { fail("bind group index exceeds device limit"); return 0; }
    if ((obj->flags & HAS_STORAGE_TEXTURE_SLOT) && record->kind != COMPUTE_PASS) {
        fail("write-only storage texture groups are compute-only");
        return 0;
    }
    if ((obj->flags & HAS_DYNAMIC_STORAGE_BUFFER) && record->kind != COMPUTE_PASS) {
        fail("writable dynamic storage buffer groups are compute-only");
        return 0;
    }
    if (count != obj->dynamic_count || (count && !offsets)) {
        fail((obj->flags & HAS_DYNAMIC_STORAGE_BUFFER) ?
             "expected one offset per dynamic buffer binding, in ascending binding order" :
             "expected one offset per dynamic uniform binding, in ascending binding order");
        return 0;
    }
    for (size_t i = 0; i < count; ++i) {
        const DynamicBuffer *slot = &obj->dynamic_buffers[i];
        uint32_t alignment = buffer_binding_alignment(record->ctx, slot->storage);
        if (!alignment || alignment == WGPU_LIMIT_U32_UNDEFINED || offsets[i] % alignment ||
            offsets[i] > slot->max_offset) {
            char problem[160];
            snprintf(problem, sizeof problem,
                     "dynamic %s binding %u: offset %u must align to %u bytes and be <= %llu",
                     slot->storage ? "storage" : "uniform", (unsigned)slot->binding, (unsigned)offsets[i],
                     (unsigned)alignment, (unsigned long long)slot->max_offset);
            fail(problem);
            return 0;
        }
    }
    if (record->kind == COMPUTE_PASS)
        p.ComputePassEncoderSetBindGroup(record->raw, index, obj->raw, count, offsets);
    else p.RenderPassEncoderSetBindGroup(record->raw, index, obj->raw, count, offsets);
    return healthy(record->ctx);
}
int32_t cgp_group(void *pass, uint32_t index, void *group) {
    return cgp_group_offsets(pass, index, group, NULL, 0);
}
int32_t cgp_dispatch(void *pass, uint32_t x, uint32_t y, uint32_t z) {
    Object *record = pass;
    if (!alive(record->ctx)) return 0;
    uint32_t max = record->ctx->limits.maxComputeWorkgroupsPerDimension;
    if (!(record->flags & HAS_PIPELINE)) { fail("set a compute pipeline before dispatch"); return 0; }
    if (x > max || y > max || z > max) { fail("dispatch exceeds device workgroup limits"); return 0; }
    p.ComputePassEncoderDispatchWorkgroups(record->raw, x, y, z);
    return healthy(record->ctx);
}
int32_t cgp_end(void *pass) {
    Object *record = pass;
    if (!alive(record->ctx)) return 0;
    if (record->kind == COMPUTE_PASS) p.ComputePassEncoderEnd(record->raw);
    else p.RenderPassEncoderEnd(record->raw);
    return healthy(record->ctx);
}

// Render pipeline descriptors. The Carrot layer packs enums into a private
// repr(C) record rather than exposing the ABI-dependent WebGPU structs.
typedef struct {
    uint32_t color, depth, write, compare, stencil, blend, topology, cull, step, strip;
    uint64_t stride;
} RenderOptions;
typedef struct { uint32_t location, format; uint64_t offset; } VertexAttribute;
typedef struct { uint64_t stride; uint32_t first, count, step, reserved; } VertexStream;
_Static_assert(sizeof(VertexStream) == 24, "VertexStream layout");
_Static_assert(sizeof(RenderOptions) == 48, "RenderOptions layout");
_Static_assert(sizeof(VertexAttribute) == 16, "VertexAttribute layout");

typedef struct { uint32_t src, dst, op; } ColorEquation;
typedef struct { uint32_t mask, enabled; ColorEquation rgb, alpha; } ColorTargetOptions;
_Static_assert(sizeof(ColorTargetOptions) == 32, "ColorTargetOptions layout");

// Internal only. The ABI carries these two values as scalars.
typedef struct { int32_t constant; float slope_scale; } DepthBiasOptions;

static int color_equation(ColorEquation in, WGPUBlendComponent *out, int *constant) {
    if (in.src < WGPUBlendFactor_Zero || in.src > WGPUBlendFactor_OneMinusConstant ||
        in.dst < WGPUBlendFactor_Zero || in.dst > WGPUBlendFactor_OneMinusConstant ||
        in.op < WGPUBlendOperation_Add || in.op > WGPUBlendOperation_Max) {
        fail("unknown portable blend factor or operation");
        return 0;
    }
    if (in.op >= WGPUBlendOperation_Min && (in.src != WGPUBlendFactor_One || in.dst != WGPUBlendFactor_One)) {
        fail("min and max blend components require One for both factors");
        return 0;
    }
    out->srcFactor = (WGPUBlendFactor)in.src;
    out->dstFactor = (WGPUBlendFactor)in.dst;
    out->operation = (WGPUBlendOperation)in.op;
    *constant |= in.src >= WGPUBlendFactor_Constant || in.dst >= WGPUBlendFactor_Constant;
    return 1;
}

static void *render_pipeline(void *device, void *shader_handle, void *layout, const uint8_t *vertex,
                             size_t vertex_len, const uint8_t *fragment, size_t fragment_len,
                             RenderOptions opt, const void *attributes, size_t count,
                             const void *streams, size_t slots, const void *color_options, int depth_only,
                             const WGPUMultisampleState *multisample, const DepthBiasOptions *bias) {
    Context *ctx = ((Object *)device)->ctx;
    Object *module = shader_handle;
    if (!same_device(ctx, module) || (layout && !same_device(ctx, layout))) return NULL;
    if (multisample && (depth_only || opt.depth || opt.stencil))
        return fail("multisampled color pipelines do not support depth/stencil");
    if (bias && (multisample || opt.depth != 3 || !isfinite(bias->slope_scale) ||
                 (opt.topology != WGPUPrimitiveTopology_TriangleList &&
                  opt.topology != WGPUPrimitiveTopology_TriangleStrip)))
        return fail("depth bias requires finite slope scale and single-sampled Depth24Plus triangles");
    static const struct { WGPUVertexFormat format; uint32_t width; } vertex_formats[] = {
        {WGPUVertexFormat_Float32, 4},
        {WGPUVertexFormat_Float32x2, 8},
        {WGPUVertexFormat_Float32x3, 12},
        {WGPUVertexFormat_Float32x4, 16},
        {WGPUVertexFormat_Unorm8x4, 4},
        {WGPUVertexFormat_Uint32, 4},
        {WGPUVertexFormat_Sint32, 4},
        {WGPUVertexFormat_Uint8, 1},
        {WGPUVertexFormat_Uint8x2, 2},
        {WGPUVertexFormat_Uint8x4, 4},
        {WGPUVertexFormat_Sint8, 1},
        {WGPUVertexFormat_Sint8x2, 2},
        {WGPUVertexFormat_Sint8x4, 4},
        {WGPUVertexFormat_Unorm8, 1},
        {WGPUVertexFormat_Unorm8x2, 2},
        {WGPUVertexFormat_Snorm8, 1},
        {WGPUVertexFormat_Snorm8x2, 2},
        {WGPUVertexFormat_Snorm8x4, 4},
        {WGPUVertexFormat_Uint16, 2},
        {WGPUVertexFormat_Uint16x2, 4},
        {WGPUVertexFormat_Uint16x4, 8},
        {WGPUVertexFormat_Sint16, 2},
        {WGPUVertexFormat_Sint16x2, 4},
        {WGPUVertexFormat_Sint16x4, 8},
        {WGPUVertexFormat_Unorm16, 2},
        {WGPUVertexFormat_Unorm16x2, 4},
        {WGPUVertexFormat_Unorm16x4, 8},
        {WGPUVertexFormat_Snorm16, 2},
        {WGPUVertexFormat_Snorm16x2, 4},
        {WGPUVertexFormat_Snorm16x4, 8},
        {WGPUVertexFormat_Float16, 2},
        {WGPUVertexFormat_Float16x2, 4},
        {WGPUVertexFormat_Float16x4, 8},
        {WGPUVertexFormat_Uint32x2, 8},
        {WGPUVertexFormat_Uint32x3, 12},
        {WGPUVertexFormat_Uint32x4, 16},
        {WGPUVertexFormat_Sint32x2, 8},
        {WGPUVertexFormat_Sint32x3, 12},
        {WGPUVertexFormat_Sint32x4, 16},
        {WGPUVertexFormat_Unorm10_10_10_2, 4},
        {WGPUVertexFormat_Unorm8x4BGRA, 4},
    };
    if (count > ctx->limits.maxVertexAttributes || (count && !attributes) ||
        slots > ctx->limits.maxVertexBuffers || (slots && !streams))
        return fail("vertex stream or attribute count exceeds device limits");
    if (depth_only) {
        if (opt.depth != 3 || opt.stencil || opt.blend || color_options)
            return fail("depth-only pipelines require Depth24Plus and no color blend or stencil");
    } else if ((opt.color != 0 && opt.color != 2) || (opt.depth && opt.depth != 3 && opt.depth != 4) ||
               (opt.stencil && opt.depth != 4)) {
        return fail("expected color format, and Depth24PlusStencil8 when stencil is enabled");
    }
    WGPUBlendState blend = source_over();
    WGPUColorTargetState color = WGPU_COLOR_TARGET_STATE_INIT;
    color.format = depth_only ? WGPUTextureFormat_Undefined : formats[opt.color];
    int needs_constant = 0;
    if (color_options) {
        ColorTargetOptions custom;
        memcpy(&custom, color_options, sizeof custom);
        if (opt.blend || custom.mask & ~15u || custom.enabled > 1)
            return fail("custom color target requires a valid write mask and legacy Replace blend");
        color.writeMask = custom.mask;
        if (custom.enabled) {
            if (!color_equation(custom.rgb, &blend.color, &needs_constant) ||
                !color_equation(custom.alpha, &blend.alpha, &needs_constant)) return NULL;
            color.blend = &blend;
        }
    } else {
        if (opt.blend == 2) blend.color.srcFactor = WGPUBlendFactor_SrcAlpha;
        if (opt.blend) color.blend = &blend;
    }

    VertexInput input = {0};
    input.strip = opt.topology == WGPUPrimitiveTopology_LineStrip || opt.topology == WGPUPrimitiveTopology_TriangleStrip;
    if (opt.strip && !input.strip) return fail("strip index format requires a strip topology");
    input.strip_index = (WGPUIndexFormat)opt.strip;
    WGPUVertexBufferLayout single = WGPU_VERTEX_BUFFER_LAYOUT_INIT;
    WGPUVertexBufferLayout *layouts = slots > 1 ? calloc(slots, sizeof *layouts) : &single;
    VertexInput *extra = slots > 1 ? calloc(slots - 1, sizeof *extra) : NULL;
    WGPUVertexAttribute *attrs = count ? calloc(count, sizeof *attrs) : NULL;
    const char *problem = NULL;
    if (!layouts || (slots > 1 && !extra) || (count && !attrs)) {
        problem = "out of memory allocating vertex layout";
        goto invalid_layout;
    }
    size_t consumed = 0;
    for (size_t slot = 0; slot < slots; ++slot) {
        VertexStream stream;
        memcpy(&stream, (const uint8_t *)streams + slot * sizeof stream, sizeof stream);
        if (!stream.stride || stream.stride > ctx->limits.maxVertexBufferArrayStride ||
            stream.stride % 4 || stream.step > 1 || stream.reserved ||
            stream.first != consumed || !stream.count || stream.count > count - consumed) {
            problem = "invalid vertex stream stride, step or attribute slice";
            goto invalid_layout;
        }
        VertexInput *meta = slot == 0 ? &input : &extra[slot - 1];
        meta->stride = (uint32_t)stream.stride;
        meta->per_instance = (int)stream.step;
        WGPUVertexBufferLayout init = WGPU_VERTEX_BUFFER_LAYOUT_INIT;
        layouts[slot] = init;
        layouts[slot].arrayStride = stream.stride;
        layouts[slot].stepMode = stream.step ? WGPUVertexStepMode_Instance : WGPUVertexStepMode_Vertex;
        layouts[slot].attributeCount = stream.count;
        layouts[slot].attributes = attrs + consumed;
        size_t end_attr = consumed + stream.count;
        for (; consumed < end_attr; ++consumed) {
            VertexAttribute a;
            memcpy(&a, (const uint8_t *)attributes + consumed * sizeof a, sizeof a);
            if (a.format >= COUNT(vertex_formats)) {
                problem = "unknown vertex format";
                goto invalid_layout;
            }
            uint32_t width = vertex_formats[a.format].width;
            uint32_t alignment = width < 4 ? width : 4;
            if (a.offset % alignment || a.offset >= stream.stride ||
                width > stream.stride - a.offset || a.location >= ctx->limits.maxVertexAttributes) {
                problem = "vertex attribute outside stride or device limits";
                goto invalid_layout;
            }
            for (size_t j = 0; j < consumed; ++j) {
                if (attrs[j].shaderLocation == a.location) {
                    problem = "duplicate vertex attribute location";
                    goto invalid_layout;
                }
            }
            uint32_t end = (uint32_t)a.offset + width;
            if (meta->last_byte < end) meta->last_byte = end;
            attrs[consumed] = WGPU_VERTEX_ATTRIBUTE_INIT;
            attrs[consumed].format = vertex_formats[a.format].format;
            attrs[consumed].offset = a.offset;
            attrs[consumed].shaderLocation = a.location;
        }
    }
    if (consumed != count) {
        problem = "unused vertex attributes";
        goto invalid_layout;
    }
    WGPUFragmentState fs = WGPU_FRAGMENT_STATE_INIT;
    fs.module = module->raw;
    fs.entryPoint = str_view((const char *)fragment, fragment_len);
    fs.targetCount = 1;
    fs.targets = &color;
    WGPURenderPipelineDescriptor desc = WGPU_RENDER_PIPELINE_DESCRIPTOR_INIT;
    desc.vertex.module = module->raw;
    desc.vertex.entryPoint = str_view((const char *)vertex, vertex_len);
    desc.vertex.bufferCount = slots;
    desc.vertex.buffers = slots ? layouts : NULL;
    desc.fragment = depth_only ? NULL : &fs;
    if (multisample) desc.multisample = *multisample;
    desc.primitive.topology = (WGPUPrimitiveTopology)opt.topology;
    desc.primitive.cullMode = (WGPUCullMode)opt.cull;
    desc.primitive.stripIndexFormat = (WGPUIndexFormat)opt.strip;
    if (layout) desc.layout = cgp_raw(layout);
    WGPUDepthStencilState depth = WGPU_DEPTH_STENCIL_STATE_INIT;
    if (opt.depth) {
        depth.format = formats[opt.depth];
        depth.depthWriteEnabled = opt.write ? WGPUOptionalBool_True : WGPUOptionalBool_False;
        depth.depthCompare = (WGPUCompareFunction)opt.compare;
        if (bias) {
            depth.depthBias = bias->constant;
            depth.depthBiasSlopeScale = bias->slope_scale;
            // Keep the default zero clamp: the pinned C API does not expose
            // the downlevel DEPTH_BIAS_CLAMP capability.
        }
        if (opt.stencil == 1) {
            depth.stencilFront.compare = WGPUCompareFunction_Always;
            depth.stencilFront.passOp = WGPUStencilOperation_Replace;
        } else if (opt.stencil == 2) {
            depth.stencilFront.compare = WGPUCompareFunction_Equal;
            depth.stencilWriteMask = 0;
        }
        depth.stencilBack = depth.stencilFront;
        desc.depthStencil = &depth;
    }
    WGPURenderPipeline pipeline = p.DeviceCreateRenderPipeline(ctx->device, &desc);
    free(attrs);
    if (slots > 1) free(layouts);
    Object *obj = wrap(ctx, RENDER_PIPE, pipeline);
    if (obj) {
        if (layout) obj->parent = retain(layout);
        obj->format = color.format;
        obj->depth_format = opt.depth ? depth.format : WGPUTextureFormat_Undefined;
        obj->sample_count = desc.multisample.count;
        obj->input = input;
        obj->additional_inputs = extra;
        obj->input_count = slots;
        if (needs_constant) obj->flags |= NEEDS_BLEND_CONSTANT;
    } else free(extra);
    return obj;

invalid_layout:
    free(attrs);
    free(extra);
    if (slots > 1) free(layouts);
    return fail(problem);
}

static void *render_pipeline_configured(
    void *device, void *shader, void *layout, const uint8_t *vertex, size_t vertex_len,
    const uint8_t *fragment, size_t fragment_len, const void *options, const void *attributes,
    size_t count, const void *streams, size_t slots, const void *color, int depth_only,
    const WGPUMultisampleState *multisample, const DepthBiasOptions *bias) {
    RenderOptions opt;
    memcpy(&opt, options, sizeof opt);
    if (slots) {
        if (opt.stride || opt.step) return fail("explicit vertex streams cannot be mixed with legacy fields");
        return render_pipeline(device, shader, layout, vertex, vertex_len, fragment, fragment_len,
                               opt, attributes, count, streams, slots, color, depth_only, multisample, bias);
    }
    Object *owner = device;
    if (opt.stride > owner->ctx->limits.maxVertexBufferArrayStride || opt.stride % 4 || count > UINT32_MAX)
        return fail("invalid vertex stride or attribute count");
    VertexStream stream = {opt.stride, 0, (uint32_t)count, opt.step, 0};
    return render_pipeline(device, shader, layout, vertex, vertex_len, fragment, fragment_len,
                           opt, attributes, count, &stream, count ? 1 : 0, color, depth_only, multisample, bias);
}

void *cgp_render_pipeline(void *device, void *shader, void *layout, const uint8_t *vertex,
                          size_t vertex_len, const uint8_t *fragment, size_t fragment_len,
                          const void *options, const void *attributes, size_t count) {
    return render_pipeline_configured(device, shader, layout, vertex, vertex_len, fragment, fragment_len,
                                      options, attributes, count, NULL, 0, NULL, 0, NULL, NULL);
}

void *cgp_render_pipeline_bias(void *device, void *shader, const uint8_t *vertex,
                               size_t vertex_len, const uint8_t *fragment, size_t fragment_len,
                               const void *options, const void *attributes, size_t count,
                               uint32_t depth_only, int32_t constant, float slope_scale) {
    if (depth_only > 1) return fail("unknown biased pipeline variant");
    DepthBiasOptions bias = {constant, slope_scale};
    return render_pipeline_configured(device, shader, NULL, vertex, vertex_len, fragment, fragment_len,
                                      options, attributes, count, NULL, 0, NULL, (int)depth_only, NULL, &bias);
}

void *cgp_render_pipeline_multisampled_options(void *device, void *shader, void *layout, const uint8_t *vertex,
                                              size_t vertex_len, const uint8_t *fragment, size_t fragment_len,
                                              const void *options, const void *attributes, size_t count,
                                              uint32_t alpha_to_coverage) {
    if (alpha_to_coverage > 1 || (alpha_to_coverage && (!fragment || !fragment_len)))
        return fail("alpha-to-coverage requires a boolean option and a fragment entry point");
    WGPUMultisampleState samples = WGPU_MULTISAMPLE_STATE_INIT;
    samples.count = COLOR_MSAA_SAMPLES;
    samples.alphaToCoverageEnabled = alpha_to_coverage ? WGPU_TRUE : WGPU_FALSE;
    return render_pipeline_configured(device, shader, layout, vertex, vertex_len, fragment, fragment_len,
                                      options, attributes, count, NULL, 0, NULL, 0, &samples, NULL);
}

void *cgp_render_pipeline_multisampled(void *device, void *shader, void *layout, const uint8_t *vertex,
                                      size_t vertex_len, const uint8_t *fragment, size_t fragment_len,
                                      const void *options, const void *attributes, size_t count) {
    return cgp_render_pipeline_multisampled_options(device, shader, layout, vertex, vertex_len, fragment,
                                                   fragment_len, options, attributes, count, 0);
}

void *cgp_render_pipeline_streams(void *device, void *shader, void *layout, const uint8_t *vertex,
                                  size_t vertex_len, const uint8_t *fragment, size_t fragment_len,
                                  const void *options, const void *attributes, size_t count,
                                  const void *streams, size_t slots) {
    if (!slots) return fail("expected one or more explicit vertex streams");
    return render_pipeline_configured(device, shader, layout, vertex, vertex_len, fragment, fragment_len,
                                      options, attributes, count, streams, slots, NULL, 0, NULL, NULL);
}

void *cgp_render_pipeline_color(void *device, void *shader, void *layout, const uint8_t *vertex,
                                size_t vertex_len, const uint8_t *fragment, size_t fragment_len,
                                const void *options, const void *attributes, size_t count,
                                const void *streams, size_t slots, const void *color) {
    if (!color) return fail("expected custom color target options");
    return render_pipeline_configured(device, shader, layout, vertex, vertex_len, fragment, fragment_len,
                                      options, attributes, count, streams, slots, color, 0, NULL, NULL);
}

void *cgp_render_pipeline_depth(void *device, void *shader, void *layout, const uint8_t *vertex,
                                size_t vertex_len, const void *options, const void *attributes,
                                size_t count, const void *streams, size_t slots) {
    return render_pipeline_configured(device, shader, layout, vertex, vertex_len, NULL, 0,
                                      options, attributes, count, streams, slots, NULL, 1, NULL, NULL);
}

static void *render_pass(void *encoder, void *color, void *depth, uint32_t clear,
                         float depth_clear, uint32_t stencil_clear, int32_t load,
                         const WGPUPassTimestampWrites *timestamps, Object *resolve) {
    Object *cmd = encoder, *dst = color, *z = depth;
    if (!same_device(cmd->ctx, dst) || (z && !same_device(cmd->ctx, z)) ||
        (resolve && !same_device(cmd->ctx, resolve))) return NULL;
    if (!(dst->usage & WGPUTextureUsage_RenderAttachment) || !dst->view || !color_format(dst->format))
        return fail("expected a renderable color attachment");
    if (resolve) {
        if (dst->sample_count != COLOR_MSAA_SAMPLES || dst->mip_count != 1 || z || load || timestamps)
            return fail("expected a four-sample color-only clear pass");
        if (resolve == dst || resolve->kind != TEXTURE || resolve->sample_count != 1 ||
            resolve->mip_count != 1 || !(resolve->usage & WGPUTextureUsage_RenderAttachment) || !resolve->view ||
            resolve->format != dst->format || resolve->flags != dst->flags ||
            resolve->width != dst->width || resolve->height != dst->height)
            return fail("resolve requires a single-sample color attachment with matching size, format and alpha");
    } else if (dst->sample_count != 1) {
        return fail("a multisampled color attachment requires a resolve target");
    }
    WGPURenderPassDepthStencilAttachment ds = WGPU_RENDER_PASS_DEPTH_STENCIL_ATTACHMENT_INIT;
    if (z) {
        if (!(z->usage & WGPUTextureUsage_RenderAttachment) || color_format(z->format) ||
            z->sample_count != dst->sample_count || z->width != dst->width || z->height != dst->height ||
            !(depth_clear >= 0.0f && depth_clear <= 1.0f) || stencil_clear > 255)
            return fail("invalid depth attachment dimensions, format or clear value");
        ds.view = z->view;
        ds.depthLoadOp = load ? WGPULoadOp_Load : WGPULoadOp_Clear;
        ds.depthStoreOp = WGPUStoreOp_Store;
        ds.depthClearValue = depth_clear;
        if (z->format == WGPUTextureFormat_Depth24PlusStencil8) {
            ds.stencilLoadOp = ds.depthLoadOp;
            ds.stencilStoreOp = WGPUStoreOp_Store;
            ds.stencilClearValue = stencil_clear;
        }
    }
    WGPURenderPassEncoder raw = begin_color(cmd->raw, dst->view, resolve ? resolve->view : NULL,
                                           clear, dst->flags, !load, z ? &ds : NULL, timestamps);
    Object *pass = wrap(cmd->ctx, RENDER_PASS, raw);
    if (pass) {
        pass->parent = retain(cmd);
        pass->width = dst->width;
        pass->height = dst->height;
        pass->format = dst->format;
        pass->sample_count = dst->sample_count;
        pass->depth_format = z ? z->format : WGPUTextureFormat_Undefined;
    }
    return pass;
}
void *cgp_render_pass(void *encoder, void *color, void *depth, uint32_t clear,
                      float depth_clear, uint32_t stencil_clear, int32_t load) {
    return render_pass(encoder, color, depth, clear, depth_clear, stencil_clear, load, NULL, NULL);
}
void *cgp_render_pass_resolve(void *encoder, void *color, void *resolve, uint32_t clear) {
    if (!resolve) return fail("expected a resolve target");
    return render_pass(encoder, color, NULL, clear, 1.0f, 0, 0, NULL, resolve);
}
void *cgp_render_pass_timed(void *encoder, void *color, uint32_t clear,
                            void *queries, uint32_t first, uint32_t last) {
    WGPUPassTimestampWrites writes;
    if (!timestamp_pair(encoder, queries, first, last, &writes)) return NULL;
    return render_pass(encoder, color, NULL, clear, 1.0f, 0, 0, &writes, NULL);
}
void *cgp_render_pass_depth_only(void *encoder, void *depth, float clear, uint32_t load, uint32_t discard) {
    Object *cmd = encoder, *z = depth;
    if (!same_device(cmd->ctx, z)) return NULL;
    if (!(z->usage & WGPUTextureUsage_RenderAttachment) || z->format != WGPUTextureFormat_Depth24Plus ||
        z->sample_count != 1 ||
        !z->view || load > 1 || discard > 1 || (!load && !(clear >= 0.0f && clear <= 1.0f)))
        return fail("depth-only passes require renderable Depth24Plus and a valid depth load/store");
    WGPURenderPassDepthStencilAttachment ds = WGPU_RENDER_PASS_DEPTH_STENCIL_ATTACHMENT_INIT;
    ds.view = z->view;
    ds.depthLoadOp = load ? WGPULoadOp_Load : WGPULoadOp_Clear;
    ds.depthStoreOp = discard ? WGPUStoreOp_Discard : WGPUStoreOp_Store;
    ds.depthClearValue = clear;
    WGPURenderPassDescriptor desc = WGPU_RENDER_PASS_DESCRIPTOR_INIT;
    desc.depthStencilAttachment = &ds;
    WGPURenderPassEncoder raw = p.CommandEncoderBeginRenderPass(cmd->raw, &desc);
    Object *pass = wrap(cmd->ctx, RENDER_PASS, raw);
    if (pass) {
        pass->parent = retain(cmd);
        pass->width = z->width;
        pass->height = z->height;
        pass->format = WGPUTextureFormat_Undefined;
        pass->depth_format = z->format;
    }
    return pass;
}
int32_t cgp_vertex_slot(void *pass, uint32_t slot, void *buffer, uint64_t offset, uint64_t size) {
    Object *record = pass, *obj = buffer;
    if (!same_device(record->ctx, obj)) return 0;
    if (slot >= record->ctx->limits.maxVertexBuffers) {
        fail("vertex buffer slot exceeds device limit"); return 0;
    }
    if (!(obj->usage & WGPUBufferUsage_Vertex) || offset >= obj->size || !range_ok(obj, offset, size) ||
        ((offset | size) % 4)) { fail("expected nonempty aligned vertex buffer range"); return 0; }
    if (!size) size = obj->size - offset;
    if (slot && !record->additional_vertex_bytes) {
        record->additional_vertex_bytes = calloc(record->ctx->limits.maxVertexBuffers - 1, sizeof(uint64_t));
        if (!record->additional_vertex_bytes) { fail("out of memory tracking vertex slots"); return 0; }
    }
    p.RenderPassEncoderSetVertexBuffer(record->raw, slot, obj->raw, offset, size);
    if (!healthy(record->ctx)) return 0;
    if (slot) record->additional_vertex_bytes[slot - 1] = size;
    else record->vertex_bytes = size;
    return 1;
}
int32_t cgp_vertex(void *pass, void *buffer, uint64_t offset, uint64_t size) {
    return cgp_vertex_slot(pass, 0, buffer, offset, size);
}
int32_t cgp_index(void *pass, void *buffer, int32_t wide, uint64_t offset, uint64_t size) {
    Object *record = pass, *obj = buffer;
    uint32_t stride = wide ? 4 : 2;
    if (!same_device(record->ctx, obj)) return 0;
    if (!(obj->usage & WGPUBufferUsage_Index) || offset >= obj->size || !range_ok(obj, offset, size) ||
        ((offset | size) % stride)) { fail("expected nonempty aligned index buffer range"); return 0; }
    if (!size) size = obj->size - offset;
    record->index_format = wide ? WGPUIndexFormat_Uint32 : WGPUIndexFormat_Uint16;
    p.RenderPassEncoderSetIndexBuffer(record->raw, obj->raw, record->index_format, offset, size);
    record->size = size / stride;
    return healthy(record->ctx);
}
int32_t cgp_scissor(void *pass, uint32_t x, uint32_t y, uint32_t width, uint32_t height) {
    Object *record = pass;
    if (!alive(record->ctx)) return 0;
    if (x > record->width || y > record->height || width > record->width - x || height > record->height - y) {
        fail("scissor extends outside the render-pass extent"); return 0;
    }
    p.RenderPassEncoderSetScissorRect(record->raw, x, y, width, height);
    return healthy(record->ctx);
}
int32_t cgp_viewport(void *pass, float x, float y, float width, float height, float near_value, float far_value) {
    Object *record = pass;
    if (!alive(record->ctx)) return 0;
    if (!(x >= 0 && y >= 0 && width > 0 && height > 0 && x + width <= record->width && y + height <= record->height &&
          near_value >= 0 && near_value <= 1 && far_value >= 0 && far_value <= 1)) {
        fail("invalid viewport bounds or depth range"); return 0;
    }
    p.RenderPassEncoderSetViewport(record->raw, x, y, width, height, near_value, far_value);
    return healthy(record->ctx);
}
int32_t cgp_stencil(void *pass, uint32_t value) {
    Object *record = pass;
    if (!alive(record->ctx)) return 0;
    if (value > 255 || record->depth_format != WGPUTextureFormat_Depth24PlusStencil8) {
        fail("stencil reference requires an 8-bit stencil attachment and value"); return 0;
    }
    p.RenderPassEncoderSetStencilReference(record->raw, value);
    return healthy(record->ctx);
}
int32_t cgp_blend_constant(void *pass, double red, double green, double blue, double alpha) {
    Object *record = pass;
    if (!alive(record->ctx)) return 0;
    if (record->kind != RENDER_PASS ||
        !(red >= 0.0 && red <= 1.0 && green >= 0.0 && green <= 1.0 &&
          blue >= 0.0 && blue <= 1.0 && alpha >= 0.0 && alpha <= 1.0)) {
        fail("expected normalized RGBA blend constants in a render pass");
        return 0;
    }
    const WGPUColor value = {red, green, blue, alpha};
    p.RenderPassEncoderSetBlendConstant(record->raw, &value);
    if (!healthy(record->ctx)) return 0;
    record->flags |= HAS_BLEND_CONSTANT;
    return 1;
}

static uint64_t vertex_bytes(const Object *record, size_t slot) {
    if (!slot) return record->vertex_bytes;
    return record->additional_vertex_bytes ? record->additional_vertex_bytes[slot - 1] : 0;
}
static int drawing_ready(Object *record, int indexed) {
    if (!(record->flags & HAS_PIPELINE)) { fail("set a render pipeline before drawing"); return 0; }
    if ((record->flags & (NEEDS_BLEND_CONSTANT | HAS_BLEND_CONSTANT)) == NEEDS_BLEND_CONSTANT) {
        fail("pipeline requires a blend constant before drawing");
        return 0;
    }
    for (size_t slot = 0; slot < record->input_count; ++slot) {
        if (!vertex_bytes(record, slot)) { fail("missing required vertex buffer slot"); return 0; }
    }
    if (indexed && !record->size) { fail("missing index buffer"); return 0; }
    if (indexed && record->input.strip && record->index_format != record->input.strip_index) {
        fail("indexed strip draw requires matching pipeline and buffer index formats"); return 0;
    }
    return 1;
}
int32_t cgp_vertices(void *pass, uint32_t count, uint32_t instances, uint32_t first,
                     uint32_t first_instance, int32_t base, int32_t indexed) {
    Object *record = pass;
    if (!alive(record->ctx) || !drawing_ready(record, indexed)) return 0;
    if (first > UINT32_MAX - count || first_instance > UINT32_MAX - instances) {
        fail("draw range overflows u32"); return 0;
    }
    // Indexed draws fetch vertex indices from the GPU. Only instance inputs
    // and direct draws have a statically known range. The last record needs
    // bytes through the last attribute, not any trailing stride padding.
    for (size_t slot = 0; slot < record->input_count; ++slot) {
        VertexInput input = !slot ? record->input : record->vertex_pipeline->additional_inputs[slot - 1];
        if (indexed && !input.per_instance) continue;
        uint32_t elements = input.per_instance ? instances : count;
        uint32_t start = input.per_instance ? first_instance : first;
        if (elements && ((uint64_t)start + elements - 1) * input.stride + input.last_byte > vertex_bytes(record, slot)) {
            fail(input.per_instance ? "instance range exceeds bound vertex buffer" : "vertex range exceeds bound vertex buffer");
            return 0;
        }
    }
    if (indexed) {
        if ((uint64_t)first + count > record->size) {
            fail("missing or too small index buffer"); return 0;
        }
        p.RenderPassEncoderDrawIndexed(record->raw, count, instances, first, base, first_instance);
    } else p.RenderPassEncoderDraw(record->raw, count, instances, first, first_instance);
    return healthy(record->ctx);
}

int32_t cgp_indirect(void *pass, void *buffer, uint64_t offset, int32_t indexed) {
    Object *record = pass, *args = buffer;
    if (!same_device(record->ctx, args)) return 0;
    int compute = record->kind == COMPUTE_PASS;
    uint64_t bytes = compute ? 12 : indexed ? 20 : 16;
    if (!(args->usage & WGPUBufferUsage_Indirect) || offset % 4 || !range_ok(args, offset, bytes)) {
        fail("expected an aligned, complete argument record in an indirect buffer");
        return 0;
    }
    if (compute) {
        if (!(record->flags & HAS_PIPELINE)) { fail("set a compute pipeline before dispatch"); return 0; }
        p.ComputePassEncoderDispatchWorkgroupsIndirect(record->raw, args->raw, offset);
    } else {
        if (!drawing_ready(record, indexed)) return 0;
        if (indexed) p.RenderPassEncoderDrawIndexedIndirect(record->raw, args->raw, offset);
        else p.RenderPassEncoderDrawIndirect(record->raw, args->raw, offset);
    }
    return healthy(record->ctx);
}
