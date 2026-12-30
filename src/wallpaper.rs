use image::{DynamicImage, ImageReader, RgbaImage, imageops::FilterType};
use rustix::{
    fs::{self, CWD, Mode, OFlags, ResolveFlags},
    io::Errno,
};
use std::{fs::File, io::BufReader, path::Path};
pub fn fit_cover(img: DynamicImage, width: u32, height: u32) -> Result<RgbaImage, String> {
    if width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > 33_554_432
        || img.width() == 0
        || img.height() == 0
    {
        return Err("unsupported resolution".into());
    }
    let ratio = (width as f64 / height as f64).min(img.width() as f64 / img.height() as f64);
    let w = ((img.height() as f64 * ratio).round() as u32).clamp(1, img.width());
    let h = ((w as f64 * height as f64 / width as f64).round() as u32).clamp(1, img.height());
    let cropped = if (img.width(), img.height()) == (w, h) {
        img
    } else {
        img.crop_imm((img.width() - w) / 2, (img.height() - h) / 2, w, h)
    };
    if (cropped.width(), cropped.height()) == (width, height) {
        return Ok(cropped.into_rgba8());
    }
    Ok(cropped
        .resize_exact(width, height, FilterType::Triangle)
        .into_rgba8())
}
pub fn load(path: &Path, size: (u32, u32)) -> Result<RgbaImage, String> {
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOCTTY;
    let open = |resolve| fs::openat2(CWD, path, flags, Mode::empty(), resolve);
    let fd = match open(ResolveFlags::NO_SYMLINKS) {
        // The test session deliberately links its configured background into HOME.
        Err(Errno::LOOP) if crate::config::Config::read()?.wallpaper.as_deref() == Some(path) => {
            open(ResolveFlags::NO_MAGICLINKS)
        }
        result => result,
    }
    .map_err(|e| e.to_string())?;
    let file = File::from(fd);
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("wallpaper must be a regular file".into());
    }
    let mut reader = ImageReader::new(BufReader::new(file))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| e.to_string())?;
    fit_cover(img, size.0, size.1)
}
