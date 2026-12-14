use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

const MAX_BACKGROUND_BYTES: u64 = 32 * 1024 * 1024;

fn mime_for_extension(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "bmp" => Some("image/bmp"),
        _ => None,
    }
}

/// Copies a user-selected image into `<app_data_dir>/backgrounds/background.<ext>` and returns
/// the persisted path. Keeping a private copy means the background survives the original file
/// being moved or deleted.
pub fn save_background_image(base_dir: &Path, source_path: &str) -> Result<String> {
    let src = Path::new(source_path.trim());
    if !src.is_file() {
        anyhow::bail!("Không tìm thấy file ảnh nền: {}", source_path);
    }

    let metadata = fs::metadata(src)
        .with_context(|| format!("Không đọc được file ảnh: {}", src.display()))?;
    if metadata.len() > MAX_BACKGROUND_BYTES {
        anyhow::bail!("Ảnh nền quá lớn (tối đa 32 MB)");
    }

    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .ok_or_else(|| anyhow::anyhow!("File ảnh nền không có phần mở rộng hợp lệ"))?;
    if mime_for_extension(&ext).is_none() {
        anyhow::bail!("Định dạng ảnh nền không hỗ trợ (dùng PNG, JPG, WEBP, GIF hoặc BMP)");
    }

    let dir = base_dir.join("backgrounds");
    fs::create_dir_all(&dir)?;

    // Use a unique file per choice so an unsaved settings draft never breaks the currently
    // saved background, then prune older copies (keep the 5 most recent).
    let stem = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dest: PathBuf = dir.join(format!("background-{}.{}", stem, ext));
    fs::copy(src, &dest)
        .with_context(|| format!("Không lưu được ảnh nền vào {}", dest.display()))?;

    if let Ok(entries) = fs::read_dir(&dir) {
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if !path.is_file() || path == dest {
                    return None;
                }
                let modified = entry.metadata().ok()?.modified().ok()?;
                Some((modified, path))
            })
            .collect();
        if files.len() > 4 {
            files.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, path) in files.into_iter().skip(4) {
                let _ = fs::remove_file(path);
            }
        }
    }

    Ok(dest.to_string_lossy().to_string())
}

/// Reads a persisted background image and returns a browser-safe data URL.
pub fn read_image_data_url(path: &str) -> Result<Option<String>> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let p = Path::new(trimmed);
    if !p.is_file() {
        return Ok(None);
    }
    let metadata = fs::metadata(p)?;
    if metadata.len() > MAX_BACKGROUND_BYTES {
        return Ok(None);
    }
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let Some(mime) = mime_for_extension(ext) else {
        return Ok(None);
    };
    let bytes = fs::read(p)?;
    Ok(Some(format!(
        "data:{};base64,{}",
        mime,
        crate::skins::base64_encode(&bytes)
    )))
}
