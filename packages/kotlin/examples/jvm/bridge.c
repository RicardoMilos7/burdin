#include <jni.h>
#include <stdint.h>
#include <stdlib.h>
#include "carrot_core.h"

typedef struct { uint8_t key; } session;

static void fail(JNIEnv *env, const char *type, const char *message) {
    jclass cls = (*env)->FindClass(env, type);
    if (cls != NULL) (*env)->ThrowNew(env, cls, message);
}

JNIEXPORT jlong JNICALL Java_demo_Native_open(JNIEnv *env, jclass cls, jint key) {
    (void)cls;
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
    jsize n = (*env)->GetArrayLength(env, bytes);
    if (kotlin_validate_length((size_t)n) != 0) {
        fail(env, "demo/InvalidPayload", "A request may contain at most 4096 bytes");
        return NULL;
    }
    jbyte value[4096];
    if (n > 0) (*env)->GetByteArrayRegion(env, bytes, 0, n, value);
    if ((*env)->ExceptionCheck(env)) return NULL;
    for (jsize i = 0; i < n; ++i) value[i] = (jbyte)kotlin_transform_byte((uint8_t)value[i], s->key);
    jbyteArray result = (*env)->NewByteArray(env, n);
    if (result != NULL && n > 0) (*env)->SetByteArrayRegion(env, result, 0, n, value);
    return result;
}

JNIEXPORT void JNICALL Java_demo_Native_close(JNIEnv *env, jclass cls, jlong token) {
    (void)env; (void)cls;
    free((void *)(intptr_t)token);
}
