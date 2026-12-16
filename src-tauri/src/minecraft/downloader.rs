use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::future::join_all;
use serde::Serialize;
use sha1::{Digest, Sha1};
use tauri::{AppHandle, Emitter};
use tokio::sync::Semaphore;
use zip::ZipArchive;

#[derive(Debug, Clone)]
pub struct DownloadTask {
    pub url: String,
    pub dest_path: PathBuf,
    pub expected_sha1: Option<String>,
    pub expected_size: Option<u64>,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchDownloadProgress {
    task_id: String,
    stage: String,
    file: String,
    completed: usize,
    total: usize,
    percent: f64,
}

/// Computes lowercase hex SHA-1 digest of a file on disk.
pub fn file_sha1(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha1::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Returns true if `path` already exists and satisfies `expected_sha1` (if provided).
pub fn is_file_valid(path: &Path, expected_sha1: Option<&str>) -> bool {
    is_file_valid_with_size(path, expected_sha1, None)
}

/// Fast-path file validation: if `expected_size` is `Some(sz)` (`sz > 0`) and on-disk length
/// equals `sz`, skips expensive SHA-1 re-hashing of already-downloaded files.
pub fn is_file_valid_with_size(
    path: &Path,
    expected_sha1: Option<&str>,
    expected_size: Option<u64>,
) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    if let Some(sz) = expected_size {
        if sz > 0 {
            return meta.len() == sz;
        }
    }
    match expected_sha1 {
        Some(expected) if !expected.is_empty() => file_sha1(path)
            .map(|actual| actual.eq_ignore_ascii_case(expected))
            .unwrap_or(false),
        _ => meta.len() > 0,
    }
}

/// Executes a batch of downloads in parallel respecting `concurrency`, with SHA-1 skip-if-exists and retries.
pub async fn download_files_parallel(
    app: Option<&AppHandle>,
    http_client: &reqwest::Client,
    tasks: Vec<DownloadTask>,
    concurrency: u32,
    task_id: &str,
    stage: &str,
) -> Result<()> {
    let total = tasks.len();
    if total == 0 {
        return Ok(());
    }

    let permits = concurrency.clamp(1, 32) as usize;
    let semaphore = Arc::new(Semaphore::new(permits));
    let completed = Arc::new(AtomicUsize::new(0));
    let app_owned = app.cloned();
    let task_id_arc = Arc::new(task_id.to_string());
    let stage_arc = Arc::new(stage.to_string());

    let futures = tasks.into_iter().map(|task| {
        let sem = Arc::clone(&semaphore);
        let client = http_client.clone();
        let completed_counter = Arc::clone(&completed);
        let app_clone = app_owned.clone();
        let tid = Arc::clone(&task_id_arc);
        let stg = Arc::clone(&stage_arc);

        async move {
            let _permit = sem.acquire().await.context("Download semaphore closed")?;

            // Check cache before hitting network
            let dest_check = task.dest_path.clone();
            let sha_check = task.expected_sha1.clone();
            let size_check = task.expected_size;
            let already_valid = tokio::task::spawn_blocking(move || {
                is_file_valid_with_size(&dest_check, sha_check.as_deref(), size_check)
            })
            .await
            .unwrap_or(false);

            if !already_valid {
                download_single_with_retry(&client, &task).await?;
            }

            let done = completed_counter.fetch_add(1, Ordering::Relaxed) + 1;
            if let Some(ref handle) = app_clone {
                // Emit every file for small batches, or every 8 files + final for large asset batches
                if total <= 40 || done % 8 == 0 || done == total {
                    let percent = (done as f64 / total as f64) * 100.0;
                    let _ = handle.emit(
                        "download-progress",
                        BatchDownloadProgress {
                            task_id: (*tid).clone(),
                            stage: (*stg).clone(),
                            file: task.label.clone(),
                            completed: done,
                            total,
                            percent,
                        },
                    );
                }
            }

            Ok::<(), anyhow::Error>(())
        }
    });

    let results = join_all(futures).await;
    for res in results {
        res?;
    }

    Ok(())
}

async fn download_single_with_retry(
    client: &reqwest::Client,
    task: &DownloadTask,
) -> Result<()> {
    let mut last_err: Option<anyhow::Error> = None;

    for attempt in 1..=3u32 {
        match download_single_once(client, task).await {
            Ok(()) => return Ok(()),
            Err(err) => {
                last_err = Some(err);
                if attempt < 3 {
                    tokio::time::sleep(Duration::from_millis(300 * attempt as u64)).await;
                }
            }
        }
    }

    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("Failed to download {}", task.url)))
}

async fn download_single_once(client: &reqwest::Client, task: &DownloadTask) -> Result<()> {
    if let Some(parent) = task.dest_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create directory: {}", parent.display()))?;
    }

    let resp = client
        .get(&task.url)
        .send()
        .await
        .with_context(|| format!("HTTP request failed for {}", task.url))?
        .error_for_status()
        .with_context(|| format!("HTTP error status for {}", task.url))?;

    let bytes = resp
        .bytes()
        .await
        .with_context(|| format!("Failed to read response bytes for {}", task.url))?;

    if let Some(ref expected) = task.expected_sha1 {
        if !expected.is_empty() {
            let mut hasher = Sha1::new();
            hasher.update(&bytes);
            let actual = hex::encode(hasher.finalize());
            if !actual.eq_ignore_ascii_case(expected) {
                anyhow::bail!(
                    "SHA-1 mismatch for {}: expected {}, got {}",
                    task.label,
                    expected,
                    actual
                );
            }
        }
    }

    let base_name = task
        .dest_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let tmp_path = task.dest_path.with_file_name(format!(
        "{}.part.{}",
        base_name,
        uuid::Uuid::new_v4().simple()
    ));
    tokio::fs::write(&tmp_path, &bytes)
        .await
        .with_context(|| format!("Failed to write temp file: {}", tmp_path.display()))?;
    if task.dest_path.exists() {
        let _ = tokio::fs::remove_file(&task.dest_path).await;
    }
    if let Err(err) = tokio::fs::rename(&tmp_path, &task.dest_path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(err).with_context(|| {
            format!("Failed to move temp file to {}", task.dest_path.display())
        });
    }

    Ok(())
}

/// Extracts native libraries (`.dll` on Windows, `.so` on Linux, `.dylib` on macOS) from JARs into `natives_dir`.
/// Cleans `natives_dir` first so stale or wrong-arch binaries from prior launches are removed.
pub fn extract_native_jars(native_jars: &[PathBuf], natives_dir: &Path) -> Result<usize> {
    if natives_dir.exists() {
        let _ = fs::remove_dir_all(natives_dir);
    }
    fs::create_dir_all(natives_dir)
        .with_context(|| format!("Failed to create natives dir: {}", natives_dir.display()))?;

    let native_ext = if cfg!(target_os = "windows") {
        ".dll"
    } else if cfg!(target_os = "macos") {
        ".dylib"
    } else {
        ".so"
    };

    let mut extracted_count = 0usize;

    for jar_path in native_jars {
        if !jar_path.is_file() {
            continue;
        }
        let file = match File::open(jar_path) {
            Ok(f) => f,
            Err(_) => continue,
        };
        let mut archive = match ZipArchive::new(file) {
            Ok(a) => a,
            Err(_) => continue,
        };

        for i in 0..archive.len() {
            let mut entry = match archive.by_index(i) {
                Ok(e) => e,
                Err(_) => continue,
            };
            if entry.is_dir() {
                continue;
            }
            let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let name_str = enclosed.to_string_lossy();
            if name_str.starts_with("META-INF") {
                continue;
            }
            if !name_str.to_lowercase().ends_with(native_ext) {
                continue;
            }

            // Place native binaries directly in natives_dir by filename (standard LWJGL expectation)
            let Some(file_name) = enclosed.file_name() else {
                continue;
            };
            let out_path = natives_dir.join(file_name);
            if let Ok(mut out_file) = File::create(&out_path) {
                if std::io::copy(&mut entry, &mut out_file).is_ok() {
                    extracted_count += 1;
                }
            }
        }
    }

    Ok(extracted_count)
}

const NATIVES_STAMP_FILE: &str = ".ume-natives-stamp";

fn compute_native_jars_stamp(native_jars: &[PathBuf]) -> String {
    let mut entries: Vec<(String, u64, u64)> = native_jars
        .iter()
        .filter_map(|p| {
            let meta = fs::metadata(p).ok()?;
            if !meta.is_file() {
                return None;
            }
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let mtime_secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            Some((name, meta.len(), mtime_secs))
        })
        .collect();
    entries.sort();
    entries
        .into_iter()
        .map(|(name, len, mtime)| format!("{}|{}|{}", name, len, mtime))
        .collect::<Vec<_>>()
        .join("\n")
}

fn count_native_binaries(natives_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(natives_dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            e.path().is_file() && {
                let name = e.file_name().to_string_lossy().to_lowercase();
                name.ends_with(".dll") || name.ends_with(".so") || name.ends_with(".dylib")
            }
        })
        .count()
}

/// Stamp-cached native extraction: skips deleting and re-extracting `natives_dir` when
/// `native_jars` (sorted filename, byte size, mtime) match `.ume-natives-stamp` and at
/// least one native binary already exists in `natives_dir`.
pub fn extract_native_jars_cached(native_jars: &[PathBuf], natives_dir: &Path) -> Result<usize> {
    let stamp = compute_native_jars_stamp(native_jars);
    let stamp_path = natives_dir.join(NATIVES_STAMP_FILE);

    if let Ok(existing_stamp) = fs::read_to_string(&stamp_path) {
        if existing_stamp == stamp {
            let existing_count = count_native_binaries(natives_dir);
            if existing_count > 0 {
                return Ok(existing_count);
            }
        }
    }

    let extracted = extract_native_jars(native_jars, natives_dir)?;
    let _ = fs::write(&stamp_path, stamp);
    Ok(extracted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn native_test_filename() -> &'static str {
        if cfg!(target_os = "windows") {
            "lwjgl_test.dll"
        } else if cfg!(target_os = "macos") {
            "liblwjgl_test.dylib"
        } else {
            "liblwjgl_test.so"
        }
    }

    fn write_test_native_jar(jar_path: &Path, entry_name: &str, payload: &[u8]) {
        let file = File::create(jar_path).expect("create test jar");
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file(entry_name, SimpleFileOptions::default())
            .expect("start zip entry");
        zip.write_all(payload).expect("write zip entry");
        zip.finish().expect("finish zip");
    }

    #[test]
    fn test_is_file_valid_with_size_fast_path() {
        let dir = std::env::temp_dir().join(format!(
            "ume-dl-size-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        let file_path = dir.join("sample.jar");
        fs::write(&file_path, b"hello world").unwrap();

        // Size match skips SHA-1 re-hashing
        assert!(is_file_valid_with_size(
            &file_path,
            Some("0000000000000000000000000000000000000000"),
            Some(11),
        ));
        // Size mismatch fails immediately
        assert!(!is_file_valid_with_size(
            &file_path,
            Some("0000000000000000000000000000000000000000"),
            Some(99),
        ));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_extract_native_jars_cached_skips_unchanged_and_reextracts_on_change() {
        let root = std::env::temp_dir().join(format!(
            "ume-natives-cache-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let natives_dir = root.join("natives");
        let jar_path = root.join("lwjgl-natives.jar");
        fs::create_dir_all(&root).unwrap();

        let bin_name = native_test_filename();
        write_test_native_jar(&jar_path, bin_name, b"v1-binary");

        // 1. First extraction populates natives_dir and writes stamp
        let count1 = extract_native_jars_cached(&[jar_path.clone()], &natives_dir).unwrap();
        assert_eq!(count1, 1);
        assert_eq!(fs::read(natives_dir.join(bin_name)).unwrap(), b"v1-binary");
        assert!(natives_dir.join(NATIVES_STAMP_FILE).is_file());

        // 2. Second call with unchanged jar skips cleaning & re-extracting
        let marker = natives_dir.join("unchanged-marker.txt");
        fs::write(&marker, b"keep").unwrap();
        let count2 = extract_native_jars_cached(&[jar_path.clone()], &natives_dir).unwrap();
        assert_eq!(count2, 1);
        assert!(
            marker.is_file(),
            "extract_native_jars_cached should skip re-extracting when stamp matches"
        );

        // 3. Updating the jar (different size) invalidates the stamp and re-extracts
        write_test_native_jar(&jar_path, bin_name, b"v2-updated-binary-payload");
        let count3 = extract_native_jars_cached(&[jar_path.clone()], &natives_dir).unwrap();
        assert_eq!(count3, 1);
        assert!(
            !marker.exists(),
            "extract_native_jars_cached should clean and re-extract when jar changes"
        );
        assert_eq!(
            fs::read(natives_dir.join(bin_name)).unwrap(),
            b"v2-updated-binary-payload"
        );

        let _ = fs::remove_dir_all(&root);
    }
}
