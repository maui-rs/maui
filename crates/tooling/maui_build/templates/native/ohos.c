#include <napi/native_api.h>
#include <native_window/external_window.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>

extern void maui_take_plugin_buffer(uint32_t, void *, void (*)(void *, const uint8_t *, size_t));
extern void maui_reply_plugin_buffer(uint32_t, const uint8_t *, size_t);
typedef struct { napi_env env; napi_value result; } PluginBuffer;

static void copy_plugin_buffer(void *ctx, const uint8_t *data, size_t len) {
    PluginBuffer *buffer=ctx;
    void *dst = NULL;
    if (napi_create_arraybuffer(buffer->env,len,&dst,&buffer->result)==napi_ok && len)
        memcpy(dst,data,len);
}

static napi_value take_plugin_buffer(napi_env env, napi_callback_info info) {
    napi_value arg;
    size_t count=1;
    uint32_t id;
    PluginBuffer buffer={env,NULL};
    if (napi_get_cb_info(env,info,&count,&arg,NULL,NULL)==napi_ok && count==1 &&
        napi_get_value_uint32(env,arg,&id)==napi_ok)
        maui_take_plugin_buffer(id,&buffer,copy_plugin_buffer);
    if (!buffer.result) napi_throw_error(env,NULL,"Expired plugin buffer");
    return buffer.result;
}

static napi_value reply_plugin_buffer(napi_env env, napi_callback_info info) {
    napi_value args[2], result;
    size_t count=2,len;
    uint32_t id;
    void *src;
    if (napi_get_cb_info(env,info,&count,args,NULL,NULL)==napi_ok && count==2 &&
        napi_get_value_uint32(env,args[0],&id)==napi_ok &&
        napi_get_arraybuffer_info(env,args[1],&src,&len)==napi_ok)
        maui_reply_plugin_buffer(id,src,len);
    else napi_throw_error(env,NULL,"Expected a plugin ArrayBuffer");
    napi_get_undefined(env,&result);
    return result;
}
#include <stdbool.h>
#include <errno.h>
#include <pthread.h>
#include <time.h>

extern const char *maui_host(const char *, size_t, size_t *);
static pthread_mutex_t wake_lock = PTHREAD_MUTEX_INITIALIZER;
static napi_threadsafe_function wake_ui;
static napi_env wake_env;

// Called from Rust timer/worker threads. A full queue means a wake is pending.
void maui_host_wake(void) {
    pthread_mutex_lock(&wake_lock);
    if (wake_ui) napi_call_threadsafe_function(wake_ui, NULL, napi_tsfn_nonblocking);
    pthread_mutex_unlock(&wake_lock);
}
static void release_wake(void *env) {
    pthread_mutex_lock(&wake_lock);
    if (wake_env == env) {
        napi_threadsafe_function old = wake_ui;
        wake_ui = NULL;
        wake_env = NULL;
        if (old) napi_release_threadsafe_function(old, napi_tsfn_abort);
    }
    pthread_mutex_unlock(&wake_lock);
}

static napi_value register_wake(napi_env env, napi_callback_info info) {
    napi_value arg, label;
    size_t n = 1;
    napi_threadsafe_function next;
    if (napi_get_cb_info(env,info,&n,&arg,NULL,NULL)!=napi_ok || n!=1 ||
        napi_create_string_utf8(env,"MAUI frame",NAPI_AUTO_LENGTH,&label)!=napi_ok ||
        napi_create_threadsafe_function(env,arg,NULL,label,1,1,NULL,NULL,NULL,NULL,&next)!=napi_ok) {
        napi_throw_error(env,NULL,"Cannot wake the MAUI foreground queue");
        return NULL;
    }
    napi_unref_threadsafe_function(env,next);
    pthread_mutex_lock(&wake_lock);
    napi_threadsafe_function old = wake_ui;
    wake_ui = next;
    wake_env = env;
    pthread_mutex_unlock(&wake_lock);
    if (old) napi_release_threadsafe_function(old,napi_tsfn_abort);
    return NULL;
}

static napi_value host(napi_env env, napi_callback_info info) {
    napi_value arg, result;
    size_t n = 1, len = 0;
    if (napi_get_cb_info(env,info,&n,&arg,NULL,NULL)!=napi_ok) return NULL;
    if (n) {
        if (napi_get_value_string_utf8(env,arg,NULL,0,&len)!=napi_ok || len==SIZE_MAX) return NULL;
        char *data=malloc(len+1);
        if (!data) return NULL;
        if (napi_get_value_string_utf8(env,arg,data,len+1,&len)==napi_ok) maui_host(data,len,NULL);
        free(data);
        return NULL;
    }
    const char *data=maui_host(NULL,0,&len);
    if (!data || napi_create_string_utf8(env,data,len,&result)!=napi_ok) return NULL;
    return result;
}


extern bool maui_connect(OHNativeWindow *, int32_t, int32_t, float);
extern int32_t maui_frame(void);
extern const char *maui_clipboard_text(size_t *);
extern void maui_clipboard_result(int32_t, int32_t, const char *, size_t);
extern void maui_crown(float delta);
extern void maui_pointer(int32_t, int32_t, float, float, uint32_t, float, float);
extern void maui_key(bool, uint32_t, uint32_t, uint32_t);
extern void maui_reset_input(void);
extern bool maui_should_close(void);
static napi_value should_close(napi_env env, napi_callback_info info) {
    (void)info;
    napi_value result;
    napi_get_boolean(env, maui_should_close(), &result);
    return result;
}
extern void maui_lifecycle(int32_t);
extern void maui_touch(int32_t, int32_t, float, float, int64_t);

static napi_value connect_surface(napi_env env, napi_callback_info info) {
    napi_value args[4], result;
    size_t n = 4, len = 0;
    char text[24];
    int32_t w, h;
    double scale;
    bool ok = false;
    if (napi_get_cb_info(env, info, &n, args, NULL, NULL) == napi_ok && n == 4 &&
        napi_get_value_string_utf8(env,args[0],text,sizeof(text),&len) == napi_ok && len > 0 && len <= 20 &&
        napi_get_value_int32(env,args[1],&w) == napi_ok &&
        napi_get_value_int32(env,args[2],&h) == napi_ok &&
        napi_get_value_double(env,args[3],&scale) == napi_ok) {
        char *end = NULL;
        errno = 0;
        uint64_t id = strtoull(text, &end, 10);
        OHNativeWindow *window = NULL;
        if (!errno && end == text + len && text[0] >= '0' && text[0] <= '9' &&
            OH_NativeWindow_CreateNativeWindowFromSurfaceId(id, &window) == 0 && window) {
            ok = maui_connect(window,w,h,(float)scale);
            OH_NativeWindow_DestroyNativeWindow(window);
        }
    }
    return napi_get_boolean(env,ok,&result) == napi_ok ? result : NULL;
}
static napi_value frame(napi_env env, napi_callback_info info) {
    (void)info;
    napi_value result;
    napi_create_int32(env, maui_frame(), &result);
    return result;
}
static napi_value clipboard_text(napi_env env, napi_callback_info info) {
    (void)info;
    size_t len = 0;
    const char *data = maui_clipboard_text(&len);
    napi_value result;
    if (!data || napi_create_string_utf8(env, data, len, &result) != napi_ok) return NULL;
    return result;
}
static napi_value clipboard_result(napi_env env, napi_callback_info info) {
    napi_value args[3];
    size_t count = 3;
    int32_t id, status;
    if (napi_get_cb_info(env, info, &count, args, NULL, NULL) != napi_ok || count < 2 ||
        napi_get_value_int32(env, args[0], &id) != napi_ok ||
        napi_get_value_int32(env, args[1], &status) != napi_ok) return NULL;

    size_t len = 0;
    char *data = NULL;
    if (count == 3 && status == 0) {
        if (napi_get_value_string_utf8(env, args[2], NULL, 0, &len) != napi_ok ||
            len == SIZE_MAX || !(data = malloc(len + 1)) ||
            napi_get_value_string_utf8(env, args[2], data, len + 1, &len) != napi_ok) {
            free(data);
            maui_clipboard_result(id, 4, NULL, 0);
            return NULL;
        }
    }
    maui_clipboard_result(id, status, data, len);
    free(data);
    return NULL;
}
static napi_value touch(napi_env env, napi_callback_info info) {
    napi_value args[5];
    size_t n = 5;
    int32_t action, id;
    double x, y, timestamp;
    if (napi_get_cb_info(env,info,&n,args,NULL,NULL)==napi_ok && n==5 &&
        napi_get_value_int32(env,args[0],&action)==napi_ok &&
        napi_get_value_int32(env,args[1],&id)==napi_ok &&
        napi_get_value_double(env,args[2],&x)==napi_ok &&
        napi_get_value_double(env,args[3],&y)==napi_ok &&
        napi_get_value_double(env,args[4],&timestamp)==napi_ok) {
        struct timespec now;
        int64_t age_ms = 0;
        if (timestamp > 0 && clock_gettime(CLOCK_MONOTONIC, &now) == 0) {
            double elapsed = (now.tv_sec * 1e9 + now.tv_nsec - timestamp) / 1e6;
            if (elapsed > 0 && elapsed < 60000) age_ms = (int64_t)elapsed;
        }
        maui_touch(action,id,(float)x,(float)y,age_ms);
    }
    return NULL;
}
static napi_value pointer(napi_env env, napi_callback_info info) {
    napi_value args[7];
    size_t n = 7;
    int32_t action, button;
    uint32_t flags;
    double x, y, dx, dy;
    if (napi_get_cb_info(env,info,&n,args,NULL,NULL)==napi_ok && n==7 &&
        napi_get_value_int32(env,args[0],&action)==napi_ok &&
        napi_get_value_int32(env,args[1],&button)==napi_ok &&
        napi_get_value_double(env,args[2],&x)==napi_ok &&
        napi_get_value_double(env,args[3],&y)==napi_ok &&
        napi_get_value_uint32(env,args[4],&flags)==napi_ok &&
        napi_get_value_double(env,args[5],&dx)==napi_ok &&
        napi_get_value_double(env,args[6],&dy)==napi_ok) {
        maui_pointer(action,button,(float)x,(float)y,flags,(float)dx,(float)dy);
    }
    return NULL;
}
static napi_value key(napi_env env, napi_callback_info info) {
    napi_value args[4];
    size_t n = 4;
    bool down;
    uint32_t code, unicode, flags;
    if (napi_get_cb_info(env,info,&n,args,NULL,NULL)==napi_ok && n==4 &&
        napi_get_value_bool(env,args[0],&down)==napi_ok &&
        napi_get_value_uint32(env,args[1],&code)==napi_ok &&
        napi_get_value_uint32(env,args[2],&unicode)==napi_ok &&
        napi_get_value_uint32(env,args[3],&flags)==napi_ok) {
        maui_key(down,code,unicode,flags);
    }
    return NULL;
}
static napi_value reset_input(napi_env env, napi_callback_info info) {
    (void)env;
    (void)info;
    maui_reset_input();
    return NULL;
}
static napi_value crown(napi_env env, napi_callback_info info) {
    napi_value arg;
    size_t n = 1;
    double delta;
    if (napi_get_cb_info(env,info,&n,&arg,NULL,NULL)==napi_ok && n==1 &&
        napi_get_value_double(env,arg,&delta)==napi_ok) maui_crown((float)delta);
    return NULL;
}
static napi_value lifecycle(napi_env env, napi_callback_info info) {
    napi_value arg;
    size_t n = 1;
    int32_t event;
    if (napi_get_cb_info(env,info,&n,&arg,NULL,NULL)==napi_ok && n==1 &&
        napi_get_value_int32(env,arg,&event)==napi_ok) maui_lifecycle(event);
    return NULL;
}
static napi_value init(napi_env env, napi_value exports) {
    napi_add_env_cleanup_hook(env,release_wake,env);
    napi_property_descriptor props[] = {
        {.utf8name="takePluginBuffer", .method=take_plugin_buffer},
        {.utf8name="replyPluginBuffer", .method=reply_plugin_buffer},
        {.utf8name="registerWake", .method=register_wake},
        {.utf8name="host", .method=host},
        {.utf8name="connect", .method=connect_surface},
        {.utf8name="frame", .method=frame},
        {.utf8name="clipboardText", .method=clipboard_text},
        {.utf8name="clipboardResult", .method=clipboard_result},
        {.utf8name="touch", .method=touch},
        {.utf8name="pointer", .method=pointer},
        {.utf8name="key", .method=key},
        {.utf8name="resetInput", .method=reset_input},
        {.utf8name="crown", .method=crown},
        {.utf8name="shouldClose", .method=should_close},
        {.utf8name="lifecycle", .method=lifecycle},
    };
    return napi_define_properties(env,exports,sizeof(props)/sizeof(props[0]),props)==napi_ok ? exports : NULL;
}
static napi_module module = {.nm_version=1,.nm_register_func=init,.nm_modname="maui_app"};
__attribute__((constructor)) static void register_maui(void) { napi_module_register(&module); }
