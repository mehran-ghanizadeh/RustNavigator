# Changelog

All notable changes to RustNavigator will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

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

[Unreleased]: https://github.com/mehran-ghanizadeh/RustNavigator/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/mehran-ghanizadeh/RustNavigator/releases/tag/v1.0.0
