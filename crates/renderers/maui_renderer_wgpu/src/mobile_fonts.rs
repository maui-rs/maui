//! Load read-only mobile system fonts without retaining unused font files.
use cosmic_text::fontdb::{Database, Source};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};
#[cfg(target_os = "android")]
use unicode_script::Script;

pub(crate) fn load(paths: Vec<PathBuf>) -> Database {
    let mut db = Database::new();
    let mut files = std::collections::BTreeSet::new();
    for path in paths {
        if path.is_dir() {
            if let Ok(entries) = fs::read_dir(path) {
                files.extend(entries.flatten().map(|entry| entry.path()).filter(|path| {
                    path.extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| {
                            ["ttf", "ttc", "otf", "otc"]
                                .iter()
                                .any(|suffix| ext.eq_ignore_ascii_case(suffix))
                        })
                }));
            }
        } else {
            files.insert(path);
        }
    }
    let mut read_only_dir = None;
    for file in files {
        // Mapping restrictions apply to a system directory. Avoid issuing
        // hundreds of denied mmap calls during application startup.
        if read_only_dir.is_some() && file.parent() == read_only_dir.as_deref() {
            index_readable_file(&mut db, &file);
        } else if let Err(error) = db.load_font_file(&file)
            && error.kind() == std::io::ErrorKind::PermissionDenied
        {
            read_only_dir = file.parent().map(Path::to_owned);
            index_readable_file(&mut db, &file);
        }
    }
    db
}

struct FileData {
    path: PathBuf,
    data: OnceLock<Vec<u8>>,
}

impl AsRef<[u8]> for FileData {
    fn as_ref(&self) -> &[u8] {
        self.data
            .get_or_init(|| fs::read(&self.path).unwrap_or_default())
    }
}

fn index_readable_file(db: &mut Database, file: &Path) {
    let Ok(bytes) = fs::read(file) else {
        return;
    };
    // Parse one file at a time. All faces in a collection share one deferred
    // read and the temporary bytes can be dropped after indexing.
    let mut metadata = Database::new();
    metadata.load_font_data(bytes);
    let source = Source::Binary(Arc::new(FileData {
        path: file.to_owned(),
        data: OnceLock::new(),
    }));
    for face in metadata.faces() {
        let mut face = face.clone();
        face.source = source.clone();
        db.push_face_info(face);
    }
}

// cosmic-text has no built-in Android fallback list. Select the localized
// face of the system CJK collection before trying arbitrary installed fonts.
#[cfg(target_os = "android")]
pub(crate) struct AndroidFallback;

#[cfg(target_os = "android")]
impl cosmic_text::Fallback for AndroidFallback {
    fn common_fallback(&self) -> &[&'static str] {
        &[
            "Noto Color Emoji",
            "Noto Sans Symbols",
            "Noto Sans Symbols 2",
        ]
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        &[]
    }

    fn script_fallback(&self, script: Script, locale: &str) -> &[&'static str] {
        match script {
            Script::Hiragana | Script::Katakana => &["Noto Sans CJK JP"],
            Script::Hangul => &["Noto Sans CJK KR"],
            Script::Han => match locale.split('-').next() {
                Some("ja") => &["Noto Sans CJK JP"],
                Some("ko") => &["Noto Sans CJK KR"],
                Some("zh") if locale.ends_with("-HK") => &["Noto Sans CJK HK", "Noto Sans CJK TC"],
                Some("zh") if locale.ends_with("-TW") || locale.contains("-Hant") => {
                    &["Noto Sans CJK TC"]
                }
                _ => &["Noto Sans CJK SC"],
            },
            Script::Arabic => &["Noto Naskh Arabic", "Noto Sans Arabic"],
            _ => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapped_and_readable_fonts_resolve_the_same_face() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../core/maui/test_fonts/MauiTestVariable.ttf");
        let mapped = load(vec![path.clone(), path.clone()]);
        let mut readable = Database::new();
        index_readable_file(&mut readable, &path);
        assert_eq!(mapped.faces().count(), 1);
        let expected = mapped.faces().next().unwrap();
        let face = readable.faces().next().unwrap();
        assert_eq!(face.post_script_name, expected.post_script_name);
        let expected_bytes = fs::read(&path).unwrap();
        assert_eq!(
            readable.with_face_data(face.id, |data, index| {
                assert_eq!(index, expected.index);
                assert_eq!(data, expected_bytes);
            }),
            Some(())
        );
    }
}
