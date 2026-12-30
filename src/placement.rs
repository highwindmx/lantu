use super::*;
use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::*, UI::HiDpi::GetDpiForWindow};
pub fn hz(hwnd: isize) -> u32 {
    unsafe {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if GetMonitorInfoW(
            MonitorFromWindow(hwnd as _, MONITOR_DEFAULTTONEAREST),
            &mut info.monitorInfo,
        ) != 0
            && EnumDisplaySettingsW(info.szDevice.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) != 0
            && mode.dmDisplayFrequency > 1
        {
            mode.dmDisplayFrequency
        } else {
            60
        }
    }
}
// 0.4.x stored offsets in logical pixels relative to the monitor work area.
fn old_monitor(v: &Value) -> Option<HMONITOR> {
    struct Match<'a> {
        name: &'a str,
        found: Option<HMONITOR>,
    }
    unsafe extern "system" fn check(
        h: HMONITOR,
        _: HDC,
        _: *mut windows_sys::Win32::Foundation::RECT,
        data: isize,
    ) -> i32 {
        let target = unsafe { &mut *(data as *mut Match<'_>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(h, &mut info.monitorInfo) } != 0 {
            let n = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            if String::from_utf16_lossy(&info.szDevice[..n]) == target.name {
                target.found = Some(h);
                return 0;
            }
        }
        1
    }
    let mut target = Match {
        name: v["monitor"].as_str()?,
        found: None,
    };
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(check),
            &mut target as *mut _ as isize,
        );
    }
    target.found
}
pub fn restore(hwnd: isize, w: &mut Window, v: &Value, secondary: bool) {
    unsafe {
        let hw = hwnd as _;
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let delta = if secondary { 32 } else { 0 };
        let x = v["x"].as_i64().unwrap_or(0) as i32 + delta;
        let y = v["y"].as_i64().unwrap_or(0) as i32 + delta;
        let old = old_monitor(v);
        let monitor = if let Some(m) = old {
            m
        } else if v["x"].is_number() {
            MonitorFromPoint(
                POINT {
                    x: x + 32,
                    y: y + 32,
                },
                MONITOR_DEFAULTTONEAREST,
            )
        } else {
            MonitorFromWindow(hw, MONITOR_DEFAULTTONEAREST)
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let r = info.rcWork;
        let (x, y) = if old.is_some() {
            (r.left, r.top)
        } else {
            (x, y)
        };
        if old.is_some() || v["x"].is_number() {
            SetWindowPos(
                hw,
                std::ptr::null_mut(),
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        let dpi = GetDpiForWindow(hw) as f32 / 96.;
        let aw = (r.right - r.left) as f32 / dpi;
        let ah = (r.bottom - r.top) as f32 / dpi;
        let width = (v["width"].as_f64().unwrap_or(1120.) as f32).clamp(680., aw.max(680.));
        let height = (v["height"].as_f64().unwrap_or(756.) as f32).clamp(450., ah.max(450.));
        w.resize(size(px(width), px(height)));
        let mut rect = Default::default();
        GetWindowRect(hw, &mut rect);
        let right = (r.right - rect.right + rect.left).max(r.left);
        let bottom = (r.bottom - rect.bottom + rect.top).max(r.top);
        let (x, y) = if old.is_some() {
            let px = |k| (num(v, k) * dpi as f64).round() as i32;
            (
                (r.left + px("left") + delta).clamp(r.left, right),
                (r.top + px("top") + delta).clamp(r.top, bottom),
            )
        } else if v["x"].is_number() {
            (x.clamp(r.left, right), y.clamp(r.top, bottom))
        } else {
            ((r.left + right) / 2, (r.top + bottom) / 2)
        };
        SetWindowPos(
            hw,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        if v["maximized"] == true && !secondary {
            w.zoom_window()
        }
    }
}
pub fn capture(hwnd: isize, v: &mut Value) {
    unsafe {
        let hw = hwnd as _;
        if IsIconic(hw) != 0 {
            return;
        }
        if IsZoomed(hw) != 0 {
            v["maximized"] = json!(true);
            return;
        }
        let mut r = Default::default();
        let mut c = Default::default();
        if GetWindowRect(hw, &mut r) != 0
            && GetClientRect(hw, &mut c) != 0
            && c.right > 0
            && c.bottom > 0
        {
            let dpi = GetDpiForWindow(hw) as f32 / 96.;
            *v = json!({"width":c.right as f32/dpi,"height":c.bottom as f32/dpi,"x":r.left,"y":r.top,"maximized":false});
        }
    }
}
