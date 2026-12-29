use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_LATEST_URL: &str =
    "https://api.github.com/repos/mehran-ghanizadeh/RustNavigator/releases/latest";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub download_url: String,
    pub release_url: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

/// Parses a semver string like "v1.2.3" or "1.2.3-beta.1" into (major, minor, patch).
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns true if latest is strictly newer than current.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// Returns true if enough time (24h) has elapsed since the last automatic update check.
pub fn should_auto_check(last_check: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    match last_check {
        None => true,
        Some(prev) => now.signed_duration_since(prev) >= Duration::hours(24),
    }
}

/// Queries GitHub Releases for the latest release and returns Some(UpdateInfo) if a newer
/// version with a RustNavigator.exe asset is available.
pub fn check_for_update() -> Result<Option<UpdateInfo>, String> {
    let resp = ureq::get(RELEASES_LATEST_URL)
        .set("User-Agent", &format!("RustNavigator/{CURRENT_VERSION}"))
        .set("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(12))
        .call()
        .map_err(|e| format!("Update check failed: {e}"))?;

    let release: GithubRelease = resp
        .into_json()
        .map_err(|e| format!("Invalid release response: {e}"))?;

    if !is_newer_version(CURRENT_VERSION, &release.tag_name) {
        return Ok(None);
    }

    let asset = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("RustNavigator.exe"))
        .ok_or_else(|| "Latest release does not contain RustNavigator.exe".to_string())?;

    let version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();

    Ok(Some(UpdateInfo {
        version,
        tag: release.tag_name,
        download_url: asset.browser_download_url.clone(),
        release_url: release.html_url,
    }))
}

fn old_exe_path(exe: &Path) -> PathBuf {
    let mut name = exe.as_os_str().to_os_string();
    name.push(".old");
    PathBuf::from(name)
}

fn new_exe_path(exe: &Path) -> PathBuf {
    let mut name = exe.as_os_str().to_os_string();
    name.push(".new");
    PathBuf::from(name)
}

/// Removes a leftover .old executable from a previous self-update.
pub fn cleanup_old_executable() {
    if let Ok(exe) = std::env::current_exe() {
        let old = old_exe_path(&exe);
        if old.exists() {
            let _ = fs::remove_file(&old);
        }
        let staging = new_exe_path(&exe);
        if staging.exists() {
            let _ = fs::remove_file(&staging);
        }
    }
}

/// Downloads the new RustNavigator.exe next to the running executable, swaps it in place
/// (renaming the running exe to .old), and spawns the updated binary.
pub fn download_and_install_update(download_url: &str) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Cannot locate executable: {e}"))?;
    let staging = new_exe_path(&exe);
    let backup = old_exe_path(&exe);

    let resp = ureq::get(download_url)
        .set("User-Agent", &format!("RustNavigator/{CURRENT_VERSION}"))
        .timeout(std::time::Duration::from_secs(120))
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;

    let mut bytes = Vec::new();
    resp.into_reader()
        .take(200 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed reading update payload: {e}"))?;

    if bytes.len() < 1024 || &bytes[..2] != b"MZ" {
        return Err("Downloaded file is not a valid Windows executable".to_string());
    }

    fs::write(&staging, &bytes).map_err(|e| format!("Cannot write update file: {e}"))?;

    if backup.exists() {
        let _ = fs::remove_file(&backup);
    }

    if let Err(e) = fs::rename(&exe, &backup) {
        let _ = fs::remove_file(&staging);
        return Err(format!("Cannot stage running executable: {e}"));
    }

    if let Err(e) = fs::rename(&staging, &exe) {
        let _ = fs::rename(&backup, &exe);
        let _ = fs::remove_file(&staging);
        return Err(format!("Cannot install new executable: {e}"));
    }

    std::process::Command::new(&exe)
        .spawn()
        .map_err(|e| format!("Updated, but failed to restart: {e}"))?;

    Ok(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_comparison() {
        assert_eq!(parse_semver("v1.1.0"), Some((1, 1, 0)));
        assert_eq!(parse_semver("1.0.0"), Some((1, 0, 0)));
        assert_eq!(parse_semver("V2.10.3-rc1"), Some((2, 10, 3)));
        assert_eq!(parse_semver("invalid"), None);

        assert!(is_newer_version("1.0.0", "v1.1.0"));
        assert!(is_newer_version("1.1.0", "v1.1.1"));
        assert!(is_newer_version("1.1.0", "v2.0.0"));
        assert!(!is_newer_version("1.1.0", "v1.1.0"));
        assert!(!is_newer_version("1.1.0", "v1.0.9"));
    }

    #[test]
    fn auto_check_throttle_is_24_hours() {
        let now = Utc::now();
        assert!(should_auto_check(None, now));
        assert!(!should_auto_check(Some(now - Duration::hours(12)), now));
        assert!(should_auto_check(Some(now - Duration::hours(25)), now));
    }
}
