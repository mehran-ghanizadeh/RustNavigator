# RustNavigator

**RustNavigator** is a fast, standalone web browser for Windows, built with **Rust**, [GPUI](https://www.gpui.rs/) and **Microsoft Edge WebView2**. It also ships as an optional **Visual Studio extension (VSIX)** that hosts the same browser in a dockable tool window and follows the active Visual Studio theme.

See the [Changelog](CHANGELOG.md) for release history.

The application is a single self-contained `.exe`: icons, UI fonts and Persian web fonts are embedded in the binary, so no extra files are needed next to it.

## Features

- **Frameless custom title bar** with native drag, snap, and double-click maximize/restore.
- **Horizontal and vertical tab layouts**, with real site favicons on tabs.
- **Compact and Comfort UI density** (Settings → Appearance).
- **System / Light / Dark themes** with a configurable accent color.
- **Live Visual Studio theme sync** in VSIX mode: background, foreground and accent colors are read from Visual Studio and updated instantly when the theme changes.
- **Bookmarks and bookmarks bar** with real site favicons.
- **Browsing history** and **downloads**.
- **Persian web font injection** via the virtual `fontara.local` host (Vazirmatn, Sahel, Samim, Estedad).
- **Mobile view** for testing responsive layouts.
- **Pull-to-refresh**.
- **Proxy support**: IP proxy with credentials protected by Windows **DPAPI**, and **HttpFlowProxy** with configurable request headers.
- **Smart URL handling**: addresses without a scheme open over `https://` first and fall back to `http://` if the connection fails.
- **Fixed-Version WebView2 auto-detection**: if a `WebView2Runtime` folder (directly, or containing a `Microsoft.WebView2.FixedVersionRuntime.*` subfolder) sits next to the executable, it is used; otherwise the system WebView2 Runtime is used.

## Requirements

- Windows 10 or Windows 11 (x64)
- [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) (preinstalled on Windows 11 and up-to-date Windows 10), or a Fixed-Version runtime folder next to the executable
- [Rust](https://rustup.rs/) (edition 2024) and the MSVC build tools
- For the VSIX: Visual Studio 2022 or later with the .NET desktop development workload, and the .NET SDK

## Building the standalone browser

```powershell
cargo build --release
cargo test
```

The executable is written to `target\release\RustNavigator.exe`.

> Note: a local `.cargo/config.toml` may override the Cargo `target-dir`. That file is intentionally not tracked in this repository.

## Building the Visual Studio VSIX

Build the browser first, then build the extension project, which bundles `RustNavigator.exe` into the package:

```powershell
cargo build --release
dotnet build vsix\RustNavigator.Vsix\RustNavigator.Vsix.csproj -c Release
```

The package is produced at `vsix\RustNavigator.Vsix\bin\Release\net472\RustNavigator.Vsix.vsix`.

If your release executable is in a different location, pass it explicitly:

```powershell
dotnet build vsix\RustNavigator.Vsix\RustNavigator.Vsix.csproj -c Release -p:RustNavigatorExePath=C:\path\to\RustNavigator.exe
```

### Installing the extension

1. Close Visual Studio.
2. Double-click the `.vsix` file (installs per user, no administrator rights required).
3. Open Visual Studio and choose **View → RustNavigator** (or **View → Other Windows → RustNavigator**).

In embedded mode the browser stores its profile under `%LOCALAPPDATA%\RustNavigator\embedded\`, separate from the standalone profile.

## Data locations

| Mode | Folder |
| --- | --- |
| Standalone | `%LOCALAPPDATA%\RustNavigator\` |
| Visual Studio (embedded) | `%LOCALAPPDATA%\RustNavigator\embedded\` |

Settings, bookmarks, history and downloads are stored as JSON files in these folders.

## Project layout

```
assets/                 Icons and embedded fonts
src/core/               Settings, storage, bookmarks, history, proxy and URL logic
src/platform/           Win32 helpers, theming, DPAPI, embedded-mode IPC
src/ui/                 GPUI user interface
src/webview/            WebView2 integration, HttpFlowProxy, pull-to-refresh
vsix/RustNavigator.Vsix Visual Studio extension project
```
