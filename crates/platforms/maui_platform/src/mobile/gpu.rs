//! Reconnectable native GPU surface for Android and HarmonyOS.
use super::*;
use maui_renderer_wgpu::{CosmicTextSystem, GpuContext, WgpuRenderer, WgpuSurfaceConfig};

cfg_select! {
    target_os = "android" => {
        pub(super) use maui_platform_android::{AndroidWindow as Native, system_font_paths};
        const UI_FONTS: &[&str] = &["Roboto", "Noto Sans"];
        pub(super) const OS: OperatingSystem = OperatingSystem::Android;
    },
    _ => {
        pub(super) use maui_platform_ohos::{OhosWindow as Native, system_font_paths};
        const UI_FONTS: &[&str] = &["HarmonyOS Sans", "HarmonyOS Sans SC", "Huawei Sans", "Noto Sans"];
        pub(super) const OS: OperatingSystem = OperatingSystem::Ohos;
    }
}

pub(crate) fn text_system() -> Arc<CosmicTextSystem> {
    Arc::new(CosmicTextSystem::new_mobile(
        system_font_paths(),
        UI_FONTS,
        "IBM Plex Sans",
        include_bytes!("../../fonts/IBMPlexSans-Regular.ttf"),
    ))
}

#[derive(Default)]
pub(super) struct Surface {
    // Drop the GPU surface before the retained native window.
    renderer: RefCell<Option<WgpuRenderer>>,
    context: GpuContext,
    native: RefCell<Option<Native>>,
}

impl Metrics {
    fn config(self) -> WgpuSurfaceConfig {
        WgpuSurfaceConfig {
            size: self.pixels,
            transparent: false,
            preferred_present_mode: None,
        }
    }
}

impl Surface {
    pub(super) fn is_attached(&self) -> bool {
        self.native.borrow().is_some()
    }
    pub(super) fn detach(&self) {
        if let Some(r) = self.renderer.borrow_mut().as_mut() {
            r.unconfigure_surface();
        }
        self.native.take();
    }
    pub(super) fn draw(&self, scene: &Scene) -> bool {
        let mut renderer = self.renderer.borrow_mut();
        let Some(r) = renderer.as_mut() else {
            return false;
        };
        let native = self.native.borrow();
        let Some(window) = native.as_ref() else {
            return false;
        };
        (!r.device_lost() || r.recover(window).is_ok()) && r.draw(scene)
    }
    pub(super) fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.renderer
            .borrow()
            .as_ref()
            .expect("renderer while connected")
            .sprite_atlas()
            .clone()
    }
    pub(super) fn gpu_specs(&self) -> Option<GpuSpecs> {
        self.renderer.borrow().as_ref()?.gpu_specs()
    }
    pub(super) fn attach(&self, native: Native, metrics: Metrics) -> Result<()> {
        let mut slot = self.renderer.borrow_mut();
        if let Some(renderer) = slot.as_mut() {
            #[cfg(target_env = "ohos")]
            if self.native.borrow().as_ref().is_some_and(|window| window.same_surface(&native)) {
                renderer.update_drawable_size(metrics.pixels);
                return Ok(());
            }
            renderer.unconfigure_surface();
            let context = self.context.borrow();
            let gpu = context.as_ref().ok_or_else(|| anyhow!("no mobile GPU"))?;
            renderer.replace_surface(&native, metrics.config(), &gpu.instance)?;
        } else {
            *slot = Some(WgpuRenderer::new(
                self.context.clone(),
                &native,
                metrics.config(),
                None,
            )?);
        }
        self.native.replace(Some(native));
        Ok(())
    }
}
