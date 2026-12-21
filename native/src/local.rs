//! Per-document data the web keeps in WebView storage (versions, comment
//! threads), which the native app keeps as one JSON file per document in a
//! folder of its data directory. Nothing here touches the shared SQLite schema.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

fn file(dir: &Path, folder: &str, id: &str) -> PathBuf {
    let safe: String =
        id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    dir.join(folder).join(format!("{safe}.json"))
}

/// Unreadable or malformed data reads as none, as the web's `JSON.parse` fallback does.
pub fn read<T: DeserializeOwned>(dir: &Path, folder: &str, id: &str) -> Option<T> {
    std::fs::read_to_string(file(dir, folder, id)).ok().and_then(|raw| serde_json::from_str(&raw).ok())
}

pub fn load<T: DeserializeOwned>(dir: &Path, folder: &str, id: &str) -> Vec<T> {
    read(dir, folder, id).unwrap_or_default()
}

/// Writes through a temporary file, so a crash never leaves half a record.
pub fn store<T: Serialize + ?Sized>(dir: &Path, folder: &str, id: &str, value: &T) -> std::io::Result<()> {
    let path = file(dir, folder, id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(value).map_err(std::io::Error::other)?)?;
    std::fs::rename(tmp, path)
}

/// Writes off the UI thread. This data is a convenience: a failure is reported and
/// never stops the document itself from saving.
pub fn persist<T: Serialize + Send + 'static>(
    app: &crate::app::App,
    folder: &'static str,
    what: &'static str,
    id: String,
    value: T,
) {
    let Some(dir) = app.data_dir.clone() else { return };
    app.run(move |_| {
        let done = store(&dir, folder, &id, &value).map_err(|e| e.to_string());
        Box::new(move |app: &mut crate::app::App| {
            if let Err(e) = done {
                app.toast(format!("{what} could not be saved: {e}"), true);
            }
        })
    });
}

/// Five base-36 characters, as `Math.random().toString(36).slice(2, 7)` gives an id.
pub fn salt(now: i64, len: usize) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let mut n = (now as u64)
        .wrapping_mul(6364136223846793005)
        .wrapping_add(SEQ.fetch_add(1, Ordering::Relaxed).wrapping_mul(1442695040888963407));
    (0..len)
        .map(|_| {
            let d = (n % 36) as u32;
            n /= 36;
            char::from_digit(d, 36).unwrap_or('0')
        })
        .collect()
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_survives_its_file_and_stays_inside_its_folder() {
        let dir = tempfile::tempdir().expect("dir");
        store(dir.path(), "notes", "doc/../1", &[1, 2, 3]).expect("store");
        assert_eq!(load::<i32>(dir.path(), "notes", "doc/../1"), vec![1, 2, 3]);
        assert_eq!(dir.path().join("notes").read_dir().expect("dir").count(), 1);
        assert!(load::<i32>(dir.path(), "notes", "missing").is_empty());
        std::fs::write(dir.path().join("notes").join("bad.json"), "{not json").expect("write");
        assert!(load::<i32>(dir.path(), "notes", "bad").is_empty());
        assert_ne!(salt(1, 5), salt(1, 5), "ids made in the same millisecond differ");
    }
}
