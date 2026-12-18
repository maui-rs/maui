//! Generate platform resources from a single PNG. Only write inside staging
//! or Cargo's OUT_DIR, never into the application's platform sources.
use super::build::run;
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ImageFormat, ImageReader};
use serde_json::json;
use std::{env, fs, io::Cursor, path::Path, process::Command};

pub(super) struct Icon(DynamicImage);

impl Icon {
    pub(super) fn load(path: &Path) -> Result<Self> {
        let read = || -> Result<_> {
            let mut reader = ImageReader::open(path)?;
            reader.set_format(ImageFormat::Png);
            let (w, h) = reader.into_dimensions()?;
            ensure!(
                w == h && (1..=4096).contains(&w),
                "expected a square PNG up to 4096 pixels"
            );
            let mut reader = ImageReader::open(path)?;
            reader.set_format(ImageFormat::Png);
            Ok(Self(reader.decode()?))
        };
        read().with_context(|| format!("reading icon {}", path.display()))
    }
    fn png(&self, side: u32) -> Result<Vec<u8>> {
        let mut output = Cursor::new(Vec::new());
        self.0
            .thumbnail_exact(side, side)
            .write_to(&mut output, ImageFormat::Png)?;
        Ok(output.into_inner())
    }
    fn save(&self, path: &Path, side: u32) -> Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, self.png(side)?)?;
        Ok(())
    }
    pub(super) fn android(&self, root: &Path) -> Result<()> {
        for (density, side) in [
            ("mdpi", 48),
            ("hdpi", 72),
            ("xhdpi", 96),
            ("xxhdpi", 144),
            ("xxxhdpi", 192),
        ] {
            self.save(
                &root.join(format!("res/mipmap-{density}/maui_icon.png")),
                side,
            )?;
        }
        Ok(())
    }
    pub(super) fn ohos(&self, root: &Path) -> Result<()> {
        let dir = root.join("AppScope/resources/base/media");
        let svg = dir.join("app_icon.svg");
        if svg.is_file() {
            fs::remove_file(svg)?;
        }
        self.save(&dir.join("app_icon.png"), 512)
    }
    pub(super) fn web(&self, root: &Path) -> Result<()> {
        self.save(&root.join("favicon.png"), 64)
    }
    pub(super) fn unix(&self, share: &Path, name: &str) -> Result<()> {
        for n in [48, 128, 256] {
            self.save(
                &share.join(format!("icons/hicolor/{n}x{n}/apps/{name}.png")),
                n,
            )?;
        }
        Ok(())
    }
    pub(super) fn msix(&self, root: &Path) -> Result<()> {
        for (file, n) in [("StoreLogo", 50), ("Small", 44), ("Large", 150)] {
            self.save(&root.join(format!("Assets/{file}.png")), n)?;
        }
        Ok(())
    }

    fn ico(&self) -> Result<Vec<u8>> {
        let sizes = [16, 24, 32, 48, 64, 128, 256];
        let mut head = vec![0, 0, 1, 0, sizes.len() as u8, 0];
        let start = 6 + sizes.len() * 16;
        let mut data = Vec::new();
        for side in sizes {
            let bytes = self.png(side)?;
            // Zero encodes a 256-pixel dimension in ICONDIRENTRY.
            head.extend([side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
            head.extend((bytes.len() as u32).to_le_bytes());
            head.extend(((start + data.len()) as u32).to_le_bytes());
            data.extend(bytes);
        }
        head.extend(data);
        Ok(head)
    }

    pub(super) fn macos(&self, contents: &Path) -> Result<()> {
        let dir = contents.join("Resources");
        fs::create_dir_all(&dir)?;
        let mut icon = b"icns\0\0\0\0".to_vec();
        for (tag, side) in [
            (b"icp4", 16),
            (b"icp5", 32),
            (b"ic07", 128),
            (b"ic08", 256),
            (b"ic09", 512),
            (b"ic10", 1024),
            (b"ic11", 32),
            (b"ic12", 64),
            (b"ic13", 256),
            (b"ic14", 512),
        ] {
            let data = self.png(side)?;
            icon.extend(tag);
            icon.extend((data.len() as u32 + 8).to_be_bytes());
            icon.extend(data);
        }
        let length = icon.len() as u32;
        icon[4..8].copy_from_slice(&length.to_be_bytes());
        fs::write(dir.join("AppIcon.icns"), icon)?;
        Ok(())
    }

    pub(super) fn ios(&self, root: &Path, bundle: &Path, sdk: &str, minimum: &str) -> Result<()> {
        let assets = root.join("Assets.xcassets");
        let catalog = assets.join("AppIcon.appiconset");
        fs::create_dir_all(&catalog)?;
        let info = json!({"version":1,"author":"MAUI"});
        fs::write(
            assets.join("Contents.json"),
            json!({"info":info}).to_string(),
        )?;
        let mut images = Vec::new();
        let icon = Self(DynamicImage::ImageRgb8(self.0.to_rgb8()));
        for (idiom, points, scales) in [
            ("iphone", &[20., 29., 40., 60.][..], &[2, 3][..]),
            ("ipad", &[20., 29., 40., 76.], &[1, 2]),
            ("ipad", &[83.5], &[2]),
            ("ios-marketing", &[1024.], &[1]),
        ] {
            for pt in points {
                for scale in scales {
                    let side = (*pt * (*scale as f64)) as u32;
                    let filename = format!("{idiom}-{pt}@{scale}x.png");
                    icon.save(&catalog.join(&filename), side)?;
                    images.push(json!({"idiom":idiom,"size":format!("{pt}x{pt}"),"scale":format!("{scale}x"),"filename":filename}));
                }
            }
        }
        fs::write(
            catalog.join("Contents.json"),
            json!({"info":info,"images":images}).to_string(),
        )?;
        let partial = root.join("icon.plist");
        run(Command::new("xcrun")
            .args(["actool", "--compile"])
            .arg(bundle)
            .args([
                "--app-icon",
                "AppIcon",
                "--platform",
                sdk,
                "--target-device",
                "iphone",
                "--target-device",
                "ipad",
                "--minimum-deployment-target",
                minimum,
                "--output-partial-info-plist",
            ])
            .arg(&partial)
            .arg(assets))?;
        run(Command::new("/usr/libexec/PlistBuddy")
            .current_dir(root)
            .args(["-c", "Merge icon.plist"])
            .arg(bundle.join("Info.plist")))
    }
}

pub(super) fn windows_exe(path: &Path, out: &Path) -> Result<()> {
    fs::write(out.join("app.ico"), Icon::load(path)?.ico()?)?;
    fs::write(out.join("app.rc"), "1 ICON \"app.ico\"\n")?;
    let resource = if env::var("CARGO_CFG_TARGET_ENV")? == "msvc" {
        let target = env::var("TARGET")?;
        let mut cmd =
            cc::windows_registry::find(&target, "rc.exe").unwrap_or_else(|| Command::new("rc.exe"));
        run(cmd
            .current_dir(out)
            .args(["/nologo", "/fo", "app.res", "app.rc"]))?;
        "app.res"
    } else {
        let tool = env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
        run(Command::new(tool)
            .current_dir(out)
            .args(["-i", "app.rc", "-O", "coff", "-o", "app.o"]))?;
        "app.o"
    };
    println!("cargo:rustc-link-arg-bins={}", out.join(resource).display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_icon_outputs_are_scaled_and_packaged_without_touching_the_source() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let file = root.join("source.png");
        image::RgbImage::from_pixel(128, 128, image::Rgb([15, 40, 190])).save(&file)?;
        let original = fs::read(&file)?;
        let icon = Icon::load(&file)?;
        icon.msix(root)?;
        icon.android(root)?;
        icon.unix(root, "sample")?;
        icon.web(root)?;
        icon.macos(root)?;
        icon.ohos(root)?;
        for (path, n) in [
            ("Assets/Small.png", 44),
            ("Assets/Large.png", 150),
            ("res/mipmap-xxxhdpi/maui_icon.png", 192),
            ("icons/hicolor/256x256/apps/sample.png", 256),
            ("AppScope/resources/base/media/app_icon.png", 512),
            ("favicon.png", 64),
        ] {
            let im = image::open(root.join(path))?.into_rgb8();
            assert_eq!(im.dimensions(), (n, n));
            assert_eq!(im.get_pixel(0, 0).0, [15, 40, 190]);
        }
        let icns = fs::read(root.join("Resources/AppIcon.icns"))?;
        assert_eq!(&icns[..4], b"icns");
        assert_eq!(
            u32::from_be_bytes(icns[4..8].try_into()?) as usize,
            icns.len()
        );
        let ico = icon.ico()?;
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 7, 0]);
        for entry in ico[6..6 + 16 * 7].chunks_exact(16) {
            let length = u32::from_le_bytes(entry[8..12].try_into()?) as usize;
            let start = u32::from_le_bytes(entry[12..16].try_into()?) as usize;
            let decoded = image::load_from_memory(&ico[start..start + length])?;
            let side = if entry[0] == 0 { 256 } else { entry[0] as u32 };
            assert_eq!((decoded.width(), decoded.height()), (side, side));
        }
        assert_eq!(fs::read(&file)?, original);
        image::RgbImage::new(8, 10).save(&file)?;
        assert!(Icon::load(&file).is_err());
        Ok(())
    }
}
