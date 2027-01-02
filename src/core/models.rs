use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const DEFAULT_HTTP_FLOW_URL_HEADER: &str = "httpflow-proxy";
pub const DEFAULT_HTTP_FLOW_NO_REDIRECT_HEADER: &str = "httpflow-no-redirect";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ThemeMode::System => "System",
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" => ThemeMode::Light,
            "dark" => ThemeMode::Dark,
            _ => ThemeMode::System,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiDensity {
    #[default]
    Compact,
    Comfort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartupBehavior {
    #[default]
    Restore,
    Home,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabLayout {
    Horizontal,
    Vertical,
}

impl TabLayout {
    pub fn as_str(&self) -> &'static str {
        match self {
            TabLayout::Horizontal => "Horizontal",
            TabLayout::Vertical => "Vertical",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("vertical") {
            TabLayout::Vertical
        } else {
            TabLayout::Horizontal
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProxyMode {
    Disabled,
    IpProxy,
    HttpFlowProxy,
}

impl ProxyMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ProxyMode::Disabled => "Disabled",
            ProxyMode::IpProxy => "IP proxy",
            ProxyMode::HttpFlowProxy => "HttpFlowProxy",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "ip proxy" | "ipproxy" | "ip" => ProxyMode::IpProxy,
            "httpflowproxy" | "url proxy" | "urlproxy" | "httpflow" => ProxyMode::HttpFlowProxy,
            _ => ProxyMode::Disabled,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IpProxyType {
    Http,
    Https,
    Socks4,
    Socks5,
}

impl IpProxyType {
    pub fn as_str(&self) -> &'static str {
        match self {
            IpProxyType::Http => "http",
            IpProxyType::Https => "https",
            IpProxyType::Socks4 => "socks4",
            IpProxyType::Socks5 => "socks5",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "https" => IpProxyType::Https,
            "socks4" => IpProxyType::Socks4,
            "socks5" => IpProxyType::Socks5,
            _ => IpProxyType::Http,
        }
    }
}

fn default_home_page() -> String {
    "https://www.google.com".to_string()
}
fn default_search_template() -> String {
    "https://www.google.com/search?q={0}".to_string()
}
fn default_true() -> bool {
    true
}
fn default_tab_layout() -> String {
    "Horizontal".to_string()
}
fn default_tab_rail_width() -> f64 {
    220.0
}
fn default_zoom() -> f64 {
    1.0
}
fn default_theme() -> String {
    "System".to_string()
}
fn default_ui_font() -> String {
    "Segoe UI".to_string()
}
fn default_proxy_type() -> String {
    "http".to_string()
}
fn default_url_header_name() -> String {
    DEFAULT_HTTP_FLOW_URL_HEADER.to_string()
}
fn default_no_redirect_header_name() -> String {
    DEFAULT_HTTP_FLOW_NO_REDIRECT_HEADER.to_string()
}
fn default_font() -> String {
    "Vazirmatn".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AppSettings {
    #[serde(default = "default_home_page")]
    pub home_page: String,
    #[serde(default = "default_search_template")]
    pub search_template: String,
    #[serde(default = "default_true")]
    pub show_bookmarks_bar: bool,
    #[serde(default = "default_true")]
    pub tabs_enabled: bool,
    #[serde(default)]
    pub mobile_view: bool,
    #[serde(default = "default_tab_layout")]
    pub tab_layout: String,
    #[serde(default = "default_tab_rail_width")]
    pub tab_rail_width: f64,
    #[serde(default = "default_true")]
    pub show_toolbar: bool,
    #[serde(default = "default_true")]
    pub pull_to_refresh: bool,
    #[serde(default = "default_zoom")]
    pub default_zoom: f64,
    #[serde(default = "default_theme")]
    pub theme_override: String,
    #[serde(default)]
    pub accent_color: String,
    #[serde(default = "default_ui_font")]
    pub ui_font: String,
    #[serde(default)]
    pub ui_density: UiDensity,
    #[serde(default)]
    pub window_width: Option<f64>,
    #[serde(default)]
    pub window_height: Option<f64>,
    #[serde(default)]
    pub window_x: Option<f64>,
    #[serde(default)]
    pub window_y: Option<f64>,
    #[serde(default)]
    pub window_maximized: bool,
    #[serde(default)]
    pub proxy: ProxySettings,
    #[serde(default)]
    pub web_font: WebFontSettings,
    #[serde(default)]
    pub startup_behavior: StartupBehavior,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub last_update_check_utc: Option<DateTime<Utc>>,
    /// Folder for downloads. Empty means the user's Downloads folder.
    #[serde(default)]
    pub download_folder: String,
    #[serde(default)]
    pub ask_download_location: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            home_page: default_home_page(),
            search_template: default_search_template(),
            show_bookmarks_bar: true,
            tabs_enabled: true,
            mobile_view: false,
            tab_layout: default_tab_layout(),
            tab_rail_width: default_tab_rail_width(),
            show_toolbar: true,
            pull_to_refresh: true,
            default_zoom: default_zoom(),
            theme_override: default_theme(),
            accent_color: String::new(),
            ui_font: default_ui_font(),
            ui_density: UiDensity::Compact,
            window_width: None,
            window_height: None,
            window_x: None,
            window_y: None,
            window_maximized: false,
            proxy: ProxySettings::default(),
            web_font: WebFontSettings::default(),
            startup_behavior: StartupBehavior::Restore,
            auto_check_updates: true,
            last_update_check_utc: None,
            download_folder: String::new(),
            ask_download_location: false,
        }
    }
}

impl AppSettings {
    pub fn theme_mode(&self) -> ThemeMode {
        ThemeMode::from_str_lossy(&self.theme_override)
    }

    pub fn tab_layout_enum(&self) -> TabLayout {
        TabLayout::from_str_lossy(&self.tab_layout)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ProxySettings {
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_proxy_type")]
    pub r#type: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password_protected: String,
    #[serde(default)]
    pub url: String,
    #[serde(default = "default_url_header_name")]
    pub url_header_name: String,
    #[serde(default = "default_no_redirect_header_name")]
    pub no_redirect_header_name: String,
}

impl Default for ProxySettings {
    fn default() -> Self {
        Self {
            mode: Some("Disabled".to_string()),
            enabled: false,
            r#type: default_proxy_type(),
            host: String::new(),
            port: 0,
            username: String::new(),
            password_protected: String::new(),
            url: String::new(),
            url_header_name: default_url_header_name(),
            no_redirect_header_name: default_no_redirect_header_name(),
        }
    }
}

impl ProxySettings {
    pub fn resolved_mode(&self) -> ProxyMode {
        if let Some(ref m) = self.mode {
            ProxyMode::from_str_lossy(m)
        } else if self.enabled {
            ProxyMode::IpProxy
        } else {
            ProxyMode::Disabled
        }
    }

    pub fn set_mode(&mut self, mode: ProxyMode) {
        self.mode = Some(mode.as_str().to_string());
        self.enabled = mode == ProxyMode::IpProxy;
    }

    pub fn effective_url_header_name(&self) -> String {
        let trimmed = self.url_header_name.trim();
        if trimmed.is_empty() {
            DEFAULT_HTTP_FLOW_URL_HEADER.to_string()
        } else {
            trimmed.to_string()
        }
    }

    pub fn effective_no_redirect_header_name(&self) -> String {
        let trimmed = self.no_redirect_header_name.trim();
        if trimmed.is_empty() {
            DEFAULT_HTTP_FLOW_NO_REDIRECT_HEADER.to_string()
        } else {
            trimmed.to_string()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct WebFontSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_font")]
    pub default_font: String,
    #[serde(default)]
    pub per_site: Vec<WebFontRule>,
}

impl Default for WebFontSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            default_font: default_font(),
            per_site: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct WebFontRule {
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub font: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct BookmarkEntry {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default = "Utc::now")]
    pub added_utc: DateTime<Utc>,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct HistoryEntry {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default = "Utc::now")]
    pub visited_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum DownloadState {
    #[default]
    InProgress,
    Paused,
    Completed,
    Interrupted,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
#[derive(Default)]
pub struct DownloadRecord {
    /// Stable identifier persisted across restarts.
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub result_file_path: String,
    #[serde(default = "default_download_state")]
    pub state: DownloadState,
    #[serde(default)]
    pub bytes_received: i64,
    #[serde(default)]
    pub total_bytes: i64,
    #[serde(default = "Utc::now")]
    pub started_utc: DateTime<Utc>,
    /// Whether an interrupted download can be resumed by the live operation.
    #[serde(default)]
    pub can_resume: bool,
}

fn default_download_state() -> DownloadState {
    DownloadState::InProgress
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct SavedTab {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct SessionData {
    #[serde(default)]
    pub tabs: Vec<SavedTab>,
    #[serde(default)]
    pub active_index: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_font_defaults_and_roundtrips() {
        let def = AppSettings::default();
        assert_eq!(def.ui_font, "Segoe UI");

        let from_legacy: AppSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(from_legacy.ui_font, "Segoe UI");

        let mut custom = AppSettings::default();
        custom.ui_font = "Open Sans".to_string();
        let json = serde_json::to_string(&custom).unwrap();
        let back: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.ui_font, "Open Sans");
    }

    #[test]
    fn ui_density_defaults_and_roundtrips() {
        let def = AppSettings::default();
        assert_eq!(def.ui_density, UiDensity::Compact);

        let from_legacy: AppSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(from_legacy.ui_density, UiDensity::Compact);

        let mut comfort = AppSettings::default();
        comfort.ui_density = UiDensity::Comfort;
        let json = serde_json::to_string(&comfort).unwrap();
        assert!(json.contains(r#""UiDensity":"comfort""#));
        let back: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.ui_density, UiDensity::Comfort);
    }

    #[test]
    fn startup_behavior_and_update_settings_default_and_roundtrip() {
        let from_legacy: AppSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(from_legacy.startup_behavior, StartupBehavior::Restore);
        assert!(from_legacy.auto_check_updates);
        assert!(from_legacy.last_update_check_utc.is_none());

        let mut s = AppSettings::default();
        s.startup_behavior = StartupBehavior::Home;
        s.auto_check_updates = false;
        let json = serde_json::to_string(&s).unwrap();
        let back: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.startup_behavior, StartupBehavior::Home);
        assert!(!back.auto_check_updates);
    }

    #[test]
    fn session_data_roundtrips() {
        let session = SessionData {
            tabs: vec![
                SavedTab {
                    url: "https://example.com/".to_string(),
                    title: "Example".to_string(),
                    pinned: true,
                },
                SavedTab {
                    url: "https://rust-lang.org/".to_string(),
                    title: "Rust".to_string(),
                    pinned: false,
                },
            ],
            active_index: 1,
        };
        let json = serde_json::to_string(&session).unwrap();
        let back: SessionData = serde_json::from_str(&json).unwrap();
        assert_eq!(back, session);
    }
}
