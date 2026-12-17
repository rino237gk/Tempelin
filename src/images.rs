use std::fs;
use std::path::{Component, Path, PathBuf};

use eframe::egui;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, RgbaImage};
use uuid::Uuid;

use crate::models::Note;

const MAX_IMAGE_DIMENSION: u32 = 1280;

/// Resolves the root Tempelin app data directory (`%APPDATA%\Tempelin`) from `notes.json` path.
pub fn data_dir_from_storage_path(storage_path: &Path) -> PathBuf {
    storage_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Safely resolves a relative path (e.g. `"images/<uuid>.png"`) inside `data_dir`, rejecting traversal.
pub fn resolve_image_path(data_dir: &Path, rel_path: &str) -> Option<PathBuf> {
    let rel = Path::new(rel_path);
    if rel.is_absolute() || rel_path.trim().is_empty() {
        return None;
    }
    for comp in rel.components() {
        match comp {
            Component::Normal(_) => {}
            _ => return None,
        }
    }
    Some(data_dir.join(rel))
}

/// Returns `true` for supported raster image file extensions.
pub fn is_supported_image_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "bmp" | "webp"
    )
}

/// Downscales if larger than 1280 px, writes `<data_dir>/images/<uuid>.png`, and returns `"images/<uuid>.png"`.
pub fn save_dynamic_image_as_png(data_dir: &Path, mut img: DynamicImage) -> Result<String, String> {
    if img.width() > MAX_IMAGE_DIMENSION || img.height() > MAX_IMAGE_DIMENSION {
        img = img.resize(MAX_IMAGE_DIMENSION, MAX_IMAGE_DIMENSION, FilterType::Triangle);
    }

    let images_dir = data_dir.join("images");
    fs::create_dir_all(&images_dir)
        .map_err(|e| format!("Gagal membuat folder images: {e}"))?;

    let filename = format!("{}.png", Uuid::new_v4());
    let dest = images_dir.join(&filename);
    img.save_with_format(&dest, ImageFormat::Png)
        .map_err(|e| format!("Gagal menyimpan gambar PNG: {e}"))?;

    Ok(format!("images/{filename}"))
}

/// Saves raw RGBA8 pixel buffers as a resized PNG under `<data_dir>/images/`.
pub fn save_rgba_as_png(
    data_dir: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<String, String> {
    let expected = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    if width == 0 || height == 0 || rgba.len() < expected {
        return Err("Data piksel gambar clipboard tidak valid.".to_owned());
    }
    let buf = RgbaImage::from_raw(width, height, rgba[..expected].to_vec())
        .ok_or_else(|| "Gagal membentuk buffer gambar RGBA.".to_owned())?;
    save_dynamic_image_as_png(data_dir, DynamicImage::ImageRgba8(buf))
}

/// Loads an image file from disk and saves a normalized PNG copy into `<data_dir>/images/`.
pub fn import_image_file(data_dir: &Path, src_path: &Path) -> Result<String, String> {
    let img = image::open(src_path).map_err(|e| format!("Gagal membuka gambar: {e}"))?;
    save_dynamic_image_as_png(data_dir, img)
}

/// Decodes raw dropped image bytes and saves a normalized PNG copy into `<data_dir>/images/`.
pub fn import_image_bytes(data_dir: &Path, bytes: &[u8]) -> Result<String, String> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| format!("Format gambar tidak didukung: {e}"))?;
    save_dynamic_image_as_png(data_dir, img)
}

/// Reads an image from the system clipboard if available (`Ok(None)` when clipboard holds text or is empty).
pub fn try_paste_clipboard_image(data_dir: &Path) -> Result<Option<String>, String> {
    let mut clipboard = match arboard::Clipboard::new() {
        Ok(cb) => cb,
        Err(_) => return Ok(None),
    };
    match clipboard.get_image() {
        Ok(img_data) => {
            let rel = save_rgba_as_png(
                data_dir,
                img_data.width as u32,
                img_data.height as u32,
                img_data.bytes.as_ref(),
            )?;
            Ok(Some(rel))
        }
        Err(arboard::Error::ContentNotAvailable) => Ok(None),
        Err(_) => Ok(None),
    }
}

/// Lazily decodes a stored PNG image into `egui::ColorImage` only when the note is visible.
pub fn load_color_image(data_dir: &Path, rel_path: &str) -> Result<egui::ColorImage, String> {
    let path = resolve_image_path(data_dir, rel_path)
        .ok_or_else(|| "Path gambar tidak valid.".to_owned())?;
    let img = image::open(&path).map_err(|e| format!("Gagal memuat gambar: {e}"))?;
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

/// Deletes an image file from disk if no remaining note still references `rel_path`.
pub fn delete_image_if_unreferenced(data_dir: &Path, rel_path: &str, all_notes: &[Note]) {
    let still_used = all_notes
        .iter()
        .any(|note| note.images.iter().any(|p| p == rel_path));
    if still_used {
        return;
    }
    if let Some(full_path) = resolve_image_path(data_dir, rel_path) {
        let _ = fs::remove_file(full_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tempelin_img_test_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("create temp image test dir");
        dir
    }

    #[test]
    fn resolve_image_path_rejects_traversal_and_absolute_paths() {
        let base = Path::new(r"C:\AppData\Tempelin");
        assert!(resolve_image_path(base, "images/abc.png").is_some());
        assert!(resolve_image_path(base, "../secret.png").is_none());
        assert!(resolve_image_path(base, r"C:\Windows\win.ini").is_none());
        assert!(resolve_image_path(base, "").is_none());
    }

    #[test]
    fn save_downscales_loads_and_gc_removes_unreferenced_images() {
        let dir = temp_dir();
        // Large 1600x400 image should downscale proportionally to 1280x320
        let rgba = vec![180u8; 1600 * 400 * 4];
        let rel = save_rgba_as_png(&dir, 1600, 400, &rgba).expect("save png");
        assert!(rel.starts_with("images/"));

        let loaded = load_color_image(&dir, &rel).expect("load ColorImage");
        assert_eq!(loaded.size, [1280, 320]);

        let full = resolve_image_path(&dir, &rel).expect("resolved path");
        assert!(full.exists());

        let mut note = Note::new("yellow", 0);
        note.add_image(rel.clone());
        let notes_keeping = vec![note];
        delete_image_if_unreferenced(&dir, &rel, &notes_keeping);
        assert!(full.exists(), "should keep image while still referenced");

        delete_image_if_unreferenced(&dir, &rel, &[]);
        assert!(!full.exists(), "should delete image once unreferenced");

        let _ = fs::remove_dir_all(&dir);
    }
}
