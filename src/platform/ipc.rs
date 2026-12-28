use crossbeam_channel::{unbounded, Receiver, Sender};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Launch configuration for Visual Studio VSIX embedded mode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EmbedConfig {
    pub parent_hwnd: Option<isize>,
    pub bg: Option<String>,
    pub fg: Option<String>,
    pub accent: Option<String>,
    pub ipc_pipe: Option<String>,
}

impl EmbedConfig {
    pub fn from_env() -> Self {
        Self::parse_args(std::env::args().skip(1))
    }

    pub fn parse_args<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let items: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
        let mut cfg = Self::default();
        let mut i = 0;
        while i < items.len() {
            match items[i].as_str() {
                "--embed" => {
                    if let Some(val) = items.get(i + 1) {
                        cfg.parent_hwnd = parse_hwnd_value(val);
                        i += 1;
                    }
                }
                "--bg" => {
                    if let Some(val) = items.get(i + 1) {
                        cfg.bg = Some(val.clone());
                        i += 1;
                    }
                }
                "--fg" => {
                    if let Some(val) = items.get(i + 1) {
                        cfg.fg = Some(val.clone());
                        i += 1;
                    }
                }
                "--accent" => {
                    if let Some(val) = items.get(i + 1) {
                        cfg.accent = Some(val.clone());
                        i += 1;
                    }
                }
                "--ipc" => {
                    if let Some(val) = items.get(i + 1) {
                        if !val.trim().is_empty() {
                            cfg.ipc_pipe = Some(val.trim().to_string());
                        }
                        i += 1;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        cfg
    }

    pub fn is_embedded(&self) -> bool {
        self.parent_hwnd.is_some_and(|h| h != 0)
    }

    pub fn vs_theme_colors(&self) -> (&str, &str, &str) {
        (
            self.bg.as_deref().unwrap_or("#252526"),
            self.fg.as_deref().unwrap_or("#F1F1F1"),
            self.accent.as_deref().unwrap_or("#007ACC"),
        )
    }
}

pub fn parse_hwnd_value(raw: &str) -> Option<isize> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let val = if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        isize::from_str_radix(hex, 16).ok()?
    } else {
        s.parse::<isize>().ok()?
    };
    if val != 0 {
        Some(val)
    } else {
        None
    }
}

/// Commands received from the Visual Studio extension over the Named Pipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum IpcCommand {
    SetTheme {
        bg: String,
        fg: String,
        accent: String,
    },
    Navigate {
        url: String,
    },
    NewTab {
        #[serde(default)]
        url: Option<String>,
    },
    Back,
    Forward,
    Reload,
    Stop,
    Home,
    CloseTab {
        #[serde(default)]
        id: Option<u64>,
    },
    SelectTab {
        id: u64,
    },
    OpenSettings,
    SetHomePage {
        url: String,
    },
    ApplyProxy,
    Resize {
        width: i32,
        height: i32,
    },
}

/// Events sent from RustNavigator to the Visual Studio extension over the Named Pipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum IpcOutbound {
    Ready,
    TitleChanged { title: String },
    UrlChanged { url: String },
    FocusChanged { focused: bool },
}

/// Parses one newline-delimited JSON IPC message. Supports both `"type"` and `"cmd"` as discriminator.
pub fn parse_ipc_command(line: &str) -> Option<IpcCommand> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(cmd) = serde_json::from_str::<IpcCommand>(trimmed) {
        return Some(cmd);
    }
    let mut val: Value = serde_json::from_str(trimmed).ok()?;
    let obj = val.as_object_mut()?;
    if !obj.contains_key("type") {
        if let Some(cmd_name) = obj.remove("cmd") {
            obj.insert("type".to_string(), cmd_name);
        }
    }
    serde_json::from_value::<IpcCommand>(val).ok()
}

pub fn serialize_ipc_outbound(msg: &IpcOutbound) -> Option<String> {
    serde_json::to_string(msg).ok()
}

/// Duplex Named Pipe client using overlapped Win32 I/O so reads and writes never deadlock each other.
pub struct IpcClient {
    rx: Receiver<IpcCommand>,
    tx: Sender<String>,
}

impl IpcClient {
    pub fn try_recv(&self) -> Option<IpcCommand> {
        self.rx.try_recv().ok()
    }

    pub fn send(&self, msg: &IpcOutbound) {
        if let Some(line) = serialize_ipc_outbound(msg) {
            let _ = self.tx.send(line);
        }
    }

    #[cfg(windows)]
    pub fn connect(pipe_name: &str) -> Option<Self> {
        use std::sync::Arc;
        use std::time::Duration;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{
            CloseHandle, GetLastError, ERROR_IO_PENDING, HANDLE, INVALID_HANDLE_VALUE,
        };
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_OVERLAPPED,
            FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_NONE, OPEN_EXISTING,
        };
        use windows::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};
        use windows::Win32::System::Threading::CreateEventW;

        struct PipeHandle(HANDLE);
        unsafe impl Send for PipeHandle {}
        unsafe impl Sync for PipeHandle {}
        impl Drop for PipeHandle {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }

        let full_name = if pipe_name.starts_with(r"\\.\pipe\") {
            pipe_name.to_string()
        } else {
            format!(r"\\.\pipe\{pipe_name}")
        };
        let wide: Vec<u16> = full_name.encode_utf16().chain(std::iter::once(0)).collect();

        let mut handle = INVALID_HANDLE_VALUE;
        for _ in 0..40 {
            let res = unsafe {
                CreateFileW(
                    PCWSTR(wide.as_ptr()),
                    (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_OVERLAPPED.0),
                    None,
                )
            };
            if let Ok(h) = res {
                if h != INVALID_HANDLE_VALUE {
                    handle = h;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }

        if handle == INVALID_HANDLE_VALUE {
            return None;
        }

        let shared = Arc::new(PipeHandle(handle));
        let (in_tx, in_rx) = unbounded::<IpcCommand>();
        let (out_tx, out_rx) = unbounded::<String>();

        // Reader thread
        let reader_handle = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("rn-ipc-reader".into())
            .spawn(move || {
                let Ok(ev) = (unsafe { CreateEventW(None, true, false, None) }) else {
                    return;
                };
                let mut buf = [0u8; 4096];
                let mut line_buf = Vec::<u8>::with_capacity(1024);

                loop {
                    let mut ov = OVERLAPPED {
                        hEvent: ev,
                        ..Default::default()
                    };
                    let mut n: u32 = 0;
                    let ok = unsafe {
                        ReadFile(
                            reader_handle.0,
                            Some(&mut buf),
                            Some(&mut n),
                            Some(&mut ov),
                        )
                    };
                    let bytes_read = match ok {
                        Ok(()) => n as usize,
                        Err(_) => {
                            if unsafe { GetLastError() } == ERROR_IO_PENDING {
                                let mut transferred: u32 = 0;
                                if unsafe {
                                    GetOverlappedResult(reader_handle.0, &ov, &mut transferred, true)
                                }
                                .is_err()
                                {
                                    break;
                                }
                                transferred as usize
                            } else {
                                break;
                            }
                        }
                    };
                    if bytes_read == 0 {
                        break;
                    }
                    for &b in &buf[..bytes_read] {
                        if b == b'\n' {
                            if let Ok(s) = std::str::from_utf8(&line_buf) {
                                if let Some(cmd) = parse_ipc_command(s) {
                                    if in_tx.send(cmd).is_err() {
                                        unsafe {
                                            let _ = CloseHandle(ev);
                                        }
                                        return;
                                    }
                                }
                            }
                            line_buf.clear();
                        } else if b != b'\r' {
                            line_buf.push(b);
                        }
                    }
                }
                unsafe {
                    let _ = CloseHandle(ev);
                }
            })
            .ok();

        // Writer thread
        let writer_handle = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("rn-ipc-writer".into())
            .spawn(move || {
                let Ok(ev) = (unsafe { CreateEventW(None, true, false, None) }) else {
                    return;
                };
                while let Ok(mut line) = out_rx.recv() {
                    line.push('\n');
                    let bytes = line.as_bytes();
                    let mut written_total = 0usize;
                    while written_total < bytes.len() {
                        let mut ov = OVERLAPPED {
                            hEvent: ev,
                            ..Default::default()
                        };
                        let mut n: u32 = 0;
                        let slice = &bytes[written_total..];
                        let ok = unsafe {
                            WriteFile(
                                writer_handle.0,
                                Some(slice),
                                Some(&mut n),
                                Some(&mut ov),
                            )
                        };
                        let step = match ok {
                            Ok(()) => n as usize,
                            Err(_) => {
                                if unsafe { GetLastError() } == ERROR_IO_PENDING {
                                    let mut transferred: u32 = 0;
                                    if unsafe {
                                        GetOverlappedResult(
                                            writer_handle.0,
                                            &ov,
                                            &mut transferred,
                                            true,
                                        )
                                    }
                                    .is_err()
                                    {
                                        unsafe {
                                            let _ = CloseHandle(ev);
                                        }
                                        return;
                                    }
                                    transferred as usize
                                } else {
                                    unsafe {
                                        let _ = CloseHandle(ev);
                                    }
                                    return;
                                }
                            }
                        };
                        if step == 0 {
                            break;
                        }
                        written_total += step;
                    }
                }
                unsafe {
                    let _ = CloseHandle(ev);
                }
            })
            .ok();

        Some(Self {
            rx: in_rx,
            tx: out_tx,
        })
    }

    #[cfg(not(windows))]
    pub fn connect(_pipe_name: &str) -> Option<Self> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embed_args_parse_decimal_and_hex_and_theme() {
        let cfg = EmbedConfig::parse_args([
            "--embed",
            "123456",
            "--bg",
            "#1E1E1E",
            "--fg",
            "#DCDCDC",
            "--accent",
            "#007ACC",
            "--ipc",
            "RustNavigatorVsix.abc123",
        ]);
        assert!(cfg.is_embedded());
        assert_eq!(cfg.parent_hwnd, Some(123456));
        assert_eq!(cfg.vs_theme_colors(), ("#1E1E1E", "#DCDCDC", "#007ACC"));
        assert_eq!(cfg.ipc_pipe.as_deref(), Some("RustNavigatorVsix.abc123"));

        let hex_cfg = EmbedConfig::parse_args(["--embed", "0x1E240"]);
        assert!(hex_cfg.is_embedded());
        assert_eq!(hex_cfg.parent_hwnd, Some(0x1E240));

        let standalone = EmbedConfig::parse_args(Vec::<&str>::new());
        assert!(!standalone.is_embedded());
        assert_eq!(standalone.parent_hwnd, None);
    }

    #[test]
    fn ipc_command_parses_type_and_cmd_variants() {
        let c1 = parse_ipc_command(
            r##"{"type":"setTheme","bg":"#252526","fg":"#F1F1F1","accent":"#007ACC"}"##,
        );
        assert_eq!(
            c1,
            Some(IpcCommand::SetTheme {
                bg: "#252526".into(),
                fg: "#F1F1F1".into(),
                accent: "#007ACC".into(),
            })
        );

        let c2 = parse_ipc_command(
            r##"{"cmd":"setTheme","bg":"#FFFFFF","fg":"#000000","accent":"#005A9E"}"##,
        );
        assert_eq!(
            c2,
            Some(IpcCommand::SetTheme {
                bg: "#FFFFFF".into(),
                fg: "#000000".into(),
                accent: "#005A9E".into(),
            })
        );

        let c3 = parse_ipc_command(r#"{"type":"navigate","url":"https://example.com"}"#);
        assert_eq!(
            c3,
            Some(IpcCommand::Navigate {
                url: "https://example.com".into()
            })
        );

        let c4 = parse_ipc_command(r#"{"cmd":"resize","width":900,"height":600}"#);
        assert_eq!(
            c4,
            Some(IpcCommand::Resize {
                width: 900,
                height: 600
            })
        );
    }

    #[test]
    fn ipc_outbound_serializes_cleanly() {
        let s = serialize_ipc_outbound(&IpcOutbound::TitleChanged {
            title: "Example".into(),
        })
        .unwrap();
        assert_eq!(s, r#"{"type":"titleChanged","title":"Example"}"#);

        let r = serialize_ipc_outbound(&IpcOutbound::Ready).unwrap();
        assert_eq!(r, r#"{"type":"ready"}"#);
    }
}
