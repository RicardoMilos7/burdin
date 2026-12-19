// Mock-only BC1 feature, descriptor and upload checks. No provider is loaded.
#include "../native/carrot_gpu.c"
#include <assert.h>

static unsigned char texture_token, view_token;
static unsigned creates, writes, texture_releases, view_releases;
static WGPUBool enabled;
static WGPUTextureDescriptor desc;
static WGPUTexelCopyTextureInfo dst;
static WGPUTexelCopyBufferLayout layout;
static WGPUExtent3D size;
static size_t bytes_written;

static WGPUBool has_feature(WGPUDevice device, WGPUFeatureName feature) {
    (void)device;
    assert(feature == WGPUFeatureName_TextureCompressionBC);
    return enabled;
}
static WGPUTexture new_texture(WGPUDevice device, const WGPUTextureDescriptor *value) {
    (void)device;
    ++creates;
    desc = *value;
    return (WGPUTexture)&texture_token;
}
static WGPUTextureView new_view(WGPUTexture texture, const WGPUTextureViewDescriptor *descriptor) {
    assert(texture == (WGPUTexture)&texture_token && !descriptor);
    return (WGPUTextureView)&view_token;
}
static void release_texture(WGPUTexture texture) {
    assert(texture == (WGPUTexture)&texture_token);
    ++texture_releases;
}
static void release_view(WGPUTextureView view) {
    assert(view == (WGPUTextureView)&view_token);
    ++view_releases;
}
static void write_blocks(WGPUQueue queue, const WGPUTexelCopyTextureInfo *to, const void *bytes,
                         size_t count, const WGPUTexelCopyBufferLayout *from, const WGPUExtent3D *extent) {
    (void)queue;
    assert(to->texture == (WGPUTexture)&texture_token && bytes);
    ++writes;
    dst = *to;
    layout = *from;
    size = *extent;
    bytes_written = count;
}

int main(void) {
    p.DeviceHasFeature = has_feature;
    p.DeviceCreateTexture = new_texture;
    p.TextureCreateView = new_view;
    p.TextureRelease = release_texture;
    p.TextureViewRelease = release_view;
    p.QueueWriteTexture = write_blocks;
    Context ctx = {0};
    ctx.refs = 1; // Keep the stack-owned context alive when the wrapped texture drops.
    ctx.limits.maxTextureDimension2D = 16;
    Object device = {.ctx = &ctx, .kind = DEVICE};
    assert(!cgp_bc1_mips(&device, 12, 8, 4) && !creates);
    assert(strstr(cgp_error(), "texture_compression_bc"));
    enabled = 1;
    assert(!cgp_bc1_mips(&device, 7, 5, 3) && !creates);
    assert(!cgp_bc1_mips(&device, 12, 0, 4) && !creates);
    assert(!cgp_bc1_mips(&device, 20, 8, 4) && !creates);
    assert(!cgp_bc1_mips(&device, 12, 8, 5) && !creates);
    assert(!cgp_bc1_mips(&device, 12, 8, 0) && !creates);

    Object *texture = cgp_bc1_mips(&device, 12, 8, 4);
    assert(texture && creates == 1);
    assert(desc.format == WGPUTextureFormat_BC1RGBAUnorm && desc.dimension == WGPUTextureDimension_2D);
    assert(desc.usage == (WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopyDst));
    assert(desc.size.width == 12 && desc.size.height == 8 && desc.size.depthOrArrayLayers == 1);
    assert(desc.mipLevelCount == 4 && desc.sampleCount == 1);
    assert(texture->width == 12 && texture->height == 8 && texture->flags == ALPHA_STRAIGHT);
    const uint8_t blocks[48] = {0}; // Repeated black endpoints with zero selectors.
    assert(!cgp_upload_bc1_mip(&device, texture, 4, blocks, 8) && !writes);
    assert(!cgp_upload_bc1_mip(&device, texture, 1, blocks, 15) && !writes);
    assert(!cgp_upload_bc1_mip(&device, texture, 1, blocks, 17) && !writes);
    Context other_ctx = {0};
    Object other_device = {.ctx = &other_ctx, .kind = DEVICE};
    assert(!cgp_upload_bc1_mip(&other_device, texture, 1, blocks, 16) && !writes);

    const uint32_t expected[4][4] = {{12, 8, 24, 2}, {8, 4, 16, 1}, {4, 4, 8, 1}, {4, 4, 8, 1}};
    for (uint32_t i = 0; i < 4; ++i) {
        const uint32_t *level = expected[i];
        const size_t count = (size_t)level[2] * level[3];
        assert(cgp_upload_bc1_mip(&device, texture, i, blocks, count));
        assert(writes == i + 1 && dst.mipLevel == i && bytes_written == count);
        assert(dst.aspect == WGPUTextureAspect_All);
        assert(!dst.origin.x && !dst.origin.y && !dst.origin.z && !layout.offset);
        assert(size.width == level[0] && size.height == level[1] && size.depthOrArrayLayers == 1);
        assert(layout.bytesPerRow == level[2] && layout.rowsPerImage == level[3]);
    }
    cgp_release(texture);
    assert(texture_releases == 1 && view_releases == 1 && ctx.refs == 1);
    return 0;
}
