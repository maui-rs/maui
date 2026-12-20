#![cfg(target_vendor = "apple")]
//! Retained Core Graphics presentation for MAUI.
use maui::{
    Scene,
    canvas::{Atlas, Frame},
};
use std::{collections::HashMap, ffi::c_void, ptr::NonNull, sync::Arc};

struct Image(NonNull<c_void>, u32);
impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: each successful maui_cg_image transfers one retained image.
        unsafe { CGImageRelease(self.0.as_ptr()) }
    }
}

#[derive(Default)]
pub struct Renderer {
    frame: Frame,
    images: HashMap<(u32, bool), Image>,
}

impl Renderer {
    pub fn new(atlas: Arc<Atlas>) -> Self {
        Self {
            frame: Frame::with_atlas(atlas),
            images: HashMap::new(),
        }
    }

    pub fn draw(&mut self, scene: &Scene) {
        self.frame.encode(scene);
        let epoch = self.frame.epoch();
        for item in self.frame.instances() {
            if !matches!(item[8] as i32, -6 | -7) {
                continue;
            }
            let Some((id, w, h, channels, data)) = self.frame.texture(item[11] as usize) else {
                continue;
            };
            let gray = item[8] == -6. && item[10] == 1.;
            match self.images.entry((id, gray)) {
                std::collections::hash_map::Entry::Occupied(mut e) => e.get_mut().1 = epoch,
                std::collections::hash_map::Entry::Vacant(e) => {
                    // SAFETY: the canvas atlas validates lengths before storing a tile.
                    let ptr = unsafe { maui_cg_image(w, h, channels, data.as_ptr(), gray) };
                    if let Some(ptr) = NonNull::new(ptr) {
                        e.insert(Image(ptr, epoch));
                    }
                }
            }
        }
        self.images.retain(|_, image| image.1 == epoch);
    }

    /// Replay the last frame in a top-left, point-based drawing context.
    ///
    /// # Safety
    /// The caller owns a live, exclusively borrowed CGContext for this call.
    pub unsafe fn present(&self, context: *mut c_void, scale: f32) {
        if context.is_null() || !scale.is_finite() || scale <= 0. {
            return;
        }
        for item in self.frame.instances() {
            let tag = item[8] as i32;
            let effect = match tag {
                -2 | -3 | -4 | -6 | -7 => &self.frame.effects()[item[9] as usize],
                _ => &[[0.; 4]; 3],
            };
            let image = if matches!(tag, -6 | -7) {
                let Some((id, ..)) = self.frame.texture(item[11] as usize) else {
                    continue;
                };
                let Some(image) = self.images.get(&(id, tag == -6 && item[10] == 1.)) else {
                    continue;
                };
                image.0.as_ptr()
            } else {
                std::ptr::null_mut()
            };
            // SAFETY: the frame retains all arrays and textures throughout this call.
            unsafe {
                maui_cg_draw(
                    context,
                    scale,
                    item.as_ptr(),
                    effect.as_flattened().as_ptr(),
                    image,
                )
            }
        }
    }
}

unsafe extern "C" {
    fn maui_cg_draw(
        context: *mut c_void,
        scale: f32,
        instance: *const f32,
        effects: *const f32,
        image: *mut c_void,
    );
    fn maui_cg_image(
        width: u32,
        height: u32,
        channels: u32,
        pixels: *const u8,
        gray: bool,
    ) -> *mut c_void;
    fn CGImageRelease(image: *mut c_void);
}

#[cfg(test)]
mod tests {
    use super::*;
    use maui::{Bounds, ContentMask, Quad, ScaledPixels as P, point, rgb, size};

    unsafe extern "C" {
        fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
        fn CGColorSpaceRelease(space: *mut c_void);
        fn CGBitmapContextCreate(
            data: *mut u8,
            w: usize,
            h: usize,
            bits: usize,
            stride: usize,
            rgb: *mut c_void,
            flags: u32,
        ) -> *mut c_void;
        fn CGContextTranslateCTM(c: *mut c_void, x: f64, y: f64);
        fn CGContextScaleCTM(c: *mut c_void, x: f64, y: f64);
        fn CGContextRelease(c: *mut c_void);
    }

    fn bitmap(draw: impl FnOnce(*mut c_void)) -> Vec<u8> {
        let mut bytes = vec![0; 16 * 16 * 4];
        // SAFETY: the context borrows the backing vector only until its release.
        unsafe {
            let rgb = CGColorSpaceCreateDeviceRGB();
            let c = CGBitmapContextCreate(bytes.as_mut_ptr(), 16, 16, 8, 64, rgb, 1);
            CGColorSpaceRelease(rgb);
            assert!(!c.is_null());
            CGContextTranslateCTM(c, 0., 16.);
            CGContextScaleCTM(c, 2., -2.);
            draw(c);
            CGContextRelease(c);
        }
        bytes
    }

    #[test]
    fn adjacent_fractional_clips_leave_no_seam() {
        let mut item = [0.; 16];
        item[2..9].copy_from_slice(&[16., 16., 1., 0., 0., 1., -1.]);
        let effects = [0.; 12];
        let pixels = bitmap(|c| {
            for (x, width) in [(0., 5.3), (5.3, 10.7)] {
                item[12..].copy_from_slice(&[x, 0., width, 16.]);
                // SAFETY: solid commands borrow no textures.
                unsafe {
                    maui_cg_draw(c, 2., item.as_ptr(), effects.as_ptr(), std::ptr::null_mut())
                };
            }
        });
        assert!(pixels.chunks_exact(4).all(|rgba| rgba[3] == 255));
    }

    #[test]
    fn scene_replay_preserves_device_scale_and_clipping() {
        let mut renderer = Renderer::default();
        let mut scene = Scene::default();
        scene.insert_primitive(Quad {
            bounds: Bounds::new(point(P(2.), P(1.)), size(P(12.), P(12.))),
            content_mask: ContentMask {
                bounds: Bounds::new(point(P(3.), P(1.)), size(P(8.), P(4.))),
            },
            background: rgb(0xff0000).into(),
            ..Default::default()
        });
        scene.finish();
        renderer.draw(&scene);
        drop(scene);
        // SAFETY: bitmap owns a live context for the duration of each replay.
        let pixels = bitmap(|c| unsafe { renderer.present(c, 2.) });
        assert_eq!(pixels.chunks_exact(4).filter(|p| p[3] > 0).count(), 32);
        assert_eq!(&pixels[76..80], &[255, 0, 0, 255]);
        // SAFETY: a second presentation doesn't need another MAUI draw.
        assert_eq!(pixels, bitmap(|c| unsafe { renderer.present(c, 2.) }));
    }

    #[test]
    fn alpha_mask_and_color_image_preserve_top_left_origin() {
        for channels in [1, 4] {
            let bytes = if channels == 1 {
                vec![255, 255, 0, 0]
            } else {
                vec![255, 0, 0, 255, 255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]
            };
            let mut item = [0.; 16];
            item[2..12].copy_from_slice(&[
                16.,
                16.,
                1.,
                0.,
                0.,
                1.,
                -6.,
                0.,
                if channels == 1 { 2. } else { 0. },
                0.,
            ]);
            item[14..].fill(16.);
            let effect = [0., 0., 0., 0., 0., 0., 2., 2., 1., 0., 0., 1.];
            // SAFETY: a complete 2x2 texture and well-formed command are live for the draw.
            let pixels = bitmap(|c| unsafe {
                let image = maui_cg_image(2, 2, channels, bytes.as_ptr(), false);
                assert!(!image.is_null());
                maui_cg_draw(c, 2., item.as_ptr(), effect.as_ptr(), image);
                CGImageRelease(image);
            });
            assert!(pixels[3] > 240 && pixels[15 * 64 + 3] < 16);
        }
    }
}
