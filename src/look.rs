use serde_json::{Value, json};
use std::collections::BTreeSet;
use windows_sys::Win32::Graphics::Gdi::*;
pub fn fonts() -> BTreeSet<String> {
    unsafe extern "system" fn add(
        l: *const LOGFONTW,
        _: *const TEXTMETRICW,
        _: u32,
        ctx: isize,
    ) -> i32 {
        let name = unsafe { (*l).lfFaceName };
        let s = String::from_utf16_lossy(
            &name[..name.iter().position(|&c| c == 0).unwrap_or(name.len())],
        );
        if !s.starts_with('@') && !s.is_empty() {
            unsafe { &mut *(ctx as *mut BTreeSet<String>) }.insert(s);
        }
        1
    }
    let mut out = BTreeSet::new();
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        if !dc.is_null() {
            let lf = LOGFONTW {
                lfCharSet: DEFAULT_CHARSET,
                ..Default::default()
            };
            EnumFontFamiliesExW(
                dc,
                &lf,
                Some(add),
                (&mut out as *mut BTreeSet<String>) as isize,
                0,
            );
            ReleaseDC(std::ptr::null_mut(), dc);
        }
    }
    out
}

pub fn cloak(hwnd: isize, hidden: bool) -> bool {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute,
    };
    let flag = hidden as i32;
    let set = |attr| unsafe {
        DwmSetWindowAttribute(hwnd as _, attr, (&flag as *const i32).cast(), 4) >= 0
    };
    if hidden {
        set(DWMWA_TRANSITIONS_FORCEDISABLED as _);
    }
    let ok = set(DWMWA_CLOAK as _);
    if !hidden {
        set(DWMWA_TRANSITIONS_FORCEDISABLED as _);
    }
    ok
}
// Use a single sheet behind the controls and idle sidebar. A second lens
// would add its own one-pixel highlight around the panel.
pub fn frame(hwnd: isize, maximized: bool) {
    let mut effects = rf_glass::GlassEffects::default();
    if maximized {
        effects.rim_edges = [0.; 4];
        effects.acrylic = 1.;
    }
    rf_glass::set_effects(hwnd, effects);
}

pub fn look(hwnd: isize, v: &Value, maximized: bool) {
    let dark = v["dark"] == true;
    let dwm = |id, n: i32| unsafe {
        windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            hwnd as _,
            id,
            (&n as *const i32).cast(),
            4,
        )
    };
    dwm(20, dark as i32);
    dwm(33, 2);
    if v["glass"] == false {
        rf_glass::detach(hwnd);
        return;
    }
    let number = |k: &str, default| v[k].as_f64().unwrap_or(default) as f32;
    rf_glass::set_look(
        rf_glass::LookParams {
            frost: number("frost", 64.),
            tint: number("tint", 54.),
            saturation: number("saturation", 62.),
            refraction: number("refraction", 67.),
        }
        .clamped(),
    );
    if matches!(
        rf_glass::state(hwnd),
        rf_glass::GlassState::Starting | rf_glass::GlassState::Running
    ) {
        rf_glass::set_dark(hwnd, dark)
    } else {
        rf_glass::attach(hwnd, dark);
    }
    frame(hwnd, maximized);
}
pub fn status(hwnd: isize) -> Value {
    use rf_glass::GlassState::*;
    let state = match rf_glass::state(hwnd) {
        Running => "running",
        Starting => "starting",
        Off => "off",
        Failed(_) => "failed",
    };
    json!({"state":state,"mode":format!("{:?}",rf_glass::capture_mode())})
}
