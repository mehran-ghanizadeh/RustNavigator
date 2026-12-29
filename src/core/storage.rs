use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct StoragePaths {
    pub data_dir: PathBuf,
    pub settings_file: PathBuf,
    pub bookmarks_file: PathBuf,
    pub history_file: PathBuf,
    pub downloads_file: PathBuf,
    pub session_file: PathBuf,
    pub zoom_file: PathBuf,
    pub fonts_dir: PathBuf,
    pub webview_profile_dir: PathBuf,
}

impl StoragePaths {
    pub fn default_paths() -> Self {
        let local_app_data = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("RustNavigator");

        let settings_file = std::env::current_exe()
            .ok()
            .and_then(|exe| {
                let stem = exe.file_stem()?.to_string_lossy().to_string();
                let dir = exe.parent()?.to_path_buf();
                Some(dir.join(format!("{stem}.settings.json")))
            })
            .unwrap_or_else(|| local_app_data.join("RustNavigator.settings.json"));

        Self::from_dirs(local_app_data, settings_file)
    }

    /// Isolated storage under %LOCALAPPDATA%\RustNavigator\embedded so the VS-embedded
    /// instance never locks the standalone WebView2 profile or writes into the VSIX install dir.
    pub fn embedded_paths() -> Self {
        let embedded_dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("RustNavigator")
            .join("embedded");
        let settings_file = embedded_dir.join("RustNavigator.settings.json");
        Self::from_dirs(embedded_dir, settings_file)
    }

    pub fn from_dirs(data_dir: PathBuf, settings_file: PathBuf) -> Self {
        Self {
            bookmarks_file: data_dir.join("bookmarks.json"),
            history_file: data_dir.join("history.json"),
            downloads_file: data_dir.join("downloads.json"),
            session_file: data_dir.join("session.json"),
            zoom_file: data_dir.join("zoom.json"),
            fonts_dir: data_dir.join("fonts"),
            webview_profile_dir: data_dir.join("WebView2"),
            data_dir,
            settings_file,
        }
    }
}

pub struct JsonFile;

impl JsonFile {
    pub fn read<T, F>(path: &Path, fallback: F) -> T
    where
        T: DeserializeOwned,
        F: FnOnce() -> T,
    {
        if !path.exists() {
            return fallback();
        }
        match fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<T>(&raw) {
                Ok(val) => val,
                Err(_) => {
                    let bak = PathBuf::from(format!("{}.bak", path.display()));
                    let _ = fs::copy(path, bak);
                    fallback()
                }
            },
            Err(_) => {
                let bak = PathBuf::from(format!("{}.bak", path.display()));
                let _ = fs::copy(path, bak);
                fallback()
            }
        }
    }

    pub fn write<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(value)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = PathBuf::from(format!("{}.tmp", path.display()));
        fs::write(&tmp, json)?;
        // On Windows, fs::rename fails if target exists; remove or replace atomically.
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn embedded_paths_are_isolated_from_default() {
        let def = StoragePaths::default_paths();
        let emb = StoragePaths::embedded_paths();
        assert_ne!(def.data_dir, emb.data_dir);
        assert_ne!(def.webview_profile_dir, emb.webview_profile_dir);
        assert!(emb.data_dir.ends_with("embedded"));
        assert!(emb.settings_file.starts_with(&emb.data_dir));
        assert_ne!(def.session_file, emb.session_file);
        assert!(emb.session_file.starts_with(&emb.data_dir));
    }

    use super::*;

    #[test]
    fn atomic_write_and_read_roundtrip() {
        let dir = std::env::temp_dir().join(format!("rn_test_{}", std::process::id()));
        let file = dir.join("test.json");
        let _ = fs::remove_dir_all(&dir);

        JsonFile::write(&file, &vec!["hello".to_string(), "world".to_string()]).unwrap();
        let read_back: Vec<String> = JsonFile::read(&file, Vec::new);
        assert_eq!(read_back, vec!["hello", "world"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_json_creates_bak_and_returns_fallback() {
        let dir = std::env::temp_dir().join(format!("rn_corrupt_{}", std::process::id()));
        let file = dir.join("corrupt.json");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(&file, "{ not valid json").unwrap();

        let val: Vec<String> = JsonFile::read(&file, || vec!["default".to_string()]);
        assert_eq!(val, vec!["default"]);
        let bak = PathBuf::from(format!("{}.bak", file.display()));
        assert!(bak.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
