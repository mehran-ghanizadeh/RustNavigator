//! Pure helpers for the download manager: sizes, speed, ETA and progress text.

use crate::core::models::{DownloadRecord, DownloadState};

/// Human readable byte size, e.g. "812 B", "3.4 KB", "1.20 GB".
pub fn format_bytes(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    if b < KB {
        format!("{} B", b as i64)
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

/// Speed text such as "1.2 MB/s". Empty when the speed is unknown or zero.
pub fn format_speed(bytes_per_sec: f64) -> String {
    if !bytes_per_sec.is_finite() || bytes_per_sec < 1.0 {
        return String::new();
    }
    format!("{}/s", format_bytes(bytes_per_sec.round() as i64))
}

/// Remaining time from the remaining bytes and current speed.
pub fn eta_seconds(received: i64, total: i64, bytes_per_sec: f64) -> Option<u64> {
    if total <= 0 || bytes_per_sec < 1.0 || !bytes_per_sec.is_finite() {
        return None;
    }
    let remaining = (total - received).max(0) as f64;
    Some((remaining / bytes_per_sec).ceil() as u64)
}

/// Formats seconds as "45 s", "3 min 05 s" or "1 h 02 min".
pub fn format_eta(secs: u64) -> String {
    if secs < 60 {
        format!("{secs} s")
    } else if secs < 3600 {
        format!("{} min {:02} s", secs / 60, secs % 60)
    } else {
        format!("{} h {:02} min", secs / 3600, (secs % 3600) / 60)
    }
}

/// Progress fraction in 0..=1. Unknown totals report 0 while running and 1 when completed.
pub fn progress_fraction(dl: &DownloadRecord) -> f32 {
    if dl.state == DownloadState::Completed {
        return 1.0;
    }
    if dl.total_bytes > 0 {
        ((dl.bytes_received as f64 / dl.total_bytes as f64).clamp(0.0, 1.0)) as f32
    } else {
        0.0
    }
}

/// File name shown for a download.
pub fn download_file_name(dl: &DownloadRecord) -> String {
    let from_path = dl
        .result_file_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim();
    if !from_path.is_empty() {
        return from_path.to_string();
    }
    let tail = dl.uri.split(['?', '#']).next().unwrap_or("");
    let name = tail.rsplit('/').next().unwrap_or("").trim();
    if name.is_empty() {
        "Download".to_string()
    } else {
        name.to_string()
    }
}

/// Aggregate progress of active downloads: (active count, fraction or None if unknown).
pub fn aggregate_progress(list: &[DownloadRecord]) -> (usize, Option<f32>) {
    let mut count = 0;
    let mut received = 0i64;
    let mut total = 0i64;
    let mut known = true;
    for dl in list {
        if dl.state == DownloadState::InProgress || dl.state == DownloadState::Paused {
            count += 1;
            if dl.total_bytes > 0 {
                total += dl.total_bytes;
                received += dl.bytes_received.min(dl.total_bytes);
            } else {
                known = false;
            }
        }
    }
    let frac = if count == 0 || !known || total <= 0 {
        None
    } else {
        Some((received as f64 / total as f64).clamp(0.0, 1.0) as f32)
    };
    (count, frac)
}

/// Marks downloads that were still running when the app closed as interrupted.
pub fn mark_unfinished_as_interrupted(list: &mut [DownloadRecord]) -> bool {
    let mut changed = false;
    for dl in list.iter_mut() {
        if dl.state == DownloadState::InProgress || dl.state == DownloadState::Paused {
            dl.state = DownloadState::Interrupted;
            dl.can_resume = false;
            changed = true;
        }
    }
    changed
}

/// Removes completed downloads. Returns how many were removed.
pub fn clear_completed(list: &mut Vec<DownloadRecord>) -> usize {
    let before = list.len();
    list.retain(|d| d.state != DownloadState::Completed);
    before - list.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(state: DownloadState, received: i64, total: i64) -> DownloadRecord {
        DownloadRecord {
            state,
            bytes_received: received,
            total_bytes: total,
            ..Default::default()
        }
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(812), "812 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024 + 512 * 1024), "5.5 MB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.00 GB");
        assert_eq!(format_bytes(-5), "0 B");
    }

    #[test]
    fn formats_speed_and_eta() {
        assert_eq!(format_speed(0.0), "");
        assert_eq!(format_speed(f64::NAN), "");
        assert_eq!(format_speed(1.5 * 1024.0 * 1024.0), "1.5 MB/s");
        assert_eq!(eta_seconds(0, 1000, 100.0), Some(10));
        assert_eq!(eta_seconds(950, 1000, 100.0), Some(1));
        assert_eq!(eta_seconds(0, 0, 100.0), None);
        assert_eq!(eta_seconds(0, 1000, 0.0), None);
        assert_eq!(format_eta(45), "45 s");
        assert_eq!(format_eta(185), "3 min 05 s");
        assert_eq!(format_eta(3720), "1 h 02 min");
    }

    #[test]
    fn progress_and_aggregate() {
        assert_eq!(progress_fraction(&rec(DownloadState::Completed, 5, 10)), 1.0);
        assert_eq!(progress_fraction(&rec(DownloadState::InProgress, 5, 10)), 0.5);
        assert_eq!(progress_fraction(&rec(DownloadState::InProgress, 5, 0)), 0.0);
        let list = vec![
            rec(DownloadState::InProgress, 50, 100),
            rec(DownloadState::Paused, 25, 100),
            rec(DownloadState::Completed, 100, 100),
        ];
        let (n, frac) = aggregate_progress(&list);
        assert_eq!(n, 2);
        assert!((frac.unwrap() - 0.375).abs() < 1e-6);
        let unknown = vec![rec(DownloadState::InProgress, 50, 0)];
        assert_eq!(aggregate_progress(&unknown), (1, None));
    }

    #[test]
    fn file_names_and_cleanup() {
        let mut a = rec(DownloadState::Completed, 1, 1);
        a.result_file_path = "C:\\Users\\me\\Downloads\\report.pdf".into();
        assert_eq!(download_file_name(&a), "report.pdf");
        let mut b = rec(DownloadState::Interrupted, 1, 1);
        b.uri = "https://example.com/files/setup.exe?x=1".into();
        assert_eq!(download_file_name(&b), "setup.exe");

        let mut list = vec![
            rec(DownloadState::InProgress, 1, 2),
            rec(DownloadState::Completed, 2, 2),
            rec(DownloadState::Paused, 1, 2),
        ];
        assert!(mark_unfinished_as_interrupted(&mut list));
        assert_eq!(list[0].state, DownloadState::Interrupted);
        assert_eq!(list[2].state, DownloadState::Interrupted);
        assert_eq!(clear_completed(&mut list), 1);
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn old_download_records_still_load() {
        let json = r#"[{"Uri":"https://x/y.zip","ResultFilePath":"C:\\y.zip","State":"InProgress","BytesReceived":1,"TotalBytes":2}]"#;
        let list: Vec<DownloadRecord> = serde_json::from_str(json).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, 0);
        assert!(!list[0].can_resume);
    }
}
