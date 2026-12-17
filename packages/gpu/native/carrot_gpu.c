// The part of the private GPU ABI which cannot be expressed as extern "C":
// runtime function pointers, by-value WebGPU structs and foreign callbacks.
// See spec/gpu-backends.md. No driver is required to build an application.
#include "carrot_gpu.h"
#include "wgpu.h"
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
#define TLS __declspec(thread)
#else
#include <dlfcn.h>
#include <pthread.h>
#include <stdatomic.h>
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

// Cache the module for the lifetime of the process: unloading it would
// invalidate callbacks, function pointers and native handles held by users.
static void load_provider(void) {
    const char *path = getenv("CARROT_WGPU_LIBRARY");
#ifdef _WIN32
    HMODULE lib = path && *path ? LoadLibraryExA(path, NULL, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS)
                               : LoadLibraryExA("wgpu_native.dll", NULL, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
#define LOOKUP(name) GetProcAddress(lib, "wgpu" #name)
#else
#ifdef __APPLE__
    const char *default_lib = "libwgpu_native.dylib";
#else
    const char *default_lib = "libwgpu_native.so";
#endif
    void *lib = dlopen(path && *path ? path : default_lib, RTLD_LOCAL | RTLD_NOW);
#define LOOKUP(name) dlsym(lib, "wgpu" #name)
#endif
    if (!lib) {
        loader_error = "wgpu-native not found; set CARROT_WGPU_LIBRARY to the absolute path of wgpu-native v29.0.1.1";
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
typedef struct {
    Counter refs;
    WGPUInstance instance;
    WGPUAdapter adapter;
    WGPUDevice device;
    WGPUQueue queue;
    WGPULimits limits;
    char validation[ERROR_SIZE];
    char lost[ERROR_SIZE];
    uint32_t scopes;
    WGPURenderPipeline quads;
    WGPUSampler nearest;
    WGPUBuffer instances;
    WGPUBuffer viewport;
    uint64_t capacity;
} Context;

typedef enum {
    INSTANCE, ADAPTER, DEVICE, QUEUE, TEXTURE, VIEW, SAMPLER, BUFFER, SHADER,
    BIND_LAYOUT, BIND_GROUP, PIPE_LAYOUT, COMPUTE_PIPE, RENDER_PIPE,
    ENCODER, COMPUTE_PASS, RENDER_PASS, COMMANDS, SURFACE
} Kind;

typedef struct Object {
    Counter refs;
    Kind kind;
    void *raw;
    Context *ctx;
    struct Object *parent;
    uint64_t size, usage;
    uint32_t width, height, flags;
    WGPUTextureFormat format;
    WGPURenderPipeline blit;
} Object;

static void release_context(Context *ctx) {
    if (!ctx || DEC(ctx->refs)) return;
    if (ctx->viewport) p.BufferRelease(ctx->viewport);
    if (ctx->instances) p.BufferRelease(ctx->instances);
    if (ctx->nearest) p.SamplerRelease(ctx->nearest);
    if (ctx->quads) p.RenderPipelineRelease(ctx->quads);
    if (ctx->queue) p.QueueRelease(ctx->queue);
    if (ctx->device) p.DeviceRelease(ctx->device);
    if (ctx->adapter) p.AdapterRelease(ctx->adapter);
    if (ctx->instance) p.InstanceRelease(ctx->instance);
    free(ctx);
}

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
    }
}

void cgp_release(void *handle) {
    Object *obj = handle;
    if (!obj || DEC(obj->refs)) return;
    if (obj->blit) p.RenderPipelineRelease(obj->blit);
    release_raw(obj->kind, obj->raw);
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
    copy_view(ctx->lost, ERROR_SIZE, message);
    if (!ctx->lost[0]) strcpy(ctx->lost, "device lost");
}

static int healthy(Context *ctx) {
    if (!ctx) return 1;
    if (ctx->lost[0]) { fail(ctx->lost); return 0; }
    if (!ctx->validation[0]) return 1;
    fail(ctx->validation);
    ctx->validation[0] = 0;
    return 0;
}
int32_t cgp_health(void *device) {
    Context *ctx = ((Object *)device)->ctx;
    p.DevicePoll(ctx->device, 0, NULL);
    return healthy(ctx);
}

static Object *wrap(Context *ctx, Kind kind, void *raw) {
    if (!healthy(ctx)) { release_raw(kind, raw); return NULL; }
    if (!raw) return fail("wgpu-native returned no handle");
    Object *obj = calloc(1, sizeof *obj);
    if (!obj) { release_raw(kind, raw); return fail("out of memory allocating GPU handle"); }
    obj->refs = 1;
    obj->kind = kind;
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
    WGPUFeatureName_TextureCompressionBC, WGPUFeatureName_Float32Filterable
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
    extra.flags = debug ? WGPUInstanceFlag_Debugging : WGPUInstanceFlag_Empty;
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
    default: return 0;
    }
}
void *cgp_queue(void *device) {
    Context *ctx = ((Object *)device)->ctx;
    return wrap(ctx, QUEUE, ctx->queue);
}

// One reference belongs to the Carrot task and one to the worker or
// callback. Never put a pointer into a parked task's stack in userdata.
typedef struct {
    Counter refs, status;
    Object *owner, *result;
    char error[ERROR_SIZE];
    int32_t power, fallback;
    uint32_t required;
    uint64_t max_buffer;
} Job;

static Job *new_job(Object *owner) {
    Job *job = calloc(1, sizeof *job);
    if (!job) return fail("out of memory scheduling GPU request");
    job->refs = 2;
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
int32_t cgp_poll(void *ptr) {
    Job *job = ptr;
    Context *ctx = job->owner->ctx;
    if (ctx && !LOAD(job->status)) p.DevicePoll(ctx->device, 0, NULL);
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

// In the pinned provider adapter and device callbacks execute inline, so
// opening a driver can block. Offload those calls, not the Carrot task.
#ifdef _WIN32
static DWORD WINAPI run_request(void *ptr) {
#else
static void *run_request(void *ptr) {
#endif
    Job *job = ptr;
    if (job->owner->kind == INSTANCE) choose_adapter(job);
    else open_device(job);
    complete(job, job->result != NULL);
    return 0;
}
static void *start_request(Job *job) {
#ifdef _WIN32
    HANDLE thread = CreateThread(NULL, 0, run_request, job, 0, NULL);
    if (thread) { CloseHandle(thread); return job; }
#else
    pthread_t thread;
    if (!pthread_create(&thread, NULL, run_request, job)) {
        pthread_detach(thread);
        return job;
    }
#endif
    cgp_close_job(job);
    cgp_close_job(job);
    return fail("could not start GPU request thread");
}
void *cgp_request_adapter(void *instance, int32_t power, int32_t fallback) {
    Job *job = new_job(instance);
    if (!job) return NULL;
    job->power = power;
    job->fallback = fallback;
    return start_request(job);
}
void *cgp_request_device(void *adapter, uint32_t required, uint64_t max_buffer) {
    if (required & ~cgp_features(adapter)) return fail("requested feature not available on this adapter");
    if (max_buffer > cgp_limit(adapter, 0)) return fail("requested max_buffer_size exceeds adapter limits");
    Job *job = new_job(adapter);
    if (!job) return NULL;
    job->required = required;
    job->max_buffer = max_buffer;
    return start_request(job);
}
