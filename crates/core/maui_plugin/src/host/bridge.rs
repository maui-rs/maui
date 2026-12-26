/// Generate the platform entry for a JSON request service. The module path
/// must be bound in the consuming crate so wasm-bindgen can bundle its JS.
#[macro_export]
macro_rules! native_bridge {
    ($swift:ident, $desktop:path) => {
        #[derive(Clone)]
        pub(crate) struct Bridge($crate::host::Adapter);
        impl Bridge {
            pub fn new(services: &$crate::Services) -> Result<Self, &'static str> {
                #[cfg(any(target_os = "android", target_env = "ohos", target_os = "wasi"))]
                let local = None;
                #[cfg(not(any(target_os = "android", target_env = "ohos", target_os = "wasi")))]
                let local = Some(Self::invoke as $crate::host::Local);
                services.bind_adapter(local).map(Self)
            }

            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            #[allow(dead_code)]
            pub async fn transfer(
                &self,
                request: $crate::host::Value,
                bytes: &[u8],
            ) -> Result<($crate::host::Value, Vec<u8>), $crate::host::Error> {
                self.0.transfer("invoke", vec![request], bytes).await
            }
            pub async fn call(
                &self,
                value: $crate::host::Value,
            ) -> Result<$crate::host::Value, $crate::host::Error> {
                self.0.request(value).await
            }

            #[cfg(not(any(target_os = "android", target_env = "ohos", target_os = "wasi")))]
            fn invoke(
                request: $crate::host::Value,
            ) -> $crate::Reply<'static, Result<$crate::host::Value, $crate::host::Error>> {
                #[cfg(target_vendor = "apple")]
                {
                    use $crate::host::swift;
                    unsafe extern "C" {
                        fn $swift(
                            id: u64,
                            json: *const std::ffi::c_char,
                            callback: swift::Completion,
                        );
                    }
                    // SAFETY: MAUI Swift entry points synchronously copy the input
                    // and supply valid C strings while the callback is running.
                    unsafe { swift::invoke($swift, request) }
                }
                #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
                {
                    use wasm_bindgen::prelude::*;
                    #[wasm_bindgen(module = "/platforms/web/index.js")]
                    extern "C" {
                        #[wasm_bindgen(catch)]
                        async fn invoke(request: &str) -> Result<JsValue, JsValue>;
                    }
                    Box::pin(async move {
                        let reply = invoke(&request.to_string()).await.map_err(|e| {
                            let message = js_sys::Reflect::get(&e, &JsValue::from_str("message"))
                                .ok()
                                .and_then(|s| s.as_string())
                                .or_else(|| e.as_string());
                            $crate::host::Error::native(
                                message.unwrap_or_else(|| "browser request failed".into()),
                            )
                        })?;
                        $crate::host::decode_response(reply.as_string().as_deref())
                    })
                }
                #[cfg(any(windows, target_os = "linux", target_os = "freebsd"))]
                {
                    Box::pin(
                        async move { $desktop(request).await.map_err($crate::host::Error::native) },
                    )
                }
                #[cfg(not(any(
                    windows,
                    target_os = "linux",
                    target_os = "freebsd",
                    target_vendor = "apple",
                    all(target_arch = "wasm32", target_os = "unknown")
                )))]
                {
                    let _ = request;
                    Box::pin(async { Err($crate::host::Error::Unavailable) })
                }
            }
        }
    };
}
