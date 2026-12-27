use crate::config::{AppItem, Category, Config, EdgeSide};
use crate::dialogs::prompt_text;
use crate::launcher::launch_path;
use crate::renderer::{AnimState, HitTarget, Renderer};
use crate::settings::{
    open_settings_window, refresh_settings_categories, refresh_settings_side, SettingsAction,
    SettingsInit,
};
use crate::spring::Spring;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Instant;
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, SetWindowRgn, HDC,
    HMONITOR, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, Shell_NotifyIconW, HDROP, NIF_ICON, NIF_MESSAGE,
    NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetWindowRect, KillTimer, LoadCursorW, LoadIconW, LoadImageW,
    MessageBoxW, PeekMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer,
    SetWindowPos, TrackPopupMenu, TranslateMessage, HICON, HMENU, HWND_TOPMOST, IDC_ARROW,
    IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE, LR_LOADFROMFILE, MB_ICONINFORMATION,
    MB_ICONWARNING, MB_OK, MB_YESNO, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, MSG, PM_REMOVE, SWP_NOACTIVATE, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
    WM_APP, WM_CAPTURECHANGED, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_DROPFILES, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONUP,
    WM_TIMER, WNDCLASSW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    WS_VISIBLE,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_TRAY: u32 = WM_APP + 1;
const TIMER_OPEN: usize = 1;
const TIMER_CLOSE: usize = 2;
const TIMER_SAVE: usize = 3;
const TIMER_ICON_POLL: usize = 4;

const CMD_TOGGLE: usize = 101;
const CMD_SIDE: usize = 102;
const CMD_PIN: usize = 103;
const CMD_AUTOSTART: usize = 104;
const CMD_SETTINGS: usize = 105;
const CMD_RELOAD: usize = 106;
const CMD_CONFIG: usize = 107;
const CMD_ABOUT: usize = 108;
const CMD_EXIT: usize = 109;

const CMD_OPEN_ITEM: usize = 200;
const CMD_RENAME_ITEM: usize = 201;
const CMD_CHANGE_ICON: usize = 202;
const CMD_REMOVE_ITEM: usize = 203;
const CMD_MOVE_BASE: usize = 400;

const CMD_CAT_NEW: usize = 300;
const CMD_CAT_RENAME: usize = 301;
const CMD_CAT_LEFT: usize = 302;
const CMD_CAT_RIGHT: usize = 303;
const CMD_CAT_DELETE: usize = 304;

const CMD_OPACITY_100: usize = 501;
const CMD_OPACITY_95: usize = 502;
const CMD_OPACITY_85: usize = 503;
const CMD_OPACITY_75: usize = 504;
const CMD_OPACITY_60: usize = 505;
const CMD_OPACITY_45: usize = 506;
const CMD_OPACITY_30: usize = 507;

const CMD_COLOR_DARK: usize = 521;
const CMD_COLOR_MIDNIGHT: usize = 522;
const CMD_COLOR_FOREST: usize = 523;
const CMD_COLOR_WARM: usize = 524;
const CMD_COLOR_LIGHT: usize = 525;
const CMD_COLOR_CUSTOM: usize = 526;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "EdgeShelf";

struct AppState {
    hwnd: HWND,
    cfg: Config,
    renderer: Renderer,
    spring: Spring,
    pill_x: Spring,
    pill_y: Spring,
    pill_w: Spring,
    page_x: Spring,
    page_opacity: Spring,
    scroll_spring: Spring,
    expanded: bool,
    hover: HitTarget,
    last_frame: Instant,
    tracking_leave: bool,
    pending_open: bool,
    pending_close: bool,
    animating: bool,
    config_dirty: bool,
    icon_poll_active: bool,
    tray_added: bool,
    tray_icon: Option<HICON>,
    dpi: f32,
    // In-panel drag reorder / cross-tab drop state
    press_item: Option<usize>,
    press_pos: (f32, f32),
    dragging: bool,
    drag_pos: (f32, f32),
    drop_insert_idx: Option<usize>,
    drop_tab_idx: Option<usize>,
    settings_hwnd: Option<HWND>,
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn load_app_icon() -> HICON {
    unsafe {
        if let Ok(mut exe_path) = std::env::current_exe() {
            exe_path.pop();
            let ico_path = exe_path.join("assets").join("edgeshelf.ico");
            if ico_path.exists() {
                let wide = to_wide(&ico_path.to_string_lossy());
                if let Ok(h) = LoadImageW(
                    None,
                    PCWSTR(wide.as_ptr()),
                    IMAGE_ICON,
                    0,
                    0,
                    LR_LOADFROMFILE | LR_DEFAULTSIZE,
                ) {
                    return HICON(h.0);
                }
            }
        }
        LoadIconW(None, IDI_APPLICATION).unwrap_or_default()
    }
}

fn is_autostart_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let subkey = to_wide(RUN_KEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut hkey).is_err()
        {
            return false;
        }
        let val = to_wide(RUN_VALUE);
        let ok = RegQueryValueExW(hkey, PCWSTR(val.as_ptr()), None, None, None, None).is_ok();
        let _ = RegCloseKey(hkey);
        ok
    }
}

fn set_autostart_enabled(enable: bool) {
    unsafe {
        let mut hkey = HKEY::default();
        let subkey = to_wide(RUN_KEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), 0, KEY_WRITE, &mut hkey)
            .is_err()
        {
            return;
        }
        let val = to_wide(RUN_VALUE);
        if enable {
            if let Ok(exe) = std::env::current_exe() {
                let quoted = format!("\"{}\"", exe.to_string_lossy());
                let wval = to_wide(&quoted);
                let bytes = std::slice::from_raw_parts(wval.as_ptr() as *const u8, wval.len() * 2);
                let _ = RegSetValueExW(hkey, PCWSTR(val.as_ptr()), 0, REG_SZ, Some(bytes));
            }
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(val.as_ptr()));
        }
        let _ = RegCloseKey(hkey);
    }
}

unsafe extern "system" fn collect_monitors_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let list = &mut *(data.0 as *mut Vec<HMONITOR>);
    list.push(hmon);
    BOOL(1)
}

/// Selects the active monitor work area. When an external (non-primary) monitor is connected,
/// prefers that external monitor so EdgeShelf stays visible and topmost on the external screen.
fn current_monitor_work_area(side: EdgeSide, panel_w_dip: f32, height_ratio: f32) -> (RECT, f32) {
    unsafe {
        let mut monitors: Vec<HMONITOR> = Vec::new();
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect_monitors_proc),
            LPARAM(&mut monitors as *mut _ as isize),
        );

        let mut chosen = None;
        for &m in &monitors {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(m, &mut mi).as_bool() && (mi.dwFlags & 1 /* MONITORINFOF_PRIMARY */) == 0
            {
                chosen = Some(m);
                break;
            }
        }

        let hmon = chosen.unwrap_or_else(|| {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY)
        });

        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(hmon, &mut mi);
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let dpi = dpi_x.max(96) as f32;
        let scale = dpi / 96.0;

        let wa = mi.rcWork;
        let wa_w = (wa.right - wa.left) as f32;
        let wa_h = (wa.bottom - wa.top) as f32;
        let (left, top, win_w, win_h) = match side {
            EdgeSide::Left => {
                let h = (wa_h * height_ratio.clamp(0.45, 0.94)) as i32;
                let w = ((panel_w_dip.max(260.0) + 28.0) * scale) as i32;
                (wa.left, wa.top + ((wa.bottom - wa.top) - h) / 2, w, h)
            }
            EdgeSide::Right => {
                let h = (wa_h * height_ratio.clamp(0.45, 0.94)) as i32;
                let w = ((panel_w_dip.max(260.0) + 28.0) * scale) as i32;
                (wa.right - w, wa.top + ((wa.bottom - wa.top) - h) / 2, w, h)
            }
            EdgeSide::Top => {
                let w = ((panel_w_dip.max(324.0) + 28.0) * scale).min(wa_w) as i32;
                let h = (wa_h * 0.62).clamp(320.0 * scale, 640.0 * scale) as i32;
                (wa.left + ((wa.right - wa.left) - w) / 2, wa.top, w, h)
            }
        };
        (
            RECT {
                left,
                top,
                right: left + win_w,
                bottom: top + win_h,
            },
            dpi,
        )
    }
}

const IDYES: i32 = 6;

fn is_on_desktop(path: &Path) -> bool {
    let p_low = path.to_string_lossy().to_ascii_lowercase();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let user_desk = PathBuf::from(profile)
            .join("Desktop")
            .to_string_lossy()
            .to_ascii_lowercase();
        if p_low.starts_with(&user_desk) {
            return true;
        }
    }
    p_low.starts_with(r"c:\users\public\desktop")
}

/// Restores shortcuts from a deleted category back to Desktop if they aren't already on Desktop.
fn restore_items_to_desktop(items: &[AppItem]) -> usize {
    let Ok(profile) = std::env::var("USERPROFILE") else {
        return 0;
    };
    let desktop = PathBuf::from(profile).join("Desktop");
    let mut restored = 0usize;
    for it in items {
        let src = Path::new(&it.path);
        if !src.exists() || is_on_desktop(src) {
            continue;
        }
        let ext = src
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "lnk" || ext == "url" {
            if let Some(fname) = src.file_name() {
                let dst = desktop.join(fname);
                if !dst.exists() && std::fs::copy(src, &dst).is_ok() {
                    restored += 1;
                }
            }
        }
    }
    restored
}

fn clean_dead_items(cfg: &mut Config) -> usize {
    let mut removed = 0usize;
    for cat in &mut cfg.categories {
        let before = cat.items.len();
        cat.items.retain(|it| Path::new(&it.path).exists());
        removed += before - cat.items.len();
    }
    if removed > 0 {
        let _ = cfg.save();
    }
    removed
}

fn category_labels(cfg: &Config) -> Vec<String> {
    cfg.categories
        .iter()
        .map(|c| format!("{} ({})", c.name, c.items.len()))
        .collect()
}

fn rescan_desktop_incremental(cfg: &mut Config) -> usize {
    let mut existing: HashSet<String> = HashSet::new();
    for cat in &cfg.categories {
        for it in &cat.items {
            existing.insert(it.path.to_ascii_lowercase());
        }
    }

    let mut dirs = Vec::new();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        dirs.push(PathBuf::from(profile).join("Desktop"));
    }
    dirs.push(PathBuf::from(r"C:\Users\Public\Desktop"));

    let mut added = 0usize;
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext != "lnk" && ext != "url" && ext != "exe" {
                continue;
            }
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if stem.to_ascii_lowercase().contains("edgeshelf") {
                continue;
            }
            let full = p.to_string_lossy().to_string();
            if existing.contains(&full.to_ascii_lowercase()) {
                continue;
            }
            existing.insert(full.to_ascii_lowercase());
            if let Some(cat) = cfg.categories.get_mut(cfg.active_category) {
                cat.items.push(AppItem {
                    name: stem.replace(" - 快捷方式", ""),
                    path: full,
                    icon: None,
                });
                added += 1;
            }
        }
    }
    if added > 0 {
        let _ = cfg.save();
    }
    added
}

impl AppState {
    fn sync_pill_targets(&mut self, snap: bool) {
        let layout = self
            .renderer
            .compute_layout(&self.cfg, self.spring.value, self.scroll_spring.value);
        if let Some(tab) = layout.tab_rects.get(self.cfg.active_category) {
            let rx = tab.x - layout.panel_rect.x;
            let ry = tab.y - layout.panel_rect.y;
            if snap {
                self.pill_x.value = rx;
                self.pill_x.target = rx;
                self.pill_x.velocity = 0.0;
                self.pill_y.value = ry;
                self.pill_y.target = ry;
                self.pill_y.velocity = 0.0;
                self.pill_w.value = tab.w;
                self.pill_w.target = tab.w;
                self.pill_w.velocity = 0.0;
            } else {
                self.pill_x.set_target(rx);
                self.pill_y.set_target(ry);
                self.pill_w.set_target(tab.w);
                self.wake_anim();
            }
        }
    }

    fn wake_anim(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
            self.animating = true;
        }
    }

    fn recover_renderer(&mut self) {
        let (rc, dpi) = current_monitor_work_area(
            self.cfg.side,
            self.cfg.panel_width,
            self.cfg.panel_height_ratio,
        );
        self.dpi = dpi;
        let w = (rc.right - rc.left).max(16) as u32;
        let h = (rc.bottom - rc.top).max(16) as u32;
        if let Ok(new_renderer) = Renderer::new(self.hwnd, w, h, dpi) {
            self.renderer = new_renderer;
        }
    }

    fn schedule_save(&mut self) {
        self.config_dirty = true;
        unsafe {
            let _ = SetTimer(self.hwnd, TIMER_SAVE, 350, None);
        }
    }

    fn flush_save(&mut self) {
        if self.config_dirty {
            self.config_dirty = false;
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_SAVE);
            }
            let _ = self.cfg.save();
        }
    }

    fn ensure_icons_queued(&mut self) {
        self.renderer.queue_icons(&self.cfg);
        let (_, pending) = self.renderer.poll_loaded_icons();
        if pending && !self.icon_poll_active {
            self.icon_poll_active = true;
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_ICON_POLL, 50, None);
            }
        }
    }

    fn request_redraw(&mut self) {
        if !self.animating {
            self.redraw();
        }
    }

    fn redraw(&mut self) {
        let layout = self
            .renderer
            .compute_layout(&self.cfg, self.spring.value, self.scroll_spring.value);
        if self.scroll_spring.target > layout.max_scroll {
            self.scroll_spring.target = layout.max_scroll;
        }
        if self.scroll_spring.value > layout.max_scroll {
            self.scroll_spring.value = layout.max_scroll;
        }
        let (_, pending) = self.renderer.poll_loaded_icons();
        if !pending && self.icon_poll_active {
            self.icon_poll_active = false;
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_ICON_POLL);
            }
        }
        let anim = AnimState {
            progress: self.spring.value,
            scroll_y: self.scroll_spring.value,
            pill_x: self.pill_x.value,
            pill_y: self.pill_y.value,
            pill_w: self.pill_w.value,
            page_offset_x: self.page_x.value,
            page_opacity: self.page_opacity.value,
            drag_item: if self.dragging { self.press_item } else { None },
            drag_pos: self.drag_pos,
            drop_insert_idx: self.drop_insert_idx,
            drop_tab_idx: self.drop_tab_idx,
        };
        if self.renderer.render(&self.cfg, &anim, self.hover).is_err() {
            // Auto-recover from DXGI_ERROR_DEVICE_REMOVED / display reset
            self.recover_renderer();
            self.ensure_icons_queued();
            let _ = self.renderer.render(&self.cfg, &anim, self.hover);
        }
    }

    fn apply_hit_region(&self, collapsed: bool) {
        unsafe {
            if collapsed {
                // Shrink clickable window region to ONLY the slim edge trigger strip
                // so ALL Windows desktop icons to its side stay 100% clickable & draggable!
                let layout = self
                    .renderer
                    .compute_layout(&self.cfg, 0.0, self.scroll_spring.value);
                let scale = self.dpi / 96.0;
                let hr = layout.handle_rect;
                let x0 = (hr.x * scale).floor() as i32;
                let y0 = (hr.y * scale).floor() as i32;
                let x1 = ((hr.x + hr.w + 2.0) * scale).ceil() as i32;
                let y1 = ((hr.y + hr.h) * scale).ceil() as i32;
                let rgn = CreateRectRgn(x0, y0, x1, y1);
                let _ = SetWindowRgn(self.hwnd, rgn, false);
            } else {
                // Full region while animating or expanded
                let _ = SetWindowRgn(self.hwnd, None, false);
            }
        }
    }

    fn set_expanded(&mut self, open: bool) {
        self.pending_open = false;
        self.pending_close = false;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_OPEN);
            let _ = KillTimer(self.hwnd, TIMER_CLOSE);
        }
        let target = if open { 1.0 } else { 0.0 };
        if self.expanded == open && (self.spring.target - target).abs() < 0.01 {
            return;
        }
        if open {
            self.apply_hit_region(false);
        }
        self.expanded = open;
        self.spring.set_target(target);
        self.last_frame = Instant::now();
        self.animating = true;
    }

    fn apply_geometry(&mut self) {
        let (rc, dpi) = current_monitor_work_area(
            self.cfg.side,
            self.cfg.panel_width,
            self.cfg.panel_height_ratio,
        );
        self.dpi = dpi;
        let w = (rc.right - rc.left).max(16) as u32;
        let h = (rc.bottom - rc.top).max(16) as u32;
        unsafe {
            // Always re-assert HWND_TOPMOST so EdgeShelf stays on top when connecting an external monitor
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                rc.left,
                rc.top,
                w as i32,
                h as i32,
                SWP_NOACTIVATE,
            );
        }
        if self.renderer.resize(w, h, dpi).is_err() {
            self.recover_renderer();
        }
        self.sync_pill_targets(true);
        self.redraw();
    }

    fn sync_settings_ui(&self) {
        if let Some(sh) = self.settings_hwnd {
            refresh_settings_categories(sh, &category_labels(&self.cfg), self.cfg.active_category);
            refresh_settings_side(sh, self.cfg.side);
        }
    }

    fn delete_category(&mut self, cat_idx: usize) {
        if self.cfg.categories.len() <= 1 {
            unsafe {
                let _ = MessageBoxW(
                    self.hwnd,
                    w!("至少需要保留 1 个分类，无法删除最后一个分类。"),
                    w!("无法删除分类"),
                    MB_OK | MB_ICONWARNING,
                );
            }
            return;
        }
        let Some(cat_info) = self.cfg.categories.get(cat_idx) else {
            return;
        };
        let name = cat_info.name.clone();
        let non_desk_count = cat_info
            .items
            .iter()
            .filter(|it| {
                let p = Path::new(&it.path);
                p.exists() && !is_on_desktop(p)
            })
            .count();
        let prompt = if non_desk_count > 0 {
            format!(
                "确定要删除分类「{name}」吗？\n\n原本就在桌面上的图标保持不动；来自开始菜单等其他位置的 {non_desk_count} 个快捷方式将自动复制到桌面。"
            )
        } else {
            format!("确定要删除分类「{name}」吗？\n\n该分类内的图标原本就在桌面上，不会被删除。")
        };
        let pw = to_wide(&prompt);
        let ans = unsafe {
            MessageBoxW(
                self.hwnd,
                PCWSTR(pw.as_ptr()),
                w!("确认删除分类"),
                MB_YESNO | MB_ICONWARNING,
            )
        };
        if ans.0 != IDYES {
            return;
        }

        let removed = self.cfg.categories.remove(cat_idx);
        let restored = restore_items_to_desktop(&removed.items);
        if self.cfg.active_category >= self.cfg.categories.len() {
            self.cfg.active_category = self.cfg.categories.len() - 1;
        }
        self.scroll_spring.value = 0.0;
        self.scroll_spring.target = 0.0;
        self.sync_pill_targets(false);
        let _ = self.cfg.save();
        self.sync_settings_ui();
        self.redraw();
        if restored > 0 {
            let msg = to_wide(&format!(
                "已删除分类「{name}」，并将 {restored} 个快捷方式放回桌面。"
            ));
            unsafe {
                let _ = MessageBoxW(
                    self.hwnd,
                    PCWSTR(msg.as_ptr()),
                    w!("已恢复到桌面"),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
        }
    }

    fn toggle_side(&mut self) {
        self.cfg.side = self.cfg.side.toggle();
        let _ = self.cfg.save();
        self.apply_geometry();
        self.sync_settings_ui();
    }

    fn toggle_pin(&mut self) {
        self.cfg.pinned = !self.cfg.pinned;
        let _ = self.cfg.save();
        self.redraw();
    }

    fn select_category(&mut self, idx: usize) {
        if idx < self.cfg.categories.len() && idx != self.cfg.active_category {
            let dir = if idx > self.cfg.active_category { 1.0 } else { -1.0 };
            self.cfg.active_category = idx;
            self.scroll_spring.value = 0.0;
            self.scroll_spring.target = 0.0;
            self.scroll_spring.velocity = 0.0;
            self.page_x.value = dir * 24.0;
            self.page_x.velocity = 0.0;
            self.page_x.set_target(0.0);
            self.page_opacity.value = 0.12;
            self.page_opacity.velocity = 0.0;
            self.page_opacity.set_target(1.0);
            self.sync_pill_targets(false);
            self.schedule_save();
            self.wake_anim();
            self.request_redraw();
        }
    }

    fn create_category(&mut self) {
        let was_pinned = self.cfg.pinned;
        self.cfg.pinned = true;
        if let Some(name) = prompt_text(self.hwnd, "新建分类", "请输入分类名称：", "") {
            self.cfg.categories.push(Category {
                name,
                items: Vec::new(),
            });
            self.cfg.active_category = self.cfg.categories.len() - 1;
            self.scroll_spring.value = 0.0;
            self.scroll_spring.target = 0.0;
            self.sync_pill_targets(false);
            let _ = self.cfg.save();
            self.sync_settings_ui();
        }
        self.cfg.pinned = was_pinned;
        self.redraw();
    }

    fn rename_category(&mut self, idx: usize) {
        let Some(cur_name) = self.cfg.categories.get(idx).map(|c| c.name.clone()) else {
            return;
        };
        let was_pinned = self.cfg.pinned;
        self.cfg.pinned = true;
        if let Some(new_name) = prompt_text(self.hwnd, "重命名分类", "请输入新的分类名称：", &cur_name)
        {
            if let Some(cat) = self.cfg.categories.get_mut(idx) {
                cat.name = new_name;
                let _ = self.cfg.save();
            }
            self.sync_pill_targets(false);
            self.sync_settings_ui();
        }
        self.cfg.pinned = was_pinned;
        self.redraw();
    }

    fn open_settings(&mut self) {
        if let Some(sh) = self.settings_hwnd {
            unsafe {
                let _ = SetForegroundWindow(sh);
            }
            return;
        }
        self.set_expanded(true);
        let (monitor_work_area, _) = current_monitor_work_area(
            self.cfg.side,
            self.cfg.panel_width,
            self.cfg.panel_height_ratio,
        );
        let init = SettingsInit {
            opacity: self.cfg.bg_opacity,
            width: self.cfg.panel_width,
            side: self.cfg.side,
            autostart: is_autostart_enabled(),
            categories: category_labels(&self.cfg),
            active_cat: self.cfg.active_category,
            monitor_work_area,
        };
        let ptr = self as *mut AppState;
        let hwnd_opt = open_settings_window(
            self.hwnd,
            init,
            Box::new(move |action| unsafe {
                if let Some(st) = ptr.as_mut() {
                    match action {
                        SettingsAction::OpacityChanged(op) => {
                            st.cfg.bg_opacity = op;
                            st.schedule_save();
                            st.request_redraw();
                        }
                        SettingsAction::WidthChanged(w) => {
                            st.cfg.panel_width = w;
                            st.schedule_save();
                            st.apply_geometry();
                        }
                        SettingsAction::ColorChanged(hex) => {
                            st.cfg.bg_color = hex.to_string();
                            st.schedule_save();
                            st.request_redraw();
                        }
                        SettingsAction::CustomColor => {
                            let _ = st.handle_appearance_cmd(CMD_COLOR_CUSTOM);
                        }
                        SettingsAction::BgImagePicked(path) => {
                            st.cfg.bg_image = Some(path);
                            let _ = st.cfg.save();
                            st.redraw();
                        }
                        SettingsAction::BgImageCleared => {
                            st.cfg.bg_image = None;
                            let _ = st.cfg.save();
                            st.redraw();
                        }
                        SettingsAction::ToggleSide => st.toggle_side(),
                        SettingsAction::ToggleAutostart(en) => set_autostart_enabled(en),
                        SettingsAction::RescanDesktop => {
                            let n = rescan_desktop_incremental(&mut st.cfg);
                            st.ensure_icons_queued();
                            st.sync_settings_ui();
                            st.redraw();
                            let msg = to_wide(&format!(
                                "已完成增量扫描：新增 {n} 个桌面应用到当前分类。"
                            ));
                            let _ = MessageBoxW(
                                st.hwnd,
                                PCWSTR(msg.as_ptr()),
                                w!("增量扫描完成"),
                                MB_OK | MB_ICONINFORMATION,
                            );
                        }
                        SettingsAction::CleanDeadItems => {
                            let n = clean_dead_items(&mut st.cfg);
                            st.sync_settings_ui();
                            st.redraw();
                            let msg = to_wide(&format!("已清理 {n} 个已失效的快捷方式。"));
                            let _ = MessageBoxW(
                                st.hwnd,
                                PCWSTR(msg.as_ptr()),
                                w!("清理完成"),
                                MB_OK | MB_ICONINFORMATION,
                            );
                        }
                        SettingsAction::CatNew => st.create_category(),
                        SettingsAction::CatRename(idx) => st.rename_category(idx),
                        SettingsAction::CatDelete(idx) => st.delete_category(idx),
                        SettingsAction::Closed => {
                            st.settings_hwnd = None;
                        }
                    }
                }
            }),
        );
        self.settings_hwnd = hwnd_opt;
    }

    fn add_dropped_file(&mut self, full_path: String) {
        let p = Path::new(&full_path);
        let display_name = p
            .file_stem()
            .and_then(|s| s.to_str())
            .or_else(|| p.file_name().and_then(|s| s.to_str()))
            .unwrap_or("App")
            .to_string();
        if let Some(cat) = self.cfg.categories.get_mut(self.cfg.active_category) {
            if !cat.items.iter().any(|it| it.path.eq_ignore_ascii_case(&full_path)) {
                cat.items.push(AppItem {
                    name: display_name,
                    path: full_path.clone(),
                    icon: None,
                });
                self.renderer.invalidate_icon(&full_path);
                self.ensure_icons_queued();
                let _ = self.cfg.save();
                self.redraw();
            }
        }
    }

    fn show_category_menu(&mut self, cat_idx: usize) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let _ = AppendMenuW(menu, MF_STRING, CMD_CAT_RENAME, w!("重命名此分类"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_CAT_NEW, w!("新建分类"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                menu,
                MF_STRING | if cat_idx == 0 { MF_GRAYED } else { MF_UNCHECKED },
                CMD_CAT_LEFT,
                w!("向左移动"),
            );
            let is_last = cat_idx + 1 >= self.cfg.categories.len();
            let _ = AppendMenuW(
                menu,
                MF_STRING | if is_last { MF_GRAYED } else { MF_UNCHECKED },
                CMD_CAT_RIGHT,
                w!("向右移动"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let only_one = self.cfg.categories.len() <= 1;
            let _ = AppendMenuW(
                menu,
                MF_STRING | if only_one { MF_GRAYED } else { MF_UNCHECKED },
                CMD_CAT_DELETE,
                w!("删除此分类"),
            );

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);

            match cmd.0 as usize {
                CMD_CAT_NEW => self.create_category(),
                CMD_CAT_RENAME => self.rename_category(cat_idx),
                CMD_CAT_LEFT if cat_idx > 0 => {
                    self.cfg.categories.swap(cat_idx, cat_idx - 1);
                    self.cfg.active_category = cat_idx - 1;
                    self.sync_pill_targets(false);
                    let _ = self.cfg.save();
                    self.redraw();
                }
                CMD_CAT_RIGHT if cat_idx + 1 < self.cfg.categories.len() => {
                    self.cfg.categories.swap(cat_idx, cat_idx + 1);
                    self.cfg.active_category = cat_idx + 1;
                    self.sync_pill_targets(false);
                    let _ = self.cfg.save();
                    self.redraw();
                }
                CMD_CAT_DELETE => self.delete_category(cat_idx),
                _ => {}
            }
        }
    }

    fn show_item_context_menu(&mut self, item_idx: usize) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN_ITEM, w!("打开"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_RENAME_ITEM, w!("重命名显示名"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_CHANGE_ICON, w!("更换图标..."));

            if let Ok(move_menu) = CreatePopupMenu() {
                for (ci, cat) in self.cfg.categories.iter().enumerate() {
                    if ci == self.cfg.active_category {
                        continue;
                    }
                    let cname = to_wide(&cat.name);
                    let _ = AppendMenuW(
                        move_menu,
                        MF_STRING,
                        CMD_MOVE_BASE + ci,
                        PCWSTR(cname.as_ptr()),
                    );
                }
                let _ = AppendMenuW(menu, MF_POPUP, move_menu.0 as usize, w!("移动到分类"));
            }

            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_REMOVE_ITEM, w!("从此分类移除"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);

            let id = cmd.0 as usize;
            if id == CMD_OPEN_ITEM {
                if let Some(path) = self
                    .cfg
                    .categories
                    .get(self.cfg.active_category)
                    .and_then(|c| c.items.get(item_idx))
                    .map(|it| it.path.clone())
                {
                    launch_path(&path);
                    if !self.cfg.pinned {
                        self.set_expanded(false);
                    }
                }
            } else if id == CMD_RENAME_ITEM {
                if let Some(cur) = self
                    .cfg
                    .categories
                    .get(self.cfg.active_category)
                    .and_then(|c| c.items.get(item_idx))
                    .map(|it| it.name.clone())
                {
                    let was_pinned = self.cfg.pinned;
                    self.cfg.pinned = true;
                    if let Some(new_name) =
                        prompt_text(self.hwnd, "重命名应用", "请输入新的显示名称：", &cur)
                    {
                        if let Some(it) = self
                            .cfg
                            .categories
                            .get_mut(self.cfg.active_category)
                            .and_then(|c| c.items.get_mut(item_idx))
                        {
                            it.name = new_name;
                            let _ = self.cfg.save();
                        }
                    }
                    self.cfg.pinned = was_pinned;
                    self.redraw();
                }
            } else if id == CMD_CHANGE_ICON {
                if let Some((cur_icon, app_path)) = self
                    .cfg
                    .categories
                    .get(self.cfg.active_category)
                    .and_then(|c| c.items.get(item_idx))
                    .map(|it| (it.icon.clone().unwrap_or_default(), it.path.clone()))
                {
                    let was_pinned = self.cfg.pinned;
                    self.cfg.pinned = true;
                    if let Some(icon_path) = prompt_text(
                        self.hwnd,
                        "更换应用图标",
                        "请输入 .ico / .exe / .png 图标文件路径（留空恢复默认）：",
                        &cur_icon,
                    ) {
                        if let Some(it) = self
                            .cfg
                            .categories
                            .get_mut(self.cfg.active_category)
                            .and_then(|c| c.items.get_mut(item_idx))
                        {
                            let trimmed = icon_path.trim().trim_matches('"');
                            it.icon = if trimmed.is_empty() {
                                None
                            } else {
                                Some(trimmed.to_string())
                            };
                            let _ = self.cfg.save();
                        }
                        self.renderer.invalidate_icon(&app_path);
                        self.ensure_icons_queued();
                    }
                    self.cfg.pinned = was_pinned;
                    self.redraw();
                }
            } else if id == CMD_REMOVE_ITEM {
                if let Some(cat) = self.cfg.categories.get_mut(self.cfg.active_category) {
                    if item_idx < cat.items.len() {
                        let removed = cat.items.remove(item_idx);
                        self.renderer.invalidate_icon(&removed.path);
                        let _ = self.cfg.save();
                        self.hover = HitTarget::None;
                        self.redraw();
                    }
                }
            } else if id >= CMD_MOVE_BASE {
                let target_cat = id - CMD_MOVE_BASE;
                self.move_item_to_category(item_idx, target_cat);
            }
        }
    }

    fn move_item_to_category(&mut self, item_idx: usize, target_cat: usize) {
        if target_cat >= self.cfg.categories.len() || target_cat == self.cfg.active_category {
            return;
        }
        let item = self
            .cfg
            .categories
            .get_mut(self.cfg.active_category)
            .and_then(|c| {
                if item_idx < c.items.len() {
                    Some(c.items.remove(item_idx))
                } else {
                    None
                }
            });
        if let Some(it) = item {
            if let Some(dst) = self.cfg.categories.get_mut(target_cat) {
                if !dst.items.iter().any(|x| x.path.eq_ignore_ascii_case(&it.path)) {
                    dst.items.push(it);
                }
            }
            let _ = self.cfg.save();
            self.hover = HitTarget::None;
            self.redraw();
        }
    }

    fn reorder_item(&mut self, from_idx: usize, to_idx: usize) {
        if let Some(cat) = self.cfg.categories.get_mut(self.cfg.active_category) {
            if from_idx >= cat.items.len() || to_idx >= cat.items.len() || from_idx == to_idx {
                return;
            }
            let item = cat.items.remove(from_idx);
            let insert_at = to_idx.min(cat.items.len());
            cat.items.insert(insert_at, item);
            let _ = self.cfg.save();
            self.redraw();
        }
    }

    fn append_appearance_submenus(&self, menu: HMENU) {
        unsafe {
            if let Ok(op_menu) = CreatePopupMenu() {
                let presets: [(usize, f32, PCWSTR); 7] = [
                    (CMD_OPACITY_100, 1.00, w!("100%（完全不透明）")),
                    (CMD_OPACITY_95, 0.95, w!("95%")),
                    (CMD_OPACITY_85, 0.85, w!("85%")),
                    (CMD_OPACITY_75, 0.75, w!("75%")),
                    (CMD_OPACITY_60, 0.60, w!("60%")),
                    (CMD_OPACITY_45, 0.45, w!("45%")),
                    (CMD_OPACITY_30, 0.30, w!("30%")),
                ];
                for (id, val, label) in presets {
                    let checked = (self.cfg.bg_opacity - val).abs() < 0.03;
                    let _ = AppendMenuW(
                        op_menu,
                        MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED },
                        id,
                        label,
                    );
                }
                let _ = AppendMenuW(menu, MF_POPUP, op_menu.0 as usize, w!("背景不透明度"));
            }

            if let Ok(col_menu) = CreatePopupMenu() {
                let colors: [(usize, &str, PCWSTR); 5] = [
                    (CMD_COLOR_DARK, "#15171E", w!("深炭黑（默认）")),
                    (CMD_COLOR_MIDNIGHT, "#101828", w!("午夜蓝")),
                    (CMD_COLOR_FOREST, "#0F1D1B", w!("墨绿暗")),
                    (CMD_COLOR_WARM, "#1D1714", w!("暖棕黑")),
                    (CMD_COLOR_LIGHT, "#F4F6FA", w!("纯净浅白")),
                ];
                for (id, hex, label) in colors {
                    let checked = self.cfg.bg_color.eq_ignore_ascii_case(hex);
                    let _ = AppendMenuW(
                        col_menu,
                        MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED },
                        id,
                        label,
                    );
                }
                let _ = AppendMenuW(col_menu, MF_SEPARATOR, 0, PCWSTR::null());
                let _ = AppendMenuW(
                    col_menu,
                    MF_STRING,
                    CMD_COLOR_CUSTOM,
                    w!("自定义颜色（#RRGGBB）..."),
                );
                let _ = AppendMenuW(menu, MF_POPUP, col_menu.0 as usize, w!("背景配色"));
            }
        }
    }

    fn handle_appearance_cmd(&mut self, id: usize) -> bool {
        match id {
            CMD_OPACITY_100 => self.cfg.bg_opacity = 1.00,
            CMD_OPACITY_95 => self.cfg.bg_opacity = 0.95,
            CMD_OPACITY_85 => self.cfg.bg_opacity = 0.85,
            CMD_OPACITY_75 => self.cfg.bg_opacity = 0.75,
            CMD_OPACITY_60 => self.cfg.bg_opacity = 0.60,
            CMD_OPACITY_45 => self.cfg.bg_opacity = 0.45,
            CMD_OPACITY_30 => self.cfg.bg_opacity = 0.30,
            CMD_COLOR_DARK => self.cfg.bg_color = "#15171E".to_string(),
            CMD_COLOR_MIDNIGHT => self.cfg.bg_color = "#101828".to_string(),
            CMD_COLOR_FOREST => self.cfg.bg_color = "#0F1D1B".to_string(),
            CMD_COLOR_WARM => self.cfg.bg_color = "#1D1714".to_string(),
            CMD_COLOR_LIGHT => self.cfg.bg_color = "#F4F6FA".to_string(),
            CMD_COLOR_CUSTOM => {
                let was_pinned = self.cfg.pinned;
                self.cfg.pinned = true;
                if let Some(hex) = prompt_text(
                    self.hwnd,
                    "自定义背景色",
                    "请输入十六进制颜色（如 #1A2233 或 #F5F7FA）：",
                    &self.cfg.bg_color,
                ) {
                    let raw = hex.trim().trim_start_matches('#');
                    if raw.len() == 6 && raw.chars().all(|c| c.is_ascii_hexdigit()) {
                        self.cfg.bg_color = format!("#{}", raw.to_ascii_uppercase());
                    }
                }
                self.cfg.pinned = was_pinned;
            }
            _ => return false,
        }
        let _ = self.cfg.save();
        self.redraw();
        true
    }

    fn show_panel_menu(&mut self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let _ = AppendMenuW(menu, MF_STRING, CMD_SETTINGS, w!("打开设置窗口..."));
            let _ = AppendMenuW(menu, MF_STRING, CMD_CAT_NEW, w!("新建分类..."));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_appearance_submenus(menu);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_CONFIG, w!("打开配置文件"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);

            let id = cmd.0 as usize;
            if self.handle_appearance_cmd(id) {
                return;
            }
            match id {
                CMD_SETTINGS => self.open_settings(),
                CMD_CAT_NEW => self.create_category(),
                CMD_CONFIG => {
                    let path = Config::config_path();
                    launch_path(&path.to_string_lossy());
                }
                _ => {}
            }
        }
    }

    fn show_tray_menu(&mut self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_TOGGLE,
                if self.expanded {
                    w!("收起面板")
                } else {
                    w!("展开面板")
                },
            );
            let _ = AppendMenuW(menu, MF_STRING, CMD_SETTINGS, w!("设置..."));
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_SIDE,
                match self.cfg.side {
                    EdgeSide::Left => w!("切换到右侧"),
                    EdgeSide::Right => w!("切换到顶部"),
                    EdgeSide::Top => w!("切换到左侧"),
                },
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING | if self.cfg.pinned { MF_CHECKED } else { MF_UNCHECKED },
                CMD_PIN,
                w!("固定面板（不自动收起）"),
            );
            let auto_on = is_autostart_enabled();
            let _ = AppendMenuW(
                menu,
                MF_STRING | if auto_on { MF_CHECKED } else { MF_UNCHECKED },
                CMD_AUTOSTART,
                w!("开机自动启动"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_appearance_submenus(menu);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_CAT_NEW, w!("新建分类..."));
            let _ = AppendMenuW(menu, MF_STRING, CMD_RELOAD, w!("重新加载配置"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_CONFIG, w!("打开配置文件"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_ABOUT, w!("关于 EdgeShelf"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("退出 EdgeShelf"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);

            let id = cmd.0 as usize;
            if self.handle_appearance_cmd(id) {
                return;
            }
            match id {
                CMD_TOGGLE => self.set_expanded(!self.expanded),
                CMD_SETTINGS => self.open_settings(),
                CMD_SIDE => self.toggle_side(),
                CMD_PIN => self.toggle_pin(),
                CMD_AUTOSTART => set_autostart_enabled(!auto_on),
                CMD_CAT_NEW => {
                    self.set_expanded(true);
                    self.create_category();
                }
                CMD_RELOAD => {
                    self.cfg = Config::load();
                    self.spring.set_params(
                        self.cfg.spring.stiffness,
                        self.cfg.spring.damping,
                        self.cfg.spring.mass,
                    );
                    self.scroll_spring.value = 0.0;
                    self.scroll_spring.target = 0.0;
                    self.ensure_icons_queued();
                    self.sync_settings_ui();
                    self.apply_geometry();
                }
                CMD_CONFIG => {
                    let path = Config::config_path();
                    launch_path(&path.to_string_lossy());
                }
                CMD_ABOUT => {
                    let _ = MessageBoxW(
                        self.hwnd,
                        w!("EdgeShelf v0.4.1\n\n原生 Rust + DirectComposition 桌面边缘应用分类栏\n• 120Hz+ iOS 弹簧阻尼与滑动切换动画\n• 后台异步图标解码 + 预缩放背景图\n• 面板内拖拽排序、跨分类拖放、多级图标回退修复\n• 原生设置窗口（关闭即释放 0 MB 占用）\n• 外接显示器自动置顶 + D3D11 设备丢失自愈"),
                        w!("关于 EdgeShelf"),
                        MB_OK | MB_ICONINFORMATION,
                    );
                }
                CMD_EXIT => {
                    let _ = DestroyWindow(self.hwnd);
                }
                _ => {}
            }
        }
    }

    fn add_tray_icon(&mut self) {
        unsafe {
            let icon = load_app_icon();
            self.tray_icon = Some(icon);
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: WM_TRAY,
                hIcon: icon,
                ..Default::default()
            };
            let tip = to_wide("EdgeShelf - 侧边应用分类栏");
            let copy_len = tip.len().min(nid.szTip.len());
            nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
            self.tray_added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        }
    }

    fn remove_tray_icon(&mut self) {
        if self.tray_added {
            unsafe {
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: self.hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                self.tray_added = false;
            }
        }
    }
}

fn dip_from_lparam(lparam: LPARAM, dpi: f32) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let scale = 96.0 / dpi;
    (x * scale, y * scale)
}

static mut STATE_PTR: *mut AppState = std::ptr::null_mut();

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_opt = STATE_PTR.as_mut();
    match msg {
        WM_LBUTTONDOWN => {
            if let Some(st) = state_opt {
                let (dx, dy) = dip_from_lparam(lparam, st.dpi);
                if let HitTarget::Item(idx) =
                    st.renderer
                        .hit_test(&st.cfg, st.spring.value, st.scroll_spring.value, dx, dy)
                {
                    st.press_item = Some(idx);
                    st.press_pos = (dx, dy);
                    st.drag_pos = (dx, dy);
                    st.dragging = false;
                    st.drop_insert_idx = None;
                    st.drop_tab_idx = None;
                    let _ = SetCapture(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if let Some(st) = state_opt {
                if !st.tracking_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    st.tracking_leave = true;
                }
                let (dx, dy) = dip_from_lparam(lparam, st.dpi);

                // Handle active in-panel item drag
                if let Some(src_idx) = st.press_item {
                    st.drag_pos = (dx, dy);
                    let dist = ((dx - st.press_pos.0).powi(2) + (dy - st.press_pos.1).powi(2)).sqrt();
                    if dist > 6.0 {
                        st.dragging = true;
                    }
                    if st.dragging {
                        let layout = st.renderer.compute_layout(
                            &st.cfg,
                            st.spring.value,
                            st.scroll_spring.value,
                        );
                        let mut tab_hit = None;
                        for (ti, tr) in layout.tab_rects.iter().enumerate() {
                            if tr.contains(dx, dy) && ti != st.cfg.active_category {
                                tab_hit = Some(ti);
                                break;
                            }
                        }
                        st.drop_tab_idx = tab_hit;
                        st.drop_insert_idx = if tab_hit.is_none() {
                            let mut nearest = None;
                            let mut best_d = f32::MAX;
                            for (ii, cr) in layout.item_rects.iter().enumerate() {
                                let cx = cr.x + cr.w * 0.5;
                                let cy = cr.y + cr.h * 0.5;
                                let d = (dx - cx).powi(2) + (dy - cy).powi(2);
                                if d < best_d {
                                    best_d = d;
                                    nearest = Some(ii);
                                }
                            }
                            nearest.filter(|&n| n != src_idx)
                        } else {
                            None
                        };
                        st.redraw();
                        return LRESULT(0);
                    }
                }

                let hit = st
                    .renderer
                    .hit_test(&st.cfg, st.spring.value, st.scroll_spring.value, dx, dy);
                if hit != st.hover {
                    st.hover = hit;
                    st.request_redraw();
                }

                if matches!(hit, HitTarget::Handle) && !st.expanded && !st.pending_open {
                    st.pending_open = true;
                    let _ = SetTimer(hwnd, TIMER_OPEN, st.cfg.hover_open_delay_ms.max(15), None);
                }
                if !matches!(hit, HitTarget::None) && st.pending_close {
                    st.pending_close = false;
                    let _ = KillTimer(hwnd, TIMER_CLOSE);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if let Some(st) = state_opt {
                if !st.dragging {
                    st.tracking_leave = false;
                    st.hover = HitTarget::None;
                    st.request_redraw();
                    if st.pending_open {
                        st.pending_open = false;
                        let _ = KillTimer(hwnd, TIMER_OPEN);
                    }
                    if st.expanded && !st.cfg.pinned && !st.pending_close {
                        st.pending_close = true;
                        let _ =
                            SetTimer(hwnd, TIMER_CLOSE, st.cfg.leave_close_delay_ms.max(60), None);
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if let Some(st) = state_opt {
                match wparam.0 {
                    TIMER_OPEN => {
                        st.pending_open = false;
                        let _ = KillTimer(hwnd, TIMER_OPEN);
                        st.set_expanded(true);
                    }
                    TIMER_CLOSE => {
                        st.pending_close = false;
                        let _ = KillTimer(hwnd, TIMER_CLOSE);
                        if !st.cfg.pinned && !st.dragging {
                            st.set_expanded(false);
                        }
                    }
                    TIMER_SAVE => {
                        st.flush_save();
                    }
                    TIMER_ICON_POLL => {
                        let (uploaded, pending) = st.renderer.poll_loaded_icons();
                        if !pending {
                            st.icon_poll_active = false;
                            let _ = KillTimer(hwnd, TIMER_ICON_POLL);
                        }
                        if uploaded {
                            st.request_redraw();
                        }
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(st) = state_opt {
                let (dx, dy) = dip_from_lparam(lparam, st.dpi);
                if let Some(src_idx) = st.press_item.take() {
                    let _ = ReleaseCapture();
                    if st.dragging {
                        let tab_dst = st.drop_tab_idx.take();
                        let ins_dst = st.drop_insert_idx.take();
                        st.dragging = false;
                        if let Some(ti) = tab_dst {
                            st.move_item_to_category(src_idx, ti);
                        } else if let Some(to_idx) = ins_dst {
                            st.reorder_item(src_idx, to_idx);
                        } else {
                            st.redraw();
                        }
                        return LRESULT(0);
                    }
                }

                let hit = st
                    .renderer
                    .hit_test(&st.cfg, st.spring.value, st.scroll_spring.value, dx, dy);
                match hit {
                    HitTarget::Handle => st.set_expanded(!st.expanded),
                    HitTarget::AddCatButton => st.create_category(),
                    HitTarget::PinButton => st.toggle_pin(),
                    HitTarget::SideButton => st.toggle_side(),
                    HitTarget::Tab(idx) => st.select_category(idx),
                    HitTarget::Item(idx) => {
                        if let Some(path) = st
                            .cfg
                            .categories
                            .get(st.cfg.active_category)
                            .and_then(|c| c.items.get(idx))
                            .map(|it| it.path.clone())
                        {
                            launch_path(&path);
                            if !st.cfg.pinned {
                                st.set_expanded(false);
                            }
                        }
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP | WM_CONTEXTMENU => {
            if let Some(st) = state_opt {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let mut rect = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rect);
                let scale = 96.0 / st.dpi;
                let dx = (pt.x - rect.left) as f32 * scale;
                let dy = (pt.y - rect.top) as f32 * scale;
                match st
                    .renderer
                    .hit_test(&st.cfg, st.spring.value, st.scroll_spring.value, dx, dy)
                {
                    HitTarget::Item(idx) => st.show_item_context_menu(idx),
                    HitTarget::Tab(idx) => st.show_category_menu(idx),
                    HitTarget::PanelBody => st.show_panel_menu(),
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            if let Some(st) = state_opt {
                if st.expanded {
                    let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let mut rect = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut rect);
                    let scale = 96.0 / st.dpi;
                    let dx = (pt.x - rect.left) as f32 * scale;
                    let dy = (pt.y - rect.top) as f32 * scale;

                    let layout = st
                        .renderer
                        .compute_layout(&st.cfg, st.spring.value, st.scroll_spring.value);

                    if layout.tabs_bar_rect.contains(dx, dy) && st.cfg.categories.len() > 1 {
                        let len = st.cfg.categories.len();
                        if delta < 0.0 {
                            st.select_category((st.cfg.active_category + 1) % len);
                        } else if delta > 0.0 {
                            st.select_category((st.cfg.active_category + len - 1) % len);
                        }
                    } else if layout.max_scroll > 0.0 {
                        st.scroll_spring.target =
                            (st.scroll_spring.target - delta * 0.58).clamp(0.0, layout.max_scroll);
                        st.wake_anim();
                    }
                }
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            if let Some(st) = state_opt {
                let hdrop = HDROP(wparam.0 as *mut _);
                let count = DragQueryFileW(hdrop, u32::MAX, None);
                for i in 0..count {
                    let len = DragQueryFileW(hdrop, i, None);
                    if len > 0 {
                        let mut buf = vec![0u16; (len + 1) as usize];
                        let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
                        if copied > 0 {
                            let path = String::from_utf16_lossy(&buf[..copied as usize]);
                            st.add_dropped_file(path);
                        }
                    }
                }
                DragFinish(hdrop);
            }
            LRESULT(0)
        }
        WM_TRAY => {
            if let Some(st) = state_opt {
                let event = (lparam.0 & 0xFFFF) as u32;
                if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                    st.show_tray_menu();
                } else if event == WM_LBUTTONUP {
                    st.set_expanded(!st.expanded);
                }
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            if let Some(st) = state_opt {
                st.apply_geometry();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if let Some(st) = state_opt {
                if st.dragging || st.press_item.is_some() {
                    st.press_item = None;
                    st.dragging = false;
                    st.drop_tab_idx = None;
                    st.drop_insert_idx = None;
                    st.redraw();
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            if let Some(st) = state_opt {
                st.flush_save();
                st.remove_tray_icon();
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run() -> Result<()> {
    let cfg = Config::load();
    let (rc, dpi) = current_monitor_work_area(cfg.side, cfg.panel_width, cfg.panel_height_ratio);
    let win_w = (rc.right - rc.left).max(16) as u32;
    let win_h = (rc.bottom - rc.top).max(16) as u32;

    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(None)?.into();
        let app_icon = load_app_icon();
        let class_name = w!("EdgeShelfWindowClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            hIcon: app_icon,
            lpszClassName: class_name,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
            class_name,
            w!("EdgeShelf"),
            WS_POPUP | WS_VISIBLE,
            rc.left,
            rc.top,
            win_w as i32,
            win_h as i32,
            None,
            HMENU::default(),
            hinstance,
            None,
        )?;
        DragAcceptFiles(hwnd, true);

        let renderer = Renderer::new(hwnd, win_w, win_h, dpi)?;
        let initial = if cfg.pinned { 1.0 } else { 0.0 };
        let mut spring = Spring::new(
            initial,
            cfg.spring.stiffness,
            cfg.spring.damping,
            cfg.spring.mass,
        );
        spring.set_target(initial);

        let mut state = Box::new(AppState {
            hwnd,
            expanded: cfg.pinned,
            cfg,
            renderer,
            spring,
            pill_x: Spring::new(14.0, 480.0, 36.0, 1.0),
            pill_y: Spring::new(52.0, 480.0, 36.0, 1.0),
            pill_w: Spring::new(52.0, 480.0, 36.0, 1.0),
            page_x: Spring::new(0.0, 440.0, 34.0, 1.0),
            page_opacity: Spring::new(1.0, 420.0, 34.0, 1.0),
            scroll_spring: Spring::new(0.0, 320.0, 34.0, 1.0),
            hover: HitTarget::None,
            last_frame: Instant::now(),
            tracking_leave: false,
            pending_open: false,
            pending_close: false,
            animating: false,
            config_dirty: false,
            icon_poll_active: false,
            tray_added: false,
            tray_icon: None,
            dpi,
            press_item: None,
            press_pos: (0.0, 0.0),
            dragging: false,
            drag_pos: (0.0, 0.0),
            drop_insert_idx: None,
            drop_tab_idx: None,
            settings_hwnd: None,
        });
        state.sync_pill_targets(true);
        state.add_tray_icon();
        state.ensure_icons_queued();
        state.redraw();
        state.apply_hit_region(!state.expanded);
        STATE_PTR = Box::into_raw(state);

        let mut msg = MSG::default();
        loop {
            let st = &mut *STATE_PTR;
            if st.animating {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        let _ = Box::from_raw(STATE_PTR);
                        STATE_PTR = std::ptr::null_mut();
                        return Ok(());
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let now = Instant::now();
                let dt = (now - st.last_frame).as_secs_f32();
                st.last_frame = now;
                let mut still_moving = false;
                still_moving |= st.spring.step(dt);
                still_moving |= st.pill_x.step(dt);
                still_moving |= st.pill_y.step(dt);
                still_moving |= st.pill_w.step(dt);
                still_moving |= st.page_x.step(dt);
                still_moving |= st.page_opacity.step(dt);
                still_moving |= st.scroll_spring.step(dt);
                st.animating = still_moving;
                st.redraw();
                if st.animating {
                    let _ = DwmFlush();
                } else if !st.expanded {
                    // Collapse settled: free left-edge desktop icons (keep 0.8 MB icon cache warm!)
                    st.apply_hit_region(true);
                }
            } else {
                let ret = windows::Win32::UI::WindowsAndMessaging::GetMessageW(&mut msg, None, 0, 0);
                if ret.0 <= 0 {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let _ = Box::from_raw(STATE_PTR);
        STATE_PTR = std::ptr::null_mut();
    }
    Ok(())
}
