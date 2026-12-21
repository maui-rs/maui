#![doc = include_str!("../README.md")]

pub use maui::Platform;
#[cfg(all(target_arch = "wasm32", target_os = "wasi", target_env = "p1"))]
pub use maui_platform_mp_wechat as mp_wechat;
#[cfg(any(
    target_os = "android",
    target_env = "ohos",
    target_os = "tvos",
    target_os = "watchos"
))]
pub mod mobile;

#[cfg(all(target_family = "wasm", target_os = "unknown"))]
pub use maui_platform_web::WebBackendPreference;

#[cfg(not(target_os = "wasi"))]
use std::rc::Rc;

/// Returns a background executor for the current platform.
#[cfg(not(target_os = "wasi"))]
pub fn background_executor() -> maui::BackgroundExecutor {
    current_platform(true)
        .foreground_executor()
        .background_executor()
}

#[cfg(not(target_os = "wasi"))]
pub fn application() -> maui::Application {
    maui::Application::with_platform(current_platform(false))
}

#[cfg(not(target_os = "wasi"))]
pub fn headless() -> maui::Application {
    maui::Application::with_platform(current_platform(true))
}

/// Returns a Linux app that may switch among `allowed_modes`.
///
/// It starts windowed in the process's own environment, or headless if that names no allowed
/// display server. Set another initial mode with [`maui::Application::with_windowing`], and
/// switch later with [`maui::App::request_windowing`].
#[cfg(all(
    any(target_os = "linux", target_os = "freebsd"),
    not(target_env = "ohos")
))]
pub fn linux(allowed_modes: maui::WindowingModes) -> maui::Application {
    maui::Application::with_platform(maui_platform_linux::linux_platform(allowed_modes))
}

#[cfg(all(target_family = "wasm", target_os = "unknown"))]
pub fn application_with_web_backend(backend_preference: WebBackendPreference) -> maui::Application {
    maui::Application::with_platform(web_platform(true, backend_preference))
}

/// Force single-threaded operation even when the multithreaded feature is enabled.
#[cfg(all(target_family = "wasm", target_os = "unknown"))]
pub fn single_threaded_web() -> maui::Application {
    maui::Application::with_platform(web_platform(false, WebBackendPreference::Auto))
}

#[cfg(all(target_family = "wasm", target_os = "unknown"))]
fn web_platform(multithreaded: bool, backend: WebBackendPreference) -> Rc<dyn Platform> {
    let platform = Rc::new(maui_platform_web::WebPlatform::new_with_backend(
        multithreaded,
        backend,
    ));
    platform
        .text_system()
        .add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(
            "../fonts/IBMPlexSans-Regular.ttf"
        ))])
        .expect("embedded font");
    platform
}

/// Initializes panic hooks and logging for the web platform.
/// Call this before running the application in a wasm_bindgen entrypoint.
#[cfg(all(target_family = "wasm", target_os = "unknown"))]
pub fn web_init() {
    console_error_panic_hook::set_once();
    maui_platform_web::init_logging();
}

/// Returns the default [`Platform`] for the current OS.
#[cfg(not(target_os = "wasi"))]
pub fn current_platform(headless: bool) -> Rc<dyn Platform> {
    cfg_select! {
        any(target_os = "android", target_env = "ohos", target_os = "tvos", target_os = "watchos") => { let _ = headless; mobile::current_platform() },
        target_os = "ios" => maui_platform_ios::current_platform(headless),
        target_os = "macos" => Rc::new(maui_platform_macos::MacPlatform::new(headless)),
        target_os = "windows" => Rc::new(
            maui_platform_windows::WindowsPlatform::new(headless)
                .expect("failed to initialize Windows platform"),
        ),
        all(
            any(target_os = "linux", target_os = "freebsd"),
            not(target_env = "ohos")
        ) => maui_platform_linux::current_platform(headless),
        all(target_family = "wasm", target_os = "unknown") => {
            let _ = headless;
            web_platform(true, WebBackendPreference::Auto)
        },
    }
}

/// Returns the current platform's [`current_text_system`] for benchmark contexts, built once
/// per thread and shared by every context on it.
#[cfg(feature = "bench-support")]
pub fn bench_text_system() -> std::sync::Arc<dyn maui::PlatformTextSystem> {
    thread_local! {
        static TEXT_SYSTEM: std::sync::Arc<dyn maui::PlatformTextSystem> = current_text_system();
    }
    TEXT_SYSTEM.with(|text_system| text_system.clone())
}

/// Returns a new instance of the current platform's real text system, built without a
/// [`Platform`].
///
/// Headless platforms may shape no text, and the macOS platform can only be created on the main
/// thread, so tests and benchmarks that exercise text shaping use this instead of
/// `current_platform(true).text_system()`.
#[cfg(feature = "text-system")]
#[cfg(not(target_os = "wasi"))]
pub fn current_text_system() -> std::sync::Arc<dyn maui::PlatformTextSystem> {
    cfg_select! {
        any(target_os = "android", target_env = "ohos", target_os = "tvos", target_os = "watchos") => mobile::text_system(),
        all(any(target_os = "linux", target_os = "freebsd"), not(target_env = "ohos")) => {
            std::sync::Arc::new(maui_renderer_wgpu::CosmicTextSystem::new("IBM Plex Sans"))
        }
        target_os = "windows" => {
            maui_platform_windows::text_system().expect("failed to create DirectWriteTextSystem")
        }
        target_os = "macos" => std::sync::Arc::new(maui_platform_macos::AppleTextSystem::new()),
        _ => current_platform(true).text_system(),
    }
}

/// Returns a new [`HeadlessRenderer`] for the current platform, if available.
#[cfg(feature = "headless-renderer")]
pub fn current_headless_renderer() -> anyhow::Result<Option<Box<dyn maui::PlatformHeadlessRenderer>>>
{
    cfg_select! {
        target_os = "macos" => Ok(Some(Box::new(
            maui_platform_macos::metal_renderer::MetalHeadlessRenderer::new()?,
        ))),
        all(any(target_os = "linux", target_os = "freebsd"), not(target_env = "ohos")) => Ok(Some(Box::new(maui_renderer_wgpu::WgpuHeadlessRenderer::new()?))),
        target_os = "windows" => Ok(Some(Box::new(
            maui_platform_windows::D3D11HeadlessRenderer::new()?,
        ))),
        _ => Ok(None),
    }
}
