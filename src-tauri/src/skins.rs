use std::fs;
use std::path::Path;

use anyhow::Result;

const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Validates a local PNG skin file (checking the 8-byte PNG magic signature) and returns
/// `Some("data:image/png;base64,...")`, or `Ok(None)` if the path is empty or not a valid PNG.
pub fn read_local_skin_data_url(skin_path: &str) -> Result<Option<String>> {
    let trimmed = skin_path.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    let path = Path::new(trimmed);
    if !path.is_file() {
        return Ok(None);
    }

    let bytes = fs::read(path)?;
    if bytes.len() < PNG_MAGIC.len() || &bytes[..PNG_MAGIC.len()] != PNG_MAGIC {
        return Ok(None);
    }

    Ok(Some(format!(
        "data:image/png;base64,{}",
        base64_encode(&bytes)
    )))
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_local_skin_data_url_valid_and_invalid() {
        let tmp = std::env::temp_dir().join(format!("ume-skin-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();

        let valid_png = tmp.join("skin.png");
        let mut bytes = PNG_MAGIC.to_vec();
        bytes.extend_from_slice(&[1, 2, 3, 4]);
        fs::write(&valid_png, &bytes).unwrap();

        let data_url = read_local_skin_data_url(valid_png.to_str().unwrap())
            .unwrap()
            .unwrap();
        assert!(data_url.starts_with("data:image/png;base64,"));

        let invalid_file = tmp.join("not_a_png.png");
        fs::write(&invalid_file, b"hello world").unwrap();
        assert!(read_local_skin_data_url(invalid_file.to_str().unwrap())
            .unwrap()
            .is_none());

        assert!(read_local_skin_data_url("").unwrap().is_none());
        let _ = fs::remove_dir_all(&tmp);
    }
}
