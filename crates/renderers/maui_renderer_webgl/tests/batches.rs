use maui::{Bounds, ContentMask, Quad, ScaledPixels, Scene, point, rgb, size};
use maui_renderer_webgl::Frame;

#[test]
fn encode_preserves_device_coordinates_and_clips_the_drawn_area() {
    let mut scene = Scene::default();
    let rect = |x, y, w, h| {
        Bounds::new(
            point(ScaledPixels(x), ScaledPixels(y)),
            size(ScaledPixels(w), ScaledPixels(h)),
        )
    };
    scene.insert_primitive(Quad {
        bounds: rect(12., 16., 48., 84.),
        content_mask: ContentMask {
            bounds: rect(0., 0., 32., 64.),
        },
        background: rgb(0xff0000).into(),
        ..Default::default()
    });
    scene.finish();
    let mut frame = Frame::default();
    frame.encode(&scene);
    assert_eq!(
        frame.instances(),
        &[[
            12., 16., 48., 84., 1., 0., 0., 1., -1., 0., 0., 0., 12., 16., 20., 48.
        ]]
    );
    scene.clear();
    frame.encode(&scene);
    assert!(frame.instances().is_empty());
    assert_eq!(frame.epoch(), 2);
}

#[test]
fn atlas_caches_raster_and_svg_until_removed() {
    use maui::{
        AtlasKey, DevicePixels, ImageId, PlatformAtlas, RenderImageParams, RenderSvgParams,
        SvgAlphaMask,
    };
    use maui_renderer_webgl::Atlas;
    let atlas = Atlas::default();
    let pixels = size(DevicePixels(2), DevicePixels(1));
    let image = AtlasKey::Image(RenderImageParams {
        image_id: ImageId(17),
        frame_index: 1,
    });
    let build = || {
        Ok(Some((
            pixels,
            std::borrow::Cow::Owned(vec![0, 1, 2, 255, 5, 6, 7, 80]),
        )))
    };
    let tile = atlas
        .get_or_insert_with(image.clone(), &mut { build })
        .unwrap()
        .unwrap();
    assert_eq!(atlas.texture_bytes(tile.texture_id), 8);
    assert_eq!(
        atlas
            .get_or_insert_with(image.clone(), &mut || panic!("rebuilt image"))
            .unwrap(),
        Some(tile)
    );
    let svg = RenderSvgParams {
        path: "mark.svg".into(),
        size: pixels,
    };
    let mask = atlas
        .get_or_insert_svg_with(svg.clone(), &mut || {
            Ok(Some(SvgAlphaMask {
                size: pixels,
                bytes: vec![255, 64],
                intrinsic_size: size(6., 3.),
            }))
        })
        .unwrap()
        .unwrap();
    let hit = atlas
        .get_or_insert_svg_with(svg, &mut || panic!("rerasterized SVG"))
        .unwrap()
        .unwrap();
    assert_eq!(hit.svg_size, Some(size(6., 3.)));
    assert_ne!(mask.tile.texture_id, tile.texture_id);
    atlas.remove(&image);
    assert_eq!(atlas.texture_bytes(tile.texture_id), 0);
    assert!(
        atlas
            .get_or_insert_with(image, &mut || Ok(None))
            .unwrap()
            .is_none()
    );
    atlas.remove_where(&mut |_| true);
    assert_eq!(atlas.texture_bytes(mask.tile.texture_id), 0);
}

#[test]
fn paths_and_non_solid_fills_survive_scene_encoding() {
    use maui::{PaintedPath, PathBuilder, checkerboard, linear_gradient, px};
    let mut s = Scene::default();
    let mask = ContentMask {
        bounds: Bounds::new(point(px(0.), px(0.)), size(px(64.), px(64.))),
    };
    s.insert_primitive(Quad {
        bounds: mask.bounds.scale(2.),
        content_mask: mask.scale(2.),
        background: checkerboard(rgb(0x112233), 4.),
        ..Default::default()
    });
    let mut path = PathBuilder::fill();
    path.move_to(point(px(2.), px(1.)));
    path.line_to(point(px(50.), px(50.)));
    path.line_to(point(px(50.), px(1.)));
    path.close();
    s.insert_primitive(PaintedPath::new(
        path.build().unwrap(),
        2.,
        mask,
        linear_gradient(
            90.,
            maui::linear_color_stop(rgb(0xff0000), 0.),
            maui::linear_color_stop(rgb(0xff), 1.),
        ),
    ));
    s.finish();
    let mut frame = Frame::default();
    frame.encode(&s);
    assert!(frame.instances().len() >= 2);
}

#[test]
fn image_crop_and_pinned_pixels_survive_eviction_until_the_next_frame() {
    use maui::{
        AtlasKey, DevicePixels, ImageId, PlatformAtlas, PolychromeSprite, RenderImageParams,
    };
    use maui_renderer_webgl::Atlas;
    use std::{borrow::Cow, rc::Rc};

    let atlas = Rc::new(Atlas::default());
    let key = AtlasKey::Image(RenderImageParams {
        image_id: ImageId(83),
        frame_index: 0,
    });
    let pixels = size(DevicePixels(2), DevicePixels(1));
    let mut tile = atlas
        .get_or_insert_with(key.clone(), &mut || {
            Ok(Some((pixels, Cow::Owned(vec![1, 2, 3, 255, 4, 5, 6, 180]))))
        })
        .unwrap()
        .unwrap();
    tile.bounds.origin.x = DevicePixels(1);
    tile.bounds.size.width = DevicePixels(1);
    let bounds = Bounds::new(
        point(ScaledPixels(0.), ScaledPixels(0.)),
        size(ScaledPixels(10.), ScaledPixels(10.)),
    );
    let mut scene = Scene::default();
    scene.insert_primitive(PolychromeSprite {
        order: 0,
        pad: 0,
        tile,
        grayscale: true.into(),
        opacity: 0.5,
        bounds,
        content_mask: ContentMask { bounds },
        corner_radii: Default::default(),
    });
    scene.finish();
    let mut frame = Frame::with_atlas(atlas.clone());
    frame.encode(&scene);
    atlas.remove(&key);
    assert_eq!(frame.effects()[0][1], [1., 0., 1., 1.]);
    assert_eq!(frame.instances()[0][7], 0.5);
    assert_eq!(frame.texture(0).unwrap().4, &[3, 2, 1, 255, 6, 5, 4, 180]);
    frame.encode(&scene);
    assert!(frame.instances().is_empty() && frame.texture(0).is_none());
}

#[test]
fn gradients_preserve_their_angle_and_mark_hard_stops() {
    use maui::{linear_color_stop, linear_gradient};
    for (width, height) in [(100., 20.), (20., 100.)] {
        let bounds = Bounds::new(
            point(ScaledPixels(0.), ScaledPixels(0.)),
            size(ScaledPixels(width), ScaledPixels(height)),
        );
        for end in [0.25, 0.5, 1.] {
            let mut scene = Scene::default();
            scene.insert_primitive(Quad {
                bounds,
                content_mask: ContentMask { bounds },
                background: linear_gradient(
                    45.,
                    linear_color_stop(maui::red(), 0.5),
                    linear_color_stop(maui::blue(), end),
                ),
                ..Default::default()
            });
            scene.finish();
            let mut frame = Frame::default();
            frame.encode(&scene);
            let [x, y, offset, hard] = frame.effects()[0][2];
            assert!(x > 0. && (x + y).abs() < 1e-6);
            assert!((x * width * 0.5 + y * height * 0.5 + offset).abs() < 1e-6);
            assert_eq!(hard, if end <= 0.5 { 1. } else { 0. });
            assert!((x * width - y * height - if hard == 1. { 1. } else { 2. }).abs() < 1e-5);
        }
    }
}
