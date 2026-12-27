use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, GetStockObject, DEFAULT_CHARSET, DEFAULT_GUI_FONT, HBRUSH,
    WHITE_BRUSH,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, RegisterClassW,
    SendMessageW, SetWindowLongPtrW, ShowWindow, TranslateMessage, BS_DEFPUSHBUTTON,
    BS_PUSHBUTTON, ES_AUTOHSCROLL, GWLP_USERDATA, HMENU, MSG, SW_SHOW, WM_CLOSE, WM_COMMAND,
    WM_DESTROY, WM_SETFONT, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_POPUP, WS_SYSMENU,
    WS_TABSTOP, WS_VISIBLE,
};

const ID_EDIT: usize = 1001;
const ID_OK: usize = 1002;
const ID_CANCEL: usize = 1003;

struct DialogState {
    edit: HWND,
    done: bool,
    accepted: bool,
    result_text: String,
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

unsafe extern "system" fn dlg_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DialogState;
    match msg {
        WM_COMMAND => {
            if let Some(st) = ptr.as_mut() {
                let id = wparam.0 & 0xFFFF;
                if id == ID_OK {
                    let len = GetWindowTextLengthW(st.edit);
                    if len > 0 {
                        let mut buf = vec![0u16; (len + 1) as usize];
                        let got = GetWindowTextW(st.edit, &mut buf);
                        st.result_text =
                            String::from_utf16_lossy(&buf[..got as usize]).trim().to_string();
                    }
                    st.accepted = true;
                    st.done = true;
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                } else if id == ID_CANCEL {
                    st.accepted = false;
                    st.done = true;
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            if let Some(st) = ptr.as_mut() {
                st.accepted = false;
                st.done = true;
            }
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn prompt_text(owner: HWND, title: &str, label: &str, initial: &str) -> Option<String> {
    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let class_name = w!("EdgeShelfInputDialog");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(dlg_proc),
            hInstance: hinstance,
            lpszClassName: class_name,
            hbrBackground: HBRUSH(GetStockObject(WHITE_BRUSH).0),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let w_dlg = 340;
        let h_dlg = 160;
        let mut rc = RECT::default();
        let _ = GetWindowRect(owner, &mut rc);
        let x = (rc.left + 320).max(80);
        let y = (rc.top + 160).max(80);

        let title_w = to_wide(title);
        let hwnd = CreateWindowExW(
            windows::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST
                | windows::Win32::UI::WindowsAndMessaging::WS_EX_DLGMODALFRAME,
            class_name,
            PCWSTR(title_w.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            x,
            y,
            w_dlg,
            h_dlg,
            owner,
            HMENU::default(),
            hinstance,
            None,
        )
        .ok()?;

        let font_name = to_wide("Microsoft YaHei UI");
        let hfont = CreateFontW(
            -13,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            0,
            0,
            0,
            0,
            PCWSTR(font_name.as_ptr()),
        );
        let font_param = if !hfont.is_invalid() {
            WPARAM(hfont.0 as usize)
        } else {
            WPARAM(GetStockObject(DEFAULT_GUI_FONT).0 as usize)
        };

        let label_w = to_wide(label);
        let lbl = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            PCWSTR(label_w.as_ptr()),
            WS_CHILD | WS_VISIBLE,
            18,
            16,
            290,
            20,
            hwnd,
            HMENU::default(),
            hinstance,
            None,
        )
        .ok()?;
        SendMessageW(lbl, WM_SETFONT, font_param, LPARAM(1));

        let init_w = to_wide(initial);
        let edit = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            PCWSTR(init_w.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            18,
            42,
            288,
            26,
            hwnd,
            HMENU(ID_EDIT as *mut _),
            hinstance,
            None,
        )
        .ok()?;
        SendMessageW(edit, WM_SETFONT, font_param, LPARAM(1));
        SendMessageW(edit, 0x00B1 /* EM_SETSEL */, WPARAM(0), LPARAM(-1));

        let ok_btn = CreateWindowExW(
            Default::default(),
            w!("BUTTON"),
            w!("确定"),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
            142,
            82,
            78,
            28,
            hwnd,
            HMENU(ID_OK as *mut _),
            hinstance,
            None,
        )
        .ok()?;
        SendMessageW(ok_btn, WM_SETFONT, font_param, LPARAM(1));

        let cancel_btn = CreateWindowExW(
            Default::default(),
            w!("BUTTON"),
            w!("取消"),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
            228,
            82,
            78,
            28,
            hwnd,
            HMENU(ID_CANCEL as *mut _),
            hinstance,
            None,
        )
        .ok()?;
        SendMessageW(cancel_btn, WM_SETFONT, font_param, LPARAM(1));

        let mut state = DialogState {
            edit,
            done: false,
            accepted: false,
            result_text: String::new(),
        };
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut state as *mut _ as isize);

        let _ = EnableWindow(owner, false);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetFocus(edit);

        let mut msg = MSG::default();
        while !state.done {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 <= 0 {
                break;
            }
            if msg.message == 0x0100 /* WM_KEYDOWN */ {
                if msg.wParam.0 == 0x0D /* VK_RETURN */ {
                    let _ = SendMessageW(hwnd, WM_COMMAND, WPARAM(ID_OK), LPARAM(0));
                    continue;
                } else if msg.wParam.0 == 0x1B /* VK_ESCAPE */ {
                    let _ = SendMessageW(hwnd, WM_COMMAND, WPARAM(ID_CANCEL), LPARAM(0));
                    continue;
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = EnableWindow(owner, true);
        if !hfont.is_invalid() {
            let _ = DeleteObject(hfont);
        }

        if state.accepted && !state.result_text.is_empty() {
            Some(state.result_text)
        } else {
            None
        }
    }
}
