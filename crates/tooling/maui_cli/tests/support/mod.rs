use std::{
    fs,
    path::{Path, PathBuf},
};

// CI fetches the workspace lockfile. Let Cargo prune it for each standalone
// app instead of picking newer versions from a partially populated cache.
pub(super) fn offline_app(parent: &Path, name: &str) -> PathBuf {
    let app = parent.join(name);
    let lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../Cargo.lock");
    fs::copy(lock, app.join("Cargo.lock")).unwrap();
    app
}
