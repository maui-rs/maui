//! JNI references to the process-wide scheduler only. No Activity is retained.
use jni_sys::{JNI_EDETACHED, JNI_OK, JNI_VERSION_1_6, JNIEnv, JavaVM};
use std::{ffi::c_void, ptr::null_mut, sync::OnceLock};

struct Waker {
    vm: usize,
    class: usize,
    method: usize,
}
static WAKER: OnceLock<Waker> = OnceLock::new();

/// # Safety
/// Must run in a native method of MauiActivity with the current JNIEnv.
pub unsafe fn install(env: *mut c_void) {
    if WAKER.get().is_some() {
        return;
    }
    let env = env.cast::<JNIEnv>();
    let mut vm = null_mut();
    // SAFETY: local class is promoted to a global; method belongs to this class.
    unsafe {
        let api = &**env;
        if (api.GetJavaVM.unwrap())(env, &mut vm) != JNI_OK {
            return;
        }
        let class = (api.FindClass.unwrap())(env, c"dev/maui/MauiActivity".as_ptr());
        if class.is_null() {
            return;
        }
        let method =
            (api.GetStaticMethodID.unwrap())(env, class, c"wake".as_ptr(), c"()V".as_ptr());
        if method.is_null() {
            return;
        }
        let class = (api.NewGlobalRef.unwrap())(env, class);
        if !class.is_null() {
            let _ = WAKER.set(Waker {
                vm: vm as usize,
                class: class as usize,
                method: method as usize,
            });
        }
    }
}

pub(super) fn wake() {
    let Some(waker) = WAKER.get() else { return };
    let vm = waker.vm as *mut JavaVM;
    // SAFETY: JavaVM, global class and static method ID live for the process.
    // GetEnv returns a thread-local environment. Only detach workers we attach.
    unsafe {
        let api = &**vm;
        let mut raw = null_mut();
        let status = (api.GetEnv.unwrap())(vm, &mut raw, JNI_VERSION_1_6);
        let attach = status == JNI_EDETACHED;
        if attach {
            if (api.AttachCurrentThreadAsDaemon.unwrap())(vm, &mut raw, null_mut()) != JNI_OK {
                return;
            }
        } else if status != JNI_OK {
            return;
        }
        let env = raw.cast::<JNIEnv>();
        ((**env).CallStaticVoidMethodA.unwrap())(
            env,
            waker.class as _,
            waker.method as _,
            std::ptr::null(),
        );
        if attach {
            (api.DetachCurrentThread.unwrap())(vm);
        }
    }
}

/// # Safety
/// Arguments must belong to this call. A null message polls queued changes.
pub unsafe fn exchange(env: *mut c_void, message: *mut c_void) -> *mut c_void {
    let env = env.cast::<JNIEnv>();
    // SAFETY: JNI strings are copied while their local reference is live.
    unsafe {
        let api = &**env;
        if !message.is_null() {
            let len = (api.GetStringLength.unwrap())(env, message.cast());
            let mut units = vec![0u16; len as usize];
            (api.GetStringRegion.unwrap())(env, message.cast(), 0, len, units.as_mut_ptr());
            super::receive(&String::from_utf16_lossy(&units));
            return null_mut();
        }
        let Some(response) = super::send_state() else {
            return null_mut();
        };
        let units: Vec<_> = response.encode_utf16().collect();
        (api.NewString.unwrap())(env, units.as_ptr(), units.len() as i32).cast()
    }
}
