// Surface configuration control flow without a native window, GPU or provider.
#include "../native/carrot_gpu.c"
#include <assert.h>

static unsigned queries, released, configured, suspended, acquisition_count;
static int supports_mailbox = 1;
static WGPUSurfaceConfiguration last;
static uint32_t last_latency;

static WGPUStatus fake_caps(WGPUSurface surface, WGPUAdapter adapter, WGPUSurfaceCapabilities *out) {
    (void)surface; (void)adapter;
    ++queries;
    WGPUTextureFormat *formats = malloc(3 * sizeof(*formats));
    WGPUPresentMode *modes = malloc(3 * sizeof(*modes));
    WGPUCompositeAlphaMode *alpha = malloc(2 * sizeof(*alpha));
    assert(formats && modes && alpha);
    formats[0] = WGPUTextureFormat_RGBA16Float;
    formats[1] = WGPUTextureFormat_RGBA8UnormSrgb;
    formats[2] = WGPUTextureFormat_BGRA8Unorm;
    modes[0] = WGPUPresentMode_Immediate;
    modes[1] = WGPUPresentMode_Fifo;
    modes[2] = WGPUPresentMode_Mailbox;
    alpha[0] = WGPUCompositeAlphaMode_Premultiplied;
    alpha[1] = WGPUCompositeAlphaMode_Opaque;
    out->usages = WGPUTextureUsage_RenderAttachment;
    out->formats = formats; out->formatCount = 3;
    out->presentModes = modes; out->presentModeCount = supports_mailbox ? 3 : 2;
    out->alphaModes = alpha; out->alphaModeCount = 2;
    return WGPUStatus_Success;
}
static void free_caps(WGPUSurfaceCapabilities caps) {
    ++released;
    free((void *)caps.formats);
    free((void *)caps.presentModes);
    free((void *)caps.alphaModes);
}
static void configure_surface(WGPUSurface surface, const WGPUSurfaceConfiguration *value) {
    (void)surface;
    ++configured;
    last = *value;
    last_latency = 0;
    if (value->nextInChain) {
        const WGPUSurfaceConfigurationExtras *extra = (const void *)value->nextInChain;
        assert(extra->chain.sType == (WGPUSType)WGPUSType_SurfaceConfigurationExtras);
        last_latency = extra->desiredMaximumFrameLatency;
    }
    last.nextInChain = NULL;
}
static void unconfigure_surface(WGPUSurface surface) { (void)surface; ++suspended; }
static void recover_once(WGPUSurface surface, WGPUSurfaceTexture *result) {
    (void)surface;
    ++acquisition_count;
    result->texture = NULL;
    result->status = acquisition_count == 1 ? WGPUSurfaceGetCurrentTextureStatus_Outdated : WGPUSurfaceGetCurrentTextureStatus_Timeout;
}

int main(void) {
    p.SurfaceGetCapabilities = fake_caps;
    p.SurfaceCapabilitiesFreeMembers = free_caps;
    p.SurfaceConfigure = configure_surface;
    p.SurfaceUnconfigure = unconfigure_surface;
    p.SurfaceGetCurrentTexture = recover_once;
    Context ctx = {0};
    ctx.limits.maxTextureDimension2D = 500;
    SurfaceState state = {0};
    static unsigned char pipeline;
    Object surface = {.ctx = &ctx, .surface_state = &state, .format = WGPUTextureFormat_BGRA8Unorm,
                      .blit = (WGPURenderPipeline)&pipeline};
    uint32_t caps[4] = {0}, selected[6] = {0};
    assert(cgp_surface_caps(&surface, caps, COUNT(caps)) && queries == 1 && released == 1);
    assert(caps[0] == ((1u << 1) | (1u << 4)));
    assert(caps[1] == ((1u << WGPUPresentMode_Fifo) | (1u << WGPUPresentMode_Immediate) | (1u << WGPUPresentMode_Mailbox)));
    assert(caps[2] == ((1u << WGPUCompositeAlphaMode_Opaque) | (1u << WGPUCompositeAlphaMode_Premultiplied)));
    assert(caps[3] && cgp_surface_settings(&surface, selected, COUNT(selected)) == 2);
    assert(configure(&surface, 120, 80));
    assert(last.format == WGPUTextureFormat_BGRA8Unorm && last.presentMode == WGPUPresentMode_Fifo);
    assert(last.alphaMode == WGPUCompositeAlphaMode_Opaque && !last_latency);

    // Check an explicit policy through suspension, restoration and recovery.
    state.requested = (SurfaceOptions){1, WGPUPresentMode_Mailbox, WGPUCompositeAlphaMode_Premultiplied, 3};
    assert(configure(&surface, 0, 0) && suspended == 1 && configured == 1);
    assert(configure(&surface, 0, 0) && suspended == 1);
    assert(cgp_surface_settings(&surface, selected, COUNT(selected)) == 2);
    assert(cgp_surface_caps(&surface, caps, COUNT(caps)));
    assert(configure(&surface, 100, 94));
    assert(last.presentMode == WGPUPresentMode_Mailbox && last.alphaMode == WGPUCompositeAlphaMode_Premultiplied);
    assert(last.width == 100 && last.height == 94 && last_latency == 3);
    assert(cgp_surface_settings(&surface, selected, COUNT(selected)) == 1);
    assert(selected[0] == 100 && selected[1] == 94 && selected[2] == 1 && selected[3] == WGPUPresentMode_Mailbox);
    assert(selected[4] == WGPUCompositeAlphaMode_Premultiplied && selected[5] == 3);

    static unsigned char group;
    surface.source = (WGPUBindGroup)&group;
    surface.source_id = 0;
    Object device = {.ctx = &ctx};
    Object image = {.ctx = &ctx, .format = WGPUTextureFormat_RGBA8Unorm, .width = 100, .height = 94,
                    .flags = ALPHA_PREMULTIPLIED, .usage = WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_TextureBinding};
    assert(cgp_present(&surface, &device, &image) == CGP_FRAME_TIMED_OUT);
    assert(acquisition_count == 2 && configured == 3 && last.presentMode == WGPUPresentMode_Mailbox && last_latency == 3);

    supports_mailbox = 0;
    assert(!configure(&surface, 90, 90) && configured == 3 && surface.width == 100);
    assert(strstr(cgp_error(), "present mode"));
    state.requested.present = WGPUPresentMode_Fifo;
    state.requested.format = 2;
    assert(!configure(&surface, 90, 90) && configured == 3 && strstr(cgp_error(), "format"));
    state.requested.format = 1;
    state.requested.alpha = WGPUCompositeAlphaMode_Unpremultiplied;
    assert(!configure(&surface, 90, 90) && configured == 3 && strstr(cgp_error(), "alpha mode"));
    assert(queries == released);
    puts("surface settings: copied capabilities, exact policies and recovery passed (mock provider)");
    return 0;
}
