use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::RefCell;
use std::collections::HashMap;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};

thread_local! {
    static POPUP_CONTROLLERS: RefCell<HashMap<isize, ICoreWebView2Controller>> =
        RefCell::new(HashMap::new());
}

pub fn register_popup_controller(hwnd: HWND, controller: ICoreWebView2Controller) {
    POPUP_CONTROLLERS.with(|m| {
        m.borrow_mut().insert(hwnd.0 as isize, controller);
    });
}

pub fn close_popup_window(hwnd: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    POPUP_CONTROLLERS.with(|m| {
        m.borrow_mut().remove(&(hwnd.0 as isize));
    });
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

pub fn hwnd_from_window(window: &Window) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

pub fn is_ctrl_pressed() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};
    unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 }
}

pub fn is_shift_pressed() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
    unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 }
}

/// Reclaims Win32 keyboard focus back to the GPUI parent HWND (needed after clicking inside a WebView2 child HWND).
pub fn focus_window_hwnd(window: &Window) {
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    if let Some(hwnd) = hwnd_from_window(window) {
        unsafe {
            let _ = SetFocus(Some(hwnd));
        }
    }
}

pub fn create_popup_hwnd(width: i32, height: i32, title: &str) -> Option<HWND> {
    use std::sync::Once;
    use windows::core::PCWSTR;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, LoadCursorW, RegisterClassW, ShowWindow, CS_HREDRAW, CS_VREDRAW,
        CW_USEDEFAULT, IDC_ARROW, SW_SHOW, WINDOW_EX_STYLE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
        WS_VISIBLE,
    };

    static REGISTER: Once = Once::new();
    let class_name: Vec<u16> = "RustNavigatorPopup\0".encode_utf16().collect();

    unsafe {
        let hinstance = GetModuleHandleW(None).ok()?;
        REGISTER.call_once(|| {
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(popup_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
        });

        let title_w: Vec<u16> = format!("{title}\0").encode_utf16().collect();
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            width.max(320),
            height.max(240),
            None,
            None,
            Some(hinstance.into()),
            None,
        )
        .ok()?;
        set_window_icon_from_resource(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        Some(hwnd)
    }
}

unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, GetClientRect, WM_DESTROY, WM_SIZE,
    };

    match msg {
        WM_SIZE => {
            let ctrl = POPUP_CONTROLLERS.with(|m| m.borrow().get(&(hwnd.0 as isize)).cloned());
            if let Some(ctrl) = ctrl {
                let mut rect = RECT::default();
                if unsafe { GetClientRect(hwnd, &mut rect) }.is_ok() {
                    let _ = unsafe { ctrl.SetBounds(rect) };
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let ctrl = POPUP_CONTROLLERS.with(|m| m.borrow_mut().remove(&(hwnd.0 as isize)));
            if let Some(ctrl) = ctrl {
                let _ = unsafe { ctrl.Close() };
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub fn set_window_icon_from_resource(hwnd: HWND) {
    use windows::core::PCWSTR;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED,
        WM_SETICON,
    };

    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        let res_id = PCWSTR(1usize as *const u16);
        if let Ok(h_big) = LoadImageW(Some(hinstance.into()), res_id, IMAGE_ICON, 32, 32, LR_SHARED) {
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(h_big.0 as isize)),
            );
        }
        if let Ok(h_small) = LoadImageW(
            Some(hinstance.into()),
            res_id,
            IMAGE_ICON,
            16,
            16,
            LR_SHARED | LR_DEFAULTSIZE,
        ) {
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(h_small.0 as isize)),
            );
        }
    }
}

/// Reparents the GPUI top-level HWND into a Visual Studio Win32 container HWND as a borderless WS_CHILD.
pub fn reparent_into_container(hwnd: HWND, parent_hwnd: isize) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowLongPtrW, MoveWindow, SetParent, SetWindowLongPtrW, SetWindowPos,
        GWL_EXSTYLE, GWL_STYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER, WS_BORDER,
        WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_DLGFRAME, WS_EX_APPWINDOW,
        WS_EX_CLIENTEDGE, WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
        WS_THICKFRAME, WS_VISIBLE,
    };

    if parent_hwnd == 0 {
        return;
    }
    let parent = HWND(parent_hwnd as *mut _);
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let strip = WS_POPUP.0
            | WS_CAPTION.0
            | WS_THICKFRAME.0
            | WS_SYSMENU.0
            | WS_MINIMIZEBOX.0
            | WS_MAXIMIZEBOX.0
            | WS_BORDER.0
            | WS_DLGFRAME.0;
        let new_style = (style & !strip) | WS_CHILD.0 | WS_VISIBLE.0 | WS_CLIPCHILDREN.0 | WS_CLIPSIBLINGS.0;
        SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let strip_ex = WS_EX_APPWINDOW.0 | WS_EX_WINDOWEDGE.0 | WS_EX_CLIENTEDGE.0;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex_style & !strip_ex) as isize);

        let _ = SetParent(hwnd, Some(parent));

        let mut rc = RECT::default();
        if GetClientRect(parent, &mut rc).is_ok() {
            let w = (rc.right - rc.left).max(1);
            let h = (rc.bottom - rc.top).max(1);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            let _ = MoveWindow(hwnd, 0, 0, w, h, true);
        }
    }
}

/// Resizes an embedded child HWND to the given physical pixel dimensions.
pub fn resize_hwnd(hwnd: HWND, width: i32, height: i32) {
    use windows::Win32::UI::WindowsAndMessaging::MoveWindow;
    let w = width.max(1);
    let h = height.max(1);
    unsafe {
        let _ = MoveWindow(hwnd, 0, 0, w, h, true);
    }
}

/// Shows a native Windows Save File dialog and returns the selected path, or None if cancelled.
pub fn save_file_dialog(
    owner: Option<HWND>,
    title: &str,
    default_name: &str,
    filter_label: &str,
    filter_ext: &str,
) -> Option<std::path::PathBuf> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::UI::Controls::Dialogs::{
        GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    let mut file_buf = vec![0u16; 1024];
    let default_w: Vec<u16> = default_name.encode_utf16().collect();
    let copy_len = default_w.len().min(file_buf.len() - 1);
    file_buf[..copy_len].copy_from_slice(&default_w[..copy_len]);

    let filter_str = format!("{filter_label}\0*.{filter_ext}\0All Files (*.*)\0*.*\0\0");
    let filter_w: Vec<u16> = filter_str.encode_utf16().collect();
    let title_w: Vec<u16> = format!("{title}\0").encode_utf16().collect();
    let def_ext_w: Vec<u16> = format!("{filter_ext}\0").encode_utf16().collect();
    let init_dir_w: Option<Vec<u16>> = dirs::download_dir().map(|d| {
        let mut s: Vec<u16> = d.as_os_str().to_string_lossy().encode_utf16().collect();
        s.push(0);
        s
    });

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner.unwrap_or_default(),
        lpstrFilter: PCWSTR(filter_w.as_ptr()),
        nFilterIndex: 1,
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrInitialDir: init_dir_w
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null()),
        lpstrTitle: PCWSTR(title_w.as_ptr()),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        lpstrDefExt: PCWSTR(def_ext_w.as_ptr()),
        ..Default::default()
    };

    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    if ok.as_bool() {
        let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let path_str = String::from_utf16_lossy(&file_buf[..end]);
        if !path_str.is_empty() {
            return Some(std::path::PathBuf::from(path_str));
        }
    }
    None
}

/// Shows a native Windows Open File dialog and returns the selected path, or None if cancelled.
pub fn open_file_dialog(
    owner: Option<HWND>,
    title: &str,
    filter_label: &str,
    filter_pattern: &str,
) -> Option<std::path::PathBuf> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    let mut file_buf = vec![0u16; 2048];
    let filter_str = format!("{filter_label}\0{filter_pattern}\0All Files (*.*)\0*.*\0\0");
    let filter_w: Vec<u16> = filter_str.encode_utf16().collect();
    let title_w: Vec<u16> = format!("{title}\0").encode_utf16().collect();
    let init_dir_w: Option<Vec<u16>> = dirs::download_dir().map(|d| {
        let mut s: Vec<u16> = d.as_os_str().to_string_lossy().encode_utf16().collect();
        s.push(0);
        s
    });

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner.unwrap_or_default(),
        lpstrFilter: PCWSTR(filter_w.as_ptr()),
        nFilterIndex: 1,
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrInitialDir: init_dir_w
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null()),
        lpstrTitle: PCWSTR(title_w.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok.as_bool() {
        let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let path_str = String::from_utf16_lossy(&file_buf[..end]);
        if !path_str.is_empty() {
            return Some(std::path::PathBuf::from(path_str));
        }
    }
    None
}

/// Shows the native folder picker and returns the chosen folder.
pub fn pick_folder_dialog(owner: Option<HWND>, title: &str) -> Option<std::path::PathBuf> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{
        SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS,
        BROWSEINFOW,
    };
    let title_w: Vec<u16> = format!("{title}\0").encode_utf16().collect();
    let bi = BROWSEINFOW {
        hwndOwner: owner.unwrap_or_default(),
        lpszTitle: PCWSTR(title_w.as_ptr()),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        ..Default::default()
    };
    let pidl = unsafe { SHBrowseForFolderW(&bi) };
    if pidl.is_null() {
        return None;
    }
    let mut buf = [0u16; 260];
    let ok = unsafe { SHGetPathFromIDListW(pidl, &mut buf) };
    unsafe {
        windows::Win32::System::Com::CoTaskMemFree(Some(pidl as *const _));
    }
    if ok.as_bool() {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..end]);
        if !s.is_empty() {
            return Some(std::path::PathBuf::from(s));
        }
    }
    None
}

fn shell_open(owner: Option<HWND>, file: &str, params: Option<&str>) {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let file_w: Vec<u16> = format!("{file}\0").encode_utf16().collect();
    let op_w: Vec<u16> = "open\0".encode_utf16().collect();
    let params_w: Option<Vec<u16>> = params.map(|p| format!("{p}\0").encode_utf16().collect());
    unsafe {
        let _ = ShellExecuteW(
            owner,
            PCWSTR(op_w.as_ptr()),
            PCWSTR(file_w.as_ptr()),
            params_w
                .as_ref()
                .map(|v| PCWSTR(v.as_ptr()))
                .unwrap_or(PCWSTR::null()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Opens a downloaded file with its default application.
pub fn open_path(owner: Option<HWND>, path: &str) {
    if !path.is_empty() {
        shell_open(owner, path, None);
    }
}

/// Opens File Explorer with the file selected, or the folder itself if the file is gone.
pub fn show_in_folder(owner: Option<HWND>, path: &str) {
    if path.is_empty() {
        return;
    }
    if std::path::Path::new(path).exists() {
        shell_open(owner, "explorer.exe", Some(&format!("/select,\"{path}\"")));
    } else if let Some(parent) = std::path::Path::new(path).parent() {
        shell_open(owner, &parent.to_string_lossy(), None);
    }
}
