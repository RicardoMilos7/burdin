// Private scalar ABI. The Carrot caller validates views; no borrowed memory is
// retained across the call. Only unsafe raw_handle() bypasses these wrappers.
#ifndef CARROT_GPU_H
#define CARROT_GPU_H
#include <stddef.h>
#include <stdint.h>

const char *cgp_error(void);
void cgp_release(void *object);
void *cgp_raw(void *object);
size_t cgp_id(void *object);

void *cgp_instance(int32_t backend, int32_t debug);
void *cgp_enumerate(void *instance);
size_t cgp_adapter_count(void *list);
void *cgp_adapter_take(void *list, size_t index);
void *cgp_request_adapter(void *instance, int32_t power, int32_t fallback);
void *cgp_request_device(void *adapter, uint32_t features, uint64_t max_buffer_size);
int32_t cgp_check_job(void *job);
void cgp_drive(void *job);
void *cgp_take(void *job);
void cgp_close_job(void *job);

int32_t cgp_backend(void *object);
int32_t cgp_software(void *object);
const char *cgp_name(void *object);
uint32_t cgp_features(void *object);
uint64_t cgp_limit(void *object, uint32_t field);
int32_t cgp_resource_limits(void *object, uint64_t *out, size_t count);
void *cgp_queue(void *device);
int32_t cgp_health(void *device);

void *cgp_texture_config(void *device, uint32_t width, uint32_t height, uint32_t format,
                         uint32_t usage, uint32_t alpha);
void *cgp_multisampled_color(void *device, uint32_t width, uint32_t height, uint32_t format, uint32_t alpha);
void *cgp_texture_mips(void *device, uint32_t width, uint32_t height, uint32_t levels, uint32_t alpha);
void *cgp_r8_mask(void *device, uint32_t width, uint32_t height, const uint8_t *bytes, size_t count);
int32_t cgp_upload_r8_mask(void *device, void *texture, const uint8_t *bytes, size_t count);
void *cgp_rg8_texture(void *device, uint32_t width, uint32_t height, const uint8_t *bytes, size_t count);
int32_t cgp_upload_rg8_texture(void *device, void *texture, const uint8_t *bytes, size_t count);
void *cgp_bc1_mips(void *device, uint32_t width, uint32_t height, uint32_t levels);
void *cgp_view(void *texture);
void *cgp_sampler(void *device, int32_t linear);
void *cgp_sampler_config(void *device, const uint32_t *options, size_t count, float lod_min, float lod_max);
int32_t cgp_upload(void *device, void *texture, const uint8_t *bytes, size_t count);
int32_t cgp_upload_mip(void *device, void *texture, uint32_t level, const uint8_t *bytes, size_t count);
int32_t cgp_upload_bc1_mip(void *device, void *texture, uint32_t level, const uint8_t *bytes, size_t count);
int32_t cgp_upload_region(void *device, void *texture, uint32_t x, uint32_t y, uint32_t width,
                          uint32_t height, const uint8_t *bytes, size_t count, uint32_t stride);
void *cgp_download(void *device, void *texture);
int32_t cgp_unpack(void *staging, uint8_t *bytes, size_t count);
void *cgp_map(void *buffer, int32_t write);
const uint8_t *cgp_mapped(void *buffer);
int32_t cgp_unmap(void *buffer);
void *cgp_submitted(void *queue);
int32_t cgp_draw(void *device, void *target, void *atlas, const void *instances,
                 size_t count, uint32_t background, int32_t clear);
int32_t cgp_draw_filtered(void *device, void *target, void *atlas, const void *instances, size_t count,
                          uint32_t background, int32_t clear, uint32_t filter);
int32_t cgp_paint_regions_filtered(void *device, void *target, void *const *atlases, size_t atlas_count,
                                   const void *runs, size_t run_count, const void *instances, size_t count,
                                   uint32_t background, int32_t clear, const void *regions, size_t region_count,
                                   uint32_t filter);
int32_t cgp_paint_regions_blended(void *device, void *target, void *const *atlases, size_t atlas_count,
                                  const void *runs, size_t run_count, const void *instances, size_t count,
                                  uint32_t background, int32_t clear, const void *regions, size_t region_count,
                                  uint32_t filter, uint32_t blend);
int32_t cgp_paint_regions(void *device, void *target, void *const *atlases, size_t atlas_count,
                          const void *runs, size_t run_count, const void *instances, size_t count,
                          uint32_t background, int32_t clear, const void *regions, size_t region_count);

void *cgp_surface(void *device, int32_t platform, uint64_t display, uint64_t window,
                  uint32_t width, uint32_t height);
void *cgp_surface_with(void *device, int32_t platform, uint64_t display, uint64_t window,
                       uint32_t width, uint32_t height, const uint32_t *requested, size_t count);
int32_t cgp_surface_caps(void *surface, uint32_t *values, size_t count);
int32_t cgp_surface_settings(void *surface, uint32_t *values, size_t count);
int32_t cgp_resize(void *surface, void *device, uint32_t width, uint32_t height);
int32_t cgp_present(void *surface, void *device, void *target);

void *cgp_buffer(void *device, uint64_t size, uint32_t usage);
int32_t cgp_write(void *queue, void *buffer, uint64_t offset, const void *data, size_t count);
int32_t cgp_write_map(void *buffer, uint64_t offset, const uint8_t *data, size_t count);
void *cgp_encoder(void *device);
int32_t cgp_clear_buffer(void *encoder, void *buffer, uint64_t offset, uint64_t size);
int32_t cgp_copy_buffer(void *encoder, void *src, uint64_t src_offset,
                        void *dst, uint64_t dst_offset, uint64_t count);
int32_t cgp_copy_pixels(void *encoder, void *texture, void *buffer, uint64_t offset, int32_t upload);
int32_t cgp_copy_texture(void *encoder, void *src, void *dst);
void *cgp_finish(void *encoder);
int32_t cgp_submit(void *queue, void *commands);

int32_t cgp_push_scope(void *device);
int32_t cgp_pop_scope(void *device);
const char *cgp_lost(void *device);
float cgp_timestamp_period(void *raw_queue);
float cgp_queue_timestamp_period(void *queue);
void *cgp_timestamp_queries(void *device, uint32_t count);
int32_t cgp_resolve_timestamps(void *encoder, void *query_set, uint32_t first, uint32_t count,
                               void *destination, uint64_t offset);
void *cgp_compute_pass_timed(void *encoder, void *queries, uint32_t first, uint32_t last);
void *cgp_render_pass_timed(void *encoder, void *color, uint32_t clear,
                            void *queries, uint32_t first, uint32_t last);
void *cgp_shader(void *device, const uint8_t *source, size_t count);
void *cgp_layout(void *device, const void *bindings, size_t count);
void *cgp_pipeline_layout(void *device, void *const *layouts, size_t count);
void *cgp_bindings(void *layout);
int32_t cgp_bind(void *builder, uint32_t binding, void *resource, uint64_t offset, uint64_t size);
int32_t cgp_bind_storage_texture(void *builder, uint32_t binding, void *view);
void *cgp_bind_group(void *builder);
void *cgp_compute_pipeline(void *device, void *shader, const uint8_t *entry, size_t count, void *layout);
void *cgp_pipeline_group(void *pipeline, uint32_t index);
void *cgp_compute_pass(void *encoder);
int32_t cgp_pipeline(void *pass, void *pipeline);
int32_t cgp_group(void *pass, uint32_t index, void *group);
int32_t cgp_group_offsets(void *pass, uint32_t index, void *group, const uint32_t *offsets, size_t count);
int32_t cgp_dispatch(void *pass, uint32_t x, uint32_t y, uint32_t z);
int32_t cgp_indirect(void *pass, void *buffer, uint64_t offset, int32_t indexed);
int32_t cgp_end(void *pass);

void *cgp_render_pipeline(void *device, void *shader, void *layout, const uint8_t *vertex,
                          size_t vertex_len, const uint8_t *fragment, size_t fragment_len,
                          const void *options, const void *attributes, size_t count);
void *cgp_render_pipeline_bias(void *device, void *shader, const uint8_t *vertex,
                               size_t vertex_len, const uint8_t *fragment, size_t fragment_len,
                               const void *options, const void *attributes, size_t count,
                               uint32_t depth_only, int32_t constant, float slope_scale);
void *cgp_render_pipeline_multisampled(void *device, void *shader, void *layout, const uint8_t *vertex,
                                      size_t vertex_len, const uint8_t *fragment, size_t fragment_len,
                                      const void *options, const void *attributes, size_t count);
void *cgp_render_pipeline_multisampled_options(void *device, void *shader, void *layout, const uint8_t *vertex,
                                              size_t vertex_len, const uint8_t *fragment, size_t fragment_len,
                                              const void *options, const void *attributes, size_t count,
                                              uint32_t alpha_to_coverage);
void *cgp_render_pipeline_streams(void *device, void *shader, void *layout, const uint8_t *vertex,
                                  size_t vertex_len, const uint8_t *fragment, size_t fragment_len,
                                  const void *options, const void *attributes, size_t count,
                                  const void *streams, size_t slots);
void *cgp_render_pipeline_color(void *device, void *shader, void *layout, const uint8_t *vertex,
                                size_t vertex_len, const uint8_t *fragment, size_t fragment_len,
                                const void *options, const void *attributes, size_t count,
                                const void *streams, size_t slots, const void *color);
void *cgp_render_pipeline_depth(void *device, void *shader, void *layout, const uint8_t *vertex,
                                size_t vertex_len, const void *options, const void *attributes,
                                size_t count, const void *streams, size_t slots);
void *cgp_render_pass_depth_only(void *encoder, void *depth, float clear, uint32_t load, uint32_t discard);
void *cgp_render_pass(void *encoder, void *color, void *depth, uint32_t clear,
                      float depth_clear, uint32_t stencil_clear, int32_t load);
void *cgp_render_pass_resolve(void *encoder, void *color, void *resolve, uint32_t clear);
int32_t cgp_vertex(void *pass, void *buffer, uint64_t offset, uint64_t size);
int32_t cgp_vertex_slot(void *pass, uint32_t slot, void *buffer, uint64_t offset, uint64_t size);
int32_t cgp_index(void *pass, void *buffer, int32_t wide, uint64_t offset, uint64_t size);
int32_t cgp_scissor(void *pass, uint32_t x, uint32_t y, uint32_t width, uint32_t height);
int32_t cgp_viewport(void *pass, float x, float y, float width, float height, float near_value, float far_value);
int32_t cgp_blend_constant(void *pass, double red, double green, double blue, double alpha);
int32_t cgp_stencil(void *pass, uint32_t value);
int32_t cgp_vertices(void *pass, uint32_t count, uint32_t instances, uint32_t first,
                     uint32_t first_instance, int32_t base, int32_t indexed);

#endif
