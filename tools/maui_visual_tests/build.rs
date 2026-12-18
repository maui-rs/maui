fn main() {
    // Cargo exposes the source directory from maui's links metadata to this build script.
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(feature = "test-support")]
    {
        println!("cargo::rerun-if-env-changed=DEP_MAUI_ROOT");
        let root = std::env::var("DEP_MAUI_ROOT").expect("maui must export its asset directory");
        println!("cargo::rustc-env=DEP_MAUI_ROOT={root}");
    }
}
