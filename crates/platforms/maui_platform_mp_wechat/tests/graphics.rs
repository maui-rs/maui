//! Run the same view as the WebGL and Canvas pixel tests through a real MAUI window.
#[path = "graphics/ui.rs"]
mod ui;

use maui_platform_mp_wechat::{Page, Session};

impl Page for ui::AppView {}

#[test]
fn unchanged_artwork_reuses_textures_after_viewport_resize() {
    let mut page = Session::<ui::AppView>::default();
    page.input(2)
        .unwrap()
        .copy_from_slice(&[b'{' as u16, b'}' as u16]);
    page.dispatch(1, 320, 480).unwrap();

    let textures = |page: &Session<ui::AppView>| {
        let frame = page.drawing();
        (0..)
            .map_while(|slot| frame.texture(slot))
            .map(|(id, width, height, channels, bytes)| {
                assert_eq!(bytes.len(), (width * height * channels) as usize);
                (id, width, height, channels)
            })
            .collect::<Vec<_>>()
    };
    let first = textures(&page);
    // Both the rounded and grayscale draws sample the same source image.
    let images = first.iter().filter(|t| t.3 == 4).collect::<Vec<_>>();
    assert_eq!(images.len(), 2);
    assert_eq!(images[0], images[1]);
    // The SVG and the two paths have independent alpha masks.
    assert!(first.iter().filter(|t| t.3 == 1).count() >= 3);

    let before = page.frame();
    page.input(1).unwrap()[0] = b'1' as u16;
    page.dispatch(4, 360, 540).unwrap();
    assert_ne!(page.frame(), before);
    assert_eq!(textures(&page), first);
}
