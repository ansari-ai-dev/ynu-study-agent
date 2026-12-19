//! Tiny JSON-file persistence shared by the to-do list and the long-term memory.
//!
//! Reading: a missing or empty file means "nothing saved yet". A damaged file is reported
//! as an error (never silently replaced), so the student does not lose data without noticing.
//! Writing: the data goes to a temporary file first and is then renamed over the real file,
//! so a crash in the middle can never leave a half-written file behind.

use std::io::ErrorKind;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::Serialize;

fn parse<T: DeserializeOwned + Default>(path: &Path, text: &str) -> Result<T, String> {
    if text.trim().is_empty() {
        return Ok(T::default());
    }
    serde_json::from_str(text)
        .map_err(|e| format!("the file {} is damaged ({e}); the user must fix or delete it", path.display()))
}

pub async fn load_json<T: DeserializeOwned + Default>(path: &Path) -> Result<T, String> {
    match tokio::fs::read_to_string(path).await {
        Ok(text) => parse(path, &text),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// Same as `load_json`, for use at program start-up before any async work happens.
pub fn load_json_blocking<T: DeserializeOwned + Default>(path: &Path) -> Result<T, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(path, &text),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

pub async fn save_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| format!("cannot encode the data for {}: {e}", path.display()))?;
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            tokio::fs::create_dir_all(dir)
                .await
                .map_err(|e| format!("cannot create the folder {}: {e}", dir.display()))?;
        }
    }
    let tmp = path.with_extension("json.tmp");
    tokio::fs::write(&tmp, text)
        .await
        .map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    tokio::fs::rename(&tmp, path)
        .await
        .map_err(|e| format!("cannot save {}: {e}", path.display()))?;
    Ok(())
}
