fn main() {
    if let Err(error) = maui_build::generate_app() {
        panic!("MAUI app configuration failed: {error:#}");
    }
}
