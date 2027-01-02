use crate::core::command_palette::{
    bookmark_history_entries, move_selection, rank_palette, PaletteCommand, PaletteEntry,
    PaletteKind, PaletteTarget,
};
use crate::core::models::{
    AppSettings, BookmarkEntry, DownloadRecord, DownloadState, HistoryEntry, IpProxyType,
    ProxyMode, SavedTab, SessionData, StartupBehavior, TabLayout, ThemeMode, UiDensity,
    WebFontRule,
};
use crate::core::services::{
    ensure_fonts_seeded, fetch_favicon_base64, zoom_in, zoom_out, BookmarksService,
    DownloadsService, HistoryService, SessionService, SettingsService, ZoomService,
};
use crate::core::suggestions::{compute_suggestions, AddressSuggestion};
use crate::core::updater::{self, UpdateInfo};
use crate::core::storage::StoragePaths;
use crate::core::tab_strip::{
    clamp_rail_width, item_extent, max_offset, HORIZONTAL_TAB_MAX, HORIZONTAL_TAB_MIN,
};
use crate::core::url_helper::{extract_host, resolve_input};
use crate::core::web_fonts::{normalize_host, BUNDLED_FONTS};
use crate::platform::theme::{is_valid_hex_color, ThemePalette};
use crate::platform::ipc::{EmbedConfig, IpcClient, IpcCommand, IpcOutbound};
use crate::platform::{dpapi, win32};
use crate::ui::icons::{
    svg_icon, ICON_ARROW_LEFT, ICON_ARROW_RIGHT, ICON_CHEVRON_DOWN, ICON_CHEVRON_UP,
    ICON_COPY, ICON_CORNER_DOWN_LEFT, ICON_GLOBE, ICON_HOME,
    ICON_MINUS, ICON_MORE_VERTICAL, ICON_PLUS, ICON_ROTATE_CW, ICON_SEARCH, ICON_SETTINGS,
    ICON_SQUARE, ICON_STAR, ICON_STAR_FILLED, ICON_X, ICON_CAMERA, ICON_CLOCK, ICON_CODE,
    ICON_DOWNLOAD, ICON_FILE_TEXT, ICON_PALETTE, ICON_SLIDERS,
};
use crate::ui::settings_view::render_settings_page;
use crate::ui::text_input::{TextInput, TextInputEvent};
use crate::webview::manager::{WebViewEvent, WebViewManager, WebViewShortcut};
use base64::Engine as _;
use chrono::Utc;
use crossbeam_channel::{unbounded, Receiver};
use gpui::prelude::*;
use gpui::{
    actions, div, px, rgba, Context, Entity, FocusHandle, Focusable, MouseButton,
    MouseMoveEvent, MouseUpEvent, Render, ScrollEvent, ScrollHandle, SharedString, Window, WindowControlArea,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

actions!(
    browser,
    [
        ReloadPage,
        FocusAddressBar,
        ReopenClosedTab,
        NewTab,
        CloseTab,
        OpenFindBar,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        OpenDevTools,
        OpenCommandPalette,
        OpenDownloads
    ]
);

#[derive(Debug, Clone)]
enum UpdateMsg {
    Checked {
        manual: bool,
        result: Result<Option<UpdateInfo>, String>,
    },
    InstallFailed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Appearance,
    Fonts,
    Proxy,
    Downloads,
    History,
}

fn decode_image_from_bytes(bytes: Vec<u8>) -> Option<Arc<gpui::Image>> {
    if bytes.len() < 4 {
        return None;
    }
    let fmt = if bytes.starts_with(b"\x89PNG") {
        gpui::ImageFormat::Png
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        gpui::ImageFormat::Jpeg
    } else if bytes.starts_with(b"GIF8") {
        gpui::ImageFormat::Gif
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        gpui::ImageFormat::Webp
    } else if bytes.starts_with(b"BM") {
        gpui::ImageFormat::Bmp
    } else if bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        gpui::ImageFormat::Ico
    } else {
        gpui::ImageFormat::Png
    };
    Some(Arc::new(gpui::Image::from_bytes(fmt, bytes)))
}

#[derive(Debug, Clone)]
pub struct BrowserTab {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub is_settings: bool,
    pub is_loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub favicon_uri: Option<String>,
    pub favicon_png: Option<Vec<u8>>,
    pub favicon_img: Option<Arc<gpui::Image>>,
    pub pending_http_fallback: Option<String>,
    pub pinned: bool,
    pub zoom: f64,
}

#[derive(Debug, Clone)]
pub struct ClosedTabEntry {
    pub title: String,
    pub url: String,
}

const TITLE_PNG: &[u8] = include_bytes!("../../assets/title_32.png");
const MAX_CLOSED_TABS: usize = 15;
const TAB_ACCENT_LINE_H: f32 = 2.0;
const FIND_BAR_H: f32 = 34.0;
const UPDATE_BANNER_H: f32 = 34.0;
const NOTICE_BAR_H: f32 = 28.0;
const PALETTE_VISIBLE_ROWS: usize = 10;

#[derive(Debug, Clone, Copy)]
pub struct DensityMetrics {
    pub titlebar_h: f32,
    pub tabstrip_h: f32,
    pub htab_h: f32,
    pub tabstrip_btn: f32,
    pub tabstrip_icon: f32,
    pub vtab_h: f32,
    pub tab_font: f32,
    pub tab_icon: f32,
    pub toolbar_h: f32,
    pub toolbar_btn: f32,
    pub toolbar_icon: f32,
    pub addr_h: f32,
    pub toolbar_gap: f32,
    pub toolbar_px: f32,
    pub bookmarks_h: f32,
}

impl DensityMetrics {
    pub fn for_density(density: UiDensity) -> Self {
        match density {
            UiDensity::Compact => Self {
                titlebar_h: 28.0,
                tabstrip_h: 27.0,
                htab_h: 24.0,
                tabstrip_btn: 22.0,
                tabstrip_icon: 14.5,
                vtab_h: 26.0,
                tab_font: 11.5,
                tab_icon: 13.0,
                toolbar_h: 32.0,
                toolbar_btn: 26.0,
                toolbar_icon: 15.5,
                addr_h: 24.0,
                toolbar_gap: 4.0,
                toolbar_px: 6.0,
                bookmarks_h: 26.0,
            },
            UiDensity::Comfort => Self {
                titlebar_h: 30.0,
                tabstrip_h: 34.0,
                htab_h: 30.0,
                tabstrip_btn: 26.0,
                tabstrip_icon: 16.0,
                vtab_h: 32.0,
                tab_font: 12.5,
                tab_icon: 14.5,
                toolbar_h: 40.0,
                toolbar_btn: 30.0,
                toolbar_icon: 17.5,
                addr_h: 28.0,
                toolbar_gap: 6.0,
                toolbar_px: 10.0,
                bookmarks_h: 30.0,
            },
        }
    }
}
const SPLITTER_W: f32 = 4.0;

pub struct BrowserView {
    focus_handle: FocusHandle,
    paths: StoragePaths,
    settings_svc: SettingsService,
    bookmarks_svc: BookmarksService,
    pub(crate) history_svc: HistoryService,
    downloads_svc: DownloadsService,
    session_svc: SessionService,
    zoom_svc: ZoomService,
    site_zooms: HashMap<String, f64>,

    pub(crate) settings: AppSettings,
    pub(crate) palette: ThemePalette,
    pub(crate) tabs: Vec<BrowserTab>,
    pub(crate) active_tab_id: Option<u64>,
    pub(crate) next_tab_id: u64,
    pub(crate) closed_tabs: Vec<ClosedTabEntry>,

    pub(crate) bookmarks: Vec<BookmarkEntry>,
    pub(crate) history: Vec<HistoryEntry>,
    pub(crate) downloads: Vec<DownloadRecord>,
    download_id_to_idx: HashMap<u64, usize>,
    /// Per download: (last sample time, bytes at sample, smoothed bytes/sec).
    download_speed: HashMap<u64, (Instant, i64, f64)>,
    download_speed_now: HashMap<u64, f64>,
    pub(crate) backup_include_history: bool,
    pub(crate) backup_status: String,
    pub(crate) pending_import: Option<crate::core::backup::BackupFile>,

    pub(crate) settings_section: SettingsSection,
    pub(crate) last_browsed_host: String,
    pub(crate) available_ui_fonts: Vec<String>,
    pub(crate) ui_font_dropdown_open: bool,
    pub(crate) ui_font_scroll_y: f32,
    pending_focus_address_bar: bool,
    pending_focus_find_bar: bool,
    pending_focus_window: bool,

    // Find in page
    find_bar_open: bool,
    find_input: Entity<TextInput>,
    find_active_match: i32,
    find_match_count: i32,

    // Address bar suggestions
    addr_suggestions: Vec<AddressSuggestion>,
    addr_suggestions_open: bool,
    addr_suggestion_idx: Option<usize>,

    // Command palette (Ctrl+Shift+P)
    command_palette_open: bool,
    palette_input: Entity<TextInput>,
    pending_focus_palette: bool,
    palette_entries: Vec<PaletteEntry>,
    palette_results: Vec<usize>,
    palette_selected: usize,
    palette_scroll: ScrollHandle,

    // Action toast notice (screenshot/PDF)
    action_notice: Option<(String, Instant)>,

    // Auto-update (standalone only)
    update_available: Option<UpdateInfo>,
    update_dismissed: bool,
    pub(crate) update_checking: bool,
    pub(crate) update_downloading: bool,
    pub(crate) update_status: String,
    update_tx: crossbeam_channel::Sender<UpdateMsg>,
    update_rx: Receiver<UpdateMsg>,

    tabs_menu_open: bool,
    hamburger_open: bool,
    addr_ctx_menu: Option<(f32, f32)>,
    tab_pan_offset: f64,
    dragging_splitter: bool,
    loading_anim_start: Instant,
    loading_anim_running: bool,

    // Inputs
    address_input: Entity<TextInput>,
    hamburger_address_input: Entity<TextInput>,
    pub(crate) accent_input: Entity<TextInput>,
    pub(crate) accent_error: Option<String>,

    // Proxy settings inputs
    pub(crate) proxy_draft_mode: ProxyMode,
    pub(crate) proxy_draft_type: IpProxyType,
    pub(crate) proxy_host_input: Entity<TextInput>,
    pub(crate) proxy_port_input: Entity<TextInput>,
    pub(crate) proxy_user_input: Entity<TextInput>,
    pub(crate) proxy_pass_input: Entity<TextInput>,
    pub(crate) proxy_url_input: Entity<TextInput>,
    pub(crate) proxy_url_header_input: Entity<TextInput>,
    pub(crate) proxy_no_redirect_header_input: Entity<TextInput>,
    pub(crate) proxy_status: String,

    title_icon: Arc<gpui::Image>,
    bookmark_favicons: HashMap<String, Arc<gpui::Image>>,

    // Visual Studio VSIX embed mode + Named Pipe IPC
    embed: EmbedConfig,
    ipc: Option<IpcClient>,
    own_hwnd: Option<isize>,
    last_reported_title: String,

    // Native WebView2 manager + event receiver
    webview: Option<WebViewManager>,
    wv_tx: Option<crossbeam_channel::Sender<WebViewEvent>>,
    wv_rx: Receiver<WebViewEvent>,
}

impl BrowserView {
    pub(crate) fn is_embedded(&self) -> bool {
        self.embed.is_embedded()
    }

    pub fn new(
        embed: EmbedConfig,
        paths: StoragePaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        ensure_fonts_seeded(&paths.fonts_dir);

        let settings_svc = SettingsService::new(&paths);
        let bookmarks_svc = BookmarksService::new(&paths);
        let history_svc = HistoryService::new(&paths);
        let downloads_svc = DownloadsService::new(&paths);
        let session_svc = SessionService::new(&paths);
        let zoom_svc = ZoomService::new(&paths);
        let site_zooms = zoom_svc.load();

        let settings = settings_svc.load();
        let palette = if embed.is_embedded() {
            let (bg, fg, accent) = embed.vs_theme_colors();
            ThemePalette::from_vs_theme(bg, fg, accent)
        } else {
            ThemePalette::resolve(settings.theme_mode(), &settings.accent_color)
        };
        let bookmarks = bookmarks_svc.load();
        let history = history_svc.load();
        let mut downloads = downloads_svc.load();
        // Give legacy records stable ids and mark downloads interrupted by the last exit.
        let mut used: std::collections::HashSet<u64> =
            downloads.iter().map(|d| d.id).filter(|id| *id != 0).collect();
        let mut legacy = 1u64;
        for d in downloads.iter_mut() {
            if d.id == 0 {
                while used.contains(&legacy) {
                    legacy += 1;
                }
                d.id = legacy;
                used.insert(legacy);
            }
        }
        crate::core::downloads::mark_unfinished_as_interrupted(&mut downloads);
        downloads_svc.save(&downloads);

        // Curated favorites first, then all installed system fonts
        let curated = [
            "Segoe UI",
            "Open Sans",
            "Tahoma",
            "Arial",
            "Calibri",
            "Consolas",
            "Vazirmatn",
            "Sahel",
            "Samim",
            "Estedad",
        ];
        let mut seen = HashSet::new();
        let mut available_ui_fonts = Vec::new();
        for f in curated {
            seen.insert(f.to_ascii_lowercase());
            available_ui_fonts.push(f.to_string());
        }
        let mut sys_fonts = cx.text_system().all_font_names();
        sys_fonts.sort_by_key(|s| s.to_ascii_lowercase());
        for f in sys_fonts {
            if !f.starts_with('.') && seen.insert(f.to_ascii_lowercase()) {
                available_ui_fonts.push(f);
            }
        }

        let (wv_tx, wv_rx) = unbounded();
        let (update_tx, update_rx) = unbounded();

        let init_density = DensityMetrics::for_density(settings.ui_density);
        let address_input = cx.new(|cx| {
            TextInput::new("Search or enter address", palette, cx)
                .with_select_all_on_focus(true)
                .with_height(init_density.addr_h)
        });
        let hamburger_address_input = cx.new(|cx| {
            TextInput::new("Search or enter address", palette, cx)
                .with_select_all_on_focus(true)
                .with_height(28.0)
        });
        let find_input = cx.new(|cx| {
            TextInput::new("Find in page...", palette, cx)
                .with_select_all_on_focus(true)
                .with_height(24.0)
        });
        let palette_input = cx.new(|cx| {
            TextInput::new(
                "Search commands, tabs, bookmarks, history   >  @  *  #",
                palette,
                cx,
            )
            .with_height(30.0)
        });
        let accent_input = cx.new(|cx| {
            let mut ti = TextInput::new("#0078D4", palette, cx).with_height(26.0);
            ti.set_value(settings.accent_color.clone(), cx);
            ti
        });

        let proxy_host_input = cx.new(|cx| {
            let mut ti = TextInput::new("127.0.0.1", palette, cx).with_height(26.0);
            ti.set_value(settings.proxy.host.clone(), cx);
            ti
        });
        let proxy_port_input = cx.new(|cx| {
            let mut ti = TextInput::new("8080", palette, cx).with_height(26.0);
            if settings.proxy.port > 0 {
                ti.set_value(settings.proxy.port.to_string(), cx);
            }
            ti
        });
        let proxy_user_input = cx.new(|cx| {
            let mut ti = TextInput::new("username", palette, cx).with_height(26.0);
            ti.set_value(settings.proxy.username.clone(), cx);
            ti
        });
        let proxy_pass_input = cx.new(|cx| {
            let mut ti = TextInput::new("password", palette, cx)
                .with_password(true)
                .with_height(26.0);
            let plain = dpapi::unprotect(&settings.proxy.password_protected);
            ti.set_value(plain, cx);
            ti
        });
        let proxy_url_input = cx.new(|cx| {
            let mut ti = TextInput::new("https://proxy.example.com/", palette, cx).with_height(26.0);
            ti.set_value(settings.proxy.url.clone(), cx);
            ti
        });
        let proxy_url_header_input = cx.new(|cx| {
            let mut ti = TextInput::new("httpflow-proxy", palette, cx).with_height(26.0);
            ti.set_value(settings.proxy.effective_url_header_name(), cx);
            ti
        });
        let proxy_no_redirect_header_input = cx.new(|cx| {
            let mut ti = TextInput::new("httpflow-no-redirect", palette, cx).with_height(26.0);
            ti.set_value(settings.proxy.effective_no_redirect_header_name(), cx);
            ti
        });

        cx.subscribe(&address_input, |this, _input, ev, cx| match ev {
            TextInputEvent::Submitted(raw) => {
                let chosen = this
                    .addr_suggestion_idx
                    .and_then(|idx| this.addr_suggestions.get(idx))
                    .map(|s| s.url.clone());
                this.close_addr_suggestions();
                if let Some(url) = chosen {
                    this.navigate_input_with_mode(&url, false, cx);
                } else {
                    this.navigate_input_with_mode(raw, false, cx);
                }
            }
            TextInputEvent::ShiftSubmit(raw) => {
                this.close_addr_suggestions();
                this.navigate_input_with_mode(raw, false, cx);
            }
            TextInputEvent::CtrlSubmit(raw) => {
                this.close_addr_suggestions();
                this.navigate_input_with_mode(raw, true, cx);
            }
            TextInputEvent::Changed(raw) => {
                this.update_addr_suggestions(raw, cx);
            }
            TextInputEvent::ArrowDown => {
                if this.addr_suggestions_open && !this.addr_suggestions.is_empty() {
                    let len = this.addr_suggestions.len();
                    this.addr_suggestion_idx = Some(match this.addr_suggestion_idx {
                        None => 0,
                        Some(i) => (i + 1) % len,
                    });
                    cx.notify();
                }
            }
            TextInputEvent::ArrowUp => {
                if this.addr_suggestions_open && !this.addr_suggestions.is_empty() {
                    let len = this.addr_suggestions.len();
                    this.addr_suggestion_idx = match this.addr_suggestion_idx {
                        None => Some(len - 1),
                        Some(0) => None,
                        Some(i) => Some(i - 1),
                    };
                    cx.notify();
                }
            }
            TextInputEvent::Escape => {
                if this.addr_suggestions_open {
                    this.close_addr_suggestions();
                    cx.notify();
                }
            }
            TextInputEvent::RightClicked { x, y } => {
                this.addr_suggestions_open = false;
                this.addr_ctx_menu = Some((*x, *y));
                this.tabs_menu_open = false;
                this.hamburger_open = false;
                this.sync_overlay_visibility();
                cx.notify();
            }
            _ => {}
        })
        .detach();

        cx.subscribe(&find_input, |this, _input, ev, cx| match ev {
            TextInputEvent::Changed(term) => {
                if term.is_empty() {
                    this.find_active_match = 0;
                    this.find_match_count = 0;
                }
                if let (Some(id), Some(wv)) = (this.active_tab_id, &this.webview) {
                    if !this.is_settings_active() {
                        wv.find_start(id, term);
                    }
                }
                cx.notify();
            }
            TextInputEvent::Submitted(_) => {
                if let (Some(id), Some(wv)) = (this.active_tab_id, &this.webview) {
                    if !this.is_settings_active() {
                        wv.find_next(id);
                    }
                }
            }
            TextInputEvent::ShiftSubmit(_) => {
                if let (Some(id), Some(wv)) = (this.active_tab_id, &this.webview) {
                    if !this.is_settings_active() {
                        wv.find_previous(id);
                    }
                }
            }
            TextInputEvent::Escape => {
                this.close_find_bar(cx);
            }
            _ => {}
        })
        .detach();

        cx.subscribe(&palette_input, |this, _input, ev, cx| {
            if !this.command_palette_open {
                return;
            }
            match ev {
                TextInputEvent::Changed(_) => {
                    this.refresh_palette_results(cx);
                }
                TextInputEvent::ArrowDown => this.move_palette_selection(1, cx),
                TextInputEvent::ArrowUp => this.move_palette_selection(-1, cx),
                TextInputEvent::PageDown => this.move_palette_selection(PALETTE_VISIBLE_ROWS as isize, cx),
                TextInputEvent::PageUp => this.move_palette_selection(-(PALETTE_VISIBLE_ROWS as isize), cx),
                TextInputEvent::Submitted(_) => this.run_palette_selection(cx),
                TextInputEvent::Escape => this.close_command_palette(cx),
                _ => {}
            }
        })
        .detach();

        cx.subscribe(&hamburger_address_input, |this, _input, ev, cx| match ev {
            TextInputEvent::Submitted(raw) => {
                this.hamburger_open = false;
                this.sync_overlay_visibility();
                this.navigate_input_with_mode(raw, false, cx);
            }
            TextInputEvent::CtrlSubmit(raw) => {
                this.hamburger_open = false;
                this.sync_overlay_visibility();
                this.navigate_input_with_mode(raw, true, cx);
            }
            _ => {}
        })
        .detach();

        let own_hwnd = win32::hwnd_from_window(window).map(|hwnd| {
            win32::set_window_icon_from_resource(hwnd);
            if let Some(parent) = embed.parent_hwnd {
                win32::reparent_into_container(hwnd, parent);
            }
            hwnd.0 as isize
        });
        let ipc = embed.ipc_pipe.as_deref().and_then(IpcClient::connect);
        if let Some(ref client) = ipc {
            client.send(&IpcOutbound::Ready);
        }
        let title_icon = Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            TITLE_PNG.to_vec(),
        ));
        let mut bookmark_favicons = HashMap::new();
        for bm in &bookmarks {
            if let Some(ref b64) = bm.icon {
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
                    if let Some(img) = decode_image_from_bytes(bytes) {
                        bookmark_favicons.insert(bm.url.to_ascii_lowercase(), img);
                    }
                }
            }
        }

        let home = settings.home_page.clone();
        let proxy_draft_mode = settings.proxy.resolved_mode();
        let proxy_draft_type = IpProxyType::from_str_lossy(&settings.proxy.r#type);

        let mut view = Self {
            focus_handle: cx.focus_handle(),
            paths,
            settings_svc,
            bookmarks_svc,
            history_svc,
            downloads_svc,
            session_svc,
            zoom_svc,
            site_zooms,
            settings,
            palette,
            tabs: Vec::new(),
            active_tab_id: None,
            next_tab_id: 1,
            closed_tabs: Vec::new(),
            bookmarks,
            history,
            downloads,
            download_id_to_idx: HashMap::new(),
            download_speed: HashMap::new(),
            download_speed_now: HashMap::new(),
            backup_include_history: false,
            backup_status: String::new(),
            pending_import: None,
            settings_section: SettingsSection::General,
            last_browsed_host: String::new(),
            available_ui_fonts,
            ui_font_dropdown_open: false,
            ui_font_scroll_y: 0.0,
            pending_focus_address_bar: false,
            pending_focus_find_bar: false,
            pending_focus_window: false,
            find_bar_open: false,
            find_input,
            find_active_match: 0,
            find_match_count: 0,
            addr_suggestions: Vec::new(),
            addr_suggestions_open: false,
            addr_suggestion_idx: None,
            command_palette_open: false,
            palette_input,
            pending_focus_palette: false,
            palette_entries: Vec::new(),
            palette_results: Vec::new(),
            palette_selected: 0,
            palette_scroll: ScrollHandle::new(),
            action_notice: None,
            update_available: None,
            update_dismissed: false,
            update_checking: false,
            update_downloading: false,
            update_status: String::new(),
            update_tx,
            update_rx,
            tabs_menu_open: false,
            hamburger_open: false,
            addr_ctx_menu: None,
            tab_pan_offset: 0.0,
            dragging_splitter: false,
            loading_anim_start: Instant::now(),
            loading_anim_running: false,
            address_input,
            hamburger_address_input,
            accent_input,
            accent_error: None,
            proxy_draft_mode,
            proxy_draft_type,
            proxy_host_input,
            proxy_port_input,
            proxy_user_input,
            proxy_pass_input,
            proxy_url_input,
            proxy_url_header_input,
            proxy_no_redirect_header_input,
            proxy_status: String::new(),
            title_icon,
            bookmark_favicons,
            embed,
            ipc,
            own_hwnd,
            last_reported_title: String::new(),
            webview: None,
            wv_tx: Some(wv_tx),
            wv_rx,
        };

        let restored = if view.settings.startup_behavior == StartupBehavior::Restore {
            let saved = view.session_svc.load();
            let valid_tabs: Vec<SavedTab> = saved
                .tabs
                .into_iter()
                .filter(|t| !t.url.trim().is_empty() && !t.url.starts_with("about:settings"))
                .collect();
            if !valid_tabs.is_empty() {
                let active_idx = saved.active_index.min(valid_tabs.len() - 1);
                for (i, st) in valid_tabs.into_iter().enumerate() {
                    view.open_new_tab_with_meta(
                        Some(st.url),
                        if st.title.trim().is_empty() {
                            None
                        } else {
                            Some(st.title)
                        },
                        st.pinned,
                        i == active_idx,
                        cx,
                    );
                }
                true
            } else {
                false
            }
        } else {
            false
        };
        if !restored {
            view.open_new_tab(Some(home), true, cx);
        }

        // Automatic daily update check (standalone only)
        if !view.is_embedded()
            && view.settings.auto_check_updates
            && updater::should_auto_check(view.settings.last_update_check_utc, Utc::now())
        {
            view.settings.last_update_check_utc = Some(Utc::now());
            view.settings_svc.save(&view.settings);
            view.trigger_update_check(false, cx);
        }

        let weak = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.init_webview_for_hwnd(window, cx);
            });
        });

        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            let ok = this.update(cx, |view, cx| {
                view.drain_webview_events(cx);
                view.drain_ipc_commands(cx);
                view.drain_update_events(cx);
            });
            if ok.is_err() {
                break;
            }
        })
        .detach();

        view
    }

    fn init_webview_for_hwnd(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.webview.is_some() {
            return;
        }
        let Some(tx) = self.wv_tx.take() else {
            return;
        };
        if let Some(hwnd) = win32::hwnd_from_window(window) {
            self.own_hwnd = Some(hwnd.0 as isize);
            win32::set_window_icon_from_resource(hwnd);
            if let Some(parent) = self.embed.parent_hwnd {
                win32::reparent_into_container(hwnd, parent);
            }
            let mgr = WebViewManager::new(hwnd, self.paths.clone(), self.settings.clone(), tx);
            let active = self.active_tab_id;
            for tab in &self.tabs {
                if !tab.is_settings {
                    mgr.create_tab(tab.id, tab.url.clone(), active == Some(tab.id));
                }
            }
            if let Some(aid) = active {
                if !self.is_settings_active() {
                    mgr.set_active_tab(Some(aid));
                }
            }
            let max_dl = self.downloads.iter().map(|d| d.id).max().unwrap_or(0);
            mgr.ensure_download_ids_above(max_dl);
            self.webview = Some(mgr);
            self.sync_webview_bounds(window);
            self.sync_overlay_visibility();
            cx.notify();
        }
    }

    fn ensure_loading_anim(&mut self, cx: &mut Context<Self>) {
        if self.loading_anim_running || !self.tabs.iter().any(|t| t.is_loading) {
            return;
        }
        self.loading_anim_running = true;
        self.loading_anim_start = Instant::now();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;
            let keep_going = this
                .update(cx, |view, cx| {
                    if view.tabs.iter().any(|t| t.is_loading) {
                        cx.notify();
                        true
                    } else {
                        view.loading_anim_running = false;
                        false
                    }
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        })
        .detach();
    }

    fn loading_ping_pong_pos(&self) -> f32 {
        let elapsed = self.loading_anim_start.elapsed().as_secs_f32();
        0.5 - 0.5 * (elapsed * std::f32::consts::PI / 0.6).cos()
    }

    fn render_tab_progress_bar(&self, is_loading: bool, pos: f32) -> impl IntoElement {
        let p = self.palette;
        let seg_w: f32 = 0.32;
        let left_frac = (pos * (1.0 - seg_w)).clamp(0.0, 1.0 - seg_w);
        div()
            .absolute()
            .left(px(8.0))
            .right(px(8.0))
            .bottom(px(1.5))
            .h(px(2.0))
            .rounded(px(1.0))
            .overflow_hidden()
            .bg(if is_loading {
                p.accent
            } else {
                rgba(0x00000000)
            })
            .when(is_loading, |this| {
                this.child(
                    div()
                        .flex()
                        .w_full()
                        .h_full()
                        .child(div().h_full().w(gpui::relative(left_frac)))
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(seg_w))
                                .rounded(px(1.0))
                                .bg(p.accent_light),
                        ),
                )
            })
    }

    fn is_settings_active(&self) -> bool {
        self.active_tab().map(|t| t.is_settings).unwrap_or(false)
    }

    fn drain_webview_events(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        while let Ok(ev) = self.wv_rx.try_recv() {
            changed = true;
            match ev {
                WebViewEvent::EnvironmentReady => {}
                WebViewEvent::TabReady { tab_id } => {
                    if let Some(url) = self.tabs.iter().find(|t| t.id == tab_id).map(|t| t.url.clone()) {
                        self.apply_host_zoom_for_tab(tab_id, &url);
                    }
                }
                WebViewEvent::TitleChanged { tab_id, title } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                        tab.title = if title.trim().is_empty() {
                            "New Tab".to_string()
                        } else {
                            title
                        };
                    }
                    if self.active_tab_id == Some(tab_id) {
                        self.notify_ipc_title();
                    }
                    self.save_session();
                }
                WebViewEvent::UrlChanged {
                    tab_id,
                    url,
                    can_go_back,
                    can_go_forward,
                } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                        tab.url = url.clone();
                        tab.can_go_back = can_go_back;
                        tab.can_go_forward = can_go_forward;
                    }
                    self.apply_host_zoom_for_tab(tab_id, &url);
                    if self.active_tab_id == Some(tab_id) && !self.is_settings_active() {
                        self.last_browsed_host = extract_host(&url);
                        self.address_input
                            .update(cx, |ti, cx| ti.set_value(url.clone(), cx));
                        self.hamburger_address_input
                            .update(cx, |ti, cx| ti.set_value(url.clone(), cx));
                        if let Some(ref ipc) = self.ipc {
                            ipc.send(&IpcOutbound::UrlChanged { url });
                        }
                    }
                    self.save_session();
                }
                WebViewEvent::NavigationStarting { tab_id, url } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                        let old_host = extract_host(&tab.url);
                        let new_host = extract_host(&url);
                        if !new_host.is_empty() && !old_host.eq_ignore_ascii_case(&new_host) {
                            tab.favicon_png = None;
                            tab.favicon_img = None;
                        }
                        tab.is_loading = true;
                        if !url.is_empty() {
                            tab.url = url;
                        }
                    }
                    self.ensure_loading_anim(cx);
                }
                WebViewEvent::NavigationCompleted {
                    tab_id,
                    url,
                    can_go_back,
                    can_go_forward,
                    is_success,
                    was_canceled,
                } => {
                    // One-shot https:// -> http:// fallback when a default-HTTPS navigation fails
                    if !is_success && !was_canceled {
                        let fallback = self
                            .tabs
                            .iter_mut()
                            .find(|t| t.id == tab_id)
                            .and_then(|t| t.pending_http_fallback.take());
                        if let Some(http_url) = fallback {
                            if let Some(ref wv) = self.webview {
                                wv.navigate(tab_id, &http_url);
                            }
                            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                                tab.url = http_url.clone();
                                tab.is_loading = true;
                            }
                            if self.active_tab_id == Some(tab_id) && !self.is_settings_active() {
                                self.last_browsed_host = extract_host(&http_url);
                                self.address_input
                                    .update(cx, |ti, cx| ti.set_value(http_url.clone(), cx));
                                self.hamburger_address_input
                                    .update(cx, |ti, cx| ti.set_value(http_url, cx));
                            }
                            continue;
                        }
                    }

                    let mut title_for_hist = String::new();
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                        tab.is_loading = false;
                        if is_success {
                            tab.pending_http_fallback = None;
                        }
                        tab.url = url.clone();
                        tab.can_go_back = can_go_back;
                        tab.can_go_forward = can_go_forward;
                        title_for_hist = tab.title.clone();
                    }
                    if self.active_tab_id == Some(tab_id) && !self.is_settings_active() {
                        self.last_browsed_host = extract_host(&url);
                        self.address_input
                            .update(cx, |ti, cx| ti.set_value(url.clone(), cx));
                        self.hamburger_address_input
                            .update(cx, |ti, cx| ti.set_value(url.clone(), cx));
                    }
                    if is_success {
                        self.history_svc
                            .record(&mut self.history, &title_for_hist, &url);
                    }
                }
                WebViewEvent::ProxyDocFailed { tab_id, url } => {
                    if url.starts_with("https://") {
                        let fallback = self
                            .tabs
                            .iter_mut()
                            .find(|t| t.id == tab_id)
                            .and_then(|t| t.pending_http_fallback.take());
                        if let Some(http_url) = fallback {
                            if let Some(ref wv) = self.webview {
                                wv.navigate(tab_id, &http_url);
                            }
                            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                                tab.url = http_url.clone();
                                tab.is_loading = true;
                            }
                            if self.active_tab_id == Some(tab_id) && !self.is_settings_active() {
                                self.last_browsed_host = extract_host(&http_url);
                                self.address_input
                                    .update(cx, |ti, cx| ti.set_value(http_url.clone(), cx));
                                self.hamburger_address_input
                                    .update(cx, |ti, cx| ti.set_value(http_url, cx));
                            }
                        }
                    }
                }
                WebViewEvent::FaviconChanged {
                    tab_id,
                    favicon_uri,
                } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                        tab.favicon_uri = Some(favicon_uri);
                    }
                }
                WebViewEvent::FaviconBytes { tab_id, png_bytes } => {
                    if let Some(img) = decode_image_from_bytes(png_bytes.clone()) {
                        let mut tab_url = String::new();
                        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                            tab.favicon_png = Some(png_bytes.clone());
                            tab.favicon_img = Some(img.clone());
                            tab_url = tab.url.clone();
                        }
                        if !tab_url.is_empty() {
                            let key = tab_url.to_ascii_lowercase();
                            if let Some(bm) = self
                                .bookmarks
                                .iter_mut()
                                .find(|b| b.url.eq_ignore_ascii_case(&tab_url))
                            {
                                if bm.icon.is_none() {
                                    bm.icon = Some(
                                        base64::engine::general_purpose::STANDARD
                                            .encode(&png_bytes),
                                    );
                                    self.bookmarks_svc.save(&self.bookmarks);
                                }
                                self.bookmark_favicons.insert(key, img);
                            }
                        }
                    }
                }
                WebViewEvent::NewTabRequested { url, background } => {
                    if !self.settings.tabs_enabled {
                        if let Some(tab) = self.tabs.iter().find(|t| !t.is_settings) {
                            let tid = tab.id;
                            self.activate_tab(tid, cx);
                            if let Some(ref wv) = self.webview {
                                wv.navigate(tid, &url);
                            }
                        }
                    } else {
                        self.open_new_tab(Some(url), !background, cx);
                    }
                }
                WebViewEvent::DownloadStarted {
                    id,
                    uri,
                    result_path,
                    total_bytes,
                } => {
                    let rec = DownloadRecord {
                        id,
                        uri,
                        result_file_path: result_path,
                        state: DownloadState::InProgress,
                        bytes_received: 0,
                        total_bytes,
                        started_utc: Utc::now(),
                        can_resume: false,
                    };
                    self.downloads.insert(0, rec);
                    self.rebuild_download_index();
                    self.download_speed.remove(&id);
                    self.downloads_svc.save(&self.downloads);
                }
                WebViewEvent::DownloadUpdated {
                    id,
                    bytes_received,
                    total_bytes,
                    state,
                    can_resume,
                    result_path,
                } => {
                    if let Some(&idx) = self.download_id_to_idx.get(&id) {
                        let now = Instant::now();
                        let speed = {
                            let entry = self
                                .download_speed
                                .entry(id)
                                .or_insert((now, bytes_received, 0.0));
                            let dt = now.duration_since(entry.0).as_secs_f64();
                            if dt >= 0.4 {
                                let inst = (bytes_received - entry.1).max(0) as f64 / dt;
                                entry.2 = if entry.2 <= 0.0 {
                                    inst
                                } else {
                                    entry.2 * 0.6 + inst * 0.4
                                };
                                entry.0 = now;
                                entry.1 = bytes_received;
                            }
                            entry.2
                        };
                        if let Some(dl) = self.downloads.get_mut(idx) {
                            dl.bytes_received = bytes_received;
                            if total_bytes > 0 {
                                dl.total_bytes = total_bytes;
                            }
                            dl.state = state;
                            dl.can_resume = can_resume;
                            if !result_path.is_empty() {
                                dl.result_file_path = result_path;
                            }
                        }
                        if state == DownloadState::InProgress {
                            self.download_speed_now.insert(id, speed);
                        } else {
                            self.download_speed_now.remove(&id);
                            self.downloads_svc.save(&self.downloads);
                        }
                    }
                }
                WebViewEvent::ProxyStatus(msg) => {
                    self.proxy_status = msg;
                }
                WebViewEvent::ProxyResponseReady { req_id, result } => {
                    if let Some(ref wv) = self.webview {
                        wv.complete_proxy_response(req_id, result);
                    }
                    changed = false; // no UI re-render needed for each network sub-resource
                }
                WebViewEvent::Shortcut(sc) => match sc {
                    WebViewShortcut::FocusAddressBar => {
                        if !self.settings.show_toolbar {
                            self.hamburger_open = true;
                            self.sync_overlay_visibility();
                        }
                        self.pending_focus_address_bar = true;
                    }
                    WebViewShortcut::Reload => {
                        if !self.is_settings_active() {
                            if let (Some(id), Some(wv)) = (self.active_tab_id, &self.webview) {
                                wv.reload(id);
                            }
                        }
                    }
                    WebViewShortcut::NewTab => {
                        if self.settings.tabs_enabled {
                            self.open_new_tab(None, true, cx);
                            self.pending_focus_address_bar = true;
                        }
                    }
                    WebViewShortcut::CloseTab => {
                        if let Some(id) = self.active_tab_id {
                            self.close_tab(id, cx);
                        }
                    }
                    WebViewShortcut::ReopenClosedTab => {
                        self.reopen_closed_tab(0, cx);
                    }
                    WebViewShortcut::FindInPage => {
                        self.open_find_bar(cx);
                    }
                    WebViewShortcut::ZoomIn => {
                        self.step_zoom_in(cx);
                    }
                    WebViewShortcut::ZoomOut => {
                        self.step_zoom_out(cx);
                    }
                    WebViewShortcut::ZoomReset => {
                        self.reset_zoom(cx);
                    }
                    WebViewShortcut::DevTools => {
                        self.open_devtools_current();
                    }
                    WebViewShortcut::CommandPalette => {
                        self.toggle_command_palette(cx);
                    }
                    WebViewShortcut::Downloads => {
                        self.open_downloads_page(cx);
                    }
                },
                WebViewEvent::FindResult {
                    tab_id,
                    active_match,
                    match_count,
                } => {
                    if self.active_tab_id == Some(tab_id) {
                        self.find_active_match = active_match;
                        self.find_match_count = match_count;
                    }
                }
                WebViewEvent::ZoomFactorChanged { tab_id, zoom } => {
                    let host = if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                        tab.zoom = zoom;
                        extract_host(&tab.url)
                    } else {
                        String::new()
                    };
                    if !host.is_empty() {
                        self.zoom_svc.set_host_zoom(
                            &mut self.site_zooms,
                            &host,
                            zoom,
                            self.settings.default_zoom,
                        );
                    }
                }
                WebViewEvent::ActionNotice(msg) => {
                    self.action_notice = Some((msg, Instant::now()));
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn active_tab(&self) -> Option<&BrowserTab> {
        let id = self.active_tab_id?;
        self.tabs.iter().find(|t| t.id == id)
    }

    pub(crate) fn open_new_tab(
        &mut self,
        url: Option<String>,
        activate: bool,
        cx: &mut Context<Self>,
    ) {
        self.open_new_tab_with_meta(url, None, false, activate, cx);
    }

    fn open_new_tab_with_meta(
        &mut self,
        url: Option<String>,
        title: Option<String>,
        pinned: bool,
        activate: bool,
        cx: &mut Context<Self>,
    ) {
        let target_url = url.unwrap_or_else(|| self.settings.home_page.clone());
        let host = extract_host(&target_url);
        let init_zoom =
            ZoomService::zoom_for_host(&self.site_zooms, &host, self.settings.default_zoom);
        let id = self.next_tab_id;
        self.next_tab_id += 1;

        self.tabs.push(BrowserTab {
            id,
            title: title.unwrap_or_else(|| "New Tab".to_string()),
            url: target_url.clone(),
            is_settings: false,
            is_loading: true,
            can_go_back: false,
            can_go_forward: false,
            favicon_uri: None,
            favicon_png: None,
            favicon_img: None,
            pending_http_fallback: None,
            pinned,
            zoom: init_zoom,
        });

        if activate {
            self.active_tab_id = Some(id);
            self.tabs_menu_open = false;
            self.hamburger_open = false;
            self.addr_ctx_menu = None;
            self.ui_font_dropdown_open = false;
            self.last_browsed_host = extract_host(&target_url);
            self.address_input
                .update(cx, |ti, cx| ti.set_value(target_url.clone(), cx));
            self.hamburger_address_input
                .update(cx, |ti, cx| ti.set_value(target_url.clone(), cx));
        }

        if let Some(ref wv) = self.webview {
            wv.create_tab(id, target_url, activate);
            if activate {
                wv.set_active_tab(Some(id));
            }
        }
        self.ensure_loading_anim(cx);
        self.sync_overlay_visibility();
        cx.notify();
    }

    /// Opens Settings as a real tab in the tab strip, or focuses it if already open.
    fn open_settings_tab(&mut self, cx: &mut Context<Self>) {
        self.pending_focus_window = true;
        if let Some(existing) = self.tabs.iter().find(|t| t.is_settings) {
            let id = existing.id;
            self.activate_tab(id, cx);
            return;
        }
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(BrowserTab {
            id,
            title: "Settings".to_string(),
            url: String::new(),
            is_settings: true,
            is_loading: false,
            can_go_back: false,
            can_go_forward: false,
            favicon_uri: None,
            favicon_png: None,
            favicon_img: None,
            pending_http_fallback: None,
            pinned: false,
            zoom: 1.0,
        });
        self.activate_tab(id, cx);
    }

    pub(crate) fn close_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter().find(|t| t.is_settings) {
            let id = tab.id;
            self.close_tab(id, cx);
        }
    }

    fn activate_tab(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        self.active_tab_id = Some(tab_id);
        self.tabs_menu_open = false;
        self.hamburger_open = false;
        self.addr_ctx_menu = None;
        self.ui_font_dropdown_open = false;

        let is_settings = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| t.is_settings)
            .unwrap_or(false);

        if is_settings {
            self.address_input.update(cx, |ti, cx| ti.set_value("", cx));
            if let Some(ref wv) = self.webview {
                wv.set_active_tab(None);
            }
        } else {
            if let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) {
                let url = tab.url.clone();
                self.last_browsed_host = extract_host(&url);
                self.address_input
                    .update(cx, |ti, cx| ti.set_value(url.clone(), cx));
                self.hamburger_address_input
                    .update(cx, |ti, cx| ti.set_value(url, cx));
            }
            if let Some(ref wv) = self.webview {
                wv.set_active_tab(Some(tab_id));
            }
        }
        self.sync_overlay_visibility();
        self.save_session();
        cx.notify();
    }

    fn close_tab(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        if let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id) {
            let removed = self.tabs.remove(pos);
            if !removed.is_settings && !removed.url.is_empty() && !removed.url.starts_with("about:")
            {
                self.closed_tabs.insert(
                    0,
                    ClosedTabEntry {
                        title: removed.title,
                        url: removed.url,
                    },
                );
                if self.closed_tabs.len() > MAX_CLOSED_TABS {
                    self.closed_tabs.truncate(MAX_CLOSED_TABS);
                }
            }
            if !removed.is_settings {
                if let Some(ref wv) = self.webview {
                    wv.close_tab(tab_id);
                }
            }

            if self.tabs.is_empty() {
                let home = self.settings.home_page.clone();
                self.open_new_tab(Some(home), true, cx);
                return;
            }

            if self.active_tab_id == Some(tab_id) {
                let next_idx = pos.min(self.tabs.len() - 1);
                let next_id = self.tabs[next_idx].id;
                self.activate_tab(next_id, cx);
                return;
            }
            self.save_session();
            cx.notify();
        }
    }

    fn reopen_closed_tab(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.closed_tabs.len() {
            let entry = self.closed_tabs.remove(idx);
            self.open_new_tab(Some(entry.url), true, cx);
        }
    }

    fn navigate_from_bar(&mut self, raw: &str, cx: &mut Context<Self>) {
        self.navigate_input_with_mode(raw, false, cx);
    }

    fn navigate_input_with_mode(&mut self, raw: &str, ctrl_enter: bool, cx: &mut Context<Self>) {
        let resolved = resolve_input(raw, &self.settings.search_template, ctrl_enter);
        let uri = resolved.url;
        self.addr_ctx_menu = None;

        // If currently on Settings tab, open/navigate a web tab and attach any http fallback
        if self.is_settings_active() {
            self.open_new_tab(Some(uri), true, cx);
            if let Some(aid) = self.active_tab_id {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == aid) {
                    tab.pending_http_fallback = resolved.http_fallback;
                }
            }
            return;
        }

        if let Some(aid) = self.active_tab_id {
            if let Some(ref wv) = self.webview {
                wv.navigate(aid, &uri);
            }
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == aid) {
                tab.url = uri.clone();
                tab.is_loading = true;
                tab.pending_http_fallback = resolved.http_fallback;
            }
            self.ensure_loading_anim(cx);
            self.last_browsed_host = extract_host(&uri);
            self.address_input
                .update(cx, |ti, cx| ti.set_value(uri.clone(), cx));
            self.hamburger_address_input
                .update(cx, |ti, cx| ti.set_value(uri, cx));
        }
        self.sync_overlay_visibility();
        cx.notify();
    }

    fn toggle_bookmark_current(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab().cloned() else {
            return;
        };
        if tab.is_settings || tab.url.is_empty() || tab.url.starts_with("about:") {
            return;
        }
        let icon_b64 = tab
            .favicon_png
            .as_deref()
            .map(|b| base64::engine::general_purpose::STANDARD.encode(b));
        let has_inline_icon = icon_b64.is_some();
        let added = self
            .bookmarks_svc
            .toggle(&mut self.bookmarks, &tab.title, &tab.url, icon_b64);
        if added {
            if let Some(img) = tab.favicon_img.clone() {
                self.bookmark_favicons
                    .insert(tab.url.to_ascii_lowercase(), img);
            } else if !has_inline_icon {
                let url_clone = tab.url.clone();
                let bookmarks_path = self.paths.bookmarks_file.clone();
                std::thread::spawn(move || {
                    if let Some(icon_b64) = fetch_favicon_base64(&url_clone) {
                        let mut list: Vec<BookmarkEntry> =
                            crate::core::storage::JsonFile::read(&bookmarks_path, Vec::new);
                        if let Some(b) = list
                            .iter_mut()
                            .find(|b| b.url.eq_ignore_ascii_case(&url_clone))
                        {
                            b.icon = Some(icon_b64);
                            let _ = crate::core::storage::JsonFile::write(&bookmarks_path, &list);
                        }
                    }
                });
            }
        } else {
            self.bookmark_favicons
                .remove(&tab.url.to_ascii_lowercase());
        }
        cx.notify();
    }

    pub(crate) fn save_and_apply_settings(&mut self, cx: &mut Context<Self>) {
        self.palette =
            ThemePalette::resolve(self.settings.theme_mode(), &self.settings.accent_color);
        self.sync_input_palettes(cx);
        self.settings_svc.save(&self.settings);
        if let Some(ref wv) = self.webview {
            wv.apply_settings(self.settings.clone());
        }
        cx.notify();
    }

    fn sync_input_palettes(&mut self, cx: &mut Context<Self>) {
        let p = self.palette;
        for input in [
            &self.address_input,
            &self.hamburger_address_input,
            &self.find_input,
            &self.palette_input,
            &self.accent_input,
            &self.proxy_host_input,
            &self.proxy_port_input,
            &self.proxy_user_input,
            &self.proxy_pass_input,
            &self.proxy_url_input,
            &self.proxy_url_header_input,
            &self.proxy_no_redirect_header_input,
        ] {
            input.update(cx, |ti, cx| ti.set_palette(p, cx));
        }
    }

    pub(crate) fn set_theme_mode(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        self.settings.theme_override = mode.as_str().to_string();
        self.save_and_apply_settings(cx);
    }

    pub(crate) fn density(&self) -> DensityMetrics {
        DensityMetrics::for_density(self.settings.ui_density)
    }

    pub(crate) fn set_ui_density(&mut self, density: UiDensity, cx: &mut Context<Self>) {
        self.settings.ui_density = density;
        let addr_h = self.density().addr_h;
        self.address_input
            .update(cx, |ti, cx| ti.set_height(addr_h, cx));
        self.save_and_apply_settings(cx);
    }

    pub(crate) fn set_tab_layout(&mut self, layout: TabLayout, cx: &mut Context<Self>) {
        self.settings.tab_layout = layout.as_str().to_string();
        self.tab_pan_offset = 0.0;
        self.save_and_apply_settings(cx);
    }

    pub(crate) fn adjust_zoom(&mut self, delta: f64, cx: &mut Context<Self>) {
        let next = ((self.settings.default_zoom + delta) * 10.0).round() / 10.0;
        self.set_zoom(next, cx);
    }

    pub(crate) fn set_zoom(&mut self, z: f64, cx: &mut Context<Self>) {
        self.settings.default_zoom = z.clamp(0.5, 2.0);
        self.save_and_apply_settings(cx);
    }

    pub(crate) fn apply_accent_hex(&mut self, hex: &str, cx: &mut Context<Self>) {
        self.accent_error = None;
        self.settings.accent_color = hex.to_string();
        self.accent_input
            .update(cx, |ti, cx| ti.set_value(hex.to_string(), cx));
        self.save_and_apply_settings(cx);
    }

    pub(crate) fn apply_custom_accent(&mut self, raw: &str, cx: &mut Context<Self>) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.apply_accent_hex("", cx);
            return;
        }
        if !is_valid_hex_color(trimmed) {
            self.accent_error = Some("Invalid color — use #RRGGBB.".to_string());
            cx.notify();
            return;
        }
        self.apply_accent_hex(trimmed, cx);
    }

    pub(crate) fn set_site_font_rule(
        &mut self,
        host: &str,
        font: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let norm = normalize_host(host);
        if norm.is_empty() {
            return;
        }
        self.settings
            .web_font
            .per_site
            .retain(|r| normalize_host(&r.host) != norm);
        if let Some(f) = font {
            self.settings.web_font.per_site.push(WebFontRule {
                host: norm,
                font: f.to_string(),
            });
        }
        self.save_and_apply_settings(cx);
    }

    pub(crate) fn apply_proxy_from_inputs(&mut self, cx: &mut Context<Self>) {
        let host = self.proxy_host_input.read(cx).value().trim().to_string();
        let port = self
            .proxy_port_input
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .unwrap_or(0);
        let user = self.proxy_user_input.read(cx).value().trim().to_string();
        let pass = self.proxy_pass_input.read(cx).value().to_string();
        let url = self.proxy_url_input.read(cx).value().trim().to_string();
        let url_hdr = self
            .proxy_url_header_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let no_redir_hdr = self
            .proxy_no_redirect_header_input
            .read(cx)
            .value()
            .trim()
            .to_string();

        self.settings.proxy.set_mode(self.proxy_draft_mode);
        self.settings.proxy.r#type = self.proxy_draft_type.as_str().to_string();
        self.settings.proxy.host = host;
        self.settings.proxy.port = port;
        self.settings.proxy.username = user;
        self.settings.proxy.password_protected = dpapi::protect(&pass);
        self.settings.proxy.url = url;
        self.settings.proxy.url_header_name = if url_hdr.is_empty() {
            crate::core::models::DEFAULT_HTTP_FLOW_URL_HEADER.to_string()
        } else {
            url_hdr
        };
        self.settings.proxy.no_redirect_header_name = if no_redir_hdr.is_empty() {
            crate::core::models::DEFAULT_HTTP_FLOW_NO_REDIRECT_HEADER.to_string()
        } else {
            no_redir_hdr
        };

        self.settings_svc.save(&self.settings);

        let tab_urls: Vec<(u64, String)> = self
            .tabs
            .iter()
            .filter(|t| !t.is_settings)
            .map(|t| (t.id, t.url.clone()))
            .collect();
        if let Some(ref wv) = self.webview {
            wv.apply_proxy(self.settings.clone(), tab_urls);
        }
        cx.notify();
    }


    fn save_session(&self) {
        let mut saved_tabs = Vec::new();
        let mut active_index = 0usize;
        for tab in &self.tabs {
            if tab.is_settings || tab.url.trim().is_empty() {
                continue;
            }
            if self.active_tab_id == Some(tab.id) {
                active_index = saved_tabs.len();
            }
            saved_tabs.push(SavedTab {
                url: tab.url.clone(),
                title: tab.title.clone(),
                pinned: tab.pinned,
            });
        }
        if !saved_tabs.is_empty() {
            self.session_svc.save(&SessionData {
                tabs: saved_tabs,
                active_index,
            });
        }
    }

    fn apply_host_zoom_for_tab(&mut self, tab_id: u64, url: &str) {
        let host = extract_host(url);
        let desired =
            ZoomService::zoom_for_host(&self.site_zooms, &host, self.settings.default_zoom);
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            if (tab.zoom - desired).abs() > 0.005 {
                tab.zoom = desired;
                if let Some(ref wv) = self.webview {
                    wv.set_tab_zoom(tab_id, desired);
                }
            }
        }
    }

    fn set_active_tab_zoom(&mut self, new_zoom: f64, cx: &mut Context<Self>) {
        if self.is_settings_active() {
            return;
        }
        let Some(tab_id) = self.active_tab_id else {
            return;
        };
        let host = if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.zoom = new_zoom;
            extract_host(&tab.url)
        } else {
            return;
        };
        if let Some(ref wv) = self.webview {
            wv.set_tab_zoom(tab_id, new_zoom);
        }
        if !host.is_empty() {
            self.zoom_svc.set_host_zoom(
                &mut self.site_zooms,
                &host,
                new_zoom,
                self.settings.default_zoom,
            );
        }
        cx.notify();
    }

    fn step_zoom_in(&mut self, cx: &mut Context<Self>) {
        let cur = self.active_tab().map(|t| t.zoom).unwrap_or(1.0);
        self.set_active_tab_zoom(zoom_in(cur), cx);
    }

    fn step_zoom_out(&mut self, cx: &mut Context<Self>) {
        let cur = self.active_tab().map(|t| t.zoom).unwrap_or(1.0);
        self.set_active_tab_zoom(zoom_out(cur), cx);
    }

    fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        self.set_active_tab_zoom(1.0, cx);
    }

    fn open_find_bar(&mut self, cx: &mut Context<Self>) {
        if self.is_settings_active() {
            return;
        }
        self.find_bar_open = true;
        self.pending_focus_find_bar = true;
        let current = self.find_input.read(cx).value().to_string();
        if !current.is_empty() {
            if let (Some(id), Some(wv)) = (self.active_tab_id, &self.webview) {
                wv.find_start(id, &current);
            }
        }
        cx.notify();
    }

    fn close_find_bar(&mut self, cx: &mut Context<Self>) {
        self.find_bar_open = false;
        self.find_active_match = 0;
        self.find_match_count = 0;
        if let (Some(id), Some(wv)) = (self.active_tab_id, &self.webview) {
            wv.find_stop(id);
        }
        cx.notify();
    }

    fn update_addr_suggestions(&mut self, query: &str, cx: &mut Context<Self>) {
        let list = compute_suggestions(query, &self.bookmarks, &self.history, 8);
        self.addr_suggestions_open = !list.is_empty();
        self.addr_suggestions = list;
        self.addr_suggestion_idx = None;
        self.sync_overlay_visibility();
        cx.notify();
    }

    fn close_addr_suggestions(&mut self) {
        if self.addr_suggestions_open || !self.addr_suggestions.is_empty() {
            self.addr_suggestions_open = false;
            self.addr_suggestions.clear();
            self.addr_suggestion_idx = None;
            self.sync_overlay_visibility();
        }
    }

    fn open_devtools_current(&mut self) {
        if !self.is_settings_active() {
            if let (Some(id), Some(wv)) = (self.active_tab_id, &self.webview) {
                wv.open_devtools(id);
            }
        }
    }

    fn save_screenshot_current(&mut self, cx: &mut Context<Self>) {
        self.hamburger_open = false;
        self.sync_overlay_visibility();
        if self.is_settings_active() {
            return;
        }
        let Some(id) = self.active_tab_id else {
            return;
        };
        let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let default_name = format!("screenshot-{ts}.png");
        let owner = self
            .own_hwnd
            .map(|h| windows::Win32::Foundation::HWND(h as *mut _));
        if let Some(path) = win32::save_file_dialog(
            owner,
            "Save screenshot",
            &default_name,
            "PNG Image (*.png)",
            "png",
        ) {
            if let Some(ref wv) = self.webview {
                wv.capture_screenshot(id, path);
            }
        }
        cx.notify();
    }

    fn save_pdf_current(&mut self, cx: &mut Context<Self>) {
        self.hamburger_open = false;
        self.sync_overlay_visibility();
        if self.is_settings_active() {
            return;
        }
        let Some(id) = self.active_tab_id else {
            return;
        };
        let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let default_name = format!("page-{ts}.pdf");
        let owner = self
            .own_hwnd
            .map(|h| windows::Win32::Foundation::HWND(h as *mut _));
        if let Some(path) = win32::save_file_dialog(
            owner,
            "Save page as PDF",
            &default_name,
            "PDF Document (*.pdf)",
            "pdf",
        ) {
            if let Some(ref wv) = self.webview {
                wv.print_to_pdf(id, path);
            }
        }
        cx.notify();
    }

    fn should_show_update_banner(&self) -> bool {
        !self.is_embedded()
            && !self.update_dismissed
            && (self.update_available.is_some() || self.update_downloading)
    }

    pub(crate) fn trigger_update_check(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.is_embedded() || self.update_checking || self.update_downloading {
            return;
        }
        self.update_checking = true;
        if manual {
            self.update_status = "Checking for updates...".to_string();
        }
        let tx = self.update_tx.clone();
        std::thread::spawn(move || {
            let result = updater::check_for_update();
            let _ = tx.send(UpdateMsg::Checked { manual, result });
        });
        cx.notify();
    }

    fn start_update_install(&mut self, cx: &mut Context<Self>) {
        let Some(info) = self.update_available.clone() else {
            return;
        };
        if self.update_downloading {
            return;
        }
        self.update_downloading = true;
        self.update_status = format!("Downloading v{}...", info.version);
        let tx = self.update_tx.clone();
        let url = info.download_url.clone();
        std::thread::spawn(move || match updater::download_and_install_update(&url) {
            Ok(_) => {
                std::process::exit(0);
            }
            Err(err) => {
                let _ = tx.send(UpdateMsg::InstallFailed(err));
            }
        });
        cx.notify();
    }

    fn drain_update_events(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        while let Ok(msg) = self.update_rx.try_recv() {
            changed = true;
            match msg {
                UpdateMsg::Checked { manual, result } => {
                    self.update_checking = false;
                    match result {
                        Ok(Some(info)) => {
                            self.update_status = format!("v{} available", info.version);
                            self.update_available = Some(info);
                            self.update_dismissed = false;
                        }
                        Ok(None) => {
                            if manual {
                                self.update_status =
                                    format!("Up to date (v{})", updater::CURRENT_VERSION);
                            }
                        }
                        Err(e) => {
                            if manual {
                                self.update_status = e;
                            }
                        }
                    }
                }
                UpdateMsg::InstallFailed(err) => {
                    self.update_downloading = false;
                    self.update_status = err.clone();
                    self.action_notice = Some((err, Instant::now()));
                }
            }
        }
        if let Some((_, at)) = &self.action_notice {
            if at.elapsed() >= Duration::from_secs(4) {
                self.action_notice = None;
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn render_find_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let query = self.find_input.read(cx).value().to_string();
        let count_text = if query.is_empty() {
            String::new()
        } else if self.find_match_count > 0 {
            format!("{}/{}", self.find_active_match, self.find_match_count)
        } else {
            "0/0".to_string()
        };

        div()
            .h(px(FIND_BAR_H))
            .w_full()
            .bg(p.toolbar_bg)
            .border_b_1()
            .border_color(p.border)
            .px(px(10.0))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(6.0))
            .child(svg_icon(ICON_SEARCH, 13.0, p.muted_fg))
            .child(div().w(px(210.0)).child(self.find_input.clone()))
            .when(!count_text.is_empty(), |this| {
                this.child(
                    div()
                        .min_w(px(36.0))
                        .text_size(px(11.5))
                        .text_color(p.muted_fg)
                        .child(count_text),
                )
            })
            .child(self.nav_btn("find_prev", ICON_CHEVRON_UP, true, cx, |this, _cx| {
                if let (Some(id), Some(wv)) = (this.active_tab_id, &this.webview) {
                    wv.find_previous(id);
                }
            }))
            .child(self.nav_btn("find_next", ICON_CHEVRON_DOWN, true, cx, |this, _cx| {
                if let (Some(id), Some(wv)) = (this.active_tab_id, &this.webview) {
                    wv.find_next(id);
                }
            }))
            .child(self.nav_btn("find_close", ICON_X, true, cx, |this, cx| {
                this.close_find_bar(cx);
            }))
    }

    fn render_update_banner(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let downloading = self.update_downloading;
        let label = if downloading {
            self.update_status.clone()
        } else if let Some(ref info) = self.update_available {
            format!("RustNavigator v{} is available", info.version)
        } else {
            String::new()
        };

        div()
            .h(px(UPDATE_BANNER_H))
            .w_full()
            .bg(p.tab_active_bg)
            .border_b_1()
            .border_color(p.border)
            .px(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(p.chrome_fg)
                    .child(label),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .when(!downloading, |d| {
                        d.child(
                            div()
                                .id("btn_update_now")
                                .px(px(10.0))
                                .py(px(3.0))
                                .rounded(px(5.0))
                                .bg(p.accent)
                                .text_size(px(11.5))
                                .text_color(p.tab_selected_fg)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _w, cx| {
                                    this.start_update_install(cx);
                                }))
                                .child("Update"),
                        )
                        .child(
                            div()
                                .id("btn_update_later")
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(5.0))
                                .text_size(px(11.5))
                                .text_color(p.muted_fg)
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.title_hover))
                                .on_click(cx.listener(|this, _, _w, cx| {
                                    this.update_dismissed = true;
                                    cx.notify();
                                }))
                                .child("Later"),
                        )
                    }),
            )
    }

    fn render_action_notice(&self, msg: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        div()
            .h(px(NOTICE_BAR_H))
            .w_full()
            .bg(p.tab_active_bg)
            .border_b_1()
            .border_color(p.border)
            .px(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(p.chrome_fg)
                    .child(msg.to_string()),
            )
            .child(
                div()
                    .id("notice_dismiss")
                    .cursor_pointer()
                    .p(px(2.0))
                    .rounded(px(4.0))
                    .hover(move |s| s.bg(p.title_hover))
                    .on_click(cx.listener(|this, _, _w, cx| {
                        this.action_notice = None;
                        cx.notify();
                    }))
                    .child(svg_icon(ICON_X, 12.0, p.muted_fg)),
            )
    }

    fn render_addr_suggestions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let d = self.density();
        let show_horiz_tabs =
            self.settings.tabs_enabled && self.settings.tab_layout_enum() == TabLayout::Horizontal;
        let show_vert_tabs =
            self.settings.tabs_enabled && self.settings.tab_layout_enum() == TabLayout::Vertical;
        let mut top = if self.is_embedded() { 0.0 } else { d.titlebar_h };
        if show_horiz_tabs {
            top += d.tabstrip_h + TAB_ACCENT_LINE_H;
        }
        top += d.toolbar_h;
        let left = if show_vert_tabs {
            (self.settings.tab_rail_width as f32) + SPLITTER_W + 130.0
        } else {
            130.0
        };

        let mut list_div = div()
            .id("addr_suggestions_popup")
            .absolute()
            .top(px(top))
            .left(px(left))
            .right(px(80.0))
            .bg(p.panel_bg)
            .border_1()
            .border_color(p.border)
            .rounded(px(8.0))
            .py(px(4.0))
            .flex()
            .flex_col();

        for (idx, item) in self.addr_suggestions.iter().enumerate() {
            let selected = self.addr_suggestion_idx == Some(idx);
            let url = item.url.clone();
            let title = item.title.clone();
            let is_bm = item.is_bookmark;
            let fav_img = self
                .bookmark_favicons
                .get(&url.to_ascii_lowercase())
                .cloned()
                .or_else(|| {
                    item.icon.as_ref().and_then(|b64| {
                        base64::engine::general_purpose::STANDARD
                            .decode(b64.trim())
                            .ok()
                            .and_then(decode_image_from_bytes)
                    })
                });

            list_div = list_div.child(
                div()
                    .id(("addr_sugg", idx))
                    .px(px(10.0))
                    .py(px(6.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .when(selected, |s| s.bg(p.title_hover))
                    .hover(move |s| s.bg(p.title_hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _w, cx| {
                            this.close_addr_suggestions();
                            this.navigate_input_with_mode(&url, false, cx);
                        }),
                    )
                    .child(if let Some(img) = fav_img {
                        gpui::img(img).size(px(14.0)).flex_shrink_0().into_any_element()
                    } else {
                        svg_icon(
                            if is_bm { ICON_STAR_FILLED } else { ICON_GLOBE },
                            13.0,
                            if is_bm { p.accent } else { p.muted_fg },
                        )
                        .into_any_element()
                    })
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(p.chrome_fg)
                            .truncate()
                            .max_w(px(260.0))
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(11.0))
                            .text_color(p.muted_fg)
                            .truncate()
                            .child(item.url.clone()),
                    ),
            );
        }
        list_div
    }

    // ---------------------------------------------------------------- command palette

    fn toggle_command_palette(&mut self, cx: &mut Context<Self>) {
        if self.command_palette_open {
            self.close_command_palette(cx);
        } else {
            self.open_command_palette(cx);
        }
    }

    fn open_command_palette(&mut self, cx: &mut Context<Self>) {
        self.tabs_menu_open = false;
        self.hamburger_open = false;
        self.addr_ctx_menu = None;
        self.close_addr_suggestions();
        self.ui_font_dropdown_open = false;
        self.command_palette_open = true;
        self.pending_focus_palette = true;
        self.palette_input.update(cx, |ti, cx| ti.set_value("", cx));
        self.palette_entries = self.build_palette_entries();
        self.refresh_palette_results(cx);
        self.sync_overlay_visibility();
        cx.notify();
    }

    fn close_command_palette(&mut self, cx: &mut Context<Self>) {
        if !self.command_palette_open {
            return;
        }
        self.command_palette_open = false;
        self.pending_focus_palette = false;
        self.palette_entries.clear();
        self.palette_results.clear();
        self.palette_selected = 0;
        self.sync_overlay_visibility();
        cx.notify();
    }

    fn build_palette_entries(&self) -> Vec<PaletteEntry> {
        use PaletteCommand as C;
        let mut out = Vec::new();
        let settings_active = self.is_settings_active();
        let page_active = !settings_active && self.active_tab_id.is_some();
        let active = self.active_tab();
        let can_back = page_active && active.map(|t| t.can_go_back).unwrap_or(false);
        let can_fwd = page_active && active.map(|t| t.can_go_forward).unwrap_or(false);
        let page_url = active
            .filter(|t| !t.is_settings && !t.url.is_empty() && !t.url.starts_with("about:"))
            .map(|t| t.url.clone());
        let is_bookmarked = page_url
            .as_ref()
            .map(|u| self.bookmarks.iter().any(|b| b.url.eq_ignore_ascii_case(u)))
            .unwrap_or(false);

        let mut add = |cmd: PaletteCommand,
                       title: String,
                       subtitle: &str,
                       keywords: &str,
                       shortcut: &'static str,
                       enabled: bool| {
            out.push(PaletteEntry::command(
                cmd, title, subtitle, keywords, shortcut, enabled,
            ));
        };

        add(C::NewTab, "New tab".into(), "", "open create", "Ctrl+T", self.settings.tabs_enabled);
        add(C::CloseTab, "Close tab".into(), "", "close current", "Ctrl+W", self.active_tab_id.is_some());
        add(
            C::ReopenClosedTab,
            "Reopen closed tab".into(),
            self.closed_tabs.first().map(|c| c.title.clone()).unwrap_or_default().as_str(),
            "restore recently closed",
            "Ctrl+Shift+T",
            !self.closed_tabs.is_empty(),
        );
        add(C::Reload, "Reload page".into(), "", "refresh", "F5", page_active);
        add(C::Back, "Go back".into(), "", "previous", "", can_back);
        add(C::Forward, "Go forward".into(), "", "next", "", can_fwd);
        add(C::GoHome, "Go to home page".into(), &self.settings.home_page, "start", "", true);
        add(C::FocusAddressBar, "Focus address bar".into(), "", "url location edit", "Ctrl+L", true);
        add(C::FindInPage, "Find in page".into(), "", "search text", "Ctrl+F", page_active);

        let zoom_pct = active.map(|t| (t.zoom * 100.0).round() as i32).unwrap_or(100);
        let zoom_sub = format!("Current zoom {zoom_pct}%");
        add(C::ZoomIn, "Zoom in".into(), &zoom_sub, "magnify larger", "Ctrl++", page_active);
        add(C::ZoomOut, "Zoom out".into(), &zoom_sub, "smaller", "Ctrl+-", page_active);
        add(C::ZoomReset, "Reset zoom".into(), &zoom_sub, "100%", "Ctrl+0", page_active && zoom_pct != 100);

        add(C::SaveScreenshot, "Save screenshot".into(), "Full page as PNG", "capture image", "", page_active);
        add(C::SavePdf, "Save page as PDF".into(), "", "print export", "", page_active);
        add(C::DevTools, "Developer tools".into(), "", "devtools inspect console", "F12", page_active);
        add(
            C::BookmarkThisPage,
            if is_bookmarked { "Remove bookmark for this page".into() } else { "Bookmark this page".into() },
            "",
            "star favorite",
            "",
            page_url.is_some(),
        );
        add(
            C::ToggleBookmarksBar,
            if self.settings.show_bookmarks_bar { "Hide bookmarks bar".into() } else { "Show bookmarks bar".into() },
            "",
            "toggle favorites bar",
            "",
            true,
        );
        let compact = self.settings.ui_density == UiDensity::Compact;
        add(
            C::ToggleDensity,
            if compact { "Switch to Comfort density".into() } else { "Switch to Compact density".into() },
            "",
            "appearance spacing",
            "",
            true,
        );
        let horizontal = self.settings.tab_layout_enum() == TabLayout::Horizontal;
        add(
            C::ToggleTabLayout,
            if horizontal { "Use vertical tabs".into() } else { "Use horizontal tabs".into() },
            "",
            "layout sidebar rail",
            "",
            self.settings.tabs_enabled,
        );
        add(
            C::ToggleMobileView,
            if self.settings.mobile_view { "Turn off mobile view".into() } else { "Turn on mobile view".into() },
            "",
            "responsive phone user agent",
            "",
            true,
        );
        if !self.is_embedded() {
            add(
                C::ToggleTheme,
                if self.palette.is_dark { "Switch to light theme".into() } else { "Switch to dark theme".into() },
                "",
                "appearance dark light mode",
                "",
                true,
            );
        }
        add(C::Settings, "Open settings".into(), "", "preferences options", "", true);
        if !self.is_embedded() {
            add(C::CheckForUpdates, "Check for updates".into(), "", "upgrade version github", "", !self.update_checking);
        }
        add(C::OpenDownloads, "Open downloads".into(), "", "download manager files", "Ctrl+J", true);
        add(C::ClearCompletedDownloads, "Clear completed downloads".into(), "", "downloads clean", "", self.downloads.iter().any(|d| d.state == DownloadState::Completed));
        add(C::ExportBackup, "Export settings and bookmarks".into(), "", "backup save transfer json", "", true);
        add(C::ImportBackup, "Import settings and bookmarks".into(), "", "backup restore transfer json", "", true);
        add(C::ExportBookmarksHtml, "Export bookmarks".into(), "HTML file for Chrome, Edge or Firefox", "backup", "", true);
        add(C::ImportBookmarksHtml, "Import bookmarks".into(), "HTML file from Chrome, Edge or Firefox", "backup", "", true);
        drop(add);

        // Open tabs
        for tab in &self.tabs {
            let is_active = self.active_tab_id == Some(tab.id);
            out.push(PaletteEntry {
                kind: PaletteKind::Tab,
                title: if tab.title.trim().is_empty() { "New Tab".into() } else { tab.title.clone() },
                subtitle: if tab.is_settings {
                    "Settings".into()
                } else if is_active {
                    format!("{}  (current)", tab.url)
                } else {
                    tab.url.clone()
                },
                keywords: String::new(),
                shortcut: "",
                enabled: true,
                target: PaletteTarget::Tab(tab.id),
                url: tab.url.clone(),
            });
        }

        let (bm, hist) = bookmark_history_entries(&self.bookmarks, &self.history);
        out.extend(bm);
        out.extend(hist);
        out
    }

    fn refresh_palette_results(&mut self, cx: &mut Context<Self>) {
        let query = self.palette_input.read(cx).value().to_string();
        self.palette_results = rank_palette(&query, &self.palette_entries, 80);
        self.palette_selected = 0;
        self.palette_scroll.set_offset(gpui::point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn move_palette_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let len = self.palette_results.len();
        if len == 0 {
            return;
        }
        self.palette_selected = move_selection(self.palette_selected, len, delta);
        self.palette_scroll.scroll_to_item(self.palette_selected);
        cx.notify();
    }

    fn run_palette_selection(&mut self, cx: &mut Context<Self>) {
        let Some(&idx) = self.palette_results.get(self.palette_selected) else {
            return;
        };
        self.run_palette_entry(idx, cx);
    }

    fn run_palette_entry(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.palette_entries.get(idx) else {
            return;
        };
        if !entry.enabled {
            return;
        }
        let target = entry.target.clone();
        self.close_command_palette(cx);
        match target {
            PaletteTarget::Command(cmd) => self.run_palette_command(cmd, cx),
            PaletteTarget::Tab(id) => {
                if self.tabs.iter().any(|t| t.id == id) {
                    self.activate_tab(id, cx);
                }
            }
            PaletteTarget::Url(url) => {
                self.navigate_input_with_mode(&url, false, cx);
            }
        }
    }

    fn run_palette_command(&mut self, cmd: PaletteCommand, cx: &mut Context<Self>) {
        use PaletteCommand as C;
        match cmd {
            C::NewTab => {
                if self.settings.tabs_enabled {
                    self.open_new_tab(None, true, cx);
                    self.pending_focus_address_bar = true;
                }
            }
            C::CloseTab => {
                if let Some(id) = self.active_tab_id {
                    self.close_tab(id, cx);
                }
            }
            C::ReopenClosedTab => self.reopen_closed_tab(0, cx),
            C::Reload => {
                if !self.is_settings_active() {
                    if let (Some(id), Some(wv)) = (self.active_tab_id, &self.webview) {
                        wv.reload(id);
                    }
                }
            }
            C::Back => {
                if let (Some(id), Some(wv)) = (self.active_tab_id, &self.webview) {
                    wv.go_back(id);
                }
            }
            C::Forward => {
                if let (Some(id), Some(wv)) = (self.active_tab_id, &self.webview) {
                    wv.go_forward(id);
                }
            }
            C::GoHome => {
                let home = self.settings.home_page.clone();
                self.navigate_from_bar(&home, cx);
            }
            C::FocusAddressBar => {
                if !self.settings.show_toolbar {
                    self.hamburger_open = true;
                    self.sync_overlay_visibility();
                }
                self.pending_focus_address_bar = true;
            }
            C::FindInPage => self.open_find_bar(cx),
            C::ZoomIn => self.step_zoom_in(cx),
            C::ZoomOut => self.step_zoom_out(cx),
            C::ZoomReset => self.reset_zoom(cx),
            C::SaveScreenshot => self.save_screenshot_current(cx),
            C::SavePdf => self.save_pdf_current(cx),
            C::DevTools => self.open_devtools_current(),
            C::BookmarkThisPage => self.toggle_bookmark_current(cx),
            C::ToggleBookmarksBar => {
                self.settings.show_bookmarks_bar = !self.settings.show_bookmarks_bar;
                self.save_and_apply_settings(cx);
            }
            C::ToggleDensity => {
                let next = if self.settings.ui_density == UiDensity::Compact {
                    UiDensity::Comfort
                } else {
                    UiDensity::Compact
                };
                self.set_ui_density(next, cx);
            }
            C::ToggleTabLayout => {
                let next = if self.settings.tab_layout_enum() == TabLayout::Horizontal {
                    TabLayout::Vertical
                } else {
                    TabLayout::Horizontal
                };
                self.set_tab_layout(next, cx);
            }
            C::ToggleMobileView => {
                self.settings.mobile_view = !self.settings.mobile_view;
                self.save_and_apply_settings(cx);
            }
            C::ToggleTheme => {
                if !self.is_embedded() {
                    let next = if self.palette.is_dark { ThemeMode::Light } else { ThemeMode::Dark };
                    self.set_theme_mode(next, cx);
                }
            }
            C::Settings => self.open_settings_tab(cx),
            C::CheckForUpdates => self.trigger_update_check(true, cx),
            C::OpenDownloads => self.open_downloads_page(cx),
            C::ClearCompletedDownloads => self.clear_completed_downloads(cx),
            C::ExportBackup | C::ImportBackup | C::ExportBookmarksHtml | C::ImportBookmarksHtml => {
                self.settings_section = SettingsSection::General;
                self.open_settings_tab(cx);
                match cmd {
                    C::ExportBackup => self.export_backup(cx),
                    C::ImportBackup => self.import_backup(cx),
                    C::ExportBookmarksHtml => self.export_bookmarks_html(cx),
                    _ => self.import_bookmarks_html(cx),
                }
            }
        }
        cx.notify();
    }

    fn tab_favicon_for_entry(&self, entry: &PaletteEntry) -> Option<Arc<gpui::Image>> {
        if let PaletteTarget::Tab(id) = &entry.target {
            return self
                .tabs
                .iter()
                .find(|t| t.id == *id)
                .and_then(|t| t.favicon_img.clone());
        }
        self.tabs
            .iter()
            .find(|t| !t.is_settings && t.url.eq_ignore_ascii_case(&entry.url))
            .and_then(|t| t.favicon_img.clone())
    }

    fn palette_command_icon(cmd: PaletteCommand) -> &'static str {
        use PaletteCommand as C;
        match cmd {
            C::NewTab => ICON_PLUS,
            C::CloseTab => ICON_X,
            C::ReopenClosedTab => ICON_ROTATE_CW,
            C::Reload => ICON_ROTATE_CW,
            C::Back => ICON_ARROW_LEFT,
            C::Forward => ICON_ARROW_RIGHT,
            C::GoHome => ICON_HOME,
            C::FocusAddressBar => ICON_SEARCH,
            C::FindInPage => ICON_SEARCH,
            C::ZoomIn | C::ZoomOut | C::ZoomReset => ICON_SEARCH,
            C::SaveScreenshot => ICON_CAMERA,
            C::SavePdf => ICON_FILE_TEXT,
            C::DevTools => ICON_CODE,
            C::BookmarkThisPage | C::ToggleBookmarksBar => ICON_STAR,
            C::ToggleDensity | C::ToggleTabLayout | C::ToggleMobileView => ICON_SLIDERS,
            C::ToggleTheme => ICON_PALETTE,
            C::Settings => ICON_SETTINGS,
            C::CheckForUpdates | C::OpenDownloads | C::ClearCompletedDownloads => ICON_DOWNLOAD,
            C::ExportBackup | C::ExportBookmarksHtml => ICON_DOWNLOAD,
            C::ImportBackup | C::ImportBookmarksHtml => ICON_FILE_TEXT,
        }
    }

    fn render_command_palette(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let d = self.density();
        let compact = self.settings.ui_density == UiDensity::Compact;
        let row_h: f32 = if compact { 38.0 } else { 44.0 };
        let vp = window.viewport_size();
        let vp_w = f32::from(vp.width);
        let vp_h = f32::from(vp.height);
        let width = 580.0_f32.min(vp_w - 24.0).max(260.0);
        let left = ((vp_w - width) / 2.0).max(8.0);
        let mut top = if self.is_embedded() { 0.0 } else { d.titlebar_h };
        top += 44.0;
        let list_max = (row_h * PALETTE_VISIBLE_ROWS as f32)
            .min((vp_h - top - 70.0).max(row_h * 3.0));

        let mut list = div()
            .id("command_palette_list")
            .track_scroll(&self.palette_scroll)
            .max_h(px(list_max))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .px(px(6.0))
            .pb(px(6.0));

        if self.palette_results.is_empty() {
            list = list.child(
                div()
                    .h(px(row_h))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .text_color(p.muted_fg)
                    .child("No matching results"),
            );
        }

        for (row, &idx) in self.palette_results.iter().enumerate() {
            let Some(entry) = self.palette_entries.get(idx) else {
                continue;
            };
            let selected = row == self.palette_selected;
            let enabled = entry.enabled;
            let fg = if enabled { p.chrome_fg } else { p.muted_fg };
            let sub_fg = p.muted_fg;

            let fav_img = if entry.kind == PaletteKind::Command {
                None
            } else {
                self.tab_favicon_for_entry(entry)
                    .or_else(|| self.bookmark_favicons.get(&entry.url.to_ascii_lowercase()).cloned())
            };
            let is_settings_tab = entry.kind == PaletteKind::Tab
                && matches!(&entry.target, PaletteTarget::Tab(id) if self.tabs.iter().any(|t| t.id == *id && t.is_settings));

            let icon: gpui::AnyElement = if let Some(img) = fav_img {
                gpui::img(img).size(px(15.0)).flex_shrink_0().into_any_element()
            } else {
                let (path, color) = match (&entry.target, entry.kind) {
                    (PaletteTarget::Command(cmd), _) => (Self::palette_command_icon(*cmd), p.muted_fg),
                    (_, PaletteKind::Tab) if is_settings_tab => (ICON_SETTINGS, p.muted_fg),
                    (_, PaletteKind::Tab) => (ICON_GLOBE, p.muted_fg),
                    (_, PaletteKind::Bookmark) => (ICON_STAR_FILLED, p.accent),
                    _ => (ICON_CLOCK, p.muted_fg),
                };
                svg_icon(path, 14.0, if enabled { color } else { p.muted_fg }).into_any_element()
            };

            let badge = entry.kind.badge();
            let shortcut = entry.shortcut;
            let title = entry.title.clone();
            let subtitle = entry.subtitle.clone();

            list = list.child(
                div()
                    .id(("palette_row", row))
                    .h(px(row_h))
                    .flex_shrink_0()
                    .px(px(8.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .when(selected, |s| s.bg(p.title_hover))
                    .when(enabled, |s| s.cursor_pointer())
                    .when(!enabled, |s| s.opacity(0.5))
                    .on_mouse_move(cx.listener(move |this, _ev: &MouseMoveEvent, _w, cx| {
                        if this.palette_selected != row {
                            this.palette_selected = row;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _w, cx| {
                            cx.stop_propagation();
                            this.run_palette_entry(idx, cx);
                        }),
                    )
                    .child(div().w(px(18.0)).flex().items_center().justify_center().child(icon))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .justify_center()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .line_height(px(17.0))
                                    .text_color(fg)
                                    .truncate()
                                    .child(title),
                            )
                            .when(!subtitle.is_empty(), |s| {
                                s.child(
                                    div()
                                        .text_size(px(10.5))
                                        .line_height(px(14.0))
                                        .text_color(sub_fg)
                                        .truncate()
                                        .child(subtitle),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(p.border)
                            .text_size(px(9.5))
                            .text_color(p.muted_fg)
                            .child(badge),
                    )
                    .when(!shortcut.is_empty(), |s| {
                        s.child(
                            div()
                                .flex_shrink_0()
                                .min_w(px(64.0))
                                .flex()
                                .justify_end()
                                .text_size(px(10.5))
                                .text_color(p.muted_fg)
                                .child(shortcut),
                        )
                    }),
            );
        }

        div()
            .id("command_palette_panel")
            .absolute()
            .top(px(top))
            .left(px(left))
            .w(px(width))
            .bg(p.panel_bg)
            .border_1()
            .border_color(p.border)
            .rounded(px(10.0))
            .shadow_lg()
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px(px(10.0))
                    .pt(px(10.0))
                    .pb(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(svg_icon(ICON_SEARCH, 14.0, p.muted_fg))
                    .child(div().flex_1().child(self.palette_input.clone())),
            )
            .child(div().h(px(1.0)).mx(px(6.0)).mb(px(4.0)).bg(p.border))
            .child(list)
    }

    // ---------------------------------------------------------------- downloads

    fn rebuild_download_index(&mut self) {
        self.download_id_to_idx.clear();
        for (i, d) in self.downloads.iter().enumerate() {
            self.download_id_to_idx.insert(d.id, i);
        }
    }

    fn open_downloads_page(&mut self, cx: &mut Context<Self>) {
        self.settings_section = SettingsSection::Downloads;
        self.open_settings_tab(cx);
    }

    pub(crate) fn download_speed_of(&self, id: u64) -> f64 {
        self.download_speed_now.get(&id).copied().unwrap_or(0.0)
    }

    pub(crate) fn pause_download(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(ref wv) = self.webview {
            wv.pause_download(id);
        }
        cx.notify();
    }

    pub(crate) fn resume_download(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(ref wv) = self.webview {
            wv.resume_download(id);
        }
        cx.notify();
    }

    pub(crate) fn cancel_download(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(ref wv) = self.webview {
            wv.cancel_download(id);
        }
        cx.notify();
    }

    pub(crate) fn retry_download(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(uri) = self.downloads.iter().find(|d| d.id == id).map(|d| d.uri.clone()) else {
            return;
        };
        if uri.is_empty() {
            return;
        }
        let ok = self
            .webview
            .as_ref()
            .map(|wv| wv.retry_download(&uri))
            .unwrap_or(false);
        if !ok {
            self.action_notice = Some(("Could not restart the download".into(), Instant::now()));
        }
        cx.notify();
    }

    pub(crate) fn open_download_file(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(dl) = self.downloads.iter().find(|d| d.id == id) {
            let path = dl.result_file_path.clone();
            if std::path::Path::new(&path).exists() {
                let owner = self.own_hwnd.map(|h| windows::Win32::Foundation::HWND(h as *mut _));
                win32::open_path(owner, &path);
            } else {
                self.action_notice = Some(("The downloaded file no longer exists".into(), Instant::now()));
            }
        }
        cx.notify();
    }

    pub(crate) fn show_download_in_folder(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(dl) = self.downloads.iter().find(|d| d.id == id) {
            let path = dl.result_file_path.clone();
            let owner = self.own_hwnd.map(|h| windows::Win32::Foundation::HWND(h as *mut _));
            win32::show_in_folder(owner, &path);
        }
        cx.notify();
    }

    pub(crate) fn remove_download(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(pos) = self.downloads.iter().position(|d| d.id == id) {
            let st = self.downloads[pos].state;
            if st == DownloadState::InProgress || st == DownloadState::Paused {
                if let Some(ref wv) = self.webview {
                    wv.cancel_download(id);
                }
            }
            self.downloads.remove(pos);
            self.rebuild_download_index();
            self.download_speed.remove(&id);
            self.download_speed_now.remove(&id);
            self.downloads_svc.save(&self.downloads);
        }
        cx.notify();
    }

    pub(crate) fn clear_completed_downloads(&mut self, cx: &mut Context<Self>) {
        crate::core::downloads::clear_completed(&mut self.downloads);
        self.rebuild_download_index();
        self.downloads_svc.save(&self.downloads);
        cx.notify();
    }

    pub(crate) fn choose_download_folder(&mut self, cx: &mut Context<Self>) {
        let owner = self.own_hwnd.map(|h| windows::Win32::Foundation::HWND(h as *mut _));
        if let Some(dir) = win32::pick_folder_dialog(owner, "Choose download folder") {
            self.settings.download_folder = dir.to_string_lossy().to_string();
            self.save_and_apply_settings(cx);
        }
        cx.notify();
    }

    pub(crate) fn reset_download_folder(&mut self, cx: &mut Context<Self>) {
        self.settings.download_folder.clear();
        self.save_and_apply_settings(cx);
    }

    pub(crate) fn effective_download_folder_display(&self) -> String {
        crate::webview::manager::effective_download_folder(&self.settings)
            .to_string_lossy()
            .to_string()
    }

    // ---------------------------------------------------------------- export / import

    fn dialog_owner(&self) -> Option<windows::Win32::Foundation::HWND> {
        self.own_hwnd.map(|h| windows::Win32::Foundation::HWND(h as *mut _))
    }

    pub(crate) fn export_backup(&mut self, cx: &mut Context<Self>) {
        use crate::core::backup;
        let name = format!(
            "RustNavigator-backup-{}.json",
            chrono::Local::now().format("%Y%m%d")
        );
        let Some(path) = win32::save_file_dialog(
            self.dialog_owner(),
            "Export settings and bookmarks",
            &name,
            "RustNavigator backup (*.json)",
            "json",
        ) else {
            return;
        };
        let history = if self.backup_include_history {
            Some(self.history.as_slice())
        } else {
            None
        };
        let backup = backup::build_backup(
            &self.settings,
            &self.bookmarks,
            &self.site_zooms,
            history,
            crate::core::updater::CURRENT_VERSION,
        );
        self.backup_status = match backup::backup_to_json(&backup) {
            Ok(json) => match std::fs::write(&path, json) {
                Ok(()) => format!(
                    "Exported {} bookmark(s){} to {}",
                    backup.bookmarks.len(),
                    if backup.history.is_some() { " and history" } else { "" },
                    path.display()
                ),
                Err(e) => format!("Could not write the file: {e}"),
            },
            Err(e) => e,
        };
        cx.notify();
    }

    pub(crate) fn import_backup(&mut self, cx: &mut Context<Self>) {
        use crate::core::backup;
        let Some(path) = win32::open_file_dialog(
            self.dialog_owner(),
            "Import settings and bookmarks",
            "RustNavigator backup (*.json)",
            "*.json",
        ) else {
            return;
        };
        self.pending_import = None;
        match std::fs::read_to_string(&path) {
            Ok(text) => match backup::parse_backup(&text) {
                Ok(b) => {
                    self.backup_status = format!("Loaded {}", path.display());
                    self.pending_import = Some(b);
                }
                Err(e) => self.backup_status = e,
            },
            Err(e) => self.backup_status = format!("Could not read the file: {e}"),
        }
        cx.notify();
    }

    pub(crate) fn cancel_pending_import(&mut self, cx: &mut Context<Self>) {
        self.pending_import = None;
        self.backup_status = "Import cancelled".into();
        cx.notify();
    }

    pub(crate) fn apply_pending_import(
        &mut self,
        mode: crate::core::backup::BookmarkImportMode,
        cx: &mut Context<Self>,
    ) {
        use crate::core::backup::{self, BookmarkImportMode};
        let Some(b) = self.pending_import.take() else {
            return;
        };
        let mut parts = Vec::new();
        match mode {
            BookmarkImportMode::Merge => {
                let added = backup::merge_bookmarks(&mut self.bookmarks, &b.bookmarks);
                parts.push(format!("{added} bookmark(s) added"));
            }
            BookmarkImportMode::Replace => {
                self.bookmarks = b.bookmarks.clone();
                parts.push(format!("{} bookmark(s) restored", self.bookmarks.len()));
            }
        }
        self.bookmarks_svc.save(&self.bookmarks);
        self.reload_bookmark_favicons();

        backup::merge_site_zoom(&mut self.site_zooms, &b.site_zoom);
        self.zoom_svc.save(&self.site_zooms);

        if let Some(hist) = &b.history {
            let mut keys: std::collections::HashSet<String> = self
                .history
                .iter()
                .map(|h| format!("{}|{}", h.url, h.visited_utc.timestamp()))
                .collect();
            let mut added = 0;
            for h in hist {
                if keys.insert(format!("{}|{}", h.url, h.visited_utc.timestamp())) {
                    self.history.push(h.clone());
                    added += 1;
                }
            }
            self.history.sort_by(|a, c| c.visited_utc.cmp(&a.visited_utc));
            self.history_svc.save(&self.history);
            parts.push(format!("{added} history entries added"));
        }

        if let Some(imported) = &b.settings {
            let merged = backup::merge_settings(&self.settings, imported);
            let density_changed = merged.ui_density != self.settings.ui_density;
            self.settings = merged;
            if self.is_embedded() {
                // Keep the Visual Studio theme in embedded mode.
                self.settings_svc.save(&self.settings);
                if let Some(ref wv) = self.webview {
                    wv.apply_settings(self.settings.clone());
                }
            } else {
                self.save_and_apply_settings(cx);
            }
            if density_changed {
                let d = self.settings.ui_density;
                self.set_ui_density(d, cx);
            }
            self.sync_proxy_inputs_from_settings(cx);
            parts.push("settings applied".into());
        }
        self.backup_status = format!("Import complete: {}", parts.join(", "));
        cx.notify();
    }

    fn reload_bookmark_favicons(&mut self) {
        self.bookmark_favicons.clear();
        for bm in &self.bookmarks {
            if let Some(ref b64) = bm.icon {
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
                    if let Some(img) = decode_image_from_bytes(bytes) {
                        self.bookmark_favicons.insert(bm.url.to_ascii_lowercase(), img);
                    }
                }
            }
        }
    }

    fn sync_proxy_inputs_from_settings(&mut self, cx: &mut Context<Self>) {
        let s = self.settings.proxy.clone();
        self.proxy_draft_mode = s.resolved_mode();
        self.proxy_draft_type = IpProxyType::from_str_lossy(&s.r#type);
        self.proxy_host_input.update(cx, |ti, cx| ti.set_value(s.host.clone(), cx));
        self.proxy_port_input.update(cx, |ti, cx| {
            ti.set_value(if s.port > 0 { s.port.to_string() } else { String::new() }, cx)
        });
        self.proxy_user_input.update(cx, |ti, cx| ti.set_value(s.username.clone(), cx));
        let plain = dpapi::unprotect(&s.password_protected);
        self.proxy_pass_input.update(cx, |ti, cx| ti.set_value(plain, cx));
        self.proxy_url_input.update(cx, |ti, cx| ti.set_value(s.url.clone(), cx));
        self.proxy_url_header_input
            .update(cx, |ti, cx| ti.set_value(s.effective_url_header_name(), cx));
        self.proxy_no_redirect_header_input
            .update(cx, |ti, cx| ti.set_value(s.effective_no_redirect_header_name(), cx));
        self.accent_input
            .update(cx, |ti, cx| ti.set_value(self.settings.accent_color.clone(), cx));
    }

    pub(crate) fn export_bookmarks_html(&mut self, cx: &mut Context<Self>) {
        let name = format!("bookmarks_{}.html", chrono::Local::now().format("%Y_%m_%d"));
        let Some(path) = win32::save_file_dialog(
            self.dialog_owner(),
            "Export bookmarks",
            &name,
            "Bookmark HTML file (*.html)",
            "html",
        ) else {
            return;
        };
        let html = crate::core::backup::bookmarks_to_netscape_html(&self.bookmarks);
        self.backup_status = match std::fs::write(&path, html) {
            Ok(()) => format!("Exported {} bookmark(s) to {}", self.bookmarks.len(), path.display()),
            Err(e) => format!("Could not write the file: {e}"),
        };
        cx.notify();
    }

    pub(crate) fn import_bookmarks_html(&mut self, cx: &mut Context<Self>) {
        let Some(path) = win32::open_file_dialog(
            self.dialog_owner(),
            "Import bookmarks",
            "Bookmark HTML files (*.html;*.htm)",
            "*.html;*.htm",
        ) else {
            return;
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => match crate::core::backup::parse_netscape_html(&text) {
                Ok(list) => {
                    let found = list.len();
                    let added = crate::core::backup::merge_bookmarks(&mut self.bookmarks, &list);
                    self.bookmarks_svc.save(&self.bookmarks);
                    self.reload_bookmark_favicons();
                    self.backup_status = format!(
                        "Imported {added} new bookmark(s) from {found} found in {}",
                        path.display()
                    );
                }
                Err(e) => self.backup_status = e,
            },
            Err(e) => self.backup_status = format!("Could not read the file: {e}"),
        }
        cx.notify();
    }

    fn sync_overlay_visibility(&self) {
        let hide = self.is_settings_active()
            || self.tabs_menu_open
            || self.hamburger_open
            || self.addr_ctx_menu.is_some()
            || self.addr_suggestions_open
            || self.command_palette_open;
        if let Some(ref wv) = self.webview {
            wv.set_overlay_hidden(hide);
        }
    }

    fn notify_ipc_title(&mut self) {
        let Some(ref ipc) = self.ipc else {
            return;
        };
        let title = self
            .active_tab_id
            .and_then(|id| self.tabs.iter().find(|t| t.id == id))
            .map(|t| t.title.clone())
            .unwrap_or_default();
        if title != self.last_reported_title {
            self.last_reported_title = title.clone();
            ipc.send(&IpcOutbound::TitleChanged { title });
        }
    }

    fn drain_ipc_commands(&mut self, cx: &mut Context<Self>) {
        let mut cmds = Vec::new();
        if let Some(ref ipc) = self.ipc {
            while let Some(cmd) = ipc.try_recv() {
                cmds.push(cmd);
            }
        }
        if cmds.is_empty() {
            return;
        }
        for cmd in cmds {
            match cmd {
                IpcCommand::SetTheme { bg, fg, accent } => {
                    self.embed.bg = Some(bg.clone());
                    self.embed.fg = Some(fg.clone());
                    self.embed.accent = Some(accent.clone());
                    self.palette = ThemePalette::from_vs_theme(&bg, &fg, &accent);
                    self.sync_input_palettes(cx);
                    cx.notify();
                }
                IpcCommand::Navigate { url } => {
                    self.navigate_input_with_mode(&url, false, cx);
                }
                IpcCommand::NewTab { url } => {
                    self.open_new_tab(url, true, cx);
                    self.notify_ipc_title();
                }
                IpcCommand::Back => {
                    if let (Some(id), Some(wv)) = (self.active_tab_id, &self.webview) {
                        wv.go_back(id);
                    }
                }
                IpcCommand::Forward => {
                    if let (Some(id), Some(wv)) = (self.active_tab_id, &self.webview) {
                        wv.go_forward(id);
                    }
                }
                IpcCommand::Reload => {
                    if let (Some(id), Some(wv)) = (self.active_tab_id, &self.webview) {
                        wv.reload(id);
                    }
                }
                IpcCommand::Stop => {
                    if let (Some(id), Some(wv)) = (self.active_tab_id, &self.webview) {
                        wv.stop(id);
                    }
                }
                IpcCommand::Home => {
                    let home = self.settings.home_page.clone();
                    self.navigate_input_with_mode(&home, false, cx);
                }
                IpcCommand::CloseTab { id } => {
                    if let Some(tid) = id.or(self.active_tab_id) {
                        self.close_tab(tid, cx);
                        self.notify_ipc_title();
                    }
                }
                IpcCommand::SelectTab { id } => {
                    if self.tabs.iter().any(|t| t.id == id) {
                        self.active_tab_id = Some(id);
                        if let Some(ref wv) = self.webview {
                            wv.set_active_tab(if self.is_settings_active() { None } else { Some(id) });
                        }
                        self.notify_ipc_title();
                        cx.notify();
                    }
                }
                IpcCommand::OpenSettings => {
                    self.open_settings_tab(cx);
                    self.notify_ipc_title();
                }
                IpcCommand::SetHomePage { url } => {
                    self.settings.home_page = url;
                    self.settings_svc.save(&self.settings);
                    cx.notify();
                }
                IpcCommand::ApplyProxy => {
                    if let Some(ref wv) = self.webview {
                        let urls: Vec<(u64, String)> = self
                            .tabs
                            .iter()
                            .filter(|t| !t.is_settings)
                            .map(|t| (t.id, t.url.clone()))
                            .collect();
                        wv.apply_proxy(self.settings.clone(), urls);
                    }
                }
                IpcCommand::Resize { width, height } => {
                    if let Some(raw_hwnd) = self.own_hwnd {
                        win32::resize_hwnd(
                            windows::Win32::Foundation::HWND(raw_hwnd as *mut _),
                            width,
                            height,
                        );
                        cx.notify();
                    }
                }
            }
        }
    }

    fn sync_webview_bounds(&self, window: &Window) {
        let Some(ref wv) = self.webview else {
            return;
        };
        let vp = window.viewport_size();
        let scale = window.scale_factor();
        let vp_w = f32::from(vp.width);
        let vp_h = f32::from(vp.height);

        let show_horiz_tabs =
            self.settings.tabs_enabled && self.settings.tab_layout_enum() == TabLayout::Horizontal;
        let show_vert_tabs =
            self.settings.tabs_enabled && self.settings.tab_layout_enum() == TabLayout::Vertical;
        let show_bookmarks = self.settings.show_bookmarks_bar
            && !self.is_settings_active()
            && !self.bookmarks.is_empty();

        let left_logical = if show_vert_tabs {
            (self.settings.tab_rail_width as f32) + SPLITTER_W
        } else {
            0.0
        };
        let d = self.density();
        let mut top_logical = if self.is_embedded() { 0.0 } else { d.titlebar_h };
        if show_horiz_tabs {
            top_logical += d.tabstrip_h + TAB_ACCENT_LINE_H;
        }
        if self.settings.show_toolbar {
            top_logical += d.toolbar_h;
        }
        if show_bookmarks {
            top_logical += d.bookmarks_h;
        }
        if self.find_bar_open && !self.is_settings_active() {
            top_logical += FIND_BAR_H;
        }
        if self.should_show_update_banner() {
            top_logical += UPDATE_BANNER_H;
        }
        if self.action_notice.is_some() && !self.is_settings_active() {
            top_logical += NOTICE_BAR_H;
        }

        let left = (left_logical * scale).round() as i32;
        let top = (top_logical * scale).round() as i32;
        let right = (vp_w * scale).round() as i32;
        let bottom = (vp_h * scale).round() as i32;
        wv.update_bounds(left, top, right, bottom);
    }

    fn render_titlebar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let vp_w = f32::from(window.viewport_size().width);
        let is_max = window.is_maximized();
        let page_title = self
            .active_tab()
            .map(|t| t.title.clone())
            .unwrap_or_default();

        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(self.density().titlebar_h))
            .bg(p.title_bg)
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .id("titlebar_drag")
                    .window_control_area(WindowControlArea::Drag)
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .px(px(10.0))
                    .overflow_hidden()
                    .child(
                        gpui::img(self.title_icon.clone())
                            .w(px(16.0))
                            .h(px(16.0))
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .overflow_hidden()
                            .when(vp_w > 70.0, |this| {
                                this.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .flex_shrink_0()
                                        .text_size(px(11.5))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .child(div().text_color(p.title_brand_accent).child("Rust"))
                                        .child(div().text_color(p.chrome_fg).child("Navigator")),
                                )
                            })
                            .when(vp_w >= 320.0 && !page_title.is_empty(), |this| {
                                this.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(11.5))
                                        .text_color(p.muted_fg)
                                        .truncate()
                                        .child(format!("  -  {page_title}")),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h_full()
                    .flex_shrink_0()
                    .when(!self.settings.show_toolbar, |this| {
                        this.child(
                            div()
                                .id("tb_hamburger")
                                .w(px(34.0))
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(p.title_hover))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.hamburger_open = !this.hamburger_open;
                                    this.tabs_menu_open = false;
                                    this.addr_ctx_menu = None;
                                    this.sync_overlay_visibility();
                                    if this.hamburger_open {
                                        win32::focus_window_hwnd(window);
                                    }
                                    cx.notify();
                                }))
                                .child(svg_icon(ICON_MORE_VERTICAL, 16.0, p.title_fg)),
                        )
                    })
                    .child(
                        div()
                            .id("win_min")
                            .w(px(40.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.title_hover))
                            .on_click(cx.listener(|_this, _, window, _cx| {
                                window.minimize_window();
                            }))
                            .child(svg_icon(ICON_MINUS, 14.0, p.title_fg)),
                    )
                    .child(
                        div()
                            .id("win_max")
                            .w(px(40.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.title_hover))
                            .on_click(cx.listener(|_this, _, window, _cx| {
                                window.zoom_window();
                            }))
                            .child(svg_icon(
                                if is_max { ICON_COPY } else { ICON_SQUARE },
                                13.0,
                                p.title_fg,
                            )),
                    )
                    .child(
                        div()
                            .id("win_close")
                            .w(px(42.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.close_hover_bg))
                            .on_click(cx.listener(|this, _, window, _cx| {
                                let vp = window.viewport_size();
                                this.settings.window_width = Some(f32::from(vp.width) as f64);
                                this.settings.window_height = Some(f32::from(vp.height) as f64);
                                this.settings.window_maximized = window.is_maximized();
                                this.settings_svc.save(&this.settings);
                                window.remove_window();
                            }))
                            .child(svg_icon(ICON_X, 14.0, p.title_fg)),
                    ),
            )
    }

    fn render_horizontal_tabs(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let d = self.density();
        let new_tab_reserve = (d.tabstrip_btn + 6.0) as f64;
        let vp_w = (f32::from(window.viewport_size().width) - 96.0).max(120.0) as f64;
        let tab_w = item_extent(
            self.tabs.len(),
            (vp_w - new_tab_reserve).max(80.0),
            HORIZONTAL_TAB_MIN,
            HORIZONTAL_TAB_MAX,
            true,
        );
        let content_w = (self.tabs.len() as f64) * (tab_w + 2.0) + new_tab_reserve;
        let max_off = max_offset(content_w, vp_w);
        let pan = self.tab_pan_offset.clamp(0.0, max_off);
        let ping_pong = self.loading_ping_pong_pos();

        div()
            .flex()
            .flex_col()
            .w_full()
            .child(
                div()
                    .flex()
                    .items_end()
                    .w_full()
                    .h(px(d.tabstrip_h))
                    .px(px(6.0))
                    .pt(px((d.tabstrip_h - d.htab_h).max(2.0)))
                    .bg(p.title_bg)
                    .child(
                        div()
                            .id("horiz_tab_scroll")
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_end()
                            .overflow_hidden()
                            .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _w, cx| {
                                let delta = match ev.delta {
                                    gpui::ScrollDelta::Lines(pt) => (pt.y + pt.x) as f64 * 36.0,
                                    gpui::ScrollDelta::Pixels(pt) => {
                                        (f32::from(pt.y) + f32::from(pt.x)) as f64
                                    }
                                };
                                this.tab_pan_offset =
                                    (this.tab_pan_offset - delta).clamp(0.0, max_off);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_end()
                                    .gap(px(2.0))
                                    .ml(px(-(pan as f32)))
                                    .children(self.tabs.iter().map(|tab| {
                                        let id = tab.id;
                                        let active = self.active_tab_id == Some(id);
                                        let bg = if active {
                                            p.tab_active_bg
                                        } else {
                                            p.tab_inactive_bg
                                        };
                                        let fg = if active {
                                            p.tab_selected_fg
                                        } else {
                                            p.chrome_fg
                                        };
                                        let icon_path = if tab.is_settings {
                                            ICON_SETTINGS
                                        } else {
                                            ICON_GLOBE
                                        };
                                        let fav_img = if tab.is_settings {
                                            None
                                        } else {
                                            tab.favicon_img.clone()
                                        };
                                        div()
                                            .id(SharedString::from(format!("htab_{id}")))
                                            .relative()
                                            .w(px(tab_w as f32))
                                            .h(px(d.htab_h))
                                            .flex_shrink_0()
                                            .rounded_t(px(6.0))
                                            .bg(bg)
                                            .cursor_pointer()
                                            .hover(move |s| {
                                                if active {
                                                    s
                                                } else {
                                                    s.bg(p.title_hover)
                                                }
                                            })
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _, _w, cx| {
                                                    this.activate_tab(id, cx);
                                                }),
                                            )
                                            .on_mouse_down(
                                                MouseButton::Middle,
                                                cx.listener(move |this, _, _w, cx| {
                                                    this.close_tab(id, cx);
                                                }),
                                            )
                                            .child(
                                                div()
                                                    .w_full()
                                                    .h_full()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .px(px(8.0))
                                                    .gap(px(6.0))
                                                    .overflow_hidden()
                                                    .child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .child(if let Some(img) = fav_img {
                                                                gpui::img(img)
                                                                    .w(px(d.tab_icon))
                                                                    .h(px(d.tab_icon))
                                                                    .rounded(px(2.0))
                                                                    .into_any_element()
                                                            } else {
                                                                svg_icon(icon_path, d.tab_icon, fg)
                                                                    .into_any_element()
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .h(px(d.htab_h - 2.0))
                                                            .text_size(px(d.tab_font))
                                                            .line_height(px(d.htab_h - 2.0))
                                                            .text_color(fg)
                                                            .truncate()
                                                            .child(tab.title.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "htab_x_{id}"
                                                            )))
                                                            .flex_shrink_0()
                                                            .w(px(16.0))
                                                            .h(px(16.0))
                                                            .rounded(px(3.5))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .hover(|s| s.bg(rgba(0x00000028)))
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                cx.listener(
                                                                    move |this, _, _w, cx| {
                                                                        cx.stop_propagation();
                                                                        this.close_tab(id, cx);
                                                                    },
                                                                ),
                                                            )
                                                            .child(svg_icon(ICON_X, 12.0, fg)),
                                                    ),
                                            )
                                            .child(self.render_tab_progress_bar(tab.is_loading, ping_pong))
                                    }))
                                    .child(
                                        div()
                                            .h(px(d.htab_h))
                                            .ml(px(4.0))
                                            .flex_shrink_0()
                                            .flex()
                                            .items_center()
                                            .child(self.icon_btn(
                                                "new_tab_btn",
                                                ICON_PLUS,
                                                false,
                                                cx,
                                                |this, cx| {
                                                    this.open_new_tab(None, true, cx);
                                                },
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        // Right strip controls: chevron, normal Settings button
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.0))
                            .pb(px(1.0))
                            .pl(px(6.0))
                            .child(self.icon_btn(
                                "tabs_chev_btn",
                                ICON_CHEVRON_DOWN,
                                self.tabs_menu_open,
                                cx,
                                |this, cx| {
                                    this.tabs_menu_open = !this.tabs_menu_open;
                                    this.hamburger_open = false;
                                    this.addr_ctx_menu = None;
                                    this.sync_overlay_visibility();
                                    cx.notify();
                                },
                            ))
                            .child(self.icon_btn(
                                "settings_gear_btn",
                                ICON_SETTINGS,
                                false,
                                cx,
                                |this, cx| {
                                    this.open_settings_tab(cx);
                                },
                            )),
                    ),
            )
            // 2px accent-colored horizontal line directly underneath the tabs
            .child(div().w_full().h(px(TAB_ACCENT_LINE_H)).bg(p.accent))
    }

    fn render_vertical_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let rail_w = clamp_rail_width(self.settings.tab_rail_width) as f32;
        let ping_pong = self.loading_ping_pong_pos();

        div()
            .flex()
            .h_full()
            .flex_shrink_0()
            .child(
                div()
                    .w(px(rail_w))
                    .h_full()
                    .flex()
                    .flex_col()
                    .bg(p.title_bg)
                    .border_r_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .id("vert_tabs_scroll")
                            .flex_1()
                            .overflow_y_scroll()
                            .p(px(6.0))
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .children(self.tabs.iter().map(|tab| {
                                let id = tab.id;
                                let active = self.active_tab_id == Some(id);
                                let bg = if active {
                                    p.tab_active_bg
                                } else {
                                    p.tab_inactive_bg
                                };
                                let fg = if active {
                                    p.tab_selected_fg
                                } else {
                                    p.chrome_fg
                                };
                                let icon_path = if tab.is_settings {
                                    ICON_SETTINGS
                                } else {
                                    ICON_GLOBE
                                };
                                let fav_img = if tab.is_settings {
                                    None
                                } else {
                                    tab.favicon_img.clone()
                                };
                                div()
                                    .id(SharedString::from(format!("vtab_{id}")))
                                    .relative()
                                    .w_full()
                                    .h(px(self.density().vtab_h))
                                    .rounded(px(5.0))
                                    .bg(bg)
                                    .cursor_pointer()
                                    .hover(move |s| if active { s } else { s.bg(p.title_hover) })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, _w, cx| {
                                            this.activate_tab(id, cx);
                                        }),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Middle,
                                        cx.listener(move |this, _, _w, cx| {
                                            this.close_tab(id, cx);
                                        }),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .h_full()
                                            .px(px(8.0))
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(6.0))
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(if let Some(img) = fav_img {
                                                        gpui::img(img)
                                                            .w(px(self.density().tab_icon))
                                                            .h(px(self.density().tab_icon))
                                                            .rounded(px(2.0))
                                                            .into_any_element()
                                                    } else {
                                                        svg_icon(
                                                            icon_path,
                                                            self.density().tab_icon,
                                                            fg,
                                                        )
                                                        .into_any_element()
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .h(px(self.density().vtab_h - 2.0))
                                                    .text_size(px(self.density().tab_font))
                                                    .line_height(px(self.density().vtab_h - 2.0))
                                                    .text_color(fg)
                                                    .truncate()
                                                    .child(tab.title.clone()),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("vtab_x_{id}")))
                                                    .flex_shrink_0()
                                                    .w(px(16.0))
                                                    .h(px(16.0))
                                                    .rounded(px(3.5))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .hover(|s| s.bg(rgba(0x00000028)))
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, _, _w, cx| {
                                                            cx.stop_propagation();
                                                            this.close_tab(id, cx);
                                                        }),
                                                    )
                                                    .child(svg_icon(ICON_X, 12.0, fg)),
                                            ),
                                    )
                                    .child(self.render_tab_progress_bar(tab.is_loading, ping_pong))
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(6.0))
                            .py(px(6.0))
                            .border_t_1()
                            .border_color(p.border)
                            .child(self.icon_btn("v_new_tab", ICON_PLUS, false, cx, |this, cx| {
                                this.open_new_tab(None, true, cx);
                            }))
                            .child(self.icon_btn(
                                "v_chev",
                                ICON_CHEVRON_DOWN,
                                self.tabs_menu_open,
                                cx,
                                |this, cx| {
                                    this.tabs_menu_open = !this.tabs_menu_open;
                                    this.hamburger_open = false;
                                    this.addr_ctx_menu = None;
                                    this.sync_overlay_visibility();
                                    cx.notify();
                                },
                            ))
                            .child(self.icon_btn(
                                "v_settings",
                                ICON_SETTINGS,
                                false,
                                cx,
                                |this, cx| {
                                    this.open_settings_tab(cx);
                                },
                            )),
                    ),
            )
            .child(
                div()
                    .id("vert_rail_splitter")
                    .w(px(SPLITTER_W))
                    .h_full()
                    .bg(if self.dragging_splitter {
                        p.accent
                    } else {
                        p.border
                    })
                    .cursor_col_resize()
                    .hover(move |s| s.bg(p.accent))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _w, cx| {
                            this.dragging_splitter = true;
                            cx.notify();
                        }),
                    ),
            )
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let settings_active = self.is_settings_active();
        let active = self.active_tab();
        let can_back = !settings_active && active.map(|t| t.can_go_back).unwrap_or(false);
        let can_fwd = !settings_active && active.map(|t| t.can_go_forward).unwrap_or(false);
        let is_loading = !settings_active && active.map(|t| t.is_loading).unwrap_or(false);
        let cur_url = active.map(|t| t.url.as_str()).unwrap_or("");
        let is_bm = !settings_active && BookmarksService::is_bookmarked(&self.bookmarks, cur_url);
        let cur_zoom = active.map(|t| t.zoom).unwrap_or(1.0);
        let show_zoom_badge = !settings_active && (cur_zoom - 1.0).abs() > 0.005;
        let zoom_label = format!("{}%", (cur_zoom * 100.0).round() as i32);

        let d = self.density();
        div()
            .flex()
            .items_center()
            .gap(px(d.toolbar_gap))
            .w_full()
            .h(px(d.toolbar_h))
            .px(px(d.toolbar_px))
            .pt(px(2.0))
            .bg(p.toolbar_bg)
            .border_b_1()
            .border_color(p.border)
            .child(self.nav_btn("nav_back", ICON_ARROW_LEFT, can_back, cx, |this, _cx| {
                if let (Some(id), Some(wv)) = (this.active_tab_id, &this.webview) {
                    wv.go_back(id);
                }
            }))
            .child(self.nav_btn("nav_fwd", ICON_ARROW_RIGHT, can_fwd, cx, |this, _cx| {
                if let (Some(id), Some(wv)) = (this.active_tab_id, &this.webview) {
                    wv.go_forward(id);
                }
            }))
            .child(self.nav_btn(
                "nav_reload",
                if is_loading { ICON_X } else { ICON_ROTATE_CW },
                !settings_active,
                cx,
                move |this, _cx| {
                    if let (Some(id), Some(wv)) = (this.active_tab_id, &this.webview) {
                        if is_loading {
                            wv.stop(id);
                        } else {
                            wv.reload(id);
                        }
                    }
                },
            ))
            .child(self.nav_btn("nav_home", ICON_HOME, true, cx, |this, cx| {
                let home = this.settings.home_page.clone();
                this.navigate_from_bar(&home, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .mx(px(d.toolbar_gap))
                    .flex()
                    .items_center()
                    .child(self.address_input.clone()),
            )
            .when(show_zoom_badge, |this| {
                this.child(
                    div()
                        .id("nav_zoom_badge")
                        .px(px(6.0))
                        .h(px(d.toolbar_btn - 4.0))
                        .rounded(px(4.0))
                        .bg(p.tab_active_bg)
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .text_color(p.chrome_fg)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.title_hover))
                        .on_click(cx.listener(|this, _, _w, cx| {
                            this.reset_zoom(cx);
                        }))
                        .child(zoom_label),
                )
            })
            .child(
                self.nav_btn("nav_go", ICON_CORNER_DOWN_LEFT, true, cx, |this, cx| {
                    let raw = this.address_input.read(cx).value().to_string();
                    this.close_addr_suggestions();
                    this.navigate_from_bar(&raw, cx);
                }),
            )
            .when(crate::core::downloads::aggregate_progress(&self.downloads).0 > 0, |this| {
                let (count, frac) = crate::core::downloads::aggregate_progress(&self.downloads);
                this.child(
                    div()
                        .id("nav_downloads")
                        .relative()
                        .h(px(d.toolbar_btn))
                        .px(px(6.0))
                        .rounded(px(5.0))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.title_hover))
                        .on_click(cx.listener(|this, _, _w, cx| {
                            this.open_downloads_page(cx);
                        }))
                        .child(svg_icon(ICON_DOWNLOAD, d.toolbar_icon - 0.5, p.chrome_fg))
                        .when(count > 1, |s| {
                            s.child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.muted_fg)
                                    .child(count.to_string()),
                            )
                        })
                        .child(
                            div()
                                .absolute()
                                .left(px(5.0))
                                .right(px(5.0))
                                .bottom(px(2.0))
                                .h(px(2.0))
                                .rounded(px(1.0))
                                .bg(p.border)
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(frac.unwrap_or(0.15)))
                                        .bg(p.accent),
                                ),
                        ),
                )
            })
            .child(
                div()
                    .id("nav_star")
                    .w(px(d.toolbar_btn))
                    .h(px(d.toolbar_btn))
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.title_hover))
                    .on_click(cx.listener(|this, _, _w, cx| {
                        this.toggle_bookmark_current(cx);
                    }))
                    .child(svg_icon(
                        if is_bm { ICON_STAR_FILLED } else { ICON_STAR },
                        d.toolbar_icon - 0.5,
                        if is_bm { p.accent } else { p.chrome_fg },
                    )),
            )
            .when(!self.settings.tabs_enabled, |this| {
                this.child(self.icon_btn(
                    "single_win_gear",
                    ICON_SETTINGS,
                    false,
                    cx,
                    |this, cx| {
                        this.open_settings_tab(cx);
                    },
                ))
            })
    }

    fn render_bookmarks_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .w_full()
            .h(px(self.density().bookmarks_h))
            .px(px(8.0))
            .bg(p.toolbar_bg)
            .border_b_1()
            .border_color(p.border)
            .overflow_hidden()
            .children(self.bookmarks.iter().enumerate().map(|(i, bm)| {
                let url = bm.url.clone();
                let fav_img = self
                    .bookmark_favicons
                    .get(&bm.url.to_ascii_lowercase())
                    .cloned();
                div()
                    .id(SharedString::from(format!("bm_{i}")))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .max_w(px(160.0))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .text_size(px(11.5))
                    .text_color(p.chrome_fg)
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.title_hover))
                    .on_click(cx.listener(move |this, _, _w, cx| {
                        this.navigate_from_bar(&url, cx);
                    }))
                    .child(if let Some(img) = fav_img {
                        gpui::img(img)
                            .w(px(14.0))
                            .h(px(14.0))
                            .rounded(px(2.0))
                            .flex_shrink_0()
                            .into_any_element()
                    } else {
                        svg_icon(ICON_GLOBE, 13.0, p.accent).into_any_element()
                    })
                    .child(div().truncate().child(bm.title.clone()))
            }))
    }

    fn render_tabs_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        div()
            .id("tabs_menu_popup")
            .absolute()
            .top(px(self.density().titlebar_h + self.density().tabstrip_h + TAB_ACCENT_LINE_H + 2.0))
            .right(px(8.0))
            .w(px(280.0))
            .max_h(px(420.0))
            .bg(p.panel_bg)
            .border_1()
            .border_color(p.border)
            .rounded(px(8.0))
            .shadow_lg()
            .p(px(8.0))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .overflow_y_scroll()
            .child(
                div()
                    .px(px(6.0))
                    .py(px(3.0))
                    .text_size(px(10.5))
                    .text_color(p.muted_fg)
                    .child(format!("OPEN TABS ({})", self.tabs.len())),
            )
            .children(self.tabs.iter().map(|tab| {
                let id = tab.id;
                let active = self.active_tab_id == Some(id);
                let fg = if active { p.tab_selected_fg } else { p.chrome_fg };
                let icon_path = if tab.is_settings {
                    ICON_SETTINGS
                } else {
                    ICON_GLOBE
                };
                div()
                    .id(SharedString::from(format!("m_tab_{id}")))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(5.0))
                    .bg(if active { p.accent } else { rgba(0x00000000) })
                    .text_color(fg)
                    .text_size(px(12.0))
                    .cursor_pointer()
                    .hover(move |s| if active { s } else { s.bg(p.title_hover) })
                    .on_click(cx.listener(move |this, _, _w, cx| {
                        this.activate_tab(id, cx);
                    }))
                    .child(svg_icon(icon_path, 14.0, fg))
                    .child(div().flex_1().truncate().child(tab.title.clone()))
                    .child(
                        div()
                            .id(SharedString::from(format!("m_tab_x_{id}")))
                            .w(px(18.0))
                            .h(px(18.0))
                            .rounded(px(3.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(rgba(0x00000028)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _w, cx| {
                                    cx.stop_propagation();
                                    this.close_tab(id, cx);
                                }),
                            )
                            .child(svg_icon(ICON_X, 13.0, fg)),
                    )
            }))
            .when(!self.closed_tabs.is_empty(), |this| {
                this.child(div().h(px(1.0)).my(px(4.0)).bg(p.border))
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(3.0))
                            .text_size(px(10.5))
                            .text_color(p.muted_fg)
                            .child("RECENTLY CLOSED"),
                    )
                    .children(self.closed_tabs.iter().enumerate().map(|(i, ct)| {
                        div()
                            .id(SharedString::from(format!("closed_{i}")))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(5.0))
                            .text_size(px(12.0))
                            .text_color(p.chrome_fg)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.title_hover))
                            .on_click(cx.listener(move |this, _, _w, cx| {
                                this.reopen_closed_tab(i, cx);
                            }))
                            .child(svg_icon(ICON_GLOBE, 14.0, p.muted_fg))
                            .child(div().truncate().child(ct.title.clone()))
                    }))
            })
    }

    fn render_hamburger_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let host = normalize_host(&self.last_browsed_host);

        div()
            .absolute()
            .top(px(self.density().titlebar_h + 2.0))
            .right(px(8.0))
            .w(px(300.0))
            .bg(p.panel_bg)
            .border_1()
            .border_color(p.border)
            .rounded(px(8.0))
            .shadow_lg()
            .p(px(10.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(self.hamburger_address_input.clone())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .child(self.nav_btn("hm_back", ICON_ARROW_LEFT, true, cx, |this, _cx| {
                        if let (Some(id), Some(wv)) = (this.active_tab_id, &this.webview) {
                            wv.go_back(id);
                        }
                    }))
                    .child(self.nav_btn("hm_fwd", ICON_ARROW_RIGHT, true, cx, |this, _cx| {
                        if let (Some(id), Some(wv)) = (this.active_tab_id, &this.webview) {
                            wv.go_forward(id);
                        }
                    }))
                    .child(self.nav_btn("hm_rel", ICON_ROTATE_CW, true, cx, |this, _cx| {
                        if let (Some(id), Some(wv)) = (this.active_tab_id, &this.webview) {
                            wv.reload(id);
                        }
                    }))
                    .child(self.nav_btn("hm_home", ICON_HOME, true, cx, |this, cx| {
                        let home = this.settings.home_page.clone();
                        this.hamburger_open = false;
                        this.navigate_from_bar(&home, cx);
                    })),
            )
            .when(!host.is_empty(), |this| {
                let h_def = host.clone();
                let h_off = host.clone();
                this.child(div().h(px(1.0)).bg(p.border))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(p.muted_fg)
                            .child(format!("Font for {host}")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(4.0))
                            .child(self.menu_chip("hm_f_def", "Default", cx, move |this, cx| {
                                this.set_site_font_rule(&h_def, None, cx);
                            }))
                            .child(self.menu_chip("hm_f_off", "Off", cx, move |this, cx| {
                                this.set_site_font_rule(&h_off, Some("Off"), cx);
                            }))
                            .children({
                                let mut chips = Vec::new();
                                for &(name, _) in BUNDLED_FONTS {
                                    let h = host.clone();
                                    chips.push(self.menu_chip(
                                        format!("hm_f_{name}"),
                                        name,
                                        cx,
                                        move |this, cx| {
                                            this.set_site_font_rule(&h, Some(name), cx);
                                        },
                                    ));
                                }
                                chips
                            }),
                    )
            })
            .child(div().h(px(1.0)).bg(p.border))
            .child(self.menu_row("hm_newtab", "New tab", cx, |this, cx| {
                this.open_new_tab(None, true, cx);
            }))
            .child(self.menu_row("hm_bm", "Bookmark this page", cx, |this, cx| {
                this.hamburger_open = false;
                this.sync_overlay_visibility();
                this.toggle_bookmark_current(cx);
            }))
            .child(self.menu_row("hm_palette", "Command palette (Ctrl+Shift+P)", cx, |this, cx| {
                this.hamburger_open = false;
                this.open_command_palette(cx);
            }))
            .child(self.menu_row("hm_find", "Find in page (Ctrl+F)", cx, |this, cx| {
                this.hamburger_open = false;
                this.sync_overlay_visibility();
                this.open_find_bar(cx);
            }))
            .child(self.menu_row("hm_screenshot", "Save screenshot", cx, |this, cx| {
                this.save_screenshot_current(cx);
            }))
            .child(self.menu_row("hm_pdf", "Save page as PDF", cx, |this, cx| {
                this.save_pdf_current(cx);
            }))
            .child(self.menu_row("hm_devtools", "Developer tools (F12)", cx, |this, cx| {
                this.hamburger_open = false;
                this.sync_overlay_visibility();
                this.open_devtools_current();
                cx.notify();
            }))
            .child(self.menu_row("hm_downloads", "Downloads (Ctrl+J)", cx, |this, cx| {
                this.hamburger_open = false;
                this.sync_overlay_visibility();
                this.open_downloads_page(cx);
            }))
            .child(self.menu_row("hm_settings", "Settings", cx, |this, cx| {
                this.open_settings_tab(cx);
            }))
    }

    fn render_addr_context_menu(&self, x: f32, y: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(150.0))
            .bg(p.panel_bg)
            .border_1()
            .border_color(p.border)
            .rounded(px(6.0))
            .shadow_lg()
            .p(px(4.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(self.menu_row("ctx_cut", "Cut", cx, |this, cx| {
                this.address_input.update(cx, |ti, cx| ti.cut(cx));
                this.addr_ctx_menu = None;
                this.sync_overlay_visibility();
                cx.notify();
            }))
            .child(self.menu_row("ctx_copy", "Copy", cx, |this, cx| {
                this.address_input.update(cx, |ti, cx| ti.copy(cx));
                this.addr_ctx_menu = None;
                this.sync_overlay_visibility();
                cx.notify();
            }))
            .child(self.menu_row("ctx_paste", "Paste", cx, |this, cx| {
                this.address_input.update(cx, |ti, cx| {
                    ti.paste(cx);
                });
                this.addr_ctx_menu = None;
                this.sync_overlay_visibility();
                cx.notify();
            }))
            .child(self.menu_row("ctx_pastego", "Paste & Go", cx, |this, cx| {
                let val = this.address_input.update(cx, |ti, cx| ti.paste(cx));
                this.addr_ctx_menu = None;
                this.sync_overlay_visibility();
                this.navigate_from_bar(&val, cx);
            }))
            .child(div().h(px(1.0)).my(px(2.0)).bg(p.border))
            .child(self.menu_row("ctx_selall", "Select All", cx, |this, cx| {
                this.address_input.update(cx, |ti, cx| ti.select_all(cx));
                this.addr_ctx_menu = None;
                this.sync_overlay_visibility();
                cx.notify();
            }))
    }

    fn icon_btn(
        &self,
        id: &'static str,
        icon_path: &'static str,
        active: bool,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let p = self.palette;
        let fg = if active { p.tab_selected_fg } else { p.chrome_fg };
        div()
            .id(id)
            .w(px(self.density().tabstrip_btn))
            .h(px(self.density().tabstrip_btn))
            .rounded(px(4.5))
            .flex()
            .items_center()
            .justify_center()
            .bg(if active { p.accent } else { rgba(0x00000000) })
            .cursor_pointer()
            .hover(move |s| if active { s } else { s.bg(p.title_hover) })
            .on_click(cx.listener(move |this, _, _w, cx| on_click(this, cx)))
            .child(svg_icon(icon_path, self.density().tabstrip_icon, fg))
    }

    fn nav_btn(
        &self,
        id: &'static str,
        icon_path: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let p = self.palette;
        let fg = if enabled { p.chrome_fg } else { p.muted_fg };
        let d = self.density();
        div()
            .id(id)
            .w(px(d.toolbar_btn))
            .h(px(d.toolbar_btn))
            .rounded(px(5.0))
            .flex()
            .items_center()
            .justify_center()
            .when(enabled, |this| {
                this.cursor_pointer()
                    .hover(move |s| s.bg(p.title_hover))
                    .on_click(cx.listener(move |this, _, _w, cx| on_click(this, cx)))
            })
            .child(svg_icon(icon_path, d.toolbar_icon, fg))
    }

    fn menu_row(
        &self,
        id: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let p = self.palette;
        div()
            .id(id)
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(4.0))
            .text_size(px(12.0))
            .text_color(p.chrome_fg)
            .cursor_pointer()
            .hover(move |s| s.bg(p.title_hover))
            .on_click(cx.listener(move |this, _, _w, cx| on_click(this, cx)))
            .child(label)
    }

    fn menu_chip(
        &self,
        id: impl Into<SharedString>,
        label: &'static str,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui::AnyElement {
        let p = self.palette;
        div()
            .id(id.into())
            .px(px(7.0))
            .py(px(3.0))
            .rounded(px(4.0))
            .bg(p.field_bg)
            .border_1()
            .border_color(p.border)
            .text_size(px(11.0))
            .text_color(p.chrome_fg)
            .cursor_pointer()
            .hover(move |s| s.bg(p.title_hover))
            .on_click(cx.listener(move |this, _, _w, cx| on_click(this, cx)))
            .child(label)
            .into_any_element()
    }
}

impl Focusable for BrowserView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for BrowserView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_webview_bounds(window);
        if self.pending_focus_address_bar {
            self.pending_focus_address_bar = false;
            win32::focus_window_hwnd(window);
            if self.settings.show_toolbar {
                self.address_input
                    .update(cx, |ti, cx| ti.focus_and_select_all(window, cx));
            } else {
                self.hamburger_address_input
                    .update(cx, |ti, cx| ti.focus_and_select_all(window, cx));
            }
        } else if self.pending_focus_find_bar {
            self.pending_focus_find_bar = false;
            win32::focus_window_hwnd(window);
            self.find_input
                .update(cx, |ti, cx| ti.focus_and_select_all(window, cx));
        } else if self.pending_focus_palette && self.command_palette_open {
            self.pending_focus_palette = false;
            win32::focus_window_hwnd(window);
            self.palette_input
                .update(cx, |ti, cx| ti.focus_and_select_all(window, cx));
        } else if self.pending_focus_window {
            self.pending_focus_window = false;
            win32::focus_window_hwnd(window);
            window.focus(&self.focus_handle, cx);
        }
        let p = self.palette;
        let settings_active = self.is_settings_active();
        let show_horiz_tabs =
            self.settings.tabs_enabled && self.settings.tab_layout_enum() == TabLayout::Horizontal;
        let show_vert_tabs =
            self.settings.tabs_enabled && self.settings.tab_layout_enum() == TabLayout::Vertical;
        let show_bookmarks =
            self.settings.show_bookmarks_bar && !settings_active && !self.bookmarks.is_empty();
        let has_overlay = self.tabs_menu_open
            || self.hamburger_open
            || self.addr_ctx_menu.is_some()
            || self.addr_suggestions_open
            || self.command_palette_open;

        div()
            .id("browser_root")
            .track_focus(&self.focus_handle)
            .key_context("Browser")
            .on_action(cx.listener(|this, _: &ReloadPage, _w, _cx| {
                if !this.is_settings_active() {
                    if let (Some(id), Some(wv)) = (this.active_tab_id, &this.webview) {
                        wv.reload(id);
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &FocusAddressBar, window, cx| {
                if this.settings.show_toolbar {
                    this.address_input
                        .update(cx, |ti, cx| ti.focus_and_select_all(window, cx));
                } else {
                    this.hamburger_open = true;
                    this.sync_overlay_visibility();
                    this.hamburger_address_input
                        .update(cx, |ti, cx| ti.focus_and_select_all(window, cx));
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &ReopenClosedTab, _w, cx| {
                this.reopen_closed_tab(0, cx);
            }))
            .on_action(cx.listener(|this, _: &NewTab, _w, cx| {
                if this.settings.tabs_enabled {
                    this.open_new_tab(None, true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CloseTab, _w, cx| {
                if let Some(id) = this.active_tab_id {
                    this.close_tab(id, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenFindBar, _w, cx| {
                this.open_find_bar(cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, _w, cx| {
                this.step_zoom_in(cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, _w, cx| {
                this.step_zoom_out(cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomReset, _w, cx| {
                this.reset_zoom(cx);
            }))
            .on_action(cx.listener(|this, _: &OpenDevTools, _w, _cx| {
                this.open_devtools_current();
            }))
            .on_action(cx.listener(|this, _: &OpenCommandPalette, _w, cx| {
                this.toggle_command_palette(cx);
            }))
            .on_action(cx.listener(|this, _: &OpenDownloads, _w, cx| {
                this.open_downloads_page(cx);
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                if this.dragging_splitter {
                    this.settings.tab_rail_width =
                        clamp_rail_width(f32::from(ev.position.x) as f64);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _w, cx| {
                    if this.dragging_splitter {
                        this.dragging_splitter = false;
                        this.settings_svc.save(&this.settings);
                        cx.notify();
                    }
                }),
            )
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(p.window_bg)
            .font_family(SharedString::from(self.settings.ui_font.clone()))
            .when(!self.is_embedded(), |this| {
                this.child(self.render_titlebar(window, cx))
            })
            .when(show_horiz_tabs, |this| {
                this.child(self.render_horizontal_tabs(window, cx))
            })
            .child(
                div()
                    .flex_1()
                    .flex()
                    .w_full()
                    .overflow_hidden()
                    .when(show_vert_tabs, |this| {
                        this.child(self.render_vertical_rail(cx))
                    })
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .h_full()
                            .overflow_hidden()
                            .when(self.settings.show_toolbar, |this| {
                                this.child(self.render_toolbar(cx))
                            })
                            .when(show_bookmarks, |this| {
                                this.child(self.render_bookmarks_bar(cx))
                            })
                            .when(self.find_bar_open && !settings_active, |this| {
                                this.child(self.render_find_bar(cx))
                            })
                            .when(self.should_show_update_banner(), |this| {
                                this.child(self.render_update_banner(cx))
                            })
                            .when_some(
                                if !settings_active {
                                    self.action_notice.as_ref().map(|(m, _)| m.clone())
                                } else {
                                    None
                                },
                                |this, msg| this.child(self.render_action_notice(&msg, cx)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .w_full()
                                    .bg(p.window_bg)
                                    .overflow_hidden()
                                    .when(settings_active, |this| {
                                        this.child(render_settings_page(self, cx))
                                    }),
                            ),
                    ),
            )
            .when(has_overlay, |this| {
                this.child(
                    div()
                        .id("overlay_backdrop")
                        .absolute()
                        .inset_0()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _w, cx| {
                                this.tabs_menu_open = false;
                                this.hamburger_open = false;
                                this.addr_ctx_menu = None;
                                this.addr_suggestions_open = false;
                                if this.command_palette_open {
                                    this.command_palette_open = false;
                                    this.pending_focus_palette = false;
                                    this.palette_entries.clear();
                                    this.palette_results.clear();
                                }
                                this.sync_overlay_visibility();
                                cx.notify();
                            }),
                        ),
                )
            })
            .when(self.tabs_menu_open, |this| {
                this.child(self.render_tabs_menu(cx))
            })
            .when(self.hamburger_open, |this| {
                this.child(self.render_hamburger_menu(cx))
            })
            .when_some(self.addr_ctx_menu, |this, (x, y)| {
                this.child(self.render_addr_context_menu(x, y, cx))
            })
            .when(self.addr_suggestions_open, |this| {
                this.child(self.render_addr_suggestions(cx))
            })
            .when(self.command_palette_open, |this| {
                this.child(self.render_command_palette(window, cx))
            })
    }
}

impl Drop for BrowserView {
    fn drop(&mut self) {
        self.save_session();
    }
}
