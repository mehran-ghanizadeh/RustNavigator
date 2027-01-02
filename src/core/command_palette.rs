//! Command palette (Ctrl+Shift+P): pure fuzzy matching, prefix parsing and ranking.
//!
//! The UI builds a list of candidate entries (commands, open tabs, bookmarks and
//! history) and asks the ranking function for the ordered result rows.

use crate::core::models::{BookmarkEntry, HistoryEntry};
use std::collections::{HashMap, HashSet};

/// Which sources a query is limited to, chosen by its leading prefix character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteScope {
    /// No prefix: commands, open tabs, bookmarks and history mixed together.
    All,
    /// Prefix: commands only.
    Commands,
    /// Prefix: open tabs only.
    Tabs,
    /// Prefix: bookmarks only.
    Bookmarks,
    /// Prefix: history only.
    History,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaletteKind {
    Command,
    Tab,
    Bookmark,
    History,
}

impl PaletteKind {
    pub fn badge(self) -> &'static str {
        match self {
            PaletteKind::Command => "Command",
            PaletteKind::Tab => "Tab",
            PaletteKind::Bookmark => "Bookmark",
            PaletteKind::History => "History",
        }
    }

    fn in_scope(self, scope: PaletteScope) -> bool {
        match scope {
            PaletteScope::All => true,
            PaletteScope::Commands => self == PaletteKind::Command,
            PaletteScope::Tabs => self == PaletteKind::Tab,
            PaletteScope::Bookmarks => self == PaletteKind::Bookmark,
            PaletteScope::History => self == PaletteKind::History,
        }
    }

    /// Small tie-break preference when scores are equal: commands, tabs, bookmarks, history.
    fn tie_rank(self) -> u8 {
        match self {
            PaletteKind::Command => 0,
            PaletteKind::Tab => 1,
            PaletteKind::Bookmark => 2,
            PaletteKind::History => 3,
        }
    }
}

/// What activating a row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteTarget {
    Command(PaletteCommand),
    Tab(u64),
    Url(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaletteCommand {
    NewTab,
    CloseTab,
    ReopenClosedTab,
    Reload,
    Back,
    Forward,
    GoHome,
    FocusAddressBar,
    FindInPage,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    SaveScreenshot,
    SavePdf,
    DevTools,
    BookmarkThisPage,
    ToggleBookmarksBar,
    ToggleDensity,
    ToggleTabLayout,
    ToggleMobileView,
    ToggleTheme,
    Settings,
    CheckForUpdates,
    OpenDownloads,
    ExportBackup,
    ImportBackup,
    ExportBookmarksHtml,
    ImportBookmarksHtml,
    ClearCompletedDownloads,
}

/// A candidate row before ranking.
#[derive(Debug, Clone)]
pub struct PaletteEntry {
    pub kind: PaletteKind,
    pub title: String,
    pub subtitle: String,
    /// Extra words that should match but are not displayed (e.g. synonyms).
    pub keywords: String,
    pub shortcut: &'static str,
    pub enabled: bool,
    pub target: PaletteTarget,
    /// Favicon lookup key (URL) for tabs, bookmarks and history.
    pub url: String,
}

impl PaletteEntry {
    pub fn command(
        cmd: PaletteCommand,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        keywords: &str,
        shortcut: &'static str,
        enabled: bool,
    ) -> Self {
        Self {
            kind: PaletteKind::Command,
            title: title.into(),
            subtitle: subtitle.into(),
            keywords: keywords.to_string(),
            shortcut,
            enabled,
            target: PaletteTarget::Command(cmd),
            url: String::new(),
        }
    }
}

/// Splits a leading prefix character off the query.
pub fn parse_palette_query(raw: &str) -> (PaletteScope, String) {
    let trimmed = raw.trim_start();
    let mut chars = trimmed.chars();
    let (scope, rest) = match chars.next() {
        Some('>') => (PaletteScope::Commands, chars.as_str()),
        Some('@') => (PaletteScope::Tabs, chars.as_str()),
        Some('*') => (PaletteScope::Bookmarks, chars.as_str()),
        Some('#') => (PaletteScope::History, chars.as_str()),
        _ => (PaletteScope::All, trimmed),
    };
    (scope, rest.trim().to_string())
}

fn is_word_boundary(prev: Option<char>) -> bool {
    match prev {
        None => true,
        Some(c) => !c.is_alphanumeric(),
    }
}

/// Fuzzy subsequence score of a needle against a haystack (case-insensitive).
/// Returns None when the needle is not a subsequence of the haystack.
/// Higher is better: consecutive runs, word starts and prefix matches earn bonuses.
pub fn fuzzy_score(needle: &str, haystack: &str) -> Option<i32> {
    let n: Vec<char> = needle.chars().flat_map(|c| c.to_lowercase()).collect();
    if n.is_empty() {
        return Some(0);
    }
    let h: Vec<char> = haystack.chars().flat_map(|c| c.to_lowercase()).collect();
    if n.len() > h.len() {
        return None;
    }

    // Greedy forward pass to find the earliest end position of a match.
    let mut ni = 0;
    let mut end = None;
    for (i, c) in h.iter().enumerate() {
        if *c == n[ni] {
            ni += 1;
            if ni == n.len() {
                end = Some(i);
                break;
            }
        }
    }
    let end = end?;

    // Walk backwards from that end to find the tightest window containing the match.
    let mut ni = n.len();
    let mut start = 0;
    let mut i = end + 1;
    while i > 0 {
        i -= 1;
        if h[i] == n[ni - 1] {
            ni -= 1;
            if ni == 0 {
                start = i;
                break;
            }
        }
    }

    let mut score: i32 = 0;
    let mut ni = 0;
    let mut prev_matched: Option<usize> = None;
    for i in start..=end {
        if ni < n.len() && h[i] == n[ni] {
            score += 10;
            if let Some(p) = prev_matched {
                if p + 1 == i {
                    score += 12;
                }
            }
            if is_word_boundary(if i == 0 { None } else { Some(h[i - 1]) }) {
                score += 14;
            }
            if i == 0 {
                score += 16;
            }
            prev_matched = Some(i);
            ni += 1;
        }
    }
    // Prefer compact matches and shorter targets.
    let window = (end - start + 1) as i32;
    score -= (window - n.len() as i32) * 3;
    score -= (h.len() as i32) / 12;

    let hs: String = h.iter().collect();
    let ns: String = n.iter().collect();
    if hs == ns {
        score += 40;
    } else if hs.starts_with(&ns) {
        score += 20;
    } else if hs.contains(&ns) {
        score += 10;
    }
    Some(score)
}

/// Scores an entry against a (prefix-stripped) query. Every whitespace-separated
/// token must match the title, subtitle or keywords. Title matches weigh most.
pub fn score_entry(query: &str, entry: &PaletteEntry) -> Option<i32> {
    let tokens: Vec<&str> = query.split_whitespace().collect();
    if tokens.is_empty() {
        return Some(0);
    }
    let mut total = 0;
    for tok in tokens {
        let t = fuzzy_score(tok, &entry.title);
        let s = fuzzy_score(tok, &entry.subtitle).map(|v| v - 12);
        let k = fuzzy_score(tok, &entry.keywords).map(|v| v - 18);
        let best = [t, s, k].into_iter().flatten().max()?;
        total += best;
    }
    Some(total)
}

/// Returns indices into the entries in display order.
///
/// With an empty query and no prefix, commands and open tabs are shown in their
/// given order. With a prefix and an empty query, every entry of that source is
/// shown in its given order. Otherwise results are ranked by fuzzy score.
pub fn rank_palette(raw_query: &str, entries: &[PaletteEntry], limit: usize) -> Vec<usize> {
    let (scope, query) = parse_palette_query(raw_query);
    if limit == 0 {
        return Vec::new();
    }
    if query.is_empty() {
        return entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if scope == PaletteScope::All {
                    matches!(e.kind, PaletteKind::Command | PaletteKind::Tab)
                } else {
                    e.kind.in_scope(scope)
                }
            })
            .map(|(i, _)| i)
            .take(limit)
            .collect();
    }

    let mut scored: Vec<(i32, usize)> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.kind.in_scope(scope))
        .filter_map(|(i, e)| score_entry(&query, e).map(|s| (s, i)))
        .collect();

    scored.sort_by(|(sa, ia), (sb, ib)| {
        let ea = &entries[*ia];
        let eb = &entries[*ib];
        sb.cmp(sa)
            .then_with(|| eb.enabled.cmp(&ea.enabled))
            .then_with(|| ea.kind.tie_rank().cmp(&eb.kind.tie_rank()))
            .then_with(|| ia.cmp(ib))
    });
    scored.into_iter().take(limit).map(|(_, i)| i).collect()
}

/// Builds bookmark and history candidates, reusing the address-suggestion data.
/// Bookmarks come first; history entries whose URL is already bookmarked are
/// skipped for the history list, and repeated history URLs are merged (most
/// recent title wins, newest first).
pub fn bookmark_history_entries(
    bookmarks: &[BookmarkEntry],
    history: &[HistoryEntry],
) -> (Vec<PaletteEntry>, Vec<PaletteEntry>) {
    let mut bm_entries = Vec::new();
    let mut bm_keys: HashSet<String> = HashSet::new();
    for b in bookmarks {
        if b.url.trim().is_empty() || b.url.starts_with("about:") {
            continue;
        }
        let key = b.url.trim().trim_end_matches('/').to_ascii_lowercase();
        if !bm_keys.insert(key) {
            continue;
        }
        bm_entries.push(PaletteEntry {
            kind: PaletteKind::Bookmark,
            title: if b.title.trim().is_empty() {
                b.url.clone()
            } else {
                b.title.clone()
            },
            subtitle: b.url.clone(),
            keywords: String::new(),
            shortcut: "",
            enabled: true,
            target: PaletteTarget::Url(b.url.clone()),
            url: b.url.clone(),
        });
    }

    let mut order: Vec<usize> = (0..history.len()).collect();
    order.sort_by(|a, b| history[*b].visited_utc.cmp(&history[*a].visited_utc));
    let mut seen: HashMap<String, ()> = HashMap::new();
    let mut hist_entries = Vec::new();
    for i in order {
        let h = &history[i];
        if h.url.trim().is_empty() || h.url.starts_with("about:") {
            continue;
        }
        let key = h.url.trim().trim_end_matches('/').to_ascii_lowercase();
        if bm_keys.contains(&key) || seen.insert(key, ()).is_some() {
            continue;
        }
        hist_entries.push(PaletteEntry {
            kind: PaletteKind::History,
            title: if h.title.trim().is_empty() {
                h.url.clone()
            } else {
                h.title.clone()
            },
            subtitle: h.url.clone(),
            keywords: String::new(),
            shortcut: "",
            enabled: true,
            target: PaletteTarget::Url(h.url.clone()),
            url: h.url.clone(),
        });
    }
    (bm_entries, hist_entries)
}

/// Moves a selection index by delta with wrapping.
pub fn move_selection(current: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let len_i = len as isize;
    let cur = (current.min(len - 1)) as isize;
    (((cur + delta) % len_i + len_i) % len_i) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Utc};

    fn cmd(title: &str) -> PaletteEntry {
        PaletteEntry::command(PaletteCommand::NewTab, title, "", "", "", true)
    }

    #[test]
    fn prefixes_select_scope_and_strip_whitespace() {
        assert_eq!(parse_palette_query("zoom"), (PaletteScope::All, "zoom".into()));
        assert_eq!(parse_palette_query(">  zoom"), (PaletteScope::Commands, "zoom".into()));
        assert_eq!(parse_palette_query("@tab"), (PaletteScope::Tabs, "tab".into()));
        assert_eq!(parse_palette_query("*"), (PaletteScope::Bookmarks, "".into()));
        assert_eq!(parse_palette_query("  #git"), (PaletteScope::History, "git".into()));
    }

    #[test]
    fn fuzzy_requires_subsequence() {
        assert!(fuzzy_score("nt", "New tab").is_some());
        assert!(fuzzy_score("xyz", "New tab").is_none());
        assert!(fuzzy_score("bbaat", "New tab").is_none());
        assert_eq!(fuzzy_score("", "anything"), Some(0));
    }

    #[test]
    fn prefix_and_word_boundary_matches_rank_higher() {
        let prefix = fuzzy_score("set", "Settings").unwrap();
        let middle = fuzzy_score("set", "Reset zoom").unwrap();
        assert!(prefix > middle, "prefix {prefix} vs middle {middle}");

        let boundary = fuzzy_score("cp", "Command palette").unwrap();
        let inner = fuzzy_score("cp", "recipe").unwrap();
        assert!(boundary > inner, "boundary {boundary} vs inner {inner}");
    }

    #[test]
    fn consecutive_matches_beat_gaps() {
        let consec = fuzzy_score("rel", "Reload").unwrap();
        let gaps = fuzzy_score("rel", "Remove element").unwrap();
        assert!(consec > gaps);
    }

    #[test]
    fn empty_query_shows_commands_and_tabs_only() {
        let mut entries = vec![cmd("New tab"), cmd("Reload")];
        entries.push(PaletteEntry {
            kind: PaletteKind::Tab,
            ..cmd("Docs")
        });
        entries.push(PaletteEntry {
            kind: PaletteKind::Bookmark,
            ..cmd("Rust")
        });
        entries.push(PaletteEntry {
            kind: PaletteKind::History,
            ..cmd("News")
        });
        assert_eq!(rank_palette("", &entries, 50), vec![0, 1, 2]);
        assert_eq!(rank_palette(">", &entries, 50), vec![0, 1]);
        assert_eq!(rank_palette("@", &entries, 50), vec![2]);
        assert_eq!(rank_palette("*", &entries, 50), vec![3]);
        assert_eq!(rank_palette("#", &entries, 50), vec![4]);
    }

    #[test]
    fn prefixes_limit_search_results_to_one_source() {
        let mut entries = vec![cmd("GitHub home")];
        entries.push(PaletteEntry {
            kind: PaletteKind::History,
            title: "GitHub".into(),
            subtitle: "https://github.com/".into(),
            ..cmd("")
        });
        entries.push(PaletteEntry {
            kind: PaletteKind::Bookmark,
            title: "GitHub repo".into(),
            subtitle: "https://github.com/mehran".into(),
            ..cmd("")
        });
        assert_eq!(rank_palette("#git", &entries, 50), vec![1]);
        assert_eq!(rank_palette("*git", &entries, 50), vec![2]);
        assert_eq!(rank_palette(">git", &entries, 50), vec![0]);
        let all = rank_palette("git", &entries, 50);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0], 0, "command wins ties: {all:?}");
    }

    #[test]
    fn matches_subtitle_url_and_keywords() {
        let entries = vec![
            PaletteEntry {
                keywords: "refresh".into(),
                ..cmd("Reload")
            },
            PaletteEntry {
                kind: PaletteKind::History,
                title: "Docs".into(),
                subtitle: "https://docs.rs/gpui".into(),
                ..cmd("")
            },
        ];
        assert_eq!(rank_palette("refresh", &entries, 10), vec![0]);
        assert_eq!(rank_palette("gpui", &entries, 10), vec![1]);
        assert!(rank_palette("nomatch", &entries, 10).is_empty());
    }

    #[test]
    fn multi_token_queries_require_every_token() {
        let entries = vec![cmd("Save page as PDF"), cmd("Save screenshot")];
        assert_eq!(rank_palette("save pdf", &entries, 10), vec![0]);
    }

    #[test]
    fn disabled_commands_rank_after_enabled_ties() {
        let mut a = cmd("Reload");
        a.enabled = false;
        let b = PaletteEntry {
            kind: PaletteKind::Tab,
            ..cmd("Reload")
        };
        let entries = vec![a, b];
        assert_eq!(rank_palette("reload", &entries, 10), vec![1, 0]);
    }

    #[test]
    fn respects_limit() {
        let entries: Vec<PaletteEntry> = (0..20).map(|i| cmd(&format!("Command {i}"))).collect();
        assert_eq!(rank_palette("", &entries, 5).len(), 5);
        assert_eq!(rank_palette("command", &entries, 7).len(), 7);
    }

    #[test]
    fn bookmark_and_history_entries_dedupe() {
        let now = Utc::now();
        let bookmarks = vec![BookmarkEntry {
            title: "Rust".into(),
            url: "https://www.rust-lang.org/".into(),
            added_utc: now,
            icon: None,
        }];
        let history = vec![
            HistoryEntry {
                title: "Rust old".into(),
                url: "https://www.rust-lang.org".into(),
                visited_utc: now - Duration::days(1),
            },
            HistoryEntry {
                title: "Docs".into(),
                url: "https://docs.rs/".into(),
                visited_utc: now - Duration::hours(3),
            },
            HistoryEntry {
                title: "Docs latest".into(),
                url: "https://docs.rs".into(),
                visited_utc: now,
            },
            HistoryEntry {
                title: "Settings".into(),
                url: "about:settings".into(),
                visited_utc: now,
            },
        ];
        let (bm, hist) = bookmark_history_entries(&bookmarks, &history);
        assert_eq!(bm.len(), 1);
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].title, "Docs latest");
        assert_eq!(hist[0].kind, PaletteKind::History);
    }

    #[test]
    fn selection_wraps_in_both_directions() {
        assert_eq!(move_selection(0, 5, -1), 4);
        assert_eq!(move_selection(4, 5, 1), 0);
        assert_eq!(move_selection(2, 5, 10), 2);
        assert_eq!(move_selection(0, 0, 1), 0);
    }
}
