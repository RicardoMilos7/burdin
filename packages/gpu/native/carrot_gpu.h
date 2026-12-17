// Private scalar ABI. The Carrot caller validates views; no borrowed memory is
// retained across the call. Only unsafe raw_handle() bypasses these wrappers.
#ifndef CARROT_GPU_H
#define CARROT_GPU_H
#include <stddef.h>
#include <stdint.h>

const char *cgp_error(void);
void cgp_release(void *object);
void *cgp_raw(void *object);

void *cgp_instance(int32_t backend, int32_t debug);
void *cgp_request_adapter(void *instance, int32_t power, int32_t fallback);
void *cgp_request_device(void *adapter, uint32_t features, uint64_t max_buffer_size);
int32_t cgp_poll(void *job);
void *cgp_take(void *job);
void cgp_close_job(void *job);

int32_t cgp_backend(void *object);
int32_t cgp_software(void *object);
const char *cgp_name(void *object);
uint32_t cgp_features(void *object);
uint64_t cgp_limit(void *object, uint32_t field);
void *cgp_queue(void *device);
int32_t cgp_health(void *device);

#endif
