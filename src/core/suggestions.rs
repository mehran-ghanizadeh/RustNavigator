use crate::core::models::{BookmarkEntry, HistoryEntry};
use crate::core::url_helper::extract_host;
use chrono::{DateTime, Utc};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressSuggestion {
    pub title: String,
    pub url: String,
    pub host: String,
    pub is_bookmark: bool,
    pub visit_count: usize,
    pub icon: Option<String>,
}

struct Candidate {
    title: String,
    url: String,
    host: String,
    is_bookmark: bool,
    visit_count: usize,
    last_visited: DateTime<Utc>,
    icon: Option<String>,
}

fn normalize_url_key(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    trimmed.to_ascii_lowercase()
}

fn strip_scheme_and_www(url: &str) -> String {
    let lower = url.trim().to_ascii_lowercase();
    let without_scheme = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .unwrap_or(&lower);
    without_scheme
        .strip_prefix("www.")
        .unwrap_or(without_scheme)
        .to_string()
}

fn match_tier(query_lower: &str, c: &Candidate) -> Option<u8> {
    let host_lower = c.host.to_ascii_lowercase();
    let host_no_www = host_lower.strip_prefix("www.").unwrap_or(&host_lower);
    let url_clean = strip_scheme_and_www(&c.url);
    let url_lower = c.url.to_ascii_lowercase();
    let title_lower = c.title.to_ascii_lowercase();

    for token in query_lower.split_whitespace() {
        if !url_lower.contains(token) && !title_lower.contains(token) {
            return None;
        }
    }

    if host_lower.starts_with(query_lower) || host_no_www.starts_with(query_lower) {
        Some(3)
    } else if url_clean.starts_with(query_lower) || url_lower.starts_with(query_lower) {
        Some(2)
    } else if title_lower.starts_with(query_lower) {
        Some(1)
    } else {
        Some(0)
    }
}

/// Computes ranked address bar suggestions from bookmarks and history.
pub fn compute_suggestions(
    query: &str,
    bookmarks: &[BookmarkEntry],
    history: &[HistoryEntry],
    limit: usize,
) -> Vec<AddressSuggestion> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() || limit == 0 {
        return Vec::new();
    }

    let mut host_icons: HashMap<String, String> = HashMap::new();
    for b in bookmarks {
        if let Some(ref ic) = b.icon {
            let h = extract_host(&b.url);
            if !h.is_empty() {
                host_icons.entry(h).or_insert_with(|| ic.clone());
            }
        }
    }

    let mut map: HashMap<String, Candidate> = HashMap::new();

    for b in bookmarks {
        if b.url.is_empty() || b.url.starts_with("about:") {
            continue;
        }
        let key = normalize_url_key(&b.url);
        let host = extract_host(&b.url);
        map.entry(key)
            .and_modify(|c| {
                c.is_bookmark = true;
                if c.icon.is_none() {
                    c.icon = b.icon.clone();
                }
                if c.title.is_empty() && !b.title.is_empty() {
                    c.title = b.title.clone();
                }
            })
            .or_insert_with(|| Candidate {
                title: if b.title.is_empty() {
                    b.url.clone()
                } else {
                    b.title.clone()
                },
                url: b.url.clone(),
                host,
                is_bookmark: true,
                visit_count: 0,
                last_visited: b.added_utc,
                icon: b.icon.clone(),
            });
    }

    for h in history {
        if h.url.is_empty() || h.url.starts_with("about:") {
            continue;
        }
        let key = normalize_url_key(&h.url);
        let host = extract_host(&h.url);
        let fallback_icon = host_icons.get(&host).cloned();
        map.entry(key)
            .and_modify(|c| {
                c.visit_count += 1;
                if h.visited_utc > c.last_visited {
                    c.last_visited = h.visited_utc;
                    if !h.title.is_empty() {
                        c.title = h.title.clone();
                    }
                }
                if c.icon.is_none() {
                    c.icon = fallback_icon.clone();
                }
            })
            .or_insert_with(|| Candidate {
                title: if h.title.is_empty() {
                    h.url.clone()
                } else {
                    h.title.clone()
                },
                url: h.url.clone(),
                host,
                is_bookmark: false,
                visit_count: 1,
                last_visited: h.visited_utc,
                icon: fallback_icon,
            });
    }

    let mut scored: Vec<(u8, Candidate)> = map
        .into_values()
        .filter_map(|c| match_tier(&q, &c).map(|tier| (tier, c)))
        .collect();

    scored.sort_by(|(tier_a, a), (tier_b, b)| {
        tier_b
            .cmp(tier_a)
            .then_with(|| b.is_bookmark.cmp(&a.is_bookmark))
            .then_with(|| b.visit_count.cmp(&a.visit_count))
            .then_with(|| b.last_visited.cmp(&a.last_visited))
            .then_with(|| a.url.len().cmp(&b.url.len()))
    });

    scored
        .into_iter()
        .take(limit)
        .map(|(_, c)| AddressSuggestion {
            title: c.title,
            url: c.url,
            host: c.host,
            is_bookmark: c.is_bookmark,
            visit_count: c.visit_count,
            icon: c.icon,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn empty_query_returns_empty() {
        let bm = vec![BookmarkEntry {
            title: "Rust".to_string(),
            url: "https://www.rust-lang.org/".to_string(),
            added_utc: Utc::now(),
            icon: None,
        }];
        assert!(compute_suggestions("   ", &bm, &[], 8).is_empty());
    }

    #[test]
    fn prefix_host_ranks_ahead_of_substring_and_counts_visits() {
        let now = Utc::now();
        let history = vec![
            HistoryEntry {
                title: "Search for git".to_string(),
                url: "https://www.google.com/search?q=git".to_string(),
                visited_utc: now,
            },
            HistoryEntry {
                title: "GitHub".to_string(),
                url: "https://github.com/".to_string(),
                visited_utc: now - Duration::hours(2),
            },
            HistoryEntry {
                title: "GitHub".to_string(),
                url: "https://github.com/".to_string(),
                visited_utc: now - Duration::hours(1),
            },
            HistoryEntry {
                title: "GitLab".to_string(),
                url: "https://gitlab.com/".to_string(),
                visited_utc: now - Duration::minutes(10),
            },
        ];

        let res = compute_suggestions("git", &[], &history, 8);
        assert_eq!(res.len(), 3);
        assert_eq!(res[0].url, "https://github.com/");
        assert_eq!(res[0].visit_count, 2);
        assert_eq!(res[1].url, "https://gitlab.com/");
        assert_eq!(res[2].url, "https://www.google.com/search?q=git");
    }

    #[test]
    fn bookmarks_merge_with_history_and_carry_favicon() {
        let now = Utc::now();
        let bookmarks = vec![BookmarkEntry {
            title: "Rust Lang".to_string(),
            url: "https://www.rust-lang.org".to_string(),
            added_utc: now - Duration::days(1),
            icon: Some("AAAA".to_string()),
        }];
        let history = vec![HistoryEntry {
            title: "Rust Programming Language".to_string(),
            url: "https://www.rust-lang.org/".to_string(),
            visited_utc: now,
        }];

        let res = compute_suggestions("rust", &bookmarks, &history, 8);
        assert_eq!(res.len(), 1);
        assert!(res[0].is_bookmark);
        assert_eq!(res[0].visit_count, 1);
        assert_eq!(res[0].icon.as_deref(), Some("AAAA"));
    }

    #[test]
    fn respects_limit_and_multi_token_matching() {
        let now = Utc::now();
        let history: Vec<HistoryEntry> = (0..12)
            .map(|i| HistoryEntry {
                title: format!("Doc page {i}"),
                url: format!("https://docs.example.com/page-{i}"),
                visited_utc: now - Duration::minutes(i as i64),
            })
            .collect();

        let res = compute_suggestions("docs page", &[], &history, 8);
        assert_eq!(res.len(), 8);
    }
}
