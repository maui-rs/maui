#[test]
fn test_derive_render() {
    use maui_macros::Render;

    #[derive(Render)]
    struct _Element;
}
