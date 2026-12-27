use crate::config::EdgeSide;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, GetStockObject, DEFAULT_CHARSET, DEFAULT_GUI_FONT, HBRUSH,
    HGDIOBJ, WHITE_BRUSH,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, SendMessageW,
    SetWindowLongPtrW, SetWindowTextW, ShowWindow, BS_AUTOCHECKBOX, BS_PUSHBUTTON, GWLP_USERDATA,
    HMENU, SW_SHOW, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_HSCROLL, WM_SETFONT, WNDCLASSW,
    WS_CAPTION, WS_CHILD, WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

// Trackbar / Button / ComboBox messages
const TBM_SETRANGEMIN: u32 = 0x0407;
const TBM_SETRANGEMAX: u32 = 0x0408;
const TBM_SETPOS: u32 = 0x0405;
const TBM_GETPOS: u32 = 0x0400;
const BM_SETCHECK: u32 = 0x00F1;
const BM_GETCHECK: u32 = 0x00F0;
const CB_ADDSTRING: u32 = 0x0143;
const CB_RESETCONTENT: u32 = 0x014B;
const CB_SETCURSEL: u32 = 0x014E;
const CB_GETCURSEL: u32 = 0x0147;
const CBS_DROPDOWNLIST: u32 = 0x0003;

const ID_SLIDER_OPACITY: usize = 2001;
const ID_SLIDER_WIDTH: usize = 2002;
const ID_CHK_AUTOSTART: usize = 2003;
const ID_BTN_SIDE: usize = 2004;
const ID_BTN_RESCAN: usize = 2005;
const ID_BTN_CLEAN_DEAD: usize = 2006;

const ID_BTN_COL_DARK: usize = 2010;
const ID_BTN_COL_BLUE: usize = 2011;
const ID_BTN_COL_GREEN: usize = 2012;
const ID_BTN_COL_WARM: usize = 2013;
const ID_BTN_COL_LIGHT: usize = 2014;
const ID_BTN_COL_CUSTOM: usize = 2015;
const ID_BTN_BG_IMG: usize = 2016;
const ID_BTN_BG_CLEAR: usize = 2017;

const ID_COMBO_CAT: usize = 2030;
const ID_BTN_CAT_NEW: usize = 2031;
const ID_BTN_CAT_RENAME: usize = 2032;
const ID_BTN_CAT_DELETE: usize = 2033;

const ID_BTN_CLOSE: usize = 2020;

pub enum SettingsAction {
    OpacityChanged(f32),
    WidthChanged(f32),
    ColorChanged(&'static str),
    CustomColor,
    BgImagePicked(String),
    BgImageCleared,
    ToggleSide,
    ToggleAutostart(bool),
    RescanDesktop,
    CleanDeadItems,
    CatNew,
    CatRename(usize),
    CatDelete(usize),
    Closed,
}

pub struct SettingsInit {
    pub opacity: f32,
    pub width: f32,
    pub side: EdgeSide,
    pub autostart: bool,
    pub categories: Vec<String>,
    pub active_cat: usize,
    pub monitor_work_area: RECT,
}

struct SettingsState {
    lbl_opacity: HWND,
    lbl_width: HWND,
    slider_opacity: HWND,
    slider_width: HWND,
    chk_autostart: HWND,
    btn_side: HWND,
    combo_cat: HWND,
    hfont: isize,
    on_action: Box<dyn FnMut(SettingsAction)>,
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn side_button_label(side: EdgeSide) -> &'static str {
    match side {
        EdgeSide::Left => "停靠：左 → 右",
        EdgeSide::Right => "停靠：右 → 顶",
        EdgeSide::Top => "停靠：顶 → 左",
    }
}

unsafe fn set_text(hwnd: HWND, s: &str) {
    let w = to_wide(s);
    let _ = SetWindowTextW(hwnd, PCWSTR(w.as_ptr()));
}

pub fn pick_image_file(owner: HWND) -> Option<String> {
    unsafe {
        let mut buf = [0u16; 520];
        let filter: Vec<u16> =
            "图片文件 (*.png;*.jpg;*.jpeg;*.bmp)\0*.png;*.jpg;*.jpeg;*.bmp\0所有文件 (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST,
            ..Default::default()
        };
        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }
}

pub fn refresh_settings_categories(hwnd: HWND, categories: &[String], active_cat: usize) {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
        let Some(st) = ptr.as_mut() else {
            return;
        };
        SendMessageW(st.combo_cat, CB_RESETCONTENT, WPARAM(0), LPARAM(0));
        for name in categories {
            let w = to_wide(name);
            SendMessageW(
                st.combo_cat,
                CB_ADDSTRING,
                WPARAM(0),
                LPARAM(w.as_ptr() as isize),
            );
        }
        let sel = active_cat.min(categories.len().saturating_sub(1));
        SendMessageW(st.combo_cat, CB_SETCURSEL, WPARAM(sel), LPARAM(0));
    }
}

pub fn refresh_settings_side(hwnd: HWND, side: EdgeSide) {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
        if let Some(st) = ptr.as_mut() {
            set_text(st.btn_side, side_button_label(side));
        }
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
    match msg {
        WM_HSCROLL => {
            if let Some(st) = ptr.as_mut() {
                let src = HWND(lparam.0 as *mut _);
                let code = (wparam.0 & 0xFFFF) as u32;
                if src == st.slider_opacity {
                    let pos = SendMessageW(st.slider_opacity, TBM_GETPOS, WPARAM(0), LPARAM(0)).0;
                    let op = (pos as f32 / 100.0).clamp(0.15, 1.0);
                    set_text(st.lbl_opacity, &format!("背景不透明度：{pos}%"));
                    (st.on_action)(SettingsAction::OpacityChanged(op));
                } else if src == st.slider_width {
                    let pos = SendMessageW(st.slider_width, TBM_GETPOS, WPARAM(0), LPARAM(0)).0;
                    set_text(st.lbl_width, &format!("面板宽度：{pos} px"));
                    // Only resize SwapChain on release (TB_ENDTRACK=8 / TB_THUMBPOSITION=4) or keyboard step,
                    // preventing 60+ synchronous ResizeBuffers calls per second while dragging!
                    if code != 5 /* TB_THUMBTRACK */ {
                        let w = (pos as f32).clamp(260.0, 440.0);
                        (st.on_action)(SettingsAction::WidthChanged(w));
                    }
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            if let Some(st) = ptr.as_mut() {
                let id = wparam.0 & 0xFFFF;
                match id {
                    ID_BTN_COL_DARK => (st.on_action)(SettingsAction::ColorChanged("#15171E")),
                    ID_BTN_COL_BLUE => (st.on_action)(SettingsAction::ColorChanged("#101828")),
                    ID_BTN_COL_GREEN => (st.on_action)(SettingsAction::ColorChanged("#0F1D1B")),
                    ID_BTN_COL_WARM => (st.on_action)(SettingsAction::ColorChanged("#1D1714")),
                    ID_BTN_COL_LIGHT => (st.on_action)(SettingsAction::ColorChanged("#F4F6FA")),
                    ID_BTN_COL_CUSTOM => (st.on_action)(SettingsAction::CustomColor),
                    ID_BTN_BG_IMG => {
                        if let Some(path) = pick_image_file(hwnd) {
                            (st.on_action)(SettingsAction::BgImagePicked(path));
                        }
                    }
                    ID_BTN_BG_CLEAR => (st.on_action)(SettingsAction::BgImageCleared),
                    ID_BTN_SIDE => (st.on_action)(SettingsAction::ToggleSide),
                    ID_CHK_AUTOSTART => {
                        let checked =
                            SendMessageW(st.chk_autostart, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == 1;
                        (st.on_action)(SettingsAction::ToggleAutostart(checked));
                    }
                    ID_BTN_RESCAN => (st.on_action)(SettingsAction::RescanDesktop),
                    ID_BTN_CLEAN_DEAD => (st.on_action)(SettingsAction::CleanDeadItems),
                    ID_BTN_CAT_NEW => (st.on_action)(SettingsAction::CatNew),
                    ID_BTN_CAT_RENAME => {
                        let sel = SendMessageW(st.combo_cat, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                        if sel >= 0 {
                            (st.on_action)(SettingsAction::CatRename(sel as usize));
                        }
                    }
                    ID_BTN_CAT_DELETE => {
                        let sel = SendMessageW(st.combo_cat, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                        if sel >= 0 {
                            (st.on_action)(SettingsAction::CatDelete(sel as usize));
                        }
                    }
                    ID_BTN_CLOSE => {
                        let _ = DestroyWindow(hwnd);
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            if !ptr.is_null() {
                let mut st = Box::from_raw(ptr);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                if st.hfont != 0 {
                    let _ = DeleteObject(HGDIOBJ(st.hfont as *mut _));
                }
                (st.on_action)(SettingsAction::Closed);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Opens a lightweight native Win32 settings window centered on the active/external monitor.
/// Completely destroyed when closed (0 MB idle overhead).
pub fn open_settings_window(
    owner: HWND,
    init: SettingsInit,
    on_action: Box<dyn FnMut(SettingsAction)>,
) -> Option<HWND> {
    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let class_name = w!("EdgeShelfSettingsWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name,
            hbrBackground: HBRUSH(GetStockObject(WHITE_BRUSH).0),
            ..Default::default()
        };
        let _ = windows::Win32::UI::WindowsAndMessaging::RegisterClassW(&wc);

        let win_w = 406;
        let win_h = 446;
        let wa = init.monitor_work_area;
        let x = wa.left + ((wa.right - wa.left) - win_w) / 2;
        let y = wa.top + ((wa.bottom - wa.top) - win_h) / 2;

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST,
            class_name,
            w!("EdgeShelf 设置"),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            x,
            y,
            win_w,
            win_h,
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

        let make_ctrl =
            |class: PCWSTR, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, id: usize| {
                let tw = to_wide(text);
                let ctrl = CreateWindowExW(
                    Default::default(),
                    class,
                    PCWSTR(tw.as_ptr()),
                    WS_CHILD
                        | WS_VISIBLE
                        | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(style),
                    x,
                    y,
                    w,
                    h,
                    hwnd,
                    HMENU(id as *mut _),
                    hinstance,
                    None,
                )
                .ok();
                if let Some(c) = ctrl {
                    SendMessageW(c, WM_SETFONT, font_param, LPARAM(1));
                }
                ctrl.unwrap_or_default()
            };

        let op_pct = (init.opacity * 100.0).round() as i32;
        let lbl_opacity = make_ctrl(
            w!("STATIC"),
            &format!("背景不透明度：{op_pct}%"),
            0,
            20,
            16,
            340,
            20,
            0,
        );
        let slider_opacity = make_ctrl(
            w!("msctls_trackbar32"),
            "",
            0x0001 | WS_TABSTOP.0,
            16,
            38,
            358,
            28,
            ID_SLIDER_OPACITY,
        );
        SendMessageW(slider_opacity, TBM_SETRANGEMIN, WPARAM(1), LPARAM(15));
        SendMessageW(slider_opacity, TBM_SETRANGEMAX, WPARAM(1), LPARAM(100));
        SendMessageW(slider_opacity, TBM_SETPOS, WPARAM(1), LPARAM(op_pct as isize));

        let w_val = init.width.round() as i32;
        let lbl_width = make_ctrl(
            w!("STATIC"),
            &format!("面板宽度：{w_val} px"),
            0,
            20,
            74,
            340,
            20,
            0,
        );
        let slider_width = make_ctrl(
            w!("msctls_trackbar32"),
            "",
            0x0001 | WS_TABSTOP.0,
            16,
            96,
            358,
            28,
            ID_SLIDER_WIDTH,
        );
        SendMessageW(slider_width, TBM_SETRANGEMIN, WPARAM(1), LPARAM(260));
        SendMessageW(slider_width, TBM_SETRANGEMAX, WPARAM(1), LPARAM(440));
        SendMessageW(slider_width, TBM_SETPOS, WPARAM(1), LPARAM(w_val as isize));

        make_ctrl(w!("STATIC"), "背景配色与背景图：", 0, 20, 134, 220, 20, 0);
        make_ctrl(w!("BUTTON"), "炭黑", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 20, 158, 66, 28, ID_BTN_COL_DARK);
        make_ctrl(w!("BUTTON"), "午夜蓝", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 92, 158, 68, 28, ID_BTN_COL_BLUE);
        make_ctrl(w!("BUTTON"), "墨绿", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 166, 158, 66, 28, ID_BTN_COL_GREEN);
        make_ctrl(w!("BUTTON"), "暖棕", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 238, 158, 66, 28, ID_BTN_COL_WARM);
        make_ctrl(w!("BUTTON"), "浅白", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 310, 158, 64, 28, ID_BTN_COL_LIGHT);

        make_ctrl(w!("BUTTON"), "自定义颜色...", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 20, 194, 112, 28, ID_BTN_COL_CUSTOM);
        make_ctrl(w!("BUTTON"), "选择背景图...", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 140, 194, 120, 28, ID_BTN_BG_IMG);
        make_ctrl(w!("BUTTON"), "清除背景图", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 268, 194, 106, 28, ID_BTN_BG_CLEAR);

        // Category management section
        make_ctrl(w!("STATIC"), "分类管理：", 0, 20, 236, 180, 20, 0);
        let combo_cat = make_ctrl(
            w!("COMBOBOX"),
            "",
            CBS_DROPDOWNLIST | WS_TABSTOP.0 | 0x0020_0000, // WS_VSCROLL
            20,
            260,
            154,
            180,
            ID_COMBO_CAT,
        );
        make_ctrl(w!("BUTTON"), "新建", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 182, 259, 58, 27, ID_BTN_CAT_NEW);
        make_ctrl(w!("BUTTON"), "重命名", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 246, 259, 64, 27, ID_BTN_CAT_RENAME);
        make_ctrl(w!("BUTTON"), "删除", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 316, 259, 58, 27, ID_BTN_CAT_DELETE);

        let chk_autostart = make_ctrl(
            w!("BUTTON"),
            "开机自动启动 EdgeShelf",
            BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
            20,
            306,
            206,
            24,
            ID_CHK_AUTOSTART,
        );
        SendMessageW(
            chk_autostart,
            BM_SETCHECK,
            WPARAM(if init.autostart { 1 } else { 0 }),
            LPARAM(0),
        );

        let btn_side = make_ctrl(
            w!("BUTTON"),
            side_button_label(init.side),
            BS_PUSHBUTTON as u32 | WS_TABSTOP.0,
            234,
            303,
            140,
            28,
            ID_BTN_SIDE,
        );

        make_ctrl(w!("BUTTON"), "增量扫描桌面", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 20, 348, 122, 30, ID_BTN_RESCAN);
        make_ctrl(w!("BUTTON"), "清理失效图标", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 150, 348, 122, 30, ID_BTN_CLEAN_DEAD);
        make_ctrl(w!("BUTTON"), "完成", BS_PUSHBUTTON as u32 | WS_TABSTOP.0, 290, 348, 84, 30, ID_BTN_CLOSE);

        let state = Box::new(SettingsState {
            lbl_opacity,
            lbl_width,
            slider_opacity,
            slider_width,
            chk_autostart,
            btn_side,
            combo_cat,
            hfont: if hfont.is_invalid() { 0 } else { hfont.0 as isize },
            on_action,
        });
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
        refresh_settings_categories(hwnd, &init.categories, init.active_cat);

        let _ = ShowWindow(hwnd, SW_SHOW);
        Some(hwnd)
    }
}
