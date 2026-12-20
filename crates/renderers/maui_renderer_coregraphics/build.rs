fn main() {
    println!("cargo:rerun-if-changed=src/canvas.c");
    if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        cc::Build::new().file("src/canvas.c").compile("maui_canvas");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
    }
}
