#include <napi/native_api.h>
#include <native_window/external_window.h>
#include <stdlib.h>
#include <stdbool.h>
#include <errno.h>

extern bool maui_connect(OHNativeWindow *, int32_t, int32_t, float);
extern void maui_frame(void);
extern void maui_lifecycle(int32_t);
extern void maui_touch(int32_t, int32_t, float, float);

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
    (void)env;
    (void)info;
    maui_frame();
    return NULL;
}
static napi_value touch(napi_env env, napi_callback_info info) {
    napi_value args[4];
    size_t n = 4;
    int32_t action, id;
    double x, y;
    if (napi_get_cb_info(env,info,&n,args,NULL,NULL)==napi_ok && n==4 &&
        napi_get_value_int32(env,args[0],&action)==napi_ok &&
        napi_get_value_int32(env,args[1],&id)==napi_ok &&
        napi_get_value_double(env,args[2],&x)==napi_ok &&
        napi_get_value_double(env,args[3],&y)==napi_ok) {
        maui_touch(action,id,(float)x,(float)y);
    }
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
    napi_property_descriptor props[] = {
        {.utf8name="connect", .method=connect_surface},
        {.utf8name="frame", .method=frame},
        {.utf8name="touch", .method=touch},
        {.utf8name="lifecycle", .method=lifecycle},
    };
    return napi_define_properties(env,exports,4,props)==napi_ok ? exports : NULL;
}
static napi_module module = {.nm_version=1,.nm_register_func=init,.nm_modname="maui_app"};
__attribute__((constructor)) static void register_maui(void) { napi_module_register(&module); }
