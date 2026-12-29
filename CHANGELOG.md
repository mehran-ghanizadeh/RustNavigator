# Changelog

All notable changes to RustNavigator will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

## [1.1.0] - 2026-12-29

### Added

- **Find in page** (`Ctrl+F`): compact find bar below the toolbar with live match counter (`n/m`), previous/next navigation (`Enter` and `Shift+Enter`), and `Esc` to close, powered by WebView2's native `ICoreWebView2Find` API with a JavaScript `window.find` fallback.
- **Per-site zoom** (`Ctrl+=` / `Ctrl++`, `Ctrl+-`, `Ctrl+0`, plus native `Ctrl+mouse wheel`): remembers zoom factor per host in `zoom.json`, reapplies it automatically on navigation, and shows a clickable zoom percentage badge in the address bar whenever zoom is not 100%.
- **Session restore**: automatically saves open tabs (URL, title, active tab, pinned state) on change and on exit into separate `session.json` files for standalone and embedded modes, with a Settings -> General option (**On startup**: *Restore previous session* or *Open home page*, defaulting to restore).
- **Address bar suggestions**: ranked autocomplete dropdown (up to 8 entries) combining bookmarks and browsing history with cached favicons, prioritizing prefix host matches, visit count and recency, with `Up`/`Down`, `Enter`, `Esc` and mouse selection while preserving HTTPS-first navigation and `Ctrl+Enter` expansion.
- **Screenshot, PDF export, and Developer Tools**: new hamburger-menu actions for **Save screenshot** (full-page PNG via DevTools Protocol `Page.captureScreenshot` with `CapturePreview` fallback), **Save page as PDF** (via `PrintToPdf`), and **Developer tools** (`F12` and `Ctrl+Shift+I`), saving through a native Windows Save File dialog with a confirmation banner.
- **Automatic updates from GitHub Releases** (standalone only, hidden in VSIX embedded mode): daily background check against `releases/latest`, an unobtrusive update banner with **Update** and **Later**, in-place self-update (`.old` swap and automatic restart + cleanup on next start), and Settings -> General controls for **Check for updates automatically** and **Check for updates**.

### Changed

- Bumped package and VSIX manifest versions to `1.1.0`.

## [1.0.0] - 2026-12-28

### Added

- Initial public release of RustNavigator, a Windows web browser built with Rust, GPUI and Microsoft Edge WebView2, distributed as a single executable with embedded icons, UI fonts and Persian web fonts.
- Frameless title bar with native dragging, snapping and double-click to maximize or restore. The bold **RustNavigator** brand uses a lighter accent color for "Rust" and is separated from the page title by a dash.
- Horizontal and vertical tabs with real site favicons, an animated loading bar, a new-tab `+` button immediately after the last tab, and the ability to reopen recently closed tabs.
- Navigation toolbar and hamburger menu with embedded SVG icons.
- Compact and Comfort interface density settings.
- System, Light and Dark themes with a configurable accent color in the standalone browser.
- UI font dropdown with independent scrolling and a visible scrollbar.
- Custom text inputs with click-to-caret placement, text selection, a 1 px blinking caret and a focus ring.
- Keyboard shortcuts: `F5` to reload, `Ctrl+L` to focus the address bar, `Ctrl+T` for a new tab, `Ctrl+W` to close the current tab and `Ctrl+Shift+T` to reopen a closed tab. These also work while the web page has focus.
- HTTPS-first navigation for addresses entered without a scheme, with automatic fallback to HTTP if the connection fails, and `Ctrl+Enter` address expansion.
- Bookmarks and a bookmarks bar showing site favicons, plus browsing history and downloads, persisted locally.
- Embedded Persian web fonts (Vazirmatn, Sahel, Samim and Estedad), extracted on first run and applied to web pages through the virtual `fontara.local` host.
- Mobile view for responsive layouts and pull-to-refresh.
- IP proxy support with credentials protected by Windows DPAPI.
- HttpFlowProxy with configurable header names, forwarding of POST request bodies, and cookie bridging with WebView2, including HttpOnly and domain cookies.
- Automatic detection of a Fixed-Version `WebView2Runtime` folder next to the executable, falling back to the system WebView2 Runtime.
- Crash logging to `crash.log`, written to the active profile's data directory.
- Visual Studio extension (VSIX) that hosts the browser in a dockable tool window using `--embed`, with an isolated profile, Named Pipe IPC and live synchronization of Visual Studio background, foreground and accent colors.
- GitHub Actions workflow that runs the tests and publishes `RustNavigator.exe` and `RustNavigator.vsix` to GitHub Releases on version tags or manual runs.

### Fixed

- Font dropdown scrolling no longer scrolls the Settings page behind it.
- Title bar double-click maximizes and restores the window in a single toggle.
- Clicking the address bar or another text input returns keyboard focus from the web page.
- The title bar icon is rendered sharply, and horizontal and vertical tab titles no longer clip Persian characters and dots.

[Unreleased]: https://github.com/mehran-ghanizadeh/RustNavigator/compare/v1.1.0...HEAD
[1.1.0]: https://github.com/mehran-ghanizadeh/RustNavigator/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/mehran-ghanizadeh/RustNavigator/releases/tag/v1.0.0
