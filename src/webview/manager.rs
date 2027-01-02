use crate::core::models::{AppSettings, DownloadState};
use crate::core::proxy::{build_proxy_argument, HttpFlowProxyConfig};
use crate::core::storage::StoragePaths;
use crate::core::url_helper::extract_host;
use crate::core::web_fonts::{apply_css_script, build_css, resolve_font};
use crate::platform::{dpapi, win32};
use crate::webview::{http_flow_proxy, pull_to_refresh};
use crossbeam_channel::Sender;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2Controller,
    ICoreWebView2Deferral, ICoreWebView2DownloadOperation, ICoreWebView2Environment,
    ICoreWebView2Environment15, ICoreWebView2Environment2, ICoreWebView2Environment9,
    ICoreWebView2Find, ICoreWebView2Settings2, ICoreWebView2WebResourceRequestedEventArgs,
    ICoreWebView2_10, ICoreWebView2_11, ICoreWebView2_15, ICoreWebView2_2, ICoreWebView2_28,
    ICoreWebView2_3, ICoreWebView2_4, ICoreWebView2_7,
    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX,
    COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE, COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT,
    COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED,
    COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
    COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
};
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler,
    AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    BasicAuthenticationRequestedEventHandler, BytesReceivedChangedEventHandler,
    CallDevToolsProtocolMethodCompletedHandler, CapturePreviewCompletedHandler,
    ContextMenuRequestedEventHandler,
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, CustomItemSelectedEventHandler,
    DocumentTitleChangedEventHandler, DownloadStartingEventHandler, ExecuteScriptCompletedHandler,
    FaviconChangedEventHandler, FindActiveMatchIndexChangedEventHandler,
    FindMatchCountChangedEventHandler, FindStartCompletedHandler, GetCookiesCompletedHandler,
    GetFaviconCompletedHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, SourceChangedEventHandler, StateChangedEventHandler,
    PrintToPdfCompletedHandler, WebResourceRequestedEventHandler, WindowCloseRequestedEventHandler,
    ZoomFactorChangedEventHandler,
};
use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Shell::SHCreateMemStream;

pub const MOBILE_USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Mobile Safari/537.36";

#[derive(Debug, Clone)]
pub enum WebViewEvent {
    EnvironmentReady,
    TabReady {
        tab_id: u64,
    },
    TitleChanged {
        tab_id: u64,
        title: String,
    },
    UrlChanged {
        tab_id: u64,
        url: String,
        can_go_back: bool,
        can_go_forward: bool,
    },
    NavigationStarting {
        tab_id: u64,
        url: String,
    },
    NavigationCompleted {
        tab_id: u64,
        url: String,
        can_go_back: bool,
        can_go_forward: bool,
        is_success: bool,
        was_canceled: bool,
    },
    FaviconChanged {
        tab_id: u64,
        favicon_uri: String,
    },
    FaviconBytes {
        tab_id: u64,
        png_bytes: Vec<u8>,
    },
    NewTabRequested {
        url: String,
        background: bool,
    },
    DownloadStarted {
        id: u64,
        uri: String,
        result_path: String,
        total_bytes: i64,
    },
    DownloadUpdated {
        id: u64,
        bytes_received: i64,
        total_bytes: i64,
        state: DownloadState,
        can_resume: bool,
        result_path: String,
    },
    ProxyStatus(String),
    ProxyResponseReady {
        req_id: u64,
        result: Result<http_flow_proxy::ForwardedResponse, String>,
    },
    ProxyDocFailed {
        tab_id: u64,
        url: String,
    },
    Shortcut(WebViewShortcut),
    FindResult {
        tab_id: u64,
        active_match: i32,
        match_count: i32,
    },
    ZoomFactorChanged {
        tab_id: u64,
        zoom: f64,
    },
    ActionNotice(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebViewShortcut {
    FocusAddressBar,
    Reload,
    NewTab,
    CloseTab,
    ReopenClosedTab,
    FindInPage,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    DevTools,
    CommandPalette,
    Downloads,
}

thread_local! {
    /// Live download operations keyed by download id (UI thread only).
    static DOWNLOAD_OPS: RefCell<HashMap<u64, ICoreWebView2DownloadOperation>> =
        RefCell::new(HashMap::new());
}

fn read_download_state(
    op: &ICoreWebView2DownloadOperation,
) -> (i64, i64, DownloadState, bool, String) {
    let mut recv = 0i64;
    let mut tot = 0i64;
    let _ = unsafe { op.BytesReceived(&mut recv) };
    let _ = unsafe { op.TotalBytesToReceive(&mut tot) };
    let mut st = COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED;
    let _ = unsafe { op.State(&mut st) };
    let mut can = windows::core::BOOL(0);
    let _ = unsafe { op.CanResume(&mut can) };
    let mut path_pw = PWSTR::null();
    let path = if unsafe { op.ResultFilePath(&mut path_pw) }.is_ok() {
        take_pwstr(path_pw)
    } else {
        String::new()
    };
    let mapped = if st == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
        DownloadState::Completed
    } else if st == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
        let mut reason = Default::default();
        let _ = unsafe { op.InterruptReason(&mut reason) };
        if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED {
            DownloadState::Paused
        } else if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED {
            DownloadState::Cancelled
        } else {
            DownloadState::Interrupted
        }
    } else {
        DownloadState::InProgress
    };
    (recv, tot, mapped, can.as_bool(), path)
}

fn send_download_update(tx: &Sender<WebViewEvent>, id: u64, op: &ICoreWebView2DownloadOperation) {
    let (recv, tot, state, can_resume, result_path) = read_download_state(op);
    let _ = tx.send(WebViewEvent::DownloadUpdated {
        id,
        bytes_received: recv,
        total_bytes: tot,
        state,
        can_resume,
        result_path,
    });
}

/// Picks a non-existing path in `folder` based on the suggested file name.
fn unique_download_path(folder: &std::path::Path, suggested: &str) -> std::path::PathBuf {
    let name = std::path::Path::new(suggested)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "download".to_string());
    let candidate = folder.join(&name);
    if !candidate.exists() {
        return candidate;
    }
    let p = std::path::Path::new(&name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| name.clone());
    let ext = p.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    for i in 1..1000 {
        let c = folder.join(format!("{stem} ({i}){ext}"));
        if !c.exists() {
            return c;
        }
    }
    candidate
}

/// Effective download folder from settings, defaulting to the user's Downloads folder.
pub fn effective_download_folder(settings: &AppSettings) -> std::path::PathBuf {
    let custom = settings.download_folder.trim();
    if !custom.is_empty() {
        return std::path::PathBuf::from(custom);
    }
    dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

#[derive(Clone)]
struct ProxyAuthState {
    enabled: bool,
    username: String,
    password: String,
}

struct TabWebView {
    controller: ICoreWebView2Controller,
    core: ICoreWebView2,
    find: Option<ICoreWebView2Find>,
    default_ua: Option<String>,
    pending_url: String,
    mobile_view: bool,
    zoom: f64,
    last_find_term: String,
}

struct PendingTab {
    url: String,
    visible: bool,
}

struct PendingProxyReq {
    tab_id: u64,
    uri: String,
    is_doc: bool,
    tx: Sender<WebViewEvent>,
    args: ICoreWebView2WebResourceRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
    env: ICoreWebView2Environment,
    core: Option<ICoreWebView2>,
}

pub struct WebViewManager {
    parent_hwnd: HWND,
    paths: StoragePaths,
    tx: Sender<WebViewEvent>,
    env: Rc<Mutex<Option<ICoreWebView2Environment>>>,
    tabs: Rc<Mutex<HashMap<u64, TabWebView>>>,
    pending_tabs: Rc<Mutex<HashMap<u64, PendingTab>>>,
    active_tab_id: Rc<Mutex<Option<u64>>>,
    overlay_hidden: Rc<Mutex<bool>>,
    last_bounds: Rc<Mutex<RECT>>,
    settings: Rc<Mutex<AppSettings>>,
    proxy_auth: Arc<Mutex<ProxyAuthState>>,
    next_download_id: Arc<Mutex<u64>>,
    pending_proxy_reqs: Rc<Mutex<HashMap<u64, PendingProxyReq>>>,
    next_proxy_req_id: Arc<Mutex<u64>>,
}

impl WebViewManager {
    pub fn new(
        parent_hwnd: HWND,
        paths: StoragePaths,
        settings: AppSettings,
        tx: Sender<WebViewEvent>,
    ) -> Self {
        let proxy_auth = Arc::new(Mutex::new(ProxyAuthState {
            enabled: settings.proxy.enabled,
            username: settings.proxy.username.clone(),
            password: dpapi::unprotect(&settings.proxy.password_protected),
        }));
        http_flow_proxy::set_config(HttpFlowProxyConfig::from_settings(&settings.proxy));

        let mgr = Self {
            parent_hwnd,
            paths,
            tx,
            env: Rc::new(Mutex::new(None)),
            tabs: Rc::new(Mutex::new(HashMap::new())),
            pending_tabs: Rc::new(Mutex::new(HashMap::new())),
            active_tab_id: Rc::new(Mutex::new(None)),
            overlay_hidden: Rc::new(Mutex::new(false)),
            last_bounds: Rc::new(Mutex::new(RECT {
                left: 0,
                top: 100,
                right: 1200,
                bottom: 800,
            })),
            settings: Rc::new(Mutex::new(settings)),
            proxy_auth,
            next_download_id: Arc::new(Mutex::new(1)),
            pending_proxy_reqs: Rc::new(Mutex::new(HashMap::new())),
            next_proxy_req_id: Arc::new(Mutex::new(1)),
        };
        mgr.create_environment();
        mgr
    }

    fn create_environment(&self) {
        let _ = std::fs::create_dir_all(&self.paths.webview_profile_dir);
        let user_data = HSTRING::from(self.paths.webview_profile_dir.as_os_str());
        let proxy_arg = {
            let s = self.settings.lock();
            build_proxy_argument(&s.proxy)
        };

        let env_slot = self.env.clone();
        let pending = self.pending_tabs.clone();
        let tabs = self.tabs.clone();
        let active_tab = self.active_tab_id.clone();
        let overlay_hidden = self.overlay_hidden.clone();
        let last_bounds = self.last_bounds.clone();
        let settings_rc = self.settings.clone();
        let proxy_auth = self.proxy_auth.clone();
        let next_dl_id = self.next_download_id.clone();
        let pending_proxy_reqs = self.pending_proxy_reqs.clone();
        let next_proxy_req_id = self.next_proxy_req_id.clone();
        let tx = self.tx.clone();
        let parent_hwnd = self.parent_hwnd;
        let fonts_dir = self.paths.fonts_dir.clone();

        let opts = CoreWebView2EnvironmentOptions::default();
        if !proxy_arg.is_empty() {
            unsafe { opts.set_additional_browser_arguments(proxy_arg); }
        }

        let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |result, environment| {
                if result.is_ok() {
                    if let Some(env) = environment {
                        *env_slot.lock() = Some(env.clone());
                        let _ = tx.send(WebViewEvent::EnvironmentReady);

                        let queued: Vec<(u64, PendingTab)> = pending.lock().drain().collect();
                        for (tab_id, ptab) in queued {
                            Self::spawn_controller(
                                env.clone(),
                                parent_hwnd,
                                tab_id,
                                ptab.url,
                                ptab.visible,
                                tabs.clone(),
                                active_tab.clone(),
                                overlay_hidden.clone(),
                                last_bounds.clone(),
                                settings_rc.clone(),
                                proxy_auth.clone(),
                                next_dl_id.clone(),
                                pending_proxy_reqs.clone(),
                                next_proxy_req_id.clone(),
                                fonts_dir.clone(),
                                tx.clone(),
                            );
                        }
                    }
                }
                Ok(())
            },
        ));

        let bundled_runtime_h: Option<HSTRING> = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .and_then(|d| find_bundled_webview2_runtime(&d))
            .map(|dir| HSTRING::from(dir.to_string_lossy().as_ref()));
        let browser_exec_folder = bundled_runtime_h
            .as_ref()
            .map(|h| PCWSTR(h.as_ptr()))
            .unwrap_or(PCWSTR::null());

        unsafe {
            let _ = CreateCoreWebView2EnvironmentWithOptions(
                browser_exec_folder,
                PCWSTR(user_data.as_ptr()),
                &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2EnvironmentOptions::from(opts),
                &handler,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_controller(
        env: ICoreWebView2Environment,
        parent_hwnd: HWND,
        tab_id: u64,
        initial_url: String,
        visible: bool,
        tabs: Rc<Mutex<HashMap<u64, TabWebView>>>,
        active_tab: Rc<Mutex<Option<u64>>>,
        overlay_hidden: Rc<Mutex<bool>>,
        last_bounds: Rc<Mutex<RECT>>,
        settings_rc: Rc<Mutex<AppSettings>>,
        proxy_auth: Arc<Mutex<ProxyAuthState>>,
        next_dl_id: Arc<Mutex<u64>>,
        pending_proxy_reqs: Rc<Mutex<HashMap<u64, PendingProxyReq>>>,
        next_proxy_req_id: Arc<Mutex<u64>>,
        fonts_dir: std::path::PathBuf,
        tx: Sender<WebViewEvent>,
    ) {
        let env_for_cb = env.clone();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, controller| {
                if result.is_err() {
                    return Ok(());
                }
                let Some(controller) = controller else {
                    return Ok(());
                };
                let Ok(core) = (unsafe { controller.CoreWebView2() }) else {
                    return Ok(());
                };

                let bounds = *last_bounds.lock();
                let _ = unsafe { controller.SetBounds(bounds) };

                let should_show = visible
                    && !*overlay_hidden.lock()
                    && *active_tab.lock() == Some(tab_id);
                let _ = unsafe { controller.SetIsVisible(should_show) };

                let (zoom, mobile_view, ptr_enabled, web_font_settings) = {
                    let s = settings_rc.lock();
                    (
                        s.default_zoom.clamp(0.5, 2.0),
                        s.mobile_view,
                        s.pull_to_refresh,
                        s.web_font.clone(),
                    )
                };
                let _ = unsafe { controller.SetZoomFactor(zoom) };

                // Forward browser keyboard shortcuts when WebView2 holds Win32 keyboard focus
                {
                    let tx_key = tx.clone();
                    let mut token = 0i64;
                    let key_handler = AcceleratorKeyPressedEventHandler::create(Box::new(
                        move |_sender, args| {
                            let Some(args) = args else {
                                return Ok(());
                            };
                            let mut kind = Default::default();
                            if unsafe { args.KeyEventKind(&mut kind) }.is_err() {
                                return Ok(());
                            }
                            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                                && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                            {
                                return Ok(());
                            }
                            let mut vkey = 0u32;
                            if unsafe { args.VirtualKey(&mut vkey) }.is_err() {
                                return Ok(());
                            }
                            let ctrl = win32::is_ctrl_pressed();
                            let shift = win32::is_shift_pressed();
                            let shortcut = match (ctrl, shift, vkey) {
                                (false, false, 0x74) => Some(WebViewShortcut::Reload), // F5
                                (true, false, 0x4C) => Some(WebViewShortcut::FocusAddressBar), // Ctrl+L
                                (true, false, 0x54) => Some(WebViewShortcut::NewTab), // Ctrl+T
                                (true, true, 0x54) => Some(WebViewShortcut::ReopenClosedTab), // Ctrl+Shift+T
                                (true, false, 0x57) => Some(WebViewShortcut::CloseTab), // Ctrl+W
                                (true, false, 0x46) => Some(WebViewShortcut::FindInPage), // Ctrl+F
                                (true, _, 0xBB | 0x6B) => Some(WebViewShortcut::ZoomIn), // Ctrl+= / Ctrl++
                                (true, _, 0xBD | 0x6D) => Some(WebViewShortcut::ZoomOut), // Ctrl+-
                                (true, false, 0x30 | 0x60) => Some(WebViewShortcut::ZoomReset), // Ctrl+0
                                (false, false, 0x7B) => Some(WebViewShortcut::DevTools), // F12
                                (true, true, 0x49) => Some(WebViewShortcut::DevTools), // Ctrl+Shift+I
                                (true, true, 0x50) => Some(WebViewShortcut::CommandPalette), // Ctrl+Shift+P
                                (true, false, 0x4A) => Some(WebViewShortcut::Downloads), // Ctrl+J
                                _ => None,
                            };
                            if let Some(sc) = shortcut {
                                let _ = unsafe { args.SetHandled(true) };
                                let _ = tx_key.send(WebViewEvent::Shortcut(sc));
                            }
                            Ok(())
                        },
                    ));
                    let _ = unsafe { controller.add_AcceleratorKeyPressed(&key_handler, &mut token) };
                }

                // Virtual host mapping: https://fontara.local/ -> fonts_dir
                if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
                    let host_w = HSTRING::from("fontara.local");
                    let folder_w = HSTRING::from(fonts_dir.as_os_str());
                    let _ = unsafe {
                        core3.SetVirtualHostNameToFolderMapping(
                            PCWSTR(host_w.as_ptr()),
                            PCWSTR(folder_w.as_ptr()),
                            COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
                        )
                    };
                }

                // Inject PullToRefresh handler on every document
                let ptr_js = HSTRING::from(pull_to_refresh::HANDLER_SCRIPT);
                let noop_add = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(
                    Box::new(|_, _| Ok(())),
                );
                let _ = unsafe {
                    core.AddScriptToExecuteOnDocumentCreated(PCWSTR(ptr_js.as_ptr()), &noop_add)
                };

                // Inject HttpFlowProxy WebSocket shim when active
                let hf_cfg = http_flow_proxy::get_config();
                if hf_cfg.enabled {
                    let ws_js = HSTRING::from(hf_cfg.websocket_shim_script());
                    let noop_ws = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(
                        Box::new(|_, _| Ok(())),
                    );
                    let _ = unsafe {
                        core.AddScriptToExecuteOnDocumentCreated(PCWSTR(ws_js.as_ptr()), &noop_ws)
                    };
                }

                // Default User-Agent capture + mobile view setup
                let mut default_ua = None;
                if let Ok(core_settings) = unsafe { core.Settings() } {
                    if let Ok(settings2) = core_settings.cast::<ICoreWebView2Settings2>() {
                        let mut ua_pwstr = PWSTR::null();
                        if unsafe { settings2.UserAgent(&mut ua_pwstr) }.is_ok() {
                            default_ua = Some(take_pwstr(ua_pwstr));
                        }
                        if mobile_view {
                            let mua = HSTRING::from(MOBILE_USER_AGENT);
                            let _ = unsafe { settings2.SetUserAgent(PCWSTR(mua.as_ptr())) };
                        }
                    }
                }
                if mobile_view {
                    Self::apply_cdp_touch(&core, true);
                }

                // Wire events
                Self::wire_core_events(
                    tab_id,
                    &core,
                    env_for_cb.clone(),
                    settings_rc.clone(),
                    proxy_auth.clone(),
                    next_dl_id.clone(),
                    pending_proxy_reqs.clone(),
                    next_proxy_req_id.clone(),
                    tx.clone(),
                );

                // Navigate to initial URL
                let nav_url = if initial_url.is_empty() {
                    "about:blank".to_string()
                } else {
                    initial_url.clone()
                };
                let url_w = HSTRING::from(nav_url.as_str());
                let _ = unsafe { core.Navigate(PCWSTR(url_w.as_ptr())) };

                // Apply initial pull-to-refresh flag & font CSS
                let _ = ptr_enabled;
                let _ = web_font_settings;

                // Observe zoom factor changes (e.g. Ctrl+mouse wheel)
                {
                    let tx_zoom = tx.clone();
                    let tabs_zoom = tabs.clone();
                    let mut token = 0i64;
                    let zoom_handler = ZoomFactorChangedEventHandler::create(Box::new(
                        move |sender, _args| {
                            if let Some(ctrl) = sender {
                                let mut z = 1.0f64;
                                if unsafe { ctrl.ZoomFactor(&mut z) }.is_ok() {
                                    if let Some(tv) = tabs_zoom.lock().get_mut(&tab_id) {
                                        tv.zoom = z;
                                    }
                                    let _ = tx_zoom.send(WebViewEvent::ZoomFactorChanged {
                                        tab_id,
                                        zoom: z,
                                    });
                                }
                            }
                            Ok(())
                        },
                    ));
                    let _ = unsafe { controller.add_ZoomFactorChanged(&zoom_handler, &mut token) };
                }

                // Wire native ICoreWebView2Find when supported by the WebView2 Runtime
                let find: Option<ICoreWebView2Find> = core
                    .cast::<ICoreWebView2_28>()
                    .ok()
                    .and_then(|c28| unsafe { c28.Find() }.ok());
                if let Some(ref f) = find {
                    let tx_mc = tx.clone();
                    let mut tok1 = 0i64;
                    let mc_handler = FindMatchCountChangedEventHandler::create(Box::new(
                        move |sender, _args| {
                            if let Some(find_obj) = sender {
                                let mut count = 0i32;
                                let mut active = 0i32;
                                let _ = unsafe { find_obj.MatchCount(&mut count) };
                                let _ = unsafe { find_obj.ActiveMatchIndex(&mut active) };
                                let _ = tx_mc.send(WebViewEvent::FindResult {
                                    tab_id,
                                    active_match: active,
                                    match_count: count,
                                });
                            }
                            Ok(())
                        },
                    ));
                    let _ = unsafe { f.add_MatchCountChanged(&mc_handler, &mut tok1) };

                    let tx_ai = tx.clone();
                    let mut tok2 = 0i64;
                    let ai_handler = FindActiveMatchIndexChangedEventHandler::create(Box::new(
                        move |sender, _args| {
                            if let Some(find_obj) = sender {
                                let mut count = 0i32;
                                let mut active = 0i32;
                                let _ = unsafe { find_obj.MatchCount(&mut count) };
                                let _ = unsafe { find_obj.ActiveMatchIndex(&mut active) };
                                let _ = tx_ai.send(WebViewEvent::FindResult {
                                    tab_id,
                                    active_match: active,
                                    match_count: count,
                                });
                            }
                            Ok(())
                        },
                    ));
                    let _ = unsafe { f.add_ActiveMatchIndexChanged(&ai_handler, &mut tok2) };
                }

                tabs.lock().insert(
                    tab_id,
                    TabWebView {
                        controller,
                        core,
                        find,
                        default_ua,
                        pending_url: nav_url,
                        mobile_view,
                        zoom,
                        last_find_term: String::new(),
                    },
                );
                let _ = tx.send(WebViewEvent::TabReady { tab_id });
                Ok(())
            },
        ));

        unsafe {
            let _ = env.CreateCoreWebView2Controller(parent_hwnd, &handler);
        }
    }

    fn wire_core_events(
        tab_id: u64,
        core: &ICoreWebView2,
        env: ICoreWebView2Environment,
        settings_rc: Rc<Mutex<AppSettings>>,
        proxy_auth: Arc<Mutex<ProxyAuthState>>,
        next_dl_id: Arc<Mutex<u64>>,
        pending_proxy_reqs: Rc<Mutex<HashMap<u64, PendingProxyReq>>>,
        next_proxy_req_id: Arc<Mutex<u64>>,
        tx: Sender<WebViewEvent>,
    ) {
        let mut token = 0i64;

        // 1. DocumentTitleChanged
        {
            let tx = tx.clone();
            let handler = DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    let mut title_pwstr = PWSTR::null();
                    if unsafe { wv.DocumentTitle(&mut title_pwstr) }.is_ok() {
                        let title = take_pwstr(title_pwstr);
                        let _ = tx.send(WebViewEvent::TitleChanged { tab_id, title });
                    }
                }
                Ok(())
            }));
            let _ = unsafe { core.add_DocumentTitleChanged(&handler, &mut token) };
        }

        // 2. SourceChanged
        {
            let tx = tx.clone();
            let handler = SourceChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    let (url, back, fwd) = Self::read_nav_state(&wv);
                    let _ = tx.send(WebViewEvent::UrlChanged {
                        tab_id,
                        url,
                        can_go_back: back,
                        can_go_forward: fwd,
                    });
                }
                Ok(())
            }));
            let _ = unsafe { core.add_SourceChanged(&handler, &mut token) };
        }

        // 3. NavigationStarting
        {
            let tx = tx.clone();
            let handler = NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri_pwstr = PWSTR::null();
                    if unsafe { args.Uri(&mut uri_pwstr) }.is_ok() {
                        let url = take_pwstr(uri_pwstr);
                        let _ = tx.send(WebViewEvent::NavigationStarting { tab_id, url });
                    }
                }
                Ok(())
            }));
            let _ = unsafe { core.add_NavigationStarting(&handler, &mut token) };
        }

        // 4. NavigationCompleted (apply PullToRefresh flag & Persian web font CSS)
        {
            let tx = tx.clone();
            let settings_rc = settings_rc.clone();
            let handler = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                if let Some(wv) = sender {
                    let mut is_success = true;
                    let mut was_canceled = false;
                    if let Some(args) = args {
                        let mut ok = windows_core::BOOL(1);
                        if unsafe { args.IsSuccess(&mut ok) }.is_ok() {
                            is_success = ok.as_bool();
                        }
                        let mut err_status = Default::default();
                        if unsafe { args.WebErrorStatus(&mut err_status) }.is_ok() {
                            was_canceled = err_status == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED;
                        }
                    }
                    let (url, back, fwd) = Self::read_nav_state(&wv);
                    if is_success {
                        let (ptr_enabled, wf) = {
                            let s = settings_rc.lock();
                            (s.pull_to_refresh, s.web_font.clone())
                        };
                        // Update pull-to-refresh live flag
                        Self::exec_js(&wv, &pull_to_refresh::flag_script(ptr_enabled));
                        // Apply web font CSS for this host
                        let host = extract_host(&url);
                        let chosen = resolve_font(&host, wf.enabled, &wf.default_font, &wf.per_site);
                        let css = build_css(chosen.as_deref());
                        Self::exec_js(&wv, &apply_css_script(&css));
                        // Request favicon PNG bytes from WebView2 cache on navigation complete
                        if let Ok(wv15) = wv.cast::<ICoreWebView2_15>() {
                            Self::request_favicon_png(&wv15, tab_id, tx.clone());
                        }
                    }

                    let _ = tx.send(WebViewEvent::NavigationCompleted {
                        tab_id,
                        url,
                        can_go_back: back,
                        can_go_forward: fwd,
                        is_success,
                        was_canceled,
                    });
                }
                Ok(())
            }));
            let _ = unsafe { core.add_NavigationCompleted(&handler, &mut token) };
        }

        // 5. FaviconChanged
        if let Ok(core15) = core.cast::<ICoreWebView2_15>() {
            let tx = tx.clone();
            let handler = FaviconChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    if let Ok(wv15) = wv.cast::<ICoreWebView2_15>() {
                        let mut fav_pwstr = PWSTR::null();
                        if unsafe { wv15.FaviconUri(&mut fav_pwstr) }.is_ok() {
                            let favicon_uri = take_pwstr(fav_pwstr);
                            if !favicon_uri.is_empty() {
                                let _ = tx.send(WebViewEvent::FaviconChanged {
                                    tab_id,
                                    favicon_uri,
                                });
                            }
                        }
                        Self::request_favicon_png(&wv15, tab_id, tx.clone());
                    }
                }
                Ok(())
            }));
            let _ = unsafe { core15.add_FaviconChanged(&handler, &mut token) };
        }

        // 6. NewWindowRequested (normal -> new tab, Ctrl+click -> background tab, sized window.open -> 520x640 popup)
        {
            let tx = tx.clone();
            let env_popup = env.clone();
            let handler = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut uri_pwstr = PWSTR::null();
                let uri = if unsafe { args.Uri(&mut uri_pwstr) }.is_ok() {
                    take_pwstr(uri_pwstr)
                } else {
                    String::new()
                };

                // Check if window.open requested explicit size/position (e.g. OAuth popup)
                let mut is_popup = false;
                if let Ok(features) = unsafe { args.WindowFeatures() } {
                    let mut has_size = windows_core::BOOL(0);
                    let mut has_pos = windows_core::BOOL(0);
                    let _ = unsafe { features.HasSize(&mut has_size) };
                    let _ = unsafe { features.HasPosition(&mut has_pos) };
                    if has_size.as_bool() || has_pos.as_bool() {
                        is_popup = true;
                    }
                }

                if is_popup {
                    if let Ok(deferral) = unsafe { args.GetDeferral() } {
                        if let Some(popup_hwnd) = win32::create_popup_hwnd(520, 640, "RustNavigator") {
                            let args_clone = args.clone();
                            let popup_handler = CreateCoreWebView2ControllerCompletedHandler::create(
                                Box::new(move |res, ctrl| {
                                    if res.is_ok() {
                                        if let Some(ctrl) = ctrl {
                                            let mut rect = RECT {
                                                left: 0,
                                                top: 0,
                                                right: 520,
                                                bottom: 640,
                                            };
                                            unsafe {
                                                let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(
                                                    popup_hwnd,
                                                    &mut rect,
                                                );
                                                let _ = ctrl.SetBounds(rect);
                                                let _ = ctrl.SetIsVisible(true);
                                            }
                                            if let Ok(popup_core) = unsafe { ctrl.CoreWebView2() } {
                                                let mut close_tok = 0i64;
                                                let close_h = WindowCloseRequestedEventHandler::create(
                                                    Box::new(move |_, _| {
                                                        win32::close_popup_window(popup_hwnd);
                                                        Ok(())
                                                    }),
                                                );
                                                let _ = unsafe {
                                                    popup_core.add_WindowCloseRequested(
                                                        &close_h,
                                                        &mut close_tok,
                                                    )
                                                };
                                                let _ = unsafe { args_clone.SetNewWindow(&popup_core) };
                                                let _ = unsafe { args_clone.SetHandled(true) };
                                            }
                                            win32::register_popup_controller(popup_hwnd, ctrl);
                                        }
                                    }
                                    let _ = unsafe { deferral.Complete() };
                                    Ok(())
                                }),
                            );
                            unsafe {
                                let _ = env_popup.CreateCoreWebView2Controller(
                                    popup_hwnd,
                                    &popup_handler,
                                );
                            }
                            return Ok(());
                        }
                    }
                }

                let _ = unsafe { args.SetHandled(true) };
                if !uri.is_empty() {
                    let background = win32::is_ctrl_pressed();
                    let _ = tx.send(WebViewEvent::NewTabRequested { url: uri, background });
                }
                Ok(())
            }));
            let _ = unsafe { core.add_NewWindowRequested(&handler, &mut token) };
        }

        // 7. ContextMenuRequested ("Open in new tab" & "Open in new background tab" on links)
        if let Ok(core11) = core.cast::<ICoreWebView2_11>() {
            let tx = tx.clone();
            let env_cm = env.clone();
            let handler = ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let Ok(target) = (unsafe { args.ContextMenuTarget() }) else {
                    return Ok(());
                };
                let mut has_link = windows_core::BOOL(0);
                let _ = unsafe { target.HasLinkUri(&mut has_link) };
                if !has_link.as_bool() {
                    return Ok(());
                }
                let mut link_pwstr = PWSTR::null();
                if unsafe { target.LinkUri(&mut link_pwstr) }.is_err() {
                    return Ok(());
                }
                let link_uri = take_pwstr(link_pwstr);
                if link_uri.is_empty() {
                    return Ok(());
                }

                if let (Ok(env9), Ok(items)) = (
                    env_cm.cast::<ICoreWebView2Environment9>(),
                    unsafe { args.MenuItems() },
                ) {
                    // Open in new tab
                    let label_fg = HSTRING::from("Open in new tab");
                    if let Ok(item_fg) = unsafe {
                        env9.CreateContextMenuItem(
                            PCWSTR(label_fg.as_ptr()),
                            None,
                            COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
                        )
                    } {
                        let tx_fg = tx.clone();
                        let url_fg = link_uri.clone();
                        let mut tok = 0i64;
                        let sel = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                            let _ = tx_fg.send(WebViewEvent::NewTabRequested {
                                url: url_fg.clone(),
                                background: false,
                            });
                            Ok(())
                        }));
                        let _ = unsafe { item_fg.add_CustomItemSelected(&sel, &mut tok) };
                        let _ = unsafe { items.InsertValueAtIndex(0, &item_fg) };
                    }

                    // Open in new background tab
                    let label_bg = HSTRING::from("Open in new background tab");
                    if let Ok(item_bg) = unsafe {
                        env9.CreateContextMenuItem(
                            PCWSTR(label_bg.as_ptr()),
                            None,
                            COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
                        )
                    } {
                        let tx_bg = tx.clone();
                        let url_bg = link_uri.clone();
                        let mut tok = 0i64;
                        let sel = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
                            let _ = tx_bg.send(WebViewEvent::NewTabRequested {
                                url: url_bg.clone(),
                                background: true,
                            });
                            Ok(())
                        }));
                        let _ = unsafe { item_bg.add_CustomItemSelected(&sel, &mut tok) };
                        let _ = unsafe { items.InsertValueAtIndex(1, &item_bg) };
                    }
                }
                Ok(())
            }));
            let _ = unsafe { core11.add_ContextMenuRequested(&handler, &mut token) };
        }

        // 8. BasicAuthenticationRequested (IP proxy credentials)
        if let Ok(core10) = core.cast::<ICoreWebView2_10>() {
            let proxy_auth = proxy_auth.clone();
            let handler =
                BasicAuthenticationRequestedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else {
                        return Ok(());
                    };
                    let auth = proxy_auth.lock().clone();
                    if auth.enabled && !auth.username.is_empty() {
                        if let Ok(resp) = unsafe { args.Response() } {
                            let u = HSTRING::from(auth.username.as_str());
                            let p = HSTRING::from(auth.password.as_str());
                            let _ = unsafe { resp.SetUserName(PCWSTR(u.as_ptr())) };
                            let _ = unsafe { resp.SetPassword(PCWSTR(p.as_ptr())) };
                        }
                    }
                    Ok(())
                }));
            let _ = unsafe { core10.add_BasicAuthenticationRequested(&handler, &mut token) };
        }

        // 9. DownloadStarting
        if let Ok(core4) = core.cast::<ICoreWebView2_4>() {
            let tx = tx.clone();
            let next_dl_id = next_dl_id.clone();
            let dl_settings = settings_rc.clone();
            let dl_parent: Option<HWND> = None;
            let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let Ok(op) = (unsafe { args.DownloadOperation() }) else {
                    return Ok(());
                };

                let mut path_pw = PWSTR::null();
                let mut result_path = if unsafe { args.ResultFilePath(&mut path_pw) }.is_ok() {
                    take_pwstr(path_pw)
                } else {
                    String::new()
                };

                // Apply the configured download folder and optionally ask where to save.
                let (folder, ask) = {
                    let st = dl_settings.lock();
                    (effective_download_folder(&st), st.ask_download_location)
                };
                let _ = std::fs::create_dir_all(&folder);
                let mut target = unique_download_path(&folder, &result_path);
                if ask {
                    let suggested = target
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let ext = target
                        .extension()
                        .map(|e| e.to_string_lossy().to_string())
                        .unwrap_or_else(|| "*".to_string());
                    match win32::save_file_dialog(
                        dl_parent,
                        "Save download as",
                        &suggested,
                        &format!("{ext} file (*.{ext})"),
                        &ext,
                    ) {
                        Some(chosen) => target = chosen,
                        None => {
                            let _ = unsafe { args.SetCancel(true) };
                            return Ok(());
                        }
                    }
                }
                let target_str = target.to_string_lossy().to_string();
                if !target_str.is_empty() && target_str != result_path {
                    let wide = HSTRING::from(target_str.as_str());
                    if unsafe { args.SetResultFilePath(PCWSTR(wide.as_ptr())) }.is_ok() {
                        result_path = target_str;
                    }
                }
                let _ = unsafe { args.SetHandled(true) };

                let dl_id = {
                    let mut g = next_dl_id.lock();
                    let id = *g;
                    *g += 1;
                    id
                };
                let mut uri_pw = PWSTR::null();
                let uri = if unsafe { op.Uri(&mut uri_pw) }.is_ok() {
                    take_pwstr(uri_pw)
                } else {
                    String::new()
                };
                let mut total = 0i64;
                let _ = unsafe { op.TotalBytesToReceive(&mut total) };

                DOWNLOAD_OPS.with(|m| m.borrow_mut().insert(dl_id, op.clone()));

                let _ = tx.send(WebViewEvent::DownloadStarted {
                    id: dl_id,
                    uri,
                    result_path,
                    total_bytes: total,
                });

                // Track progress & state changes
                let mut tok1 = 0i64;
                let tx_prog = tx.clone();
                let bytes_h = BytesReceivedChangedEventHandler::create(Box::new(
                    move |op_opt: Option<ICoreWebView2DownloadOperation>, _| {
                        if let Some(op) = op_opt {
                            send_download_update(&tx_prog, dl_id, &op);
                        }
                        Ok(())
                    },
                ));
                let _ = unsafe { op.add_BytesReceivedChanged(&bytes_h, &mut tok1) };

                let mut tok2 = 0i64;
                let tx_state = tx.clone();
                let state_h = StateChangedEventHandler::create(Box::new(
                    move |op_opt: Option<ICoreWebView2DownloadOperation>, _| {
                        if let Some(op) = op_opt {
                            send_download_update(&tx_state, dl_id, &op);
                        }
                        Ok(())
                    },
                ));
                let _ = unsafe { op.add_StateChanged(&state_h, &mut tok2) };

                Ok(())
            }));
            let _ = unsafe { core4.add_DownloadStarting(&handler, &mut token) };
        }

        // 10. WebResourceRequested (HttpFlowProxy)
        if http_flow_proxy::is_enabled() {
            let filter_w = HSTRING::from("*");
            let _ = unsafe {
                core.AddWebResourceRequestedFilter(
                    PCWSTR(filter_w.as_ptr()),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                )
            };
            let env_res = env.clone();
            let pending_map = pending_proxy_reqs.clone();
            let next_req_id = next_proxy_req_id.clone();
            let tx_proxy = tx.clone();
            let handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
                let cfg = http_flow_proxy::get_config();
                if !cfg.enabled {
                    return Ok(());
                }
                let Some(args) = args else {
                    return Ok(());
                };
                let Ok(req) = (unsafe { args.Request() }) else {
                    return Ok(());
                };
                let mut uri_pw = PWSTR::null();
                if unsafe { req.Uri(&mut uri_pw) }.is_err() {
                    return Ok(());
                }
                let uri = take_pwstr(uri_pw);
                // Never intercept virtual host fontara.local, non-http(s), or direct proxy endpoint calls
                if !uri.starts_with("http://") && !uri.starts_with("https://") {
                    return Ok(());
                }
                if uri.starts_with("https://fontara.local/") || uri.starts_with(&cfg.endpoint) {
                    return Ok(());
                }

                let Ok(deferral) = (unsafe { args.GetDeferral() }) else {
                    return Ok(());
                };

                let mut method_pw = PWSTR::null();
                let method = if unsafe { req.Method(&mut method_pw) }.is_ok() {
                    take_pwstr(method_pw)
                } else {
                    "GET".to_string()
                };

                let mut req_headers = Vec::new();
                if let Ok(hdrs) = unsafe { req.Headers() } {
                    if let Ok(iter) = unsafe { hdrs.GetIterator() } {
                        loop {
                            let mut has = windows_core::BOOL(0);
                            if unsafe { iter.HasCurrentHeader(&mut has) }.is_err() || !has.as_bool() {
                                break;
                            }
                            let mut name_pw = PWSTR::null();
                            let mut val_pw = PWSTR::null();
                            if unsafe { iter.GetCurrentHeader(&mut name_pw, &mut val_pw) }.is_ok() {
                                let name = take_pwstr(name_pw);
                                let val = take_pwstr(val_pw);
                                req_headers.push((name, val));
                            }
                            let mut moved = windows_core::BOOL(0);
                            if unsafe { iter.MoveNext(&mut moved) }.is_err() || !moved.as_bool() {
                                break;
                            }
                        }
                    }
                }

                // Read full request body from IStream (critical for POST/PUT/PATCH JSON & captcha calls)
                let req_body: Option<Vec<u8>> = unsafe { req.Content() }
                    .ok()
                    .map(|stream| Self::read_istream(&stream));

                let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                let _ = unsafe { args.ResourceContext(&mut ctx) };
                let is_doc = ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT;

                let req_id = {
                    let mut g = next_req_id.lock();
                    let id = *g;
                    *g += 1;
                    id
                };
                pending_map.lock().insert(
                    req_id,
                    PendingProxyReq {
                        tab_id,
                        uri: uri.clone(),
                        is_doc,
                        tx: tx_proxy.clone(),
                        args,
                        deferral,
                        env: env_res.clone(),
                        core: sender.clone(),
                    },
                );

                // Outgoing cookies: ALWAYS query WebView2 CookieManager and merge any missing
                // cookies (e.g. HttpOnly WAF/captcha clearance cookies) into the request's Cookie header.
                if let Some(wv2) = sender.as_ref().and_then(|s| s.cast::<ICoreWebView2_2>().ok()) {
                    if let Ok(mgr) = unsafe { wv2.CookieManager() } {
                        let uri_w = HSTRING::from(uri.as_str());
                        let tx_bg = tx_proxy.clone();
                        let cfg_bg = cfg.clone();
                        let method_bg = method.clone();
                        let uri_bg = uri.clone();
                        let body_bg = req_body.clone();
                        let mut headers_cb = req_headers.clone();
                        let fired = std::cell::Cell::new(false);
                        let get_cb = GetCookiesCompletedHandler::create(Box::new(
                            move |res, list| {
                                if fired.replace(true) {
                                    return Ok(());
                                }
                                if res.is_ok() {
                                    if let Some(list) = list {
                                        let mut count = 0u32;
                                        let _ = unsafe { list.Count(&mut count) };
                                        let mut mgr_cookies = Vec::with_capacity(count as usize);
                                        for i in 0..count {
                                            if let Ok(c) = unsafe { list.GetValueAtIndex(i) } {
                                                let mut n_pw = PWSTR::null();
                                                let mut v_pw = PWSTR::null();
                                                if unsafe { c.Name(&mut n_pw) }.is_ok()
                                                    && unsafe { c.Value(&mut v_pw) }.is_ok()
                                                {
                                                    mgr_cookies.push((
                                                        take_pwstr(n_pw),
                                                        take_pwstr(v_pw),
                                                    ));
                                                }
                                            }
                                        }
                                        http_flow_proxy::merge_cookie_headers(
                                            &mut headers_cb,
                                            &mgr_cookies,
                                        );
                                    }
                                }
                                let hdrs = std::mem::take(&mut headers_cb);
                                let tx_t = tx_bg.clone();
                                let cfg_t = cfg_bg.clone();
                                let m_t = method_bg.clone();
                                let u_t = uri_bg.clone();
                                let b_t = body_bg.clone();
                                std::thread::spawn(move || {
                                    let r = http_flow_proxy::forward_request(
                                        &cfg_t,
                                        &m_t,
                                        &u_t,
                                        &hdrs,
                                        b_t.as_deref(),
                                        is_doc,
                                    );
                                    let _ = tx_t.send(WebViewEvent::ProxyResponseReady {
                                        req_id,
                                        result: r,
                                    });
                                });
                                Ok(())
                            },
                        ));
                        if unsafe { mgr.GetCookies(PCWSTR(uri_w.as_ptr()), &get_cb) }.is_ok() {
                            return Ok(());
                        }
                    }
                }

                // Already had Cookie header or CookieManager unavailable -> forward on background thread
                let tx_bg = tx_proxy.clone();
                let cfg_bg = cfg.clone();
                std::thread::spawn(move || {
                    let r = http_flow_proxy::forward_request(
                        &cfg_bg,
                        &method,
                        &uri,
                        &req_headers,
                        req_body.as_deref(),
                        is_doc,
                    );
                    let _ = tx_bg.send(WebViewEvent::ProxyResponseReady { req_id, result: r });
                });
                Ok(())
            }));
            let _ = unsafe { core.add_WebResourceRequested(&handler, &mut token) };
        }
    }

    fn request_favicon_png(wv15: &ICoreWebView2_15, tab_id: u64, tx: Sender<WebViewEvent>) {
        let fav_cb = GetFaviconCompletedHandler::create(Box::new(move |hr, stream| {
            if hr.is_ok() {
                if let Some(stream) = stream {
                    let bytes = Self::read_istream(&stream);
                    if !bytes.is_empty() {
                        let _ = tx.send(WebViewEvent::FaviconBytes {
                            tab_id,
                            png_bytes: bytes,
                        });
                    }
                }
            }
            Ok(())
        }));
        let _ = unsafe { wv15.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &fav_cb) };
    }

    fn read_istream(stream: &windows::Win32::System::Com::IStream) -> Vec<u8> {
        let mut out = Vec::new();
        let mut buf = [0u8; 16384];
        loop {
            let mut read = 0u32;
            let hr = unsafe {
                stream.Read(
                    buf.as_mut_ptr() as *mut _,
                    buf.len() as u32,
                    Some(&mut read),
                )
            };
            if hr.is_err() || read == 0 {
                break;
            }
            out.extend_from_slice(&buf[..read as usize]);
            if out.len() >= 64 * 1024 * 1024 {
                break;
            }
        }
        out
    }

    pub fn complete_proxy_response(
        &self,
        req_id: u64,
        result: Result<http_flow_proxy::ForwardedResponse, String>,
    ) {
        let Some(pending) = self.pending_proxy_reqs.lock().remove(&req_id) else {
            return;
        };
        if let Ok(env2) = pending.env.cast::<ICoreWebView2Environment2>() {
            match result {
                Ok(forwarded) => {
                    if let Some(wv2) = pending
                        .core
                        .as_ref()
                        .and_then(|c| c.cast::<ICoreWebView2_2>().ok())
                    {
                        if let Ok(mgr) = unsafe { wv2.CookieManager() } {
                            for (target_u, sc) in &forwarded.set_cookies {
                                Self::apply_single_set_cookie(&mgr, sc, target_u);
                            }
                        }
                    }

                    let stream = unsafe { SHCreateMemStream(Some(&forwarded.body)) };
                    let reason_w = HSTRING::from(forwarded.reason.as_str());
                    let headers_w = HSTRING::from(forwarded.headers.as_str());
                    if let Ok(resp) = unsafe {
                        env2.CreateWebResourceResponse(
                            stream.as_ref(),
                            forwarded.status as i32,
                            PCWSTR(reason_w.as_ptr()),
                            PCWSTR(headers_w.as_ptr()),
                        )
                    } {
                        let _ = unsafe { pending.args.SetResponse(&resp) };
                    }
                }
                Err(_) => {
                    let reason_w = HSTRING::from("Proxy Error");
                    let empty_w = HSTRING::from("");
                    if let Ok(resp) = unsafe {
                        env2.CreateWebResourceResponse(
                            None,
                            502,
                            PCWSTR(reason_w.as_ptr()),
                            PCWSTR(empty_w.as_ptr()),
                        )
                    } {
                        let _ = unsafe { pending.args.SetResponse(&resp) };
                    }
                    if pending.is_doc {
                        let _ = pending.tx.send(WebViewEvent::ProxyDocFailed {
                            tab_id: pending.tab_id,
                            url: pending.uri,
                        });
                    }
                }
            }
        }
        let _ = unsafe { pending.deferral.Complete() };
    }

    fn apply_single_set_cookie(
        mgr: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2CookieManager,
        header: &str,
        target_url: &str,
    ) {
        let Some(parsed) = http_flow_proxy::parse_set_cookie(header) else {
            return;
        };
        let domain = parsed.domain.unwrap_or_else(|| extract_host(target_url));
        let name_w = HSTRING::from(parsed.name.as_str());
        let val_w = HSTRING::from(parsed.value.as_str());
        let dom_w = HSTRING::from(domain.as_str());
        let path_w = HSTRING::from(parsed.path.as_str());
        if let Ok(cookie) = unsafe {
            mgr.CreateCookie(
                PCWSTR(name_w.as_ptr()),
                PCWSTR(val_w.as_ptr()),
                PCWSTR(dom_w.as_ptr()),
                PCWSTR(path_w.as_ptr()),
            )
        } {
            let _ = unsafe { cookie.SetIsSecure(parsed.secure) };
            let _ = unsafe { cookie.SetIsHttpOnly(parsed.http_only) };
            let ss = match parsed.same_site.as_str() {
                "none" => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_NONE,
                "strict" => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_STRICT,
                _ => COREWEBVIEW2_COOKIE_SAME_SITE_KIND_LAX,
            };
            let _ = unsafe { cookie.SetSameSite(ss) };
            if let Some(exp) = parsed.expires_unix_secs {
                let _ = unsafe { cookie.SetExpires(exp) };
            }
            let _ = unsafe { mgr.AddOrUpdateCookie(&cookie) };
        }
    }

    fn read_nav_state(wv: &ICoreWebView2) -> (String, bool, bool) {
        let mut src_pw = PWSTR::null();
        let url = if unsafe { wv.Source(&mut src_pw) }.is_ok() {
            take_pwstr(src_pw)
        } else {
            String::new()
        };
        let mut back = windows_core::BOOL(0);
        let mut fwd = windows_core::BOOL(0);
        let _ = unsafe { wv.CanGoBack(&mut back) };
        let _ = unsafe { wv.CanGoForward(&mut fwd) };
        (url, back.as_bool(), fwd.as_bool())
    }

    fn exec_js(wv: &ICoreWebView2, js: &str) {
        let js_w = HSTRING::from(js);
        let noop = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
        let _ = unsafe { wv.ExecuteScript(PCWSTR(js_w.as_ptr()), &noop) };
    }

    fn apply_cdp_touch(core: &ICoreWebView2, enabled: bool) {
        let m1 = HSTRING::from("Emulation.setTouchEmulationEnabled");
        let p1 = HSTRING::from(if enabled {
            r#"{"enabled":true}"#
        } else {
            r#"{"enabled":false}"#
        });
        let h1 = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        let _ = unsafe {
            core.CallDevToolsProtocolMethod(PCWSTR(m1.as_ptr()), PCWSTR(p1.as_ptr()), &h1)
        };

        let m2 = HSTRING::from("Emulation.setEmitTouchEventsForMouse");
        let p2 = HSTRING::from(if enabled {
            r#"{"enabled":true,"configuration":"mobile"}"#
        } else {
            r#"{"enabled":false}"#
        });
        let h2 = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        let _ = unsafe {
            core.CallDevToolsProtocolMethod(PCWSTR(m2.as_ptr()), PCWSTR(p2.as_ptr()), &h2)
        };
    }

    pub fn create_tab(&self, tab_id: u64, url: String, make_active: bool) {
        if make_active {
            *self.active_tab_id.lock() = Some(tab_id);
        }
        let env_opt = self.env.lock().clone();
        if let Some(env) = env_opt {
            Self::spawn_controller(
                env,
                self.parent_hwnd,
                tab_id,
                url,
                make_active,
                self.tabs.clone(),
                self.active_tab_id.clone(),
                self.overlay_hidden.clone(),
                self.last_bounds.clone(),
                self.settings.clone(),
                self.proxy_auth.clone(),
                self.next_download_id.clone(),
                self.pending_proxy_reqs.clone(),
                self.next_proxy_req_id.clone(),
                self.paths.fonts_dir.clone(),
                self.tx.clone(),
            );
        } else {
            self.pending_tabs.lock().insert(
                tab_id,
                PendingTab {
                    url,
                    visible: make_active,
                },
            );
        }
    }

    pub fn close_tab(&self, tab_id: u64) {
        self.pending_tabs.lock().remove(&tab_id);
        if let Some(tv) = self.tabs.lock().remove(&tab_id) {
            let _ = unsafe { tv.controller.Close() };
        }
    }

    pub fn set_active_tab(&self, tab_id: Option<u64>) {
        *self.active_tab_id.lock() = tab_id;
        self.sync_visibility();
    }

    pub fn set_overlay_hidden(&self, hidden: bool) {
        let mut g = self.overlay_hidden.lock();
        if *g == hidden {
            return;
        }
        *g = hidden;
        drop(g);
        self.sync_visibility();
    }

    fn sync_visibility(&self) {
        let active = *self.active_tab_id.lock();
        let hidden = *self.overlay_hidden.lock();
        let bounds = *self.last_bounds.lock();
        let tabs = self.tabs.lock();
        for (&id, tv) in tabs.iter() {
            let vis = !hidden && active == Some(id);
            let _ = unsafe { tv.controller.SetIsVisible(vis) };
            if vis {
                let _ = unsafe { tv.controller.SetBounds(bounds) };
            }
        }
    }

    pub fn update_bounds(&self, left: i32, top: i32, right: i32, bottom: i32) {
        let rect = RECT {
            left: left.max(0),
            top: top.max(0),
            right: right.max(left + 1),
            bottom: bottom.max(top + 1),
        };
        {
            let mut g = self.last_bounds.lock();
            if g.left == rect.left
                && g.top == rect.top
                && g.right == rect.right
                && g.bottom == rect.bottom
            {
                return;
            }
            *g = rect;
        }
        let active = *self.active_tab_id.lock();
        let hidden = *self.overlay_hidden.lock();
        if !hidden {
            if let Some(aid) = active {
                if let Some(tv) = self.tabs.lock().get(&aid) {
                    let _ = unsafe { tv.controller.SetBounds(rect) };
                }
            }
        }
    }

    fn with_download_op(id: u64, f: impl FnOnce(&ICoreWebView2DownloadOperation)) -> bool {
        DOWNLOAD_OPS.with(|m| {
            let map = m.borrow();
            if let Some(op) = map.get(&id) {
                f(op);
                true
            } else {
                false
            }
        })
    }

    pub fn pause_download(&self, id: u64) -> bool {
        Self::with_download_op(id, |op| {
            let _ = unsafe { op.Pause() };
        })
    }

    pub fn resume_download(&self, id: u64) -> bool {
        Self::with_download_op(id, |op| {
            let _ = unsafe { op.Resume() };
        })
    }

    pub fn cancel_download(&self, id: u64) -> bool {
        Self::with_download_op(id, |op| {
            let _ = unsafe { op.Cancel() };
        })
    }

    pub fn download_can_resume(&self, id: u64) -> bool {
        let mut can = false;
        Self::with_download_op(id, |op| {
            let mut b = windows::core::BOOL(0);
            let _ = unsafe { op.CanResume(&mut b) };
            can = b.as_bool();
        });
        can
    }

    /// Reserves a download id range above ids already stored on disk.
    pub fn ensure_download_ids_above(&self, max_id: u64) {
        let mut g = self.next_download_id.lock();
        if *g <= max_id {
            *g = max_id + 1;
        }
    }

    /// Starts the download again by navigating the active tab (or any tab) to its URI.
    pub fn retry_download(&self, uri: &str) -> bool {
        let tab = {
            let active = *self.active_tab_id.lock();
            let tabs = self.tabs.lock();
            active
                .filter(|id| tabs.contains_key(id))
                .or_else(|| tabs.keys().next().copied())
        };
        let Some(tab_id) = tab else {
            return false;
        };
        let tabs = self.tabs.lock();
        if let Some(tv) = tabs.get(&tab_id) {
            let wide = HSTRING::from(uri);
            return unsafe { tv.core.Navigate(PCWSTR(wide.as_ptr())) }.is_ok();
        }
        false
    }

    pub fn navigate(&self, tab_id: u64, url: &str) {
        if let Some(tv) = self.tabs.lock().get_mut(&tab_id) {
            tv.pending_url = url.to_string();
            let u = HSTRING::from(url);
            let _ = unsafe { tv.core.Navigate(PCWSTR(u.as_ptr())) };
        } else if let Some(pt) = self.pending_tabs.lock().get_mut(&tab_id) {
            pt.url = url.to_string();
        }
    }

    pub fn go_back(&self, tab_id: u64) {
        if let Some(tv) = self.tabs.lock().get(&tab_id) {
            let _ = unsafe { tv.core.GoBack() };
        }
    }

    pub fn go_forward(&self, tab_id: u64) {
        if let Some(tv) = self.tabs.lock().get(&tab_id) {
            let _ = unsafe { tv.core.GoForward() };
        }
    }

    pub fn reload(&self, tab_id: u64) {
        if let Some(tv) = self.tabs.lock().get(&tab_id) {
            let _ = unsafe { tv.core.Reload() };
        }
    }

    pub fn stop(&self, tab_id: u64) {
        if let Some(tv) = self.tabs.lock().get(&tab_id) {
            let _ = unsafe { tv.core.Stop() };
        }
    }

    pub fn set_tab_zoom(&self, tab_id: u64, zoom: f64) {
        let clamped = zoom.clamp(0.25, 3.0);
        if let Some(tv) = self.tabs.lock().get_mut(&tab_id) {
            tv.zoom = clamped;
            let _ = unsafe { tv.controller.SetZoomFactor(clamped) };
        }
    }

    pub fn open_devtools(&self, tab_id: u64) {
        if let Some(tv) = self.tabs.lock().get(&tab_id) {
            let _ = unsafe { tv.core.OpenDevToolsWindow() };
        }
    }

    pub fn find_start(&self, tab_id: u64, term: &str) {
        let trimmed = term.to_string();
        let (core, find_opt) = {
            let mut guard = self.tabs.lock();
            let Some(tv) = guard.get_mut(&tab_id) else {
                return;
            };
            tv.last_find_term = trimmed.clone();
            (tv.core.clone(), tv.find.clone())
        };

        if trimmed.is_empty() {
            self.find_stop(tab_id);
            return;
        }

        if let Some(find) = find_opt {
            let env_opt = self.env.lock().clone();
            if let Some(env) = env_opt {
                if let Ok(env15) = env.cast::<ICoreWebView2Environment15>() {
                    if let Ok(opts) = unsafe { env15.CreateFindOptions() } {
                        let term_w = HSTRING::from(trimmed.as_str());
                        let _ = unsafe { opts.SetFindTerm(PCWSTR(term_w.as_ptr())) };
                        let _ = unsafe { opts.SetShouldHighlightAllMatches(true) };
                        let _ = unsafe { opts.SetIsCaseSensitive(false) };
                        let find_cb = find.clone();
                        let tx_cb = self.tx.clone();
                        let handler = FindStartCompletedHandler::create(Box::new(move |hr| {
                            if hr.is_ok() {
                                let mut count = 0i32;
                                let mut active = 0i32;
                                let _ = unsafe { find_cb.MatchCount(&mut count) };
                                let _ = unsafe { find_cb.ActiveMatchIndex(&mut active) };
                                let _ = tx_cb.send(WebViewEvent::FindResult {
                                    tab_id,
                                    active_match: active,
                                    match_count: count,
                                });
                            }
                            Ok(())
                        }));
                        if unsafe { find.Start(&opts, &handler) }.is_ok() {
                            return;
                        }
                    }
                }
            }
        }

        // JS fallback if native ICoreWebView2Find is unavailable
        let escaped = serde_json::to_string(&trimmed).unwrap_or_else(|_| String::from("\"\""));
        let js = format!("window.find({escaped}, false, false, true, false, false, false);");
        Self::exec_js(&core, &js);
    }

    pub fn find_next(&self, tab_id: u64) {
        let (core, find_opt, term) = {
            let guard = self.tabs.lock();
            let Some(tv) = guard.get(&tab_id) else {
                return;
            };
            (tv.core.clone(), tv.find.clone(), tv.last_find_term.clone())
        };
        if let Some(find) = find_opt {
            if unsafe { find.FindNext() }.is_ok() {
                return;
            }
        }
        if !term.is_empty() {
            let escaped = serde_json::to_string(&term).unwrap_or_else(|_| String::from("\"\""));
            let js = format!("window.find({escaped}, false, false, true, false, false, false);");
            Self::exec_js(&core, &js);
        }
    }

    pub fn find_previous(&self, tab_id: u64) {
        let (core, find_opt, term) = {
            let guard = self.tabs.lock();
            let Some(tv) = guard.get(&tab_id) else {
                return;
            };
            (tv.core.clone(), tv.find.clone(), tv.last_find_term.clone())
        };
        if let Some(find) = find_opt {
            if unsafe { find.FindPrevious() }.is_ok() {
                return;
            }
        }
        if !term.is_empty() {
            let escaped = serde_json::to_string(&term).unwrap_or_else(|_| String::from("\"\""));
            let js = format!("window.find({escaped}, false, true, true, false, false, false);");
            Self::exec_js(&core, &js);
        }
    }

    pub fn find_stop(&self, tab_id: u64) {
        let (core, find_opt) = {
            let mut guard = self.tabs.lock();
            let Some(tv) = guard.get_mut(&tab_id) else {
                return;
            };
            tv.last_find_term.clear();
            (tv.core.clone(), tv.find.clone())
        };
        if let Some(find) = find_opt {
            let _ = unsafe { find.Stop() };
        } else {
            Self::exec_js(&core, "try { window.getSelection().removeAllRanges(); } catch(e) {}");
        }
        let _ = self.tx.send(WebViewEvent::FindResult {
            tab_id,
            active_match: 0,
            match_count: 0,
        });
    }

    /// Captures a full-page PNG screenshot via CDP Page.captureScreenshot (captureBeyondViewport),
    /// falling back to CapturePreview (visible viewport) if CDP fails.
    pub fn capture_screenshot(&self, tab_id: u64, path: std::path::PathBuf) {
        let core = {
            let guard = self.tabs.lock();
            let Some(tv) = guard.get(&tab_id) else {
                return;
            };
            tv.core.clone()
        };

        let tx_cdp = self.tx.clone();
        let path_cdp = path.clone();
        let core_fb = core.clone();
        let method = HSTRING::from("Page.captureScreenshot");
        let params = HSTRING::from(r#"{"format":"png","captureBeyondViewport":true}"#);
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            move |hr, json_str| {
                if hr.is_ok() {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&json_str) {
                        if let Some(b64) = val.get("data").and_then(|d| d.as_str()) {
                            use base64::Engine;
                            if let Ok(bytes) =
                                base64::engine::general_purpose::STANDARD.decode(b64)
                            {
                                match std::fs::write(&path_cdp, &bytes) {
                                    Ok(()) => {
                                        let name = path_cdp
                                            .file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or_else(|| path_cdp.display().to_string());
                                        let _ = tx_cdp.send(WebViewEvent::ActionNotice(format!(
                                            "Screenshot saved: {name}"
                                        )));
                                        return Ok(());
                                    }
                                    Err(e) => {
                                        let _ = tx_cdp.send(WebViewEvent::ActionNotice(format!(
                                            "Screenshot save failed: {e}"
                                        )));
                                        return Ok(());
                                    }
                                }
                            }
                        }
                    }
                }
                // Fallback to CapturePreview (visible area)
                Self::capture_preview_fallback(&core_fb, path_cdp.clone(), tx_cdp.clone());
                Ok(())
            },
        ));
        if unsafe {
            core.CallDevToolsProtocolMethod(
                PCWSTR(method.as_ptr()),
                PCWSTR(params.as_ptr()),
                &handler,
            )
        }
        .is_err()
        {
            Self::capture_preview_fallback(&core, path, self.tx.clone());
        }
    }

    fn capture_preview_fallback(
        core: &ICoreWebView2,
        path: std::path::PathBuf,
        tx: Sender<WebViewEvent>,
    ) {
        use windows::Win32::System::Com::STREAM_SEEK_SET;
        let Some(stream) = (unsafe { SHCreateMemStream(None) }) else {
            let _ = tx.send(WebViewEvent::ActionNotice(
                "Screenshot failed: could not create memory stream".to_string(),
            ));
            return;
        };
        let stream_cb = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |hr| {
            if hr.is_ok() {
                let mut bytes = Vec::new();
                unsafe {
                    let _ = stream_cb.Seek(0, STREAM_SEEK_SET, None);
                    let mut buf = [0u8; 8192];
                    loop {
                        let mut read = 0u32;
                        let r = stream_cb.Read(
                            buf.as_mut_ptr() as *mut _,
                            buf.len() as u32,
                            Some(&mut read),
                        );
                        if read == 0 {
                            break;
                        }
                        bytes.extend_from_slice(&buf[..read as usize]);
                        if r.is_err() {
                            break;
                        }
                    }
                }
                match std::fs::write(&path, &bytes) {
                    Ok(()) => {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        let _ = tx.send(WebViewEvent::ActionNotice(format!(
                            "Screenshot saved: {name}"
                        )));
                    }
                    Err(e) => {
                        let _ = tx.send(WebViewEvent::ActionNotice(format!(
                            "Screenshot save failed: {e}"
                        )));
                    }
                }
            } else {
                let _ = tx.send(WebViewEvent::ActionNotice(
                    "Screenshot capture failed".to_string(),
                ));
            }
            Ok(())
        }));
        let _ = unsafe {
            core.CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &handler,
            )
        };
    }

    pub fn print_to_pdf(&self, tab_id: u64, path: std::path::PathBuf) {
        let core = {
            let guard = self.tabs.lock();
            let Some(tv) = guard.get(&tab_id) else {
                return;
            };
            tv.core.clone()
        };

        let Ok(core7) = core.cast::<ICoreWebView2_7>() else {
            let _ = self.tx.send(WebViewEvent::ActionNotice(
                "PDF export is not supported by this WebView2 Runtime".to_string(),
            ));
            return;
        };

        let path_w = HSTRING::from(path.as_os_str());
        let tx_pdf = self.tx.clone();
        let path_cb = path.clone();
        let handler = PrintToPdfCompletedHandler::create(Box::new(move |hr, ok| {
            if hr.is_ok() && ok {
                let name = path_cb
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path_cb.display().to_string());
                let _ = tx_pdf.send(WebViewEvent::ActionNotice(format!("PDF saved: {name}")));
            } else {
                let _ = tx_pdf.send(WebViewEvent::ActionNotice("PDF export failed".to_string()));
            }
            Ok(())
        }));
        let _ = unsafe { core7.PrintToPdf(PCWSTR(path_w.as_ptr()), None, &handler) };
    }


    pub fn apply_settings(&self, new_settings: AppSettings) {
        let old = self.settings.lock().clone();
        *self.settings.lock() = new_settings.clone();

        let tabs = self.tabs.lock();
        for tv in tabs.values() {
            // Zoom
            if (old.default_zoom - new_settings.default_zoom).abs() > 0.001 {
                let _ = unsafe { tv.controller.SetZoomFactor(new_settings.default_zoom.clamp(0.5, 2.0)) };
            }
            // Pull to refresh live flag
            if old.pull_to_refresh != new_settings.pull_to_refresh {
                Self::exec_js(&tv.core, &pull_to_refresh::flag_script(new_settings.pull_to_refresh));
            }
            // Mobile view toggle
            if old.mobile_view != new_settings.mobile_view {
                if let Ok(cs) = unsafe { tv.core.Settings() } {
                    if let Ok(s2) = cs.cast::<ICoreWebView2Settings2>() {
                        let ua_str = if new_settings.mobile_view {
                            MOBILE_USER_AGENT.to_string()
                        } else {
                            tv.default_ua.clone().unwrap_or_default()
                        };
                        if !ua_str.is_empty() {
                            let u = HSTRING::from(ua_str.as_str());
                            let _ = unsafe { s2.SetUserAgent(PCWSTR(u.as_ptr())) };
                        }
                    }
                }
                Self::apply_cdp_touch(&tv.core, new_settings.mobile_view);
                let _ = unsafe { tv.core.Reload() };
            }
            // Web fonts live update
            let (url, _, _) = Self::read_nav_state(&tv.core);
            let host = extract_host(&url);
            let chosen = resolve_font(
                &host,
                new_settings.web_font.enabled,
                &new_settings.web_font.default_font,
                &new_settings.web_font.per_site,
            );
            let css = build_css(chosen.as_deref());
            Self::exec_js(&tv.core, &apply_css_script(&css));
        }
    }

    /// Cleanly closes all tab controllers, recreates WebView2 environment with new proxy config,
    /// and recreates every tab at its current URL.
    pub fn apply_proxy(&self, new_settings: AppSettings, tab_urls: Vec<(u64, String)>) {
        *self.settings.lock() = new_settings.clone();
        *self.proxy_auth.lock() = ProxyAuthState {
            enabled: new_settings.proxy.enabled,
            username: new_settings.proxy.username.clone(),
            password: dpapi::unprotect(&new_settings.proxy.password_protected),
        };
        http_flow_proxy::set_config(HttpFlowProxyConfig::from_settings(&new_settings.proxy));

        // Close all existing controllers
        let old_tabs: Vec<(u64, TabWebView)> = self.tabs.lock().drain().collect();
        for (_, tv) in old_tabs {
            let _ = unsafe { tv.controller.Close() };
        }
        *self.env.lock() = None;

        // Queue tabs for recreation once new environment is ready
        let active = *self.active_tab_id.lock();
        {
            let mut p = self.pending_tabs.lock();
            p.clear();
            for (id, url) in tab_urls {
                p.insert(
                    id,
                    PendingTab {
                        url,
                        visible: active == Some(id),
                    },
                );
            }
        }

        self.create_environment();

        let status = match new_settings.proxy.resolved_mode() {
            crate::core::models::ProxyMode::Disabled => "Proxy disabled — tabs reloaded.".to_string(),
            crate::core::models::ProxyMode::IpProxy => {
                let arg = build_proxy_argument(&new_settings.proxy);
                if arg.is_empty() {
                    "IP proxy invalid (check host & port) — running direct.".to_string()
                } else {
                    format!("IP proxy applied ({}) — tabs reloaded.", arg)
                }
            }
            crate::core::models::ProxyMode::HttpFlowProxy => {
                let cfg = HttpFlowProxyConfig::from_settings(&new_settings.proxy);
                if cfg.enabled {
                    format!(
                        "HttpFlowProxy applied ({}, headers: {}, {}) — tabs reloaded.",
                        cfg.endpoint, cfg.url_header_name, cfg.no_redirect_header_name
                    )
                } else {
                    "HttpFlowProxy URL is empty — running direct.".to_string()
                }
            }
        };
        let _ = self.tx.send(WebViewEvent::ProxyStatus(status));
    }
}

/// Detects an optional Fixed-Version WebView2 Runtime folder placed next to the executable:
/// - `<exe_dir>\WebView2Runtime\msedgewebview2.exe`, or
/// - `<exe_dir>\WebView2Runtime\<subfolder>\msedgewebview2.exe`
///   (e.g. Microsoft's extracted `Microsoft.WebView2.FixedVersionRuntime.*`).
pub fn find_bundled_webview2_runtime(exe_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let rt_dir = exe_dir.join("WebView2Runtime");
    if !rt_dir.is_dir() {
        return None;
    }
    if rt_dir.join("msedgewebview2.exe").is_file() {
        return Some(rt_dir);
    }
    if let Ok(entries) = std::fs::read_dir(&rt_dir) {
        let mut subdirs: Vec<std::path::PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        subdirs.sort();
        for sub in subdirs {
            if sub.join("msedgewebview2.exe").is_file() {
                return Some(sub);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_webview2_runtime_detection_handles_none_direct_and_nested() {
        let base = std::env::temp_dir().join(format!(
            "rn_wv2_rt_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();

        // 1. Missing WebView2Runtime folder -> None
        assert_eq!(find_bundled_webview2_runtime(&base), None);

        // 2. Nested Microsoft.WebView2.FixedVersionRuntime.* subfolder -> Some(nested)
        let nested = base
            .join("WebView2Runtime")
            .join("Microsoft.WebView2.FixedVersionRuntime.131.0.2903.51.x64");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("msedgewebview2.exe"), b"stub").unwrap();
        assert_eq!(find_bundled_webview2_runtime(&base), Some(nested));

        // 3. Direct WebView2Runtime\msedgewebview2.exe -> Some(WebView2Runtime)
        let direct = base.join("WebView2Runtime");
        std::fs::write(direct.join("msedgewebview2.exe"), b"stub").unwrap();
        assert_eq!(find_bundled_webview2_runtime(&base), Some(direct));

        let _ = std::fs::remove_dir_all(&base);
    }
}
