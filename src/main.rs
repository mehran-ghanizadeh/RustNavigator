#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
mod platform;
mod ui;
mod webview;

use crate::core::services::SettingsService;
use crate::core::storage::StoragePaths;
use crate::platform::ipc::EmbedConfig;
use crate::core::updater;
use crate::ui::browser_view::{
    BrowserView, CloseTab, FocusAddressBar, NewTab, OpenCommandPalette, OpenDownloads, OpenDevTools, OpenFindBar, ReloadPage,
    ReopenClosedTab, ZoomIn, ZoomOut, ZoomReset,
};
use crate::ui::icons::BrowserAssets;
use gpui::{
    bounds, point, px, size, App, AppContext, Bounds, KeyBinding, SharedString, TitlebarOptions,
    WindowBounds, WindowOptions,
};
use std::borrow::Cow;

const OPEN_SANS_REGULAR: &[u8] = include_bytes!("../assets/ui-fonts/OpenSans-Regular.ttf");
const OPEN_SANS_SEMIBOLD: &[u8] = include_bytes!("../assets/ui-fonts/OpenSans-SemiBold.ttf");
const OPEN_SANS_BOLD: &[u8] = include_bytes!("../assets/ui-fonts/OpenSans-Bold.ttf");
const OPEN_SANS_ITALIC: &[u8] = include_bytes!("../assets/ui-fonts/OpenSans-Italic.ttf");

fn crash_log_path(embedded: bool) -> std::path::PathBuf {
    let paths = if embedded {
        StoragePaths::embedded_paths()
    } else {
        StoragePaths::default_paths()
    };
    paths.data_dir.join("crash.log")
}

fn append_crash_log(embedded: bool, msg: &str) {
    let path = crash_log_path(embedded);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "[{}] {}", chrono::Utc::now().to_rfc3339(), msg);
    }
}

fn install_panic_logger(embedded: bool) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        let thread = std::thread::current();
        let text = format!(
            "RustNavigator panic\nthread: {}\n{}\n\nbacktrace:\n{}\n",
            thread.name().unwrap_or("<unnamed>"),
            info,
            backtrace
        );
        append_crash_log(embedded, &text);
        previous(info);
    }));
}

fn main() {
    let embed = EmbedConfig::from_env();
    let is_embedded = embed.is_embedded();
    install_panic_logger(is_embedded);
    if !is_embedded {
        updater::cleanup_old_executable();
    }

    let paths = if is_embedded {
        StoragePaths::embedded_paths()
    } else {
        StoragePaths::default_paths()
    };
    let settings = SettingsService::new(&paths).load();

    let width = settings.window_width.unwrap_or(1220.0).clamp(400.0, 3840.0) as f32;
    let height = settings.window_height.unwrap_or(800.0).clamp(300.0, 2160.0) as f32;
    let maximized = settings.window_maximized;

    gpui_platform::application()
        .with_assets(BrowserAssets)
        .run(move |cx: &mut App| {
            let _ = cx.text_system().add_fonts(vec![
                Cow::Borrowed(OPEN_SANS_REGULAR),
                Cow::Borrowed(OPEN_SANS_SEMIBOLD),
                Cow::Borrowed(OPEN_SANS_BOLD),
                Cow::Borrowed(OPEN_SANS_ITALIC),
            ]);
            cx.bind_keys([
                KeyBinding::new("f5", ReloadPage, Some("Browser")),
                KeyBinding::new("ctrl-l", FocusAddressBar, Some("Browser")),
                KeyBinding::new("ctrl-shift-t", ReopenClosedTab, Some("Browser")),
                KeyBinding::new("ctrl-t", NewTab, Some("Browser")),
                KeyBinding::new("ctrl-w", CloseTab, Some("Browser")),
                KeyBinding::new("ctrl-f", OpenFindBar, Some("Browser")),
                KeyBinding::new("ctrl-=", ZoomIn, Some("Browser")),
                KeyBinding::new("ctrl-+", ZoomIn, Some("Browser")),
                KeyBinding::new("ctrl--", ZoomOut, Some("Browser")),
                KeyBinding::new("ctrl-0", ZoomReset, Some("Browser")),
                KeyBinding::new("f12", OpenDevTools, Some("Browser")),
                KeyBinding::new("ctrl-shift-i", OpenDevTools, Some("Browser")),
                KeyBinding::new("ctrl-shift-p", OpenCommandPalette, Some("Browser")),
                KeyBinding::new("ctrl-j", OpenDownloads, Some("Browser")),
            ]);

            let win_bounds = if is_embedded {
                WindowBounds::Windowed(bounds(point(px(0.0), px(0.0)), size(px(800.0), px(600.0))))
            } else if maximized {
                WindowBounds::Maximized(Bounds::centered(None, size(px(width), px(height)), cx))
            } else if let (Some(x), Some(y)) = (settings.window_x, settings.window_y) {
                WindowBounds::Windowed(bounds(
                    point(px(x as f32), px(y as f32)),
                    size(px(width), px(height)),
                ))
            } else {
                WindowBounds::Windowed(Bounds::centered(None, size(px(width), px(height)), cx))
            };

            let opts = WindowOptions {
                window_bounds: Some(win_bounds),
                titlebar: Some(TitlebarOptions {
                    title: Some(SharedString::from("RustNavigator")),
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_min_size: if is_embedded {
                    Some(size(px(120.0), px(100.0)))
                } else {
                    Some(size(px(400.0), px(300.0)))
                },
                ..Default::default()
            };

            let embed_for_view = embed.clone();
            let paths_for_view = paths.clone();
            let open_task = cx.open_window(opts, move |window, cx| {
                cx.new(|cx| BrowserView::new(embed_for_view, paths_for_view, window, cx))
            });
            cx.spawn(async move |cx| match open_task.await {
                Ok(_) => {
                    if !is_embedded {
                        let _ = cx.update(|cx| cx.activate(true));
                    }
                }
                Err(err) => {
                    append_crash_log(is_embedded, &format!("open_window failed: {err:#}"));
                    let _ = cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
}
