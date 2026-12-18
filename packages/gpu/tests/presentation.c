// Exercise the presentation shader on a real attachment without a window
// server. Include the private implementation to keep this seam out of the ABI.
#include "../native/carrot_gpu.c"
#include <assert.h>

static void wait_job(Job *job) {
    assert(job);
    int status;
    do {
        status = cgp_check_job(job);
        if (!status) cgp_drive(job);
    } while (!status);
    if (status < 0) fprintf(stderr, "%s\n", cgp_error());
    assert(status > 0);
}

static Object *take(Job *job) {
    wait_job(job);
    Object *value = cgp_take(job);
    cgp_close_job(job);
    return value;
}

// Only replace acquisition. Other work, including bind group creation
// and real attachment rendering, still goes through the selected backend.
static WGPUSurfaceGetCurrentTextureStatus next_status;
static unsigned acquisitions;
static void inject_status(WGPUSurface surface, WGPUSurfaceTexture *frame) {
    (void)surface;
    frame->status = next_status;
    frame->texture = NULL;
    ++acquisitions;
}

static void check_skipped_frames(Object *device, Object *image, Object *out) {
    WGPUProcSurfaceGetCurrentTexture acquire = p.SurfaceGetCurrentTexture;
    p.SurfaceGetCurrentTexture = inject_status;
    acquisitions = 0;
    uint32_t width = out->width;
    out->width = 0;
    assert(cgp_present(out, device, image) == CGP_FRAME_SUSPENDED);
    out->width = width;
    assert(!acquisitions);
    next_status = (WGPUSurfaceGetCurrentTextureStatus)WGPUSurfaceGetCurrentTextureStatus_Occluded;
    assert(cgp_present(out, device, image) == CGP_FRAME_OCCLUDED);
    next_status = WGPUSurfaceGetCurrentTextureStatus_Timeout;
    assert(cgp_present(out, device, image) == CGP_FRAME_TIMED_OUT);
    next_status = WGPUSurfaceGetCurrentTextureStatus_Error;
    assert(!cgp_present(out, device, image));
    assert(strstr(cgp_error(), "surface frame unavailable"));
    assert(acquisitions == 3);
    p.SurfaceGetCurrentTexture = acquire;
}

static void check_blit(Object *device, WGPUTextureFormat format, WGPUCompositeAlphaMode alpha, uint32_t rgba) {
    Context *ctx = device->ctx;
    uint32_t target_usage = WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_TextureBinding;
    Object *image = cgp_texture_config(device, 3, 2, 0, target_usage, ALPHA_PREMULTIPLIED);
    Object *atlas = cgp_texture_config(device, 1, 1, 0, WGPUTextureUsage_TextureBinding, ALPHA_STRAIGHT);
    assert(image && atlas);
    assert(cgp_draw(device, image, atlas, NULL, 0, rgba, 1));
    WGPUTextureDescriptor desc = WGPU_TEXTURE_DESCRIPTOR_INIT;
    desc.dimension = WGPUTextureDimension_2D;
    desc.format = format;
    desc.usage = WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_CopySrc;
    desc.size = extent(image);
    Object *out = wrap(ctx, TEXTURE, p.DeviceCreateTexture(ctx->device, &desc));
    assert(out);
    out->format = desc.format;
    out->usage = desc.usage;
    out->flags = alpha == WGPUCompositeAlphaMode_Unpremultiplied ? ALPHA_STRAIGHT : ALPHA_PREMULTIPLIED;
    out->view = p.TextureCreateView(out->raw, NULL);
    out->width = image->width;
    out->height = image->height;
    out->blit = ui_pipeline(ctx, format, blit_shader, surface_blit_entry(format, alpha), NULL);
    if (!out->blit) fprintf(stderr, "%s\n", cgp_error());
    assert(out->blit);
    assert(bind_source(out, image));
    check_skipped_frames(device, image, out);
    assert(blit_to_view(out, out->view));
    Object *staging = cgp_download(device, out);
    assert(staging);
    Job *mapping = cgp_map(staging, 0);
    wait_job(mapping);
    cgp_close_job(mapping);
    uint8_t pixels[24];
    assert(cgp_unpack(staging, pixels, sizeof pixels));
    const uint8_t opacity = (uint8_t)rgba;
    const uint8_t expected[] = {opacity ? (uint8_t)(rgba >> 24) : 0, opacity ? (uint8_t)(rgba >> 16) : 0,
                                opacity ? (uint8_t)(rgba >> 8) : 0, opacity};
    for (size_t i = 0; i < sizeof pixels; ++i) assert(abs((int)pixels[i] - expected[i % 4]) <= 1);
    cgp_release(staging);
    cgp_release(out);
    cgp_release(atlas);
    cgp_release(image);
}

int main(int argc, char **argv) {
    Object *instance = cgp_instance(argc > 1 ? atoi(argv[1]) : 0, 1);
    assert(instance);
    Object *adapter = take(cgp_request_adapter(instance, 0, 0));
    Object *device = take(cgp_request_device(adapter, 0, 0));
    check_blit(device, WGPUTextureFormat_BGRA8Unorm, WGPUCompositeAlphaMode_Opaque, 0x2781e0ff);
    check_blit(device, WGPUTextureFormat_BGRA8UnormSrgb, WGPUCompositeAlphaMode_Opaque, 0x2781e0ff);
    check_blit(device, WGPUTextureFormat_RGBA8Unorm, WGPUCompositeAlphaMode_Unpremultiplied, 0x4080c080);
    check_blit(device, WGPUTextureFormat_RGBA8UnormSrgb, WGPUCompositeAlphaMode_Unpremultiplied, 0x4080c080);
    check_blit(device, WGPUTextureFormat_BGRA8UnormSrgb, WGPUCompositeAlphaMode_Unpremultiplied, 0x4080c000);
    printf("GPU offscreen presentation (BGRA/sRGB and straight alpha): %s\n", cgp_name(device));
    // Inject the provider callback, not a physical GPU reset. The original
    // reason survives repeated polls, and no new resources can be created.
    Context *ctx = device->ctx;
    on_lost(&ctx->device, WGPUDeviceLostReason_Destroyed, str_view("test device lost", 16), ctx, NULL);
    assert(!cgp_health(device));
    assert(!strcmp(cgp_lost(device), "test device lost"));
    assert(!cgp_texture_config(device, 2, 2, 0, WGPUTextureUsage_RenderAttachment, ALPHA_PREMULTIPLIED));
    assert(!cgp_encoder(device));
    assert(!strcmp(cgp_error(), "test device lost"));
    cgp_release(device);
    cgp_release(adapter);
    cgp_release(instance);
    return 0;
}
