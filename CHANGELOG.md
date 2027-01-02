# Changelog

All notable changes to RustNavigator will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

## [1.2.0] - 2027-01-02

### Added

- **Command palette** (`Ctrl+Shift+P`, also available from the hamburger menu as **Command palette**): a centered floating panel near the top of the window with a search field and a scrollable list of about 10 rows. Each row shows an icon (command icon or site favicon), a title, a secondary line, a small type badge (Command, Tab, Bookmark or History) and a right-aligned shortcut hint.
- Palette sources: browser commands (new tab, close tab, reopen closed tab, reload, back, forward, home page, focus address bar, find in page, zoom in/out/reset, save screenshot, save page as PDF, developer tools, bookmark or unbookmark this page, show or hide the bookmarks bar, switch Compact/Comfort density, switch horizontal/vertical tabs, toggle mobile view, toggle light/dark theme, open settings and check for updates), open tabs, bookmarks and browsing history. Commands that do not apply right now (for example Back with no history) are shown dimmed, and theme and update commands are hidden in the Visual Studio embedded mode.
- Fuzzy matching with subsequence search, bonuses for prefix and word-start matches and consecutive characters, and multi-word queries where every word must match. Results are ranked across all sources.
- Prefix filters: `>` limits results to commands, `@` to open tabs, `*` to bookmarks and `#` to history. With an empty query the palette lists commands followed by the open tabs.
- Palette keys: `Up`/`Down` move the selection with wrapping, `PageUp`/`PageDown` jump by a page, `Enter` or a click runs the selected row, and `Esc` or a click outside closes the palette. Hovering highlights a row, and the list scrolls to keep the selection visible.
- `Ctrl+Shift+P` also opens the palette while a web page has keyboard focus; the page is hidden behind the palette and keyboard focus moves to the palette search field.
- **Export and import of settings and bookmarks** (Settings -> General -> **Export and import**): **Export…** writes a single JSON backup (`RustNavigator-backup-YYYYMMDD.json`) containing a format version, the app version, all settings, bookmarks with their cached favicons and per-site zoom, with an optional **Include browsing history** checkbox. The saved proxy password is never written to the file. **Import…** validates the file, shows a preview with the bookmark, zoom, settings and history counts, and offers **Merge bookmarks** (duplicates detected by URL) or **Replace bookmarks**; imported settings are applied immediately, while the local proxy password and window placement are kept.
- **Bookmark HTML export and import**: **Export bookmarks** and **Import bookmarks** read and write the standard Netscape bookmark HTML format used by Chrome, Edge and Firefox (folders are flattened and duplicates skipped).
- **Download manager** (Settings -> Downloads, `Ctrl+J`, or the hamburger menu): each download shows a progress bar, received and total size, speed and estimated time remaining, with **Pause**, **Resume** (when the download can resume), **Cancel**, **Open file**, **Show in folder**, **Remove** and **Retry** for failed, interrupted or cancelled downloads, built on WebView2 `ICoreWebView2DownloadOperation`. A **Clear completed** button removes finished items, and the list is kept across restarts (downloads that were running when the app closed are shown as interrupted).
- **Download indicator** in the toolbar while downloads are active, showing the number of active downloads and their combined progress; clicking it opens Downloads.
- **Download settings**: a configurable download folder (defaults to the user's Downloads folder) and an **Ask where to save each file** option.
- Command palette entries for Downloads, clearing completed downloads, and the export and import actions.

### Changed

- Bumped package and VSIX manifest versions to `1.2.0`.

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

[Unreleased]: https://github.com/mehran-ghanizadeh/RustNavigator/compare/v1.2.0...HEAD
[1.2.0]: https://github.com/mehran-ghanizadeh/RustNavigator/compare/v1.1.0...v1.2.0
[1.1.0]: https://github.com/mehran-ghanizadeh/RustNavigator/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/mehran-ghanizadeh/RustNavigator/releases/tag/v1.0.0
