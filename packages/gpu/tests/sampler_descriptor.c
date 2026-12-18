// Test the private ABI and native descriptor mapping without a GPU.
#include <assert.h>
#include "../native/carrot_gpu.c"

int main(void) {
    WGPUSamplerDescriptor desc;
    uint32_t options[8] = {0, 1, 2, 0, 1, 0, 1, 0};
    assert(sampler_descriptor(options, 8, 1.0f, 4.0f, &desc));
    assert(desc.addressModeU == WGPUAddressMode_ClampToEdge);
    assert(desc.addressModeV == WGPUAddressMode_Repeat);
    assert(desc.addressModeW == WGPUAddressMode_MirrorRepeat);
    assert(desc.minFilter == WGPUFilterMode_Nearest);
    assert(desc.magFilter == WGPUFilterMode_Linear);
    assert(desc.mipmapFilter == WGPUMipmapFilterMode_Nearest);
    assert(desc.compare == WGPUCompareFunction_Undefined);
    assert(desc.lodMinClamp == 1.0f && desc.lodMaxClamp == 4.0f && desc.maxAnisotropy == 1);
    assert(!sampler_descriptor(options, 6, 0, 1, &desc));
    assert(!sampler_descriptor(options, 8, -1, 1, &desc));
    assert(!sampler_descriptor(options, 8, 2, 1, &desc));
    assert(!sampler_descriptor(options, 8, NAN, 1, &desc));
    assert(!sampler_descriptor(options, 8, 0, INFINITY, &desc));
    options[0] = 3;
    assert(!sampler_descriptor(options, 8, 0, 1, &desc));
    options[0] = 2;
    options[3] = 2;
    assert(!sampler_descriptor(options, 8, 0, 1, &desc));
    options[3] = 0;
    options[6] = 2;
    assert(!sampler_descriptor(options, 8, 0, 1, &desc));
    options[3] = options[5] = 1;
    assert(sampler_descriptor(options, 8, 0, 1, &desc));
    assert(desc.mipmapFilter == WGPUMipmapFilterMode_Linear && desc.maxAnisotropy == 2);
    options[7] = WGPUCompareFunction_Less;
    assert(sampler_descriptor(options, 8, 0, 1, &desc));
    assert(desc.compare == WGPUCompareFunction_Less);
    options[7] = WGPUCompareFunction_Always + 1;
    assert(!sampler_descriptor(options, 8, 0, 1, &desc));
    options[7] = WGPUCompareFunction_Undefined;
    options[6] = 17;
    assert(!sampler_descriptor(options, 8, 0, 1, &desc));
    return 0;
}
