// Shared Render fixture. The same Scene is read back from WebGL 1/2 and 2D.
use maui::{
    BorderStyle, Bounds, BoxShadow, ColorSpace, Corners, Edges, ImageFrame, PathBuilder,
    RenderImage, TransformationMatrix, UnderlineStyle, Window, canvas, checkerboard, div, fill,
    linear_color_stop, linear_gradient, pattern_slash, point, prelude::*, px, quad, rgb, size,
};
use std::sync::Arc;

pub(crate) struct AppView(Arc<RenderImage>);
impl Default for AppView {
    fn default() -> Self {
        let pixels = vec![
            0, 64, 240, 255, 224, 96, 0, 255, 12, 168, 50, 255, 14, 45, 197, 255,
        ];
        let frame = ImageFrame::from_bgra(2, 2, pixels, Default::default()).unwrap();
        Self(Arc::new(RenderImage::from_frames([frame])))
    }
}
impl Render for AppView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let image = self.0.clone();
        div()
            .size_full()
            .bg(rgb(0xffffff))
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, cx| paint(image, window, cx),
                )
                .w(px(320.))
                .h(px(390.)),
            )
            .child(
                div()
                    .pl(px(16.))
                    .text_size(px(18.))
                    .font_weight(maui::FontWeight::BOLD)
                    .text_color(rgb(0x182340))
                    .child("MAUI  中文  e\u{301}  👩‍💻  مرحبا  नमस्ते"),
            )
    }
}

fn paint(image: Arc<RenderImage>, window: &mut Window, cx: &mut maui::App) {
    let pt = |x, y| point(px(x), px(y));
    let rect = |x, y, w, h| Bounds::new(pt(x, y), size(px(w), px(h)));
    let blue = rgb(0x165de8);
    let gradient = linear_gradient(
        90.,
        linear_color_stop(rgb(0xff0000), 0.),
        linear_color_stop(rgb(0x0000ff), 1.),
    );
    window.paint_quad(fill(rect(16., 16., 136., 48.), gradient));
    window.paint_quad(fill(
        rect(168., 16., 136., 48.),
        gradient.color_space(ColorSpace::Oklab),
    ));
    window.paint_quad(fill(rect(16., 80., 136., 48.), checkerboard(blue, 16.)));
    window.paint_quad(fill(
        rect(168., 80., 136., 48.),
        pattern_slash(blue, 6., 10.),
    ));
    let mut path = PathBuilder::fill();
    for r in [rect(16., 144., 88., 80.), rect(36., 164., 48., 40.)] {
        path.add_polygon(
            &[r.origin, r.top_right(), r.bottom_right(), r.bottom_left()],
            true,
        );
    }
    window.paint_path(path.build().unwrap(), gradient);
    let mut curve = PathBuilder::stroke(px(6.));
    curve.move_to(pt(120., 184.));
    curve.cubic_bezier_to(pt(202., 184.), pt(146., 94.), pt(176., 274.));
    window.paint_path(curve.build().unwrap(), blue);
    let svg=br#"<svg viewBox="0 0 80 80" xmlns="http://www.w3.org/2000/svg"><path d="M40 2 L78 78 H2 Z"/></svg>"#;
    let shift = pt(8., 0.).scale(window.scale_factor());
    window
        .paint_svg(
            rect(216., 144., 80., 80.),
            "mark.svg".into(),
            Some(svg),
            TransformationMatrix::unit().translate(shift),
            rgb(0x10975d).into(),
            cx,
        )
        .unwrap();
    let img = rect(16., 240., 80., 72.);
    window
        .paint_image(img, img, px(12.).into(), image.clone(), 0, false)
        .unwrap();
    let gray = rect(112., 240., 80., 72.);
    window
        .paint_image(gray, gray, px(0.).into(), image, 0, true)
        .unwrap();
    let panel = rect(208., 240., 96., 72.);
    let radii = Corners {
        top_left: px(24.),
        top_right: px(0.),
        bottom_left: px(0.),
        bottom_right: px(24.),
    };
    window.paint_drop_shadows(
        panel,
        radii,
        &[BoxShadow::new(px(0.), px(4.), rgb(0x41576b).into()).blur_radius(px(8.))],
    );
    window.paint_quad(quad(
        panel,
        radii,
        rgb(0xd8e5ff),
        Edges {
            top: px(2.),
            right: px(6.),
            bottom: px(4.),
            left: px(0.),
        },
        blue,
        BorderStyle::Solid,
    ));
    let border = rect(16., 332., 288., 42.);
    window.paint_quad(quad(
        border,
        px(6.),
        rgb(0xffffff),
        px(3.),
        blue,
        BorderStyle::Dashed,
    ));
    window.paint_inset_shadows(
        border,
        px(6.).into(),
        &[BoxShadow::new(px(0.), px(4.), rgb(0x7080a0).into())
            .blur_radius(px(8.))
            .inset()],
    );
    window.paint_underline(
        pt(32., 348.),
        px(256.),
        &UnderlineStyle {
            thickness: px(2.),
            wavy: true,
            color: Some(blue.into()),
        },
    );
}
