//! Immutable backing stores. Holding an
//! Arc in the frame keeps the last presentation valid across cache eviction.
use crate::{
    AtlasBackend, AtlasEntry, AtlasKey, AtlasState, AtlasTextureId, AtlasTextureKind, AtlasTile,
    Bounds, DevicePixels, PlatformAtlas, RenderSvgParams, Size, SvgAlphaMask, TileId,
};
use anyhow::{Result, ensure};
use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

const HOST_GLYPH: u32 = 1 << 31;
const EM_BITS: u32 = 20;

pub(crate) struct Texture {
    pub id: u32,
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    pub pixels: Vec<u8>,
}

impl Texture {
    pub(crate) fn new(width: u32, height: u32, channels: u32, pixels: Vec<u8>) -> Arc<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed) & !HOST_GLYPH;
        Arc::new(Self {
            id,
            width,
            height,
            channels,
            pixels,
        })
    }
}

#[derive(Default)]
struct Storage(HashMap<u32, Arc<Texture>>);

impl AtlasBackend for Storage {
    fn insert(
        &mut self,
        kind: AtlasTextureKind,
        _: bool,
        size: Size<DevicePixels>,
        bytes: &[u8],
    ) -> Result<AtlasTile> {
        let (w, h) = (size.width.0, size.height.0);
        ensure!(w > 0 && h > 0, "empty texture");
        let count = (w as usize)
            .checked_mul(h as usize)
            .ok_or_else(|| anyhow::anyhow!("texture size overflow"))?;
        let (channels, pixels) = match kind {
            AtlasTextureKind::Monochrome => {
                ensure!(bytes.len() == count, "invalid alpha mask");
                (1, bytes.to_vec())
            }
            AtlasTextureKind::Polychrome => {
                ensure!(
                    count.checked_mul(4) == Some(bytes.len()),
                    "invalid BGRA image"
                );
                let mut pixels = bytes.to_vec();
                for p in pixels.chunks_exact_mut(4) {
                    p.swap(0, 2);
                }
                (4, pixels)
            }
            AtlasTextureKind::Subpixel => {
                // Mobile canvases are composited and have no guaranteed LCD stripe order.
                ensure!(
                    count.checked_mul(4) == Some(bytes.len()),
                    "invalid subpixel mask"
                );
                (
                    1,
                    bytes
                        .chunks_exact(4)
                        .map(|p| {
                            ((u16::from(p[0]) + 2 * u16::from(p[1]) + u16::from(p[2])) / 4) as u8
                        })
                        .collect(),
                )
            }
        };
        let texture = Texture::new(w as u32, h as u32, channels, pixels);
        let index = texture.id;
        self.0.insert(index, texture);
        Ok(AtlasTile {
            texture_id: AtlasTextureId { index, kind },
            tile_id: TileId(index),
            padding: 0,
            bounds: Bounds::new(Default::default(), size),
        })
    }
    fn remove(&mut self, tile: AtlasTile) {
        self.0.remove(&tile.texture_id.index);
    }
    fn texture_bytes(&self, id: AtlasTextureId) -> usize {
        self.0.get(&id.index).map_or(0, |t| t.pixels.len())
    }
}

/// The window caches host glyphs. MAUI's shared atlas manages raster tiles and SVG masks.
#[derive(Default)]
pub struct Atlas {
    state: Mutex<AtlasState<Storage>>,
    invalidated: AtomicBool,
    host_glyphs: bool,
}
impl Atlas {
    /// A canvas that draws text with the host's font APIs can use empty
    /// glyph bitmaps as references. Native backends always cache raster tiles.
    pub fn with_host_glyphs() -> Self {
        Self {
            host_glyphs: true,
            ..Self::default()
        }
    }
    pub(crate) fn texture(&self, id: AtlasTextureId) -> Option<Arc<Texture>> {
        self.state.lock().unwrap().backend.0.get(&id.index).cloned()
    }
    pub(crate) fn glyph(tile: AtlasTile) -> Option<[f32; 4]> {
        let key = tile.texture_id.index;
        (key & HOST_GLYPH != 0).then_some([
            tile.tile_id.0 as f32,
            (key & ((1 << EM_BITS) - 1)) as f32 / 64.,
            ((key & !HOST_GLYPH) >> EM_BITS) as f32,
            0.,
        ])
    }
}
impl PlatformAtlas for Atlas {
    fn max_texture_dimension(&self) -> DevicePixels {
        DevicePixels(4096)
    }

    fn get_or_insert_with<'a>(
        &self,
        key: AtlasKey,
        build: &mut dyn FnMut() -> Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> Result<Option<AtlasTile>> {
        if self.host_glyphs
            && let AtlasKey::Glyph(ref glyph) = key
        {
            let Some((size, bytes)) = build()? else {
                return Ok(None);
            };
            if !bytes.is_empty() {
                return self.state.lock().unwrap().get_or_insert_with(key, &mut || {
                    Ok(Some((size, Cow::Borrowed(bytes.as_ref()))))
                });
            }
            let em = (f32::from(glyph.font_size) * glyph.scale_factor * 64.).round() as u32;
            ensure!(
                glyph.font_id.0 < (HOST_GLYPH >> EM_BITS) as usize && em < 1 << EM_BITS,
                "font out of range"
            );
            let index = HOST_GLYPH | (glyph.font_id.0 as u32) << EM_BITS | em;
            return Ok(Some(AtlasTile {
                texture_id: AtlasTextureId {
                    index,
                    kind: key.texture_kind(),
                },
                tile_id: TileId(glyph.glyph_id.0),
                padding: 0,
                bounds: Bounds::new(Default::default(), size),
            }));
        }
        self.state.lock().unwrap().get_or_insert_with(key, build)
    }
    fn get_or_insert_svg_with(
        &self,
        key: RenderSvgParams,
        build: &mut dyn FnMut() -> Result<Option<SvgAlphaMask>>,
    ) -> Result<Option<AtlasEntry>> {
        self.state
            .lock()
            .unwrap()
            .get_or_insert_svg_with(key, build)
    }
    fn remove(&self, key: &AtlasKey) {
        self.state.lock().unwrap().remove(key);
        if matches!(key, AtlasKey::Glyph(_)) {
            self.invalidated.store(true, Ordering::Release);
        }
    }
    fn remove_where(&self, predicate: &mut dyn FnMut(&AtlasKey) -> bool) {
        self.state.lock().unwrap().remove_where(predicate);
        self.invalidated.store(true, Ordering::Release);
    }
    fn texture_bytes(&self, id: AtlasTextureId) -> usize {
        self.state.lock().unwrap().texture_bytes(id)
    }
    fn take_glyphs_invalidated(&self) -> bool {
        self.invalidated.swap(false, Ordering::AcqRel)
    }
}
