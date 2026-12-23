use std::{env, fs, path::Path};

fn collect(root: &Path, dir: &Path, code: &mut String) {
    let mut paths: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|p| p.unwrap().path())
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect(root, &path, code)
        } else {
            let mut relative = path.strip_prefix(root).unwrap().to_owned();
            // Cargo can omit dotfiles from a package. Keep the template name visible.
            if relative.ends_with("gitignore") {
                relative.set_file_name(".gitignore");
            }
            let name = relative.to_str().unwrap().replace('\\', "/");
            code.push_str(&format!(
                "({name:?},include_str!({:?})),\n",
                path.canonicalize().unwrap()
            ));
        }
    }
}
fn main() {
    println!(
        "cargo:rustc-env=MAUI_CLI_HOST={}",
        env::var("TARGET").unwrap()
    );
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=templates");
    let mut code = String::from("&[\n");
    let root = Path::new("templates");
    collect(root, root, &mut code);
    code.push(']');
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("hosts.rs"),
        code,
    )
    .unwrap();
}
