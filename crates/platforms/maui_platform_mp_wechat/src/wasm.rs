/// Export a single window to WXWebAssembly. Each instance owns its event loop,
/// memory, dispatcher and page. No application state crosses a thread boundary.
#[macro_export]
macro_rules! entry {
    ($page:ty) => {
        $crate::entry!($page, |_| Ok(()));
    };
    ($page:ty, $register:expr) => {
        std::thread_local! {
            static MAUI_PAGE: std::cell::RefCell<$crate::Session<$page>> = std::cell::RefCell::new($crate::Session::with_plugins($register));
        }

        // SAFETY: The macro is invoked once in the page cdylib. The host writes
        // only the requested UTF-16 buffer before the next call.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_input(units:usize)->*mut u16{
            MAUI_PAGE.with_borrow_mut(|s|s.input(units).map_or(std::ptr::null_mut(),|v|v.as_mut_ptr()))
        }

        // SAFETY: The page owns the response buffer until the next download event.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_download(id:u32,len:usize)->*mut u8{
            MAUI_PAGE.with_borrow_mut(|s|s.download_buffer(id,len).map_or(std::ptr::null_mut(),|v|v.as_mut_ptr()))
        }

        // SAFETY: Only the active page calls this export, synchronously outside dispatch.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_read_plugin(id:u32)->i32{
            MAUI_PAGE.with_borrow_mut(|s|s.read_plugin(id))
        }

        // SAFETY: Only the active page calls this export, synchronously outside dispatch.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_plugin_data()->*const u8{
            MAUI_PAGE.with_borrow(|s|s.plugin_data())
        }

        // SAFETY: Only the active page calls this export, synchronously outside dispatch.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_release_plugin(){
            MAUI_PAGE.with_borrow_mut(|s|s.release_plugin())
        }

        // SAFETY: Only the active page calls this export, synchronously outside dispatch.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_reply_plugin(id:u32,len:usize)->*mut u8{
            MAUI_PAGE.with_borrow(|s|s.reply_plugin(id,len))
        }

        // SAFETY: The host calls this single export outside any other page call.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_event(kind:u32,a:u32,b:u32)->i32{
            MAUI_PAGE.with_borrow_mut(|s|s.dispatch_wasm(kind,a,b))
        }

        // SAFETY: The host reads the length returned by maui_event before the next event.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_output()->*const u16 {
            MAUI_PAGE.with_borrow(|s|s.output().as_ptr())
        }

        // SAFETY: The buffer remains owned by the window until its next frame.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_instances()->*const f32{
            MAUI_PAGE.with_borrow(|s|s.instances().as_ptr().cast())
        }

        // SAFETY: A flat array of three vec4s per effect, borrowed until the next event.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_effects()->*const f32{
            MAUI_PAGE.with_borrow(|s|s.drawing().effects().as_ptr().cast())
        }

        // SAFETY: Returns the element count of the same immutable frame.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_effect_count()->usize{
            MAUI_PAGE.with_borrow(|s|s.drawing().effects().len())
        }

        // SAFETY: This synchronous query copies a descriptor, not the texture.
        // JS consumes the five words before its next query. The frame owns
        // the pixels, including after the corresponding atlas entry is evicted.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_texture(slot:usize)->*const u32{
            std::thread_local!{
                static DESC:std::cell::Cell<[u32;5]>=const{std::cell::Cell::new([0;5])};
            }
            MAUI_PAGE.with_borrow(|s|{
                let frame=s.drawing();
                let Some((id,w,h,channels,pixels))=frame.texture(slot) else {return std::ptr::null()};
                DESC.with(|desc|{
                    desc.set([id,w,h,channels,pixels.as_ptr() as u32]);
                    desc.as_ptr().cast()
                })
            })
        }

        // SAFETY: Single scalar sequence number for the last completed scene.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_frame()->u32 {
            MAUI_PAGE.with_borrow(|s|s.frame())
        }

        // SAFETY: One count export per page describes the borrowed instance buffer.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_count()->usize{
            MAUI_PAGE.with_borrow(|s|s.instances().len())
        }

        // SAFETY: Returns a relative timer deadline or -1 when the window is idle.
        #[unsafe(no_mangle)]
        pub extern "C" fn maui_wake()->i32{
            MAUI_PAGE.with_borrow(|s|s.wake_in().map_or(-1,|ms|ms as i32))
        }
    };
}
