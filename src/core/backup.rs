//! Export / import of settings and bookmarks for moving to another system.
//!
//! Two formats are supported:
//! - A single JSON backup (settings, bookmarks with cached favicons, per-site zoom,
//!   and optionally history). DPAPI-protected secrets are never written.
//! - The standard Netscape bookmark HTML format used by Chrome, Edge and Firefox.

use crate::core::models::{AppSettings, BookmarkEntry, HistoryEntry};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const BACKUP_FORMAT: &str = "RustNavigator backup";
pub const BACKUP_FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupFile {
    pub format: String,
    pub format_version: u32,
    #[serde(default)]
    pub app_version: String,
    #[serde(default = "Utc::now")]
    pub exported_utc: DateTime<Utc>,
    #[serde(default)]
    pub settings: Option<AppSettings>,
    #[serde(default)]
    pub bookmarks: Vec<BookmarkEntry>,
    #[serde(default)]
    pub site_zoom: HashMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<Vec<HistoryEntry>>,
}

/// Returns a copy of the settings with protected secrets removed.
pub fn sanitize_settings_for_export(settings: &AppSettings) -> AppSettings {
    let mut s = settings.clone();
    s.proxy.password_protected = String::new();
    s
}

pub fn build_backup(
    settings: &AppSettings,
    bookmarks: &[BookmarkEntry],
    site_zoom: &HashMap<String, f64>,
    history: Option<&[HistoryEntry]>,
    app_version: &str,
) -> BackupFile {
    BackupFile {
        format: BACKUP_FORMAT.to_string(),
        format_version: BACKUP_FORMAT_VERSION,
        app_version: app_version.to_string(),
        exported_utc: Utc::now(),
        settings: Some(sanitize_settings_for_export(settings)),
        bookmarks: bookmarks.to_vec(),
        site_zoom: site_zoom.clone(),
        history: history.map(|h| h.to_vec()),
    }
}

pub fn backup_to_json(backup: &BackupFile) -> Result<String, String> {
    serde_json::to_string_pretty(backup).map_err(|e| format!("Could not write backup: {e}"))
}

/// Parses and validates a JSON backup.
pub fn parse_backup(text: &str) -> Result<BackupFile, String> {
    let text = text.trim_start_matches('\u{feff}');
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("Not a valid JSON file: {e}"))?;
    let obj = value
        .as_object()
        .ok_or_else(|| "Not a RustNavigator backup file".to_string())?;
    match obj.get("format").and_then(|v| v.as_str()) {
        Some(f) if f == BACKUP_FORMAT => {}
        _ => return Err("Not a RustNavigator backup file".to_string()),
    }
    let version = obj
        .get("format_version")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| "Backup file has no format version".to_string())?;
    if version == 0 || version > BACKUP_FORMAT_VERSION as u64 {
        return Err(format!(
            "Backup format version {version} is not supported by this version of RustNavigator"
        ));
    }
    let mut backup: BackupFile =
        serde_json::from_value(value).map_err(|e| format!("Backup file is damaged: {e}"))?;
    backup
        .bookmarks
        .retain(|b| !b.url.trim().is_empty() && !b.url.starts_with("about:"));
    if let Some(h) = backup.history.as_mut() {
        h.retain(|e| !e.url.trim().is_empty() && !e.url.starts_with("about:"));
    }
    backup
        .site_zoom
        .retain(|host, z| !host.trim().is_empty() && z.is_finite() && *z > 0.0);
    if let Some(s) = backup.settings.as_mut() {
        // Never accept secrets from a file.
        s.proxy.password_protected = String::new();
    }
    Ok(backup)
}

pub fn bookmark_key(url: &str) -> String {
    url.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// Adds bookmarks whose URL is not already present. Returns the number added.
pub fn merge_bookmarks(existing: &mut Vec<BookmarkEntry>, incoming: &[BookmarkEntry]) -> usize {
    let mut keys: HashSet<String> = existing.iter().map(|b| bookmark_key(&b.url)).collect();
    let mut added = 0;
    for b in incoming {
        if b.url.trim().is_empty() || b.url.starts_with("about:") {
            continue;
        }
        if keys.insert(bookmark_key(&b.url)) {
            existing.push(b.clone());
            added += 1;
        }
    }
    added
}

/// Merges imported per-site zoom into the current map (imported values win).
pub fn merge_site_zoom(existing: &mut HashMap<String, f64>, incoming: &HashMap<String, f64>) {
    for (k, v) in incoming {
        existing.insert(k.trim().to_ascii_lowercase(), v.clamp(0.25, 5.0));
    }
}

/// Applies imported settings while keeping the local proxy password and window placement.
pub fn merge_settings(current: &AppSettings, imported: &AppSettings) -> AppSettings {
    let mut s = imported.clone();
    s.proxy.password_protected = current.proxy.password_protected.clone();
    s.window_width = current.window_width;
    s.window_height = current.window_height;
    s.window_x = current.window_x;
    s.window_y = current.window_y;
    s.window_maximized = current.window_maximized;
    s.last_update_check_utc = current.last_update_check_utc;
    s
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookmarkImportMode {
    Merge,
    Replace,
}

// ---------------------------------------------------------------- Netscape HTML

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

fn html_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let Some(end) = tail.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let entity = &tail[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            _ => {
                if let Some(num) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
                    u32::from_str_radix(num, 16).ok().and_then(char::from_u32)
                } else if let Some(num) = entity.strip_prefix('#') {
                    num.parse::<u32>().ok().and_then(char::from_u32)
                } else {
                    None
                }
            }
        };
        match decoded {
            Some(c) => out.push(c),
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Writes bookmarks in the Netscape bookmark file format.
pub fn bookmarks_to_netscape_html(bookmarks: &[BookmarkEntry]) -> String {
    let mut out = String::new();
    out.push_str("<!DOCTYPE NETSCAPE-Bookmark-file-1>\n");
    out.push_str("<!-- This is an automatically generated file.\n");
    out.push_str("     It will be read and overwritten.\n");
    out.push_str("     DO NOT EDIT! -->\n");
    out.push_str("<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n");
    out.push_str("<TITLE>Bookmarks</TITLE>\n");
    out.push_str("<H1>Bookmarks</H1>\n");
    out.push_str("<DL><p>\n");
    for b in bookmarks {
        if b.url.trim().is_empty() {
            continue;
        }
        let title = if b.title.trim().is_empty() {
            b.url.as_str()
        } else {
            b.title.as_str()
        };
        out.push_str(&format!(
            "    <DT><A HREF=\"{}\" ADD_DATE=\"{}\">{}</A>\n",
            html_escape(b.url.trim()),
            b.added_utc.timestamp(),
            html_escape(title)
        ));
    }
    out.push_str("</DL><p>\n");
    out
}

fn attr_value(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(rel) = lower[from..].find(name) {
        let start = from + rel;
        let before_ok = start == 0
            || !lower.as_bytes()[start - 1].is_ascii_alphanumeric()
                && lower.as_bytes()[start - 1] != b'-';
        let after = &lower[start + name.len()..];
        let after_trim = after.trim_start();
        if before_ok && after_trim.starts_with('=') {
            let eq = start + name.len() + (after.len() - after_trim.len()) + 1;
            let value_part = tag[eq..].trim_start();
            let value = if let Some(q) = value_part.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let inner = &value_part[1..];
                inner.split(q).next().unwrap_or("")
            } else {
                value_part
                    .split(|c: char| c.is_whitespace() || c == '>')
                    .next()
                    .unwrap_or("")
            };
            return Some(value.to_string());
        }
        from = start + name.len();
    }
    None
}

/// Parses bookmarks from a Netscape bookmark HTML file (Chrome, Edge, Firefox).
/// Folder structure is flattened; duplicate URLs keep the first occurrence.
pub fn parse_netscape_html(html: &str) -> Result<Vec<BookmarkEntry>, String> {
    let html = html.trim_start_matches('\u{feff}');
    let lower = html.to_ascii_lowercase();
    if !lower.contains("<a ") && !lower.contains("<a\n") && !lower.contains("<dl") {
        return Err("Not a bookmark HTML file".to_string());
    }
    let bytes = html.as_bytes();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut i = 0;
    while let Some(rel) = lower[i..].find("<a") {
        let start = i + rel;
        let after = bytes.get(start + 2).copied().unwrap_or(b' ');
        if !(after.is_ascii_whitespace() || after == b'>') {
            i = start + 2;
            continue;
        }
        let Some(tag_end_rel) = lower[start..].find('>') else {
            break;
        };
        let tag_end = start + tag_end_rel;
        let tag = &html[start + 2..tag_end];
        let text_start = tag_end + 1;
        let text_end = lower[text_start..]
            .find("</a")
            .map(|p| text_start + p)
            .unwrap_or(html.len());
        i = text_end.max(tag_end + 1);

        let Some(href) = attr_value(tag, "href") else {
            continue;
        };
        let url = html_unescape(href.trim());
        let url_lower = url.to_ascii_lowercase();
        if !(url_lower.starts_with("http://") || url_lower.starts_with("https://") || url_lower.starts_with("file://")) {
            continue;
        }
        if !seen.insert(bookmark_key(&url)) {
            continue;
        }
        let raw_title = &html[text_start..text_end];
        // Strip any nested tags inside the anchor text.
        let mut title = String::new();
        let mut in_tag = false;
        for c in raw_title.chars() {
            match c {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => title.push(c),
                _ => {}
            }
        }
        let title = html_unescape(title.trim());
        let added_utc = attr_value(tag, "add_date")
            .and_then(|v| v.trim().parse::<i64>().ok())
            .and_then(|secs| DateTime::<Utc>::from_timestamp(secs, 0))
            .unwrap_or_else(Utc::now);
        let icon = attr_value(tag, "icon")
            .and_then(|v| v.split_once(',').map(|(_, b64)| b64.trim().to_string()))
            .filter(|b64| !b64.is_empty() && v_is_data_image(&attr_value(tag, "icon")));
        out.push(BookmarkEntry {
            title: if title.is_empty() { url.clone() } else { title },
            url,
            added_utc,
            icon,
        });
    }
    Ok(out)
}

fn v_is_data_image(v: &Option<String>) -> bool {
    v.as_deref()
        .map(|s| s.trim().to_ascii_lowercase().starts_with("data:image/"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn bm(title: &str, url: &str) -> BookmarkEntry {
        BookmarkEntry {
            title: title.into(),
            url: url.into(),
            added_utc: DateTime::<Utc>::from_timestamp(1_700_000_000, 0).unwrap(),
            icon: None,
        }
    }

    #[test]
    fn backup_roundtrip_keeps_data_and_drops_proxy_password() {
        let mut settings = AppSettings::default();
        settings.proxy.password_protected = "SECRET-DPAPI".into();
        settings.home_page = "https://example.com/".into();
        let mut b = bm("Rust & Co", "https://www.rust-lang.org/");
        b.icon = Some("iVBORw0KGgo=".into());
        let mut zoom = HashMap::new();
        zoom.insert("example.com".to_string(), 1.25);
        let history = vec![HistoryEntry {
            title: "Example".into(),
            url: "https://example.com/".into(),
            visited_utc: Utc::now(),
        }];
        let backup = build_backup(&settings, &[b], &zoom, Some(&history), "1.2.0");
        let json = backup_to_json(&backup).unwrap();
        assert!(!json.contains("SECRET-DPAPI"));

        let parsed = parse_backup(&json).unwrap();
        assert_eq!(parsed.format_version, BACKUP_FORMAT_VERSION);
        assert_eq!(parsed.app_version, "1.2.0");
        assert_eq!(parsed.settings.unwrap().home_page, "https://example.com/");
        assert_eq!(parsed.bookmarks.len(), 1);
        assert_eq!(parsed.bookmarks[0].icon.as_deref(), Some("iVBORw0KGgo="));
        assert_eq!(parsed.site_zoom.get("example.com"), Some(&1.25));
        assert_eq!(parsed.history.unwrap().len(), 1);

        let no_hist = build_backup(&settings, &[], &zoom, None, "1.2.0");
        assert!(!backup_to_json(&no_hist).unwrap().contains("\"history\""));
    }

    #[test]
    fn backup_validation_rejects_foreign_and_future_files() {
        assert!(parse_backup("not json").is_err());
        assert!(parse_backup("{\"bookmarks\": []}").is_err());
        assert!(parse_backup(&format!(
            "{{\"format\":\"{BACKUP_FORMAT}\",\"format_version\":{}}}",
            BACKUP_FORMAT_VERSION + 1
        ))
        .is_err());
        let ok = parse_backup(&format!(
            "\u{feff}{{\"format\":\"{BACKUP_FORMAT}\",\"format_version\":1}}"
        ))
        .unwrap();
        assert!(ok.settings.is_none());
    }

    #[test]
    fn merge_bookmarks_dedupes_by_normalized_url() {
        let mut existing = vec![bm("A", "https://a.com/")];
        let added = merge_bookmarks(
            &mut existing,
            &[
                bm("A again", "HTTPS://A.COM"),
                bm("B", "https://b.com/"),
                bm("B dup", "https://b.com"),
                bm("Settings", "about:settings"),
            ],
        );
        assert_eq!(added, 1);
        assert_eq!(existing.len(), 2);
        assert_eq!(existing[1].title, "B");
    }

    #[test]
    fn imported_settings_keep_local_password_and_window() {
        let mut current = AppSettings::default();
        current.proxy.password_protected = "LOCAL".into();
        current.window_width = Some(900.0);
        let mut imported = AppSettings::default();
        imported.home_page = "https://imported.test/".into();
        imported.window_width = Some(100.0);
        let merged = merge_settings(&current, &imported);
        assert_eq!(merged.proxy.password_protected, "LOCAL");
        assert_eq!(merged.window_width, Some(900.0));
        assert_eq!(merged.home_page, "https://imported.test/");
    }

    #[test]
    fn netscape_html_roundtrip() {
        let list = vec![
            bm("Rust & \"Friends\" <3", "https://www.rust-lang.org/"),
            bm("", "https://example.com/?a=1&b=2"),
        ];
        let html = bookmarks_to_netscape_html(&list);
        assert!(html.starts_with("<!DOCTYPE NETSCAPE-Bookmark-file-1>"));
        assert!(html.contains("Rust &amp; &quot;Friends&quot; &lt;3"));
        let parsed = parse_netscape_html(&html).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].title, "Rust & \"Friends\" <3");
        assert_eq!(parsed[0].added_utc.timestamp(), 1_700_000_000);
        assert_eq!(parsed[1].url, "https://example.com/?a=1&b=2");
        assert_eq!(parsed[1].title, "https://example.com/?a=1&b=2");
    }

    #[test]
    fn parses_chrome_style_export_with_folders_and_icons() {
        let html = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">
<TITLE>Bookmarks</TITLE>
<H1>Bookmarks</H1>
<DL><p>
    <DT><H3 ADD_DATE="1600000000">Bookmarks bar</H3>
    <DL><p>
        <DT><A HREF="https://github.com/" ADD_DATE="1600000001" ICON="data:image/png;base64,AAAA">GitHub</A>
        <DT><A HREF="https://example.org/" ADD_DATE="1600000002">Example &#8211; site</A>
        <DT><A HREF="javascript:void(0)">Ignored</A>
        <DT><A HREF='https://github.com/'>Duplicate</A>
    </DL><p>
</DL><p>
"#;
        let parsed = parse_netscape_html(html).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].url, "https://github.com/");
        assert_eq!(parsed[0].icon.as_deref(), Some("AAAA"));
        assert_eq!(parsed[1].title, "Example \u{2013} site");
        assert!(parse_netscape_html("hello world").is_err());
    }

    #[test]
    fn zoom_merge_normalizes_hosts() {
        let mut cur = HashMap::new();
        cur.insert("a.com".to_string(), 1.1);
        let mut inc = HashMap::new();
        inc.insert("A.com".to_string(), 1.5);
        inc.insert("b.com".to_string(), 0.8);
        merge_site_zoom(&mut cur, &inc);
        assert_eq!(cur.get("a.com"), Some(&1.5));
        assert_eq!(cur.get("b.com"), Some(&0.8));
        let _ = Duration::seconds(1);
    }
}
