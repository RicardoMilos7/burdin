#define NAPI_VERSION 6
#include <node_api.h>
#include <stddef.h>
#include <stdint.h>
#include <math.h>

extern int32_t carrot_js_transform(const uint8_t *, uint8_t *, size_t, uint8_t);

static napi_value transform(napi_env env, napi_callback_info info) {
    napi_value args[3], out;
    size_t argc = 3, len = 0;
    bool is_buffer = false;
    double key;
    void *src = NULL, *dest = NULL;
    if (napi_get_cb_info(env, info, &argc, args, NULL, NULL) != napi_ok ||
        argc != 2 || napi_is_buffer(env, args[0], &is_buffer) != napi_ok || !is_buffer ||
        napi_get_value_double(env, args[1], &key) != napi_ok) {
        napi_throw_type_error(env, "ERR_CARROT_ARGUMENT", "Expected a Buffer and byte key");
        return NULL;
    }
    if (!isfinite(key) || key < 0 || key > 255 || key != (uint8_t)key ||
        napi_get_buffer_info(env, args[0], &src, &len) != napi_ok || len > 1048576) {
        napi_throw_range_error(env, "ERR_CARROT_ARGUMENT", "Buffer or byte key out of range");
        return NULL;
    }
    if (napi_create_buffer(env, len, &dest, &out) != napi_ok) {
        napi_throw_error(env, "ERR_CARROT_MEMORY", "Could not allocate output buffer");
        return NULL;
    }
    if (carrot_js_transform(src, dest, len, (uint8_t)key) != 0) {
        napi_throw_range_error(env, "ERR_CARROT_TRANSFORM", "Carrot rejected the transform");
        return NULL;
    }
    return out;
}

NAPI_MODULE_INIT() {
    napi_value fn;
    if (napi_create_function(env, "transform", NAPI_AUTO_LENGTH, transform, NULL, &fn) != napi_ok ||
        napi_set_named_property(env, exports, "transform", fn) != napi_ok) {
        napi_throw_error(env, "ERR_CARROT_INIT", "Could not register the addon");
        return NULL;
    }
    return exports;
}
