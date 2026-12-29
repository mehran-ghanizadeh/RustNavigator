use crate::core::models::{AppSettings, BookmarkEntry, DownloadRecord, HistoryEntry, SessionData};
use std::collections::HashMap;
use crate::core::storage::{JsonFile, StoragePaths};
use base64::Engine;
use chrono::Utc;
use std::io::Read;
use std::path::Path;
use url::Url;

pub const MAX_HISTORY_ENTRIES: usize = 2000;

pub struct SettingsService {
    path: std::path::PathBuf,
}

impl SettingsService {
    pub fn new(paths: &StoragePaths) -> Self {
        Self {
            path: paths.settings_file.clone(),
        }
    }

    pub fn load(&self) -> AppSettings {
        JsonFile::read(&self.path, AppSettings::default)
    }

    pub fn save(&self, settings: &AppSettings) {
        let _ = JsonFile::write(&self.path, settings);
    }
}

pub struct BookmarksService {
    path: std::path::PathBuf,
}

impl BookmarksService {
    pub fn new(paths: &StoragePaths) -> Self {
        Self {
            path: paths.bookmarks_file.clone(),
        }
    }

    pub fn load(&self) -> Vec<BookmarkEntry> {
        JsonFile::read(&self.path, Vec::new)
    }

    pub fn save(&self, items: &[BookmarkEntry]) {
        let _ = JsonFile::write(&self.path, &items);
    }

    pub fn is_bookmarked(items: &[BookmarkEntry], url: &str) -> bool {
        items.iter().any(|b| b.url.eq_ignore_ascii_case(url))
    }

    pub fn toggle(
        &self,
        items: &mut Vec<BookmarkEntry>,
        title: &str,
        url: &str,
        icon: Option<String>,
    ) -> bool {
        if let Some(pos) = items.iter().position(|b| b.url.eq_ignore_ascii_case(url)) {
            items.remove(pos);
            self.save(items);
            false
        } else {
            let display_title = if title.trim().is_empty() { url } else { title.trim() };
            items.push(BookmarkEntry {
                title: display_title.to_string(),
                url: url.to_string(),
                added_utc: Utc::now(),
                icon,
            });
            self.save(items);
            true
        }
    }
}

/// Fetches a 32px PNG favicon via Google's favicon service and returns base64.
pub fn fetch_favicon_base64(page_url: &str) -> Option<String> {
    let parsed = Url::parse(page_url).ok()?;
    let host = parsed.host_str()?;
    let fav_url = format!("https://www.google.com/s2/favicons?sz=32&domain={host}");
    let resp = ureq::get(&fav_url)
        .timeout(std::time::Duration::from_secs(6))
        .call()
        .ok()?;
    let mut bytes = Vec::new();
    resp.into_reader().take(256 * 1024).read_to_end(&mut bytes).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(base64::engine::general_purpose::STANDARD.encode(bytes))
}

pub struct HistoryService {
    path: std::path::PathBuf,
}

impl HistoryService {
    pub fn new(paths: &StoragePaths) -> Self {
        Self {
            path: paths.history_file.clone(),
        }
    }

    pub fn load(&self) -> Vec<HistoryEntry> {
        JsonFile::read(&self.path, Vec::new)
    }

    pub fn save(&self, entries: &[HistoryEntry]) {
        let _ = JsonFile::write(&self.path, &entries);
    }

    pub fn record(&self, entries: &mut Vec<HistoryEntry>, title: &str, url: &str) {
        if url.is_empty() || url.starts_with("about:") {
            return;
        }
        // Avoid consecutive duplicate
        if let Some(first) = entries.first_mut() {
            if first.url.eq_ignore_ascii_case(url) {
                if !title.trim().is_empty() {
                    first.title = title.trim().to_string();
                }
                first.visited_utc = Utc::now();
                self.save(entries);
                return;
            }
        }
        entries.insert(
            0,
            HistoryEntry {
                title: if title.trim().is_empty() {
                    url.to_string()
                } else {
                    title.trim().to_string()
                },
                url: url.to_string(),
                visited_utc: Utc::now(),
            },
        );
        if entries.len() > MAX_HISTORY_ENTRIES {
            entries.truncate(MAX_HISTORY_ENTRIES);
        }
        self.save(entries);
    }
}

pub struct DownloadsService {
    path: std::path::PathBuf,
}

impl DownloadsService {
    pub fn new(paths: &StoragePaths) -> Self {
        Self {
            path: paths.downloads_file.clone(),
        }
    }

    pub fn load(&self) -> Vec<DownloadRecord> {
        JsonFile::read(&self.path, Vec::new)
    }

    pub fn save(&self, items: &[DownloadRecord]) {
        let _ = JsonFile::write(&self.path, &items);
    }
}

pub struct SessionService {
    path: std::path::PathBuf,
}

impl SessionService {
    pub fn new(paths: &StoragePaths) -> Self {
        Self {
            path: paths.session_file.clone(),
        }
    }

    pub fn load(&self) -> SessionData {
        JsonFile::read(&self.path, SessionData::default)
    }

    pub fn save(&self, session: &SessionData) {
        let _ = JsonFile::write(&self.path, session);
    }
}

pub const ZOOM_STEPS: &[f64] = &[
    0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0,
];

pub fn clamp_zoom(zoom: f64) -> f64 {
    zoom.clamp(0.25, 3.0)
}

pub fn zoom_in(current: f64) -> f64 {
    ZOOM_STEPS
        .iter()
        .copied()
        .find(|&s| s > current + 0.005)
        .unwrap_or(3.0)
}

pub fn zoom_out(current: f64) -> f64 {
    ZOOM_STEPS
        .iter()
        .rev()
        .copied()
        .find(|&s| s < current - 0.005)
        .unwrap_or(0.25)
}

pub struct ZoomService {
    path: std::path::PathBuf,
}

impl ZoomService {
    pub fn new(paths: &StoragePaths) -> Self {
        Self {
            path: paths.zoom_file.clone(),
        }
    }

    pub fn load(&self) -> HashMap<String, f64> {
        JsonFile::read(&self.path, HashMap::new)
    }

    pub fn save(&self, map: &HashMap<String, f64>) {
        let _ = JsonFile::write(&self.path, map);
    }

    pub fn zoom_for_host(map: &HashMap<String, f64>, host: &str, default_zoom: f64) -> f64 {
        let key = host.trim().to_ascii_lowercase();
        if key.is_empty() {
            return clamp_zoom(default_zoom);
        }
        map.get(&key)
            .copied()
            .map(clamp_zoom)
            .unwrap_or_else(|| clamp_zoom(default_zoom))
    }

    pub fn set_host_zoom(
        &self,
        map: &mut HashMap<String, f64>,
        host: &str,
        zoom: f64,
        default_zoom: f64,
    ) {
        let key = host.trim().to_ascii_lowercase();
        if key.is_empty() {
            return;
        }
        let clamped = clamp_zoom(zoom);
        if (clamped - default_zoom).abs() < 0.005 {
            map.remove(&key);
        } else {
            map.insert(key, clamped);
        }
        self.save(map);
    }
}

/// Bundled Persian web fonts embedded directly in the executable for single-file portability.
pub const EMBEDDED_WEB_FONTS: &[(&str, &[u8])] = &[
    (
        "Vazirmatn.woff2",
        include_bytes!("../../assets/fonts/Vazirmatn.woff2"),
    ),
    (
        "Sahel.woff2",
        include_bytes!("../../assets/fonts/Sahel.woff2"),
    ),
    (
        "Samim.woff2",
        include_bytes!("../../assets/fonts/Samim.woff2"),
    ),
    (
        "Estedad.woff2",
        include_bytes!("../../assets/fonts/Estedad.woff2"),
    ),
];

/// Seeds %LOCALAPPDATA%\RustNavigator\fonts from the bundled fonts embedded in the executable.
pub fn ensure_fonts_seeded(fonts_dir: &Path) {
    let _ = std::fs::create_dir_all(fonts_dir);
    for (file, bytes) in EMBEDDED_WEB_FONTS {
        let dst = fonts_dir.join(file);
        if !dst.exists() {
            let _ = std::fs::write(&dst, bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_fonts_are_valid_woff2_and_seed_into_dir() {
        assert_eq!(EMBEDDED_WEB_FONTS.len(), 4);
        for (name, bytes) in EMBEDDED_WEB_FONTS {
            assert!(!bytes.is_empty(), "{name} should not be empty");
            assert_eq!(&bytes[..4], b"wOF2", "{name} should have wOF2 header");
        }

        let tmp = std::env::temp_dir().join(format!(
            "rn_fonts_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        ensure_fonts_seeded(&tmp);
        for (name, bytes) in EMBEDDED_WEB_FONTS {
            let seeded = std::fs::read(tmp.join(name)).expect("seeded font should exist");
            assert_eq!(seeded.len(), bytes.len());
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn zoom_steps_and_per_host_persistence() {
        assert!((zoom_in(1.0) - 1.1).abs() < 1e-6);
        assert!((zoom_in(1.1) - 1.25).abs() < 1e-6);
        assert!((zoom_out(1.0) - 0.9).abs() < 1e-6);
        assert!((zoom_out(0.25) - 0.25).abs() < 1e-6);
        assert!((zoom_in(3.0) - 3.0).abs() < 1e-6);

        let tmp = std::env::temp_dir().join(format!("rn_zoom_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let paths = StoragePaths::from_dirs(tmp.clone(), tmp.join("settings.json"));
        let svc = ZoomService::new(&paths);
        let mut map = svc.load();
        assert!((ZoomService::zoom_for_host(&map, "example.com", 1.0) - 1.0).abs() < 1e-6);

        svc.set_host_zoom(&mut map, "Example.COM", 1.25, 1.0);
        let reloaded = svc.load();
        assert!((ZoomService::zoom_for_host(&reloaded, "example.com", 1.0) - 1.25).abs() < 1e-6);

        svc.set_host_zoom(&mut map, "example.com", 1.0, 1.0);
        assert!(svc.load().is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
