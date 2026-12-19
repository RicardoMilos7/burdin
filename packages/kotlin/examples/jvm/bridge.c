#include <jni.h>
#include <stdint.h>
#include <stdlib.h>
#include "carrot_core.h"

typedef struct { uint8_t key; } session;

static void fail(JNIEnv *env, const char *type, const char *message) {
    jclass cls = (*env)->FindClass(env, type);
    if (cls != NULL) {
        (*env)->ThrowNew(env, cls, message);
        (*env)->DeleteLocalRef(env, cls);
    }
}

JNIEXPORT jlong JNICALL Java_demo_Native_open(JNIEnv *env, jclass cls, jint key) {
    (void)cls;
    if (key < 0 || key > UINT8_MAX) {
        fail(env, "java/lang/IllegalArgumentException", "Session key must be an unsigned byte");
        return 0;
    }
    session *s = malloc(sizeof(*s));
    if (s == NULL) {
        fail(env, "java/lang/OutOfMemoryError", "Could not allocate session");
        return 0;
    }
    s->key = (uint8_t)key;
    return (jlong)(intptr_t)s;
}

JNIEXPORT jbyteArray JNICALL Java_demo_Native_transform(JNIEnv *env, jclass cls, jlong token, jbyteArray bytes) {
    (void)cls;
    const session *s = (const session *)(intptr_t)token;
    if (s == NULL) {
        fail(env, "java/lang/IllegalStateException", "Session is closed");
        return NULL;
    }
    if (bytes == NULL) {
        fail(env, "java/lang/NullPointerException", "Payload must not be null");
        return NULL;
    }

    jsize n = (*env)->GetArrayLength(env, bytes);
    if (kotlin_validate_length((size_t)n) != 0) {
        fail(env, "demo/InvalidPayload", "A request may contain at most 1 MiB");
        return NULL;
    }
    if (n == 0) return (*env)->NewByteArray(env, 0);

    // Copy out of the Java heap rather than pinning it during Carrot work.
    jbyte *value = malloc((size_t)n);
    if (value == NULL) {
        fail(env, "java/lang/OutOfMemoryError", "Could not allocate payload buffer");
        return NULL;
    }
    (*env)->GetByteArrayRegion(env, bytes, 0, n, value);
    if ((*env)->ExceptionCheck(env)) {
        free(value);
        return NULL;
    }
    int32_t status = kotlin_transform_in_place((uint8_t *)value, (size_t)n, s->key);
    if (status != 0) {
        free(value);
        fail(env, "java/lang/IllegalStateException", "Carrot rejected the native payload buffer");
        return NULL;
    }
    jbyteArray result = (*env)->NewByteArray(env, n);
    if (result != NULL) {
        (*env)->SetByteArrayRegion(env, result, 0, n, value);
        if ((*env)->ExceptionCheck(env)) result = NULL;
    }
    free(value);
    return result;
}

JNIEXPORT void JNICALL Java_demo_Native_close(JNIEnv *env, jclass cls, jlong token) {
    (void)env; (void)cls;
    free((void *)(intptr_t)token);
}
